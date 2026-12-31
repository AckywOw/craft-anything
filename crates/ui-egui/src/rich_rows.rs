//! A trial of craft-ui's `RichList` in this app's window (R2.15): generated rows in the app's look, built for tests only.
//!
//! Without craft-ui's runtime on the context the list draws, but the wheel and clicks do nothing. The runtime also handles
//! Tab, F6 and Escape for the whole window, so the app doesn't install it yet; only the test calls [`install_runtime`].

use crate::i18n::tr;
use crate::theme::{self, ThemeKind, Tokens};
use craft_behavior::{ContentHash, DisplayOrder, Insets, MotionMode, PlanBlock, RowPlan, TextSpan, TextSpec};
use craft_theme::{Mode, Rgba, TypeStyle};
use craft_ui::list::{CardKind, CardPaint, PlanRow, RichList, RichListState, RichRows};
use craft_ui::runtime::env::{ThemeScope, with_env};
use craft_ui::style::{TokenAdjust, TokenCx};
use egui::Color32;
use std::sync::Arc;

/// The looks a row's card can have, as the plan numbers them.
const CARD: u32 = 1;
const CODE: u32 = 2;

/// Rows that never change, each with its plan and that plan's hash.
struct Rows(Vec<(Arc<RowPlan>, ContentHash)>);

impl Rows {
    /// `count` rows: plain text, a card and a block of code in turn, each starting with its number.
    fn generated(count: usize) -> Self {
        Rows((0..count).map(generated).map(|plan| (plan.content_hash(), plan)).map(|(hash, plan)| (Arc::new(plan), hash)).collect())
    }
}

fn generated(at: usize) -> RowPlan {
    let prose = format!("Row {at}. {}", "The same words again, so that rows differ in height. ".repeat(1 + at * 7 % 5));
    let card = |paint, blocks: Vec<PlanBlock>| PlanBlock::Card { inset: Insets::uniform(12.0), max_width: None, paint, blocks: blocks.into() };
    let block = match at % 3 {
        0 => PlanBlock::Text(TextSpec::new(prose)),
        1 => {
            let mut title = TextSpan::new(format!("Row {at}: a card"));
            title.strong = true;
            card(CARD, vec![PlanBlock::Text(TextSpec::spans(vec![title])), PlanBlock::Gap(4.0), PlanBlock::Text(TextSpec::new(prose))])
        }
        _ => {
            let mut code = TextSpan::new(format!("fn row_{at}() -> usize {{\n    {at}\n}}"));
            code.mono = true;
            let mut spec = TextSpec::spans(vec![code]);
            spec.ltr = true;
            card(CODE, vec![PlanBlock::Text(spec)])
        }
    };
    RowPlan::new(vec![block, PlanBlock::Gap(12.0)])
}

impl DisplayOrder<usize> for Rows {
    fn len(&self) -> usize {
        self.0.len()
    }

    fn key(&self, at: usize) -> usize {
        at
    }

    fn index_of(&self, key: &usize) -> Option<usize> {
        (*key < self.0.len()).then_some(*key)
    }
}

impl RichRows<usize> for Rows {
    fn plan(&self, at: usize) -> Arc<RowPlan> {
        Arc::clone(&self.0[at].0)
    }

    fn content(&self, at: usize) -> ContentHash {
        self.0[at].1
    }
}

/// The app's look, over whatever theme craft-ui resolved.
static APP_LOOK: TokenAdjust = TokenAdjust::new("craft-anything.look", app_look);

fn app_look(to: &mut craft_theme::Tokens, cx: &TokenCx) {
    let app = Tokens::for_kind(if cx.mode() == Mode::Dark { ThemeKind::Studio } else { ThemeKind::StudioLight });
    let rgba = |c: Color32| Rgba(c.to_srgba_unmultiplied());

    let surface = &mut to.color.surface;
    (surface.background, surface.canvas, surface.panel) = (rgba(app.canvas), rgba(app.canvas), rgba(app.canvas));
    (surface.raised, surface.sunken, surface.control) = (rgba(app.card), rgba(app.code_bg), rgba(app.field));
    let text = &mut to.color.text;
    (text.normal, text.muted, text.faint) = (rgba(app.text), rgba(app.text_dim), rgba(app.text_faint));
    text.on_selected = rgba(app.text);
    let line = &mut to.color.line;
    (line.divider, line.border, line.mark, line.focus) = (rgba(app.separator), rgba(app.card_border), rgba(app.divider), rgba(app.accent_hover));
    let accent = &mut to.color.accent;
    (accent.text, accent.on_soft, accent.soft) = (rgba(app.accent_ink), rgba(app.accent_ink), rgba(app.accent_soft));
    let state = &mut to.color.state;
    (state.hover, state.pressed, state.selected) = (rgba(app.hover), rgba(app.pressed), rgba(app.accent_soft));

    (to.shape.radius.sm, to.shape.radius.control, to.shape.radius.surface) = (app.radius_sm, app.radius, app.radius_lg);
    let sized = |style: TypeStyle, size: f32| TypeStyle { line_height: style.line_height * size / style.size, size, ..style };
    to.typography.body = sized(to.typography.body, theme::BODY);
    to.typography.body_strong = sized(to.typography.body_strong, theme::BODY);
    to.typography.mono = sized(to.typography.mono, theme::LABEL);
}

