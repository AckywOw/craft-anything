//! The keyboard (R2.14): one dispatcher for every command's keys in [`crate::commands`], the
//! two-step shortcuts, moving between a project page's panes (F6 and Shift+F6), and typing with
//! nothing focused, which goes to the prompt box.
//!
//! **Two-step shortcuts.** The palette's key (Ctrl+K, ⌘K on macOS) opens the palette as it always
//! has, and starts waiting for a second key. With the modifier still held, a second key runs its
//! command and closes the palette again, giving the keyboard back to where it was; releasing the
//! modifier first leaves the palette open, as before. Esc, an unknown second key or
//! [`CHORD_WAIT`] cancels the wait. Neither step can type: every key and text event while the
//! modifier is held is the shortcut's. While it waits, a small hint over the bottom of the
//! window says so and lists what can follow, and screen readers hear it politely.
//!
//! **Typing with nothing focused** on a project's page puts the keyboard in the prompt box in the
//! same frame, so the first character lands there once. Only text events are moved: an input
//! method composes only in a focused text field (egui allows it only then), so with nothing focused
//! its first keystroke arrives as plain text, and composing starts from the second.

use crate::CraftApp;
use crate::commands::{self, COMMANDS, STARTER, Shortcut};
use crate::i18n::{tr, trf};
use crate::palette::{self, AppCommand};
use crate::panes::Pane;
use crate::theme::{self, Tokens};
use craft_ui::runtime::keys::{Intent, with_window_intents};
use egui::{Event, Id, Key, Modifiers, Pos2, Rect, Ui, Vec2, pos2, vec2};

/// How long a two-step shortcut waits for its second key, in seconds of the frame clock.
pub const CHORD_WAIT: f64 = 3.0;

/// The parts of a project's page the keyboard moves between, in the order F6 visits them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Region {
    Sidebar,
    Feed,
    NeedsYou,
    Prompt,
    Side,
}

const ORDER: [Region; 5] = [Region::Sidebar, Region::Feed, Region::NeedsYou, Region::Prompt, Region::Side];

impl Region {
    /// What a screen reader hears when the keyboard arrives.
    pub fn name(self) -> String {
        match self {
            Region::Sidebar => tr("Sidebar"),
            Region::Feed => tr("Conversation"),
            Region::NeedsYou => tr("Needs you"),
            Region::Prompt => tr("Prompt box"),
            Region::Side => tr("Side panel"),
        }
    }

    /// Panes drawn over others (a pane open over the page) are looked in first.
    fn on_top(self) -> bool {
        matches!(self, Region::Sidebar | Region::Side)
    }
}

/// The conversation's own place in the keyboard's order: focusable, so F6 can land on it, and the
/// arrow keys scroll it from there (`crate::project`).
pub fn feed_id() -> Id {
    Id::unique("feed-pane")
}

/// The first step of a two-step shortcut, pressed and waiting for the second.
#[derive(Clone, Debug, PartialEq)]
pub struct Pending {
    /// When, on the frame clock.
    pub since: f64,
    /// What had the keyboard, to give it back when the second key runs a command.
    focus_before: Option<Id>,
}

/// The keyboard's state; not remembered across restarts.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Live {
    pub chord: Option<Pending>,
    /// A shortcut's key was the last pressed ([`Reading::ate`]).
    ate: bool,
    /// Where each part of the page was on the last frame, and where the frame being drawn puts them.
    regions: Vec<(Region, Rect)>,
    drawn: Vec<(Region, Rect)>,
    /// The sidebar's first control on the last frame: the open project's row, else New project.
    pub sidebar_first: Option<Id>,
    /// What screen readers were last told, politely: a pane reached, a shortcut waiting or cancelled.
    pub(crate) said: Said,
    /// The find bar over the conversation, while it's open (`crate::find`).
    pub find: Option<crate::find::Find>,
}

/// Notes where `region` is drawn this frame, for F6.
pub fn region(app: &mut CraftApp, region: Region, rect: Rect) {
    app.state.keys.drawn.push((region, rect));
}

