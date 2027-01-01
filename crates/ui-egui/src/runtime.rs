//! craft-ui's runtime in this app's window (R2.15): installed once by [`CraftApp::setup_context`], and told each frame
//! what the app shows itself in ([`before_frame`]).
//!
//! The runtime takes keys for the whole window, not only for craft-ui's own components. What the app did with them
//! before stays as it was:
//!
//! - **The library's shortcuts** (F6, Ctrl+Q, Tab over the panels, a digit for a tool…) are unbound: the keys are
//!   the app's own ([`crate::commands`]). Its edit commands keep their keys, which its text and lists need, and are
//!   refused as commands of the app.
//! - **Escape** pressed while nothing has the keyboard no longer reaches egui's input: every reader asks
//!   [`crate::keys::escape_pressed`], [`crate::keys::take_escape`] or [`crate::keys::dialog_closes`]. Held down it now
//!   counts once: the runtime drops the repeats, which used to go on to what lay under.
//! - **Quit, zoom and the wheel**: egui's own quit shortcut is put back, the scale stays the app's (its zoom commands),
//!   and Ctrl with the wheel is what it is to egui.
//! - **Copy, cut and paste** pressed while nothing has the keyboard no longer reach egui's input either:
//!   [`clipboard_events`] gives them ([`crate::paste`] needs them).

use craft_host::{AppInfo, Host};
use craft_theme::Mode;
use craft_ui::runtime::commands::{AppCatalog, CommandGate, CommandInput, sets};
use craft_ui::runtime::env::{AltCodeKeys, RootEnv, Scale};
use craft_ui::runtime::frame::FrameInput;
use craft_ui::shell::embed;
use egui::{Context, Event};
use std::sync::{Arc, LazyLock};

/// Puts the runtime on `ctx`, with a first frame's values. A context that has it already keeps the one it has.
pub fn install(ctx: &Context) {
    let spec = craft_ui::InstallSpec::new(craft_host::target::ShellInfo::default(), Arc::new(craft_window::system::NoWindows));
    let quit = ctx.options(|o| o.quit_shortcuts.clone());
    if let Err(e) = craft_ui::install(ctx, spec) {
        log::error!("craft-ui's runtime isn't installed: {e}");
        return;
    }
    ctx.options_mut(|o| o.quit_shortcuts = quit);
    let _ = before_frame(ctx);
}

/// Before each frame, from eframe's `App::raw_input_hook`: tells the runtime the theme, the language, the motion and
/// the scale the app has now. Returns what its components said since the last frame, for the app's live region.
#[must_use]
pub fn before_frame(ctx: &Context) -> Vec<String> {
    let mut said = Vec::new();
    embed::before_input(ctx, |output| {
        said = output.announcements;
        for (_, error) in &output.open_failures {
            log::warn!("craft-ui couldn't open a link: {error}");
        }
        FrameInput::new(root(ctx)).commands(COMMANDS.clone()).host(host(ctx))
    });
    said
}

fn root(ctx: &Context) -> RootEnv {
    let mode = if ctx.global_style().visuals.dark_mode { Mode::Dark } else { Mode::Light };
    let motion = if crate::motion::reduced(ctx) { craft_behavior::MotionMode::Reduced } else { craft_behavior::MotionMode::Full };
    let mut root = RootEnv::new()
        .mode(mode)
        .motion(motion)
        .direction(craft_i18n::direction(&crate::i18n::language()))
        // The app's own zoom, whatever the window's scale carries: the runtime sets egui's zoom to this.
        .scale_over_window(Scale::new(ctx.zoom_factor()));
    // Ctrl and the wheel stay a wheel event for egui, and Alt with the digits over the letters a key press.
    root.ctrl_wheel_pinch = false;
    root.alt_code_keys = AltCodeKeys::Keypad;
    root
}

