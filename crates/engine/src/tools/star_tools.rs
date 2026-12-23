//! A project's starred messages as tools (R2.14): listed, starred and unstarred, so the app, the
//! CLI and an MCP agent change the same marks (`workspace::stars`).

use crate::feed::{self, FeedItem};
use crate::tool::{Ctx, Effects, Requires, ToolOutput, ToolSpec, Toolset, parse_params, schema_of};
use crate::workspace::Workspace;
use crate::workspace::stars::{self, MAX_STARS};
use craft_anything_evidence::{ErrorCode, ToolError};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

pub const LIST_TOOL: &str = "project_stars_list";
pub const ADD_TOOL: &str = "project_star_add";
pub const REMOVE_TOOL: &str = "project_star_remove";

/// How much of a message's first line a listed star carries.
const FIRST_LINE_CHARS: usize = 200;

pub fn specs() -> Vec<ToolSpec> {
    vec![
        ToolSpec {
            id: LIST_TOOL,
            title: "List a project's starred messages",
            summary: "The messages starred in the project's conversation, oldest first: each one's `id` (the conversation item's, as project_show gives it), when it was starred (`added_ms`), when the message was made (`at_ms`, null when unknown), who said it (`from`: `person` or `builder`) and its first line. A star whose message is no longer in the conversation isn't listed. `max` is the most a project keeps. Stars aren't pinned builds (project_pins_list).",
            beginner: "Shows the messages starred in this project.",
            toolset: Toolset::Projects,
            effects: Effects::READ_ONLY,
            requires: Requires::Nothing,
            input_schema: schema_of::<ListParams>,
            run: project_stars_list,
        },
        ToolSpec {
            id: ADD_TOOL,
            title: "Star a message",
            summary: "Star one message in the project's conversation by its `id` (a saved item's number from project_show), to find it again: only what the person or the builder said, at most 200 per project. Starring one already starred changes nothing.",
            beginner: "Stars a message in this project's conversation.",
            toolset: Toolset::Projects,
            effects: Effects::WRITES_FILESYSTEM,
            requires: Requires::Nothing,
            input_schema: schema_of::<StarParams>,
            run: project_star_add,
        },
        ToolSpec {
            id: REMOVE_TOOL,
            title: "Unstar a message",
            summary: "Take the star off one message in the project's conversation by its `id`; says so when it has none. The message itself is unchanged.",
            beginner: "Takes the star off a message.",
            toolset: Toolset::Projects,
            effects: Effects::WRITES_FILESYSTEM,
            requires: Requires::Nothing,
            input_schema: schema_of::<StarParams>,
            run: project_star_remove,
        },
    ]
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ListParams {
    /// The project's folder.
    pub project: PathBuf,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct StarParams {
    /// The project's folder.
    pub project: PathBuf,
    /// The message's id: a saved conversation item's number (from project_show).
    pub id: u64,
}

fn open(project: &Path) -> Result<Workspace, ToolError> {
    Workspace::open(project).map_err(|e| {
        ToolError::new(ErrorCode::NotFound, format!("{} isn't a project folder: {}", project.display(), e.message))
            .with_remediation("Pass a folder from project_list (it holds craft.json).")
    })
}

fn project_stars_list(_ctx: &mut Ctx<'_>, params: Value) -> Result<ToolOutput, ToolError> {
    let p: ListParams = parse_params(params)?;
    let ws = open(&p.project)?;
    let saved = stars::read(&ws.root)?;
    let feed = feed::load(&ws);
    let listed: Vec<Value> = stars::kept(&saved, &feed)
        .into_iter()
        .filter_map(|star| {
            let entry = feed.entries().find(|e| e.id.number() == Some(star.id))?;
            let (from, text) = match entry.item {
                FeedItem::User(u) => ("person", u.text().to_string()),
                FeedItem::Agent { text, .. } => ("builder", crate::workspace::rounds::shown_reply(text).into_owned()),
                _ => return None,
            };
            let first: String = text.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or_default().chars().take(FIRST_LINE_CHARS).collect();
            Some(json!({"id": star.id, "added_ms": star.added_ms, "at_ms": entry.at_ms, "from": from, "first_line": first}))
        })
        .collect();
    Ok(ToolOutput::Value(json!({"project": ws.root, "count": listed.len(), "max": MAX_STARS, "stars": listed})))
}

fn project_star_add(_ctx: &mut Ctx<'_>, params: Value) -> Result<ToolOutput, ToolError> {
    let p: StarParams = parse_params(params)?;
    let ws = open(&p.project)?;
    let star = stars::add(&ws, p.id)?;
    let count = stars::list(&ws).map(|l| l.len()).ok();
    Ok(ToolOutput::Value(json!({"project": ws.root, "star": star, "count": count})))
}

fn project_star_remove(_ctx: &mut Ctx<'_>, params: Value) -> Result<ToolOutput, ToolError> {
    let p: StarParams = parse_params(params)?;
    let ws = open(&p.project)?;
    let star = stars::remove(&ws, p.id)?;
    let count = stars::list(&ws).map(|l| l.len()).ok();
    Ok(ToolOutput::Value(json!({"project": ws.root, "removed": star, "count": count})))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::feed::UserItem;
    use crate::workspace::TargetRef;
    use crate::{CallOptions, Caller, Engine};

    fn call(e: &Engine, tool: &str, params: Value) -> Result<Value, ToolError> {
        e.call(tool, params, CallOptions::new(Caller::Cli)).map(|o| o.to_json()["result"].clone())
    }

    /// The tools change the stars the app reads, and say what the functions say. They touch only
    /// the project's own records, never a target, so Clean room runs them as it runs the other
    /// project tools.
    #[test]
    fn the_tools_star_list_and_unstar_the_projects_messages_in_clean_room() {
        let d = tempfile::tempdir().unwrap();
        let ws = Workspace::create(d.path(), "Notes", "A notes app", TargetRef::None).unwrap();
        let mut feed = feed::load_for_write(&ws);
        feed.clear();
        feed.extend([
            FeedItem::User(UserItem::Text("Make a notes app\nwith tags".into())),
            FeedItem::Agent { text: "Done: notes save as you type.".into(), streaming: false },
        ]);
        feed::save(&ws.root, &mut feed).unwrap();
        let n: Vec<u64> = feed::load(&ws).entries().filter_map(|e| e.id.number()).collect();
        let mut session = crate::testing::session();
        session.settings.deep_mode = false;
        assert!(session.clean_room());
        let e = Engine::new(session);
        let added = call(&e, ADD_TOOL, json!({"project": ws.root, "id": n[1]})).unwrap();
        assert_eq!(added["star"]["id"], n[1]);
        assert_eq!(stars::list(&ws).unwrap().len(), 1, "the tool wrote the engine's stars");
        stars::add(&ws, n[0]).unwrap();
        let listed = call(&e, LIST_TOOL, json!({"project": ws.root})).unwrap();
        let rows = listed["stars"].as_array().unwrap();
        let from: Vec<&str> = rows.iter().filter_map(|r| r["from"].as_str()).collect();
        assert_eq!(from, ["person", "builder"], "the functions' stars, in the conversation's order");
        assert_eq!(rows[0]["first_line"], "Make a notes app", "the first line only");
        call(&e, REMOVE_TOOL, json!({"project": ws.root, "id": n[1]})).unwrap();
        assert_eq!(call(&e, REMOVE_TOOL, json!({"project": ws.root, "id": n[1]})).unwrap_err().code, ErrorCode::NotFound);
        assert_eq!(call(&e, LIST_TOOL, json!({"project": ws.root})).unwrap()["count"], 1);
    }
}
