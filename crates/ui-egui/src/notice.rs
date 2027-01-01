//! The one notice: a few words on a soft wash of their kind's colour, after the kind's icon, with
//! an optional action and an optional way to dismiss it. A note, something that worked, a warning
//! or a problem; the icon says which, and screen readers hear its name before the words, so
//! colour is never the only sign. Toasts and dialogs are not notices; a notice inside one is.

use crate::i18n::tr;
use crate::icons::{self, Meaning};
use crate::theme::{self, ControlSize, Tokens};
use crate::tooltip::Hover as _;
use crate::widgets::{Button, ButtonKind};
use egui::{Color32, RichText, Ui, Vec2};

/// What a notice is about. Its colour, its icon and the word screen readers hear go together.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Something to know.
    Info,
    /// Something worked.
    Success,
    /// Something to be careful about, or that may need the person.
    Warning,
    /// Something went wrong.
    Danger,
}

impl Kind {
    pub const ALL: [Kind; 4] = [Kind::Info, Kind::Success, Kind::Warning, Kind::Danger];

    /// The icon's meaning.
    pub const fn meaning(self) -> Meaning {
        match self {
            Kind::Info => Meaning::Info,
            Kind::Success => Meaning::Passed,
            Kind::Warning => Meaning::Warning,
            Kind::Danger => Meaning::Problem,
        }
    }

    /// The kind in a word, translated: the icon's name, which screen readers say before the
    /// notice's words.
    pub fn word(self) -> String {
        match self {
            Kind::Info => tr("Note"),
            Kind::Success => tr("Done"),
            Kind::Warning => tr("Warning"),
            Kind::Danger => tr("Problem"),
        }
    }

    /// The wash behind a notice and the colour of its icon: the theme's soft status colours, so
    /// the words (in the text colour) and the icon read on every surface it lies on.
    pub fn colours(self, t: &Tokens) -> (Color32, Color32) {
        match self {
            Kind::Info => (t.info_soft, t.info),
            Kind::Success => (t.success_soft, t.success),
            Kind::Warning => (t.warning_soft, t.warning),
            Kind::Danger => (t.danger_soft, t.danger),
        }
    }
}

/// A notice to show. Build it, then [`Notice::show`] it.
#[must_use = "show it with `.show(ui)`"]
pub struct Notice<'a> {
    kind: Kind,
    text: &'a str,
    detail: Option<&'a str>,
    action: Option<(Option<&'a str>, &'a str)>,
    tip: Option<&'a str>,
    hover: Option<&'a str>,
    dismiss: bool,
    announce: bool,
}

/// What the person did with a notice this frame.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Shown {
    /// Its action was pressed.
    pub action: bool,
    /// Its close button was pressed: the caller forgets it.
    pub dismissed: bool,
}

impl<'a> Notice<'a> {
    /// `text` is shown as given: translate it where it's written (`tr`, `trf`), so the check of
    /// shown strings sees it.
    pub fn new(kind: Kind, text: &'a str) -> Self {
        Self { kind, text, detail: None, action: None, tip: None, hover: None, dismiss: false, announce: false }
    }

    pub fn info(text: &'a str) -> Self {
        Self::new(Kind::Info, text)
    }

    pub fn success(text: &'a str) -> Self {
        Self::new(Kind::Success, text)
    }

    pub fn warning(text: &'a str) -> Self {
        Self::new(Kind::Warning, text)
    }

    pub fn danger(text: &'a str) -> Self {
        Self::new(Kind::Danger, text)
    }

    /// A second, quieter paragraph under the words: what to do about it. Shown as given.
    pub fn detail(mut self, detail: &'a str) -> Self {
        self.detail = Some(detail);
        self
    }

    /// A button under the words that does something about it; `label` is translated here.
    pub fn action(mut self, icon: Option<&'a str>, label: &'a str) -> Self {
        self.action = Some((icon, label));
        self
    }

    /// What the words show on hover, as given: a detail too technical to show at once.
    pub fn hover(mut self, hover: &'a str) -> Self {
        self.hover = Some(hover);
        self
    }

