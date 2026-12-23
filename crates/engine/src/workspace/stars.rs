//! Starred messages (R2.14): the person's and the builder's messages a person marks in a project's
//! conversation to find again, kept in the project as [`STARS_FILE`] so they outlive the app, and
//! the CLI and an MCP agent see and change the same marks (`project_stars_list`,
//! `project_star_add`, `project_star_remove`).
//!
//! A star names a saved conversation item by its number (`feed::FeedId::number`), which stays the
//! item's for its whole life. They are kept apart from `feed.json`: that file is the conversation
//! a build appends to, while a star is the person's own mark on it, changed while a build runs
//! without touching the build's writes. A star whose item is no longer in the conversation is
//! dropped when the stars are read, without an error, and left out of the next save.
//!
//! These are not pinned builds (`crate::pins`), which keep a copy of a build in the sidebar.

use crate::feed::{self, Feed, FeedItem};
use crate::versioned::{Step, upgrade};
use crate::workspace::Workspace;
use craft_anything_evidence::{ErrorCode, ToolError};
use craft_anything_platform::fs::read_file_capped;
use craft_anything_platform::sync::Mutex;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashSet;
use std::path::Path;
use std::sync::PoisonError;

/// Where a project's stars are kept: in the inbox, which is Craft Anything's own in every project
/// (a project edited in place has the person's files beside `feed.json`).
pub const STARS_FILE: &str = "inbox/stars.json";
/// The lock every change to [`STARS_FILE`] holds from its read to its write.
const STARS_LOCK: &str = "inbox/stars.lock";
/// The current format version. Bumping it means appending a step to [`STEPS`].
pub const STARS_VERSION: u32 = 1;
/// The oldest version this build reads; the file was new at it.
const FIRST_VERSION: u32 = 1;
const STEPS: &[Step<Value>] = &[];
const _: () = assert!(FIRST_VERSION + STEPS.len() as u32 == STARS_VERSION, "one step per stars.json version");
/// The most messages a project keeps starred.
pub const MAX_STARS: usize = 200;
/// A full list is well under this; anything bigger isn't one.
const MAX_FILE_BYTES: u64 = 64 * 1024;

/// One starred message.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Star {
    /// The conversation item's number (its `id` in `project_show`).
    pub id: u64,
    /// When it was starred, in milliseconds since the Unix epoch.
    pub added_ms: u64,
}

/// The saved file.
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Saved {
    version: u32,
    items: Vec<Star>,
}

/// One process's changes go one at a time; [`STARS_LOCK`] keeps other processes out.
static CHANGING: Mutex<()> = Mutex::new(());

/// Whether an item can be starred: what the person or the builder said. Work, checks, questions
/// and notices are found again through their own kinds.
pub fn starrable(item: &FeedItem) -> bool {
    matches!(item, FeedItem::User(_) | FeedItem::Agent { .. })
}

/// The stars as saved, in the order they were added, each item once. No file means none.
pub fn read(root: &Path) -> Result<Vec<Star>, ToolError> {
    Ok(load(root)?.map(|s| s.items).unwrap_or_default())
}

/// The stars whose message is in `feed`, in the conversation's order: one whose item is gone, or
/// was never a message, is dropped.
pub fn kept(stars: &[Star], feed: &Feed) -> Vec<Star> {
    feed.entries().filter(|e| starrable(e.item)).filter_map(|e| e.id.number()).filter_map(|n| stars.iter().find(|s| s.id == n).cloned()).collect()
}

/// The project's starred messages, oldest message first, read against its saved conversation.
pub fn list(ws: &Workspace) -> Result<Vec<Star>, ToolError> {
    let stars = read(&ws.root)?;
    Ok(kept(&stars, &feed::load(ws)))
}

/// The conversation to check a change against, and whether it is the saved file as written (so
/// stars missing from it may be dropped). A missing, unreadable or damaged `feed.json` gives the
/// history rebuilt from the project, whose rows aren't the saved items: nothing is dropped then.
fn conversation(ws: &Workspace) -> (Feed, bool) {
    let present = std::fs::symlink_metadata(ws.root.join(feed::FEED_FILE)).is_ok();
    let loaded = feed::load_for_write(ws);
    let whole = present && loaded.is_saved_whole();
    ((*loaded).clone(), whole)
}

