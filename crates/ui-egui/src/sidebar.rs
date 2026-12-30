//! The left sidebar on the Simple screens: New project (make something, or just look inside
//! something), pinned builds (`crate::pins`), your projects, and at the bottom the light or dark
//! switch and Settings. Chrome background, quiet section captions, rounded rows with a soft fill
//! on the one that's open. It folds to icons, and is resized, from its edge (`crate::panes`).

use crate::i18n::tr;
use crate::make::{ago, status_shown};
use crate::state::Screen;
use crate::theme::{self, ControlSize, ThemeKind, Tokens};
use crate::tooltip::{Hover as _, Tip, Tone};
use crate::widgets::NamedScroll as _;
use crate::{CraftApp, icons, widgets};
use egui::{RichText, Sense, Ui, Vec2};

/// How far a row's icon is from the left of the rows at full width, to its middle. The folded
/// strip's icons are on the same line, so folding moves none of them sideways.
const ICON_X: f32 = 22.0;
/// How wide a row is in the folded strip, around its icon.
const FOLDED_ROW: f32 = 28.0;
/// Folded to icons: a row, and beside it, whether the projects scroll or not, the room a scroll bar
/// takes anywhere in the app, clear of the pane's tab, which reaches into the strip.
pub const FOLDED: f32 = theme::pad::GUTTER.left as f32 + ICON_X + FOLDED_ROW / 2.0 + theme::SCROLL_ROOM + crate::panes::TAB_IN;
const ROW_H: f32 = 34.0;
/// Room above the first row and below Settings.
const EDGE: f32 = 14.0;
/// The light or dark switch's height.
const THEME_H: f32 = ControlSize::Medium.height();

/// The sidebar's contents, folded to icons (`fold`) or with their names.
pub fn show(app: &mut CraftApp, ui: &mut Ui, fold: bool) {
    ui.data_mut(|d| d.insert_temp(egui::Id::unique("sidebar-folded"), fold));
    if !fold {
        let rule = ui.max_rect().x_range();
        return contents(app, ui, fold, rule);
    }
    let all = ui.max_rect();
    let left = all.left() + ICON_X - FOLDED_ROW / 2.0;
    let column = egui::Rect::from_x_y_ranges(left..=left + FOLDED_ROW, all.y_range());
    ui.scope_builder(egui::UiBuilder::new().max_rect(column), |ui| contents(app, ui, fold, all.x_range()));
}

/// [`show`] in the room its rows have, with `rule` the width of the line over the bottom ones.
fn contents(app: &mut CraftApp, ui: &mut Ui, fold: bool, rule: egui::Rangef) {
    let t = Tokens::get(ui.ctx());
    let w = ui.available_width();
    // The theme switch and Settings sit at the bottom under a rule, Settings as far from the
    // window's edge as New project is from the title bar; everything else scrolls above them.
    let gap = ui.spacing().item_spacing.y;
    // In the smallest window at 200% the rows above are cut short before the switch and Settings
    // are pushed out of the window.
    let top_h = (ui.available_height() - (gap + 10.0 + THEME_H + gap + ROW_H + EDGE)).max(0.0);
    let top = egui::Rect::from_min_size(ui.cursor().min, Vec2::new(w, top_h));
    let mut list = ui.new_child(egui::UiBuilder::new().max_rect(top).layout(egui::Layout::top_down(egui::Align::Min)));
    list.set_clip_rect(with_ring(with_bar(top, fold), fold).intersect(ui.clip_rect()));
    // Too short for the rows over the projects and one project under them (the smallest window at
    // 200%, sooner in Advanced mode with its workbench row), all of it scrolls together; else only
    // the projects do.
    let head_id = egui::Id::unique("sidebar-head");
    let short = |ui: &Ui| ui.data(|d| d.get_temp::<f32>(head_id)).is_some_and(|head| head + ROW_H > top_h);
    let whole = short(ui);
    let head = if whole { scroll(&mut list, tr("Sidebar"), fold, |ui| rows(app, ui, fold, true)) } else { rows(app, &mut list, fold, false) };
    ui.data_mut(|d| d.insert_temp(head_id, head));
    if short(ui) != whole {
        ui.ctx().request_discard("the sidebar's rows no longer fit, or fit again");
    }
    ui.advance_cursor_after_rect(top);
    // As the title bar's rules: `separator` can't be seen on the chrome in Studio Light.
    ui.painter().hline(rule, ui.cursor().top() + 1.0, egui::Stroke::new(1.0, t.card_border));
    ui.add_space(theme::space::MD);
    theme_switch(app, ui, fold);
    // Settings is a dialog, not a place: its row never takes the chosen look, which belongs to the
    // one place you are (the dialog shows that it is open).
    let settings = row_with(ui, crate::icons::Meaning::Settings.icon(), "Settings", None, None);
    let settings = settings.tip(Tip::titled(tr("Settings")).command(crate::palette::AppCommand::Settings));
    if settings.clicked() {
        app.state.settings_open = !app.state.settings_open;
    }
}

