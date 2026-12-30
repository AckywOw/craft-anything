use super::*;
use craft_anything_engine::workspace::ProjectUsage;
use craft_anything_engine::workspace::rounds::{FileChanges, RoundCheck, RoundUsage};

fn check(round: u32, similarity: Option<f64>) -> CheckResult {
    CheckResult { similarity, number: round, ..CheckResult::new(CheckResult::WEB_VISUAL, round, true, "") }
}

fn record(round: u32, started_ms: u64, files: Option<u32>, check_round: Option<u32>) -> RoundRecord {
    RoundRecord {
        round,
        started_ms,
        ended_ms: started_ms + 1,
        ended: RoundEnd::Checked,
        builder_worked: true,
        usage: RoundUsage::default(),
        files: files.map(|n| FileChanges { modified: n, ..FileChanges::default() }),
        files_not_counted: files.is_none().then(|| "The app has too many files.".to_string()),
        check: check_round.map(|r| RoundCheck { round: r, reused: false, results: Vec::new() }),
        changes: None,
        next: Vec::new(),
        builder: None,
        request_started_ms: None,
    }
}

#[test]
fn the_likeness_history_has_one_point_per_compared_check_and_its_change_is_the_shown_numbers() {
    let checks = [check(1, Some(71.2)), check(2, None), check(3, Some(84.6)), check(4, Some(83.4))];
    let history = likeness_history(&checks);
    assert_eq!(history.iter().map(|p| p.0).collect::<Vec<_>>(), [1, 3, 4], "a check that wasn't compared has no point");
    // 85% then 83% on screen: down two, as the numbers shown say, not 1.2.
    assert_eq!(likeness_change(&history), Some(-2));
    assert!(likeness_change(&history[..2]).is_some_and(|c| c > 0), "it went up");
    assert_eq!(likeness_change(&history[..1]), None, "one check: just the number");
    assert!(likeness_history(&[check(1, None)]).is_empty(), "no comparison: no likeness yet");
}

#[test]
fn the_stall_warning_comes_only_past_its_threshold_while_building_and_not_while_the_person_is_asked() {
    let after = STALL_AFTER;
    assert!(!stalled(None, after, false), "not building: nothing to warn about");
    assert!(!stalled(Some(after - Duration::from_secs(1)), after, false));
    assert!(stalled(Some(after), after, false));
    assert!(!stalled(Some(after * 3), after, true), "a question waits for the person: the builder isn't stuck");
}

#[test]
fn the_tiles_count_rounds_this_build_or_in_all_and_say_what_isnt_known() {
    let records = [record(1, 1_000, Some(4), Some(1)), record(2, 5_000, Some(2), Some(2)), record(3, 9_000, None, Some(3))];
    let checks = [check(1, Some(70.0)), check(2, Some(80.0)), check(3, Some(90.0))];
    assert_eq!(rounds_tile(&records, &checks, None).value, "3");
    // A build that began after the first round, with up to six rounds of fixes: two of its rounds
    // finished, so the third is under way, of the first version and six fixes (the run loop's
    // `max_rounds + 1`).
    let this_run = rounds_tile(&records, &checks, Some((5_000, 6)));
    assert_eq!(this_run.value, "3 of 7");
    assert!(this_run.note.is_some(), "says it counts this build");
    // Its first round, before anything in it finished: round 1, never round 0.
    assert!(rounds_tile(&records, &checks, Some((10_000, 6))).value.starts_with("1 of"));
    // Notes sent while it builds add rounds past the limit: the most grows, never "4 of 2".
    let past = rounds_tile(&records, &checks, Some((0, 1))).value;
    let (n, most) = past.split_once(" of ").expect("n of most");
    assert!(n.parse::<u32>().unwrap() <= most.parse::<u32>().unwrap(), "{past}");
    // An older project: no records, but checks in three rounds.
    assert_eq!(rounds_tile(&[], &checks, None).value, "3");
    // The last round's files weren't counted: a dash, and why on hover; an earlier count isn't
    // passed off as the last round's.
    let files = files_tile(&records);
    assert_eq!(files.value, "—");
    assert!(files.tip.details().contains("too many files"), "{files:?}");
    assert_eq!(files_tile(&records[..2]).value, "2");
    assert_eq!(files_tile(&[]).value, "—", "nothing recorded yet");
}

#[test]
fn an_unreported_cost_is_a_dash_and_an_estimate_is_called_one() {
    let mut u = ProjectUsage { work_ms: 60_000, ..Default::default() };
    u.add_turn(1_000, 100, None, false);
    let unpriced = crate::usage::ProjectClock { saved: u, since: None, unreadable: false };
    let [time, cost] = usage_tiles(Some(&unpriced));
    assert_ne!(time.value, "—", "the time is known");
    assert_eq!(cost.value, "—", "no price reported: never $0");
    let mut u = ProjectUsage { work_ms: 60_000, ..Default::default() };
    u.add_turn(1_000, 100, Some(1.5), true);
    let estimated = crate::usage::ProjectClock { saved: u, since: None, unreadable: false };
    let [_, cost] = usage_tiles(Some(&estimated));
    assert!(cost.value.contains("1.50") && cost.label.contains("estimate"), "{cost:?}");
    assert!(usage_tiles(None).iter().all(|t| t.value == "—"), "nothing built yet");
}

#[test]
fn checks_list_rounds_newest_first_and_an_older_project_by_its_check_rounds() {
    let checks = [check(1, Some(70.0)), check(2, Some(80.0)), CheckResult::new(CheckResult::BUILD, 2, true, "")];
    let records = [record(1, 0, Some(1), Some(1)), record(2, 10, Some(1), None), record(3, 20, Some(1), Some(2))];
    let list = entries(&records, &checks);
    assert_eq!(list.iter().map(|e| e.round).collect::<Vec<_>>(), [3, 2, 1]);
    assert_eq!(list[0].checks.len(), 2, "the round's check ran two checks");
    assert!(list[1].checks.is_empty(), "a round that ended before its check has none");
    let older = entries(&[], &checks);
    assert_eq!(older.iter().map(|e| e.round).collect::<Vec<_>>(), [2, 1]);
    assert!(older.iter().all(|e| e.record.is_none()));
}
