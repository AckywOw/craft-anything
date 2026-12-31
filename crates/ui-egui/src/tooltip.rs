//! Every tooltip in the app (R2.14): one surface, and what it says as parts instead of one block of
//! text. A [`Tip`] has a title with the control's keys and its state beside it, a few words of
//! explanation, rows of facts in two columns, and a last line on what pressing does. A bare name is
//! one compact line in the same look.
//!
//! A tooltip never says something only to the pointer: [`Hover::tip`] also gives the control what
//! it says as its accessible description (and its name, for a control that has none).
//!
//! Words that may be cut short are a [`CutLabel`], never egui's truncated label.

use crate::commands::{self, Shortcut};
use crate::i18n::trf;
use crate::icons::{self, Meaning};
use crate::palette::AppCommand;
use crate::theme::{self, Tokens, space};
use egui::{Color32, Frame, Galley, Rect, Response, Sense, Stroke, Ui, Vec2, WidgetText, pos2, vec2};
use std::sync::Arc;

/// The widest a tooltip's words run: about 40 characters, a line that is read at a glance.
const MOST: f32 = 280.0;
/// The same in a window too low for that, such as the smallest one at 200%: fewer, longer lines.
const MOST_IN_A_LOW_WINDOW: f32 = 340.0;
const LOW_WINDOW: f32 = 400.0;
/// The most lines of explanation: a glance, not a page. A whole request someone wrote can be long.
const MOST_LINES: usize = 16;
/// The most characters of an explanation said for a row of a list ([`Tip::brief`]).
const BRIEF: usize = 120;
/// The room kept between a tooltip and the window's edges.
const EDGE: f32 = space::SM;
/// The room between a row's two columns, and between the title and its keys.
const COLUMN_GAP: f32 = space::LG;

/// What a state or a value means, which sets its colour. Its icon or its words say it too.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Plain,
    Good,
    Careful,
    Bad,
    /// Chosen or changed by the person: the app colour.
    Set,
}

impl Tone {
    /// The colour of its words, and the wash behind them.
    pub(crate) fn colours(self, t: &Tokens) -> (Color32, Color32) {
        match self {
            Tone::Plain => (t.text_dim, t.raised),
            Tone::Good => (t.success, t.success_soft),
            Tone::Careful => (t.warning, t.warning_soft),
            Tone::Bad => (t.danger, t.danger_soft),
            Tone::Set => (t.info, t.info_soft),
        }
    }
}

/// A state or a value: its words, with an icon before them when it has one.
#[derive(Clone, Debug, PartialEq)]
pub struct Mark {
    pub tone: Tone,
    pub icon: Option<&'static str>,
    pub words: String,
}

impl Mark {
    pub fn new(tone: Tone, icon: Option<&'static str>, words: impl Into<String>) -> Self {
        Mark { tone, icon, words: words.into() }
    }
}

/// What a tooltip says. Every part is already translated.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Tip {
    title: Option<String>,
    keys: Option<Shortcut>,
    state: Option<Mark>,
    /// Paragraphs, each with a lead word over it when it explains one of several things.
    body: Vec<(Option<String>, String)>,
    rows: Vec<(String, Mark)>,
    notes: Vec<Mark>,
    /// See [`Tip::brief`].
    brief: bool,
}

impl Tip {
    /// What the control is called: alone, one compact line.
    pub fn titled(title: impl Into<String>) -> Self {
        Tip { title: Some(title.into()), ..Default::default() }
    }

    /// Only an explanation, for a control whose own label is in view. Each line is a paragraph.
    pub fn text(words: &str) -> Self {
        Tip::default().body(words)
    }

    /// [`Tip::titled`], for a tip that is started already.
    pub fn title(mut self, title: impl Into<String>) -> Self {
        self.title = Some(title.into());
        self
    }

    /// The keys that do the same.
    pub fn keys(mut self, keys: Option<Shortcut>) -> Self {
        self.keys = keys;
        self
    }

    /// The keys of the command that does the same.
    pub fn command(self, c: AppCommand) -> Self {
        self.keys(commands::get(c).keys.first().copied())
    }

    /// How it stands now, beside the title.
    pub fn state(mut self, tone: Tone, icon: Option<&'static str>, words: impl Into<String>) -> Self {
        self.state = Some(Mark::new(tone, icon, words));
        self
    }

