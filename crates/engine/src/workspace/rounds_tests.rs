use super::*;
use crate::workspace::{CheckResult, TargetRef};

fn project() -> (tempfile::TempDir, Workspace) {
    let dir = tempfile::tempdir().unwrap();
    let ws = Workspace::create(dir.path(), "Notes", "Make a notes app", TargetRef::None).unwrap();
    std::fs::create_dir_all(ws.app_dir()).unwrap();
    (dir, ws)
}

fn write(ws: &Workspace, rel: &str, bytes: impl AsRef<[u8]>) {
    let path = ws.app_dir().join(rel);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, bytes).unwrap();
}

fn snap(ws: &Workspace) -> Snapshot {
    Snapshot::take(ws, &CancelToken::default()).unwrap()
}

fn path_of<'a>(f: &'a FileChanges, name: &str) -> &'a ChangedFile {
    f.paths.iter().find(|p| p.path == name).unwrap_or_else(|| panic!("{name} not in {:?}", f.paths))
}

fn reply_with(items: &[&str]) -> String {
    let mut r = String::from("I made the change.\n\n[changes]\n");
    for i in items {
        r.push_str(&format!("- {i}\n"));
    }
    r.push_str("[/changes]\n");
    r
}

#[test]
fn a_round_counts_the_files_and_lines_it_changed() {
    let (_d, ws) = project();
    write(&ws, "src/menu.js", "one\ntwo\nthree\n");
    write(&ws, "old.txt", "gone\nsoon\n");
    let before = snap(&ws);
    write(&ws, "src/menu.js", "one\nTWO\nthree\nfour\nfive\n");
    let added = "a\nb\nc\nd\n";
    write(&ws, "src/new.css", added);
    std::fs::remove_file(ws.app_dir().join("old.txt")).unwrap();
    let f = compare(&before, &snap(&ws));

    assert_eq!((f.added, f.modified, f.removed), (1, 1, 1), "{f:?}");
    let new = path_of(&f, "src/new.css");
    assert_eq!((new.change, new.kind, new.lines_added, new.lines_removed), (FileChange::Added, FileKind::Text, Some(added.lines().count() as u64), Some(0)));
    let gone = path_of(&f, "old.txt");
    assert_eq!(gone.change, FileChange::Removed);
    assert!(gone.lines_removed > Some(0) && gone.lines_added == Some(0), "{gone:?}");
    let menu = path_of(&f, "src/menu.js");
    assert_eq!(menu.change, FileChange::Modified);
    assert!(menu.lines_added > menu.lines_removed, "the menu grew: {menu:?}");
    assert!(menu.lines_removed > Some(0), "a changed line counts as removed too: {menu:?}");
    let per_file: u64 = f.paths.iter().filter_map(|p| p.lines_added).sum();
    assert_eq!(f.lines_added, per_file, "the totals are the files' sum");
    assert_eq!(f.lines_not_counted, 0);
}

#[test]
fn a_line_that_only_moved_is_not_counted() {
    let (_d, ws) = project();
    write(&ws, "list.txt", "a\nb\nc\n");
    let before = snap(&ws);
    write(&ws, "list.txt", "c\na\nb\n");
    let f = compare(&before, &snap(&ws));
    let list = path_of(&f, "list.txt");
    assert_eq!((list.lines_added, list.lines_removed), (Some(0), Some(0)), "reordered, nothing added: {list:?}");
}

#[test]
fn folders_a_build_makes_again_are_not_counted() {
    let (_d, ws) = project();
    write(&ws, "index.html", "<p>hi</p>");
    let before = snap(&ws);
    for generated in ["node_modules/lib/index.js", "dist/main.js", "target/release/app", ".git/HEAD", "build/out.txt", "__pycache__/x.pyc"] {
        write(&ws, generated, "made by the build");
    }
    let f = compare(&before, &snap(&ws));
    assert_eq!(f.total(), 0, "only generated folders changed: {:?}", f.paths);

    write(&ws, "index.html", "<p>hello</p>");
    let f = compare(&before, &snap(&ws));
    assert_eq!(f.total(), 1, "the person's file still counts: {:?}", f.paths);
}

