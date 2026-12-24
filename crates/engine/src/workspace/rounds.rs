//! What each round of a build did (R2.14), kept in the project as [`ROUNDS_FILE`]: when it ran,
//! what the builder's turns used, which of the app's files and lines changed, the check it ended
//! with, and the builder's own list of what it changed, checked against those files. The builder
//! may also propose a few next requests the person might make; with the requirements the last
//! check found unmet they are the project's suggested next requests ([`suggested`]).
//!
//! A round is the builder's turn (or turns, when the person's notes or a reminder send it back
//! before the check) and the check that follows. A round that fails or is paused part-way is kept
//! too, with what is known by then. The build run is the only writer; `project_rounds_list` and
//! `project_report_export` read it.
//!
//! Files are compared without git: before the round the app's files are listed with their size
//! and a SHA-256 of their bytes (a text file's contents kept for counting lines), and after it the
//! same again. Git's folder, Craft Anything's own records and what a build makes again
//! (dependencies, build output, caches) are left out, as the progress check and `build_files_list`
//! leave them out. Lines are counted without a diff: a line counts as added or removed when its
//! text appears more or fewer times in the file than before, so a line that only moved isn't
//! counted.

use super::Workspace;
use super::progress::left_out_of_app;
use crate::CancelToken;
use crate::versioned::{Step, upgrade};
use craft_anything_evidence::{ErrorCode, ToolError};
use craft_anything_platform::fs::read_file_capped;
use craft_anything_platform::sync::Mutex;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::io::Read;
use std::path::Path;
use std::sync::PoisonError;
use std::time::SystemTime;

/// Where the rounds are kept in the project folder.
pub const ROUNDS_FILE: &str = "rounds.json";
/// Where `project_report_export` writes the build report unless told otherwise.
pub const REPORT_FILE: &str = "craft-build-report.md";
/// The lock every save of [`ROUNDS_FILE`] holds, so two writers can't lose a round.
const ROUNDS_LOCK: &str = "inbox/rounds.lock";
/// The current `rounds.json` format version. Bumping it means appending a step to [`ROUNDS_STEPS`].
pub const ROUNDS_VERSION: u32 = 1;
/// The oldest version this build reads; the file was new at it.
const FIRST_VERSION: u32 = 1;
const ROUNDS_STEPS: &[Step<Value>] = &[];
const _: () = assert!(FIRST_VERSION + ROUNDS_STEPS.len() as u32 == ROUNDS_VERSION, "one step per rounds.json version");
/// A real record is well under this; anything bigger isn't one.
const MAX_ROUNDS_BYTES: u64 = 32 * 1024 * 1024;
/// The most rounds kept; the oldest go first.
pub const MAX_ROUNDS_KEPT: usize = 500;

/// The most files and folders a round's look over the app reads. Past it nothing is counted, and
/// the round says so.
pub const MAX_SCANNED: usize = 20_000;
const MAX_DEPTH: usize = 64;
/// Files bigger than this are compared by size and modification time, not by their bytes.
const MAX_HASHED: u64 = 32 * 1024 * 1024;
/// The most bytes one look over the app reads; files past it are compared by size and time.
const MAX_READ: u64 = 512 * 1024 * 1024;
/// Text files bigger than this are compared, but their lines aren't counted.
const MAX_TEXT_FILE: u64 = 1024 * 1024;
/// The most text one look over the app keeps for counting lines.
const MAX_TEXT_KEPT: u64 = 32 * 1024 * 1024;
/// How much of a file's start is read to tell text from binary.
const SNIFF: usize = 8 * 1024;
/// The most changed files a round lists by name; the counts cover every one.
pub const MAX_LISTED_PATHS: usize = 100;

/// The most items of the builder's change list kept, and the most characters of each.
pub const MAX_ITEMS: usize = 8;
pub const MAX_ITEM_CHARS: usize = 240;
/// The most files or folders one item may name, and the most characters of each.
const MAX_NAMED: usize = 8;
const MAX_NAMED_CHARS: usize = 160;
/// Only the end of a reply is searched for the list: it is asked for as the last thing.
const MAX_REPLY_READ: usize = 64 * 1024;
/// The most characters of why a round failed.
const MAX_WHY_CHARS: usize = 300;

/// The lines that open and close the builder's change list in its reply.
pub const LIST_OPEN: &str = "[changes]";
pub const LIST_CLOSE: &str = "[/changes]";
/// The lines that open and close the next requests the builder proposes, after its change list.
pub const NEXT_OPEN: &str = "[next]";
pub const NEXT_CLOSE: &str = "[/next]";
/// Both delimited sections a reply may end with: they are the round's record, not words to show.
const SECTIONS: [(&str, &str); 2] = [(LIST_OPEN, LIST_CLOSE), (NEXT_OPEN, NEXT_CLOSE)];

/// The most next requests kept from the builder, and the most characters of each.
pub const MAX_NEXT: usize = 3;
pub const MAX_NEXT_CHARS: usize = 100;
/// The most characters of one proposed request read before its markup is taken out.
const MAX_PLAIN_READ: usize = 4 * MAX_NEXT_CHARS;
/// The most suggested next requests, from both sources together.
pub const MAX_SUGGESTED: usize = 3;
/// The most characters of an unmet requirement's words in a suggestion, and of what the check
/// found instead.
const MAX_REQUIREMENT_CHARS: usize = 160;
const MAX_FINDING_CHARS: usize = 100;
/// How a suggestion made from an unmet requirement starts: a requirement says what should be
/// true, so the request asks for it to be made true ("Fix: …" would read as if it were the fault).
pub const GOAL_PREFIX: &str = "Make this true: ";

/// What every builder turn is asked to end its reply with. Every backend gives its reply as text,
/// so the list and the proposed next requests are delimited sections of it, read by
/// [`parse_change_list`] and [`parse_next`].
pub const CHANGE_LIST_ASK: &str = "\n\nWhen you finish this turn, end your reply with a short list of what you changed, for the person, who doesn't code. Write it exactly like this, at the end of your reply:\n\n[changes]\n- One sentence in plain words about one change: what the person will notice. | files: src/menu.js, src/styles\n[/changes]\n\nAt most 8 items, one sentence each. Say what changed for the person, not how: no file names or code in the sentence, and not in the style of a commit message. After `| files:` name the files or folders in the app the change is in, so Craft Anything can check the list against the files that changed. If you changed nothing, write the two lines with nothing between them.\n\nThen, if there is something the person may well want to ask for next, add up to 3 such requests after the list, each on one line, written as the person would ask for it: plain words, no code or file names, under 80 characters. Write them exactly like this:\n\n[next]\n- One short request the person might make next.\n[/next]\n\nIf nothing comes to mind, leave the [next] lines out.";