/// Puts craft-ui's runtime on `ctx`. It takes keys and focus in the whole window from then on.
fn install_runtime(ctx: &egui::Context) {
    let spec = craft_ui::InstallSpec::new(craft_host::target::ShellInfo::default(), Arc::new(craft_window::system::NoWindows));
    craft_ui::install(ctx, spec).expect("a context without the runtime, between passes");
}

/// The list in all the room of `ui`, in the app's theme and motion.
fn show(ui: &mut egui::Ui, state: &mut RichListState<usize>, rows: &Rows) {
    let mode = if Tokens::get(ui.ctx()).dark() { Mode::Dark } else { Mode::Light };
    let still = crate::motion::reduced(ui.ctx());
    let set = |env: &mut craft_ui::runtime::env::Overrides| {
        env.theme = Some(ThemeScope::new().mode(mode).adjust(&APP_LOOK));
        env.motion = still.then_some(MotionMode::Reduced);
    };
    with_env(ui, set, |ui| {
        let _ = RichList::new(tr("Messages"), state).show_rows(ui, rows, |_, row: PlanRow<'_>| {
            row.cards(|paint| match paint {
                CARD => CardPaint::new(CardKind::Raised).wide(),
                CODE => CardPaint::new(CardKind::Sunken).wide(),
                _ => CardPaint::default(),
            })
        });
    });
}

mod tests {
    use super::*;
    use crate::{CraftApp, demo};
    use craft_anything_engine::Mode as AppMode;
    use egui::accesskit::Role;
    use egui_kittest::Harness;
    use egui_kittest::kittest::{NodeT, Queryable};

    const ROWS: usize = 2000;

    /// The app with the list in a window over its Home.
    struct WithList {
        app: CraftApp,
        rows: Rows,
        list: RichListState<usize>,
    }

    impl eframe::App for WithList {
        fn logic(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
            self.app.logic(ctx, frame);
        }

        fn ui(&mut self, ui: &mut egui::Ui, _: &mut eframe::Frame) {
            self.app.show(ui);
            let t = Tokens::get(ui.ctx());
            egui::Window::new("Rows").fixed_pos([330.0, 90.0]).fixed_size([560.0, 480.0]).frame(egui::Frame::new().fill(t.canvas).inner_margin(12)).show(
                ui.ctx(),
                |ui| {
                    ui.set_min_size(ui.available_size());
                    show(ui, &mut self.list, &self.rows);
                },
            );
        }
    }

    fn harness() -> Harness<'static, WithList> {
        let app = demo::app(demo::engine(AppMode::Beginner, true));
        let mut h = Harness::builder().with_size(egui::vec2(1000.0, 640.0)).build_eframe(move |cc| {
            CraftApp::setup_context(&cc.egui_ctx);
            install_runtime(&cc.egui_ctx);
            WithList { app, rows: Rows::generated(ROWS), list: RichListState::new() }
        });
        h.run_steps(8);
        h
    }

    fn wheel_down(h: &mut Harness<'_, WithList>) {
        h.event(egui::Event::PointerMoved(egui::pos2(600.0, 300.0)));
        h.step();
        for _ in 0..5 {
            h.event(egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: egui::vec2(0.0, -400.0),
                modifiers: egui::Modifiers::NONE,
                phase: egui::TouchPhase::Move,
                source: egui::MouseWheelSource::Wheel,
            });
            h.run_steps(4);
        }
    }

    /// The positions of the rows in the accessibility tree, in order, and the size the list gives for its set.
    fn rows_told(h: &Harness<'_, WithList>) -> (Vec<usize>, Option<usize>) {
        let list = h.get_by_role_and_label(Role::List, "Messages");
        let mut told: Vec<_> = list.query_all_by_role(Role::ListItem).filter_map(|row| row.accesskit_node().position_in_set()).collect();
        told.sort_unstable();
        (told, list.accesskit_node().size_of_set())
    }

    #[test]
    fn rows_scroll_and_say_where_they_are_in_the_list() {
        let mut h = harness();
        let (before, _) = rows_told(&h);
        assert!(!before.is_empty() && before.len() < ROWS / 10, "only the rows near the view are built: {}", before.len());

        wheel_down(&mut h);
        let (after, of) = rows_told(&h);
        assert!(after[0] > before[before.len() - 1], "the wheel scrolled past the first rows");
        assert!(after.windows(2).all(|two| two[0] + 1 == two[1]), "their positions follow each other: {after:?}");
        assert_eq!(of, Some(ROWS), "the list says how many there are");
    }
}
