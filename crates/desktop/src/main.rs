//! The desktop app: a tray icon with a small panel, and the same controls in a full window.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod tray;
mod ui;

use std::process::ExitCode;
use std::sync::Arc;
use std::time::{Duration, Instant};

use dropfold_engine::about::{APP_NAME, BUNDLE_ID};
use dropfold_engine::engine::Engine;
use dropfold_engine::paths::Paths;
use dropfold_engine::updates::{self, Update};
use dropfold_engine::{cli, login};
use futures_channel::mpsc::{UnboundedSender, unbounded};
use futures_util::StreamExt;
use gpui::{
    AnyWindowHandle, App, Bounds, Global, QuitMode, SystemNotification, TitlebarOptions, WindowBounds, WindowKind,
    WindowOptions, prelude::*, px, size,
};

use crate::tray::{Anchor, Tray};
use crate::ui::{Panel, Tab};

const UPDATE_INTERVAL: Duration = Duration::from_secs(24 * 3600);

/// What other threads tell the interface.
pub enum Event {
    TrayClicked(Anchor),
    Changed,
    Batch(String),
}

pub struct Shared {
    pub engine: Arc<Engine>,
    pub update: Option<Update>,
    tray: Option<Tray>,
    popover: Option<AnyWindowHandle>,
    popover_closed: Option<Instant>,
    window: Option<AnyWindowHandle>,
    /// The page the next window opens on.
    first_page: Tab,
}

impl Global for Shared {}

fn main() -> ExitCode {
    // The app starts itself again for each conversion.
    if let Some(code) = cli::run_worker() {
        return code;
    }
    let argument = std::env::args().nth(1);
    match argument.as_deref() {
        // macOS passes -psn_… when an app is opened from Finder.
        None | Some("--background" | "--panel") => {}
        Some(other) if other.starts_with("-psn") || other.starts_with("--page=") => {}
        Some(_) => return cli::main(),
    }
    let paths = Paths::standard();
    if let Err(e) = cli::log_to_file(&paths) {
        eprintln!("Couldn't open the log: {e}");
    }
    let program = match std::env::current_exe() {
        Ok(program) => program,
        Err(e) => {
            log::error!("Couldn't find the app itself: {e}");
            return ExitCode::FAILURE;
        }
    };
    let engine = Engine::new(paths, program);

    let app = gpui_platform::application();
    app.on_reopen(open_window);
    app.run(move |cx| start(engine, argument.as_deref(), cx));
    ExitCode::SUCCESS
}

fn start(engine: Arc<Engine>, argument: Option<&str>, cx: &mut App) {
    cx.set_quit_mode(QuitMode::Explicit);
    #[cfg(target_os = "macos")]
    cx.set_activation_policy(gpui::ActivationPolicy::Accessory);

    let (events, mut received) = unbounded();
    listen(&engine, &events);
    let tray = Tray::new(events).inspect_err(|e| log::error!("Couldn't add the tray icon: {e}")).ok();
    let has_tray = tray.is_some();
    cx.set_global(Shared {
        engine: engine.clone(),
        update: None,
        tray,
        popover: None,
        popover_closed: None,
        window: None,
        first_page: Tab::Activity,
    });
    cx.spawn(async move |cx| {
        while let Some(event) = received.next().await {
            cx.update(|cx| handle(event, cx));
        }
    })
    .detach();
    ui::bind_keys(cx);

    let starting = engine.clone();
    cx.background_executor()
        .spawn(async move {
            sync_login(&starting);
            starting.start();
        })
        .detach();
    check_daily(engine, cx);

    match argument {
        Some("--panel") => open_popover(Anchor::default(), cx),
        Some(page) if page.starts_with("--page=") => {
            cx.global_mut::<Shared>().first_page = Tab::named(&page["--page=".len()..]);
            open_window(cx);
        }
        // Without a tray there is no other way in.
        Some(_) if has_tray => {}
        _ => open_window(cx),
    }
}

fn listen(engine: &Engine, events: &UnboundedSender<Event>) {
    let sender = events.clone();
    // Sending fails only while the app is quitting.
    engine.on_change(move || drop(sender.unbounded_send(Event::Changed)));
    let sender = events.clone();
    engine.on_batch(move |text| drop(sender.unbounded_send(Event::Batch(text.to_owned()))));
}

/// Keeps the login item in line with the settings. Only for an installed app: a trial copy or a
/// build folder must not register itself.
pub fn sync_login(engine: &Engine) {
    let Some(program) = std::env::current_exe().ok().filter(|p| is_installed(p)) else { return };
    if let Err(e) = login::set(&program, engine.settings().general.launch_at_login) {
        log::error!("Couldn't change the login item: {e}");
    }
}

