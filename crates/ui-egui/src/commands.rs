//! The app's own commands in one table (R2.14): each one's stable id, label, icon, default keys,
//! where it applies and where it is listed. The palette, the project's More menu, the panes'
//! tabs and their tooltips, the keyboard shortcuts list, the macOS menu bar and the key dispatcher
//! (`crate::keys`) all read it, so the keys a command shows are the keys that run it.
//!
//! Two-step shortcuts start with the palette's own key ([`STARTER`], Ctrl+K or ⌘K) and take their
//! second key with the same modifier still held, so neither step ever types a letter.

use crate::CraftApp;
use crate::i18n::tr;
use crate::palette::AppCommand;
use crate::panes::{self, Pane};
use crate::state::Screen;
use egui::{Key, KeyboardShortcut, Modifiers};

/// The palette's key, which also starts every two-step shortcut.
pub const STARTER: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::K);

/// A command's keys.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shortcut {
    /// One key combination.
    One(KeyboardShortcut),
    /// [`STARTER`], then this key with the starter's modifier still held.
    Chord(Key),
}

impl Shortcut {
    /// The combinations pressed, in order.
    pub fn steps(self) -> Vec<KeyboardShortcut> {
        match self {
            Shortcut::One(k) => vec![k],
            Shortcut::Chord(k) => vec![STARTER, KeyboardShortcut::new(STARTER.modifiers, k)],
        }
    }

    /// As the platform writes it: "Ctrl+K, Ctrl+B" on Windows and Linux, "⌘K, ⌘B" on macOS.
    pub fn format(self, ctx: &egui::Context) -> String {
        self.steps().into_iter().map(|s| shortcut_text(ctx, s)).collect::<Vec<_>>().join(", ")
    }
}

/// One key combination as people write it: "Ctrl+," and "Ctrl+-", not egui's "Ctrl+Comma" and
/// "Ctrl+Minus"; "⌘," on macOS. egui writes the modifiers in the platform's form.
pub fn shortcut_text(ctx: &egui::Context, s: KeyboardShortcut) -> String {
    let mac = ctx.os().is_mac();
    // egui writes macOS's modifiers as symbols when the font has them, and then joins nothing.
    let symbols = mac && !ctx.format_shortcut(&KeyboardShortcut::new(Modifiers::COMMAND, Key::A)).contains('+');
    shortcut_words(s, mac, symbols)
}

/// [`shortcut_text`] for a platform: `mac`, and whether its modifiers are written as symbols.
fn shortcut_words(s: KeyboardShortcut, mac: bool, symbols: bool) -> String {
    let names = if symbols { egui::ModifierNames::SYMBOLS } else { egui::ModifierNames::NAMES };
    let mut out = names.format(&s.modifiers, mac);
    if !out.is_empty() {
        out += names.concat;
    }
    out + key_text(s.logical_key)
}

/// A key as it is printed on the keyboard, where egui gives its name instead.
fn key_text(key: Key) -> &'static str {
    match key {
        Key::Comma => ",",
        Key::Period => ".",
        Key::Plus => "+",
        Key::Minus => "-",
        Key::Equals => "=",
        Key::Slash => "/",
        Key::Backslash => "\\",
        Key::Semicolon => ";",
        Key::Quote => "'",
        Key::Backtick => "`",
        Key::OpenBracket => "[",
        Key::CloseBracket => "]",
        other => other.name(),
    }
}

/// Where a command's keys work.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scope {
    /// On every screen, first run included.
    Always,
    /// On every screen once first run is done.
    App,
    /// On a project's page.
    Project,
}

/// The group a command is listed under in the keyboard shortcuts list.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Area {
    General,
    Look,
    Panes,
    Project,
}

impl Area {
    pub const ALL: [Area; 4] = [Area::General, Area::Look, Area::Panes, Area::Project];

    /// The group's name, translated.
    pub fn name(self) -> String {
        match self {
            Area::General => tr("General"),
            Area::Look => tr("Look"),
            Area::Panes => tr("Panes"),
            Area::Project => tr("A project's page"),
        }
    }
}