/// Star message `id`. Starring one already starred changes nothing and returns its star. Refused
/// for an item that isn't a saved message of this conversation, and when [`MAX_STARS`] are starred.
pub fn add(ws: &Workspace, id: u64) -> Result<Star, ToolError> {
    let (feed, whole) = conversation(ws);
    let Some(entry) = feed.entries().find(|e| e.id.number() == Some(id)) else {
        return Err(ToolError::new(ErrorCode::NotFound, format!("This project's conversation has no saved item {id}."))
            .with_remediation("Take an id from project_show's conversation; a row not saved yet has a text id and can't be starred."));
    };
    if !starrable(entry.item) {
        return Err(ToolError::invalid(format!("Item {id} isn't a message: only what you or the builder said can be starred."))
            .with_remediation("Checks, problems, questions and work are found through their own kinds."));
    }
    change(&ws.root, whole.then_some(&feed), |saved| {
        if let Some(star) = saved.items.iter().find(|s| s.id == id) {
            return Ok(star.clone());
        }
        if saved.items.len() >= MAX_STARS {
            return Err(ToolError::new(ErrorCode::OverLimit, format!("{MAX_STARS} messages are already starred, the most a project keeps."))
                .with_remediation("Unstar one first."));
        }
        let star = Star { id, added_ms: crate::inbox::now_ms() };
        saved.items.push(star.clone());
        Ok(star)
    })
}

/// Take the star off message `id` and return it; `NotFound` when it has none.
pub fn remove(ws: &Workspace, id: u64) -> Result<Star, ToolError> {
    let (feed, whole) = conversation(ws);
    change(&ws.root, whole.then_some(&feed), |saved| {
        let Some(at) = saved.items.iter().position(|s| s.id == id) else {
            return Err(ToolError::new(ErrorCode::NotFound, format!("Message {id} isn't starred in this project."))
                .with_remediation("List them with project_stars_list."));
        };
        Ok(saved.items.remove(at))
    })
}

/// Read, change and write the stars under the lock, first dropping those whose message is no
/// longer in `feed` (when the saved conversation was read whole). A file that can't be read, or
/// one from a newer Craft Anything, is left as it is and nothing is changed.
fn change<T>(root: &Path, feed: Option<&Feed>, f: impl FnOnce(&mut Saved) -> Result<T, ToolError>) -> Result<T, ToolError> {
    if !root.is_dir() {
        return Err(ToolError::new(ErrorCode::FileError, "The project's folder isn't available, so its stars weren't changed."));
    }
    let _one_at_a_time = CHANGING.lock().unwrap_or_else(PoisonError::into_inner);
    let _held = super::hold_lock(root, STARS_LOCK, || {
        ToolError::new(ErrorCode::TimedOut, "Another window is changing this project's stars.").with_remediation("Try again in a moment. Nothing was changed.")
    })?;
    let mut saved = load(root)?.unwrap_or(Saved { version: STARS_VERSION, items: Vec::new() });
    if let Some(feed) = feed {
        saved.items = kept(&saved.items, feed);
    }
    let out = f(&mut saved)?;
    saved.version = STARS_VERSION;
    let json = serde_json::to_vec_pretty(&saved).map_err(|e| ToolError::internal(e.to_string()))?;
    crate::project::write_atomic(&root.join(STARS_FILE), &json)?;
    Ok(out)
}

