//! Requests lined up for after the build (R2.14): while a build runs, "Queue for after" beside Send
//! puts what is in the prompt box on the project's list (`project_follow_up_add`) instead of
//! sending it to the build as a note. The list is the engine's (`workspace::follow_ups`), kept in
//! the project, so it outlives the app and the CLI and MCP change the same one.
//!
//! When a build this app watches ends, [`follow_ups::next`] decides: after a ready build with
//! nothing waiting on the person, the first one is taken off the list (`project_follow_up_remove`,
//! which only one window or process gets) and sent through the same path as a typed message; if it
//! didn't start, it goes back in front. Otherwise the list is held, and "Needs you" says why and
//! offers "Send now". Nothing starts on its own after the app opens again.
//!
//! "Needs you" shows the list as one line, "Queued (n)", which opens in place (`crate::needs_you`).

use crate::CraftApp;
use crate::i18n::{tr, trf};
use craft_anything_engine::evidence::{ErrorCode, ToolError};
use craft_anything_engine::tools::follow_up_tools::{ADD_TOOL, REMOVE_TOOL};
use craft_anything_engine::workspace::follow_ups::{self, BuildEnd, FollowUp, Hold, Next};
use craft_anything_engine::workspace::{Status, Workspace};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// What a change on its way is for.
#[derive(Debug, Clone)]
enum Purpose {
    /// "Queue for after": the words go back in the prompt box if it isn't saved.
    Add { text: String },
    /// Remove.
    Remove,
    /// Edit: the words are in the prompt box already; it leaves the list.
    Edit { text: String },
    /// Taken off the list to start it now: `automatic` when a build ended, else "Send now".
    Start { automatic: bool },
}

/// Why a project's list waits instead of running.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Held {
    /// As [`follow_ups::next`] decided.
    Hold(Hold),
    /// Its start was tried and didn't happen.
    StartFailed,
}

impl Held {
    /// What the region says, in a few words.
    pub fn words(self) -> String {
        match self {
            Held::Hold(Hold::NotSinceOpened) => tr("Held: nothing starts by itself after Craft Anything opens."),
            // A problem or a round or spending limit: the app sees only that it didn't end ready.
            Held::Hold(Hold::Stopped) => tr("Held: the build stopped before it was ready."),
            Held::Hold(Hold::Paused) => tr("Held: the build was paused."),
            Held::Hold(Hold::NeedsPerson) => tr("Held: something needs you first."),
            Held::StartFailed => tr("Held: it couldn't start."),
        }
    }
}

/// The app's view of every project's list.
#[derive(Default)]
pub struct FollowUps {
    /// Each project's list as last read, or why it couldn't be read.
    read: HashMap<PathBuf, Result<Vec<FollowUp>, String>>,
    /// Why a project's list waits, from the last build this app saw end there.
    held: HashMap<PathBuf, Held>,
    /// Changes on their way, by job.
    jobs: HashMap<u64, (PathBuf, Purpose)>,
}

impl FollowUps {
    /// A change to `root`'s list is on its way: its buttons wait for it.
    pub fn changing(&self, root: &Path) -> bool {
        self.jobs.values().any(|(r, _)| r == root)
    }

    /// Read `root`'s list again when it is next shown.
    pub fn forget(&mut self, root: &Path) {
        self.read.remove(root);
    }
}

/// `root`'s list, the next first, read when it isn't known (a small file, as `try_next` reads the
/// rounds); why it couldn't be read instead.
pub fn read(app: &mut CraftApp, root: &Path) -> Result<Vec<FollowUp>, String> {
    app.follow_ups.read.entry(root.to_path_buf()).or_insert_with(|| follow_ups::list(root).map_err(|e| e.for_people())).clone()
}

/// `root`'s list, or none when it can't be read.
pub fn items(app: &mut CraftApp, root: &Path) -> Vec<FollowUp> {
    read(app, root).unwrap_or_default()
}

/// Why `root`'s list waits, when no build runs there; `None` while one does (the first runs when it
/// finishes).
pub fn held(app: &CraftApp, root: &Path) -> Option<Held> {
    if app.runs.is_busy(root) {
        return None;
    }
    Some(app.follow_ups.held.get(root).copied().unwrap_or(Held::Hold(Hold::NotSinceOpened)))
}

/// Why "Queue for after" can't take what is in the open project's prompt box, if it can't.
pub fn cannot_queue(app: &CraftApp) -> Option<String> {
    if !app.state.project_attachments.is_empty() {
        return Some(tr("Pictures and videos can't be queued yet: send them with a note, or remove them to queue the words."));
    }
    if app.state.just_ask {
        return Some(tr("A question is answered straight away, so it isn't queued. Switch to Change it to queue a request."));
    }
    let text = app.state.project_input.trim();
    if text.is_empty() {
        return Some(tr("Type the request to queue first."));
    }
    if crate::approvals::command_in(text).is_some() || matches!(crate::just_ask::question_in(text, false), Ok(Some(_))) {
        return Some(tr("A question or a command isn't queued: send it instead."));
    }
    None
}

/// The first line of a request, for its row.
pub fn first_line(text: &str) -> &str {
    text.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or_default()
}

