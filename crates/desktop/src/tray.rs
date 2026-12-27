//! The icon in the menu bar (macOS) or notification area (Windows, Linux).

use anyhow::Result;
use dropfold_engine::about::APP_NAME;
use dropfold_engine::engine::State;
use futures_channel::mpsc::UnboundedSender;
use gpui::{App, Bounds, DisplayId, Pixels, Size, point, px};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

use crate::Event;

const ICON: &[u8] = include_bytes!("../../../assets/tray.png");
/// Space between the panel and the icon or the edge of the screen.
const GAP: f32 = 6.;

pub struct Tray {
    icon: TrayIcon,
}

/// Where the tray icon is, in physical pixels of the whole desktop, when known.
#[derive(Clone, Copy, Debug, Default)]
#[cfg_attr(target_os = "macos", expect(dead_code, reason = "macOS is asked directly, which also names the screen"))]
pub struct Anchor(Option<(f64, f64)>);

fn image(faded: bool) -> Result<Icon> {
    let mut reader = png::Decoder::new(std::io::Cursor::new(ICON)).read_info()?;
    let mut pixels = vec![0; reader.output_buffer_size().unwrap_or_default()];
    let info = reader.next_frame(&mut pixels)?;
    for pixel in pixels.as_chunks_mut::<4>().0 {
        if !cfg!(target_os = "macos") {
            // macOS colours the icon itself. Elsewhere this green reads on light and dark bars.
            pixel[..3].copy_from_slice(&[0x19, 0xb3, 0x99]);
        }
        if faded {
            pixel[3] /= 3;
        }
    }
    Ok(Icon::from_rgba(pixels, info.width, info.height)?)
}

fn set_image(icon: &TrayIcon, faded: bool) -> Result<()> {
    let image = Some(image(faded)?);
    #[cfg(target_os = "macos")]
    icon.set_icon_templated(image)?;
    #[cfg(not(target_os = "macos"))]
    icon.set_icon(image)?;
    Ok(())
}

impl Tray {
    pub fn new(events: UnboundedSender<Event>) -> Result<Self> {
        let icon = TrayIconBuilder::new().with_tooltip(APP_NAME).build()?;
        set_image(&icon, false)?;
        TrayIconEvent::set_event_handler(Some(move |event| {
            if let TrayIconEvent::Click {
                rect,
                button: MouseButton::Left | MouseButton::Right,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                let known = rect.size.width > 0;
                let middle = rect.position.x + f64::from(rect.size.width) / 2.;
                let anchor = Anchor(known.then_some((middle, rect.position.y)));
                // Sending fails only while the app is quitting.
                drop(events.unbounded_send(Event::TrayClicked(anchor)));
            }
        }));
        Ok(Self { icon })
    }

    /// Fades the icon while nothing is being converted.
    pub fn show(&self, state: &State) {
        let active = matches!(state, State::Running | State::Starting);
        let result = set_image(&self.icon, !active);
        if let Err(e) =
            result.and_then(|()| Ok(self.icon.set_tooltip(Some(format!("{APP_NAME}: {}", state.describe())))?))
        {
            log::warn!("Couldn't update the tray icon: {e}");
        }
    }

    /// The screen the icon is on, and the icon's middle, in the screen's own coordinates.
    #[cfg(target_os = "macos")]
    fn on_screen(&self) -> Option<(u32, f64)> {
        use objc2_foundation::{MainThreadMarker, NSNumber, NSString};
        let window = self.icon.ns_status_item()?.button(MainThreadMarker::new()?)?.window()?;
        let screen = window.screen()?;
        let number = screen.deviceDescription().objectForKey(&NSString::from_str("NSScreenNumber"))?;
        let id = number.downcast::<NSNumber>().ok()?.unsignedIntValue();
        let frame = window.frame();
        Some((id, frame.origin.x + frame.size.width / 2. - screen.frame().origin.x))
    }
}

#[cfg(windows)]
fn scale() -> f64 {
    // SAFETY: no arguments, no preconditions.
    f64::from(unsafe { windows_sys::Win32::UI::HiDpi::GetDpiForSystem() }) / 96.
}

impl Anchor {
    /// Next to the icon; in the corner where trays usually are when its place isn't known.
    pub fn place(self, wanted: Size<Pixels>, cx: &App) -> (Option<DisplayId>, Bounds<Pixels>) {
        #[allow(unused_mut)]
        let mut display = cx.primary_display();
        #[allow(unused_mut)]
        let mut middle: Option<f32> = None;
        #[allow(unused_mut)]
        let mut at_bottom = cfg!(windows);
        #[cfg(target_os = "macos")]
        if let Some((id, x)) = cx.global::<crate::Shared>().tray.as_ref().and_then(Tray::on_screen) {
            middle = Some(x as f32);
            display = cx.displays().into_iter().find(|d| u64::from(d.id()) == u64::from(id)).or(display);
        }
        #[cfg(windows)]
        if let Some((x, _)) = self.0 {
            middle = Some((x / scale()) as f32);
        }
        #[cfg(target_os = "linux")]
        if let (Some((x, top)), Some(display)) = (self.0, &display) {
            middle = Some(x as f32);
            at_bottom = px(top as f32) > display.bounds().size.height / 2.;
        }
        let Some(display) = display else { return (None, Bounds::new(point(px(0.), px(0.)), wanted)) };
        let area = display.visible_bounds();
        let gap = px(GAP);
        let right = area.right() - wanted.width - gap;
        let x = middle.map_or(right, |m| (px(m) - wanted.width / 2.).min(right).max(area.left() + gap));
        let y = if at_bottom { area.bottom() - wanted.height - gap } else { area.top() + gap };
        (Some(display.id()), Bounds::new(point(x, y), wanted))
    }
}