    /// What it does; each line is a paragraph.
    pub fn body(mut self, words: &str) -> Self {
        self.body.extend(words.lines().filter(|l| !l.trim().is_empty()).map(|l| (None, l.to_string())));
        self
    }

    /// What one of its choices does, under the choice's name.
    pub fn part(mut self, lead: impl Into<String>, words: impl Into<String>) -> Self {
        self.body.push((Some(lead.into()), words.into()));
        self
    }

    /// One fact: its name on the left, its value on the right.
    pub fn row(self, label: impl Into<String>, value: impl Into<String>) -> Self {
        self.row_marked(label, Mark::new(Tone::Plain, None, value))
    }

    /// [`Tip::row`] with a value that has a meaning.
    pub fn row_marked(mut self, label: impl Into<String>, value: Mark) -> Self {
        self.rows.push((label.into(), value));
        self
    }

    /// The last line: what pressing it does, or what the numbers cover.
    pub fn note(mut self, words: impl Into<String>) -> Self {
        self.notes.push(Mark::new(Tone::Plain, None, words));
        self
    }

    /// Something to be careful about.
    pub fn warn(mut self, words: impl Into<String>) -> Self {
        self.notes.push(Mark::new(Tone::Careful, Some(Meaning::Warning.icon()), words));
        self
    }

    /// Screen readers hear only the start of its explanation, for a row of a list: a page someone
    /// wrote would be read for every row. Only for words that are whole somewhere else too.
    pub fn brief(mut self) -> Self {
        self.brief = true;
        self
    }

    /// This tip under `words`, the whole of what is cut short on screen.
    fn under(mut self, words: &str) -> Self {
        if self == Tip::default() {
            return Tip::text(words);
        }
        if self.title.is_none() {
            return self.title(words);
        }
        self.body.insert(0, (None, words.to_string()));
        self
    }

    /// The explanation's first line, at most [`BRIEF`] characters of it.
    fn first_words(&self) -> Option<String> {
        let (_, first) = self.body.first()?;
        let cut = first.char_indices().nth(BRIEF).map(|(end, _)| &first[..end]);
        if cut.is_none() && self.body.len() == 1 {
            return Some(first.clone());
        }
        Some(format!("{}…", cut.unwrap_or(first).trim_end()))
    }

    /// All it says but the title and the keys, a line for each part.
    pub fn details(&self) -> String {
        let pair = |who: &str, what: &str| trf("{who}: {what}", &[("who", who), ("what", what)]);
        let state = self.state.iter().map(|s| s.words.clone());
        let whole = self.body.iter().filter(|_| !self.brief);
        let body = whole.map(|(lead, words)| lead.as_ref().map_or_else(|| words.clone(), |l| pair(l, words)));
        let body = body.chain(self.first_words().filter(|_| self.brief));
        let rows = self.rows.iter().map(|(label, v)| pair(label, &v.words));
        let notes = self.notes.iter().map(|n| n.words.clone());
        state.chain(body).chain(rows).chain(notes).collect::<Vec<_>>().join("\n")
    }

    /// Gives `resp` what the tooltip says: its description, unless it has one; its name, when it
    /// has none; and its keys. A control that isn't in the accessibility tree gets nothing.
    fn describe(&self, resp: &Response) {
        if !resp.ctx.has_accesskit_node(resp.id) {
            return;
        }
        let keys = self.keys.map(|k| k.format(&resp.ctx));
        resp.ctx.accesskit_node_builder(resp.id, |n| {
            let unnamed = n.role() != egui::accesskit::Role::Label && n.labelled_by().is_empty() && n.label().is_none_or(str::is_empty);
            let details = self.details();
            // What its name, its value or its own state already says isn't said twice.
            let has_state = n.toggled().is_some() || n.is_selected().is_some();
            let shown_by_state = self.state.as_ref().filter(|_| has_state).map(|s| s.words.as_str());
            let heard = |line: &str| Some(line) == shown_by_state || [n.label(), n.value()].into_iter().flatten().any(|said| said.contains(line));
            let title = self.title.as_deref().filter(|_| !unnamed);
            let said = title.into_iter().chain(details.lines()).filter(|line| !heard(line)).collect::<Vec<_>>().join("\n");
            if unnamed {
                n.set_label(self.title.clone().unwrap_or_else(|| details.clone()));
            }
            if n.description().is_none() && !said.is_empty() {
                n.set_description(said);
            }
            if let Some(keys) = keys
                && n.keyboard_shortcut().is_none()
            {
                n.set_keyboard_shortcut(keys);
            }
        });
    }