/// Whether `rect` is in `region` as it was on the last frame. Call after the frame before's are
/// drawn and before this one's.
pub(crate) fn is_in(app: &CraftApp, region: Region, rect: Rect) -> bool {
    app.state.keys.drawn.iter().any(|(r, at)| *r == region && at.contains_rect(rect))
}

/// Words said through a live region. The same words said twice are heard twice: a screen reader
/// is told of a live node that changed or was added, so each time is a node of its own.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Said {
    pub(crate) words: Option<String>,
    times: u64,
}

impl Said {
    pub(crate) fn say(&mut self, words: String) {
        self.words = Some(words);
        self.times += 1;
    }

    /// The live region itself, at `rect`, once something was said. Draw it on every frame.
    pub(crate) fn node(&self, ui: &Ui, rect: Rect, id: Id) {
        let Some(words) = &self.words else { return };
        let node = ui.interact(rect, id.with(self.times), egui::Sense::hover());
        node.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, words));
        ui.ctx().accesskit_node_builder(node.id, |n| n.set_live(egui::accesskit::Live::Polite));
    }
}

/// Says `words` through the keyboard's live region.
pub(crate) fn say(app: &mut CraftApp, words: String) {
    app.state.keys.said.say(words);
}

// ---- Escape -----------------------------------------------------------------------------------

/// Whether Esc was pressed in this window on this frame, whoever has the keyboard. Every reader of
/// Esc asks this, [`take_escape`] or [`dialog_closes`], never egui's input: craft-ui's runtime leaves an Esc there only
/// for the app's own focused control or open menu, and gives one pressed with nothing focused as the
/// window's own.
pub fn escape_pressed(ctx: &egui::Context) -> bool {
    ctx.input(|i| i.key_pressed(Key::Escape)) || window_escape(ctx, false)
}

/// [`escape_pressed`], and nothing after sees it.
pub fn take_escape(ctx: &egui::Context) -> bool {
    ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) || window_escape(ctx, true)
}

/// Whether the dialog `r` closes on this frame: a click beside it, or Esc while it is the front one.
/// egui's own `should_close` sees only the Esc in its input.
pub fn dialog_closes<T>(r: &egui::ModalResponse<T>) -> bool {
    r.should_close() || (r.is_top_modal && !r.any_popup_open && window_escape(&r.response.ctx, true))
}

/// The Esc the runtime kept for the window, `take`n or left for others.
fn window_escape(ctx: &egui::Context, take: bool) -> bool {
    let mut pressed = false;
    // The keys here have no direction, so no reading order.
    with_window_intents(ctx, false, |keys| {
        pressed = if take { keys.take(Intent::Cancel) } else { keys.untaken(&Intent::Cancel) };
        take && pressed
    });
    pressed
}

// ---- reading the frame's keys (pure, tested) -----------------------------------------------------

/// What a frame's keys did, in order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Heard<C> {
    /// A one-step shortcut.
    Run(C),
    /// The palette's key: the palette opens or closes, and a second key is waited for.
    Started,
    /// A second key that names a command.
    Chord(C),
    /// A second key whose command doesn't work here.
    Elsewhere,
    /// The palette's key again, with the modifier still held: the palette closes, as it did.
    Again,
    /// Esc or an unknown second key, or the wait ran out.
    Cancelled,
    /// The modifier was let go before a second key.
    Released,
}

/// What a second key names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Second<C> {
    Run(C),
    Elsewhere,
    Unknown,
}

/// What reading the keys keeps from one frame to the next.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Reading {
    /// When the first step of a two-step shortcut was pressed, while it waits for the second.
    pub pending: Option<f64>,
    /// A shortcut's key was the last pressed: the text that follows it, until another key or the
    /// modifier goes up, is the shortcut's too.
    pub ate: bool,
}