/// One round of a build, as `rounds.json` and the project's tools give it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct RoundRecord {
    /// Counted from 1 across the project's builds; a round stopped part-way has its number too.
    pub round: u32,
    /// When it started and ended, in milliseconds since 1970 (UTC).
    pub started_ms: u64,
    pub ended_ms: u64,
    pub ended: RoundEnd,
    /// The builder worked in this round. A run that only checks a build an earlier run left
    /// unchecked has a round without a builder turn.
    pub builder_worked: bool,
    /// What the builder's turns in this round used.
    pub usage: RoundUsage,
    /// The app's files the round changed; `None` when they weren't counted
    /// (`files_not_counted` says why).
    pub files: Option<FileChanges>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub files_not_counted: Option<String>,
    /// The check the round ended with; `None` when it ended before one.
    pub check: Option<RoundCheck>,
    /// The builder's list of what it changed; `None` when it gave none that could be read.
    pub changes: Option<ChangeList>,
    /// The next requests the builder proposed at the end of its last turn that gave any, cleaned:
    /// one line each, at most [`MAX_NEXT`]. Untrusted words, shown as written and never acted on.
    /// Missing from files saved before it was kept, which read as none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub next: Vec<String>,
    /// The AI that ran the round's builder turns, by its name in Settings → AI (the form of the
    /// project's `builder` and of Make's choice), whether the person picked it or it was the
    /// default. None for a round without a builder turn, and in files saved before it was kept,
    /// which stay version 1.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub builder: Option<String>,
    /// When the request this round worked on was started, in milliseconds since 1970 (UTC): the
    /// project's first build, or a follow-up request the person sent. Every round of one request
    /// has the same value, a run that carries it on (Continue, Try again) included, so the rounds
    /// of the first build can be told from later requests'. None in files saved before it was
    /// kept, which stay version 1.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub request_started_ms: Option<u64>,
}

/// When the request a new run works on started: `now` for a new request (the person sent one,
/// or the project has no rounds yet), else the request of the last recorded round, which the run
/// carries on (none when that round was saved before requests were kept).
pub fn request_start(root: &Path, new_request: bool, now: u64) -> Option<u64> {
    if new_request {
        return Some(now);
    }
    match read(root).ok().and_then(|all| all.last().cloned()) {
        Some(last) => last.request_started_ms,
        None => Some(now),
    }
}

/// How a round ended.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "how", rename_all = "snake_case")]
pub enum RoundEnd {
    /// It ran to its check.
    Checked,
    /// It stopped with a problem before its check finished.
    Failed { why: String },
    /// The person paused the build part-way.
    Stopped,
}

/// What the builder's turns in a round used, split as the project's usage is.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
pub struct RoundUsage {
    /// Builder turns that finished in the round.
    pub turns: u32,
    pub input_tokens: u64,
    pub output_tokens: u64,
    /// At least one turn didn't report tokens; the counts only include reported usage.
    pub tokens_incomplete: bool,
    /// What the turns reported costing, in US dollars: what API keys were charged plus coding
    /// agents' own estimates at API prices. `None` when no turn reported a price.
    pub cost_usd: Option<f64>,
    /// The part of `cost_usd` charged to an API key; the rest is an estimate.
    pub api_billed_usd: f64,
    /// At least one turn reported no price, so `cost_usd` isn't the whole round's cost.
    pub cost_incomplete: bool,
}

impl RoundUsage {
    /// One builder turn's tokens and reported cost (a price that isn't a sensible number counts as
    /// unreported). `estimate`: the cost is the agent's own guess at API prices.
    pub fn add_turn(&mut self, input: u64, output: u64, tokens_unknown: bool, cost_usd: Option<f64>, estimate: bool) {
        self.turns = self.turns.saturating_add(1);
        self.input_tokens = self.input_tokens.saturating_add(input);
        self.output_tokens = self.output_tokens.saturating_add(output);
        self.tokens_incomplete |= tokens_unknown;
        match cost_usd.filter(|c| c.is_finite() && *c >= 0.0) {
            Some(c) => {
                self.cost_usd = Some(self.cost_usd.unwrap_or(0.0) + c);
                if !estimate {
                    self.api_billed_usd += c;
                }
            }
            None => self.cost_incomplete = true,
        }
    }

    pub fn tokens(&self) -> u64 {
        self.input_tokens.saturating_add(self.output_tokens)
    }
}

/// The app's files a round changed.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
pub struct FileChanges {
    pub added: u32,
    pub modified: u32,
    pub removed: u32,
    /// Lines added and removed in the changed text files whose lines were counted.
    pub lines_added: u64,
    pub lines_removed: u64,
    /// Changed files whose lines weren't counted: binary files, and text files past the limits.
    pub lines_not_counted: u32,
    /// The changed files by name (relative to the app's folder), up to [`MAX_LISTED_PATHS`].
    pub paths: Vec<ChangedFile>,
    /// More files changed than `paths` names; the counts cover all of them.
    pub paths_cut: bool,
    /// The limits the count reached, in plain words.
    pub limits: Vec<String>,
}

impl FileChanges {
    pub fn total(&self) -> u32 {
        self.added.saturating_add(self.modified).saturating_add(self.removed)
    }
}

/// One file a round changed.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ChangedFile {
    pub path: String,
    pub change: FileChange,
    pub kind: FileKind,
    /// `None` when the file's lines weren't counted (`kind` says why).
    pub lines_added: Option<u64>,
    pub lines_removed: Option<u64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum FileChange {
    Added,
    Modified,
    Removed,
}

/// What a changed file was, for counting its lines.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum FileKind {
    /// Text: its lines were counted.
    Text,
    /// Binary: a changed file with no lines.
    Binary,
    /// Too big, past the round's limit on text, or unreadable: compared, lines not counted.
    NotRead,
}

/// The check a round ended with.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct RoundCheck {
    /// The check round in `craft.json`'s `checks`.
    pub round: u32,
    /// Nothing the check looks at changed since an earlier round in which every check worked, so
    /// that round's results stand and nothing was run again.
    pub reused: bool,
    pub results: Vec<CheckLine>,
}