fn load(root: &Path) -> Result<Option<Saved>, ToolError> {
    let path = root.join(STARS_FILE);
    let bytes = match read_file_capped(&path, MAX_FILE_BYTES) {
        Ok(bytes) => bytes,
        // Only an absent path is no stars: a dangling link isn't replaced by a new file.
        Err(e) if e.code == ErrorCode::NotFound && std::fs::symlink_metadata(&path).is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound) => {
            return Ok(None);
        }
        Err(e) => return Err(unreadable(&e.message)),
    };
    let mut doc: Value = serde_json::from_slice(&bytes).map_err(|e| unreadable(&e.to_string()))?;
    let found = doc.get("version").and_then(Value::as_u64).and_then(|v| u32::try_from(v).ok()).ok_or_else(|| unreadable("it has no version"))?;
    if found > STARS_VERSION {
        return Err(ToolError::unsupported(format!("{STARS_FILE} was saved by a newer Craft Anything, so its stars aren't read or changed here."))
            .with_remediation("Update Craft Anything to see and change them."));
    }
    let version = upgrade(&mut doc, found, FIRST_VERSION, STEPS).map_err(|e| unreadable(&e))?;
    if let Some(obj) = doc.as_object_mut() {
        obj.insert("version".into(), Value::from(version));
    }
    let mut saved: Saved = serde_json::from_value(doc).map_err(|e| unreadable(&e.to_string()))?;
    if saved.items.len() > MAX_STARS {
        return Err(unreadable(&format!("it holds more than {MAX_STARS} stars")));
    }
    let mut seen = HashSet::new();
    saved.items.retain(|s| seen.insert(s.id));
    Ok(Some(saved))
}