/// `rows` with the room of their scroll bar. Folded, that is beside the rows, which keep their width
/// and the line of their icons whether there is a bar or not; at full width the rows give way to it.
fn with_bar(mut rows: egui::Rect, fold: bool) -> egui::Rect {
    if fold {
        rows.max.x += theme::SCROLL_ROOM;
    }
    rows
}

/// Where rows can paint: folded, a little left of them too, so the ring round the one with the
/// keyboard is as whole there as on the scroll bar's side.
fn with_ring(mut clip: egui::Rect, fold: bool) -> egui::Rect {
    if fold {
        clip.min.x -= theme::space::XS;
    }
    clip
}

/// Rows that scroll, drawn by `add`, in the room left in `ui`.
fn scroll<R>(ui: &mut Ui, name: String, fold: bool, add: impl FnOnce(&mut Ui) -> R) -> R {
    let rows = ui.available_rect_before_wrap();
    ui.scope_builder(egui::UiBuilder::new().max_rect(with_bar(rows, fold)), |ui| {
        let area = egui::ScrollArea::vertical().named(name).auto_shrink([false, false]);
        area.show(ui, |ui| {
            if fold {
                ui.set_max_width(rows.width());
                ui.set_clip_rect(with_ring(ui.clip_rect(), fold));
            }
            add(ui)
        })
        .inner
    })
    .inner
}

/// A control the keyboard comes to is brought into view, where the sidebar's rows scroll
/// (`scrolls`). Everything in [`rows`] that takes the focus goes through here.
pub(crate) fn seen(scrolls: bool, r: &egui::Response) {
    if scrolls && r.gained_focus() {
        r.scroll_to_me(None);
    }
}

/// Everything above the rule: New project, the workbench, pinned builds and the projects, which
/// scroll on their own unless everything already does (`whole`). Returns the height of what is
/// over the projects.
fn rows(app: &mut CraftApp, ui: &mut Ui, fold: bool, whole: bool) -> f32 {
    let t = Tokens::get(ui.ctx());
    let top = ui.cursor().top();
    ui.add_space(EDGE);
    let home = app.state.screen == Screen::Home;
    // Folded, a row shows only its icon: its name is its tooltip.
    let named = |r: egui::Response, name: String| if fold { r.tip(Tip::titled(name)) } else { r };
    let new_project = named(row(ui, "plus", "New project", None, home), tr("New project"));
    // Where F6 puts the keyboard in the sidebar: here, unless the open project's row is drawn.
    app.state.keys.sidebar_first = Some(new_project.id);
    seen(whole, &new_project);
    if new_project.clicked() {
        app.state.screen = Screen::Home;
    }
    // Advanced mode's workbench sits beside the projects, so builds stay in sight.
    if !app.beginner() {
        let workbench = named(row(ui, "microscope", "Workbench", None, false), tr("Workbench"));
        seen(whole, &workbench);
        if workbench.clicked() {
            app.state.screen = Screen::Workbench;
            app.ensure_rail_loaded();
        }
    }
    section_gap(ui, fold, 18.0);
    // Pinned builds, between the screens and the projects, to open in one click.
    crate::pins::section(app, ui, fold, whole);
    // Folded, the heading's words don't fit: the rule and the icon stay, on the same line, so
    // nothing moves when the sidebar folds.
    let refresh = |ui: &mut Ui| icons::button(ui, crate::icons::Meaning::Reload.icon(), theme::ControlSize::Small, false, "Look for projects again");
    let again = if fold {
        centred_row(ui, ControlSize::Small.height(), refresh)
    } else {
        ui.horizontal(|ui| {
            ui.add_space(theme::space::MD);
            widgets::caption(ui, "Projects");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), refresh).inner
        })
        .inner
    };
    seen(whole, &again);
    if again.clicked() {
        app.refresh_projects();
    }
    ui.add_space(theme::space::XS);
    let head = ui.cursor().top() - top;
    let mut projects = |ui: &mut Ui| {
        if app.projects.is_empty() && !fold {
            egui::Frame::new().inner_margin(egui::Margin { left: 12, right: 8, top: 2, bottom: 2 }).show(ui, |ui| {
                ui.label(RichText::new(tr("Nothing made yet. What you make shows up here.")).color(t.text_faint).size(theme::SMALL));
            });
            return;
        }
        let open_root = (app.state.screen == Screen::Project).then(|| app.workspace.as_ref().map(|w| w.root.clone())).flatten();
        let mut open = None;
        for ws in app.projects.clone().iter() {
            let m = &ws.manifest;
            let (label, fg, _) = status_shown(app, ws, &t);
            // What needs the person is said in words, not only a dot.
            let urgent = matches!(label, "Needs you" | "Interrupted" | "May be stuck");
            let r = row(ui, crate::make::project_icon(m), &m.name, Some((fg, label, urgent)), open_root.as_ref() == Some(&ws.root));
            let tone = if urgent { Tone::Careful } else { Tone::Plain };
            // The whole request is the conversation's first message.
            let r = r.tip(Tip::titled(m.name.as_str()).state(tone, None, tr(label)).body(&m.request).brief().note(ago(m.updated_ms)));
            seen(true, &r);
            if open_root.as_ref() == Some(&ws.root) {
                app.state.keys.sidebar_first = Some(r.id);
            }
            // Right-click: rename, duplicate or delete it.
            r.context_menu(|ui| crate::manage::menu(app, ui, ws));
            if r.clicked() {
                open = Some(ws.clone());
            }
        }
        if let Some(ws) = open {
            app.open_workspace(ws);
        }
    };
    if whole {
        projects(ui);
    } else {
        scroll(ui, tr("Projects"), fold, projects);
    }
    head
}

