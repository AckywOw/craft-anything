//! The two panes beside the page: the sidebar on the left and a project's side panel on the right.
//!
//! Each has a small tab on its inner edge, an arrow pointing the way the pane will go: it folds
//! the pane away, or brings it back. A folded side panel leaves only the tab at the window's edge;
//! a folded sidebar keeps its icons. Along the same edge a strip resizes the pane: drag it, or
//! with the keyboard on it press Left and Right; a double-click gives the pane its usual width.
//! Widths stay inside [`Limits`], and the page between the panes keeps a readable width. Both are
//! remembered across restarts (`crate::Prefs`).
//!
//! In a window too narrow for a pane beside the page, the pane stays folded, and its tab opens it
//! over the page (a shadow under it, the page dimmed) instead of squeezing the page: Escape, the
//! tab, or a click on the page closes it, and the keyboard goes back to the tab.
//!
//! The fold and the slide take [`Motion::Pane`], and happen at once with Reduce motion on.

use crate::i18n::tr;
use crate::motion::{self, Motion};
use crate::theme::{self, Tokens};
use crate::tooltip::{Hover as _, Tip};
use crate::widgets::NamedScroll as _;
use crate::{CraftApp, icons, widgets};
use egui::emath::GuiRounding as _;
use egui::{Id, Rangef, Rect, Sense, Ui, Vec2, pos2, vec2};

/// One of the two panes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Pane {
    /// The projects, on the left of every simple screen.
    Sidebar,
    /// A project's details, on the right of its page.
    Side,
}

/// How wide a pane can be, and when it fits beside the page.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Limits {
    pub min: f32,
    /// Its usual width, and what a double-click on its edge gives back.
    pub default: f32,
    pub max: f32,
    /// What the page beside it keeps, at the least, when the pane is made wider.
    pub page_min: f32,
    /// The room (the window for the sidebar, the page for the side panel) the pane needs to be
    /// beside the page; with less it is folded, and opens over the page.
    pub beside_from: f32,
}

impl Limits {
    /// `want` inside the limits, and narrow enough to leave the page its least width out of `room`.
    pub fn clamp(&self, want: f32, room: f32) -> f32 {
        let most = self.max.min(room - self.page_min).max(self.min);
        let want = if want.is_nan() { self.default } else { want };
        want.clamp(self.min, most).round()
    }

    /// Whether the pane fits beside the page in `room`.
    pub fn fits(&self, room: f32) -> bool {
        room >= self.beside_from
    }
}

/// The sidebar: its room is the window.
pub const SIDEBAR: Limits = Limits { min: 200.0, default: 248.0, max: 400.0, page_min: 600.0, beside_from: 900.0 };
/// A project's side panel: its room is the page beside the sidebar.
pub const SIDE: Limits = Limits { min: 260.0, default: 300.0, max: 520.0, page_min: 600.0, beside_from: 860.0 };
/// How far one press of Left or Right moves a pane's edge.
pub const STEP: f32 = 16.0;

/// The tab on a pane's edge: its size, and how much of it is inside the pane (the rest stands
/// out over the page, in the page's margin).
pub const TAB: Vec2 = vec2(16.0, 40.0);
pub(crate) const TAB_IN: f32 = 6.0;
/// How wide the strip that resizes a pane is, centred on its edge.
const STRIP: f32 = 8.0;
/// How much of the page a pane open over it leaves in view, at the least.
const OVER_GAP: f32 = 48.0;
/// How wide the tab's target is, at the least: its drawn 16 points and room beside them
/// ([`target_rect`]).
const TARGET_W: f32 = 24.0;
/// The room between a tab's target and what is on the page beside it.
const TAB_GAP: f32 = 4.0;

/// What dims the page under a pane open over it: the shadow's colour, made solid and then thinned,
/// more in the dark theme (whose page is already dark) than in the light one, where the shadow's
/// own faint colour would hardly show.
pub(crate) fn scrim(t: &Tokens) -> egui::Color32 {
    t.shadow.to_opaque().gamma_multiply(if t.dark() { 0.5 } else { 0.3 })
}