    /// Whether it is only a name (and its keys), drawn as one compact line.
    fn compact(&self) -> bool {
        self.state.is_none() && self.body.is_empty() && self.rows.is_empty() && self.notes.is_empty()
    }

    fn frame(&self, t: &Tokens) -> Frame {
        surface(t).inner_margin(if self.compact() { theme::pad::FIELD_COMPACT } else { theme::pad::PANEL })
    }

    /// Draws its parts, measured first, so it is as wide as its widest and never wider than the
    /// window has room for.
    fn show(&self, ui: &mut Ui) {
        let t = Tokens::get(ui.ctx());
        let window = ui.ctx().content_rect().size();
        let pad = f32::from(theme::pad::PANEL.left) * 2.0;
        let most = if window.y < LOW_WINDOW { MOST_IN_A_LOW_WINDOW } else { MOST }.min(window.x - pad - 2.0 * EDGE).max(1.0);
        let mut parts = Parts { placed: Vec::new(), size: Vec2::ZERO, most };
        self.heading(ui, &mut parts, &t);
        self.table(ui, &mut parts, &t);
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        let (rect, _) = ui.allocate_exact_size(parts.size, Sense::hover());
        for (i, p) in parts.placed.into_iter().enumerate() {
            p.paint(ui, rect, i, &t);
        }
    }

    /// The title, its state and its keys.
    fn heading(&self, ui: &Ui, parts: &mut Parts, t: &Tokens) {
        let caps = self.keys.map_or(0.0, |k| crate::keys::keycaps_size(ui, k).x + COLUMN_GAP);
        if let Some(title) = &self.title {
            let font = if self.compact() { theme::medium(theme::SMALL) } else { theme::semibold(theme::BODY) };
            let g = layout(ui, title, font, t.text, parts.most - caps, None);
            let size = g.size();
            parts.put(0.0, size, Draw::Words(g, t.text), title);
            if let Some(s) = &self.state {
                let (chip, size_of_chip) = chip(ui, s, parts.most, t);
                // Beside the title, or under it with too little room.
                if size.x + space::SM + size_of_chip.x + caps <= parts.most {
                    let y = parts.size.y;
                    parts.put_at(pos2(size.x + space::SM, (y - size_of_chip.y) / 2.0), size_of_chip, chip, &s.words);
                } else {
                    parts.put(space::XS, size_of_chip, chip, &s.words);
                }
            }
        }
        if let Some(k) = self.keys {
            let size = crate::keys::keycaps_size(ui, k);
            let left = parts.size.x + if self.title.is_some() { COLUMN_GAP } else { 0.0 };
            parts.size.x = left + size.x;
            parts.size.y = parts.size.y.max(size.y);
            let first = parts.placed.first().map_or(size.y, |p| p.at.height());
            parts.placed.push(Placed { at: Rect::from_min_size(pos2(left, (first - size.y) / 2.0), size), draw: Draw::Keys(k), words: k.format(ui.ctx()) });
        }
    }