/// Reads the frame's `events` in order, takes out the ones a shortcut used (and, while a two-step
/// shortcut waits, any text, so neither step types), and says what they did. `held` is whether
/// the modifier is down as the frame ends; `start` whether the palette's key may start one now;
/// `one` and `second` look keys up.
pub(crate) fn scan<C: Copy>(
    reading: &mut Reading,
    events: &mut Vec<Event>,
    now: f64,
    held: bool,
    start: bool,
    one: impl Fn(Key, Modifiers) -> Option<C>,
    second: impl Fn(Key) -> Second<C>,
) -> Vec<Heard<C>> {
    let Reading { pending, ate } = reading;
    let mut out = Vec::new();
    let mut kept = Vec::with_capacity(events.len());
    for e in events.drain(..) {
        if matches!(e, Event::Key { pressed: true, .. }) {
            *ate = false;
        }
        match &e {
            Event::ModifiersChanged(m) if !m.command => {
                *ate = false;
                if pending.take().is_some() {
                    out.push(Heard::Released);
                }
                kept.push(e);
            }
            Event::Key { key, pressed: true, modifiers, repeat, .. } => {
                if pending.is_some() {
                    if modifiers.command {
                        // Held down, the palette's key repeats: still the first step.
                        if *repeat && *key == STARTER.logical_key {
                            *ate = true;
                            continue;
                        }
                        *pending = None;
                        out.push(if *key == STARTER.logical_key {
                            Heard::Again
                        } else {
                            match second(*key) {
                                Second::Run(c) => Heard::Chord(c),
                                Second::Elsewhere => Heard::Elsewhere,
                                Second::Unknown => Heard::Cancelled,
                            }
                        });
                        *ate = true;
                        continue;
                    }
                    *pending = None;
                    if *key == Key::Escape {
                        out.push(Heard::Cancelled);
                        *ate = true;
                        continue;
                    }
                    out.push(Heard::Released);
                }
                if start && *key == STARTER.logical_key && modifiers.matches_exact(STARTER.modifiers) {
                    *pending = Some(now);
                    out.push(Heard::Started);
                    *ate = true;
                } else if let Some(c) = one(*key, *modifiers) {
                    out.push(Heard::Run(c));
                    *ate = true;
                } else {
                    kept.push(e);
                }
            }
            Event::Text(_) if pending.is_some() || *ate => {}
            _ => kept.push(e),
        }
    }
    *events = kept;
    if let Some(since) = *pending {
        if !held {
            *pending = None;
            out.push(Heard::Released);
        } else if now - since >= CHORD_WAIT {
            *pending = None;
            out.push(Heard::Cancelled);
        }
    }
    out
}

/// Whether `pressed` with `key` is `pattern`. A key typed with Shift on some layouts (+, =, −)
/// takes it whatever Shift is doing.
fn is_pressed(pattern: egui::KeyboardShortcut, key: Key, pressed: Modifiers) -> bool {
    key == pattern.logical_key
        && if matches!(key, Key::Plus | Key::Equals | Key::Minus) {
            pressed.matches_logically(pattern.modifiers)
        } else {
            pressed.matches_exact(pattern.modifiers)
        }
}

/// Of the commands whose keys are `wanted`, the one to run now: one that can run, else the first
/// (whose command then says why it can't). `None` when none works in this place.
fn pick(app: &CraftApp, wanted: impl Fn(&Shortcut) -> bool, open: bool) -> Option<AppCommand> {
    let found: Vec<AppCommand> = COMMANDS
        .iter()
        .filter(|c| c.keys.iter().any(&wanted) && c.scope.applies(app) && (open || c.scope != commands::Scope::Project))
        .map(|c| c.run)
        .collect();
    found.iter().copied().find(|c| commands::enabled(app, *c)).or(found.first().copied())
}

/// Whether a project page's keys may run: nothing is over the page that has the keyboard.
fn page_free(app: &CraftApp) -> bool {
    app.state.modal.is_none() && !app.state.settings_open
}