/// One of the app's commands.
#[derive(Debug)]
pub struct Command {
    /// Stable, for tests and logs; never shown.
    pub id: &'static str,
    pub run: AppCommand,
    /// English, the translation key.
    pub label: &'static str,
    /// Its shorter label in the project's More menu, where the menu says whose it is.
    pub menu: Option<&'static str>,
    /// From the app's Lucide set.
    pub icon: &'static str,
    /// Its default keys, the one shown first; empty for none.
    pub keys: &'static [Shortcut],
    pub scope: Scope,
    pub area: Area,
    /// Listed in the palette (the palette's own key isn't).
    pub palette: bool,
}

const fn one(modifiers: Modifiers, key: Key) -> Shortcut {
    Shortcut::One(KeyboardShortcut::new(modifiers, key))
}

const CMD: Modifiers = Modifiers::COMMAND;
const CMD_SHIFT: Modifiers = Modifiers { shift: true, ..Modifiers::COMMAND };

macro_rules! cmd {
    ($id:literal, $run:ident, $label:literal, $menu:expr, $icon:expr, $keys:expr, $scope:ident, $area:ident) => {
        cmd!($id, $run, $label, $menu, $icon, $keys, $scope, $area, true)
    };
    ($id:literal, $run:ident, $label:literal, $menu:expr, $icon:expr, $keys:expr, $scope:ident, $area:ident, $palette:expr) => {
        Command {
            id: $id,
            run: AppCommand::$run,
            label: $label,
            menu: $menu,
            icon: $icon,
            keys: $keys,
            scope: Scope::$scope,
            area: Area::$area,
            palette: $palette,
        }
    };
}

