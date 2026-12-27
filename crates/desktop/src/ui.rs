//! Everything the user sees. The panel and the full window are the same view; the full window
//! has room for every setting, the panel shows what is needed often.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use dropfold_core::activity::{Item, Status};
use dropfold_core::documents::{CODE_EXTENSIONS, LEGACY_EXTENSIONS, MARKDOWN_EXTENSIONS};
use dropfold_core::naming::human_size;
use dropfold_core::settings::{Color as ColorSetting, Effort, Format, Images, Metadata, Settings};
use dropfold_engine::about::{APP_NAME, AUTHOR, CONTACT_EMAIL, REPOSITORY, VERSION, WEBSITE, inquiry_link};
use dropfold_engine::engine::{Engine, State};
use dropfold_engine::plugins::{InstallError, PERMISSIONS, Plugin, Setting, SettingKind, Status as PluginStatus};
use dropfold_engine::{login, updates};
use dropfold_sync::{Device, Pairing, Presence};
use gpui::{
    AnyElement, App, Context, Div, ExternalPaths, FocusHandle, Hsla, KeyBinding, PathPromptOptions, PromptLevel,
    Rgba, SharedString, Stateful, Window, WindowAppearance, actions, div, prelude::*, px, relative, rgb, rgba,
};
use serde_json::{Value, json};

use crate::{Shared, close_popover, open_window, quit, sync_login, window_closed};

actions!(dropfold, [Close, Quit]);

pub fn bind_keys(cx: &mut App) {
    let (close, quit_app) = if cfg!(target_os = "macos") { ("cmd-w", "cmd-q") } else { ("ctrl-w", "ctrl-q") };
    cx.bind_keys([
        KeyBinding::new("escape", Close, None),
        KeyBinding::new(close, Close, None),
        KeyBinding::new(quit_app, Quit, None),
    ]);
    cx.on_action(|_: &Quit, cx| quit(cx));
}

#[derive(Clone, Copy, Default, PartialEq)]
pub enum Tab {
    #[default]
    Activity,
    Images,
    Documents,
    Devices,
    General,
    Plugins,
    About,
}

impl Tab {
    const ALL: [(Self, &str); 7] = [
        (Self::Activity, "Activity"),
        (Self::Images, "Images"),
        (Self::Documents, "Documents"),
        (Self::Devices, "Devices"),
        (Self::General, "General"),
        (Self::Plugins, "Plugins"),
        (Self::About, "About"),
    ];

    /// The page with this name; the first one if there is none.
    pub fn named(name: &str) -> Self {
        Self::ALL
            .into_iter()
            .find(|(_, label)| label.eq_ignore_ascii_case(name))
            .map_or(Self::Activity, |(tab, _)| tab)
    }
}

#[derive(Clone, Copy)]
struct Theme {
    background: Rgba,
    surface: Rgba,
    control: Rgba,
    line: Rgba,
    text: Rgba,
    muted: Rgba,
    accent: Rgba,
    danger: Rgba,
}

impl Theme {
    fn of(window: &Window) -> Self {
        let dark = matches!(window.appearance(), WindowAppearance::Dark | WindowAppearance::VibrantDark);
        if dark {
            Self {
                background: rgb(0x1b1f1f),
                surface: rgb(0x252b2a),
                control: rgb(0x36403e),
                line: rgba(0xffffff14),
                text: rgb(0xeef3f2),
                muted: rgb(0xa0adaa),
                accent: rgb(0x2ccfb3),
                danger: rgb(0xff8a7a),
            }
        } else {
            Self {
                background: rgb(0xf4f7f6),
                surface: rgb(0xffffff),
                control: rgb(0xe3eae8),
                line: rgba(0x0000001a),
                text: rgb(0x14211f),
                muted: rgb(0x566662),
                accent: rgb(0x0b7f6c),
                danger: rgb(0xb3321f),
            }
        }
    }

    /// Text on the accent colour.
    fn on_accent(self) -> Rgba {
        if self.background == rgb(0x1b1f1f) { rgb(0x06231e) } else { rgb(0xffffff) }
    }
}

pub struct Panel {
    compact: bool,
    tab: Tab,
    filter: Option<Status>,
    message: Option<SharedString>,
    comparison: Vec<(Format, u64)>,
    focus: FocusHandle,
    /// The address of a device that isn't found by itself, as typed so far.
    address: String,
    address_focus: FocusHandle,
}

type Change = Box<dyn Fn(&mut Panel, &mut Window, &mut Context<Panel>)>;

fn save(patch: Value) -> Change {
    Box::new(move |panel, _, cx| panel.save(patch.clone(), cx))
}

impl Panel {
    pub fn new(compact: bool, tab: Tab, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        cx.observe_window_appearance(window, |_, _, cx| cx.notify()).detach();
        if compact {
            // Like a menu, the panel goes away when the user clicks elsewhere.
            let mut was_active = false;
            cx.observe_window_activation(window, move |_, window, cx| {
                if window.is_window_active() {
                    was_active = true;
                } else if was_active {
                    close_popover(cx);
                }
            })
            .detach();
        }
        let address_focus = cx.focus_handle();
        let (message, comparison, address) = (None, Vec::new(), String::new());
        Self { compact, tab, filter: None, message, comparison, focus, address, address_focus }
    }

    /// Runs something that may take a while away from the interface, then shows its message.
    fn background(
        &self,
        cx: &mut Context<Self>,
        work: impl FnOnce(&Engine) -> Result<Option<String>, String> + Send + 'static,
    ) {
        let engine = cx.global::<Shared>().engine.clone();
        let task = cx.background_executor().spawn(async move { work(&engine) });
        cx.spawn(async move |panel, cx| {
            let result = task.await;
            // Fails only when the window has been closed meanwhile.
            let _ = panel.update(cx, |panel, cx| {
                panel.message = match result {
                    Ok(message) => message.map(Into::into),
                    Err(message) => Some(message.into()),
                };
                cx.notify();
            });
        })
        .detach();
    }

    fn save(&self, patch: Value, cx: &mut Context<Self>) {
        self.background(cx, move |engine| {
            engine.update_settings(&patch).map_err(|e| e.to_string())?;
            if patch["general"].get("launch_at_login").is_some() {
                sync_login(engine);
            }
            Ok(None)
        });
    }

    fn choose(
        &self,
        directories: bool,
        multiple: bool,
        cx: &mut Context<Self>,
        then: impl FnOnce(&mut Self, Vec<PathBuf>, &mut Context<Self>) + 'static,
    ) {
        let options = PathPromptOptions { files: !directories, directories, multiple, prompt: None };
        let answer = cx.prompt_for_paths(options);
        cx.spawn(async move |panel, cx| {
            let result = answer.await;
            // Fails only when the window has been closed meanwhile.
            let _ = panel.update(cx, |panel, cx| match result {
                Ok(Ok(Some(paths))) => then(panel, paths, cx),
                Ok(Err(e)) => {
                    panel.message = Some(format!("Couldn't open the file chooser: {e}").into());
                    cx.notify();
                }
                _ => {}
            });
        })
        .detach();
    }