/// Runs this frame's shortcuts. Call once a frame, before anything is drawn.
pub fn dispatch(app: &mut CraftApp, ctx: &egui::Context) {
    app.state.keys.regions = std::mem::take(&mut app.state.keys.drawn);
    let now = ctx.input(|i| i.time);
    let held = ctx.input(|i| i.modifiers.command);
    let mut reading = Reading { pending: app.state.keys.chord.as_ref().map(|p| p.since), ate: app.state.keys.ate };
    // While a two-step shortcut waits its modifier is held, and the runtime leaves Esc in egui's input then.
    let heard = {
        let app = &*app;
        let free = page_free(app);
        // The palette has the keyboard: a project page's own keys wait until it closes.
        let one_free = free && !app.state.palette.open;
        ctx.input_mut(|i| {
            scan(
                &mut reading,
                &mut i.events,
                now,
                held,
                app.settings.first_run_done,
                |key, m| pick(app, |s| matches!(s, Shortcut::One(p) if *p != STARTER && is_pressed(*p, key, m)), one_free),
                |key| {
                    let named = COMMANDS.iter().any(|c| c.keys.contains(&Shortcut::Chord(key)));
                    match pick(app, |s| *s == Shortcut::Chord(key), free) {
                        Some(c) => Second::Run(c),
                        None if named => Second::Elsewhere,
                        None => Second::Unknown,
                    }
                },
            )
        })
    };
    app.state.keys.ate = reading.ate;
    for h in heard {
        match h {
            Heard::Run(c) => palette::run_app_command(app, ctx, c),
            Heard::Started => start(app, ctx),
            Heard::Again => {
                app.state.keys.chord = None;
                palette::toggle(app);
            }
            Heard::Chord(c) => {
                finish(app, ctx);
                palette::run_app_command(app, ctx, c);
            }
            Heard::Elsewhere => {
                finish(app, ctx);
                app.toast(tr("That shortcut works on a project's page."), false);
            }
            Heard::Cancelled => {
                app.state.keys.chord = None;
                say(app, tr("Shortcut cancelled."));
            }
            Heard::Released => app.state.keys.chord = None,
        }
    }
    if reading.pending.is_none() {
        app.state.keys.chord = None;
    }
    if let Some(p) = &app.state.keys.chord {
        ctx.request_repaint_after(std::time::Duration::from_secs_f64((p.since + CHORD_WAIT - now).max(0.0)));
    }
    redirect_typing(app, ctx);
}

/// The palette's key was pressed (here, or from the macOS menu bar, which takes the key itself):
/// the palette opens or closes as before, and a second key is waited for.
pub fn start(app: &mut CraftApp, ctx: &egui::Context) {
    if !app.settings.first_run_done {
        return;
    }
    let focus_before = ctx.memory(|m| m.focused());
    palette::toggle(app);
    app.state.keys.chord = Some(Pending { since: ctx.input(|i| i.time), focus_before });
    let keys = commands::shortcut_text(ctx, STARTER);
    say(app, trf("{keys} pressed. Waiting for a second key.", &[("keys", &keys)]));
}

/// A second key ran: the palette it opened goes, and the keyboard goes back to where it was (a
/// command that moves it moves it later in the frame).
fn finish(app: &mut CraftApp, ctx: &egui::Context) {
    let before = app.state.keys.chord.take().and_then(|p| p.focus_before);
    app.state.palette.open = false;
    if let Some(id) = before {
        ctx.memory_mut(|m| m.request_focus(id));
    }
}

// ---- typing with nothing focused --------------------------------------------------------------

/// Text typed while nothing has the keyboard on a project's page goes to its prompt box: the box
/// takes the keyboard this frame, before it reads the frame's text. Not over a dialog, the palette,
/// a menu, the find bar or a pane open over the page, nor with Ctrl, ⌘ or Alt held.
fn redirect_typing(app: &CraftApp, ctx: &egui::Context) {
    let typed = ctx.input(|i| {
        !(i.modifiers.command || i.modifiers.ctrl || i.modifiers.alt)
            && i.events.iter().any(|e| match e {
                Event::Text(t) => t.chars().any(|c| !c.is_control()),
                Event::Ime(egui::ImeEvent::Commit(t) | egui::ImeEvent::Preedit { text: t, .. }) => !t.is_empty(),
                _ => false,
            })
    });
    if typed
        && commands::on_project(app)
        && page_free(app)
        && !app.state.palette.open
        && app.state.keys.find.is_none()
        && app.state.keys.chord.is_none()
        && app.state.panes.over.is_none()
        && !egui::Popup::is_any_open(ctx)
        && ctx.memory(|m| m.focused().is_none())
    {
        crate::project::focus_prompt(ctx);
    }
}

// ---- moving between panes ---------------------------------------------------------------------