fn is_installed(program: &std::path::Path) -> bool {
    let own_folder =
        std::env::var_os("DROPFOLD_HOME").is_some() || std::env::var_os("AIRDROP_COMPRESS_HOME").is_some();
    let folder = program.to_string_lossy();
    let installed = if cfg!(target_os = "macos") {
        folder.contains("/Applications/")
    } else if cfg!(windows) {
        folder.contains("\\Programs\\") || folder.contains("\\Program Files")
    } else {
        folder.starts_with("/usr/") || folder.starts_with("/opt/") || std::env::var_os("APPIMAGE").is_some()
    };
    installed && !own_folder
}

fn check_daily(engine: Arc<Engine>, cx: &App) {
    cx.spawn(async move |cx| {
        loop {
            if engine.settings().general.check_for_updates {
                let found = cx.background_executor().spawn(async { updates::check() }).await;
                match found {
                    Ok(update) => cx.update(|cx| {
                        cx.global_mut::<Shared>().update = update;
                        cx.refresh_windows();
                    }),
                    Err(e) => log::warn!("{e}"),
                }
            }
            cx.background_executor().timer(UPDATE_INTERVAL).await;
        }
    })
    .detach();
}

fn handle(event: Event, cx: &mut App) {
    match event {
        Event::TrayClicked(anchor) => toggle_popover(anchor, cx),
        Event::Changed => {
            let shared = cx.global::<Shared>();
            if let Some(tray) = &shared.tray {
                tray.show(&shared.engine.state());
            }
            cx.refresh_windows();
        }
        Event::Batch(text) => cx.show_system_notification(SystemNotification {
            tag: "batch".into(),
            title: APP_NAME.into(),
            body: text.into(),
            actions: Vec::new(),
        }),
    }
}

fn toggle_popover(anchor: Anchor, cx: &mut App) {
    if close_popover(cx) {
        return;
    }
    // Clicking the icon first takes the focus from an open panel, which closes it.
    let just_closed = cx.global::<Shared>().popover_closed.is_some_and(|t| t.elapsed() < Duration::from_millis(300));
    if !just_closed {
        open_popover(anchor, cx);
    }
}

/// Closes the panel, if it is open.
pub fn close_popover(cx: &mut App) -> bool {
    let shared = cx.global_mut::<Shared>();
    let Some(popover) = shared.popover.take() else { return false };
    shared.popover_closed = Some(Instant::now());
    // From here the window may be the one being updated, so it is removed right after.
    cx.defer(move |cx| drop(popover.update(cx, |_, window, _| window.remove_window())));
    true
}

fn open_popover(anchor: Anchor, cx: &mut App) {
    let wanted = size(px(360.), px(520.));
    let (display_id, bounds) = anchor.place(wanted, cx);
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        display_id,
        titlebar: None,
        kind: WindowKind::PopUp,
        is_movable: false,
        is_resizable: false,
        is_minimizable: false,
        app_id: Some(BUNDLE_ID.into()),
        ..Default::default()
    };
    show(options, true, cx);
}

pub fn open_window(cx: &mut App) {
    close_popover(cx);
    if let Some(window) = cx.global::<Shared>().window
        && window.update(cx, |_, window, _| window.activate_window()).is_ok()
    {
        cx.activate(true);
        return;
    }
    // A full window belongs in the Dock and the app switcher; the tray icon alone doesn't.
    #[cfg(target_os = "macos")]
    cx.set_activation_policy(gpui::ActivationPolicy::Regular);
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::centered(None, size(px(760.), px(640.)), cx))),
        titlebar: Some(TitlebarOptions { title: Some(APP_NAME.into()), ..Default::default() }),
        window_min_size: Some(size(px(560.), px(420.))),
        app_id: Some(BUNDLE_ID.into()),
        ..Default::default()
    };
    show(options, false, cx);
}

/// The full window is going away; only the tray icon remains.
pub fn window_closed(cx: &mut App) {
    cx.global_mut::<Shared>().window = None;
    #[cfg(target_os = "macos")]
    cx.set_activation_policy(gpui::ActivationPolicy::Accessory);
}

fn show(options: WindowOptions, compact: bool, cx: &mut App) {
    let opening = cx.open_window(options, move |window, cx| {
        let panel =
            cx.new(|cx| Panel::new(compact, std::mem::take(&mut cx.global_mut::<Shared>().first_page), window, cx));
        if !compact {
            window.on_window_should_close(cx, |_, cx| {
                window_closed(cx);
                true
            });
        }
        panel
    });
    cx.spawn(async move |cx| match opening.await {
        Ok(window) => cx.update(|cx| {
            let shared = cx.global_mut::<Shared>();
            let place = if compact { &mut shared.popover } else { &mut shared.window };
            *place = Some(window.into());
            cx.activate(true);
        }),
        Err(e) => log::error!("Couldn't open the window: {e}"),
    })
    .detach();
}

/// Finishes conversions in progress, then quits.
pub fn quit(cx: &mut App) {
    let engine = cx.global::<Shared>().engine.clone();
    let stopping = cx.background_executor().spawn(async move { engine.stop() });
    cx.spawn(async move |cx| {
        stopping.await;
        cx.update(|cx| cx.quit());
    })
    .detach();
}
