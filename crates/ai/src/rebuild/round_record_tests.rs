//! R2.14: each build round leaves a record in the project's `rounds.json`, however it ends, with
//! its builder's list of what changed checked against the files. Driven through the whole run with
//! a scripted API builder and a scripted check.

use super::*;
use crate::agent::tests::turn;
use crate::agent::{ApiConversation, EngineHost, LoopConfig, ModelSlot};
use crate::model::{Block, ChatModel, Delta, Msg, Stop, StopReason, TurnRequest, TurnResult};
use craft_anything_engine::workspace::rounds::{ListVerdict, RoundRecord};

/// What the scripted check does.
#[derive(Clone)]
enum Verdict {
    /// The build works and looks this alike.
    Alike(f64),
    /// The check can't look at all, both times it's tried.
    CantLook,
    /// It works, and the person presses Pause as it finishes.
    PausedAfter(CancelToken),
}

struct Judged(Verdict);

impl Check for Judged {
    fn id(&self) -> &'static str {
        "judged"
    }
    fn run(&self, cx: &mut CheckCx) -> Result<CheckResult, ToolError> {
        let worked = CheckResult::new(self.id(), cx.round, true, "It works.");
        match &self.0 {
            Verdict::Alike(s) => Ok(CheckResult { similarity: Some(*s), ..worked }),
            Verdict::CantLook => Err(ToolError::new(ErrorCode::ProgramFailed, "The browser went away.")),
            Verdict::PausedAfter(stop) => {
                stop.cancel();
                Ok(worked)
            }
        }
    }
}

struct JudgedKind(Verdict);

impl TargetKind for JudgedKind {
    fn id(&self) -> &'static str {
        "judged"
    }
    fn words(&self) -> KindWords {
        KindWords { button: "Build it", icon: "code", ready: "It's ready", change_hint: "Ask for a change" }
    }
    fn detect(&self, _cx: &DetectCx) -> Option<u32> {
        Some(1000)
    }
    fn default_stack(&self, _cx: &DetectCx) -> &'static str {
        "Scripted stack"
    }
    fn goal(&self) -> &'static str {
        "a scripted app"
    }
    fn checks(&self, _ws: &Workspace) -> Vec<Box<dyn Check>> {
        vec![Box::new(Judged(self.0.clone()))]
    }
}

/// A builder that writes `files` into the app on every turn and replies `reply`, keeping the
/// prompts it was sent.
struct Writes {
    app: PathBuf,
    files: Vec<(&'static str, &'static str)>,
    reply: String,
    prompts: Arc<Mutex<Vec<String>>>,
}

impl ChatModel for Writes {
    fn turn(&mut self, request: &TurnRequest<'_>, delta: &mut dyn FnMut(Delta), _stop: &Stop) -> Result<TurnResult, ToolError> {
        self.prompts.lock().unwrap_or_else(PoisonError::into_inner).push(request.messages.last().map(Msg::text).unwrap_or_default());
        for (rel, text) in &self.files {
            let path = self.app.join(rel);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }
        delta(Delta::Text(self.reply.clone()));
        turn(vec![Block::Text { text: self.reply.clone() }], StopReason::EndTurn)
    }
    fn model(&self) -> String {
        "writes".into()
    }
}

fn project() -> (tempfile::TempDir, Workspace) {
    let dir = tempfile::tempdir().unwrap();
    let mut ws = Workspace::create(dir.path(), "Notes", "Make a notes app", TargetRef::None).unwrap();
    ws.manifest.stack = "Scripted stack".into();
    ws.save().unwrap();
    std::fs::create_dir_all(ws.app_dir()).unwrap();
    (dir, ws)
}

/// One run with a request; `verdict` is given the worker's stop, for a check that pauses.
fn run_once(
    ws: &mut Workspace,
    files: Vec<(&'static str, &'static str)>,
    reply: &str,
    verdict: impl FnOnce(&CancelToken) -> Verdict,
) -> (Result<String, ToolError>, Vec<String>) {
    let mut worker = check_worker(ws, false);
    let prompts = Arc::default();
    let model = Writes { app: ws.app_dir(), files, reply: reply.into(), prompts: Arc::clone(&prompts) };
    let slot =
        ModelSlot { name: "Writes".into(), model: Box::new(model), local: true, effort: None, max_turns: 10, context_tokens: 0, tools: Default::default() };
    let api = ApiConversation::start(Arc::new(EngineHost(worker.engine.clone())), vec![slot], LoopConfig::default()).unwrap();
    let entry = crate::BackendEntry {
        config: crate::BackendConfig {
            name: "Writes".into(),
            kind: BackendKind::OpenaiCompatible,
            model: "writes".into(),
            base_url: None,
            ssh_host: None,
            enabled: true,
        },
        options: Default::default(),
    };
    let mut kinds = KindRegistry::built_in();
    kinds.register(Arc::new(JudgedKind(verdict(&worker.stop))));
    let opts = RunOptions { message: Some("Make the notes page".into()), kinds, max_rounds: 1, ..RunOptions::default() };
    let result = worker.run(ws, entry, Some(api), None, KeptHistory::default(), &opts);
    let prompts = prompts.lock().unwrap_or_else(PoisonError::into_inner).clone();
    (result, prompts)
}

fn saved(ws: &Workspace) -> Vec<RoundRecord> {
    rounds::read(&ws.root).unwrap()
}

const NOTES_PAGE: &str = "Made the page.\n\n[changes]\n- There's now a page to write notes on. | files: index.html\n[/changes]\n";