    fn convert(&self, files: Vec<PathBuf>, cx: &mut Context<Self>) {
        self.background(cx, move |engine| {
            if engine.settings().general.paused {
                return Err("Resume first to convert files".into());
            }
            match engine.convert(&files) {
                0 => Err("None of these files can be converted".into()),
                n if n < files.len() => Ok(Some(format!("Converting {n}; {} can't be converted", files.len() - n))),
                _ => Ok(None),
            }
        });
    }

    fn confirm(
        &self,
        question: &str,
        detail: &str,
        action: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
        then: impl FnOnce(&mut Self, &mut Context<Self>) + 'static,
    ) {
        let answer = window.prompt(PromptLevel::Warning, question, Some(detail), &[action, "Cancel"], cx);
        cx.spawn(async move |panel, cx| {
            if answer.await == Ok(0) {
                // Fails only when the window has been closed meanwhile.
                let _ = panel.update(cx, then);
            }
        })
        .detach();
    }
}

// Building blocks ---------------------------------------------------------

fn button(id: impl Into<SharedString>, label: impl Into<SharedString>, t: Theme) -> Stateful<Div> {
    div()
        .id(id.into())
        .px_3()
        .py_1()
        .rounded_md()
        .bg(t.control)
        .text_sm()
        .cursor_pointer()
        .whitespace_nowrap()
        .hover(|s| s.opacity(0.85))
        .active(|s| s.opacity(0.7))
        .child(label.into())
}

fn primary(id: impl Into<SharedString>, label: impl Into<SharedString>, t: Theme) -> Stateful<Div> {
    button(id, label, t).bg(t.accent).text_color(t.on_accent())
}

fn card(t: Theme) -> Div {
    div().flex().flex_col().flex_none().rounded_lg().bg(t.surface).border_1().border_color(t.line).px_3().py_1()
}

fn row(title: &str, hint: impl Into<SharedString>, t: Theme, control: impl IntoElement) -> Div {
    let hint = hint.into();
    div()
        .flex()
        .items_center()
        .justify_between()
        .gap_3()
        .py_2()
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(div().text_sm().child(title.to_owned()))
                .when(!hint.is_empty(), |d| d.child(div().text_xs().text_color(t.muted).child(hint))),
        )
        .child(control)
}

fn chips(items: impl IntoIterator<Item = String>, t: Theme) -> Div {
    let chip = |text| div().px_2().rounded_sm().bg(t.control).text_xs().child(text);
    div().flex().flex_wrap().gap_1().py_2().children(items.into_iter().map(chip))
}

impl Panel {
    fn switch(id: &'static str, on: bool, t: Theme, cx: &mut Context<Self>, change: Change) -> Stateful<Div> {
        let knob = div().size(px(16.)).rounded_full().bg(rgb(0xffffff));
        div()
            .id(id)
            .flex()
            .flex_none()
            .w(px(36.))
            .h(px(20.))
            .p(px(2.))
            .rounded_full()
            .cursor_pointer()
            .bg(if on { t.accent } else { t.muted })
            .when(on, |d| d.justify_end())
            .child(knob)
            .on_click(cx.listener(move |panel, _, window, cx| change(panel, window, cx)))
    }

    fn setting(
        section: &'static str,
        key: &'static str,
        title: &str,
        hint: &'static str,
        on: bool,
        t: Theme,
        cx: &mut Context<Self>,
    ) -> Div {
        row(title, hint, t, Self::switch(key, on, t, cx, save(json!({section: {key: !on}}))))
    }

    /// A few exclusive choices; the setting takes the chosen value.
    fn choice<V: PartialEq + Clone + serde::Serialize>(
        section: &'static str,
        key: &'static str,
        options: &[(V, &'static str)],
        current: &V,
        t: Theme,
        cx: &mut Context<Self>,
    ) -> Div {
        let options = options.iter().enumerate().map(|(index, (value, label))| {
            let chosen = value == current;
            let change = save(json!({section: {key: value}}));
            div()
                .id((key, index))
                .px_2()
                .py(px(2.))
                .rounded_sm()
                .text_xs()
                .cursor_pointer()
                .whitespace_nowrap()
                .when(chosen, |d| d.bg(t.accent).text_color(t.on_accent()))
                .child(*label)
                .on_click(cx.listener(move |panel, _, window, cx| change(panel, window, cx)))
        });
        div().flex().flex_none().flex_wrap().gap(px(2.)).p(px(2.)).rounded_md().bg(t.control).children(options)
    }

    /// A number with buttons to lower and raise it.
    fn number(
        section: &'static str,
        key: &'static str,
        value: u32,
        step: u32,
        limits: (u32, u32),
        t: Theme,
        cx: &mut Context<Self>,
    ) -> Div {
        let side = |label: &'static str, target: u32| {
            let change = save(json!({section: {key: target.clamp(limits.0, limits.1)}}));
            button(format!("{key}{label}"), label, t)
                .px_2()
                .on_click(cx.listener(move |panel, _, window, cx| change(panel, window, cx)))
        };
        let (less, more) = (side("−", value.saturating_sub(step)), side("+", value.saturating_add(step)));
        let number = div().w(px(36.)).text_center().text_sm().child(value.to_string());
        div().flex().flex_none().items_center().child(less).child(number).child(more)
    }
}

// Pages -------------------------------------------------------------------

impl Panel {
    fn header(&self, engine: &Engine, t: Theme, cx: &mut Context<Self>) -> Div {
        let state = engine.state();
        let busy = engine.activity.stats().busy;
        let paused = state == State::Paused;
        let dot: Rgba = match state {
            State::Running | State::Starting => t.accent,
            State::Paused | State::Stopped => t.muted,
            _ => t.danger,
        };
        let title = match busy {
            0 => state.describe(),
            1 => "Converting 1 file…".into(),
            n => format!("Converting {n} files…"),
        };
        let folder = engine.watch_folder();
        let toggle = if paused { primary("pause", "Resume", t) } else { button("pause", "Pause", t) };
        let toggle = toggle.on_click(cx.listener(move |panel, _, _, cx| {
            panel.background(cx, move |engine| engine.set_paused(!paused).map(|()| None).map_err(|e| e.to_string()));
        }));
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap_3()
            .child(div().size(px(10.)).flex_none().rounded_full().bg(dot))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(div().font_weight(gpui::FontWeight::SEMIBOLD).truncate().child(title))
                    .child(
                        div()
                            .id("watch-folder")
                            .text_xs()
                            .text_color(t.muted)
                            .truncate()
                            .cursor_pointer()
                            .child(short(&folder))
                            .on_click(move |_, _, cx| cx.open_with_system(&folder)),
                    ),
            )
            .child(toggle)
    }