/// One check's result in a round.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct CheckLine {
    /// Its place among all of the build's checks (the feed's card title).
    pub number: u32,
    pub check: String,
    pub passed: bool,
    /// 0..=100, how alike; `None` when it wasn't compared.
    pub similarity: Option<f64>,
}

impl RoundCheck {
    pub fn of(results: &[super::CheckResult], reused: bool) -> Option<RoundCheck> {
        let round = results.first()?.round;
        let results = results.iter().map(|c| CheckLine { number: c.number, check: c.check.clone(), passed: c.passed, similarity: c.similarity }).collect();
        Some(RoundCheck { round, reused, results })
    }
}

/// The builder's list of what it changed, and what checking it against the files found.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ChangeList {
    pub items: Vec<ChangeItem>,
    pub verdict: ListVerdict,
    /// Changed files that no item names (counted only when the verdict is `checked`).
    pub uncovered_files: u32,
    /// The builder wrote more than [`MAX_ITEMS`] items; the rest were left out.
    pub cut: bool,
}

/// One item of the builder's list: its words, untrusted and cleaned, and the files it named.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ChangeItem {
    pub text: String,
    /// Files or folders in the app the builder said the change is in ("." for the whole app).
    pub files: Vec<String>,
    /// Whether any file it names changed in the round: `None` when it names none, or when the
    /// files weren't counted, so it couldn't be checked.
    pub matched: Option<bool>,
}

/// What checking the list against the round's files found.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ListVerdict {
    /// Compared with the files that changed: see each item's `matched` and `uncovered_files`.
    Checked,
    /// It claims changes, but the round changed no files: nothing backs it.
    Unverified,
    /// The round's files weren't counted, so nothing in it could be checked.
    NotChecked,
}

/// The saved file.
#[derive(Debug, Serialize, Deserialize)]
struct Saved {
    version: u32,
    /// The number the next round gets, so a number is never given twice even after old rounds go.
    next_round: u32,
    rounds: Vec<RoundRecord>,
}

/// One process's saves go one at a time; [`ROUNDS_LOCK`] keeps other processes out.
static RECORDING: Mutex<()> = Mutex::new(());

/// The rounds saved in the project at `root`, oldest first. No file means none yet. A file from a
/// newer Craft Anything, or one that can't be read, is an error: it is never shown as no rounds.
pub fn read(root: &Path) -> Result<Vec<RoundRecord>, ToolError> {
    Ok(load(root)?.map(|s| s.rounds).unwrap_or_default())
}

fn load(root: &Path) -> Result<Option<Saved>, ToolError> {
    let path = root.join(ROUNDS_FILE);
    let bytes = match read_file_capped(&path, MAX_ROUNDS_BYTES) {
        Ok(bytes) => bytes,
        Err(e) if e.code == ErrorCode::NotFound => return Ok(None),
        Err(e) => return Err(unreadable(&e.message)),
    };
    let mut doc: Value = serde_json::from_slice(&bytes).map_err(|e| unreadable(&e.to_string()))?;
    let found = doc.get("version").and_then(Value::as_u64).and_then(|v| u32::try_from(v).ok()).ok_or_else(|| unreadable("it has no version"))?;
    if found > ROUNDS_VERSION {
        return Err(ToolError::unsupported(format!("{ROUNDS_FILE} was saved by a newer Craft Anything, so its rounds aren't read or changed here."))
            .with_remediation("Update Craft Anything to see this project's rounds."));
    }
    let version = upgrade(&mut doc, found, FIRST_VERSION, ROUNDS_STEPS).map_err(|e| unreadable(&e))?;
    if let Some(obj) = doc.as_object_mut() {
        obj.insert("version".into(), Value::from(version));
    }
    serde_json::from_value(doc).map(Some).map_err(|e| unreadable(&e.to_string()))
}

fn unreadable(why: &str) -> ToolError {
    ToolError::invalid(format!("{ROUNDS_FILE} couldn't be read ({why}), so this project's rounds aren't known and new ones aren't saved over it."))
        .with_remediation(format!("Move {ROUNDS_FILE} out of the project folder; the next build starts a new record of its rounds."))
}

/// Save `record` as the project's next round and return it with its number. A file from a newer
/// Craft Anything, or one that can't be read, is left as it is and the round isn't saved.
pub fn record(root: &Path, mut record: RoundRecord) -> Result<RoundRecord, ToolError> {
    let _one_at_a_time = RECORDING.lock().unwrap_or_else(PoisonError::into_inner);
    let _held = super::hold_lock(root, ROUNDS_LOCK, || {
        ToolError::new(ErrorCode::TimedOut, "Another writer is saving this project's rounds.").with_remediation("The round wasn't saved.")
    })?;
    let mut saved = load(root)?.unwrap_or(Saved { version: ROUNDS_VERSION, next_round: 1, rounds: Vec::new() });
    let last = saved.rounds.last().map_or(0, |r| r.round);
    record.round = saved.next_round.max(last.saturating_add(1)).max(1);
    saved.next_round = record.round.saturating_add(1);
    saved.version = ROUNDS_VERSION;
    saved.rounds.push(record.clone());
    let over = saved.rounds.len().saturating_sub(MAX_ROUNDS_KEPT);
    saved.rounds.drain(..over);
    let json = serde_json::to_vec_pretty(&saved).map_err(|e| ToolError::internal(e.to_string()))?;
    crate::project::write_atomic(&root.join(ROUNDS_FILE), &json)?;
    Ok(record)
}

/// A round under way: started before the builder's turn, finished after its check (or when it
/// stops). The run holds one at a time.
#[derive(Debug)]
pub struct OpenRound {
    started_ms: u64,
    /// The app before the round, or why it couldn't be looked at.
    before: Result<Snapshot, String>,
    builder_worked: bool,
    usage: RoundUsage,
    /// The builder's lists from this round's turns, merged; `None` until a turn gives one.
    list: Option<ParsedList>,
    /// The next requests from the last turn that proposed any.
    next: Vec<String>,
    /// The AI that ran its builder turns.
    builder: Option<String>,
    /// When the request it works on started ([`request_start`]).
    request_started_ms: Option<u64>,
}

impl OpenRound {
    /// A round in which the builder works: the app is looked at now, to compare with at the end.
    pub fn start(ws: &Workspace, stop: &CancelToken) -> OpenRound {
        let before = Snapshot::take(ws, stop).map_err(|e| e.message);
        OpenRound {
            started_ms: crate::inbox::now_ms(),
            before,
            builder_worked: true,
            usage: RoundUsage::default(),
            list: None,
            next: Vec::new(),
            builder: None,
            request_started_ms: None,
        }
    }

