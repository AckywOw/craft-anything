//! Follow-ups (R2.14): the next requests a person lines up for a project while a build runs, kept
//! in the project as [`FOLLOW_UPS_FILE`] so they outlive the app and the CLI and an MCP agent see
//! and change the same list (`project_follow_ups_list`, `project_follow_up_add`,
//! `project_follow_up_remove`).
//!
//! A follow-up is not a note for the running build: that one joins the build at its next step. A
//! follow-up is the request after it, run as if the person had sent it once the build is done, one
//! at a time, in the order they were added. Whether the first one starts when a build ends is
//! decided by [`next`], from how the build ended and whether anything waits on the person; it never
//! starts on its own after the app opens again. Starting takes the first one off the list under the
//! lock ([`remove`]), so two windows or two processes can't both start it, and a start that didn't
//! happen puts it back in front ([`put_back`]).
//!
//! Text only: a request with pictures or videos attached can't be lined up yet.

use crate::versioned::{Step, upgrade};
use craft_anything_evidence::{ErrorCode, ToolError};
use craft_anything_platform::fs::read_file_capped;
use craft_anything_platform::sync::Mutex;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::Path;
use std::sync::PoisonError;

/// Where a project's follow-ups are kept.
pub const FOLLOW_UPS_FILE: &str = "inbox/follow-ups.json";
/// The lock every change to [`FOLLOW_UPS_FILE`] holds from its read to its write.
const FOLLOW_UPS_LOCK: &str = "inbox/follow-ups.lock";
/// The current format version. Bumping it means appending a step to [`STEPS`].
pub const FOLLOW_UPS_VERSION: u32 = 1;
/// The oldest version this build reads; the file was new at it.
const FIRST_VERSION: u32 = 1;
const STEPS: &[Step<Value>] = &[];
const _: () = assert!(FIRST_VERSION + STEPS.len() as u32 == FOLLOW_UPS_VERSION, "one step per follow-ups.json version");
/// The most follow-ups a project keeps waiting.
pub const MAX_FOLLOW_UPS: usize = 10;
/// The most characters one follow-up may have. The prompt box has no limit of its own; this is
/// well past any request typed there.
pub const MAX_FOLLOW_UP_CHARS: usize = 20_000;
/// A full list is well under this, however its words are escaped; anything bigger isn't one.
const MAX_FILE_BYTES: u64 = 4 * 1024 * 1024;

/// One request waiting to run after the build.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FollowUp {
    /// Its number in this project, never given twice.
    pub id: u32,
    /// The person's words, as they will be sent.
    pub text: String,
    /// When it was added, in milliseconds since the Unix epoch.
    pub added_ms: u64,
}

/// The saved file.
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Saved {
    version: u32,
    /// The number the next follow-up gets.
    next_id: u32,
    items: Vec<FollowUp>,
}

impl Saved {
    fn empty() -> Saved {
        Saved { version: FOLLOW_UPS_VERSION, next_id: 1, items: Vec::new() }
    }
}

/// One process's changes go one at a time; [`FOLLOW_UPS_LOCK`] keeps other processes out.
static CHANGING: Mutex<()> = Mutex::new(());

/// The project's follow-ups, the next to run first. No file means none.
pub fn list(root: &Path) -> Result<Vec<FollowUp>, ToolError> {
    Ok(load(root)?.map(|s| s.items).unwrap_or_default())
}

/// Line up `text` after what is waiting. Refused when it is empty, longer than
/// [`MAX_FOLLOW_UP_CHARS`] or when [`MAX_FOLLOW_UPS`] already wait.
pub fn add(root: &Path, text: &str) -> Result<FollowUp, ToolError> {
    let text = text.trim();
    if text.is_empty() {
        return Err(ToolError::invalid("There are no words to line up.").with_remediation("Type the request first."));
    }
    let chars = text.chars().count();
    if chars > MAX_FOLLOW_UP_CHARS {
        return Err(ToolError::new(
            ErrorCode::OverLimit,
            format!("This request is {chars} characters long; one that waits can be at most {MAX_FOLLOW_UP_CHARS}."),
        )
        .with_remediation("Shorten it, or send it once the build has finished."));
    }
    change(root, |saved| {
        if saved.items.len() >= MAX_FOLLOW_UPS {
            return Err(ToolError::new(ErrorCode::OverLimit, format!("{MAX_FOLLOW_UPS} requests are already waiting, the most a project keeps."))
                .with_remediation("Remove one, or wait for one to run."));
        }
        let item = FollowUp { id: fresh_id(saved), text: text.to_string(), added_ms: crate::inbox::now_ms() };
        saved.items.push(item.clone());
        Ok(item)
    })
}