impl CraftApp {
    /// "Queue for after": line up what is in the open project's prompt box to run when its build
    /// finishes (`project_follow_up_add`). The box is emptied at once and keeps the keyboard; the
    /// words come back if they can't be saved.
    pub fn queue_follow_up(&mut self) {
        let Some(root) = self.workspace.as_ref().map(|w| w.root.clone()) else { return self.toast(tr("Open a project first."), true) };
        if !self.running() {
            return self.toast(tr("Nothing is building, so send it now instead."), false);
        }
        if let Some(why) = cannot_queue(self) {
            return self.toast(why, true);
        }
        let text = self.state.project_input.trim().to_string();
        self.state.project_input.clear();
        crate::try_next::put_away(self, &root);
        let job = self.act(ADD_TOOL, json!({"project": root, "text": text}), tr("Queue for after"));
        self.follow_ups.jobs.insert(job, (root, Purpose::Add { text }));
        if let Some(ctx) = self.jobs.repaint_ctx() {
            crate::project::focus_prompt(ctx);
        }
    }

    /// Take a waiting request off the open project's list (`project_follow_up_remove`).
    pub fn remove_follow_up(&mut self, id: u32) {
        let Some(root) = self.workspace.as_ref().map(|w| w.root.clone()) else { return };
        let job = self.act(REMOVE_TOOL, json!({"project": root, "id": id}), tr("Remove"));
        self.follow_ups.jobs.insert(job, (root, Purpose::Remove));
    }

    /// Put a waiting request's words back in the empty prompt box to change and send, and take it
    /// off the list (`project_follow_up_remove`). Refused while the box holds anything.
    pub fn edit_follow_up(&mut self, id: u32) {
        let Some(root) = self.workspace.as_ref().map(|w| w.root.clone()) else { return };
        if !self.state.project_input.trim().is_empty() || !self.state.project_attachments.is_empty() {
            return self.toast(tr("Empty the prompt box first, so nothing in it is lost."), true);
        }
        let Some(item) = items(self, &root).into_iter().find(|f| f.id == id) else { return };
        self.state.project_input.clone_from(&item.text);
        let job = self.act(REMOVE_TOOL, json!({"project": root, "id": id}), tr("Edit"));
        self.follow_ups.jobs.insert(job, (root, Purpose::Edit { text: item.text }));
        if let Some(ctx) = self.jobs.repaint_ctx() {
            crate::project::focus_prompt(ctx);
        }
    }

    /// "Send now": start the open project's first waiting request as its next request, through the
    /// same path as a typed one. Not while a build runs: it runs after that one.
    pub fn send_follow_up_now(&mut self) {
        let Some(root) = self.workspace.as_ref().map(|w| w.root.clone()) else { return };
        if self.runs.is_busy(&root) {
            return self.toast(tr("A build is running: this request runs when it finishes."), false);
        }
        if let Some(first) = items(self, &root).first() {
            self.claim_follow_up(&root, first.id, false);
        }
    }

    /// A build this app watched ended on `root` and nothing else starts there: start the next
    /// waiting request, or keep the list and remember why ([`follow_ups::next`]). Answers whether
    /// one is being started: then the end isn't told now, but the queued run's end is, or this
    /// one's if it doesn't start (`follow_up_done`).
    pub(crate) fn after_build(&mut self, root: &Path, ok: bool, paused: bool) -> bool {
        let ready = ok && Workspace::open(root).is_ok_and(|ws| ws.manifest.status == Status::Ready);
        let end = if paused {
            BuildEnd::Paused
        } else if ready {
            BuildEnd::Ready
        } else {
            BuildEnd::Stopped
        };
        // What "Needs you" shows for the open project; another project's waiting requests on disk.
        let needs_person = if self.workspace.as_ref().is_some_and(|w| w.root == root) {
            !crate::needs_you::pending(&self.state.feed).is_empty()
        } else {
            Workspace::open(root).is_ok_and(|ws| !craft_anything_engine::inbox::Inbox::new(ws.inbox_dir()).pending().is_empty())
        };
        self.follow_ups.forget(root);
        let list = items(self, root);
        match follow_ups::next(Some(end), needs_person, list.is_empty()) {
            Next::Nothing => {
                self.follow_ups.held.remove(root);
                false
            }
            Next::Start => {
                self.follow_ups.held.remove(root);
                list.first().is_some_and(|first| self.claim_follow_up(root, first.id, true))
            }
            Next::Hold(why) => {
                self.follow_ups.held.insert(root.to_path_buf(), Held::Hold(why));
                false
            }
        }
    }

    /// Take request `id` off `root`'s list to start it: only one window or process gets it.
    /// Answers whether this call is taking it (not when a start is already on its way there).
    fn claim_follow_up(&mut self, root: &Path, id: u32, automatic: bool) -> bool {
        if self.follow_ups.jobs.values().any(|(r, p)| r == root && matches!(p, Purpose::Start { .. })) {
            return false;
        }
        let job = self.act(REMOVE_TOOL, json!({"project": root, "id": id}), tr("Send now"));
        self.follow_ups.jobs.insert(job, (root.to_path_buf(), Purpose::Start { automatic }));
        true
    }