fn unreadable(why: &str) -> ToolError {
    ToolError::invalid(format!("{STARS_FILE} couldn't be read ({why}), so this project's stars aren't known and nothing is saved over them."))
        .with_remediation(format!("Keep a copy of {STARS_FILE} and move it out of the project folder; the stars start again empty."))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::feed::UserItem;
    use crate::workspace::TargetRef;

    /// A project whose saved conversation is a request, the builder's words, a step and its
    /// answer: items 1 to 4.
    fn project() -> (tempfile::TempDir, Workspace) {
        let dir = tempfile::tempdir().unwrap();
        let ws = Workspace::create(dir.path(), "Stars", "A notes app", TargetRef::None).unwrap();
        save(
            &ws,
            vec![
                FeedItem::User(UserItem::Text("Make a notes app".into())),
                FeedItem::Agent { text: "Starting with the list.".into(), streaming: false },
                FeedItem::Step { step: crate::workspace::Step::Build, text: "Building".into() },
                FeedItem::Agent { text: "Done: notes save as you type.".into(), streaming: false },
            ],
        );
        (dir, ws)
    }

    fn save(ws: &Workspace, items: Vec<FeedItem>) {
        let mut feed = feed::load_for_write(ws);
        feed.clear();
        feed.extend(items);
        feed::save(&ws.root, &mut feed).unwrap();
    }

    fn ids(stars: &[Star]) -> Vec<u64> {
        stars.iter().map(|s| s.id).collect()
    }

    /// Only the saved feed's own numbers, so the test follows whatever numbers a save gives.
    fn numbers(ws: &Workspace) -> Vec<u64> {
        feed::load(ws).entries().filter_map(|e| e.id.number()).collect()
    }

    #[test]
    fn stars_round_trip_in_the_conversations_order_and_come_off_again() {
        let (_d, ws) = project();
        let n = numbers(&ws);
        assert!(list(&ws).unwrap().is_empty(), "no file is no stars");
        let later = add(&ws, n[3]).unwrap();
        let first = add(&ws, n[0]).unwrap();
        assert_eq!(add(&ws, n[3]).unwrap(), later, "starring twice keeps the one star");
        assert_eq!(ids(&list(&ws).unwrap()), [n[0], n[3]], "listed in the conversation's order, not the order starred");
        assert_eq!(remove(&ws, n[0]).unwrap(), first);
        assert_eq!(ids(&list(&ws).unwrap()), [n[3]]);
        assert_eq!(remove(&ws, n[0]).unwrap_err().code, ErrorCode::NotFound, "gone is gone");
    }

    #[test]
    fn only_a_saved_message_can_be_starred() {
        let (_d, ws) = project();
        let n = numbers(&ws);
        assert_eq!(add(&ws, n[2]).unwrap_err().code, ErrorCode::BadInput, "a step isn't a message");
        assert_eq!(add(&ws, n[3] + 100).unwrap_err().code, ErrorCode::NotFound, "no such item");
        assert!(read(&ws.root).unwrap().is_empty(), "a refused star wrote nothing");
    }

    #[test]
    fn a_star_whose_message_is_gone_is_dropped_on_read_and_left_out_of_the_next_save() {
        let (_d, ws) = project();
        let n = numbers(&ws);
        add(&ws, n[1]).unwrap();
        add(&ws, n[3]).unwrap();
        // The builder's first words leave the conversation; the rest keep their numbers.
        let mut feed = feed::load_for_write(&ws);
        feed.remove(1);
        feed::save(&ws.root, &mut feed).unwrap();
        assert_eq!(ids(&list(&ws).unwrap()), [n[3]], "dropped without an error");
        assert_eq!(read(&ws.root).unwrap().len(), 2, "reading changes nothing on disk");
        add(&ws, n[0]).unwrap();
        let mut saved = ids(&read(&ws.root).unwrap());
        saved.sort_unstable();
        assert_eq!(saved, [n[0], n[3]], "the next save leaves it out");
    }

    #[test]
    fn a_damaged_conversation_drops_no_star() {
        let (_d, ws) = project();
        let n = numbers(&ws);
        add(&ws, n[0]).unwrap();
        add(&ws, n[3]).unwrap();
        std::fs::write(ws.root.join(feed::FEED_FILE), "{damaged").unwrap();
        assert!(list(&ws).unwrap().is_empty(), "nothing in the rebuilt history is starred");
        assert_eq!(remove(&ws, n[0]).unwrap().id, n[0], "a star can still come off");
        assert_eq!(ids(&read(&ws.root).unwrap()), [n[3]], "the other one is kept for when the conversation reads again");
    }

    #[test]
    fn the_number_of_stars_is_limited() {
        let (_d, ws) = project();
        let items: Vec<FeedItem> = (0..=MAX_STARS).map(|i| FeedItem::User(UserItem::Text(format!("Message {i}")))).collect();
        save(&ws, items);
        let n = numbers(&ws);
        for id in &n[..MAX_STARS] {
            add(&ws, *id).unwrap();
        }
        assert_eq!(add(&ws, n[MAX_STARS]).unwrap_err().code, ErrorCode::OverLimit);
        assert_eq!(read(&ws.root).unwrap().len(), MAX_STARS, "a refused star changes nothing");
        assert!(add(&ws, n[0]).is_ok(), "one already starred is still answered");
    }

    #[test]
    fn damaged_or_newer_files_are_refused_and_left_as_they_are() {
        let (_d, ws) = project();
        let n = numbers(&ws);
        let path = ws.root.join(STARS_FILE);
        let too_many = format!(
            r#"{{"version":1,"items":[{}]}}"#,
            (1..=MAX_STARS as u64 + 1).map(|i| format!(r#"{{"id":{i},"added_ms":0}}"#)).collect::<Vec<_>>().join(",")
        );
        for bytes in [
            "{unfinished",
            r#"{"items":[]}"#,
            r#"{"version":0,"items":[]}"#,
            r#"{"version":2,"items":[],"future":true}"#,
            r#"{"version":1,"items":[],"unexpected":true}"#,
            r#"{"version":1,"items":[{"id":"one","added_ms":0}]}"#,
            too_many.as_str(),
        ] {
            std::fs::write(&path, bytes).unwrap();
            assert!(list(&ws).is_err(), "{bytes}");
            assert!(add(&ws, n[0]).is_err(), "{bytes}");
            assert!(remove(&ws, n[0]).is_err(), "{bytes}");
            assert_eq!(std::fs::read_to_string(&path).unwrap(), bytes, "the file is kept as it was");
        }
        std::fs::write(&path, r#"{"version":2,"items":[]}"#).unwrap();
        assert_eq!(list(&ws).unwrap_err().code, ErrorCode::NotSupported, "a newer file says to update");
    }
}