/// Take follow-up `id` off the list and return it. Only one caller gets it, so this is also how a
/// window or process claims the next one to start it: another that tries after gets `NotFound`.
pub fn remove(root: &Path, id: u32) -> Result<FollowUp, ToolError> {
    change(root, |saved| {
        let Some(at) = saved.items.iter().position(|f| f.id == id) else {
            return Err(ToolError::new(ErrorCode::NotFound, format!("No request {id} is waiting in this project."))
                .with_remediation("List them with project_follow_ups_list; it may have started or been removed already."));
        };
        Ok(saved.items.remove(at))
    })
}

/// Put a claimed follow-up back in front, after its start didn't happen. Nothing changes when it
/// is already there. It may make one more than [`MAX_FOLLOW_UPS`] wait, if one was added meanwhile:
/// a request that was waiting is never lost to make room.
pub fn put_back(root: &Path, item: FollowUp) -> Result<(), ToolError> {
    change(root, |saved| {
        if !saved.items.iter().any(|f| f.id == item.id) {
            saved.next_id = saved.next_id.max(item.id.saturating_add(1));
            saved.items.insert(0, item);
        }
        Ok(())
    })
}

fn fresh_id(saved: &mut Saved) -> u32 {
    let last = saved.items.iter().map(|f| f.id).max().unwrap_or(0);
    let id = saved.next_id.max(last.saturating_add(1)).max(1);
    saved.next_id = id.saturating_add(1);
    id
}

/// Read, change and write the list under the lock. A file that can't be read, or one from a newer
/// Craft Anything, is left as it is and nothing is changed.
fn change<T>(root: &Path, f: impl FnOnce(&mut Saved) -> Result<T, ToolError>) -> Result<T, ToolError> {
    let _one_at_a_time = CHANGING.lock().unwrap_or_else(PoisonError::into_inner);
    let _held = super::hold_lock(root, FOLLOW_UPS_LOCK, || {
        ToolError::new(ErrorCode::TimedOut, "Another window is changing this project's waiting requests.")
            .with_remediation("Try again in a moment. Nothing was changed.")
    })?;
    let mut saved = load(root)?.unwrap_or_else(Saved::empty);
    let out = f(&mut saved)?;
    saved.version = FOLLOW_UPS_VERSION;
    let json = serde_json::to_vec_pretty(&saved).map_err(|e| ToolError::internal(e.to_string()))?;
    if json.len() as u64 > MAX_FILE_BYTES {
        return Err(ToolError::new(ErrorCode::OverLimit, "The waiting requests are too large to keep.").with_remediation("Remove one, or shorten it."));
    }
    crate::project::write_atomic(&root.join(FOLLOW_UPS_FILE), &json)?;
    Ok(out)
}

fn load(root: &Path) -> Result<Option<Saved>, ToolError> {
    let path = root.join(FOLLOW_UPS_FILE);
    let bytes = match read_file_capped(&path, MAX_FILE_BYTES) {
        Ok(bytes) => bytes,
        // Only an absent path is no list: a dangling link isn't replaced by a new file.
        Err(e) if e.code == ErrorCode::NotFound && std::fs::symlink_metadata(&path).is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound) => {
            return Ok(None);
        }
        Err(e) => return Err(unreadable(&e.message)),
    };
    let mut doc: Value = serde_json::from_slice(&bytes).map_err(|e| unreadable(&e.to_string()))?;
    let found = doc.get("version").and_then(Value::as_u64).and_then(|v| u32::try_from(v).ok()).ok_or_else(|| unreadable("it has no version"))?;
    if found > FOLLOW_UPS_VERSION {
        return Err(ToolError::unsupported(format!(
            "{FOLLOW_UPS_FILE} was saved by a newer Craft Anything, so its waiting requests aren't read or changed here."
        ))
        .with_remediation("Update Craft Anything to see and change them."));
    }
    let version = upgrade(&mut doc, found, FIRST_VERSION, STEPS).map_err(|e| unreadable(&e))?;
    if let Some(obj) = doc.as_object_mut() {
        obj.insert("version".into(), Value::from(version));
    }
    let saved: Saved = serde_json::from_value(doc).map_err(|e| unreadable(&e.to_string()))?;
    if saved.items.iter().any(|f| f.text.trim().is_empty() || f.text.chars().count() > MAX_FOLLOW_UP_CHARS) {
        return Err(unreadable("a request in it is empty or too long"));
    }
    Ok(Some(saved))
}