impl Pane {
    pub fn limits(self) -> &'static Limits {
        match self {
            Pane::Sidebar => &SIDEBAR,
            Pane::Side => &SIDE,
        }
    }

    /// +1 when the pane gets wider as its edge moves right (the sidebar), -1 when it gets wider as
    /// its edge moves left (the side panel).
    fn grows(self) -> f32 {
        match self {
            Pane::Sidebar => 1.0,
            Pane::Side => -1.0,
        }
    }

    /// What the tab says, translated: what pressing it does, as its command is named.
    pub fn handle_label(self, open: bool) -> String {
        crate::commands::label(crate::keys::tab_command(self, open))
    }

    /// Where the keyboard's F6 finds the pane.
    fn region(self) -> crate::keys::Region {
        match self {
            Pane::Sidebar => crate::keys::Region::Sidebar,
            Pane::Side => crate::keys::Region::Side,
        }
    }

    /// The arrow points the way the pane goes: toward its window edge to fold, away to show.
    fn arrow(self, open: bool) -> &'static str {
        match (self, open) {
            (Pane::Sidebar, true) | (Pane::Side, false) => "chevron-left",
            (Pane::Sidebar, false) | (Pane::Side, true) => "chevron-right",
        }
    }

    fn width_label(self) -> String {
        match self {
            Pane::Sidebar => tr("Sidebar width"),
            Pane::Side => tr("Side panel width"),
        }
    }

    fn name(self) -> String {
        match self {
            Pane::Sidebar => tr("Sidebar"),
            Pane::Side => tr("Side panel"),
        }
    }

    /// What a screen reader hears when the pane is shown (`open`) or folded.
    fn said(self, open: bool) -> String {
        match (self, open) {
            (Pane::Sidebar, true) => tr("Sidebar shown"),
            (Pane::Sidebar, false) => tr("Sidebar folded"),
            (Pane::Side, true) => tr("Side panel shown"),
            (Pane::Side, false) => tr("Side panel folded"),
        }
    }

    fn index(self) -> usize {
        match self {
            Pane::Sidebar => 0,
            Pane::Side => 1,
        }
    }
}

/// What the panes are doing now; not remembered across restarts.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Live {
    /// The pane open over the page, in a window too narrow for it beside the page.
    pub over: Option<Pane>,
    /// Each pane had no room beside the page on the last frame it was drawn.
    narrow: [bool; 2],
    /// The width of what the panes and the page share, and what each pane takes of it once it is at
    /// rest.
    window: f32,
    rest: [f32; 2],
    /// Each pane is on its way there.
    sliding: [bool; 2],
    /// The keyboard goes to this pane's tab on the next frame (it opened over the page, or closed).
    focus: Option<Pane>,
    /// The last fold or show, as a screen reader hears it.
    said: crate::keys::Said,
    /// The screen and project on the frame before.
    page: Option<(crate::state::Screen, Option<std::path::PathBuf>)>,
}

impl Live {
    /// Whether `pane` had no room beside the page when it was last drawn.
    pub fn narrow(&self, pane: Pane) -> bool {
        self.narrow[pane.index()]
    }

    fn set_narrow(&mut self, pane: Pane, narrow: bool) {
        self.narrow[pane.index()] = narrow;
        if !narrow && self.over == Some(pane) {
            self.over = None;
        }
    }

    /// `pane` takes `shown` of the room beside it now, and `rest` once it is at rest.
    fn set_rest(&mut self, pane: Pane, shown: f32, rest: f32) {
        self.rest[pane.index()] = rest;
        self.sliding[pane.index()] = shown != rest;
    }

    /// While a pane slides, how wide the page beside the panes will be when it is there: the page
    /// is laid out at that width from the first frame, as text wrapped anew on every frame is
    /// slow. None at rest.
    pub fn page_to_be(&self) -> Option<f32> {
        self.sliding.contains(&true).then(|| self.window - self.rest.iter().sum::<f32>())
    }
}

