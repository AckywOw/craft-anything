//! A project's follow-ups as tools (R2.14): the requests lined up to run after the build, listed,
//! added and removed, so the app, the CLI and an MCP agent change the same list
//! (`workspace::follow_ups`).

use crate::tool::{Ctx, Effects, Requires, ToolOutput, ToolSpec, Toolset, parse_params, schema_of};
use crate::workspace::Workspace;
use crate::workspace::follow_ups::{self, MAX_FOLLOW_UP_CHARS, MAX_FOLLOW_UPS};
use craft_anything_evidence::{ErrorCode, ToolError};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

pub const LIST_TOOL: &str = "project_follow_ups_list";
pub const ADD_TOOL: &str = "project_follow_up_add";
pub const REMOVE_TOOL: &str = "project_follow_up_remove";

pub fn specs() -> Vec<ToolSpec> {
    vec![
        ToolSpec {
            id: LIST_TOOL,
            title: "List a project's waiting requests",
            summary: "The requests lined up to run after the project's build, the next first: each one's `id`, its words (`text`, the person's own, as they will be sent) and when it was added (`added_ms`). The desktop app starts the first one as the next request when a build it watches finishes ready with no question or approval waiting, and takes it off the list once it has started; after a problem, a pause, or when the app was opened since, they wait for the person. `max` and `max_chars` are the limits.",
            beginner: "Shows the requests waiting to run after this build.",
            toolset: Toolset::Projects,
            effects: Effects::READ_ONLY,
            requires: Requires::Nothing,
            input_schema: schema_of::<ListParams>,
            run: project_follow_ups_list,
        },
        ToolSpec {
            id: ADD_TOOL,
            title: "Line up a request after the build",
            summary: "Add a request to run after the project's build, after any already waiting: text only (no pictures yet), at most 20000 characters, and at most 10 waiting. It doesn't reach the build that is running (rebuild_note does that). Nothing starts now; to send one at once, remove it with project_follow_up_remove and pass its text to rebuild_start.",
            beginner: "Lines up your next request to run when this build finishes.",
            toolset: Toolset::Projects,
            effects: Effects::WRITES_FILESYSTEM,
            requires: Requires::Nothing,
            input_schema: schema_of::<AddParams>,
            run: project_follow_up_add,
        },
        ToolSpec {
            id: REMOVE_TOOL,
            title: "Remove a waiting request",
            summary: "Take a request off the project's waiting list by its `id` (from project_follow_ups_list) and return it, words and all. Only one caller gets it: removing one that already started or was removed says it isn't there.",
            beginner: "Takes a waiting request off the list.",
            toolset: Toolset::Projects,
            effects: Effects::WRITES_FILESYSTEM.union(Effects::MAY_DISCARD_DATA),
            requires: Requires::Nothing,
            input_schema: schema_of::<RemoveParams>,
            run: project_follow_up_remove,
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
pub struct AddParams {
    /// The project's folder.
    pub project: PathBuf,
    /// The request, as it will be sent.
    pub text: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RemoveParams {
    /// The project's folder.
    pub project: PathBuf,
    /// The request's id (from project_follow_ups_list).
    pub id: u32,
}

fn open(project: &Path) -> Result<Workspace, ToolError> {
    Workspace::open(project).map_err(|e| {
        ToolError::new(ErrorCode::NotFound, format!("{} isn't a project folder: {}", project.display(), e.message))
            .with_remediation("Pass a folder from project_list (it holds craft.json).")
    })
}

fn project_follow_ups_list(_ctx: &mut Ctx<'_>, params: Value) -> Result<ToolOutput, ToolError> {
    let p: ListParams = parse_params(params)?;
    let ws = open(&p.project)?;
    let items = follow_ups::list(&ws.root)?;
    Ok(ToolOutput::Value(json!({"project": ws.root, "count": items.len(), "max": MAX_FOLLOW_UPS, "max_chars": MAX_FOLLOW_UP_CHARS, "follow_ups": items})))
}

fn project_follow_up_add(_ctx: &mut Ctx<'_>, params: Value) -> Result<ToolOutput, ToolError> {
    let p: AddParams = parse_params(params)?;
    let ws = open(&p.project)?;
    let item = follow_ups::add(&ws.root, &p.text)?;
    let count = follow_ups::list(&ws.root).map(|l| l.len()).ok();
    Ok(ToolOutput::Value(json!({"project": ws.root, "follow_up": item, "count": count})))
}

fn project_follow_up_remove(_ctx: &mut Ctx<'_>, params: Value) -> Result<ToolOutput, ToolError> {
    let p: RemoveParams = parse_params(params)?;
    let ws = open(&p.project)?;
    let item = follow_ups::remove(&ws.root, p.id)?;
    let count = follow_ups::list(&ws.root).map(|l| l.len()).ok();
    Ok(ToolOutput::Value(json!({"project": ws.root, "removed": item, "count": count})))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workspace::TargetRef;
    use crate::{CallOptions, Caller, Engine};

    fn call(e: &Engine, tool: &str, params: Value) -> Result<Value, ToolError> {
        e.call(tool, params, CallOptions::new(Caller::Cli)).map(|o| o.to_json()["result"].clone())
    }

    /// The tools change the same list the app reads, and say what the functions say. They touch
    /// only the project's own records, never a target, so Clean room runs them as it runs the other
    /// project tools.
    #[test]
    fn the_tools_add_list_and_remove_the_projects_waiting_requests_in_clean_room() {
        let d = tempfile::tempdir().unwrap();
        let ws = Workspace::create(d.path(), "Notes", "A notes app", TargetRef::None).unwrap();
        let mut session = crate::testing::session();
        session.settings.deep_mode = false;
        assert!(session.clean_room());
        let e = Engine::new(session);
        let added = call(&e, ADD_TOOL, json!({"project": ws.root, "text": "Add a dark theme"})).unwrap();
        let id = added["follow_up"]["id"].as_u64().unwrap();
        assert_eq!(follow_ups::list(&ws.root).unwrap()[0].text, "Add a dark theme", "the tool wrote the engine's list");
        follow_ups::add(&ws.root, "Then a search box").unwrap();
        let listed = call(&e, LIST_TOOL, json!({"project": ws.root})).unwrap();
        let texts: Vec<&str> = listed["follow_ups"].as_array().unwrap().iter().filter_map(|f| f["text"].as_str()).collect();
        assert_eq!(texts, ["Add a dark theme", "Then a search box"], "the list the functions keep, the next first");
        let removed = call(&e, REMOVE_TOOL, json!({"project": ws.root, "id": id})).unwrap();
        assert_eq!(removed["removed"]["text"], "Add a dark theme");
        assert_eq!(call(&e, REMOVE_TOOL, json!({"project": ws.root, "id": id})).unwrap_err().code, ErrorCode::NotFound);
        let too_long = "x".repeat(MAX_FOLLOW_UP_CHARS + 1);
        assert_eq!(call(&e, ADD_TOOL, json!({"project": ws.root, "text": too_long})).unwrap_err().code, ErrorCode::OverLimit);
        assert_eq!(call(&e, LIST_TOOL, json!({"project": ws.root})).unwrap()["count"], 1);
    }
}