    /// The explanation, the rows and the last lines.
    fn table(&self, ui: &Ui, parts: &mut Parts, t: &Tokens) {
        let font = egui::FontId::proportional(theme::SMALL);
        let line = theme::leading(theme::SMALL);
        let notes: Vec<_> = self
            .notes
            .iter()
            .map(|n| {
                let ink = if n.tone == Tone::Plain { t.text_faint } else { n.tone.colours(t).0 };
                let lead = n.icon.map_or(0.0, |_| theme::icon::SM + space::XS);
                (n, ink, lead, layout(ui, &n.words, font.clone(), ink, parts.most - lead, None))
            })
            .collect();
        // A long text ends in "…", with room left for the rows and the last lines; screen readers
        // have it all.
        let after = notes.iter().map(|(.., g)| g.size().y + space::SM).sum::<f32>() + self.rows.len() as f32 * (line + space::XXS) + space::SM;
        let tallest = ui.ctx().content_rect().height() - 2.0 * (EDGE + f32::from(theme::pad::PANEL.top)) - after;
        let mut most_left = MOST_LINES;
        for (i, (lead, text)) in self.body.iter().enumerate() {
            let gap = match (i, parts.size.y > 0.0) {
                (_, false) => 0.0,
                (0, true) if lead.is_none() => space::XS,
                _ => space::SM,
            };
            if let Some(lead) = lead {
                let g = layout(ui, lead, theme::semibold(theme::SMALL), t.text, parts.most, None);
                parts.put(gap, g.size(), Draw::Words(g, t.text), lead);
            }
            let last = i + 1 == self.body.len();
            let left = (((tallest - parts.size.y - gap) / line).floor().max(1.0) as usize).min(most_left);
            let cut = !last && left == 1;
            let shown = if cut { format!("{text} …") } else { text.clone() };
            let g = layout(ui, &shown, font.clone(), t.text_dim, parts.most, Some(if last { left } else { left.saturating_sub(1).max(1) }));
            most_left = most_left.saturating_sub(g.rows.len()).max(1);
            parts.put(if lead.is_some() { space::XXS } else { gap }, g.size(), Draw::Words(g, t.text_dim), text);
            if cut {
                break;
            }
        }
        self.columns(ui, parts, t);
        for (i, (n, ink, lead, g)) in notes.into_iter().enumerate() {
            if i == 0 && !self.rows.is_empty() {
                // A hairline as wide as the tooltip turns out to be.
                parts.put(space::SM, vec2(0.0, 1.0), Draw::Rule, "");
            }
            let size = vec2(g.size().x + lead, g.size().y);
            parts.put(if parts.size.y > 0.0 { space::SM } else { 0.0 }, size, Draw::Marked { icon: n.icon, words: g, ink, line }, &n.words);
        }
    }

    /// The rows: names in one column, values in another that ends at the tooltip's right edge.
    fn columns(&self, ui: &Ui, parts: &mut Parts, t: &Tokens) {
        let (font, line) = (egui::FontId::proportional(theme::SMALL), theme::leading(theme::SMALL));
        let icons = if self.rows.iter().any(|(_, v)| v.icon.is_some()) { theme::icon::SM + space::XS } else { 0.0 };
        let values: Vec<_> = self
            .rows
            .iter()
            .map(|(_, v)| {
                let ink = if v.tone == Tone::Plain { t.text } else { v.tone.colours(t).0 };
                (layout(ui, &v.words, theme::medium(theme::SMALL), ink, parts.most * 0.55 - icons, None), ink)
            })
            .collect();
        let value_w = values.iter().map(|(g, _)| g.size().x).fold(0.0_f32, f32::max) + icons;
        let names: Vec<_> = self.rows.iter().map(|(label, _)| layout(ui, label, font.clone(), t.text_dim, parts.most - value_w - COLUMN_GAP, None)).collect();
        let name_w = names.iter().map(|g| g.size().x).fold(0.0_f32, f32::max);
        if !names.is_empty() {
            parts.size.x = parts.size.x.max(name_w + COLUMN_GAP + value_w);
        }
        let x = parts.size.x - value_w;
        for (i, (((label, v), name), (value, ink))) in self.rows.iter().zip(names).zip(values).enumerate() {
            let gap = match (i, parts.size.y > 0.0) {
                (_, false) => 0.0,
                (0, true) => space::SM,
                _ => space::XXS,
            };
            let top = parts.size.y + gap;
            let height = name.size().y.max(value.size().y);
            parts.put_at(pos2(0.0, top), name.size(), Draw::Words(name, t.text_dim), label);
            let size = vec2(value_w, height);
            parts.put_at(pos2(x, top), size, Draw::Marked { icon: v.icon, words: value, ink, line }, &v.words);
        }
    }
}

impl From<&str> for Tip {
    fn from(words: &str) -> Self {
        Tip::text(words)
    }
}

impl From<String> for Tip {
    fn from(words: String) -> Self {
        Tip::text(&words)
    }
}

impl From<&String> for Tip {
    fn from(words: &String) -> Self {
        Tip::text(words)
    }
}

/// The surface every tooltip is drawn on.
pub fn surface(t: &Tokens) -> Frame {
    Frame::new().fill(t.card).stroke(Stroke::new(1.0, t.card_border)).corner_radius(t.r()).shadow(t.shadow_md)
}