/// Whether `id` is a pane's tab.
pub(crate) fn is_tab(id: Id) -> bool {
    [Pane::Sidebar, Pane::Side].into_iter().any(|pane| id == tab_id(pane))
}

fn tab_id(pane: Pane) -> Id {
    Id::unique(("pane-handle", pane))
}

/// The width the person gave `pane`.
pub fn width(app: &CraftApp, pane: Pane) -> f32 {
    match pane {
        Pane::Sidebar => app.state.sidebar_width,
        Pane::Side => app.state.side_width,
    }
}

fn set_width(app: &mut CraftApp, pane: Pane, w: f32) {
    match pane {
        Pane::Sidebar => app.state.sidebar_width = w,
        Pane::Side => app.state.side_width = w,
    }
}

/// Whether the person folded `pane` away (a narrow window folds it too, without changing this).
pub fn folded(app: &CraftApp, pane: Pane) -> bool {
    match pane {
        Pane::Sidebar => app.state.sidebar_folded,
        Pane::Side => app.state.side_folded,
    }
}

/// Whether `pane` is in view: beside the page, or over it in a narrow window.
pub fn is_open(app: &CraftApp, pane: Pane) -> bool {
    if app.state.panes.narrow(pane) { app.state.panes.over == Some(pane) } else { !folded(app, pane) }
}

/// Shows `pane` or folds it away: beside the page when there is room, which is remembered, and
/// over the page when there isn't. The tab and the palette's commands both come here.
pub fn set_open(app: &mut CraftApp, pane: Pane, open: bool) {
    if is_open(app, pane) != open {
        app.state.panes.said.say(pane.said(open));
    }
    let live = &mut app.state.panes;
    if live.narrow(pane) {
        let was = live.over == Some(pane);
        if open {
            live.over = Some(pane);
        } else if was {
            live.over = None;
        }
        // The keyboard goes into the pane with it, and back to its tab when it goes.
        if open != was {
            live.focus = Some(pane);
        }
        return;
    }
    match pane {
        Pane::Sidebar => app.state.sidebar_folded = !open,
        Pane::Side => app.state.side_folded = !open,
    }
}

/// Says through a live region that a pane was folded or shown, without moving the keyboard: the
/// palette's commands change a pane away from where the keyboard is. Drawn on every frame once
/// something has been said, so a screen reader hears each change.
fn announce(ui: &mut Ui, app: &CraftApp) {
    app.state.panes.said.node(ui, Rect::from_min_size(ui.cursor().min, Vec2::ZERO), Id::unique("pane-said"));
}

/// Another screen or project is on: a pane that was open over the last one closes with it, so it
/// neither dims the new page nor takes its first Escape. Call at the start of a frame, before its
/// keys are read. The keyboard goes back to the sidebar's tab if it was in the sidebar.
pub fn follow_page(app: &mut CraftApp, ctx: &egui::Context) {
    let page = (app.state.screen, app.workspace.as_ref().map(|w| w.root.clone()));
    let before = app.state.panes.page.replace(page.clone());
    if before.is_none_or(|b| b == page) {
        return;
    }
    let was = app.state.panes.over.take();
    let focused = ctx.memory(|m| m.focused()).and_then(|id| ctx.read_response(id)).map(|r| r.rect);
    let in_sidebar = was == Some(Pane::Sidebar) && focused.is_some_and(|r| crate::keys::is_in(app, crate::keys::Region::Sidebar, r));
    app.state.panes.focus = in_sidebar.then_some(Pane::Sidebar);
}

/// Closes the pane open over the page, if one is (Escape). Whether one was.
pub fn close_over(app: &mut CraftApp) -> bool {
    match app.state.panes.over {
        Some(pane) => {
            set_open(app, pane, false);
            true
        }
        None => false,
    }
}