    /// The round's builder turns are run by `name` (an AI's name in Settings → AI).
    pub fn by(mut self, name: &str) -> OpenRound {
        let name = name.trim();
        self.builder = (!name.is_empty()).then(|| name.to_string());
        self
    }

    /// The round works on the request started at `started_ms` ([`request_start`]).
    pub fn for_request(mut self, started_ms: Option<u64>) -> OpenRound {
        self.request_started_ms = started_ms;
        self
    }

    /// A round that only checks a build an earlier run made: its files changed before it began.
    pub fn check_only() -> OpenRound {
        OpenRound {
            started_ms: crate::inbox::now_ms(),
            before: Err("The builder didn't work in this round: it checked a build an earlier run left unchecked.".into()),
            builder_worked: false,
            usage: RoundUsage::default(),
            list: None,
            next: Vec::new(),
            builder: None,
            request_started_ms: None,
        }
    }

    pub fn add_turn(&mut self, input: u64, output: u64, tokens_unknown: bool, cost_usd: Option<f64>, estimate: bool) {
        self.usage.add_turn(input, output, tokens_unknown, cost_usd, estimate);
    }

    /// A builder turn's reply: its change list, when it has one that can be read, joins the
    /// round's, and its proposed next requests, when it has a block of them that can be read,
    /// replace an earlier turn's (the builder's last word stands). A reply without either adds
    /// nothing.
    pub fn add_reply(&mut self, reply: &str) {
        if let Some(next) = parse_next(reply) {
            self.next = next;
        }
        let Some(parsed) = parse_change_list(reply) else { return };
        let list = self.list.get_or_insert_with(ParsedList::default);
        list.cut |= parsed.cut;
        for item in parsed.items {
            if list.items.len() >= MAX_ITEMS {
                list.cut = true;
                break;
            }
            list.items.push(item);
        }
    }

    /// The round as it ended: the app is looked at again and compared, and the builder's list is
    /// checked against what changed. `stop` is honoured by the look; a paused round passes a fresh
    /// one, since the look is bounded and the round's record is what the pause keeps.
    pub fn finish(self, ws: &Workspace, ended: RoundEnd, check: Option<RoundCheck>, stop: &CancelToken) -> RoundRecord {
        let compared = self.before.and_then(|before| Snapshot::take(ws, stop).map(|after| compare(&before, &after)).map_err(|e| e.message));
        let (mut files, files_not_counted) = match compared {
            Ok(files) => (Some(files), None),
            Err(why) => (None, Some(why)),
        };
        let changes = self.list.map(|list| check_list(list, files.as_ref()));
        if let Some(f) = files.as_mut() {
            f.paths_cut = f.paths.len() > MAX_LISTED_PATHS;
            f.paths.truncate(MAX_LISTED_PATHS);
        }
        let ended = match ended {
            RoundEnd::Failed { why } => RoundEnd::Failed { why: clean(&why, MAX_WHY_CHARS) },
            other => other,
        };
        RoundRecord {
            round: 0,
            started_ms: self.started_ms,
            ended_ms: crate::inbox::now_ms().max(self.started_ms),
            ended,
            builder_worked: self.builder_worked,
            usage: self.usage,
            files,
            files_not_counted,
            check,
            changes,
            next: self.next,
            builder: self.builder,
            request_started_ms: self.request_started_ms,
        }
    }
}

/// The app's files at one moment.
#[derive(Debug, Default)]
pub struct Snapshot {
    files: BTreeMap<String, Seen>,
    /// Text kept so far, against [`MAX_TEXT_KEPT`].
    text_kept: u64,
    /// Bytes read so far, against [`MAX_READ`].
    bytes_read: u64,
    /// Files compared by size and time only: over [`MAX_HASHED`], or past [`MAX_READ`].
    over_hashed: u32,
}

/// Files and folders a look has read, and the most it may.
struct Scanned {
    count: usize,
    limit: usize,
}

/// One file as a look over the app found it.
#[derive(Debug)]
struct Seen {
    size: u64,
    modified: Option<SystemTime>,
    /// `None` when its bytes weren't read (too big, or unreadable).
    digest: Option<[u8; 32]>,
    kind: FileKind,
    /// A text file's contents, for counting lines.
    text: Option<String>,
}

impl Snapshot {
    /// Look over the app's files. An app with more than [`MAX_SCANNED`] files and folders, or
    /// nested deeper than the copy of a project goes, isn't counted (an error saying so).
    pub fn take(ws: &Workspace, stop: &CancelToken) -> Result<Snapshot, ToolError> {
        Snapshot::take_within(ws, MAX_SCANNED, stop)
    }

    /// [`Snapshot::take`] with another limit on files and folders, so a test needn't make 20,000.
    fn take_within(ws: &Workspace, limit: usize, stop: &CancelToken) -> Result<Snapshot, ToolError> {
        let root = ws.app_dir();
        let mut snap = Snapshot::default();
        let mut scanned = Scanned { count: 0, limit };
        snap.walk(ws, &root, &root, 0, &mut scanned, stop)?;
        Ok(snap)
    }

    fn walk(&mut self, ws: &Workspace, root: &Path, dir: &Path, depth: usize, scanned: &mut Scanned, stop: &CancelToken) -> Result<(), ToolError> {
        stop.check()?;
        if depth > MAX_DEPTH {
            return Err(ToolError::new(
                ErrorCode::OverLimit,
                format!("The app is nested more than {MAX_DEPTH} folders deep, so the files the round changed weren't counted."),
            ));
        }
        let read = match std::fs::read_dir(dir) {
            Ok(read) => read,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound && depth == 0 => return Ok(()),
            Err(e) => return Err(ToolError::io(dir.display(), e)),
        };
        for entry in read {
            stop.check()?;
            let entry = entry.map_err(|e| ToolError::io(dir.display(), e))?;
            let path = entry.path();
            let Ok(kind) = entry.file_type() else { continue };
            let generated = kind.is_dir() && entry.file_name().to_str().is_some_and(|n| crate::tools::build_tools::SKIP.contains(&n));
            if generated || left_out_of_app(ws, root, dir, &path, kind) {
                continue;
            }
            scanned.count += 1;
            if scanned.count > scanned.limit {
                return Err(ToolError::new(
                    ErrorCode::OverLimit,
                    format!("The app has more than {} files and folders, so the files the round changed weren't counted.", scanned.limit),
                ));
            }
            let Ok(relative) = path.strip_prefix(root) else { continue };
            let relative = relative.to_string_lossy().replace('\\', "/");
            if kind.is_dir() {
                self.walk(ws, root, &path, depth + 1, scanned, stop)?;
            } else if kind.is_symlink() {
                // A link is recorded as where it points, never followed.
                let target = std::fs::read_link(&path).map(|t| t.to_string_lossy().into_owned()).unwrap_or_default();
                let digest: [u8; 32] = Sha256::digest(target.as_bytes()).into();
                self.files.insert(relative, Seen { size: 0, modified: None, digest: Some(digest), kind: FileKind::Binary, text: None });
            } else if kind.is_file() {
                let seen = self.seen(&path, stop)?;
                self.files.insert(relative, seen);
            }
        }
        Ok(())
    }