/// The library's own commands in this app: none has a key but the edit ones, and those don't run as the app's.
static COMMANDS: LazyLock<CommandInput> = LazyLock::new(|| {
    let input = CommandInput::new().gate(CommandGate::new((), |(), command| !is_edit(&command.id)));
    let catalog = AppCatalog::new(Vec::new(), 1).map(|catalog| {
        let ids = sets().into_iter().filter_map(|set| (set.defs)().ok()).flatten().map(|def| def.command.id).filter(|id| !is_edit(id));
        ids.fold(catalog, |catalog, id| catalog.replace_defaults(id, Vec::new()))
    });
    match catalog {
        Ok(catalog) => input.catalog(catalog),
        Err(e) => {
            log::error!("craft-ui's shortcuts stay on: {e}");
            input
        }
    }
});

fn is_edit(command: &str) -> bool {
    command.starts_with("edit.")
}

/// The app as craft-ui's components see it, with their built-in words in the app's language. Built again when the
/// language changes.
fn host(ctx: &Context) -> Arc<Host> {
    let id = egui::Id::unique("craft-ui-host");
    let language = crate::i18n::language();
    if let Some((of, host)) = ctx.data(|d| d.get_temp::<(String, Arc<Host>)>(id))
        && of == language
    {
        return host;
    }
    let (words, lang) = crate::i18n::library_words(&language);
    let app = AppInfo { id: "craft-anything", name: "Craft Anything", version: env!("CARGO_PKG_VERSION") };
    let host = Arc::new(Host::builder(app).i18n(Arc::new(words)).lang(lang).build());
    ctx.data_mut(|d| d.insert_temp(id, (language, Arc::clone(&host))));
    host
}

/// The copy, cut and paste events the runtime kept out of egui's input this pass, even its `raw` events: it does while
/// nothing has the keyboard, for commands an app may have on those keys.
pub fn clipboard_events(ctx: &Context) -> Vec<Event> {
    let clipboard = |e: &Event| matches!(e, Event::Copy | Event::Cut | Event::Paste(_) | Event::PasteImage(_));
    if ctx.input(|i| i.raw.events.iter().any(clipboard)) {
        return Vec::new();
    }
    craft_ui::runtime::keys::leftover_events(ctx).into_iter().filter(clipboard).collect()
}

#[cfg(test)]
mod tests {
    use crate::{CraftApp, demo};
    use egui::{Key, Modifiers, ViewportCommand};
    use egui_kittest::Harness;
    use egui_kittest::kittest::Queryable;

