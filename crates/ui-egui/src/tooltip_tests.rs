use super::*;
use crate::theme::{ThemeKind, contrast};
use egui::accesskit::Role;
use egui_kittest::{
    Harness,
    kittest::{NodeT as _, Queryable as _},
};

/// A tooltip with every part.
fn whole() -> Tip {
    Tip::titled("Approvals")
        .command(AppCommand::Settings)
        .state(Tone::Set, Some(Meaning::Change.icon()), "3 changed")
        .body("What the builder may do without asking you, in this project.")
        .row_marked("Reading the web", Mark::new(Tone::Good, Some(Meaning::Passed.icon()), "Allow"))
        .row_marked("Deleting outside the project", Mark::new(Tone::Bad, Some(Meaning::Failed.icon()), "Refuse"))
        .row("Files outside the project", "Ask")
        .note("Click to change them, or type /approvals publish ask.")
}

/// A window `size` points large with one button, named "Go", at `at` of it, whose tooltip is `tip`.
fn hovered(size: Vec2, at: egui::Align2, tip: Tip) -> Harness<'static> {
    let mut set_up = false;
    let mut h = Harness::builder().with_size(size).with_step_dt(0.05).build_ui(move |ui| {
        // Fonts set in a frame are there from the next one.
        if !std::mem::replace(&mut set_up, true) {
            crate::CraftApp::setup_context(ui.ctx());
            crate::theme::apply(ui.ctx(), ThemeKind::Studio);
            return;
        }
        let rect = at.align_size_within_rect(Vec2::splat(theme::ControlSize::Medium.height()), ui.ctx().content_rect());
        icons::button_sensing(ui, rect, egui::Id::unique("go"), Sense::click(), Meaning::Approval.icon(), "Go", tip.clone());
    });
    h.run_steps(3);
    let go = h.get_by_role_and_label(Role::Button, "Go").rect();
    h.hover_at(go.center());
    h.run_steps(12);
    h
}

/// Everything the tooltip shows, with where: its words are labels, and the button is the only
/// other thing in the window.
fn shown(h: &Harness<'static>) -> Vec<(String, Rect)> {
    h.query_all_by(|n| n.role() == Role::Label).map(|n| (n.value().unwrap_or_default(), n.rect())).collect()
}

/// In the smallest window at 200% (380 by 260 points) a tooltip with every part is whole and
/// inside the window, whatever edge its control is at, and its rows' values line up.
#[test]
fn a_tooltip_stays_inside_the_smallest_window_at_every_edge() {
    let window = Rect::from_min_size(egui::Pos2::ZERO, vec2(380.0, 260.0));
    for at in [egui::Align2::RIGHT_BOTTOM, egui::Align2::LEFT_BOTTOM, egui::Align2::RIGHT_TOP, egui::Align2::LEFT_TOP, egui::Align2::CENTER_CENTER] {
        let h = hovered(window.size(), at, whole());
        let shown = shown(&h);
        for words in ["Approvals", "3 changed", "Reading the web", "Allow", "Deleting outside the project", "Refuse", "Ask"] {
            assert!(shown.iter().any(|(w, _)| w == words), "{at:?}: {words} is shown: {shown:?}");
        }
        for (words, r) in &shown {
            assert!(window.contains_rect(r.expand(theme::space::XS)), "{at:?}: {words} at {r:?} is inside {window:?}");
        }
        let across = |words: &str| shown.iter().find(|(w, _)| w == words).map(|(_, r)| (r.left(), r.right()));
        assert_eq!(across("Allow"), across("Refuse"), "{at:?}: the values are one column");
    }
}

/// A long text is cut short on screen, never by the window's edge, and screen readers have all of it.
#[test]
fn a_long_text_is_cut_to_the_window_and_read_whole() {
    let long = (0..60).map(|i| format!("Line {i} of a request someone wrote")).collect::<Vec<_>>().join("\n");
    let h = hovered(vec2(380.0, 260.0), egui::Align2::RIGHT_BOTTOM, Tip::titled("Notes").body(&long).note("2 h ago"));
    let shown = shown(&h);
    assert!(shown.iter().any(|(w, _)| w == "2 h ago"), "the last line has its room: {shown:?}");
    for (words, r) in &shown {
        assert!(r.top() >= 0.0 && r.bottom() <= 260.0, "{words} at {r:?}");
    }
    let said = h.get_by_role_and_label(Role::Button, "Go").accesskit_node().data().description().unwrap_or_default().to_string();
    assert!(said.contains("Line 59"), "{said}");
}

/// Nothing is only on hover: what a tooltip shows is in its control's name, description or keys.
#[test]
fn a_tooltips_words_are_its_controls_too() {
    let h = hovered(vec2(800.0, 600.0), egui::Align2::CENTER_CENTER, whole());
    let go = h.get_by_role_and_label(Role::Button, "Go");
    let node = go.accesskit_node();
    let node = node.data();
    let said = format!("{}\n{}", node.description().unwrap_or_default(), node.keyboard_shortcut().unwrap_or_default());
    let shown = shown(&h);
    assert!(shown.len() > 6, "{shown:?}");
    for (words, _) in shown {
        assert!(said.contains(&words), "\"{words}\" is only on hover: {said}");
    }
}

/// The inks a tooltip uses read on the surface it is drawn on, in both themes.
#[test]
fn a_tooltips_text_has_contrast_on_its_surface() {
    for kind in ThemeKind::ALL {
        let t = Tokens::for_kind(kind);
        let fill = surface(&t).fill;
        let tones = [Tone::Plain, Tone::Good, Tone::Careful, Tone::Bad, Tone::Set].map(|tone| tone.colours(&t).0);
        for ink in [t.text, t.text_dim, t.text_faint].into_iter().chain(tones) {
            assert!(contrast(ink, fill) >= 4.5, "{kind:?}: {ink:?} on {fill:?} is {:.2}", contrast(ink, fill));
        }
    }
}

/// egui's own tooltips have another surface and another kind of text; these are the app's.
#[test]
fn no_screen_uses_eguis_own_tooltips() {
    let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut used = Vec::new();
    for entry in std::fs::read_dir(&src).unwrap().flatten() {
        let path = entry.path();
        let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        if !name.ends_with(".rs") || name.starts_with("tooltip") {
            continue;
        }
        let text = std::fs::read_to_string(&path).unwrap();
        let egui_own = ["on_hover_text", "on_hover_ui", "on_disabled_hover_text", "on_disabled_hover_ui", "show_tooltip_"];
        used.extend(text.lines().filter(|l| egui_own.iter().any(|f| l.contains(f))).map(|l| format!("{name}: {}", l.trim())));
    }
    assert!(used.is_empty(), "use `tooltip::Hover`: {used:#?}");
}