    /// One file: its size, a digest of its bytes, whether it is text, and a text file's contents
    /// while the round's limit on text allows. A file that can't be read is compared by size and
    /// time.
    fn seen(&mut self, path: &Path, stop: &CancelToken) -> Result<Seen, ToolError> {
        let Ok(meta) = std::fs::symlink_metadata(path) else {
            return Ok(Seen { size: 0, modified: None, digest: None, kind: FileKind::NotRead, text: None });
        };
        let (size, modified) = (meta.len(), meta.modified().ok());
        let not_read = Seen { size, modified, digest: None, kind: FileKind::NotRead, text: None };
        if size > MAX_HASHED || self.bytes_read.saturating_add(size) > MAX_READ {
            self.over_hashed = self.over_hashed.saturating_add(1);
            return Ok(not_read);
        }
        self.bytes_read = self.bytes_read.saturating_add(size);
        if size <= MAX_TEXT_FILE && self.text_kept.saturating_add(size) <= MAX_TEXT_KEPT {
            let Ok(bytes) = read_file_capped(path, MAX_TEXT_FILE) else { return Ok(not_read) };
            let digest: [u8; 32] = Sha256::digest(&bytes).into();
            if is_binary(&bytes) {
                return Ok(Seen { size, modified, digest: Some(digest), kind: FileKind::Binary, text: None });
            }
            self.text_kept = self.text_kept.saturating_add(bytes.len() as u64);
            let text = String::from_utf8_lossy(&bytes).into_owned();
            return Ok(Seen { size, modified, digest: Some(digest), kind: FileKind::Text, text: Some(text) });
        }
        // Too big to keep: its digest is streamed, and its start says whether it is text.
        let Ok(mut file) = std::fs::File::open(path) else { return Ok(not_read) };
        let mut hash = Sha256::new();
        let mut piece = vec![0; 64 * 1024];
        let mut binary = None;
        loop {
            stop.check()?;
            let n = match file.read(&mut piece) {
                Ok(0) => break,
                Ok(n) => n,
                Err(_) => return Ok(not_read),
            };
            let read = piece.get(..n).unwrap_or_default();
            binary.get_or_insert_with(|| is_binary(read));
            hash.update(read);
        }
        let kind = if binary == Some(true) { FileKind::Binary } else { FileKind::NotRead };
        Ok(Seen { size, modified, digest: Some(hash.finalize().into()), kind, text: None })
    }
}

/// A NUL byte near the start says binary, as most tools decide.
fn is_binary(bytes: &[u8]) -> bool {
    bytes.iter().take(SNIFF).any(|b| *b == 0)
}

/// Whether two looks at a file found the same file: the same bytes when both were read, else the
/// same size and modification time.
fn same(a: &Seen, b: &Seen) -> bool {
    match (a.digest, b.digest) {
        (Some(x), Some(y)) => x == y,
        _ => a.size == b.size && a.modified == b.modified,
    }
}

/// Lines whose text appears more often after than before (added), and less often (removed).
fn line_changes(before: &str, after: &str) -> (u64, u64) {
    let mut counts: HashMap<&str, i64> = HashMap::new();
    for line in before.lines() {
        *counts.entry(line).or_default() += 1;
    }
    for line in after.lines() {
        *counts.entry(line).or_default() -= 1;
    }
    counts.values().fold((0, 0), |(added, removed), n| if *n < 0 { (added + n.unsigned_abs(), removed) } else { (added, removed + n.unsigned_abs()) })
}

/// What changed between two looks at the app, every changed file listed (the caller cuts the list).
pub fn compare(before: &Snapshot, after: &Snapshot) -> FileChanges {
    let mut out = FileChanges::default();
    let names: BTreeSet<&String> = before.files.keys().chain(after.files.keys()).collect();
    let mut over_text = 0u32;
    for name in names {
        let (change, kind, lines) = match (before.files.get(name), after.files.get(name)) {
            (None, Some(now)) => (FileChange::Added, now.kind, now.text.as_deref().map(|t| line_changes("", t))),
            (Some(was), None) => (FileChange::Removed, was.kind, was.text.as_deref().map(|t| line_changes(t, ""))),
            (Some(was), Some(now)) if same(was, now) => continue,
            (Some(was), Some(now)) => {
                let kind = if was.kind == FileKind::Binary || now.kind == FileKind::Binary {
                    FileKind::Binary
                } else if was.text.is_some() && now.text.is_some() {
                    FileKind::Text
                } else {
                    FileKind::NotRead
                };
                let lines = match (&was.text, &now.text) {
                    (Some(a), Some(b)) => Some(line_changes(a, b)),
                    _ => None,
                };
                (FileChange::Modified, kind, lines)
            }
            (None, None) => continue,
        };
        match change {
            FileChange::Added => out.added = out.added.saturating_add(1),
            FileChange::Modified => out.modified = out.modified.saturating_add(1),
            FileChange::Removed => out.removed = out.removed.saturating_add(1),
        }
        let kind = if lines.is_some() {
            FileKind::Text
        } else if kind == FileKind::Text {
            FileKind::NotRead
        } else {
            kind
        };
        match lines {
            Some((added, removed)) => {
                out.lines_added = out.lines_added.saturating_add(added);
                out.lines_removed = out.lines_removed.saturating_add(removed);
            }
            None => {
                out.lines_not_counted = out.lines_not_counted.saturating_add(1);
                if kind == FileKind::NotRead {
                    over_text = over_text.saturating_add(1);
                }
            }
        }
        out.paths.push(ChangedFile { path: name.clone(), change, kind, lines_added: lines.map(|l| l.0), lines_removed: lines.map(|l| l.1) });
    }
    if over_text > 0 {
        out.limits.push(format!(
            "Lines weren't counted in {over_text} changed text file(s): over {} MiB, unreadable, or past the {} MiB of text one round reads.",
            MAX_TEXT_FILE / (1024 * 1024),
            MAX_TEXT_KEPT / (1024 * 1024)
        ));
    }
    if before.over_hashed > 0 || after.over_hashed > 0 {
        out.limits.push(format!(
            "Files over {} MiB, or past the {} MiB one round reads, were compared by size and modification time only.",
            MAX_HASHED / (1024 * 1024),
            MAX_READ / (1024 * 1024)
        ));
    }
    out
}