    /// What the action's button shows on hover, as given.
    pub fn tip(mut self, tip: &'a str) -> Self {
        self.tip = Some(tip);
        self
    }

    /// A close button at its end. The notice stays until its caller forgets it on
    /// [`Shown::dismissed`].
    pub fn dismissable(mut self) -> Self {
        self.dismiss = true;
        self
    }

    /// Said by screen readers when it shows up (a polite live region): for a notice that appears
    /// away from where the keyboard is.
    pub fn announce(mut self) -> Self {
        self.announce = true;
        self
    }

    /// Draw it as wide as the room it has.
    pub fn show(self, ui: &mut Ui) -> Shown {
        self.show_with(ui, |_| {})
    }

    /// [`Notice::show`], with more under its words and action: the controls of a failure that can
    /// be tried again.
    pub fn show_with(self, ui: &mut Ui, more: impl FnOnce(&mut Ui)) -> Shown {
        let Notice { kind, text, detail, action, tip, hover, dismiss, announce } = self;
        let t = Tokens::get(ui.ctx());
        let (wash, ink) = kind.colours(&t);
        let mut out = Shown::default();
        egui::Frame::new().fill(wash).corner_radius(t.r()).inner_margin(theme::pad::TIGHT).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = theme::space::SM;
                // The icon sits on the first line of the words.
                let line = theme::leading(theme::SMALL);
                let (slot, icon) = ui.allocate_exact_size(Vec2::new(theme::icon::MD, line), egui::Sense::hover());
                icons::paint(ui, slot, kind.meaning().icon(), theme::icon::MD, ink);
                let word = kind.word();
                icon.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, &word));
                let close = if dismiss { ControlSize::Small.height() + ui.spacing().item_spacing.x } else { 0.0 };
                let room = (ui.available_width() - close).max(0.0);
                ui.allocate_ui_with_layout(Vec2::new(room, 0.0), egui::Layout::top_down(egui::Align::Min), |ui| {
                    // The whole room, so the close button sits at the end, not after the words.
                    ui.set_width(room);
                    let words = RichText::new(text).color(t.text).size(theme::SMALL).line_height(Some(line));
                    let said = ui.add(egui::Label::new(words).wrap());
                    let said = match hover {
                        Some(h) => said.tip(h),
                        None => said,
                    };
                    if announce {
                        ui.ctx().accesskit_node_builder(said.id, |n| n.set_live(egui::accesskit::Live::Polite));
                    }
                    if let Some(detail) = detail {
                        ui.add(egui::Label::new(RichText::new(detail).color(t.text_dim).size(theme::SMALL).line_height(Some(line))).wrap());
                    }
                    if let Some((icon, label)) = action {
                        ui.add_space(theme::space::XS);
                        out.action = action_button(ui, icon, label, tip);
                    }
                    more(ui);
                });
                if dismiss {
                    out.dismissed = icons::button(ui, Meaning::Close.icon(), ControlSize::Small, false, "Dismiss").clicked();
                }
            });
        });
        out
    }
}

/// The button of a notice's action. True when it was pressed.
pub(crate) fn action_button(ui: &mut Ui, icon: Option<&str>, label: &str, tip: Option<&str>) -> bool {
    let pressed = ui.add(Button::new(ButtonKind::Secondary, label).icon(icon).size(ControlSize::Small));
    let pressed = match tip {
        Some(tip) => pressed.tip(tip),
        None => pressed,
    };
    pressed.clicked()
}