/// Every command, in the palette's order.
pub static COMMANDS: &[Command] = &[
    cmd!("palette", Palette, "Command palette", None, "search", &[Shortcut::One(STARTER)], App, General, false),
    cmd!("keyboard_shortcuts", Shortcuts, "Keyboard shortcuts", None, "keyboard", &[Shortcut::Chord(Key::S)], App, General),
    cmd!("open_file", OpenFile, "Open a file…", None, "folder-open", &[one(CMD, Key::O)], App, General),
    cmd!("open_folder", OpenFolder, "Open a folder or app bundle…", None, "folder", &[one(CMD_SHIFT, Key::O)], App, General),
    cmd!("toggle_mode", ToggleMode, "Switch Beginner / Experienced", None, "graduation-cap", &[], App, General),
    cmd!("toggle_deep", ToggleDeep, "Switch Clean room / Deep", None, "microscope", &[], App, General),
    cmd!("settings", Settings, "Settings", None, crate::icons::Meaning::Settings.icon(), &[one(CMD, Key::Comma)], App, General),
    cmd!("export_report", ExportReport, "Export a report (Markdown)", None, "download", &[], App, General),
    cmd!("home", Home, "Go home", None, "house", &[], App, General),
    cmd!("try_sample", TrySample, "Try a sample request…", None, crate::icons::Meaning::Suggestion.icon(), &[], App, General),
    cmd!("toggle_theme", ToggleTheme, "Switch light / dark theme", None, "moon", &[Shortcut::Chord(Key::T)], App, Look),
    cmd!("zoom_in", ZoomIn, "Zoom in", None, "zoom-in", &[one(CMD, Key::Plus), one(CMD, Key::Equals)], Always, Look),
    cmd!("zoom_out", ZoomOut, "Zoom out", None, "zoom-out", &[one(CMD, Key::Minus)], Always, Look),
    cmd!("zoom_reset", ZoomReset, "Reset the zoom to 100%", None, crate::icons::Meaning::Reset.icon(), &[one(CMD, Key::Num0)], Always, Look),
    cmd!("fold_sidebar", FoldSidebar, "Fold the sidebar", None, "chevron-left", &[Shortcut::Chord(Key::B)], App, Panes),
    cmd!("show_sidebar", ShowSidebar, "Show the sidebar", None, "chevron-right", &[Shortcut::Chord(Key::B)], App, Panes),
    cmd!("fold_side_panel", FoldSidePanel, "Fold the side panel", None, "chevron-right", &[Shortcut::Chord(Key::P)], Project, Panes),
    cmd!("show_side_panel", ShowSidePanel, "Show the side panel", None, "chevron-left", &[Shortcut::Chord(Key::P)], Project, Panes),
    cmd!("side_overview", SideOverview, "Show the side panel's Overview", None, "gauge", &[Shortcut::Chord(Key::Num1)], Project, Panes),
    cmd!("side_checks", SideChecks, "Show the side panel's Checks", None, "list-checks", &[Shortcut::Chord(Key::Num2)], Project, Panes),
    cmd!("side_outline", SideOutline, "Show the outline", None, crate::icons::Meaning::Outline.icon(), &[Shortcut::Chord(Key::Num3)], Project, Panes),
    cmd!(
        "side_saved",
        SideSaved,
        "Show starred messages and selections",
        None,
        crate::icons::Meaning::Saved.icon(),
        &[Shortcut::Chord(Key::Num4)],
        Project,
        Panes
    ),
    cmd!("next_pane", NextPane, "Move to the next pane", None, "arrow-down", &[one(Modifiers::NONE, Key::F6)], Project, Panes),
    cmd!("previous_pane", PreviousPane, "Move to the previous pane", None, "arrow-up", &[one(Modifiers::SHIFT, Key::F6)], Project, Panes),
    cmd!("find_in_feed", FindInFeed, "Find in the conversation", None, "search", &[one(CMD, Key::F)], Project, Project),
    cmd!("focus_prompt", FocusPrompt, "Go to the prompt box", None, "message-square", &[one(CMD, Key::L)], Project, Project),
    cmd!("needs_you", NeedsYou, "Go to what needs you", None, crate::icons::Meaning::NeedsYou.icon(), &[Shortcut::Chord(Key::J)], Project, Project),
    cmd!("queue_follow_up", QueueFollowUp, "Queue for after", None, crate::icons::Meaning::Queue.icon(), &[Shortcut::Chord(Key::R)], Project, Project),
    cmd!("star_message", StarMessage, "Star or unstar this message", None, crate::icons::Meaning::Star.icon(), &[Shortcut::Chord(Key::D)], Project, Project),
    cmd!("copy_message", CopyMessage, "Copy this message", None, crate::icons::Meaning::Copy.icon(), &[], Project, Project),
    cmd!("open_message", OpenMessage, "Open this message in its own window", None, crate::icons::Meaning::OwnWindow.icon(), &[], Project, Project),
    cmd!("select_messages", SelectMessages, "Select messages", None, crate::icons::Meaning::Select.icon(), &[Shortcut::Chord(Key::E)], Project, Project),
    cmd!("save_selection", SaveSelection, "Save the selected messages…", None, crate::icons::Meaning::Saved.icon(), &[], Project, Project),
    cmd!("copy_selection", CopySelection, "Copy the selected messages", None, crate::icons::Meaning::Copy.icon(), &[], Project, Project),
    cmd!("open_selection", OpenSelection, "Open the selection in its own window", None, crate::icons::Meaning::OwnWindow.icon(), &[], Project, Project),
    cmd!("rename_project", RenameProject, "Rename this project…", Some("Rename…"), "pencil", &[], Project, Project),
    cmd!("duplicate_project", DuplicateProject, "Duplicate this project", Some("Duplicate"), crate::icons::Meaning::Duplicate.icon(), &[], Project, Project),
    cmd!("project_limits", ProjectLimits, "This project's build limits…", Some("Build limits…"), "gauge", &[], Project, Project),
    cmd!("export_build_report", ExportBuildReport, "Export this project's build report", Some("Export a build report"), "download", &[], Project, Project),
    cmd!(
        "fresh_conversation",
        FreshConversation,
        "New conversation for this project",
        Some("Start a new builder conversation"),
        "message-square",
        &[],
        Project,
        Project
    ),
    cmd!("delete_project", DeleteProject, "Delete this project…", Some("Delete…"), crate::icons::Meaning::Delete.icon(), &[], Project, Project),
];