/// The sidebar, at the left of `ui`, with its tab, its strip and, in a narrow window, its
/// full width over the page when opened. `add` draws its contents, folded to icons or not.
pub fn sidebar(app: &mut CraftApp, ui: &mut Ui, add: impl Fn(&mut CraftApp, &mut Ui, bool)) {
    let ctx = ui.ctx().clone();
    let t = Tokens::get(&ctx);
    let body = ui.available_rect_before_wrap();
    announce(ui, app);
    let narrow = !SIDEBAR.fits(body.width());
    app.state.panes.set_narrow(Pane::Sidebar, narrow);
    let over_t = slide(&ctx, Pane::Sidebar, app.state.panes.over == Some(Pane::Sidebar));
    let fold = narrow || app.state.sidebar_folded;
    let full = SIDEBAR.clamp(app.state.sidebar_width, body.width());
    let open_t = motion::ease(&ctx, Id::unique("sidebar-open"), !fold, Motion::Pane);
    let shown = on_the_way(&ctx, crate::sidebar::FOLDED, full, open_t);
    app.state.panes.window = body.width();
    app.state.panes.set_rest(Pane::Sidebar, shown, if fold { crate::sidebar::FOLDED } else { full });
    let rect = egui::Panel::left("app-sidebar")
        .exact_size(shown)
        .resizable(false)
        .frame(egui::Frame::new().fill(t.chrome).inner_margin(theme::pad::GUTTER))
        .show(ui, |ui| {
            // While it is open over the page its icons are under it: drawn once, not twice.
            if over_t == 0.0 {
                crate::guard_ui(ui, "sidebar", |ui| add(app, ui, fold));
            }
        })
        .response
        .rect;
    if !fold && open_t >= 1.0 {
        strip(ui, app, Pane::Sidebar, Edge { x: rect.right(), ys: rect.y_range(), fixed: rect.left(), room: body.width(), shown: full });
    }
    // Folded to icons, F6 passes it by.
    if !fold && over_t == 0.0 {
        crate::keys::region(app, crate::keys::Region::Sidebar, rect);
    }
    if over_t > 0.0 {
        over(&ctx, app, Pane::Sidebar, Over { room: body, top: body.top(), t: over_t }, |app, ui| add(app, ui, false));
    } else {
        handle_area(&ctx, app, Pane::Sidebar, rect.right(), body.center().y);
    }
}

/// The side panel's scrolling contents, drawn by `add`. The scroll area runs to the pane's edge
/// ([`theme::pad::ROOMY_SCROLLING`] leaves no margin on the right), so its bar sits near that
/// edge; the contents keep the pane's full right inset inside it, the same as on the left, which
/// holds the bar's room and puts the rest between the bar and the cards. The inset is kept whether
/// the bar shows or not, so nothing moves when it appears.
fn scrolling(app: &mut CraftApp, ui: &mut Ui, add: impl FnOnce(&mut CraftApp, &mut Ui)) {
    let inset = f32::from(theme::pad::ROOMY.right).max(theme::SCROLL_ROOM);
    let width = (ui.available_width() - inset).max(0.0);
    egui::ScrollArea::vertical().named(tr("Side panel")).auto_shrink([false, true]).show(ui, |ui| {
        ui.set_max_width(width);
        add(app, ui);
    });
}