#[test]
fn a_round_records_its_files_usage_check_and_the_builders_checked_list() {
    let (_d, mut ws) = project();
    let (result, prompts) =
        run_once(&mut ws, vec![("index.html", "<h1>Notes</h1>\n<textarea></textarea>\n"), ("src/app.js", "let notes = [];\n")], NOTES_PAGE, |_| {
            Verdict::Alike(97.0)
        });
    result.unwrap();
    assert!(prompts.first().is_some_and(|p| p.contains(rounds::LIST_OPEN)), "the builder is asked for its list: {prompts:?}");
    let all = saved(&ws);
    assert_eq!(all.len(), 1, "{all:?}");
    let r = &all[0];
    assert_eq!(r.ended, RoundEnd::Checked);
    assert!(r.builder_worked && r.usage.turns >= 1 && r.usage.tokens() > 0, "{:?}", r.usage);
    assert!(r.ended_ms >= r.started_ms);
    let files = r.files.as_ref().unwrap();
    assert_eq!(files.added, 2, "{files:?}");
    assert!(files.lines_added > 0);
    let check = r.check.as_ref().unwrap();
    assert!(!check.reused);
    assert_eq!(check.results[0].similarity, Some(97.0));
    assert_eq!(Some(check.results[0].number), ws.manifest.checks.last().map(|c| c.number), "the same number as the check's card");
    let list = r.changes.as_ref().unwrap();
    assert_eq!(list.verdict, ListVerdict::Checked);
    assert_eq!(list.items[0].matched, Some(true));
    assert_eq!(list.uncovered_files, 1, "src/app.js changed and no item names it");
    assert_eq!(ws.manifest.last_reply, "Made the page.", "the reply shown keeps the builder's words, not its list");
}

#[test]
fn a_round_whose_check_couldnt_run_is_kept_with_what_is_known() {
    let (_d, mut ws) = project();
    let (result, _) = run_once(&mut ws, vec![("index.html", "<h1>Notes</h1>\n")], NOTES_PAGE, |_| Verdict::CantLook);
    assert!(result.is_err());
    let all = saved(&ws);
    let r = all.last().unwrap();
    assert!(matches!(&r.ended, RoundEnd::Failed { why } if !why.is_empty()), "{:?}", r.ended);
    assert!(r.check.is_none(), "it ended before a check");
    assert_eq!(r.files.as_ref().map(|f| f.added), Some(1), "what the builder wrote still counts");
    assert!(r.changes.is_some(), "and its list is kept");
}

#[test]
fn a_paused_round_is_kept_as_stopped_without_the_check_it_didnt_finish() {
    let (_d, mut ws) = project();
    let (result, _) = run_once(&mut ws, vec![("index.html", "<h1>Notes</h1>\n")], NOTES_PAGE, |stop| Verdict::PausedAfter(stop.clone()));
    assert_eq!(result.unwrap_err().code, ErrorCode::Cancelled);
    let r = saved(&ws).pop().unwrap();
    assert_eq!(r.ended, RoundEnd::Stopped);
    assert!(r.check.is_none(), "a paused round's check doesn't count (#2430)");
    assert!(r.files.is_some(), "the files are still counted after the pause: {:?}", r.files_not_counted);
}

#[test]
fn a_kept_check_and_a_round_that_changed_nothing_are_said_as_they_are() {
    let (_d, mut ws) = project();
    let page = vec![("index.html", "<h1>Notes</h1>\n")];
    run_once(&mut ws, page.clone(), NOTES_PAGE, |_| Verdict::Alike(97.0)).0.unwrap();
    // The same bytes again, with a list that claims a change.
    let claims = "Done.\n[changes]\n- The title is bigger. | files: index.html\n[/changes]\n";
    run_once(&mut ws, page, claims, |_| Verdict::Alike(97.0)).0.unwrap();
    let all = saved(&ws);
    assert_eq!(all.len(), 2, "{all:?}");
    let second = &all[1];
    assert!(second.round > all[0].round);
    assert_eq!(second.files.as_ref().map(|f| f.total()), Some(0), "nothing changed");
    assert!(second.check.as_ref().is_some_and(|c| c.reused), "the earlier results stood: {:?}", second.check);
    let list = second.changes.as_ref().unwrap();
    assert_eq!(list.verdict, ListVerdict::Unverified, "a claim with no file changed isn't shown as checked");
}

#[test]
fn the_builders_proposed_next_requests_are_kept_with_the_round_and_not_in_its_words() {
    let (_d, mut ws) = project();
    let reply = format!("{NOTES_PAGE}\n[next]\n- Add a search box\n- Let notes have colours\n[/next]\n");
    let (result, prompts) = run_once(&mut ws, vec![("index.html", "<h1>Notes</h1>\n")], &reply, |_| Verdict::Alike(97.0));
    result.unwrap();
    assert!(prompts.first().is_some_and(|p| p.contains(rounds::NEXT_OPEN)), "the builder is asked for them: {prompts:?}");
    let r = saved(&ws).pop().unwrap();
    assert_eq!(r.next, ["Add a search box", "Let notes have colours"]);
    assert!(r.changes.is_some(), "the change list is still read beside them");
    assert_eq!(ws.manifest.last_reply, "Made the page.", "the reply shown keeps the builder's words, not its proposals");
}

#[test]
fn a_round_keeps_the_builder_that_really_ran_it_when_the_project_names_none() {
    let (_d, mut ws) = project();
    assert!(ws.manifest.builder.is_none(), "left on Automatic");
    run_once(&mut ws, vec![("index.html", "<h1>Notes</h1>\n")], NOTES_PAGE, |_| Verdict::Alike(97.0)).0.unwrap();
    let r = saved(&ws).pop().unwrap();
    assert_eq!(r.builder.as_deref(), Some("Writes"), "the AI the run used, by its name in Settings → AI");
}