fn unreadable(why: &str) -> ToolError {
    ToolError::invalid(format!("{FOLLOW_UPS_FILE} couldn't be read ({why}), so this project's waiting requests aren't known and nothing is saved over them."))
        .with_remediation(format!("Keep a copy of {FOLLOW_UPS_FILE} and move it out of the project folder; a new list starts empty."))
}

/// How the build an app watched ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BuildEnd {
    /// It finished, and the build is ready.
    Ready,
    /// It stopped with a problem or at one of its limits.
    Stopped,
    /// The person paused it.
    Paused,
}

/// Why the next follow-up waits for the person instead of starting.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hold {
    /// No build ended while this app watched: it was opened since (it never starts spending on its
    /// own then), or the build ran somewhere else.
    NotSinceOpened,
    /// The build stopped with a problem or at a limit.
    Stopped,
    /// The build was paused.
    Paused,
    /// A question or an approval waits on the person.
    NeedsPerson,
}

/// What to do with the follow-ups when a build ends.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Next {
    /// None wait.
    Nothing,
    /// Start the first one now, as the person's next request.
    Start,
    /// Keep them, and say why.
    Hold(Hold),
}

/// Whether the next follow-up starts. `end` is how the build this app watched ended, `None` when it
/// saw none end since it opened; `needs_person` is whether a question or an approval waits;
/// `queue_empty` whether any follow-up waits.
pub fn next(end: Option<BuildEnd>, needs_person: bool, queue_empty: bool) -> Next {
    if queue_empty {
        return Next::Nothing;
    }
    match end {
        None => Next::Hold(Hold::NotSinceOpened),
        Some(BuildEnd::Paused) => Next::Hold(Hold::Paused),
        Some(BuildEnd::Stopped) => Next::Hold(Hold::Stopped),
        Some(BuildEnd::Ready) if needs_person => Next::Hold(Hold::NeedsPerson),
        Some(BuildEnd::Ready) => Next::Start,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workspace::{TargetRef, Workspace};

    fn project() -> (tempfile::TempDir, Workspace) {
        let dir = tempfile::tempdir().unwrap();
        let ws = Workspace::create(dir.path(), "Follow", "A notes app", TargetRef::None).unwrap();
        (dir, ws)
    }

    #[test]
    fn added_requests_are_listed_in_order_and_removed_by_id() {
        let (_d, ws) = project();
        assert!(list(&ws.root).unwrap().is_empty(), "no file is no follow-ups");
        let a = add(&ws.root, "  Add a dark theme \n").unwrap();
        let b = add(&ws.root, "Then a search box").unwrap();
        assert_eq!(a.text, "Add a dark theme", "kept as sent: trimmed like a sent message");
        assert_ne!(a.id, b.id);
        assert_eq!(list(&ws.root).unwrap(), [a.clone(), b.clone()], "the first added runs first");
        assert_eq!(remove(&ws.root, a.id).unwrap(), a);
        assert_eq!(list(&ws.root).unwrap(), std::slice::from_ref(&b));
        assert_eq!(remove(&ws.root, a.id).unwrap_err().code, ErrorCode::NotFound, "gone is gone");
        let c = add(&ws.root, "And a footer").unwrap();
        assert!(c.id > a.id && c.id > b.id, "a number is never given twice, even after removal");
    }

    #[test]
    fn the_count_and_length_are_limited() {
        let (_d, ws) = project();
        assert!(add(&ws.root, "   ").is_err(), "nothing to line up");
        let long = "x".repeat(MAX_FOLLOW_UP_CHARS + 1);
        assert_eq!(add(&ws.root, &long).unwrap_err().code, ErrorCode::OverLimit);
        assert!(add(&ws.root, &"é".repeat(MAX_FOLLOW_UP_CHARS)).is_ok(), "the limit counts characters, not bytes");
        for i in 1..MAX_FOLLOW_UPS {
            add(&ws.root, &format!("Request {i}")).unwrap();
        }
        let before = list(&ws.root).unwrap();
        assert_eq!(add(&ws.root, "One too many").unwrap_err().code, ErrorCode::OverLimit);
        assert_eq!(list(&ws.root).unwrap(), before, "a refused add changes nothing");
    }

    #[test]
    fn damaged_or_newer_files_are_refused_and_left_as_they_are() {
        let (_d, ws) = project();
        std::fs::create_dir_all(ws.inbox_dir()).unwrap();
        let path = ws.root.join(FOLLOW_UPS_FILE);
        for bytes in [
            "{unfinished",
            r#"{"next_id":1,"items":[]}"#,
            r#"{"version":0,"next_id":1,"items":[]}"#,
            r#"{"version":2,"next_id":1,"items":[],"future":true}"#,
            r#"{"version":1,"next_id":1,"items":[],"unexpected":true}"#,
            r#"{"version":1,"next_id":2,"items":[{"id":1,"text":"  ","added_ms":0}]}"#,
        ] {
            std::fs::write(&path, bytes).unwrap();
            assert!(list(&ws.root).is_err(), "{bytes}");
            assert!(add(&ws.root, "New words").is_err(), "{bytes}");
            assert!(remove(&ws.root, 1).is_err(), "{bytes}");
            assert!(put_back(&ws.root, FollowUp { id: 1, text: "Back".into(), added_ms: 0 }).is_err(), "{bytes}");
            assert_eq!(std::fs::read_to_string(&path).unwrap(), bytes, "the file is kept as it was");
        }
        std::fs::write(&path, r#"{"version":2,"next_id":1,"items":[]}"#).unwrap();
        assert_eq!(list(&ws.root).unwrap_err().code, ErrorCode::NotSupported, "a newer file says to update");
    }

    #[test]
    fn only_one_claimer_gets_the_first_request() {
        let (_d, ws) = project();
        let first = add(&ws.root, "Add a dark theme").unwrap();
        let second = add(&ws.root, "Then a search box").unwrap();
        let root = ws.root.clone();
        let claims: Vec<Result<FollowUp, ToolError>> = std::thread::scope(|s| {
            let handles: Vec<_> = (0..8).map(|_| s.spawn(|| remove(&root, first.id))).collect();
            handles.into_iter().map(|h| h.join().unwrap()).collect()
        });
        let won: Vec<&FollowUp> = claims.iter().flatten().collect();
        assert_eq!(won, [&first], "exactly one claimer gets it");
        assert!(claims.iter().filter_map(|c| c.as_ref().err()).all(|e| e.code == ErrorCode::NotFound), "the others are told it's gone");
        assert_eq!(list(&ws.root).unwrap(), std::slice::from_ref(&second), "it left the list once");
        assert_eq!(remove(&ws.root, first.id).unwrap_err().code, ErrorCode::NotFound, "seen a second time, it isn't claimed again");
        assert_eq!(list(&ws.root).unwrap(), [second]);
    }

    #[test]
    fn a_start_that_did_not_happen_puts_the_request_back_in_front() {
        let (_d, ws) = project();
        let first = add(&ws.root, "Add a dark theme").unwrap();
        let second = add(&ws.root, "Then a search box").unwrap();
        let claimed = remove(&ws.root, first.id).unwrap();
        put_back(&ws.root, claimed.clone()).unwrap();
        put_back(&ws.root, claimed).unwrap();
        assert_eq!(list(&ws.root).unwrap(), [first.clone(), second], "back in front, once");
        let third = add(&ws.root, "And a footer").unwrap();
        assert!(third.id > first.id, "its number isn't given again");
    }

    #[test]
    fn the_next_request_starts_only_after_a_ready_build_with_nothing_waiting() {
        use BuildEnd::*;
        let ends = [None, Some(Ready), Some(Stopped), Some(Paused)];
        for end in ends {
            for needs_person in [false, true] {
                assert_eq!(next(end, needs_person, true), Next::Nothing, "nothing waits: {end:?} {needs_person}");
                let want = match (end, needs_person) {
                    (None, _) => Next::Hold(Hold::NotSinceOpened),
                    (Some(Paused), _) => Next::Hold(Hold::Paused),
                    (Some(Stopped), _) => Next::Hold(Hold::Stopped),
                    (Some(Ready), true) => Next::Hold(Hold::NeedsPerson),
                    (Some(Ready), false) => Next::Start,
                };
                assert_eq!(next(end, needs_person, false), want, "{end:?} {needs_person}");
            }
        }
    }
}