/// A project's side panel, at the right of `ui` under its bar, with its tab and strip; in a
/// narrow window it is folded and opens over `page`. `add` draws its contents.
pub fn side(app: &mut CraftApp, ui: &mut Ui, page: Rect, add: impl Fn(&mut CraftApp, &mut Ui)) {
    let ctx = ui.ctx().clone();
    let t = Tokens::get(&ctx);
    let room = ui.available_rect_before_wrap();
    // While the sidebar slides, by the room there will be, so both go at once and to the width
    // they keep.
    let live = &app.state.panes;
    let room_to_be = if live.sliding[Pane::Sidebar.index()] { live.window - live.rest[Pane::Sidebar.index()] } else { room.width() };
    let narrow = !SIDE.fits(room_to_be);
    app.state.panes.set_narrow(Pane::Side, narrow);
    let over_t = slide(&ctx, Pane::Side, app.state.panes.over == Some(Pane::Side));
    let full = SIDE.clamp(app.state.side_width, room_to_be);
    let open = !narrow && !app.state.side_folded;
    let open_t = motion::ease(&ctx, Id::unique("side-open"), open, Motion::Pane);
    let width = on_the_way(&ctx, 0.0, full, open_t);
    app.state.panes.set_rest(Pane::Side, width, if open { full } else { 0.0 });
    let mut edge = room.right() - TAB_IN;
    if width > 0.0 {
        let rect = egui::Panel::right("project-side")
            .exact_size(width)
            .resizable(false)
            .frame(egui::Frame::new().fill(t.canvas))
            .show(ui, |ui| {
                if over_t > 0.0 {
                    return;
                }
                // Its contents keep their width and slide in with the panel's edge.
                let panel = ui.max_rect();
                let content = Rect::from_min_max(pos2(panel.right() - full, panel.top()), panel.max);
                ui.scope_builder(egui::UiBuilder::new().max_rect(content), |ui| {
                    egui::Frame::new().inner_margin(theme::pad::ROOMY_SCROLLING).show(ui, |ui| {
                        ui.set_min_height(ui.available_height());
                        // Full width, so the scroll bar runs at the pane's edge, not beside
                        // whatever is widest in it.
                        scrolling(app, ui, &add);
                    });
                });
            })
            .response
            .rect;
        // Its tab stops where it is once the panel is folded, not past it.
        edge = rect.left().min(edge);
        if over_t == 0.0 {
            crate::keys::region(app, crate::keys::Region::Side, rect);
        }
        if open_t >= 1.0 {
            strip(ui, app, Pane::Side, Edge { x: rect.left(), ys: rect.y_range(), fixed: rect.right(), room: room.width(), shown: full });
        }
    }
    if over_t > 0.0 {
        over(&ctx, app, Pane::Side, Over { room: page, top: room.top(), t: over_t }, add);
    } else {
        handle_area(&ctx, app, Pane::Side, edge, page.center().y);
    }
}

/// How wide a pane is on its way from `folded` to `full`, on a whole pixel while it moves.
fn on_the_way(ctx: &egui::Context, folded: f32, full: f32, t: f32) -> f32 {
    let w = egui::lerp(folded..=full, t);
    if t > 0.0 && t < 1.0 { w.round_to_pixels(ctx.pixels_per_point()) } else { w }
}

/// How far a pane open over the page has slid in: 0 gone, 1 all the way.
fn slide(ctx: &egui::Context, pane: Pane, open: bool) -> f32 {
    motion::ease(ctx, Id::unique(("pane-over-slide", pane)), open, Motion::Pane)
}

/// Where a pane open over the page goes: the page it dims, its own top, and how far it has slid.
struct Over {
    room: Rect,
    top: f32,
    t: f32,
}