    /// A build ended ready and its queued request was to start, but didn't: its end is told now,
    /// as it would have been with nothing queued.
    fn tell_untold_end(&mut self, root: &Path, automatic: bool) {
        if automatic {
            self.notices.push(crate::tell::Told::project(crate::tell::Event::Finished, root));
        }
    }

    /// A follow-up tool finished.
    pub(crate) fn follow_up_done(&mut self, job: u64, params: &Value, result: Result<Value, ToolError>) {
        let Some((root, purpose)) = self.follow_ups.jobs.remove(&job) else {
            if let Some(root) = params.get("project").and_then(Value::as_str) {
                self.follow_ups.forget(Path::new(root));
            }
            return;
        };
        self.follow_ups.forget(&root);
        match (purpose, result) {
            (Purpose::Add { .. }, Ok(_)) => crate::keys::say(self, tr("Queued. It runs when this build finishes.")),
            (Purpose::Add { text }, Err(e)) => {
                // Back in the box, before anything typed since.
                if self.workspace.as_ref().is_some_and(|w| w.root == root) {
                    let input = &mut self.state.project_input;
                    *input = if input.trim().is_empty() { text } else { format!("{text}\n{input}") };
                }
                let lead = tr("It wasn't queued.");
                self.toast(format!("{lead} {}", e.for_people()), true);
            }
            (Purpose::Remove, Ok(_)) => crate::keys::say(self, tr("Removed from the queue.")),
            (Purpose::Edit { .. }, Ok(_)) => crate::keys::say(self, tr("Back in the prompt box, off the queue.")),
            (Purpose::Edit { text }, Err(e)) => {
                // Still on the list: the copy in the box goes, so it isn't sent twice.
                if self.workspace.as_ref().is_some_and(|w| w.root == root) && self.state.project_input.trim() == text.trim() {
                    self.state.project_input.clear();
                }
                self.toast(e.for_people(), true);
            }
            (Purpose::Remove, Err(e)) => self.toast(e.for_people(), true),
            (Purpose::Start { automatic }, Ok(v)) => match serde_json::from_value::<FollowUp>(v["removed"].clone()) {
                Ok(item) => self.start_follow_up(&root, item, automatic),
                Err(e) => {
                    self.tell_untold_end(&root, automatic);
                    self.toast(e.to_string(), true);
                }
            },
            // Another window or process took it first, or it was removed: it runs there, or not at
            // all. Nothing more starts here, so the build that ended is told.
            (Purpose::Start { automatic }, Err(e)) if e.code == ErrorCode::NotFound => self.tell_untold_end(&root, automatic),
            (Purpose::Start { automatic }, Err(e)) => {
                self.tell_untold_end(&root, automatic);
                self.follow_ups.held.insert(root, Held::StartFailed);
                self.toast(e.for_people(), true);
            }
        }
    }

    /// Start a request taken off `root`'s list as the person's next request: the open project's
    /// through the prompt box's own path, another's in the background as its notes are. One that
    /// didn't start goes back in front.
    fn start_follow_up(&mut self, root: &Path, item: FollowUp, automatic: bool) {
        // Something started there meanwhile (the person sent a message): it runs after that one.
        // Otherwise it started if the project is now building, or waiting for a free build slot
        // (`RunSet::start` queues it then, and it starts by itself).
        let started = if self.runs.is_busy(root) {
            false
        } else if self.workspace.as_ref().is_some_and(|w| w.root == root) {
            crate::try_next::put_away(self, root);
            self.deliver(root.to_path_buf(), item.text.clone(), Vec::new(), Ok(Vec::new()));
            self.runs.is_busy(root)
        } else {
            self.start_follow_up_elsewhere(root, &item.text)
        };
        if started {
            self.follow_ups.held.remove(root);
            let request = [("request", first_line(&item.text))];
            let words = if automatic { trf("Your queued request started: {request}", &request) } else { trf("Sent: {request}", &request) };
            crate::keys::say(self, words);
            return;
        }
        let busy = self.runs.is_busy(root);
        // Something else started there (the person's own message): its end is told. Else nothing
        // runs, and the build that ended is told now.
        if !busy {
            self.tell_untold_end(root, automatic);
        }
        if let Err(e) = follow_ups::put_back(root, item) {
            self.toast(e.for_people(), true);
        }
        self.follow_ups.forget(root);
        if !busy {
            self.follow_ups.held.insert(root.to_path_buf(), Held::StartFailed);
        }
    }

    /// Start a waiting request on a project that isn't open, as its builder's notes are.
    fn start_follow_up_elsewhere(&mut self, root: &Path, text: &str) -> bool {
        let Ok(ws) = Workspace::open(root) else { return false };
        let Some(backend) = self.builder_backend(ws.manifest.builder.as_deref()) else { return false };
        let opts = self.run_options(Some(backend), Some(text.to_string()), Some(text.to_string()), Vec::new());
        match self.launch(ws, opts) {
            Ok(_) => true,
            Err(e) => {
                self.toast(e.message, true);
                false
            }
        }
    }
}