/// A failure in a conversation or a project's feed: what went wrong, what to do about it, and a
/// button that opens its log when there is one ([`Shown::action`]). `more` adds what can be done
/// next (Try again).
pub fn failure(ui: &mut Ui, message: &str, remediation: Option<&str>, log: Option<&std::path::Path>, more: impl FnOnce(&mut Ui)) -> Shown {
    let path = log.map(|l| l.display().to_string());
    let mut notice = Notice::danger(message);
    if let Some(r) = remediation {
        notice = notice.detail(r);
    }
    if let Some(p) = &path {
        notice = notice.action(None, "Open log").tip(p);
    }
    notice.show_with(ui, more)
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::accesskit::{Live, Role};
    use egui_kittest::Harness;
    use egui_kittest::kittest::Queryable;

    fn harness(notices: impl Fn(&mut Ui) -> Vec<Shown> + 'static) -> Harness<'static, Vec<Shown>> {
        let mut ready = false;
        Harness::builder().with_size(egui::vec2(420.0, 600.0)).build_ui_state(
            move |ui, state: &mut Vec<Shown>| {
                // Set up once, as the app does: installing fonts asks for another frame.
                if !ready {
                    crate::CraftApp::setup_context(ui.ctx());
                    ui.ctx().request_repaint();
                    ready = true;
                    return;
                }
                // What was pressed stays pressed: a test runs frames after the one with the click.
                let now = notices(ui);
                if state.len() != now.len() {
                    *state = now;
                    return;
                }
                for (was, now) in state.iter_mut().zip(now) {
                    was.action |= now.action;
                    was.dismissed |= now.dismissed;
                }
            },
            Vec::new(),
        )
    }

    /// Each kind says what it is apart from its colour: its own icon, named for screen readers.
    #[test]
    fn every_kind_has_its_own_icon_and_name() {
        for (i, a) in Kind::ALL.iter().enumerate() {
            for b in Kind::ALL.iter().skip(i + 1) {
                assert_ne!(a.meaning().icon(), b.meaning().icon(), "{a:?} and {b:?} look alike");
                assert_ne!(a.word(), b.word(), "{a:?} and {b:?} sound alike");
            }
        }
        let mut h = harness(|ui| Kind::ALL.iter().map(|k| Notice::new(*k, "Words").show(ui)).collect());
        h.run();
        for k in Kind::ALL {
            h.get_by_role_and_label(Role::Image, &k.word());
        }
    }

    /// The action and the close button report what was pressed; a notice without them has neither.
    #[test]
    fn its_action_and_close_button_say_when_they_are_pressed() {
        let mut h = harness(|ui| vec![Notice::warning("Something to see").action(None, "Look").dismissable().show(ui), Notice::info("Only words").show(ui)]);
        h.run();
        assert_eq!(h.query_all_by_role_and_label(Role::Button, "Dismiss").count(), 1, "only the one that can be dismissed has a close button");
        h.get_by_role_and_label(Role::Button, "Look").click();
        h.run();
        assert!(h.state()[0].action && !h.state()[0].dismissed);
        *h.state_mut() = vec![Shown::default(); 2];
        h.get_by_role_and_label(Role::Button, "Dismiss").click();
        h.run();
        assert!(h.state()[0].dismissed && !h.state()[0].action);
        assert_eq!(h.state()[1], Shown::default());
    }

    /// Only a notice asked to be announced is a live region.
    #[test]
    fn an_announced_notice_is_a_live_region() {
        let mut h = harness(|ui| vec![Notice::danger("Said aloud").announce().show(ui), Notice::danger("Quiet").show(ui)]);
        h.run();
        let live = |words: &str| {
            h.get_by(|n| n.role() == Role::Label && n.value().as_deref() == Some(words));
            h.query_by(|n| n.role() == Role::Label && n.value().as_deref() == Some(words) && n.live() == Live::Polite).is_some()
        };
        assert!(live("Said aloud"));
        assert!(!live("Quiet"));
    }

    /// The words wrap inside the room the notice has, beside the close button, instead of
    /// widening it.
    #[test]
    fn long_words_wrap_inside_the_notice() {
        let mut h = harness(|ui| {
            ui.set_max_width(300.0);
            vec![Notice::warning(&"A long warning that goes on and on. ".repeat(8)).dismissable().show(ui)]
        });
        h.run();
        let close = h.get_by_role_and_label(Role::Button, "Dismiss").rect();
        let words = h.get_by(|n| n.role() == Role::Label && n.value().is_some_and(|l| l.starts_with("A long warning"))).rect();
        assert!(words.max.x <= close.min.x, "the words end before the close button");
        assert!(close.max.x <= 300.0 + 1.0, "the close button stays inside the room");
        assert!(words.height() > 2.0 * close.height(), "the words wrapped onto several lines");
    }
}