/// `pane` over the page, sliding in from its window edge, with a shadow under it and the page
/// dimmed; a click on the page closes it. Its tab goes with it, on its inner edge.
fn over(ctx: &egui::Context, app: &mut CraftApp, pane: Pane, at: Over, add: impl FnOnce(&mut CraftApp, &mut Ui)) {
    let t = Tokens::get(ctx);
    let open = app.state.panes.over == Some(pane);
    let Over { room, top, t: shown } = at;
    let w = pane.limits().clamp(width(app, pane), f32::INFINITY).min(room.width() - OVER_GAP).max(0.0);
    let in_view = on_the_way(ctx, 0.0, w, shown);
    let left = match pane {
        Pane::Sidebar => room.left() + in_view - w,
        Pane::Side => room.right() - in_view,
    };
    let rect = Rect::from_min_max(pos2(left, top), pos2(left + w, room.bottom()));
    if open {
        crate::keys::region(app, pane.region(), rect);
    }
    let (fill, margin) = match pane {
        Pane::Sidebar => (t.chrome, theme::pad::GUTTER),
        Pane::Side => (t.canvas, theme::pad::ROOMY_SCROLLING),
    };
    egui::Area::new(Id::unique(("pane-over", pane)))
        .order(egui::Order::Middle)
        .fixed_pos(room.min)
        .constrain(false)
        .sense(Sense::hover())
        .fade_in(false)
        .interactable(open)
        .role(egui::accesskit::Role::Group)
        .accessible_name(pane.name())
        .show(ctx, |ui| {
            ui.set_clip_rect(room);
            ui.expand_to_include_rect(room);
            ui.painter().rect_filled(room, 0.0, scrim(&t).gamma_multiply(shown));
            // A click on the dimmed page closes the pane, and goes no further.
            if ui.interact(room, Id::unique(("pane-scrim", pane)), Sense::CLICK).clicked() {
                set_open(app, pane, false);
            }
            ui.painter().add(t.shadow_lg.as_shape(rect, egui::CornerRadius::ZERO));
            ui.painter().rect_filled(rect, 0.0, fill);
            let edge = match pane {
                Pane::Sidebar => rect.right(),
                Pane::Side => rect.left(),
            };
            // A line along its inner edge, as beside the page: on a dark page the shadow is faint.
            ui.painter().vline(edge, rect.y_range(), egui::Stroke::new(1.0, t.separator));
            // The pane's own empty room isn't the page.
            let _ = ui.interact(rect, Id::unique(("pane-over-body", pane)), Sense::CLICK);
            let inner = rect - margin;
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(inner).layout(egui::Layout::top_down(egui::Align::Min)));
            child.set_clip_rect(rect.intersect(room));
            match pane {
                Pane::Sidebar => add(app, &mut child),
                Pane::Side => {
                    child.set_min_height(inner.height());
                    scrolling(app, &mut child, add);
                }
            }
            handle(ui, app, pane, edge, room.center().y);
        });
}

/// The tab on `pane`'s edge at `edge_x`, centred on `y`, and where it takes a click
/// ([`target_rect`]). Both are on egui's grid (32nds of a point): the middle of a page, or a
/// sliding edge on a whole pixel, needn't be, and a debug build writes "Unaligned" over what isn't.
fn tab_rects(ctx: &egui::Context, pane: Pane, edge_x: f32, y: f32) -> (Rect, Rect) {
    let edge_x = edge_x.round_ui();
    let left = match pane {
        Pane::Sidebar => edge_x - TAB_IN,
        Pane::Side => edge_x - (TAB.x - TAB_IN),
    };
    let tab = Rect::from_min_size(pos2(left, (y - TAB.y / 2.0).round_ui()), TAB);
    (tab, target_rect(ctx, pane, tab, edge_x))
}

/// `margin` for a page between the panes, wide enough at the sides that the tabs' targets, which
/// reach into the page, never cover what is on it.
pub fn clear_of_tabs(margin: egui::Margin) -> egui::Margin {
    // How far a target reaches past a pane's edge (a folded side panel's, from the window's edge,
    // reaches its whole width), and a little room after it.
    let reach = (TARGET_W + TAB_GAP).round() as i8;
    egui::Margin { left: margin.left.max(reach - TAB_IN as i8), right: margin.right.max(reach), ..margin }
}

/// How far a project's side panel's tab takes clicks into the page, from the page's right edge, so
/// the page's scroll bars can stay out of it: half its target beside the panel; folded (or in a
/// window too narrow for it beside the page), all of it, which sits at the window's edge. It goes
/// by how the panel was drawn on this frame: its tab is pressed after that, and the page would be
/// laid out anew on that frame, before the panel sets out, and again on the next.
pub fn side_tab_reach(app: &CraftApp) -> f32 {
    if app.state.panes.rest[Pane::Side.index()] == 0.0 { TARGET_W } else { TARGET_W / 2.0 }
}