/// Light or dark, apart from Settings: a switch with both, or folded, one button that flips it.
/// It sets the same theme setting Settings does; Settings also offers following the system.
fn theme_switch(app: &mut CraftApp, ui: &mut Ui, fold: bool) {
    let light = app.theme_kind() == ThemeKind::StudioLight;
    let pick = if fold {
        let icon = if light { "moon" } else { "sun" };
        let flip =
            |ui: &mut Ui| icons::button(ui, icon, ControlSize::Medium, false, if light { "Switch to the dark theme" } else { "Switch to the light theme" });
        centred_row(ui, THEME_H, |ui| flip(ui).clicked()).then_some(!light)
    } else {
        let (light_label, dark_label) = (tr("Light"), tr("Dark"));
        let options = [widgets::Segment { icon: Some("sun"), label: &light_label }, widgets::Segment { icon: Some("moon"), label: &dark_label }];
        widgets::segmented_icons(ui, &options, usize::from(!light), ControlSize::Medium, ui.available_width()).map(|i| i == 0)
    };
    if let Some(light) = pick {
        set_light(app, light);
    }
}

/// The light theme or the dark one, chosen explicitly (not following the system any more).
pub(crate) fn set_light(app: &mut CraftApp, light: bool) {
    app.settings.theme = if light { ThemeKind::StudioLight } else { ThemeKind::Studio }.id().into();
    app.settings_changed();
}

/// A folded section's heading: a row as tall as the open one, with something `width` wide centred on
/// the line of the icons. It can be wider than the rows, and makes none of them wider.
pub(crate) fn centred_row<R>(ui: &mut Ui, width: f32, add: impl FnOnce(&mut Ui) -> R) -> R {
    let room = ui.available_rect_before_wrap();
    let at = egui::Rect::from_min_size(egui::pos2(room.center().x - width / 2.0, room.top()), Vec2::new(width, ui.spacing().interact_size.y));
    let mut row = ui.new_child(egui::UiBuilder::new().max_rect(at).layout(egui::Layout::left_to_right(egui::Align::Center)));
    let inner = add(&mut row);
    ui.advance_cursor_after_rect(egui::Rect::from_x_y_ranges(room.x_range(), room.top()..=row.min_rect().bottom()));
    inner
}

