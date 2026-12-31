//! The project prompt box's own controls, in its bottom row ([`RowExtras`]): the approvals menu,
//! what sending does ("Change it" or "Just ask") and whether the builder's questions come to the
//! person ("Ask me") or it decides by itself ("Decide yourself"). Each is an icon that keeps its
//! words as its name and tooltip, the chosen side of a switch raised on its track. With no room for
//! them they fold into one Options button, whose menu has the same controls with their words.
//!
//! They only report what was picked; the project page applies it (`project_approvals_set`,
//! `project_questions_set`, the `just_ask` state), as it did when they sat under the box.

use crate::i18n::tr;
use crate::icons::{self, Meaning};
use crate::prompt_box::RowExtras;
use crate::theme::{self, ControlSize, Tokens};
use crate::tooltip::{Hover as _, Tip};
use crate::{approvals, widgets};
use craft_anything_engine::workspace::{ActionKind, Approval, Questions};
use egui::{RichText, Ui};
use std::collections::BTreeMap;

/// The open project's choices as they are now, and what was picked this frame.
pub(crate) struct ProjectOptions {
    pub approvals: BTreeMap<ActionKind, Approval>,
    /// Whether Auto mode is on, which decides what a kind left on Default gets.
    pub auto_mode: bool,
    pub just_ask: bool,
    pub questions: Questions,
    pub picked: Picked,
}

/// What was picked this frame, for the project page to apply.
#[derive(Default)]
pub(crate) struct Picked {
    pub approval: Option<(ActionKind, Option<Approval>)>,
    pub just_ask: Option<bool>,
    pub questions: Option<Questions>,
}

/// The size of every control here: the paperclip's.
const SIZE: ControlSize = ControlSize::Medium;

const QUESTIONS_TITLE: &str = "Builder's questions:";

/// The Options menu's id, named so tests can tell whether it's open.
pub(crate) fn options_id() -> egui::Id {
    egui::Id::unique("project-prompt-options")
}

/// The room between the two switches: a hairline with a gap on each side, so they read as two.
fn divider_width() -> f32 {
    2.0 * theme::space::SM + 1.0
}

impl RowExtras for ProjectOptions {
    fn width(&self, ui: &Ui, folded: bool) -> f32 {
        if folded {
            return SIZE.height();
        }
        let switch = widgets::segmented_icons_only_sized_width(2, SIZE);
        SIZE.height() + 2.0 * switch + divider_width() + 3.0 * ui.spacing().item_spacing.x
    }

    fn show(&mut self, ui: &mut Ui, folded: bool) {
        if folded { self.folded(ui) } else { self.whole(ui) }
    }
}

impl ProjectOptions {
    /// Approvals, then the two switches with a hairline between them.
    fn whole(&mut self, ui: &mut Ui) {
        let name = approvals::menu_name(&self.approvals);
        let tip = approvals::tip(&self.approvals, self.auto_mode);
        let button = self.marked_button(ui, Meaning::Approval, &name, tip, egui::Popup::is_id_open(ui.ctx(), approvals::menu_id()));
        self.approvals_menu(&button, button.clicked());
        self.sending_icons(ui);
        divider(ui);
        self.questions_icons(ui);
    }