/// Where the tab takes a click: the drawn tab, widened to a target of [`TARGET_W`]. The sidebar's
/// is widened over the page's margin (its own contents come close to its edge). The side panel's
/// is centred on the panel's edge, half in the panel's wide inset, where nothing is, because the
/// page's scroll bar runs beside the other half; folded, it ends at the window's edge.
fn target_rect(ctx: &egui::Context, pane: Pane, tab: Rect, edge_x: f32) -> Rect {
    match pane {
        Pane::Sidebar => Rect::from_min_max(tab.min, pos2(tab.right().max(tab.left() + TARGET_W), tab.bottom())),
        Pane::Side => {
            let right = (edge_x + TARGET_W / 2.0).min(ctx.content_rect().right()).max(tab.right());
            Rect::from_min_max(pos2((right - TARGET_W).min(tab.left()), tab.top()), pos2(right, tab.bottom()))
        }
    }
}

/// The tab, on a layer of its own over the page, so the part that stands out isn't covered.
fn handle_area(ctx: &egui::Context, app: &mut CraftApp, pane: Pane, edge_x: f32, y: f32) {
    let (_, target) = tab_rects(ctx, pane, edge_x, y);
    egui::Area::new(Id::unique(("pane-handle-area", pane)))
        .order(egui::Order::Middle)
        .fixed_pos(target.min)
        .constrain(false)
        .sense(Sense::hover())
        .fade_in(false)
        .show(ctx, |ui| handle(ui, app, pane, edge_x, y));
}

/// The tab: the same widget wherever it is drawn (beside the page, at the window's edge, on a
/// pane open over the page), so the keyboard stays on it as it moves.
fn handle(ui: &mut Ui, app: &mut CraftApp, pane: Pane, edge_x: f32, y: f32) {
    let t = Tokens::get(ui.ctx());
    let open = is_open(app, pane);
    let (rect, target) = tab_rects(ui.ctx(), pane, edge_x, y);
    ui.expand_to_include_rect(target);
    let id = tab_id(pane);
    let resp = ui.interact(target, id, Sense::click());
    if app.state.panes.focus == Some(pane) {
        app.state.panes.focus = None;
        ui.memory_mut(|m| m.request_focus(id));
    }
    let h = widgets::hover_t(ui, &resp);
    ui.painter().rect(rect, t.radius_sm, theme::mix(t.field, t.hover, h), egui::Stroke::new(1.0, t.card_border), egui::StrokeKind::Inside);
    icons::paint(ui, rect, pane.arrow(open), theme::icon::XS, theme::mix(t.icon, t.text, h));
    widgets::focus_ring(ui, &resp, rect);
    let label = pane.handle_label(open);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &label));
    ui.ctx().accesskit_node_builder(id, |n| n.set_expanded(open));
    // The tooltip adds the command's keys.
    let tip = Tip::titled(label.as_str()).command(crate::keys::tab_command(pane, open));
    let resp = resp.tip(tip).on_hover_cursor(egui::CursorIcon::PointingHand);
    if resp.clicked() {
        set_open(app, pane, !open);
    }
}

/// A pane's edge, for its strip: where it is and over which heights, the pane's fixed edge (at
/// the window's side), the room it shares with the page and the width it has.
struct Edge {
    x: f32,
    ys: Rangef,
    fixed: f32,
    room: f32,
    shown: f32,
}