/// The page's parts shown on the last frame, in F6's order.
fn present(app: &CraftApp) -> Vec<(Region, Rect)> {
    ORDER.iter().filter_map(|r| app.state.keys.regions.iter().find(|(x, _)| x == r).copied()).collect()
}

/// Moves the keyboard to the next part of the page (`forward`) or the previous one, skipping what
/// is folded or not there, and says which part it reached.
pub fn move_pane(app: &mut CraftApp, ctx: &egui::Context, forward: bool) {
    let parts = present(app);
    if parts.is_empty() {
        return;
    }
    let at = ctx.memory(|m| m.focused()).and_then(|id| ctx.read_response(id)).map(|r| r.rect.center());
    let here = at.and_then(|p| {
        let inside = |(_, rect): &&(Region, Rect)| rect.contains(p);
        parts.iter().filter(|(r, _)| r.on_top()).find(inside).or_else(|| parts.iter().find(inside)).map(|(r, _)| *r)
    });
    let n = parts.len();
    let to = match here.and_then(|h| parts.iter().position(|(r, _)| *r == h)) {
        Some(i) if forward => (i + 1) % n,
        Some(i) => (i + n - 1) % n,
        None if forward => 0,
        None => n - 1,
    };
    let region = parts[to].0;
    match region {
        Region::Sidebar => {
            if let Some(id) = app.state.keys.sidebar_first {
                ctx.memory_mut(|m| m.request_focus(id));
            }
        }
        Region::Feed => ctx.memory_mut(|m| m.request_focus(feed_id())),
        Region::NeedsYou => app.state.focus_needs_you = true,
        Region::Prompt => crate::project::focus_prompt(ctx),
        Region::Side => ctx.memory_mut(|m| m.request_focus(crate::project_side::tab_focus_id(app.state.side_tab))),
    }
    say(app, region.name());
}

// ---- drawing ----------------------------------------------------------------------------------

/// The size of `text` as a keycap.
fn cap_size(ui: &Ui, text: &str) -> (std::sync::Arc<egui::Galley>, Vec2) {
    let t = Tokens::get(ui.ctx());
    let g = ui.painter().layout_no_wrap(text.to_string(), egui::FontId::proportional(theme::TINY), t.text_dim);
    let size = g.size() + vec2(2.0 * theme::space::XS + 2.0, 4.0);
    (g, size)
}

fn paint_cap(ui: &Ui, rect: Rect, g: std::sync::Arc<egui::Galley>) {
    let t = Tokens::get(ui.ctx());
    ui.painter().rect(rect, t.r_sm(), t.field, egui::Stroke::new(1.0, t.card_border), egui::StrokeKind::Inside);
    ui.painter().galley(rect.center() - g.size() / 2.0, g, t.text_dim);
}

/// The steps of `k`, each a keycap, as the platform writes them.
fn steps(ctx: &egui::Context, k: Shortcut) -> Vec<String> {
    k.steps().into_iter().map(|s| commands::shortcut_text(ctx, s)).collect()
}

/// Paints `k`'s keycaps ending at `right_mid` (their right edge, their middle line); where they are.
pub fn keycaps(ui: &Ui, k: Shortcut, right_mid: Pos2) -> Rect {
    let caps: Vec<_> = steps(ui.ctx(), k).iter().map(|s| cap_size(ui, s)).collect();
    let gap = theme::space::XXS;
    let width: f32 = caps.iter().map(|(_, s)| s.x).sum::<f32>() + gap * caps.len().saturating_sub(1) as f32;
    let height = caps.iter().map(|(_, s)| s.y).fold(0.0, f32::max);
    let mut x = right_mid.x - width;
    let all = Rect::from_min_size(pos2(x, right_mid.y - height / 2.0), vec2(width, height));
    for (g, size) in caps {
        paint_cap(ui, Rect::from_min_size(pos2(x, right_mid.y - size.y / 2.0), size), g);
        x += size.x + gap;
    }
    all
}

/// The size [`keycaps`] paints `k` in.
pub fn keycaps_size(ui: &Ui, k: Shortcut) -> Vec2 {
    let caps: Vec<_> = steps(ui.ctx(), k).iter().map(|s| cap_size(ui, s).1).collect();
    let gap = theme::space::XXS;
    let width: f32 = caps.iter().map(|s| s.x).sum::<f32>() + gap * caps.len().saturating_sub(1) as f32;
    vec2(width, caps.iter().map(|s| s.y).fold(0.0, f32::max))
}