/// The space before a section. Folded, a rule across it takes the place of the section's name.
pub(crate) fn section_gap(ui: &mut Ui, fold: bool, height: f32) {
    let y = ui.cursor().top() + height / 2.0;
    ui.add_space(height);
    if fold {
        let t = Tokens::get(ui.ctx());
        ui.painter().hline(ui.max_rect().shrink2(Vec2::new(theme::space::XS, 0.0)).x_range(), y, egui::Stroke::new(1.0, t.card_border));
    }
}

/// The dot at the top right of the icon of a folded row, inside the row.
pub(crate) fn folded_dot(ui: &Ui, row: egui::Rect, color: egui::Color32) {
    ui.painter().circle_filled(egui::pos2(row.right() - 5.0, row.top() + 9.0), 4.0, color);
}

/// One sidebar row: icon, label, and for projects a status dot, or the status in words when it
/// needs the person (`urgent`). `on` = the open one.
pub(crate) fn row(ui: &mut Ui, icon: &str, label: &str, status: Option<(egui::Color32, &str, bool)>, on: bool) -> egui::Response {
    row_with(ui, icon, label, status, Some(on))
}

/// [`row`] for a place (`Some(on)`, reported chosen or not), or for a button that opens a dialog
/// (`None`): never drawn chosen, and said to open a dialog instead of having a chosen state.
fn row_with(ui: &mut Ui, icon: &str, label: &str, status: Option<(egui::Color32, &str, bool)>, place: Option<bool>) -> egui::Response {
    let on = place.unwrap_or(false);
    let t = Tokens::get(ui.ctx());
    let fold = ui.data(|d| d.get_temp::<bool>(egui::Id::unique("sidebar-folded")).unwrap_or(false));
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), ROW_H), Sense::click());
    let look = widgets::list_row_look(ui, &resp, rect, on);
    let ink = look.text;
    // Project names are shown as written; the app's own rows are translated.
    let text = if status.is_some() { label.to_string() } else { tr(label) };
    let icon_x = if fold { rect.center().x } else { rect.left() + ICON_X };
    icons::paint(ui, egui::Rect::from_center_size(egui::pos2(icon_x, rect.center().y), Vec2::splat(16.0)), icon, theme::icon::MD, look.icon);
    let name = match status {
        Some((_, s, _)) => format!("{text}, {}", tr(s)),
        None => text.clone(),
    };
    // Folded: the icon, a dot for a project that needs the person, and the name on hover.
    if fold {
        if let Some((color, _, urgent)) = status
            && urgent
        {
            folded_dot(ui, rect, color);
        }
        describe(&resp, place, &name);
        return resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    }
    // An urgent status is a small pill on the right; the name gives way to it.
    let pill = status.filter(|s| s.2).map(|(color, s, _)| (color, ui.painter().layout_no_wrap(tr(s), theme::semibold(theme::CAPTION), color)));
    let right = match (&pill, status) {
        (Some((_, g)), _) => g.size().x + 26.0,
        (None, Some(_)) => 26.0,
        (None, None) => 10.0,
    };
    let max_w = (rect.width() - 40.0 - right).max(20.0);
    let mut job = egui::text::LayoutJob::simple_singleline(text.clone(), egui::FontId::proportional(theme::SMALL), ink);
    job.wrap = egui::text::TextWrapping::truncate_at_width(max_w);
    let g = ui.painter().layout_job(job);
    ui.painter().galley(egui::pos2(rect.left() + 38.0, rect.center().y - g.size().y / 2.0), g, ink);
    match (pill, status) {
        (Some((color, g)), _) => {
            let r = egui::Rect::from_min_size(egui::pos2(rect.right() - 10.0 - g.size().x - 12.0, rect.center().y - 10.0), Vec2::new(g.size().x + 12.0, 20.0));
            // What needs the person (Needs you, Interrupted, May be stuck) is said in the warning colour.
            ui.painter().rect_filled(r, r.height() / 2.0, t.warning_soft);
            ui.painter().galley(r.center() - g.size() / 2.0, g, color);
        }
        (None, Some((color, _, _))) => {
            ui.painter().circle_filled(egui::pos2(rect.right() - 16.0, rect.center().y), 3.5, color);
        }
        (None, None) => {}
    }
    describe(&resp, place, &name);
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// A place's row says whether it is the one you are in; a dialog's says it opens one.
fn describe(resp: &egui::Response, place: Option<bool>, name: &str) {
    match place {
        Some(on) => resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, name)),
        None => {
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
            resp.ctx.accesskit_node_builder(resp.id, |n| n.set_has_popup(egui::accesskit::HasPopup::Dialog));
        }
    }
}