#[test]
fn a_binary_file_counts_as_a_changed_file_with_no_lines() {
    let (_d, ws) = project();
    write(&ws, "logo.png", [0x89, b'P', b'N', b'G', 0, 1, 2]);
    let before = snap(&ws);
    write(&ws, "logo.png", [0x89, b'P', b'N', b'G', 0, 9, 9, 9]);
    write(&ws, "icon.ico", [0, 0, 1, 0]);
    let f = compare(&before, &snap(&ws));
    assert_eq!((f.added, f.modified), (1, 1), "{f:?}");
    for p in &f.paths {
        assert_eq!((p.kind, p.lines_added, p.lines_removed), (FileKind::Binary, None, None), "{p:?}");
    }
    assert_eq!(f.lines_not_counted, f.total(), "neither has lines");
    assert_eq!((f.lines_added, f.lines_removed), (0, 0));
    assert!(f.limits.is_empty(), "binary files aren't a limit: {:?}", f.limits);
}

#[test]
fn a_text_file_too_big_to_count_says_so() {
    let (_d, ws) = project();
    let big = "x\n".repeat((MAX_TEXT_FILE as usize) / 2 + 8);
    write(&ws, "data.csv", &big);
    let before = snap(&ws);
    write(&ws, "data.csv", format!("{big}y\n"));
    let f = compare(&before, &snap(&ws));
    let data = path_of(&f, "data.csv");
    assert_eq!((data.change, data.kind, data.lines_added), (FileChange::Modified, FileKind::NotRead, None), "changed, lines not counted");
    assert_eq!(f.lines_not_counted, 1);
    assert!(f.limits.iter().any(|l| l.contains("Lines weren't counted")), "the limit is said: {:?}", f.limits);
}

#[test]
fn an_app_past_the_scan_limit_is_not_counted_and_the_round_says_why() {
    let (_d, ws) = project();
    let limit = 5;
    for i in 0..=limit {
        write(&ws, &format!("{i}.txt"), "x");
    }
    let error = Snapshot::take_within(&ws, limit, &CancelToken::default()).unwrap_err();
    assert_eq!(error.code, ErrorCode::OverLimit, "{error:?}");
    assert!(Snapshot::take_within(&ws, limit + 1, &CancelToken::default()).is_ok(), "at the limit it still counts");

    let mut round = OpenRound::start(&ws, &CancelToken::default());
    round.before = Snapshot::take_within(&ws, limit, &CancelToken::default()).map_err(|e| e.message);
    let r = round.finish(&ws, RoundEnd::Checked, None, &CancelToken::default());
    assert!(r.files.is_none(), "nothing counted past the limit: {:?}", r.files);
    assert!(r.files_not_counted.as_deref().is_some_and(|w| w.contains(&limit.to_string())), "the record says why: {:?}", r.files_not_counted);
}

#[test]
fn a_round_that_changed_nothing_is_recorded_as_such() {
    let (_d, ws) = project();
    write(&ws, "main.rs", "fn main() {}\n");
    let mut round = OpenRound::start(&ws, &CancelToken::default());
    round.add_turn(100, 20, false, Some(0.5), false);
    round.add_reply(&reply_with(&[]));
    let r = round.finish(&ws, RoundEnd::Checked, None, &CancelToken::default());
    let files = r.files.as_ref().unwrap();
    assert_eq!(files.total(), 0, "{files:?}");
    let list = r.changes.as_ref().unwrap();
    assert!(list.items.is_empty());
    assert_eq!(list.verdict, ListVerdict::Checked, "an empty list matches a round that changed nothing");
    assert_eq!((r.usage.turns, r.usage.tokens(), r.usage.cost_usd), (1, 120, Some(0.5)));
}