/// Words laid out for painting, wrapped at `most`, in at most `rows` lines.
fn layout(ui: &Ui, words: &str, font: egui::FontId, colour: Color32, most: f32, rows: Option<usize>) -> Arc<Galley> {
    let leading = theme::leading(font.size);
    let mut job = egui::text::LayoutJob::simple(words.to_string(), font, colour, most.max(1.0));
    if let Some(rows) = rows {
        job.wrap.max_rows = rows;
    }
    for s in &mut job.sections {
        s.format.line_height = Some(leading);
    }
    ui.fonts_mut(|f| f.layout_job(job))
}

/// A state's words on its wash, and their size.
fn chip(ui: &Ui, s: &Mark, most: f32, t: &Tokens) -> (Draw, Vec2) {
    let (ink, wash) = s.tone.colours(t);
    let lead = s.icon.map_or(0.0, |_| theme::icon::XS + space::XS);
    let g = ui.painter().layout(s.words.clone(), theme::medium(theme::CAPTION), ink, (most - lead - 2.0 * space::SM).max(1.0));
    let size = g.size() + vec2(lead + 2.0 * space::SM, space::XS);
    (Draw::Chip { icon: s.icon, words: g, ink, wash }, size)
}

/// How one part is painted.
enum Draw {
    Words(Arc<Galley>, Color32),
    /// Words after an icon on their first line.
    Marked {
        icon: Option<&'static str>,
        words: Arc<Galley>,
        ink: Color32,
        line: f32,
    },
    Chip {
        icon: Option<&'static str>,
        words: Arc<Galley>,
        ink: Color32,
        wash: Color32,
    },
    Keys(Shortcut),
    Rule,
}

/// One part, where it goes in the tooltip, and its words for screen readers.
struct Placed {
    at: Rect,
    draw: Draw,
    words: String,
}

impl Placed {
    fn paint(self, ui: &Ui, tip: Rect, i: usize, t: &Tokens) {
        let at = self.at.translate(tip.min.to_vec2());
        let icon_at = |size: f32, x: f32, y: f32| Rect::from_center_size(pos2(x + size / 2.0, y), Vec2::splat(size));
        match self.draw {
            Draw::Words(g, ink) => {
                ui.painter().galley(at.min, g, ink);
            }
            Draw::Marked { icon, words, ink, line } => {
                let mut x = at.left();
                if let Some(name) = icon {
                    let size = theme::icon::SM;
                    icons::paint(ui, icon_at(size, x, at.top() + line / 2.0), name, size, ink);
                    x += size + space::XS;
                }
                ui.painter().galley(pos2(x, at.top()), words, ink);
            }
            Draw::Chip { icon, words, ink, wash } => {
                ui.painter().rect_filled(at, at.height() / 2.0, wash);
                let mut x = at.left() + space::SM;
                if let Some(name) = icon {
                    let size = theme::icon::XS;
                    icons::paint(ui, icon_at(size, x, at.center().y), name, size, ink);
                    x += size + space::XS;
                }
                ui.painter().galley(pos2(x, at.center().y - words.size().y / 2.0), words, ink);
            }
            Draw::Keys(k) => {
                // At the tooltip's right edge, whatever is under the title.
                crate::keys::keycaps(ui, k, pos2(tip.right(), at.center().y));
            }
            Draw::Rule => {
                ui.painter().hline(tip.x_range(), at.center().y, Stroke::new(1.0, t.card_border));
                return;
            }
        }
        let resp = ui.interact(at, ui.scope_id().with(("tip-part", i)), Sense::hover());
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, &self.words));
    }
}

/// The parts placed so far, one under another, and the room they take.
struct Parts {
    placed: Vec<Placed>,
    size: Vec2,
    most: f32,
}

impl Parts {
    /// Puts a part under the others, `gap` below them.
    fn put(&mut self, gap: f32, size: Vec2, draw: Draw, words: &str) {
        self.put_at(pos2(0.0, self.size.y + gap), size, draw, words);
    }

    fn put_at(&mut self, at: egui::Pos2, size: Vec2, draw: Draw, words: &str) {
        let at = Rect::from_min_size(at, size);
        self.size = self.size.max(at.max.to_vec2());
        self.placed.push(Placed { at, draw, words: words.to_string() });
    }
}