/// `k`'s keycaps laid out in `ui`, read by screen readers as the keys' words.
pub fn keycaps_widget(ui: &mut Ui, k: Shortcut) -> egui::Response {
    let words = k.format(ui.ctx());
    let (rect, resp) = ui.allocate_exact_size(keycaps_size(ui, k), egui::Sense::hover());
    keycaps(ui, k, pos2(rect.right(), rect.center().y));
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, &words));
    resp
}

/// The hint while a two-step shortcut waits, and the keyboard's live region. Call after the
/// palette, so the hint is over it.
pub fn overlay(app: &CraftApp, ctx: &egui::Context) {
    let t = Tokens::get(ctx);
    if app.state.keys.said.words.is_some() {
        egui::Area::new(Id::unique("keys-said")).order(egui::Order::Background).fixed_pos(Pos2::ZERO).interactable(false).show(ctx, |ui| {
            // A point of room: an area with nothing in it isn't shown, nor read.
            let (rect, _) = ui.allocate_exact_size(Vec2::splat(1.0), egui::Sense::hover());
            app.state.keys.said.node(ui, rect, Id::unique("keys-said-node"));
        });
    }
    // With the palette open the wait is shown in it (`chord_body`); here only when the palette's
    // key closed it (pressed again) or the macOS menu bar took the key.
    if app.state.keys.chord.is_none() || app.state.palette.open {
        return;
    }
    // Over the bottom of the window, clear of the prompt box on a project's page.
    let screen = ctx.content_rect();
    let composer = ctx.data(|d| d.get_temp::<Rect>(Id::unique("project-composer-clip"))).filter(|_| commands::on_project(app));
    let bottom = composer.map_or(screen.bottom() - theme::space::LG, |r| r.top() - theme::space::SM);
    let width = (screen.width() - 2.0 * theme::space::LG).min(560.0);
    egui::Area::new(Id::unique("chord-hint"))
        .order(egui::Order::Tooltip)
        .pivot(egui::Align2::CENTER_BOTTOM)
        .fixed_pos(pos2(screen.center().x, bottom))
        .interactable(false)
        .show(ctx, |ui| {
            egui::Frame::new()
                .fill(t.card)
                .stroke(egui::Stroke::new(1.0, t.card_border))
                .corner_radius(t.r_lg())
                .shadow(t.shadow_md)
                .inner_margin(theme::pad::PANEL)
                .show(ui, |ui| {
                    ui.set_max_width(width);
                    chord_body(app, ui);
                });
        });
}

/// What can follow the palette's key here, in the table's order; of a fold and a show sharing a
/// key, the one that would run.
fn continuations(app: &CraftApp) -> Vec<(Key, AppCommand)> {
    let mut next: Vec<(Key, AppCommand)> = Vec::new();
    for c in COMMANDS.iter().filter(|c| c.scope.applies(app)) {
        for k in c.keys {
            if let Shortcut::Chord(key) = k
                && !next.iter().any(|(x, _)| x == key)
                && let Some(run) = pick(app, |s| s == k, page_free(app))
            {
                next.push((*key, run));
            }
        }
    }
    next
}

/// The wait for a second key: the key pressed, "Waiting for a second key…", and each second key
/// with its command, two to a row. Drawn in the palette's place for its list while the palette
/// is open, else in a box of its own.
pub fn chord_body(app: &CraftApp, ui: &mut Ui) {
    let t = Tokens::get(ui.ctx());
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = theme::space::SM;
        keycaps_widget(ui, Shortcut::One(STARTER));
        ui.label(egui::RichText::new(tr("Waiting for a second key…")).size(theme::SMALL).color(t.text_dim));
    });
    ui.add_space(theme::space::SM);
    egui::Grid::new("chord-next").num_columns(4).spacing(vec2(theme::space::SM, theme::space::SM)).show(ui, |ui| {
        for (n, (key, run)) in continuations(app).into_iter().enumerate() {
            keycaps_widget(ui, Shortcut::One(egui::KeyboardShortcut::new(STARTER.modifiers, key)));
            ui.label(egui::RichText::new(commands::label(run)).size(theme::SMALL).color(t.text));
            if n % 2 == 1 {
                ui.end_row();
            }
        }
    });
}