/// The builder's list as read from a reply, before it is checked.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ParsedList {
    pub items: Vec<ChangeItem>,
    /// Items past [`MAX_ITEMS`] were left out.
    pub cut: bool,
}

/// Where the last change list in `reply` is: the byte range from its opening line to the end of
/// its closing line, and the text between them. Only the end of a long reply is searched.
fn section(reply: &str) -> Option<(usize, usize, &str)> {
    section_of(reply, LIST_OPEN, LIST_CLOSE)
}

/// Where the last section opened by the line `open` and closed by the line `close` is in `reply`,
/// as [`section`] finds the change list.
fn section_of<'a>(reply: &'a str, open_line: &str, close_line: &str) -> Option<(usize, usize, &'a str)> {
    let mut from = reply.len().saturating_sub(MAX_REPLY_READ);
    while !reply.is_char_boundary(from) {
        from += 1;
    }
    let tail = reply.get(from..)?;
    let mut lines = Vec::new();
    let mut at = 0;
    for line in tail.split_inclusive('\n') {
        lines.push((from + at, line));
        at += line.len();
    }
    // A line in a code block is what the builder quotes (a TOML `[next]` table), never the list.
    let quoted = fenced(lines.iter().map(|(_, l)| *l));
    let is = |i: usize, l: &str, want: &str| !quoted.get(i).copied().unwrap_or(true) && l.trim().eq_ignore_ascii_case(want);
    let open = lines.iter().enumerate().rposition(|(i, (_, l))| is(i, l, open_line))?;
    let close = lines.iter().enumerate().skip(open + 1).position(|(i, (_, l))| is(i, l, close_line))? + open + 1;
    let (start, open_line) = *lines.get(open)?;
    let (close_at, close_line) = *lines.get(close)?;
    let inner = reply.get(start + open_line.len()..close_at)?;
    Some((start, close_at + close_line.len(), inner))
}

/// Read the builder's change list from the end of its reply. `None` when there is none, when it
/// isn't closed, or when it has text but no item: a list that can't be read is absent, never
/// guessed at. An empty list (the builder changed nothing) is a list with no items. The reply is
/// untrusted: each item is cleaned of control characters, cut to [`MAX_ITEM_CHARS`], and at most
/// [`MAX_ITEMS`] are kept.
pub fn parse_change_list(reply: &str) -> Option<ParsedList> {
    let (_, _, inner) = section(reply)?;
    let mut list = ParsedList::default();
    let mut other_text = false;
    for line in inner.lines() {
        let line = line.trim();
        let Some(item) = ["- ", "* ", "• "].iter().find_map(|b| line.strip_prefix(b)) else {
            other_text |= !line.is_empty() && !line.starts_with("```");
            continue;
        };
        let (words, named) = split_named(item);
        let text = clean(words, MAX_ITEM_CHARS);
        if text.is_empty() {
            continue;
        }
        if list.items.len() >= MAX_ITEMS {
            list.cut = true;
            continue;
        }
        list.items.push(ChangeItem { text, files: named, matched: None });
    }
    if list.items.is_empty() && other_text {
        return None;
    }
    Some(list)
}

/// The reply without its change list and its proposed next requests at its end, for showing the
/// builder's words on their own ([`shown_reply`]).
pub fn without_lists(reply: &str) -> String {
    shown_reply(reply).trim().to_string()
}

/// For each of `lines`, whether it is in a fenced code block (opened and closed by a line starting
/// with ```` ``` ```` or `~~~`), the fence lines included.
fn fenced<'a>(lines: impl Iterator<Item = &'a str>) -> Vec<bool> {
    let mut inside = false;
    lines
        .map(|l| {
            let t = l.trim_start();
            if t.starts_with("```") || t.starts_with("~~~") {
                inside = !inside;
                true
            } else {
                inside
            }
        })
        .collect()
}

/// Whether `line` is a list item or blank: all an asked-for block holds.
fn listed(line: &str) -> bool {
    let t = line.trim();
    t.is_empty() || bullet(t).is_some()
}

/// The closing line of the section `line` opens, if it opens one.
fn opens(line: &str) -> Option<&'static str> {
    SECTIONS.iter().find(|(open, _)| line.trim().eq_ignore_ascii_case(open)).map(|(_, close)| *close)
}

/// How many of `lines` stay once the asked-for blocks at their end are taken off: the change list
/// and the proposed next requests, in either order, each opened and closed by its own lines outside
/// any code block, holding only list items, with nothing after them but blank lines. Anything else
/// (a block with words in it, one followed by more words, a TOML table quoted in a code block) is
/// the builder's text and stays.
fn before_trailing_blocks(lines: &[&str], quoted: &[bool]) -> usize {
    let outside = |i: usize| !quoted.get(i).copied().unwrap_or(true);
    let mut keep = lines.len();
    loop {
        let mut end = keep;
        while end > 0 && lines.get(end - 1).is_some_and(|l| l.trim().is_empty()) {
            end -= 1;
        }
        let Some(last) = end.checked_sub(1) else { break };
        let closing = lines.get(last).map(|l| l.trim()).unwrap_or_default();
        let Some((open, _)) = SECTIONS.iter().find(|(_, close)| closing.eq_ignore_ascii_case(close)) else { break };
        if !outside(last) {
            break;
        }
        let mut start = None;
        for i in (0..last).rev() {
            let line = lines.get(i).copied().unwrap_or_default();
            if !outside(i) {
                break;
            }
            if line.trim().eq_ignore_ascii_case(open) {
                start = Some(i);
                break;
            }
            if !listed(line) {
                break;
            }
        }
        let Some(start) = start else { break };
        keep = start;
    }
    keep
}

/// `lines[..keep]`, joined, without trailing white space; the reply itself when nothing goes.
fn kept<'a>(reply: &'a str, lines: &[&str], keep: usize) -> std::borrow::Cow<'a, str> {
    if keep >= lines.len() {
        return std::borrow::Cow::Borrowed(reply);
    }
    std::borrow::Cow::Owned(lines.get(..keep).unwrap_or_default().concat().trim_end().to_string())
}