/// Gives a control its tooltip.
pub trait Hover {
    /// Shown while the pointer rests on it, and said to screen readers as its description.
    fn tip(self, tip: impl Into<Tip>) -> Self;
    /// [`Hover::tip`] for why it can't be used: only while it is off.
    fn off_tip(self, tip: impl Into<Tip>) -> Self;
    /// A tooltip with something to see in it (a picture) on the same surface.
    fn tip_ui(self, add: impl FnOnce(&mut Ui)) -> Self;
}

impl Hover for Response {
    fn tip(self, tip: impl Into<Tip>) -> Self {
        let tip = tip.into();
        if tip != Tip::default() {
            tip.describe(&self);
            in_frame(egui::Tooltip::for_enabled(&self), tip.frame(&Tokens::get(&self.ctx))).show(|ui| tip.show(ui));
        }
        self
    }

    fn off_tip(self, tip: impl Into<Tip>) -> Self {
        if !self.enabled() {
            let tip = tip.into();
            tip.describe(&self);
            in_frame(egui::Tooltip::for_disabled(&self), tip.frame(&Tokens::get(&self.ctx))).show(|ui| tip.show(ui));
        }
        self
    }

    fn tip_ui(self, add: impl FnOnce(&mut Ui)) -> Self {
        let frame = surface(&Tokens::get(&self.ctx)).inner_margin(theme::pad::PANEL);
        in_frame(egui::Tooltip::for_enabled(&self), frame).show(add);
        self
    }
}

/// One line of words, cut short with "…" where there is no room for all of them. While it is cut its
/// tooltip has the whole of it, over what the control's own tip says: one tooltip, in the app's look
/// (egui's label shows one of its own). Screen readers always have the whole words, as its value.
///
/// Give it a tip with [`CutLabel::tip`]; [`Hover::tip`] on its response would be a second tooltip.
#[must_use = "add it to a `Ui`"]
pub struct CutLabel {
    words: WidgetText,
    most: f32,
    sense: Option<Sense>,
    selectable: Option<bool>,
    tip: Tip,
    bare: bool,
}

impl CutLabel {
    pub fn new(words: impl Into<WidgetText>) -> Self {
        CutLabel { words: words.into(), most: f32::INFINITY, sense: None, selectable: None, tip: Tip::default(), bare: false }
    }

    /// What its tooltip says besides the words themselves, cut or not.
    pub fn tip(mut self, tip: impl Into<Tip>) -> Self {
        self.tip = tip.into();
        self
    }

    /// No tooltip here: the caller always gives it one, which has the whole words in it.
    pub fn bare(mut self) -> Self {
        self.bare = true;
        self
    }

    /// The widest it gets, when that is less than the room there is.
    pub fn most(mut self, most: f32) -> Self {
        self.most = most;
        self
    }

    pub fn sense(mut self, sense: Sense) -> Self {
        self.sense = Some(sense);
        self
    }

    pub fn selectable(mut self, selectable: bool) -> Self {
        self.selectable = Some(selectable);
        self
    }
}

impl egui::Widget for CutLabel {
    fn ui(self, ui: &mut Ui) -> Response {
        let most = self.most.min(ui.available_width());
        let galley = self.words.into_galley(ui, Some(egui::TextWrapMode::Truncate), most, egui::FontSelection::Default);
        let whole = (galley.elided && !self.bare).then(|| galley.text().to_string());
        let mut label = egui::Label::new(galley).show_tooltip_when_elided(false);
        if let Some(sense) = self.sense {
            label = label.sense(sense);
        }
        if let Some(selectable) = self.selectable {
            label = label.selectable(selectable);
        }
        let resp = ui.add(label);
        match whole {
            Some(whole) => resp.tip(self.tip.under(&whole)),
            None => resp.tip(self.tip),
        }
    }
}

/// Shows `tip` at `resp` now, without the pointer: while a control that shows only an icon has the
/// keyboard.
pub fn show_now(resp: &Response, tip: &Tip) {
    in_frame(egui::Tooltip::for_widget(resp), tip.frame(&Tokens::get(&resp.ctx))).show(|ui| tip.show(ui));
}

fn in_frame(mut tooltip: egui::Tooltip<'_>, frame: Frame) -> egui::Tooltip<'_> {
    tooltip.popup = tooltip.popup.frame(frame);
    tooltip
}

#[cfg(test)]
#[path = "tooltip_tests.rs"]
mod tests;