    /// Text selected in a label, which takes no focus, grows with Shift and an arrow, is copied and is dropped by Esc.
    #[test]
    fn selected_text_keeps_its_keys() {
        let app = demo::app(demo::engine(craft_anything_engine::Mode::Beginner, true));
        let mut h = Harness::builder().with_size(egui::vec2(1000.0, 700.0)).build_eframe(move |cc| {
            CraftApp::setup_context(&cc.egui_ctx);
            app
        });
        h.run_steps(8);
        let words = "What do you want to make?";
        let on = h.get_by_label(words).rect();
        h.drag_at(on.left_center() + egui::vec2(1.0, 0.0));
        h.step();
        h.hover_at(on.center());
        h.step();
        h.drop_at(on.center());
        h.run_steps(2);
        let selected = |h: &Harness<'_, CraftApp>| h.ctx.plugin::<egui::text_selection::LabelSelectionState>().lock().has_selection();
        assert!(selected(&h) && h.ctx.memory(|m| m.focused().is_none()));
        let copied = |h: &mut Harness<'_, CraftApp>| {
            h.event(egui::Event::Copy);
            h.step();
            let text =
                h.output().platform_output.commands.iter().find_map(|c| if let egui::OutputCommand::CopyText(text) = c { Some(text.clone()) } else { None });
            text.unwrap_or_default()
        };
        let before = copied(&mut h);
        assert!(!before.is_empty() && words.starts_with(&before), "{before:?}");
        h.event(egui::Event::Key { key: Key::ArrowRight, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::SHIFT });
        h.run_steps(2);
        let after = copied(&mut h);
        assert!(after.len() > before.len() && words.starts_with(&after), "{before:?} grew to {after:?}");
        h.key_press(Key::Escape);
        h.run_steps(2);
        assert!(!selected(&h));
    }

    /// A drop-down and a menu that were opened with the mouse while nothing had the keyboard are
    /// gone through with the arrow keys and Tab, and Enter picks the row it is on.
    #[test]
    fn a_list_opened_with_the_mouse_is_driven_from_the_keyboard() {
        let mut wrong = Vec::new();
        for (is_menu, key) in [(false, Key::ArrowDown), (false, Key::Tab), (true, Key::ArrowDown), (true, Key::Tab)] {
            let mut is_installed = false;
            let show = move |ui: &mut egui::Ui, picked: &mut Option<usize>| {
                if !std::mem::replace(&mut is_installed, true) {
                    super::install(ui.ctx());
                }
                let rows = |ui: &mut egui::Ui| {
                    for n in 1..4 {
                        if ui.button(format!("Row {n}")).clicked() {
                            *picked = Some(n);
                        }
                    }
                };
                if is_menu {
                    ui.menu_button("Open", rows);
                } else {
                    egui::ComboBox::from_label("Open").show_ui(ui, rows);
                }
            };
            let mut h = Harness::builder().with_size(egui::vec2(400.0, 400.0)).build_ui_state(show, None);
            let opens = if is_menu { h.get_by_label("Open") } else { h.get_by_role(egui::accesskit::Role::ComboBox) }.rect().center();
            h.hover_at(opens);
            h.step();
            h.drag_at(opens);
            h.step();
            h.drop_at(opens);
            h.run_steps(4);
            assert!(h.query_by_label("Row 1").is_some() && h.ctx.memory(|m| m.focused().is_none()));
            for key in [key, key, Key::Enter] {
                for pressed in [true, false] {
                    h.event(egui::Event::Key { key, physical_key: None, pressed, repeat: false, modifiers: Modifiers::NONE });
                    h.run_steps(2);
                }
            }
            if h.state().is_none() {
                wrong.push((if is_menu { "menu" } else { "drop-down" }, key));
            }
        }
        assert!(wrong.is_empty(), "nothing was picked in {wrong:?}");
    }

    /// The library's shortcuts are off, and what egui itself did with a key it still does: the quit shortcut asks the
    /// window to close, and Ctrl with the wheel is a zoom gesture that leaves the app's own zoom alone.
    #[test]
    fn the_window_keys_stay_the_apps() {
        let app = demo::app(demo::engine(craft_anything_engine::Mode::Beginner, true));
        let mut h = Harness::builder().with_size(egui::vec2(1000.0, 700.0)).build_eframe(move |cc| {
            CraftApp::setup_context(&cc.egui_ctx);
            app
        });
        h.run_steps(8);
        let zoom = h.ctx.zoom_factor();
        // One event, so one frame, whose output is then the last.
        let press = |h: &mut Harness<'_, CraftApp>, key: Key, modifiers: Modifiers| {
            h.event(egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers });
            h.step();
            h.output().viewport_output.values().flat_map(|v| v.commands.clone()).collect::<Vec<_>>()
        };
        for (key, held) in [(Key::F6, Modifiers::NONE), (Key::F10, Modifiers::NONE), (Key::F7, Modifiers::ALT), (Key::F8, Modifiers::ALT)] {
            let asked = press(&mut h, key, held);
            assert!(asked.is_empty() && h.ctx.memory(|m| m.focused().is_none()), "{key:?} does nothing on Home");
        }
        let asked = press(&mut h, Key::Q, Modifiers::COMMAND);
        assert_eq!(asked.iter().filter(|c| **c == ViewportCommand::Close).count(), 1, "{asked:?}");
        h.event(egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Line,
            delta: egui::vec2(0.0, 1.0),
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Wheel,
            modifiers: Modifiers::COMMAND,
        });
        h.step();
        assert!(h.ctx.input(|i| i.zoom_delta()) > 1.0);
        h.run_steps(3);
        assert_eq!(h.ctx.zoom_factor(), zoom);
    }
}
