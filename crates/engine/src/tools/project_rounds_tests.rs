use super::*;
use crate::workspace::TargetRef;
use crate::workspace::rounds::{OpenRound, RoundEnd};
use crate::{CallOptions, Caller, CancelToken, Engine};

fn project_with_a_round() -> (tempfile::TempDir, Workspace) {
    let dir = tempfile::tempdir().unwrap();
    let ws = Workspace::create(dir.path(), "Notes", "Make a notes app", TargetRef::None).unwrap();
    std::fs::create_dir_all(ws.app_dir()).unwrap();
    let mut round = OpenRound::start(&ws, &CancelToken::default()).by("Claude Code");
    std::fs::write(ws.app_dir().join("index.html"), "<h1>Notes</h1>\n<p>Write here</p>\n").unwrap();
    round.add_turn(1200, 300, false, Some(0.25), true);
    round.add_reply("Done.\n[changes]\n- Added a page to write notes on ![x](http://example.invalid/t.png). | files: index.html\n[/changes]\n");
    rounds::record(&ws.root, round.finish(&ws, RoundEnd::Checked, None, &CancelToken::default())).unwrap();
    rounds::record(&ws.root, OpenRound::check_only().finish(&ws, RoundEnd::Failed { why: "The browser went away.".into() }, None, &CancelToken::default()))
        .unwrap();
    (dir, ws)
}

fn call(id: &str, params: Value) -> Result<Value, ToolError> {
    let e = Engine::new(crate::testing::session());
    e.call(id, params, CallOptions::new(Caller::Cli)).map(|o| o.to_json()["result"].clone())
}

#[test]
fn the_rounds_tool_returns_the_saved_rounds() {
    let (_d, ws) = project_with_a_round();
    let v = call(ROUNDS_TOOL, json!({"project": ws.root})).unwrap();
    assert_eq!(v["total"], 2, "{v}");
    let first = &v["rounds"][0];
    assert_eq!(first["files"]["added"], 1, "{first}");
    assert_eq!(first["usage"]["cost_usd"], 0.25);
    assert_eq!(first["changes"]["verdict"], "checked");
    assert_eq!(first["changes"]["items"][0]["matched"], true);
    let second = &v["rounds"][1];
    assert_eq!(second["ended"]["how"], "failed");
    assert!(second["files"].is_null() && second["usage"]["cost_usd"].is_null(), "not counted and no price: null, never 0: {second}");

    let newest = call(ROUNDS_TOOL, json!({"project": ws.root, "limit": 1})).unwrap();
    assert_eq!(newest["rounds"].as_array().map(Vec::len), Some(1));
    assert_eq!(newest["rounds"][0]["round"], second["round"], "the newest when no offset is given");

    std::fs::write(ws.root.join(rounds::ROUNDS_FILE), b"{ broken").unwrap();
    assert!(call(ROUNDS_TOOL, json!({"project": ws.root})).is_err(), "an unreadable record is an error, not an empty list");
}

#[test]
fn the_rounds_tool_says_which_builder_ran_each_round() {
    let (_d, ws) = project_with_a_round();
    let v = call(ROUNDS_TOOL, json!({"project": ws.root})).unwrap();
    assert_eq!(v["rounds"][0]["builder"], "Claude Code", "{v}");
    assert!(v["rounds"][1]["builder"].is_null(), "a round that only checked had no builder turn: {v}");
}

#[test]
fn the_rounds_tool_suggests_next_requests_for_the_latest_round() {
    use crate::workspace::{CheckResult, Claim};
    let (_d, mut ws) = project_with_a_round();
    let none = call(ROUNDS_TOOL, json!({"project": ws.root})).unwrap();
    assert_eq!(none["suggested"], json!([]), "nothing unmet and nothing proposed: none, nothing made up");

    ws.manifest.checks = vec![CheckResult {
        claims: vec![Claim::new("/about doesn't scroll sideways at 390 px", false, "it's 412 px wide")],
        ..CheckResult::new(CheckResult::WEB_VISUAL, 1, true, "compared")
    }];
    ws.save().unwrap();
    let mut round = OpenRound::start(&ws, &CancelToken::default());
    round.add_reply("Done.\n[changes]\n[/changes]\n[next]\n- Add a footer\n[/next]\n");
    rounds::record(&ws.root, round.finish(&ws, RoundEnd::Checked, None, &CancelToken::default())).unwrap();

    let v = call(ROUNDS_TOOL, json!({"project": ws.root, "offset": 0, "limit": 1})).unwrap();
    let suggested = v["suggested"].as_array().unwrap();
    let sources: Vec<&str> = suggested.iter().filter_map(|s| s["source"].as_str()).collect();
    assert_eq!(sources, ["unmet_requirement", "builder"], "the requirement first, whatever the page: {v}");
    assert!(suggested[0]["text"].as_str().is_some_and(|t| t.starts_with("Make this true: ") && t.contains("/about")), "{v}");
    assert!(suggested[0]["finding"].as_str().is_some_and(|f| f.contains("412 px")), "what was found, apart: {v}");
    assert_eq!(suggested[1]["text"], "Add a footer");
    assert_eq!(v["rounds"][0]["next"], json!(null), "an older round proposed nothing: {v}");
}