#[test]
fn a_failed_or_paused_round_keeps_what_is_known_and_gets_its_own_number() {
    let (_d, ws) = project();
    let mut first = OpenRound::start(&ws, &CancelToken::default());
    write(&ws, "half.js", "let x = 1;\n");
    first.add_turn(5, 5, true, None, false);
    let long = format!("The agent\u{1b}[31m crashed\n{}", "x".repeat(2000));
    let failed = first.finish(&ws, RoundEnd::Failed { why: long }, None, &CancelToken::default());
    let RoundEnd::Failed { why } = &failed.ended else { panic!("{:?}", failed.ended) };
    assert!(why.chars().count() <= MAX_WHY_CHARS + 1 && !why.contains('\u{1b}') && !why.contains('\n'), "bounded and clean: {why:?}");
    assert_eq!(failed.files.as_ref().map(FileChanges::total), Some(1), "the file written before it failed counts");
    assert!(failed.check.is_none() && failed.changes.is_none());
    assert!(
        failed.usage.cost_usd.is_none() && failed.usage.cost_incomplete && failed.usage.tokens_incomplete,
        "no price is never shown as $0: {:?}",
        failed.usage
    );

    // Paused, with the stop already pressed: the look after it still runs on a fresh token.
    let stop = CancelToken::default();
    let second = OpenRound::start(&ws, &stop);
    stop.cancel();
    let paused = second.finish(&ws, RoundEnd::Stopped, None, &CancelToken::default());
    assert_eq!(paused.ended, RoundEnd::Stopped);
    assert!(paused.files.is_some(), "{:?}", paused.files_not_counted);

    let a = record(&ws.root, failed).unwrap();
    let b = record(&ws.root, paused).unwrap();
    assert!(b.round > a.round && a.round >= 1, "numbered in order: {} then {}", a.round, b.round);
    let saved = read(&ws.root).unwrap();
    assert_eq!(saved.iter().map(|r| r.round).collect::<Vec<_>>(), [a.round, b.round]);
}

#[test]
fn a_check_only_round_has_no_builder_and_no_file_count() {
    let (_d, ws) = project();
    let checks = vec![CheckResult { number: 4, similarity: Some(81.0), ..CheckResult::new(CheckResult::BUILD, 2, true, "built") }];
    let r = OpenRound::check_only().finish(&ws, RoundEnd::Checked, RoundCheck::of(&checks, true), &CancelToken::default());
    assert!(!r.builder_worked && r.files.is_none() && r.files_not_counted.is_some());
    let check = r.check.unwrap();
    assert!(check.reused, "a kept check is said to be one");
    assert_eq!((check.round, check.results[0].number, check.results[0].similarity), (2, 4, Some(81.0)));
}

#[test]
fn the_change_list_is_read_bounded_and_cleaned() {
    let mut items: Vec<String> = (0..MAX_ITEMS + 3).map(|i| format!("Item {i} changed. | files: src/{i}.js")).collect();
    items[0] = "The menu\u{7} opens \u{202E}faster\u{200B} now.\t\t| files: `app/src/menu.js`, ./styles/".to_string();
    items[1] = "y".repeat(MAX_ITEM_CHARS * 3);
    let refs: Vec<&str> = items.iter().map(String::as_str).collect();
    let list = parse_change_list(&reply_with(&refs)).unwrap();
    assert_eq!(list.items.len(), MAX_ITEMS, "bounded");
    assert!(list.cut, "and says it was cut");
    let first = &list.items[0];
    assert_eq!(first.text, "The menu opens faster now.", "control and direction characters go, spaces fold");
    assert_eq!(first.files, ["src/menu.js", "styles"], "names are paths in the app");
    assert!(list.items[1].text.chars().count() <= MAX_ITEM_CHARS + 1, "an item is cut short");
    for item in &list.items {
        assert!(!item.text.chars().any(char::is_control), "{item:?}");
    }
}