/// Read the next requests the builder proposes from the end of its reply. `None` when there is
/// no block of them, when it isn't closed, or when it has text but no item; an empty block is no
/// requests. The reply is untrusted: each item is one line, stripped of markup and control
/// characters, cut to [`MAX_NEXT_CHARS`]; empty items and items that repeat another (in any case)
/// go, and at most [`MAX_NEXT`] are kept.
pub fn parse_next(reply: &str) -> Option<Vec<String>> {
    let (_, _, inner) = section_of(reply, NEXT_OPEN, NEXT_CLOSE)?;
    let mut out: Vec<String> = Vec::new();
    let mut other_text = false;
    for line in inner.lines() {
        let line = line.trim();
        let Some(item) = bullet(line) else {
            other_text |= !line.is_empty() && !line.starts_with("```");
            continue;
        };
        let text = clean(&plain(item), MAX_NEXT_CHARS);
        if text.is_empty() || out.iter().any(|o| same_words(o, &text)) {
            continue;
        }
        out.push(text);
        if out.len() >= MAX_NEXT {
            break;
        }
    }
    if out.is_empty() && other_text {
        return None;
    }
    Some(out)
}

/// A list item's words after its bullet ("- ", "* ", "• ") or number ("1. ", "2) ").
fn bullet(line: &str) -> Option<&str> {
    if let Some(item) = ["- ", "* ", "• "].iter().find_map(|b| line.strip_prefix(b)) {
        return Some(item);
    }
    let digits = line.len() - line.trim_start_matches(|c: char| c.is_ascii_digit()).len();
    let rest = line.get(digits..).filter(|_| (1..=2).contains(&digits))?;
    rest.strip_prefix(". ").or_else(|| rest.strip_prefix(") "))
}

/// Untrusted words with their markup taken out, keeping what it says: a link or picture becomes
/// its words (`[these](url)`, `![these](url)`), a tag (`<b>`) goes, and so do the marks of
/// emphasis, code and quotes (`*`, `` ` ``, `~`, a leading `#` or `>`).
/// Only the start of an item is read ([`MAX_PLAIN_READ`] characters): what's kept is cut far
/// shorter, and a search for a link's end never runs over a long line.
fn plain(raw: &str) -> String {
    let raw = raw.char_indices().nth(MAX_PLAIN_READ).and_then(|(at, _)| raw.get(..at)).unwrap_or(raw);
    let mut out = String::with_capacity(raw.len());
    let mut rest = raw.trim_start_matches(['#', '>', ' ']);
    while let Some(c) = rest.chars().next() {
        let after = rest.get(c.len_utf8()..).unwrap_or_default();
        match c {
            '!' if after.starts_with('[') => rest = after,
            '[' => {
                // A link's words, its address dropped; a bracket that isn't a link stays as words.
                if let Some((words, tail)) = after.split_once(']') {
                    let tail = match tail.strip_prefix('(').and_then(|t| t.split_once(')')) {
                        Some((_, t)) => t,
                        None => tail,
                    };
                    out.push_str(words);
                    rest = tail;
                } else {
                    rest = after;
                }
            }
            '<' => match after.split_once('>') {
                Some((tag, tail)) if tag.chars().next().is_some_and(|f| f.is_ascii_alphabetic() || f == '/' || f == '!') => rest = tail,
                _ => {
                    out.push(c);
                    rest = after;
                }
            },
            '*' | '`' | '~' => rest = after,
            _ => {
                out.push(c);
                rest = after;
            }
        }
    }
    out
}

/// Whether two suggestions say the same, ignoring case, spacing and the "Make this true: " a
/// requirement's request starts with.
fn same_words(a: &str, b: &str) -> bool {
    let fix = GOAL_PREFIX.trim().to_lowercase();
    let key = |s: &str| {
        let lower = s.to_lowercase();
        let t = lower.trim();
        let t = t.strip_prefix(fix.as_str()).unwrap_or(t);
        t.split_whitespace().collect::<Vec<_>>().join(" ").trim_end_matches(['.', '!']).to_string()
    };
    key(a) == key(b)
}

/// The builder's words as a person reads them, and as the feed keeps them: the asked-for change
/// list and proposed next requests at the end of a finished reply taken off
/// ([`before_trailing_blocks`]); their lines are the round's record (`add_reply`). Only a block
/// that is unmistakably the asked-for one goes: closed, outside code blocks, only list items, and
/// last. Everything else the builder wrote stays, a `[next]` line in a quoted TOML file or a line
/// that only mentions `[changes]` among other words included.
pub fn shown_reply(reply: &str) -> std::borrow::Cow<'_, str> {
    let lines: Vec<&str> = reply.split_inclusive('\n').collect();
    let quoted = fenced(lines.iter().copied());
    kept(reply, &lines, before_trailing_blocks(&lines, &quoted))
}

/// [`shown_reply`] for a reply still arriving, for showing only (never saved): also a block still
/// being written at its end, from its opening line on while all after it is list items, and a
/// last line that may become an opening or closing line (`[chan`, `[/ne`), so a block never
/// flashes up and goes. Once the reply is finished, [`shown_reply`] decides what stays.
pub fn shown_streaming(reply: &str) -> std::borrow::Cow<'_, str> {
    let lines: Vec<&str> = reply.split_inclusive('\n').collect();
    let quoted = fenced(lines.iter().copied());
    let outside = |i: usize| !quoted.get(i).copied().unwrap_or(true);
    let mut keep = lines.len();
    // A last line with no end yet that could still become one of the blocks' lines.
    let partial = |l: &str| {
        let t = l.trim();
        !l.ends_with('\n')
            && t.starts_with('[')
            && SECTIONS
                .iter()
                .flat_map(|(open, close)| [*open, *close])
                .any(|w| t.len() < w.len() && w.get(..t.len()).is_some_and(|p| p.eq_ignore_ascii_case(t)))
    };
    if keep > 0 && outside(keep - 1) && lines.get(keep - 1).is_some_and(|l| partial(l)) {
        keep -= 1;
    }
    if let Some(open) = (0..keep).rev().find(|&i| outside(i) && lines.get(i).is_some_and(|l| opens(l).is_some()))
        && lines.get(open + 1..keep).unwrap_or_default().iter().all(|l| listed(l))
    {
        keep = open;
    }
    let keep = before_trailing_blocks(lines.get(..keep).unwrap_or_default(), &quoted);
    kept(reply, &lines, keep)
}