/// Commands that share their keys: the keys run whichever of the two can run now (a pane's fold
/// or show), so they never both can.
pub const PAIRS: &[(AppCommand, AppCommand)] = &[(AppCommand::FoldSidebar, AppCommand::ShowSidebar), (AppCommand::FoldSidePanel, AppCommand::ShowSidePanel)];

/// `c`'s row in [`COMMANDS`].
pub fn get(c: AppCommand) -> &'static Command {
    // Every command has a row: `every_command_has_one_row` checks it.
    COMMANDS.iter().find(|e| e.run == c).unwrap_or(&COMMANDS[0])
}

/// `c`'s label, translated.
pub fn label(c: AppCommand) -> String {
    tr(get(c).label)
}

/// `c`'s first keys, as the platform writes them.
pub fn keys(ctx: &egui::Context, c: AppCommand) -> Option<String> {
    get(c).keys.first().map(|k| k.format(ctx))
}

/// A project's page is showing, with its project.
pub fn on_project(app: &CraftApp) -> bool {
    app.state.screen == Screen::Project && app.workspace.is_some()
}

impl Scope {
    /// Whether keys of this scope work now.
    pub fn applies(self, app: &CraftApp) -> bool {
        match self {
            Scope::Always => true,
            Scope::App => app.settings.first_run_done,
            Scope::Project => app.settings.first_run_done && on_project(app),
        }
    }
}