/// The keyboard shortcuts list, from the command table: every command by its group, with its keys.
pub fn shortcuts_modal(ui: &mut Ui, close: &mut bool) {
    let t = Tokens::get(ui.ctx());
    ui.label(theme::heading(tr("Keyboard shortcuts"), theme::SECTION));
    ui.add_space(theme::space::XS);
    let starter = commands::shortcut_text(ui.ctx(), STARTER);
    let mac = ui.ctx().os().is_mac();
    let modifier = if mac { egui::ModifierNames::SYMBOLS } else { egui::ModifierNames::NAMES }.format(&STARTER.modifiers, mac);
    ui.add(
        egui::Label::new(
            egui::RichText::new(trf(
                "Two-step shortcuts start with {starter}: keep holding {modifier} and press the second key.",
                &[("starter", &starter), ("modifier", &modifier)],
            ))
            .color(t.text_dim),
        )
        .wrap(),
    );
    for area in commands::Area::ALL {
        ui.add_space(theme::space::MD);
        crate::widgets::caption(ui, &area.name());
        for c in COMMANDS.iter().filter(|c| c.area == area) {
            ui.horizontal(|ui| {
                ui.set_min_height(theme::ControlSize::Small.height());
                ui.label(egui::RichText::new(tr(c.label)).color(t.text));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    // Clear of the list's scroll bar.
                    ui.add_space(theme::space::MD);
                    if c.keys.is_empty() {
                        ui.label(egui::RichText::new(tr("No shortcut")).size(theme::SMALL).color(t.text_faint));
                    }
                    for (i, k) in c.keys.iter().enumerate().rev() {
                        keycaps_widget(ui, *k);
                        if i > 0 {
                            ui.label(egui::RichText::new(tr("or")).size(theme::SMALL).color(t.text_faint));
                        }
                    }
                });
            });
        }
    }
    ui.add_space(theme::space::LG);
    if crate::widgets::primary(ui, "Close").clicked() {
        *close = true;
    }
}