    fn stats(engine: &Engine, t: Theme) -> Div {
        let stats = engine.activity.stats();
        let tile = |label: &'static str, value: String| {
            card(t)
                .flex_1()
                .py_2()
                .child(div().text_xs().text_color(t.muted).child(label))
                .child(div().text_lg().font_weight(gpui::FontWeight::SEMIBOLD).child(value))
        };
        div()
            .flex()
            .flex_none()
            .gap_2()
            .child(tile("Files today", stats.today.files.to_string()))
            .child(tile("Saved today", human_size(stats.today.saved())))
            .child(tile("Saved in all", human_size(stats.total.saved())))
    }

    fn activity(&self, engine: &Engine, t: Theme, cx: &mut Context<Self>) -> AnyElement {
        let drop = div()
            .id("drop")
            .flex_none()
            .p_3()
            .rounded_lg()
            .border_1()
            .border_dashed()
            .border_color(t.muted)
            .text_sm()
            .text_center()
            .cursor_pointer()
            .child("Drop files here, or click to choose")
            .drag_over::<ExternalPaths>(move |s, _, _, _| s.bg(t.control).border_color(t.accent))
            .on_drop(cx.listener(|panel, files: &ExternalPaths, _, cx| panel.convert(files.paths().to_vec(), cx)))
            .on_click(
                cx.listener(|panel, _, _, cx| panel.choose(false, true, cx, |p, files, cx| p.convert(files, cx))),
            );
        let output = engine.output_folder();
        let items: Vec<_> = engine.activity.recent(if self.compact { 30 } else { 200 });
        let shown: Vec<_> = items
            .into_iter()
            .filter(|i| self.filter.is_none_or(|f| f == i.status))
            .map(|i| entry(i, &output, t))
            .collect();
        let empty = shown.is_empty().then(|| {
            let text = if self.filter.is_some() { "Nothing here" } else { "Converted files will show up here" };
            div().py_6().text_center().text_sm().text_color(t.muted).child(text)
        });
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(Self::stats(engine, t))
            .child(drop)
            .when(!self.compact, |d| d.child(self.filters(t, cx)))
            .child(card(t).children(shown).children(empty))
            .into_any_element()
    }

    fn filters(&self, t: Theme, cx: &mut Context<Self>) -> Div {
        let options = [
            (None, "All"),
            (Some(Status::Done), "Done"),
            (Some(Status::Skipped), "Skipped"),
            (Some(Status::Failed), "Failed"),
        ];
        div().flex().gap_1().children(options.into_iter().map(|(filter, label)| {
            let chosen = self.filter == filter;
            button(label, label, t).when(chosen, |d| d.bg(t.accent).text_color(t.on_accent())).on_click(cx.listener(
                move |panel, _, _, cx| {
                    panel.filter = filter;
                    cx.notify();
                },
            ))
        }))
    }

    fn images(&self, s: &Images, t: Theme, cx: &mut Context<Self>) -> AnyElement {
        let formats =
            [(Format::Auto, "Auto"), (Format::Webp, "WebP"), (Format::Avif, "AVIF"), (Format::Jpeg, "JPEG")];
        let help = match s.format {
            Format::Auto => "Tries every format and keeps the smallest",
            Format::Webp => "Small, and opens in every current browser",
            Format::Avif => "Smallest photos; some older apps can't open it",
            Format::Jpeg => "Opens everywhere, but files are larger",
        };
        let uses = |format| s.format == format || s.format == Format::Auto;
        let mut quality = Vec::new();
        let mut add = |shown: bool, title: &'static str, hint, key, value| {
            if shown {
                quality.push(row(title, hint, t, Self::number("images", key, value, 5, (1, 100), t, cx)));
            }
        };
        add(uses(Format::Webp), "WebP quality", "75 to 85 looks like the original", "webp_quality", s.webp_quality);
        add(uses(Format::Avif), "AVIF quality", "50 to 65 matches WebP at 80", "avif_quality", s.avif_quality);
        add(uses(Format::Jpeg), "JPEG quality", "80 to 85 suits most photos", "jpeg_quality", s.jpeg_quality);

        let efforts = [(Effort::Fast, "Fast"), (Effort::Balanced, "Balanced"), (Effort::Best, "Smallest")];
        let targets = [(0, "Off"), (100, "100 KB"), (200, "200 KB"), (500, "500 KB"), (1000, "1 MB")];
        let sizes = [(0, "Original"), (3840, "3840"), (2560, "2560"), (1920, "1920"), (1280, "1280"), (800, "800")];
        let metadata =
            [(Metadata::Keep, "Keep"), (Metadata::NoLocation, "Remove location"), (Metadata::Strip, "Remove all")];
        let colors = [(ColorSetting::Keep, "Keep"), (ColorSetting::Srgb, "Convert to sRGB")];
        let widths = [320, 480, 640, 800, 1024, 1280, 1600, 1920].map(|width| {
            let on = s.responsive_widths.contains(&width);
            let mut new: Vec<_> = s.responsive_widths.iter().copied().filter(|w| *w != width).collect();
            if !on {
                new.push(width);
            }
            let change = save(json!({"images": {"responsive_widths": new}}));
            button(format!("w{width}"), width.to_string(), t)
                .px_2()
                .text_xs()
                .when(on, |d| d.bg(t.accent).text_color(t.on_accent()))
                .on_click(cx.listener(move |panel, _, window, cx| change(panel, window, cx)))
        });
        let mut switch = |key, title, hint, on| Self::setting("images", key, title, hint, on, t, cx);
        let on = switch("enabled", "Convert images", "HEIC, JPEG, PNG, TIFF, GIF, BMP, WebP and AVIF", s.enabled);
        let lossless =
            switch("png_lossless", "Lossless PNG graphics", "Exact copies of screenshots and logos", s.png_lossless);
        let progressive =
            switch("jpeg_progressive", "Progressive JPEG", "Loads blurry, then sharpens", s.jpeg_progressive);
        let larger =
            switch("skip_if_larger", "Skip if the result is larger", "HEIC is always converted", s.skip_if_larger);
        let seo = switch(
            "seo_filenames",
            "Web-friendly names",
            "“Beach Day.HEIC” becomes “beach-day.webp”",
            s.seo_filenames,
        );
        let fallback = switch("jpeg_fallback", "Also save a JPEG", "For email and older apps", s.jpeg_fallback);
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                card(t)
                    .child(on)
                    .child(row("Format", help, t, Self::choice("images", "format", &formats, &s.format, t, cx)))
                    .children(quality)
                    .child(row(
                        "Effort",
                        "More effort is slower",
                        t,
                        Self::choice("images", "effort", &efforts, &s.effort, t, cx),
                    ))
                    .when(uses(Format::Webp), |d| d.child(lossless))
                    .when(uses(Format::Jpeg), |d| d.child(progressive)),
            )
            .child(
                card(t)
                    .child(row(
                        "Target file size",
                        "Lowers the quality, then the dimensions, until it fits",
                        t,
                        Self::choice("images", "target_size_kb", &targets, &s.target_size_kb, t, cx),
                    ))
                    .child(row(
                        "Longest edge",
                        "In pixels",
                        t,
                        Self::choice("images", "max_dimension", &sizes, &s.max_dimension, t, cx),
                    ))
                    .child(row("Smaller copies", "Extra widths for responsive pages", t, div()))
                    .child(div().flex().flex_wrap().gap_1().pb_2().children(widths))
                    .child(larger),
            )
            .child(
                card(t)
                    .child(row(
                        "Photo details",
                        "Date, camera and location",
                        t,
                        Self::choice("images", "metadata", &metadata, &s.metadata, t, cx),
                    ))
                    .child(row(
                        "Colour profile",
                        "sRGB looks the same on every screen",
                        t,
                        Self::choice("images", "color", &colors, &s.color, t, cx),
                    ))
                    .child(seo)
                    .child(fallback),
            )
            .child(self.compare(t, cx))
            .child(reset("images", "Reset image settings", t, cx))
            .into_any_element()
    }

    fn compare(&self, t: Theme, cx: &mut Context<Self>) -> Div {
        let choose = button("compare", "Choose an image…", t).on_click(cx.listener(|panel, _, _, cx| {
            panel.choose(false, false, cx, |panel, files, cx| {
                panel.message = Some("Comparing…".into());
                let engine = cx.global::<Shared>().engine.clone();
                let task = cx.background_executor().spawn(async move { engine.compare(&files[0]) });
                cx.spawn(async move |panel, cx| {
                    let result = task.await;
                    // Fails only when the window has been closed meanwhile.
                    let _ = panel.update(cx, |panel, cx| {
                        panel.message = result.as_ref().err().map(|e| e.clone().into());
                        panel.comparison = result.unwrap_or_default();
                        cx.notify();
                    });
                })
                .detach();
                cx.notify();
            });
        }));
        let largest = self.comparison.iter().map(|(_, size)| *size).max().unwrap_or(1).max(1);
        let bars = self.comparison.iter().map(|(format, size)| {
            let label = match format {
                Format::Webp => "WebP",
                Format::Avif => "AVIF",
                Format::Jpeg => "JPEG",
                Format::Auto => "Auto",
            };
            let bar = div().h(px(8.)).rounded_full().bg(t.accent).w(relative(*size as f32 / largest as f32));
            div()
                .flex()
                .items_center()
                .gap_2()
                .py_1()
                .text_xs()
                .child(div().w(px(40.)).child(label))
                .child(div().flex_1().child(bar))
                .child(div().w(px(60.)).text_right().child(human_size(*size)))
        });
        card(t)
            .child(row("Compare formats", "How big would one image be? Nothing is saved", t, choose))
            .children(bars)
    }

    fn documents(s: &Settings, t: Theme, cx: &mut Context<Self>) -> AnyElement {
        let sizes = [(10, "10 MB"), (25, "25 MB"), (50, "50 MB"), (100, "100 MB"), (250, "250 MB"), (500, "500 MB")];
        let dotted = |list: &[&str]| list.iter().map(|e| format!(".{e}")).collect::<Vec<_>>();
        let on = s.documents.enabled;
        let heading = |text: &'static str| div().pt_2().text_xs().text_color(t.muted).child(text);
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                card(t)
                    .child(Self::setting(
                        "documents",
                        "enabled",
                        "Convert documents",
                        "To Markdown: plain text that opens anywhere",
                        on,
                        t,
                        cx,
                    ))
                    .child(row(
                        "Largest document",
                        "Bigger files are skipped",
                        t,
                        Self::choice("documents", "max_size_mb", &sizes, &s.documents.max_size_mb, t, cx),
                    )),
            )
            .child(
                card(t)
                    .child(heading("Office, PDF and web"))
                    .child(chips(dotted(&MARKDOWN_EXTENSIONS), t))
                    .when(cfg!(target_os = "macos"), |d| {
                        d.child(heading("Older formats")).child(chips(dotted(&LEGACY_EXTENSIONS), t))
                    })
                    .child(heading("Code and data, kept as a code block"))
                    .child(chips(CODE_EXTENSIONS.iter().map(|(e, _)| format!(".{e}")), t)),
            )
            .into_any_element()
    }

    fn devices(&self, engine: &Engine, t: Theme, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let Some(status) = engine.devices().map(dropfold_sync::Devices::status) else {
            let text = "Another copy of Dropfold is running and looks after your devices.";
            return card(t).py_4().text_sm().text_color(t.muted).child(text).into_any_element();
        };
        let act = |id: &'static str, label: &'static str, main: bool, act: fn(&dropfold_sync::Devices)| {
            let button = if main { primary(id, label, t) } else { button(id, label, t) };
            button.on_click(cx.listener(move |panel, _, _, cx| {
                panel.background(cx, move |engine| {
                    if let Some(devices) = engine.devices() {
                        act(devices);
                    }
                    Ok(None)
                });
            }))
        };
        let pairing = match &status.pairing {
            Pairing::Closed => card(t).child(row(
                "Your other computers and phones",
                "They must be on the same network as this one",
                t,
                act("add-device", "Add a device", true, dropfold_sync::Devices::open_pairing),
            )),
            Pairing::Open => {
                let place = status.address.as_ref().map_or(String::new(), |a| format!(" Its address is {a}."));
                let hint = format!(
                    "On the other device, open Devices and choose Add a device. This one is called {}.{place}",
                    status.name
                );
                let nearby: Vec<_> = status
                    .nearby
                    .iter()
                    .map(|device| {
                        let id = device.id.clone();
                        let pair =
                            primary(format!("pair-{id}"), "Pair", t).on_click(cx.listener(move |panel, _, _, cx| {
                                let id = id.clone();
                                panel.background(cx, move |engine| {
                                    if let Some(devices) = engine.devices() {
                                        devices.pair(&id);
                                    }
                                    Ok(None)
                                });
                            }));
                        row(&device.name, "", t, pair)
                    })
                    .collect();
                let cancel = act("cancel-pairing", "Cancel", false, dropfold_sync::Devices::close_pairing);
                card(t).child(row("Looking for devices…", hint, t, cancel)).children(nearby).child(row(
                    "Not listed?",
                    "Enter the address that the other device shows",
                    t,
                    self.address_field(t, window, cx),
                ))
            }
            Pairing::Calling => card(t).child(row(
                "Connecting…",
                "",
                t,
                act("cancel-pairing", "Cancel", false, dropfold_sync::Devices::close_pairing),
            )),
            Pairing::Asking { name, code, answered } => {
                let question = if *answered {
                    format!("Waiting for {name}…")
                } else {
                    format!("Does {name} show the same number?")
                };
                let number = div()
                    .py_2()
                    .text_center()
                    .text_size(px(34.))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .child(code.clone());
                let answers = div()
                    .flex()
                    .justify_center()
                    .gap_2()
                    .py_2()
                    .child(act("code-differs", "No", false, |d| d.answer_pairing(false)))
                    .child(act("code-matches", "Yes, pair", true, |d| d.answer_pairing(true)));
                card(t)
                    .py_3()
                    .child(div().text_center().text_sm().child(question))
                    .child(number)
                    .when(!answered, |d| d.child(answers))
            }
        };
        let notice = status.notice.clone().map(|text| card(t).py_2().text_sm().child(text));
        let list: Vec<_> = status.devices.iter().map(|device| Self::device(device, t, cx)).collect();
        let share = |id, on: bool, files: bool, settings: bool, cx: &mut Context<Self>| {
            let change: Change = Box::new(move |panel, _, cx| {
                panel.background(cx, move |engine| {
                    let Some(devices) = engine.devices() else { return Ok(None) };
                    devices.set_sharing(files, settings).map(|()| None).map_err(|e| e.to_string())
                });
            });
            Self::switch(id, on, t, cx, change)
        };
        let (files, settings) = (status.share_files, status.share_settings);
        let options = card(t)
            .child(row(
                "Share new results",
                "What one device converts appears in the results folder of the others",
                t,
                share("share-files", files, !files, settings, cx),
            ))
            .child(row(
                "Same conversion settings",
                "Images and Documents settings; the latest change wins",
                t,
                share("share-settings", settings, files, !settings, cx),
            ));
        let about = "Devices send files directly to each other, encrypted, and only on your own network. There is no server \
                     and no account. Originals are never sent, and deleting a file here doesn't delete it elsewhere.";
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(pairing)
            .children(notice)
            .when(!list.is_empty(), |d| d.child(card(t).children(list)).child(options))
            .child(card(t).py_2().text_xs().text_color(t.muted).child(about))
            .into_any_element()
    }

    /// A field for addresses such as `192.168.1.20` or `192.168.1.20:47653`. GPUI has no text
    /// field, and numbers need only a small one.
    fn address_field(&self, t: Theme, window: &Window, cx: &mut Context<Self>) -> Div {
        let focused = self.address_focus.is_focused(window);
        let empty = self.address.is_empty();
        let text = match (empty, focused) {
            (true, false) => "192.168.1.20".to_owned(),
            (_, true) => format!("{}|", self.address),
            (_, false) => self.address.clone(),
        };
        let field = div()
            .id("address")
            .track_focus(&self.address_focus)
            .w(px(170.))
            .px_2()
            .py_1()
            .rounded_md()
            .border_1()
            .border_color(if focused { t.accent } else { t.line })
            .text_sm()
            .when(empty && !focused, |d| d.text_color(t.muted))
            .child(text)
            .on_click(cx.listener(|panel, _, window, cx| {
                panel.address_focus.focus(window, cx);
                cx.notify();
            }))
            .on_key_down(cx.listener(|panel, event: &gpui::KeyDownEvent, _, cx| {
                let key = &event.keystroke;
                let typed = match key.key.as_str() {
                    "enter" => return panel.connect(cx),
                    "backspace" => {
                        panel.address.pop();
                        String::new()
                    }
                    "v" if key.modifiers.secondary(cx) => {
                        cx.read_from_clipboard().and_then(|item| item.text()).unwrap_or_default()
                    }
                    _ => key.key_char.clone().unwrap_or_default(),
                };
                let fits = |c: &char| c.is_ascii_digit() || matches!(c, '.' | ':');
                panel.address.extend(typed.chars().filter(fits));
                // The longest one: 255.255.255.255:65535
                panel.address.truncate(21);
                cx.notify();
            }));
        let connect = button("connect", "Connect", t).on_click(cx.listener(|panel, _, _, cx| panel.connect(cx)));
        div().flex().gap_2().child(field).child(connect)
    }

    fn connect(&mut self, cx: &mut Context<Self>) {
        let address = self.address.clone();
        self.background(cx, move |engine| {
            engine.devices().map_or(Ok(None), |devices| devices.pair_address(&address).map(|()| None))
        });
    }

    fn device(device: &Device, t: Theme, cx: &mut Context<Self>) -> Div {
        let plural = if device.waiting == 1 { "" } else { "s" };
        let state = match device.presence {
            Presence::Syncing => "Syncing…".to_owned(),
            Presence::Nearby if device.waiting > 0 => format!("Nearby, {} file{plural} waiting", device.waiting),
            Presence::Nearby => "Up to date".into(),
            Presence::Away if device.waiting > 0 => format!("Not here now, {} file{plural} waiting", device.waiting),
            Presence::Away => "Not here now".into(),
        };
        let (key, name) = (device.key.clone(), device.name.clone());
        let remove =
            button(format!("remove-{key}"), "Remove…", t).on_click(cx.listener(move |panel, _, window, cx| {
                let key = key.clone();
                let detail =
                    "It no longer sends files here or gets any. Files that were shared stay on both devices.";
                panel.confirm(&format!("Remove {name}?"), detail, "Remove", window, cx, move |panel, cx| {
                    panel.background(cx, move |engine| {
                        let Some(devices) = engine.devices() else { return Ok(None) };
                        devices.remove(&key).map(|()| None).map_err(|e| e.to_string())
                    });
                });
            }));
        row(&device.name, device.problem.clone().unwrap_or(state), t, remove)
    }

    fn general(engine: &Engine, s: &Settings, t: Theme, cx: &mut Context<Self>) -> AnyElement {
        let folder = |key: &'static str, automatic: &'static str, cx: &mut Context<Self>| {
            let change =
                button(format!("change-{key}"), "Change…", t).on_click(cx.listener(move |panel, _, _, cx| {
                    panel.choose(true, false, cx, move |panel, folders, cx| {
                        panel.save(json!({"general": {key: folders[0].to_string_lossy()}}), cx);
                    });
                }));
            let default = json!({"general": {key: automatic}});
            let reset = button(format!("default-{key}"), "Default", t)
                .on_click(cx.listener(move |panel, _, _, cx| panel.save(default.clone(), cx)));
            div().flex().flex_none().gap_1().child(reset).child(change)
        };
        let g = &s.general;
        let defaults = dropfold_core::settings::General::default();
        // The default name is a constant, so it can be leaked into the closure's lifetime once.
        let output_default: &'static str = "airdrop-compress";
        debug_assert_eq!(defaults.output_folder, output_default);
        let folders = card(t)
            .child(row("Watched folder", short(&engine.watch_folder()), t, folder("watch_folder", "", cx)))
            .child(row("Results", short(&engine.output_folder()), t, folder("output_folder", output_default, cx)));
        let workers = [(1, "1"), (2, "2"), (3, "3"), (4, "4")];
        let mut switch = |key, title, hint, on| Self::setting("general", key, title, hint, on, t, cx);
        let downloads = cfg!(target_os = "macos").then(|| {
            switch(
                "skip_web_downloads",
                "Only AirDrop files",
                "Skips what browsers and apps download",
                g.skip_web_downloads,
            )
        });
        let notifications = switch("notifications", "Notifications", "One for each batch of files", g.notifications);
        let at_login =
            switch("launch_at_login", "Open at login", "Starts quietly, without a window", g.launch_at_login);
        let check = switch("check_for_updates", "Check for updates", "Once a day, on GitHub", g.check_for_updates);
        let scan = button("scan", "Convert now", t).on_click(cx.listener(|panel, _, _, cx| {
            panel.background(cx, |engine| match engine.convert_existing() {
                0 => Ok(Some("Nothing to convert".into())),
                n => Ok(Some(format!("Looking at {n} files"))),
            });
        }));
        let clear = button("clear", "Clear…", t).on_click(cx.listener(|panel, _, window, cx| {
            let detail = "Files converted before can then be converted again. Your files stay where they are.";
            panel.confirm("Clear the history?", detail, "Clear", window, cx, |panel, cx| {
                panel.background(cx, |engine| {
                    engine.history.clear().and_then(|()| engine.activity.clear()).map_err(|e| e.to_string())?;
                    Ok(Some("History cleared".into()))
                });
            });
        }));
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(folders)
            .child(card(t).children(downloads).child(notifications).child(at_login).child(check).child(row(
                "Files at the same time",
                "More is faster but uses more memory",
                t,
                Self::choice("general", "workers", &workers, &g.workers, t, cx),
            )))
            .child(
                card(t)
                    .child(row("Files already in the folder", "Those converted before are skipped", t, scan))
                    .child(row("History", format!("{} files remembered", engine.history.len()), t, clear)),
            )
            .child(reset("general", "Reset general settings", t, cx))
            .into_any_element()
    }

    fn plugins(engine: &Engine, s: &Settings, t: Theme, cx: &mut Context<Self>) -> AnyElement {
        let install = |id: &'static str, label: &'static str, folder: bool, cx: &mut Context<Self>| {
            button(id, label, t).on_click(cx.listener(move |panel, _, window, cx| {
                let window = window.window_handle();
                panel.choose(folder, false, cx, move |_, files, cx| {
                    let file = files[0].clone();
                    // The window may be gone by the time a file is chosen.
                    let panel = cx.entity();
                    cx.defer(move |cx| {
                        let _ = window.update(cx, |_, window, cx| {
                            panel.update(cx, |panel, cx| panel.install(file, false, window, cx));
                        });
                    });
                });
            }))
        };
        let list = engine.plugins.list();
        let folder = engine.plugins.folder().to_owned();
        let open = button("plugins-folder", "Open folder", t).on_click(move |_, _, cx| {
            if let Err(e) = std::fs::create_dir_all(&folder) {
                return log::error!("Couldn't create {}: {e}", folder.display());
            }
            cx.open_with_system(&folder);
        });
        let again = button("plugins-again", "Look again", t).on_click(cx.listener(|panel, _, _, cx| {
            panel.background(cx, |engine| {
                engine.plugins.discover();
                Ok(None)
            });
        }));
        let actions = div()
            .flex()
            .flex_wrap()
            .gap_2()
            .child(install("install-zip", "Install a zip…", false, cx))
            .child(install("install-folder", "Install a folder…", true, cx))
            .child(open)
            .child(again);
        let empty = list.is_empty().then(|| {
            card(t).py_4().text_sm().text_color(t.muted).child("No plugins yet. They add file types and conversions.")
        });
        let cards: Vec<_> = list.iter().map(|plugin| Self::plugin(plugin, s, t, cx)).collect();
        let safety = "Plugins are off until you turn them on. Each runs in a sandbox: it reads only the file it converts, \
                      and has no internet or other programs unless you allow them. If its files change, it is switched \
                      off until you approve it again.";
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(actions)
            .children(empty)
            .children(cards)
            .child(card(t).py_2().text_xs().text_color(t.muted).child(safety))
            .into_any_element()
    }

    fn plugin(plugin: &Arc<Plugin>, s: &Settings, t: Theme, cx: &mut Context<Self>) -> Div {
        let status = plugin.status(s);
        let folder = plugin.folder.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let target = plugin.clone();
        let remove =
            button(format!("remove-{folder}"), "Remove…", t).on_click(cx.listener(move |panel, _, window, cx| {
                let plugin = target.clone();
                panel.confirm(
                    "Remove this plugin?",
                    "Its settings go too.",
                    "Remove",
                    window,
                    cx,
                    move |panel, cx| {
                        panel.background(cx, move |engine| engine.remove_plugin(&plugin).map(|()| None));
                    },
                );
            }));
        let manifest = match &plugin.manifest {
            Ok(manifest) => manifest,
            Err(problem) => return card(t).child(row(&folder, problem.clone(), t, remove)),
        };
        let on = status == PluginStatus::On;
        let note = match &status {
            PluginStatus::On | PluginStatus::Off => manifest.description.clone(),
            PluginStatus::NeedsApproval => "Turn it on to approve it".into(),
            PluginStatus::Changed => "Its files changed. Turn it on to approve them".into(),
            PluginStatus::Unusable(reason) => reason.clone(),
        };
        let target = plugin.clone();
        let toggle: Change = Box::new(move |panel, window, cx| panel.toggle_plugin(target.clone(), !on, window, cx));
        let switch = Self::switch("plugin-on", on, t, cx, toggle);
        let usable = !matches!(status, PluginStatus::Unusable(_));
        let details = format!(
            "{} {}, {} to {}",
            manifest.author,
            manifest.version,
            manifest.file_types.join(" "),
            manifest.outputs.join(" ")
        );
        let values = plugin.values(s);
        let settings: Vec<_> = manifest
            .settings
            .iter()
            .map(|setting| Self::plugin_setting(plugin, setting, &values[&setting.key], t, cx))
            .collect();
        // Its own id keeps controls of different plugins apart.
        let named = div().id(SharedString::from(folder)).child(
            card(t)
                .child(row(&manifest.name, note, t, div().when(usable, |d| d.child(switch))))
                .when(on, |d| d.children(settings))
                .child(row("", details, t, remove)),
        );
        div().child(named)
    }

    fn plugin_setting(
        plugin: &Arc<Plugin>,
        setting: &Setting,
        value: &Value,
        t: Theme,
        cx: &mut Context<Self>,
    ) -> Div {
        let set = |value: Value| -> Change {
            let (plugin, key) = (plugin.clone(), setting.key.clone());
            Box::new(move |panel, _, cx| {
                let (plugin, key, value) = (plugin.clone(), key.clone(), value.clone());
                panel.background(cx, move |engine| engine.set_plugin_value(&plugin, &key, value).map(|()| None));
            })
        };
        let press = |label: &str, value: Value, chosen: bool| {
            let change = set(value);
            button(format!("{}-{label}", setting.key), label.to_owned(), t)
                .px_2()
                .when(chosen, |d| d.bg(t.accent).text_color(t.on_accent()))
                .on_click(cx.listener(move |panel, _, window, cx| change(panel, window, cx)))
        };
        let control = div().flex().flex_none().flex_wrap().items_center().gap_1();
        let control = match &setting.kind {
            SettingKind::Bool => {
                let on = value == true;
                control.child(press("On", true.into(), on)).child(press("Off", false.into(), !on))
            }
            SettingKind::Int { min, max } => {
                let number = value.as_i64().unwrap_or(0.clamp(*min, *max));
                let less = press("−", number.saturating_sub(1).max(*min).into(), false);
                let more = press("+", number.saturating_add(1).min(*max).into(), false);
                control.child(less).child(div().text_sm().child(number.to_string())).child(more)
            }
            SettingKind::Choice(options) => {
                control.children(options.iter().map(|o| press(o, o.as_str().into(), value == o.as_str())))
            }
            SettingKind::Text => {
                let (plugin, key) = (plugin.clone(), setting.key.clone());
                let text = value.as_str().unwrap_or("").to_owned();
                let paste =
                    button(format!("{key}-paste"), "Paste", t).on_click(cx.listener(move |panel, _, _, cx| {
                        let Some(text) = cx.read_from_clipboard().and_then(|c| c.text()) else { return };
                        let (plugin, key) = (plugin.clone(), key.clone());
                        panel.background(cx, move |engine| {
                            engine.set_plugin_value(&plugin, &key, text.trim().into()).map(|()| None)
                        });
                    }));
                control.child(div().max_w(px(180.)).truncate().text_xs().child(text)).child(paste)
            }
        };
        row(&setting.label, setting.help.clone(), t, control)
    }

    fn toggle_plugin(&self, plugin: Arc<Plugin>, on: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Ok(manifest) = &plugin.manifest else { return };
        if !on {
            return self.background(cx, move |engine| engine.set_plugin(&plugin, false).map(|()| None));
        }
        let asks = PERMISSIONS.iter().filter(|(id, _)| manifest.permissions.iter().any(|p| p == id));
        let asks: Vec<_> = asks.map(|(_, meaning)| format!("• {meaning}")).collect();
        let detail = if asks.is_empty() {
            "It can read only the files it converts. It has no internet access.".to_owned()
        } else {
            format!("Besides reading the files it converts, it wants to:\n{}", asks.join("\n"))
        };
        let question = format!("Turn on {}?", manifest.name);
        self.confirm(&question, &detail, "Turn on", window, cx, move |panel, cx| {
            panel.background(cx, move |engine| engine.set_plugin(&plugin, true).map(|()| None));
        });
    }

    fn install(&self, source: PathBuf, replace: bool, window: &mut Window, cx: &mut Context<Self>) {
        let engine = cx.global::<Shared>().engine.clone();
        let from = source.clone();
        let task = cx.background_executor().spawn(async move { engine.plugins.install(&from, replace) });
        cx.spawn_in(window, async move |panel, cx| {
            let result = task.await;
            // Fails only when the window has been closed meanwhile.
            let _ = panel.update_in(cx, |panel, window, cx| {
                match result {
                    Ok(_) => panel.message = Some("Installed. Turn it on to use it".into()),
                    Err(InstallError::Exists(id)) => {
                        let question = format!("Replace the plugin “{id}”?");
                        let answer = window.prompt(PromptLevel::Info, &question, None, &["Replace", "Cancel"], cx);
                        cx.spawn_in(window, async move |panel, cx| {
                            if answer.await == Ok(0) {
                                // Fails only when the window has been closed meanwhile.
                                let _ =
                                    panel.update_in(cx, |panel, window, cx| panel.install(source, true, window, cx));
                            }
                        })
                        .detach();
                    }
                    Err(e) => panel.message = Some(e.to_string().into()),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn about(t: Theme, cx: &mut Context<Self>) -> AnyElement {
        let link =
            |label: &'static str, url: String| button(label, label, t).on_click(move |_, _, cx| cx.open_url(&url));
        let check = button("check", "Check now", t).on_click(cx.listener(|panel, _, _, cx| {
            panel.message = Some("Checking…".into());
            let task = cx.background_executor().spawn(async { updates::check() });
            cx.spawn(async move |panel, cx| {
                let result = task.await;
                // Fails only when the window has been closed meanwhile.
                let _ = panel.update(cx, |panel, cx| {
                    panel.message = match result {
                        Ok(None) => Some("You have the latest version".into()),
                        Ok(update) => {
                            cx.global_mut::<Shared>().update = update;
                            None
                        }
                        Err(e) => Some(e.into()),
                    };
                    cx.notify();
                });
            })
            .detach();
        }));
        let remove = button("uninstall", "Uninstall…", t).text_color(t.danger).on_click(cx.listener(|panel, _, window, cx| {
            let detail = "Removes the settings, the history, installed plugins and the login item, then quits. Your files and everything \
                          converted stay. Delete the app itself afterwards.";
            panel.confirm("Uninstall Dropfold?", detail, "Uninstall", window, cx, |_, cx| uninstall(cx));
        }));
        let paths = &cx.global::<Shared>().engine.paths;
        let (support, log) = (paths.support.clone(), paths.log_file());
        let show = |label: &'static str, path: std::path::PathBuf| {
            button(label, label, t).on_click(move |_, _, cx| cx.reveal_path(&path))
        };
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                card(t)
                    .child(row(APP_NAME, format!("Version {VERSION}"), t, check))
                    .child(row("Made by", AUTHOR, t, link("Contact", format!("mailto:{CONTACT_EMAIL}"))))
                    .child(
                        div()
                            .flex()
                            .gap_2()
                            .py_2()
                            .child(link("Website", WEBSITE.into()))
                            .child(link("Source code", REPOSITORY.into()))
                            .child(link("Report a problem", format!("{REPOSITORY}/issues"))),
                    ),
            )
            .child(card(t).child(row(
                "Build an app that meets your needs",
                "Custom apps, integrations, automation, bulk deployment, partnerships and support",
                t,
                link("Contact us", inquiry_link()),
            )))
            .child(
                card(t)
                    .child(row(
                        "Your data",
                        "Settings, history and plugins stay on this computer",
                        t,
                        div()
                            .flex()
                            .flex_none()
                            .gap_1()
                            .child(show("Show folder", support))
                            .child(show("Show log", log)),
                    ))
                    .child(row("Remove the app", "Your files and everything converted stay", t, remove)),
            )
            .into_any_element()
    }

    fn footer(t: Theme) -> Div {
        div()
            .flex()
            .flex_none()
            .justify_between()
            .child(button("output", "Open results", t).on_click(|_, _, cx| {
                let folder = cx.global::<Shared>().engine.output_folder();
                // Until the first conversion there may be no folder yet.
                if let Err(e) = std::fs::create_dir_all(&folder) {
                    return log::error!("Couldn't create {}: {e}", folder.display());
                }
                cx.open_with_system(&folder);
            }))
            .child(
                div()
                    .flex()
                    .gap_2()
                    .child(button("window", "Settings", t).on_click(|_, _, cx| open_window(cx)))
                    .child(button("quit", "Quit", t).on_click(|_, _, cx| quit(cx))),
            )
    }

    fn notices(&self, engine: &Engine, t: Theme, cx: &mut Context<Self>) -> Vec<Div> {
        let mut notices = Vec::new();
        let notice = |text: SharedString, color: Rgba| {
            let text = div().flex_1().min_w_0().text_sm().child(text);
            card(t).flex_row().items_center().gap_2().py_2().border_color(Hsla::from(color)).child(text)
        };
        if matches!(engine.state(), State::NeedsAccess(_)) {
            let text = "macOS blocks access to this folder. Allow it under Files and Folders, or choose another one.";
            let open = button("access", "Open settings", t).on_click(|_, _, cx| {
                cx.open_url("x-apple.systempreferences:com.apple.preference.security?Privacy_FilesAndFolders");
            });
            notices.push(notice(text.into(), t.danger).when(cfg!(target_os = "macos"), |d| d.child(open)));
        }
        if let Some(update) = cx.global::<Shared>().update.clone() {
            let get = primary("get-update", "Get it", t).on_click(move |_, _, cx| cx.open_url(&update.page));
            notices.push(notice(format!("Version {} is available", update.version).into(), t.accent).child(get));
        }
        if let Some(message) = &self.message {
            let dismiss = button("dismiss", "OK", t).on_click(cx.listener(|panel, _, _, cx| {
                panel.message = None;
                cx.notify();
            }));
            notices.push(notice(message.clone(), t.muted).child(dismiss));
        }
        notices
    }

    fn sidebar(&self, t: Theme, cx: &mut Context<Self>) -> Div {
        let tabs = Tab::ALL.map(|(tab, label)| {
            let chosen = self.tab == tab;
            div()
                .id(label)
                .px_3()
                .py_1()
                .rounded_md()
                .text_sm()
                .cursor_pointer()
                .when(chosen, |d| d.bg(t.accent).text_color(t.on_accent()))
                .when(!chosen, |d| d.hover(|s| s.bg(t.control)))
                .child(label)
                .on_click(cx.listener(move |panel, _, _, cx| {
                    if panel.tab == Tab::Devices && tab != Tab::Devices {
                        panel.background(cx, |engine| {
                            engine.devices().inspect(|d| d.close_pairing());
                            Ok(None)
                        });
                    }
                    panel.tab = tab;
                    cx.notify();
                }))
        });
        let quit = button("quit", "Quit", t).on_click(|_, _, cx| quit(cx));
        div()
            .flex()
            .flex_col()
            .flex_none()
            .w(px(150.))
            .p_3()
            .gap_1()
            .bg(t.surface)
            .border_r_1()
            .border_color(t.line)
            .children(tabs)
            .child(div().flex_1())
            .child(quit)
    }
}

/// One line of the activity list. Clicking a finished file shows its result in the file manager.
fn entry(item: Item, output: &Path, t: Theme) -> Stateful<Div> {
    let color = match item.status {
        Status::Done => t.accent,
        Status::Failed => t.danger,
        _ => t.muted,
    };
    let detail = match item.status {
        Status::Done if item.kind == "image" && item.before > 0 => {
            let change = 100.0 - item.after as f64 / item.before as f64 * 100.0;
            let change =
                if change >= 0.0 { format!("{change:.0}% smaller") } else { format!("{:.0}% larger", -change) };
            format!("{} to {}, {change}", human_size(item.before), human_size(item.after))
        }
        Status::Done if item.kind == "received" => item.message,
        Status::Done => item.outputs.join(", "),
        Status::Queued => "Waiting".into(),
        Status::Processing => "Converting…".into(),
        Status::Skipped | Status::Failed => item.message,
    };
    let result = item.outputs.first().map(|name| output.join(name));
    div()
        .id(("item", item.id))
        .flex()
        .items_center()
        .gap_2()
        .py(px(6.))
        .child(div().size(px(6.)).flex_none().rounded_full().bg(color))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(div().text_sm().truncate().child(item.name))
                .child(div().text_xs().text_color(t.muted).truncate().child(detail)),
        )
        .when_some(result, |d, result| {
            d.cursor_pointer().hover(|s| s.opacity(0.8)).on_click(move |_, _, cx| {
                if result.exists() {
                    cx.reveal_path(&result);
                }
            })
        })
}

fn reset(section: &'static str, label: &'static str, t: Theme, cx: &mut Context<Panel>) -> Div {
    let button = button(label, label, t).on_click(cx.listener(move |panel, _, window, cx| {
        panel.confirm(
            &format!("{label}?"),
            "They go back to their defaults.",
            "Reset",
            window,
            cx,
            move |panel, cx| match serde_json::to_value(Settings::default()) {
                Ok(defaults) => panel.save(json!({section: defaults[section]}), cx),
                Err(e) => log::error!("Couldn't reset: {e}"),
            },
        );
    }));
    div().flex().child(button)
}

fn uninstall(cx: &mut Context<Panel>) {
    let engine = cx.global::<Shared>().engine.clone();
    let task = cx.background_executor().spawn(async move {
        engine.stop();
        let program = std::env::current_exe()?;
        login::set(&program, false)?;
        engine.paths.remove_all()
    });
    cx.spawn(async move |panel, cx| match task.await {
        Ok(()) => cx.update(|cx| cx.quit()),
        // Fails only when the window has been closed meanwhile.
        Err(e) => drop(panel.update(cx, |panel, cx| {
            panel.message = Some(format!("Couldn't remove everything: {e}").into());
            cx.notify();
        })),
    })
    .detach();
}

/// A path with the home folder shortened to `~`.
fn short(path: &Path) -> String {
    match path.strip_prefix(dropfold_engine::paths::home()) {
        Ok(rest) => Path::new("~").join(rest).display().to_string(),
        Err(_) => path.display().to_string(),
    }
}

impl Render for Panel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = Theme::of(window);
        let engine = cx.global::<Shared>().engine.clone();
        let settings = engine.settings();
        let page = match self.tab {
            Tab::Activity => self.activity(&engine, t, cx),
            Tab::Images => self.images(&settings.images, t, cx),
            Tab::Documents => Self::documents(&settings, t, cx),
            Tab::Devices => self.devices(&engine, t, window, cx),
            Tab::General => Self::general(&engine, &settings, t, cx),
            Tab::Plugins => Self::plugins(&engine, &settings, t, cx),
            Tab::About => Self::about(t, cx),
        };
        let main = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .h_full()
            .p_4()
            .gap_3()
            .child(self.header(&engine, t, cx))
            .children(self.notices(&engine, t, cx))
            .child(div().id("page").flex_1().min_h_0().overflow_y_scroll().child(page))
            .when(self.compact, |d| d.child(Self::footer(t)));
        div()
            .track_focus(&self.focus)
            .on_action(|_: &Close, window, cx| {
                if !close_popover(cx) {
                    window_closed(cx);
                    window.remove_window();
                }
            })
            .flex()
            .size_full()
            .bg(t.background)
            .text_color(t.text)
            .font_family(".SystemUIFont")
            .when(!self.compact, |d| d.child(self.sidebar(t, cx)))
            .child(main)
    }
}