/// Where a suggested next request comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SuggestionSource {
    /// A requirement the last check found unmet.
    UnmetRequirement,
    /// The builder proposed it at the end of its turn: its own words, untrusted.
    Builder,
}

/// A next request the person might make after a build: never sent by itself.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Suggestion {
    /// The request as it would be sent: "Make this true: " and the requirement, with what the
    /// check found instead in brackets ("(now: it's 412 px wide)"); or the builder's words.
    pub text: String,
    pub source: SuggestionSource,
    /// An unmet requirement, what should be true, so an app can word the request in the
    /// person's language.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub requirement: Option<String>,
    /// What the check found instead, when it said.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub finding: Option<String>,
}

/// The request for an unmet requirement: the requirement is the goal, what was found is said
/// after it in brackets, so neither reads as the other.
fn goal_words(requirement: &str, finding: Option<&str>) -> String {
    match finding {
        Some(found) => format!("{GOAL_PREFIX}{requirement} (now: {found})"),
        None => format!("{GOAL_PREFIX}{requirement}"),
    }
}

/// The next requests to suggest after the round `latest`, at most [`MAX_SUGGESTED`], none twice:
/// first one for each requirement the last check found unmet (`checks` is the project's record of
/// them, `craft.json`'s `checks`), then the next requests the builder proposed in that round. With
/// neither there are none; nothing is made up.
pub fn suggested(latest: Option<&RoundRecord>, checks: &[super::CheckResult]) -> Vec<Suggestion> {
    let mut out: Vec<Suggestion> = Vec::new();
    let last = checks.iter().filter(|c| !c.skipped).map(|c| c.round).max();
    let unmet = checks.iter().filter(|c| !c.skipped && Some(c.round) == last).flat_map(|c| &c.claims).filter(|c| !c.passed);
    for claim in unmet {
        let words = clean(&claim.title, MAX_REQUIREMENT_CHARS);
        let found = clean(&claim.detail, MAX_FINDING_CHARS);
        let finding = (!found.is_empty()).then_some(found);
        let text = goal_words(&words, finding.as_deref());
        if !words.is_empty() && !out.iter().any(|s| same_words(&s.text, &text)) {
            out.push(Suggestion { text, source: SuggestionSource::UnmetRequirement, requirement: Some(words), finding });
        }
    }
    for next in latest.map(|r| r.next.as_slice()).unwrap_or_default() {
        // Read from a file, so cleaned again: the file may not be one this build wrote.
        let text = clean(&plain(next), MAX_NEXT_CHARS);
        if !text.is_empty() && !out.iter().any(|s| same_words(&s.text, &text)) {
            out.push(Suggestion { text, source: SuggestionSource::Builder, requirement: None, finding: None });
        }
    }
    out.truncate(MAX_SUGGESTED);
    out
}

/// An item's words and the files it names after `| files:`.
fn split_named(item: &str) -> (&str, Vec<String>) {
    // ASCII lower-casing keeps every byte where it was, so the offset fits the item.
    let Some(at) = item.to_ascii_lowercase().rfind("| files:") else { return (item, Vec::new()) };
    let (words, rest) = (item.get(..at).unwrap_or(item), item.get(at + "| files:".len()..).unwrap_or_default());
    let named = rest.split([',', ';']).filter_map(named_path).take(MAX_NAMED).collect();
    (words, named)
}

/// A file or folder an item names, as a path in the app ("." for the whole app).
fn named_path(raw: &str) -> Option<String> {
    let cleaned = clean(raw, MAX_NAMED_CHARS).replace('\\', "/");
    let mut p = cleaned.trim().trim_matches(|c| matches!(c, '`' | '"' | '\'' | '*')).trim();
    if p.is_empty() {
        return None;
    }
    while let Some(rest) = p.strip_prefix("./") {
        p = rest;
    }
    let p = p.strip_prefix("app/").unwrap_or(p);
    let p = p.trim_end_matches("/**").trim_end_matches("/*").trim_end_matches('/');
    Some(if p.is_empty() || p == "app" || p == "." { ".".to_string() } else { p.to_string() })
}

/// Whether `named` (a file or folder an item names) covers `path`, a changed file.
fn covers(named: &str, path: &str) -> bool {
    let (named, path) = (named.to_lowercase(), path.to_lowercase());
    named == "." || path == named || path.starts_with(&format!("{named}/")) || (!named.contains('/') && path.rsplit('/').next() == Some(named.as_str()))
}

/// Check the builder's list against the files the round changed (`None`: they weren't counted).
pub fn check_list(list: ParsedList, files: Option<&FileChanges>) -> ChangeList {
    let ParsedList { mut items, cut } = list;
    let Some(files) = files else {
        return ChangeList { items, verdict: ListVerdict::NotChecked, uncovered_files: 0, cut };
    };
    if files.paths.is_empty() {
        let verdict = if items.is_empty() { ListVerdict::Checked } else { ListVerdict::Unverified };
        for item in &mut items {
            item.matched = (!item.files.is_empty()).then_some(false);
        }
        return ChangeList { items, verdict, uncovered_files: 0, cut };
    }
    for item in &mut items {
        item.matched = (!item.files.is_empty()).then(|| files.paths.iter().any(|f| item.files.iter().any(|n| covers(n, &f.path))));
    }
    let uncovered = files.paths.iter().filter(|f| !items.iter().flat_map(|i| &i.files).any(|n| covers(n, &f.path))).count();
    ChangeList { items, verdict: ListVerdict::Checked, uncovered_files: u32::try_from(uncovered).unwrap_or(u32::MAX), cut }
}

/// Untrusted words made safe to keep and show: control and direction-changing characters go,
/// runs of white space become one space, and the text is cut to `max` characters.
fn clean(raw: &str, max: usize) -> String {
    let mut out = String::new();
    let (mut count, mut space) = (0, false);
    for c in raw.chars() {
        if matches!(c, '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}' | '\u{FEFF}') {
            continue;
        }
        if c.is_whitespace() || c.is_control() {
            space = true;
            continue;
        }
        // The space before a word counts too, so nothing kept is longer than `max` and its "…".
        let gap = usize::from(space && !out.is_empty());
        if count + gap >= max {
            out.push('…');
            break;
        }
        if gap > 0 {
            out.push(' ');
            count += 1;
        }
        space = false;
        out.push(c);
        count += 1;
    }
    out
}

#[cfg(test)]
#[path = "rounds_tests.rs"]
mod tests;