#[test]
fn the_estimate_tool_gives_the_functions_answer_in_clean_room_too() {
    use crate::workspace::estimate::{History, MadeKind};
    for deep in [true, false] {
        let mut session = crate::testing::session();
        session.settings.deep_mode = deep;
        let locations = session.settings.project_locations();
        let projects_dir = session.settings.projects_dir();
        std::fs::create_dir_all(&projects_dir).unwrap();
        let ws = Workspace::create(&projects_dir, "Site", "Recreate it", TargetRef::Website { url: "https://example.com".into() }).unwrap();
        let mut round = OpenRound::start(&ws, &CancelToken::default());
        round.add_turn(100, 100, false, Some(1.5), true);
        rounds::record(&ws.root, round.finish(&ws, RoundEnd::Checked, None, &CancelToken::default())).unwrap();
        let e = Engine::new(session);
        let v =
            e.call(ESTIMATE_TOOL, json!({"kind": "website", "builder": "Claude Code"}), CallOptions::new(Caller::Cli)).map(|o| o.to_json()["result"].clone());
        let v = v.unwrap_or_else(|err| panic!("deep {deep}: {err:?}"));
        let direct = History::gather(&Workspace::list_in(&locations)).estimate(MadeKind::Website, Some("Claude Code"));
        assert_eq!(v, serde_json::to_value(&direct).unwrap(), "the tool says what the function says");
        assert_eq!(v["found"]["basis"], "kind", "the project didn't record its builder: {v}");
        assert_eq!(v["found"]["cost_kind"], "estimate", "{v}");
    }
}

#[test]
fn the_report_says_what_the_rounds_say() {
    let (_d, ws) = project_with_a_round();
    let v = call(REPORT_TOOL, json!({"project": ws.root})).unwrap();
    let path = PathBuf::from(v["path"].as_str().unwrap());
    assert_eq!(path.file_name().and_then(|n| n.to_str()), Some(REPORT_FILE));
    let text = std::fs::read_to_string(&path).unwrap();
    let saved = rounds::read(&ws.root).unwrap();
    for r in &saved {
        assert!(text.contains(&format!("## Round {}", r.round)), "every round has its section: {text}");
    }
    assert!(text.contains("$0.25") && text.contains("1 added"), "the first round's cost and files: {text}");
    assert!(text.contains("Added a page to write notes on") && text.contains("(its files changed)"), "{text}");
    assert!(!text.contains("![x](http"), "the builder's words can't make a picture load: {text}");
    assert!(text.contains("cost not reported") || text.contains("didn't work in this round"), "{text}");
    assert!(text.contains("The browser went away"), "why the second round stopped: {text}");
}

#[test]
fn the_report_is_written_only_inside_the_project() {
    let (_d, ws) = project_with_a_round();
    let outside = tempfile::tempdir().unwrap();
    for refused in [json!(outside.path().join("report.md")), json!("../escaped.md"), json!("craft.json"), json!("notes.txt"), json!(ws.root)] {
        let e = call(REPORT_TOOL, json!({"project": ws.root, "path": refused})).unwrap_err();
        assert!(matches!(e.code, ErrorCode::NoPermission | ErrorCode::BadInput), "{refused}: {e:?}");
    }
    assert!(!outside.path().join("report.md").exists() && !ws.root.parent().unwrap().join("escaped.md").exists(), "nothing written outside");
    let v = call(REPORT_TOOL, json!({"project": ws.root, "path": "reports/today.md"})).unwrap();
    assert!(PathBuf::from(v["path"].as_str().unwrap()).starts_with(normalized(&ws.root)), "{v}");
    assert!(ws.root.join("reports/today.md").is_file());
}

#[cfg(unix)]
#[test]
fn the_report_does_not_follow_a_link_out_of_the_project() {
    let (_d, ws) = project_with_a_round();
    let outside = tempfile::tempdir().unwrap();
    std::os::unix::fs::symlink(outside.path(), ws.root.join("out")).unwrap();
    let e = call(REPORT_TOOL, json!({"project": ws.root, "path": "out/report.md"})).unwrap_err();
    assert_eq!(e.code, ErrorCode::NoPermission, "{e:?}");
    assert!(!outside.path().join("report.md").exists());
}