#[test]
fn a_missing_or_malformed_list_is_absent() {
    assert_eq!(parse_change_list("I changed the colours."), None, "no list");
    assert_eq!(parse_change_list("Done.\n[changes]\n- Made it blue.\n"), None, "not closed");
    assert_eq!(parse_change_list("Done.\n[changes]\nI made it blue and fixed things.\n[/changes]\n"), None, "text but no items");
    assert_eq!(parse_change_list("[/changes]\n- a\n[changes]\n"), None, "closed before it opens");
    let empty = parse_change_list("Nothing to do.\n[changes]\n[/changes]").unwrap();
    assert!(empty.items.is_empty(), "an empty list is a list: nothing changed");
}

#[test]
fn only_the_last_list_at_the_end_of_a_long_reply_is_read() {
    let quoted = "As asked:\n[changes]\n- An example from the instructions.\n[/changes]\n";
    let long = format!("{quoted}{}\n[changes]\n- The real one.\n[/changes]\n", "words ".repeat(20_000));
    let list = parse_change_list(&long).unwrap();
    assert_eq!(list.items.iter().map(|i| i.text.as_str()).collect::<Vec<_>>(), ["The real one."]);
    // Two lists in the part read: the builder's last word is the one kept.
    let redone = "[changes]\n- A first try.\n[/changes]\nThen I fixed it.\n[changes]\n- The fix.\n[/changes]\n";
    assert_eq!(parse_change_list(redone).unwrap().items.iter().map(|i| i.text.as_str()).collect::<Vec<_>>(), ["The fix."]);
    // A list further back than the part of a reply that is read isn't one.
    let buried = format!("[changes]\n- Old.\n[/changes]\n{}", "é".repeat(MAX_REPLY_READ));
    assert_eq!(parse_change_list(&buried), None);
    let shown = without_change_list(&reply_with(&["Made it blue."]));
    assert_eq!(shown, "I made the change.", "the reply shown without its list");
}

#[test]
fn a_list_that_claims_changes_when_no_file_changed_is_unverified() {
    let (_d, ws) = project();
    write(&ws, "index.html", "<p>hi</p>");
    let mut round = OpenRound::start(&ws, &CancelToken::default());
    round.add_reply(&reply_with(&["Added a dark theme. | files: src/theme.css", "Made the buttons bigger."]));
    let r = round.finish(&ws, RoundEnd::Checked, None, &CancelToken::default());
    let list = r.changes.unwrap();
    assert_eq!(list.verdict, ListVerdict::Unverified, "{list:?}");
    assert_eq!(list.items[0].matched, Some(false), "the file it names didn't change");
    assert_eq!(list.items[1].matched, None, "an item naming nothing isn't checked");
}

#[test]
fn changed_files_no_item_names_are_counted_and_items_are_checked() {
    let (_d, ws) = project();
    write(&ws, "src/menu.js", "a");
    let mut round = OpenRound::start(&ws, &CancelToken::default());
    write(&ws, "src/menu.js", "b");
    write(&ws, "src/extra.js", "c");
    write(&ws, "README.md", "d");
    round.add_reply(&reply_with(&["The menu works on phones. | files: src/menu.js", "Fixed the footer. | files: src/footer.js"]));
    let r = round.finish(&ws, RoundEnd::Checked, None, &CancelToken::default());
    let list = r.changes.unwrap();
    assert_eq!(list.verdict, ListVerdict::Checked);
    assert_eq!(list.items[0].matched, Some(true));
    assert_eq!(list.items[1].matched, Some(false), "named a file that didn't change");
    assert_eq!(list.uncovered_files, 2, "extra.js and README.md: no item names them");

    // A folder covers the files in it; "." the whole app.
    let folder = check_list(parse_change_list(&reply_with(&["Tidied the code. | files: src"])).unwrap(), r.files.as_ref());
    assert_eq!(folder.uncovered_files, 1, "only README.md is outside src/");
    let whole = check_list(parse_change_list(&reply_with(&["Everything. | files: app/"])).unwrap(), r.files.as_ref());
    assert_eq!(whole.uncovered_files, 0);
}