/// Which command a pane's tab runs, open or folded.
pub fn tab_command(pane: Pane, open: bool) -> AppCommand {
    match (pane, open) {
        (Pane::Sidebar, true) => AppCommand::FoldSidebar,
        (Pane::Sidebar, false) => AppCommand::ShowSidebar,
        (Pane::Side, true) => AppCommand::FoldSidePanel,
        (Pane::Side, false) => AppCommand::ShowSidePanel,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn press(key: Key, modifiers: Modifiers) -> Event {
        Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers }
    }

    fn waiting(since: f64) -> Reading {
        Reading { pending: Some(since), ate: false }
    }

    /// A small keymap: Ctrl+F is one step; the second keys B and P name commands, P one that
    /// doesn't work here.
    fn run(reading: &mut Reading, events: Vec<Event>, now: f64, held: bool) -> (Vec<Heard<char>>, Vec<Event>) {
        let mut events = events;
        let heard = scan(
            reading,
            &mut events,
            now,
            held,
            true,
            |k, m| (k == Key::F && m.matches_exact(Modifiers::COMMAND)).then_some('f'),
            |k| match k {
                Key::B => Second::Run('b'),
                Key::P => Second::Elsewhere,
                _ => Second::Unknown,
            },
        );
        (heard, events)
    }

    /// The palette's key, then a second key with the modifier held, runs the second key's
    /// command; neither key, nor text while it waits or after the second key, reaches the page.
    #[test]
    fn a_second_key_with_the_modifier_held_runs_its_command_and_types_nothing() {
        let mut r = Reading::default();
        let (heard, left) =
            run(&mut r, vec![Event::ModifiersChanged(Modifiers::COMMAND), press(Key::K, Modifiers::COMMAND), Event::Text("k".into())], 1.0, true);
        assert_eq!(heard, [Heard::Started]);
        assert_eq!(r.pending, Some(1.0));
        assert!(!left.iter().any(|e| matches!(e, Event::Key { pressed: true, .. } | Event::Text(_))), "the palette's key is the shortcut's: {left:?}");
        let (heard, left) = run(&mut r, vec![press(Key::B, Modifiers::COMMAND)], 1.5, true);
        assert_eq!(heard, [Heard::Chord('b')]);
        assert!(left.is_empty(), "nothing is left to type: {left:?}");
        assert_eq!(r.pending, None);
        // The second key's text, a frame later with the modifier still down, is the shortcut's too.
        let (_, left) = run(&mut r, vec![Event::Text("b".into())], 1.55, true);
        assert!(left.is_empty(), "{left:?}");
        // Once the modifier is up, typing types.
        let (_, left) = run(&mut r, vec![Event::ModifiersChanged(Modifiers::NONE), press(Key::C, Modifiers::NONE), Event::Text("c".into())], 1.6, false);
        assert!(left.iter().any(|e| matches!(e, Event::Text(t) if t == "c")), "{left:?}");
    }

    /// Esc, an unknown second key and the wait running out each cancel it, typing nothing; a
    /// key whose command doesn't work here says so.
    #[test]
    fn a_waiting_shortcut_cancels_on_esc_an_unknown_key_or_the_wait() {
        for (second, want) in [(Key::Escape, Heard::Cancelled), (Key::Q, Heard::Cancelled), (Key::P, Heard::Elsewhere)] {
            let mut r = waiting(0.0);
            let (heard, left) = run(&mut r, vec![press(second, Modifiers::COMMAND), Event::Text("q".into())], 0.5, true);
            assert_eq!((heard.as_slice(), r.pending), ([want].as_slice(), None), "{second:?}");
            assert!(left.is_empty(), "{second:?} reaches nothing: {left:?}");
        }
        // Esc without the modifier cancels too, and goes no further (it closes nothing else).
        let mut r = waiting(0.0);
        let (heard, left) = run(&mut r, vec![press(Key::Escape, Modifiers::NONE)], 0.5, true);
        assert_eq!(heard, [Heard::Cancelled]);
        assert!(left.is_empty());
        // Just before the wait is over it still waits; at it, it's cancelled.
        let mut r = waiting(0.0);
        assert!(run(&mut r, Vec::new(), CHORD_WAIT - 0.01, true).0.is_empty());
        assert_eq!(run(&mut r, Vec::new(), CHORD_WAIT, true).0, [Heard::Cancelled]);
        assert_eq!(r.pending, None);
    }

    /// Letting go of the modifier ends the wait without a command, and the next keys are the
    /// page's again (they type into the palette as before).
    #[test]
    fn letting_go_of_the_modifier_leaves_the_keys_to_the_page() {
        let mut r = waiting(0.0);
        let (heard, left) = run(&mut r, vec![Event::ModifiersChanged(Modifiers::NONE), press(Key::B, Modifiers::NONE), Event::Text("b".into())], 0.2, false);
        assert_eq!(heard, [Heard::Released]);
        assert_eq!(r.pending, None);
        assert!(left.iter().any(|e| matches!(e, Event::Text(t) if t == "b")), "b types: {left:?}");
        // Pressed and let go within one frame, as a quick press is: the palette opens, nothing waits.
        let mut r = Reading::default();
        let (heard, _) = run(
            &mut r,
            vec![Event::ModifiersChanged(Modifiers::COMMAND), press(Key::K, Modifiers::COMMAND), Event::ModifiersChanged(Modifiers::NONE)],
            0.0,
            false,
        );
        assert_eq!(heard, [Heard::Started, Heard::Released]);
        assert_eq!(r.pending, None);
    }

    /// One-step keys run once and are taken; other keys are left alone.
    #[test]
    fn a_one_step_shortcut_is_taken_and_other_keys_are_left() {
        let mut r = Reading::default();
        let (heard, left) = run(&mut r, vec![press(Key::F, Modifiers::COMMAND), press(Key::F, Modifiers::NONE)], 0.0, false);
        assert_eq!(heard, [Heard::Run('f')]);
        assert_eq!(left.len(), 1, "plain F is the page's: {left:?}");
    }
}