/// The strip along a pane's edge that resizes it.
fn strip(ui: &mut Ui, app: &mut CraftApp, pane: Pane, edge: Edge) {
    let t = Tokens::get(ui.ctx());
    let lim = pane.limits();
    let id = Id::unique(("pane-strip", pane));
    let rect = Rect::from_x_y_ranges(Rangef::new(edge.x - STRIP / 2.0, edge.x + STRIP / 2.0), edge.ys);
    let resp = ui.interact(rect, id, Sense::click_and_drag());
    let label = pane.width_label();
    let most = lim.clamp(lim.max, edge.room);
    resp.widget_info(|| {
        let mut info = egui::WidgetInfo::labeled(egui::Role::Splitter, true, &label);
        info.value = Some(f64::from(edge.shown));
        info
    });
    ui.ctx().accesskit_node_builder(id, |n| {
        n.set_orientation(egui::accesskit::Orientation::Vertical);
        n.set_min_numeric_value(f64::from(lim.min));
        n.set_max_numeric_value(f64::from(most));
        n.set_numeric_value_step(f64::from(STEP));
        n.add_action(egui::accesskit::Action::Increment);
        n.add_action(egui::accesskit::Action::Decrement);
    });
    let resp = resp.on_hover_cursor(egui::CursorIcon::ResizeHorizontal).tip(tr("Drag to resize; double-click for the usual width"));
    if resp.hovered() || resp.dragged() {
        ui.painter().vline(edge.x, edge.ys, egui::Stroke::new(2.0, if resp.dragged() { t.accent } else { t.text_faint }));
    }
    widgets::focus_ring(ui, &resp, rect);
    let want = if resp.double_clicked() {
        Some(lim.default)
    } else if let Some(p) = resp.interact_pointer_pos().filter(|_| resp.dragged()) {
        Some(pane.grows() * (p.x - edge.fixed))
    } else {
        // Assistive technology's Increment and Decrement, and Left and Right with the keyboard on it.
        let mut steps = ui.input(|i| {
            i.num_accesskit_action_requests(id, egui::accesskit::Action::Increment) as f32
                - i.num_accesskit_action_requests(id, egui::accesskit::Action::Decrement) as f32
        });
        if resp.has_focus() {
            ui.memory_mut(|m| m.set_focus_lock_filter(id, egui::EventFilter { horizontal_arrows: true, ..Default::default() }));
            let keys = ui.input(|i| f32::from(i8::from(i.key_pressed(egui::Key::ArrowRight)) - i8::from(i.key_pressed(egui::Key::ArrowLeft))));
            steps += pane.grows() * keys;
        }
        (steps != 0.0).then_some(edge.shown + steps * STEP)
    };
    if let Some(w) = want {
        set_width(app, pane, lim.clamp(w, edge.room));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A width stays inside its limits, and never takes the page below its least width.
    #[test]
    fn a_width_stays_inside_its_limits_and_leaves_the_page_its_room() {
        for lim in [SIDEBAR, SIDE] {
            let wide = 4000.0;
            assert_eq!(lim.clamp(lim.min - 50.0, wide), lim.min, "narrower than the least");
            assert_eq!(lim.clamp(lim.max + 50.0, wide), lim.max, "wider than the most");
            let between = (lim.min + lim.max) / 2.0;
            assert_eq!(lim.clamp(between, wide), between.round(), "a width inside is kept");
            assert_eq!(lim.clamp(f32::NAN, wide), lim.default, "nothing readable: the usual width");
            // In a room just big enough to have it beside the page, the page keeps its least.
            let room = lim.beside_from;
            let w = lim.clamp(lim.max, room);
            assert!(room - w >= lim.page_min, "the page has {} of {room}", room - w);
            assert!(w >= lim.min);
        }
    }

    /// Below its room a pane is not beside the page, and at its room it is.
    #[test]
    fn a_pane_fits_beside_the_page_only_with_room_for_both() {
        for lim in [SIDEBAR, SIDE] {
            assert!(lim.fits(lim.beside_from));
            assert!(!lim.fits(lim.beside_from - 1.0));
            assert!(lim.beside_from >= lim.min + lim.page_min, "at its least it leaves the page room");
        }
    }

    /// In both themes the page under a pane open over it is plainly darker than the page itself.
    #[test]
    fn the_scrim_plainly_dims_the_page_in_both_themes() {
        for kind in [theme::ThemeKind::Studio, theme::ThemeKind::StudioLight] {
            let t = Tokens::for_kind(kind);
            let page = t.canvas;
            // A premultiplied colour over the page: what shows through is the page less the scrim's alpha.
            let s = scrim(&t);
            let keep = 1.0 - f32::from(s.a()) / 255.0;
            let under = |c: u8, sc: u8| f32::from(c) * keep + f32::from(sc);
            for (c, sc) in [(page.r(), s.r()), (page.g(), s.g()), (page.b(), s.b())] {
                assert!(under(c, sc) <= f32::from(c) * 0.8, "{kind:?}: the page under the scrim is a fifth darker at least");
            }
        }
    }
}