    /// One Options button; its menu has the same three controls with their words.
    fn folded(&mut self, ui: &mut Ui) {
        let name = tr("Options");
        let questions = tr(QUESTIONS_TITLE);
        let tip = Tip::titled(name.as_str())
            .row_marked(tr("Approvals"), approvals::state(&self.approvals))
            .row(tr("Sending"), tr(if self.just_ask { "Just ask" } else { "Change it" }))
            .row(questions.trim_end_matches([':', '：', ' ', '\u{a0}']), tr(questions_label(self.questions)));
        let button = self.marked_button(ui, Meaning::Options, &name, tip, egui::Popup::is_id_open(ui.ctx(), options_id()));
        let mut to_approvals = false;
        let popup = egui::Popup::from_toggle_button_response(&button).id(options_id());
        popup.close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
            // As wide as its widest switch, so the line under one wraps rather than widening it.
            let widest = [["Change it", "Just ask"], ["Ask me", "Decide yourself"]]
                .iter()
                .map(|s| widgets::segmented_width(ui, s, ControlSize::Small))
                .fold(0.0, f32::max);
            ui.set_max_width(widest);
            // Approvals has a menu of its own: it opens in this one's place, from the same button.
            let label = approvals::menu_name(&self.approvals);
            let approvals = widgets::ghost(ui, Some(Meaning::Approval.icon()), &label).tip(approvals::tip(&self.approvals, self.auto_mode));
            to_approvals = approvals.clicked();
            ui.add_space(theme::space::SM);
            if let Some(i) = widgets::segmented_fit(ui, &["Change it", "Just ask"], usize::from(self.just_ask), ControlSize::Small) {
                self.picked.just_ask = Some(i == 1);
            }
            ui.label(RichText::new(tr("or start with /btw to just ask")).size(theme::SMALL).color(Tokens::get(ui.ctx()).text_faint));
            ui.add_space(theme::space::SM);
            ui.label(RichText::new(tr(QUESTIONS_TITLE)).size(theme::SMALL).color(Tokens::get(ui.ctx()).text_dim)).tip(questions_tip(self.questions));
            let sel = usize::from(self.questions == Questions::Decide);
            if let Some(i) = widgets::segmented_fit(ui, &["Ask me", "Decide yourself"], sel, ControlSize::Small) {
                self.picked.questions = Some(if i == 0 { Questions::Ask } else { Questions::Decide });
            }
        });
        if to_approvals {
            egui::Popup::open_id(ui.ctx(), approvals::menu_id());
            // The keyboard comes back to the button the menu now hangs from.
            button.request_focus();
        }
        self.approvals_menu(&button, false);
    }

    /// An icon button named `name`; a dot on it while a kind of approval is off Default, which its
    /// tooltip says too.
    fn marked_button(&self, ui: &mut Ui, icon: Meaning, name: &str, tip: Tip, open: bool) -> egui::Response {
        let resp = icons::button_tip(ui, icon.icon(), SIZE.height(), open, name, tip);
        if !self.approvals.is_empty() {
            let t = Tokens::get(ui.ctx());
            let at = resp.rect.right_top() + egui::vec2(-theme::space::SM, theme::space::SM);
            ui.painter().circle_filled(at, theme::space::XS * 0.75, t.accent_ink);
        }
        ui.ctx().accesskit_node_builder(resp.id, |n| n.set_expanded(open));
        resp
    }

    fn approvals_menu(&mut self, anchor: &egui::Response, toggle: bool) {
        if let Some(p) = approvals::menu(anchor, &self.approvals, self.auto_mode, toggle) {
            self.picked.approval = Some(p);
        }
    }

    /// What sending does: ask for a change, or just ask about the build.
    fn sending_icons(&mut self, ui: &mut Ui) {
        let segments = [
            widgets::Segment { icon: Some(Meaning::Change.icon()), label: "Change it" },
            widgets::Segment { icon: Some(Meaning::JustAsk.icon()), label: "Just ask" },
        ];
        let tips = [
            Tip::titled(tr("Change it")).body(&tr("What you send asks the builder for a change.")),
            Tip::titled(tr("Just ask")).body(&tr("What you send is a question; the build stays as it is.")).note(tr("or start with /btw to just ask")),
        ];
        if let Some(i) = widgets::segmented_icons_only(ui, &segments, usize::from(self.just_ask), SIZE, &tips) {
            self.picked.just_ask = Some(i == 1);
        }
    }

    /// Whether the builder's questions come to the person or it decides by itself, for this project.
    fn questions_icons(&mut self, ui: &mut Ui) {
        let title = tr(QUESTIONS_TITLE);
        let ask = tr("Ask me");
        let decide = tr("Decide yourself");
        let tips = [Tip::titled(ask.as_str()).body(&questions_tip(Questions::Ask)), Tip::titled(decide.as_str()).body(&questions_tip(Questions::Decide))];
        let (ask, decide) = (format!("{title} {ask}"), format!("{title} {decide}"));
        let segments = [
            widgets::Segment { icon: Some(Meaning::You.icon()), label: &ask },
            widgets::Segment { icon: Some(Meaning::BuilderDecides.icon()), label: &decide },
        ];
        let sel = usize::from(self.questions == Questions::Decide);
        if let Some(i) = widgets::segmented_icons_only(ui, &segments, sel, SIZE, &tips) {
            self.picked.questions = Some(if i == 0 { Questions::Ask } else { Questions::Decide });
        }
    }
}

fn questions_label(q: Questions) -> &'static str {
    match q {
        Questions::Ask => "Ask me",
        Questions::Decide => "Decide yourself",
    }
}

/// What each choice for the builder's questions does.
fn questions_tip(q: Questions) -> String {
    match q {
        Questions::Ask => tr("The builder's questions come to you as cards, and it waits for your answer."),
        Questions::Decide => tr("The builder answers its own questions and says what it chose (\"I decided: …\"), so you can change it."),
    }
}

/// A hairline between the two switches, half the row's height.
fn divider(ui: &mut Ui) {
    let t = Tokens::get(ui.ctx());
    let (rect, _) = ui.allocate_exact_size(egui::vec2(divider_width(), SIZE.height()), egui::Sense::hover());
    let half = SIZE.height() / 4.0;
    ui.painter().vline(rect.center().x, (rect.center().y - half)..=(rect.center().y + half), egui::Stroke::new(1.0, t.divider));
}