/// Whether `c` can run now. Of a pair sharing keys ([`PAIRS`]) exactly one can.
pub fn enabled(app: &CraftApp, c: AppCommand) -> bool {
    let project = on_project(app);
    match c {
        AppCommand::FoldSidebar => panes::is_open(app, Pane::Sidebar),
        AppCommand::ShowSidebar => !panes::is_open(app, Pane::Sidebar),
        AppCommand::FoldSidePanel => project && panes::is_open(app, Pane::Side),
        AppCommand::ShowSidePanel => project && !panes::is_open(app, Pane::Side),
        _ => get(c).scope.applies(app),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every command has exactly one row, with a stable id of its own.
    #[test]
    fn every_command_has_one_row() {
        use std::collections::HashSet;
        let mut ids = HashSet::new();
        for e in COMMANDS {
            assert!(ids.insert(e.id), "{} twice", e.id);
            assert_eq!(COMMANDS.iter().filter(|x| x.run == e.run).count(), 1, "{:?}", e.run);
            assert!(crate::icon_data::ICONS.iter().any(|(n, _)| *n == e.icon), "{}: no icon {}", e.id, e.icon);
        }
    }

    // ---- the roadmap's rule: no default shortcut collides with the operating system, a text
    // field's editing keys or an input method ------------------------------------------------------
    //
    // The lists below are written from what each system documents for its desktop; they were not
    // checked key by key on each one. A new reservation goes in as one more row.

    /// The systems a shortcut is checked on: `Modifiers::COMMAND` is Ctrl on Windows and Linux and
    /// ⌘ on macOS.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    enum Os {
        Windows,
        Mac,
        Linux,
    }

    const OSES: [Os; 3] = [Os::Windows, Os::Mac, Os::Linux];

    // The physical modifiers of a press, as bits. META is ⌘ on macOS, the Windows key on Windows
    // and Super on Linux.
    const CTRL: u8 = 1;
    const ALT: u8 = 2;
    const SHIFT: u8 = 4;
    const META: u8 = 8;

    /// A press as the person makes it on `os`.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    struct Press {
        mods: u8,
        key: Key,
    }

    fn press(s: KeyboardShortcut, os: Os) -> Press {
        let m = s.modifiers;
        let mac = os == Os::Mac;
        let mut mods = 0;
        if m.ctrl || (m.command && !mac) {
            mods |= CTRL;
        }
        if m.mac_cmd || (m.command && mac) {
            mods |= META;
        }
        if m.alt {
            mods |= ALT;
        }
        if m.shift {
            mods |= SHIFT;
        }
        Press { mods, key: s.logical_key }
    }

    /// Every set of modifiers, none included.
    fn any_mods() -> impl Iterator<Item = u8> {
        0..16
    }

    /// What a text field does with keys, on `os`: editing, moving the caret and selecting,
    /// sending (Enter and Ctrl+Enter send the prompt box) and moving focus.
    fn text_editing(os: Os) -> Vec<(Press, &'static str)> {
        let primary = if os == Os::Mac { META } else { CTRL };
        let mut out = Vec::new();
        let mut add = |mods, key, what| out.push((Press { mods, key }, what));
        for (key, what) in [(Key::A, "select all"), (Key::C, "copy"), (Key::V, "paste"), (Key::X, "cut"), (Key::Z, "undo"), (Key::Y, "redo")] {
            add(primary, key, what);
        }
        add(primary | SHIFT, Key::Z, "redo");
        for key in [Key::ArrowLeft, Key::ArrowRight, Key::ArrowUp, Key::ArrowDown, Key::Home, Key::End, Key::PageUp, Key::PageDown, Key::Backspace, Key::Delete]
        {
            for mods in any_mods() {
                add(mods, key, "moving the caret, selecting or deleting");
            }
        }
        add(0, Key::Tab, "focus or a tab");
        add(SHIFT, Key::Tab, "focus back");
        add(CTRL, Key::Tab, "focus out of a text field");
        add(0, Key::Enter, "sends the prompt box");
        add(CTRL, Key::Enter, "sends the prompt box");
        add(META, Key::Enter, "sends the prompt box (macOS)");
        add(SHIFT, Key::Enter, "a new line in the prompt box");
        add(CTRL, Key::Insert, "copy (Windows)");
        add(SHIFT, Key::Insert, "paste (Windows, Linux)");
        if os == Os::Mac {
            // Cocoa's Emacs-style keys in every macOS text field.
            for key in [Key::A, Key::E, Key::K, Key::D, Key::H, Key::F, Key::B, Key::N, Key::P, Key::T, Key::O, Key::Y] {
                add(CTRL, key, "macOS text field (Emacs keys)");
            }
        }
        out
    }

    /// What the system itself takes on `os`, before the app sees it, and what an input method
    /// takes to switch or compose.
    fn reserved(os: Os) -> Vec<(Press, &'static str)> {
        let rows: &[(u8, Key, &str)] = match os {
            Os::Windows => &[
                (ALT, Key::F4, "closes the window"),
                (ALT, Key::Tab, "switches apps"),
                (ALT | SHIFT, Key::Tab, "switches apps"),
                (ALT, Key::Escape, "cycles windows"),
                (ALT, Key::Space, "the window menu"),
                (CTRL, Key::Escape, "opens Start"),
                (CTRL | ALT, Key::Delete, "the security screen"),
                (CTRL | SHIFT, Key::Escape, "Task Manager"),
                (0, Key::F10, "the menu bar"),
                (SHIFT, Key::F10, "the context menu"),
                (0, Key::F11, "full screen"),
                (CTRL, Key::Space, "input method on and off"),
                (SHIFT, Key::Space, "input method half and full width"),
                (CTRL | SHIFT, Key::Space, "input method"),
                (ALT, Key::Backtick, "Japanese input method on and off"),
            ],
            Os::Mac => &[
                (META, Key::Q, "quits the app"),
                (META | SHIFT, Key::Q, "logs out"),
                (META | CTRL, Key::Q, "locks the screen"),
                (META, Key::W, "closes the window"),
                (META, Key::H, "hides the app"),
                (META | ALT, Key::H, "hides the other apps"),
                (META, Key::M, "minimises the window"),
                (META | ALT, Key::M, "minimises every window"),
                (META, Key::Tab, "switches apps"),
                (META | SHIFT, Key::Tab, "switches apps"),
                (META, Key::Backtick, "cycles the app's windows"),
                (META, Key::Space, "Spotlight"),
                (META | ALT, Key::Space, "Finder search"),
                (META | CTRL, Key::Space, "the character viewer"),
                (CTRL, Key::Space, "the previous input source"),
                (CTRL | ALT, Key::Space, "the next input source"),
                (META | ALT, Key::Escape, "Force Quit"),
                (META | SHIFT, Key::Num3, "a screenshot"),
                (META | SHIFT, Key::Num4, "a screenshot"),
                (META | SHIFT, Key::Num5, "a screenshot"),
                (META | CTRL, Key::F, "full screen"),
                (META | ALT, Key::D, "shows or hides the Dock"),
                (META | SHIFT, Key::Slash, "the Help menu's search"),
                (0, Key::F11, "shows the desktop"),
                // The menu bar's own items with no command in the table (`crate::menu`).
                (META, Key::N, "New project, in the macOS menu bar"),
            ],
            Os::Linux => &[
                (ALT, Key::Tab, "switches apps"),
                (ALT | SHIFT, Key::Tab, "switches apps"),
                (ALT, Key::Backtick, "switches an app's windows (GNOME)"),
                (ALT, Key::F1, "the app menu (GNOME, KDE)"),
                (ALT, Key::F2, "runs a command"),
                (ALT, Key::F4, "closes the window"),
                (ALT, Key::F7, "moves the window"),
                (ALT, Key::F8, "resizes the window"),
                (ALT, Key::F10, "maximises the window"),
                (ALT, Key::Space, "the window menu"),
                (CTRL | ALT, Key::Delete, "logs out"),
                (0, Key::F10, "the menu bar (GTK)"),
                (0, Key::F11, "full screen"),
                (CTRL, Key::Space, "input method on and off (IBus, Fcitx)"),
                (SHIFT, Key::Space, "input method half and full width (Fcitx)"),
            ],
        };
        let mut out: Vec<(Press, &str)> = rows.iter().map(|(mods, key, what)| (Press { mods: *mods, key: *key }, *what)).collect();
        // Help, on every system; the app doesn't use it.
        out.push((Press { mods: 0, key: Key::F1 }, "help"));
        out
    }

    /// A rule a press breaks on `os`, if any.
    fn broken_rule(p: Press, os: Os) -> Option<&'static str> {
        let function = matches!(
            p.key,
            Key::F1 | Key::F2 | Key::F3 | Key::F4 | Key::F5 | Key::F6 | Key::F7 | Key::F8 | Key::F9 | Key::F10 | Key::F11 | Key::F12 | Key::Escape
        );
        if os != Os::Mac && p.mods & META != 0 {
            return Some("the Windows and Super keys belong to the system");
        }
        if p.mods & (CTRL | ALT) == CTRL | ALT {
            return Some("Ctrl+Alt is AltGr, which types characters");
        }
        if os != Os::Mac && p.mods & (ALT | SHIFT) == ALT | SHIFT && p.mods & (CTRL | META) == 0 {
            return Some("Alt+Shift switches the keyboard language");
        }
        if os == Os::Mac && p.mods & ALT != 0 && p.mods & (CTRL | META) == 0 && !function {
            return Some("Option types characters on macOS");
        }
        if p.mods & (CTRL | ALT | META) == 0 && !function {
            return Some("a key without Ctrl, Alt or ⌘ types, unless it is a function key or Esc");
        }
        None
    }

    fn pair(a: AppCommand, b: AppCommand) -> bool {
        PAIRS.iter().any(|&(x, y)| (x, y) == (a, b) || (y, x) == (a, b))
    }

    /// The roadmap's rule for R2.14, over every default shortcut on every system: no two
    /// commands share keys where both work (every scope is inside `Always`, so any two overlap),
    /// except a pair that never can both run; no step is a text field's key, the system's or an
    /// input method's; and none types, or is AltGr.
    #[test]
    fn no_default_shortcut_collides_with_the_system_text_editing_or_an_input_method() {
        for os in OSES {
            let editing = text_editing(os);
            let system = reserved(os);
            let mut seen: Vec<(Vec<Press>, &Command)> = Vec::new();
            for c in COMMANDS {
                for k in c.keys {
                    let steps: Vec<Press> = k.steps().into_iter().map(|s| press(s, os)).collect();
                    for p in &steps {
                        if let Some((_, what)) = editing.iter().find(|(e, _)| e == p) {
                            panic!("{os:?}: {} uses {p:?}, a text field's key ({what})", c.id);
                        }
                        if let Some((_, what)) = system.iter().find(|(e, _)| e == p) {
                            panic!("{os:?}: {} uses {p:?}, which the system takes ({what})", c.id);
                        }
                        if let Some(rule) = broken_rule(*p, os) {
                            panic!("{os:?}: {} uses {p:?}: {rule}", c.id);
                        }
                    }
                    if let Some((_, other)) = seen.iter().find(|(s, other)| *s == steps && !pair(other.run, c.run)) {
                        panic!("{os:?}: {} and {} share {steps:?}", other.id, c.id);
                    }
                    seen.push((steps, c));
                }
            }
        }
    }

    /// The lists catch what they are for: a shortcut on a text field's key, the system's, or one
    /// that types is refused (so the rule above isn't passing by checking nothing).
    #[test]
    fn the_collision_rules_refuse_what_they_list() {
        let refused = |s: KeyboardShortcut, os: Os| {
            let p = press(s, os);
            text_editing(os).iter().any(|(e, _)| *e == p) || reserved(os).iter().any(|(e, _)| *e == p) || broken_rule(p, os).is_some()
        };
        for os in OSES {
            assert!(refused(KeyboardShortcut::new(Modifiers::COMMAND, Key::V), os), "{os:?}: paste");
            assert!(refused(KeyboardShortcut::new(Modifiers::CTRL, Key::Enter), os), "{os:?}: Ctrl+Enter sends");
            assert!(refused(KeyboardShortcut::new(Modifiers::NONE, Key::B), os), "{os:?}: a bare letter types");
            assert!(refused(KeyboardShortcut::new(Modifiers::CTRL | Modifiers::ALT, Key::E), os), "{os:?}: AltGr");
            assert!(!refused(KeyboardShortcut::new(Modifiers::NONE, Key::F6), os), "{os:?}: F6 is free");
        }
        assert!(refused(KeyboardShortcut::new(Modifiers::COMMAND, Key::Q), Os::Mac), "⌘Q quits");
        assert!(refused(KeyboardShortcut::new(Modifiers::ALT, Key::F4), Os::Windows), "Alt+F4 closes");
        assert!(refused(KeyboardShortcut::new(Modifiers::CTRL, Key::Space), Os::Linux), "an input method's switch");
    }

    /// Every shortcut shown reads as the keys printed on the keyboard, not egui's key names, on
    /// each platform's form.
    #[test]
    fn shortcuts_show_the_printed_key_not_its_name() {
        // Windows and Linux; macOS in words; macOS in symbols.
        for (mac, symbols) in [(false, false), (true, false), (true, true)] {
            let shown = |k: &Shortcut| k.steps().into_iter().map(|s| shortcut_words(s, mac, symbols)).collect::<Vec<_>>().join(", ");
            for c in COMMANDS {
                for k in c.keys {
                    let shown = shown(k);
                    for word in ["Comma", "Minus", "Plus", "Equals", "Period"] {
                        assert!(!shown.contains(word), "mac {mac}, symbols {symbols}: {} shows {shown}", c.id);
                    }
                }
            }
            assert!(get(AppCommand::Settings).keys.iter().any(|k| shown(k).ends_with(',')), "Settings is Ctrl+, or ⌘,");
        }
    }
}