#[test]
fn a_list_is_not_checked_when_the_files_were_not_counted() {
    let mut round = OpenRound::check_only();
    round.add_reply(&reply_with(&["Changed the logo. | files: logo.png"]));
    let (_d, ws) = project();
    let list = round.finish(&ws, RoundEnd::Checked, None, &CancelToken::default()).changes.unwrap();
    assert_eq!(list.verdict, ListVerdict::NotChecked);
    assert_eq!(list.items[0].matched, None, "never shown as checked");
}

#[test]
fn an_older_project_without_rounds_opens_and_newer_or_broken_files_are_left_alone() {
    let (_d, ws) = project();
    assert_eq!(read(&ws.root).unwrap(), [], "no file: no rounds yet");
    let round = || OpenRound::check_only().finish(&ws, RoundEnd::Stopped, None, &CancelToken::default());

    let newer = format!(r#"{{"version":{},"next_round":3,"rounds":[{{"whatever":1}}]}}"#, ROUNDS_VERSION + 1);
    std::fs::write(ws.root.join(ROUNDS_FILE), &newer).unwrap();
    let error = read(&ws.root).unwrap_err();
    assert_eq!(error.code, ErrorCode::NotSupported, "{error:?}");
    assert!(record(&ws.root, round()).is_err());
    assert_eq!(std::fs::read_to_string(ws.root.join(ROUNDS_FILE)).unwrap(), newer, "never written over");

    std::fs::write(ws.root.join(ROUNDS_FILE), b"{ not json").unwrap();
    assert!(read(&ws.root).is_err(), "unreadable is never shown as no rounds");
    assert!(record(&ws.root, round()).is_err());
    assert_eq!(std::fs::read(ws.root.join(ROUNDS_FILE)).unwrap(), b"{ not json");
}

#[test]
fn only_the_newest_rounds_are_kept_and_numbers_never_repeat() {
    let (_d, ws) = project();
    let mut last = 0;
    for _ in 0..MAX_ROUNDS_KEPT + 2 {
        last = record(&ws.root, OpenRound::check_only().finish(&ws, RoundEnd::Stopped, None, &CancelToken::default())).unwrap().round;
    }
    let saved = read(&ws.root).unwrap();
    assert_eq!(saved.len(), MAX_ROUNDS_KEPT);
    assert_eq!(saved.last().map(|r| r.round), Some(last));
    assert!(saved.first().is_some_and(|r| r.round > 1), "the oldest went first");
}

#[test]
fn the_change_list_is_hidden_from_the_words_shown_whole_or_half_written() {
    let finished = reply_with(&["Made the header blue. | files: src/header.css"]);
    assert_eq!(shown_reply(&finished), "I made the change.");
    // As it streams: the list's opening line arrives a few letters at a time, then its items.
    for cut in ["I made the change.\n\n[", "I made the change.\n\n[chan", "I made the change.\n\n[changes]", "I made the change.\n\n[changes]\n- Made the hea"]
    {
        assert_eq!(shown_reply(cut), "I made the change.", "{cut:?}");
    }
    // Words after a closed list stay; a line that only mentions it among other words isn't one.
    assert_eq!(shown_reply("A\n[changes]\n- x\n[/changes]\nB"), "A\nB");
    let mention = "I'll end with a [changes] list.";
    assert_eq!(shown_reply(mention), mention);
    // A last line that can't be the start of the list is shown as it comes.
    assert_eq!(shown_reply("See [docs"), "See [docs");
    assert_eq!(shown_reply("Done.\n[x"), "Done.\n[x");
}
