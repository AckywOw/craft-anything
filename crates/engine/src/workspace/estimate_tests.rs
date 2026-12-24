use super::*;
use crate::workspace::rounds::RoundUsage;

const MIN: u64 = 60_000;

/// A round that started at `start` and took `minutes`; `cost` is a reported price and whether it
/// is the coding agent's own estimate.
fn round(start: u64, minutes: u64, ended: RoundEnd, cost: Option<(f64, bool)>) -> RoundRecord {
    let mut usage = RoundUsage::default();
    usage.add_turn(100, 100, false, cost.map(|c| c.0), cost.is_some_and(|c| c.1));
    RoundRecord {
        round: 0,
        started_ms: start,
        ended_ms: start + minutes * MIN,
        ended,
        builder_worked: true,
        usage,
        files: None,
        files_not_counted: None,
        check: None,
        changes: None,
        next: Vec::new(),
        builder: None,
        request_started_ms: None,
    }
}

/// [`round`], working on the request started at `request`.
fn of_request(request: u64, start: u64, minutes: u64, cost: Option<f64>) -> RoundRecord {
    RoundRecord { request_started_ms: Some(request), ..round(start, minutes, RoundEnd::Checked, cost.map(|c| (c, false))) }
}

/// [`round`], its builder turns run by `builder`.
fn by(builder: &str, start: u64) -> RoundRecord {
    RoundRecord { builder: Some(builder.into()), ..round(start, 10, RoundEnd::Checked, None) }
}

fn build(kind: MadeKind, builder: Option<&str>, minutes: u64, cost: Option<f64>) -> PastBuild {
    PastBuild { kind, builder: builder.map(str::to_string), time_ms: minutes * MIN, cost_usd: cost, billed_usd: 0.0, unsplit: false }
}

/// A follow-up request's rounds leave a project's build as its first build was: the same time and
/// cost. A run that carries the first request on (Continue, Try again) is part of it.
#[test]
fn a_follow_up_requests_rounds_dont_count_toward_the_build() {
    let first = [of_request(0, 0, 10, Some(1.0)), of_request(0, MIN * 15, 10, Some(1.0))];
    let alone = PastBuild::of(MadeKind::Website, None, &first).unwrap();
    let mut asked_more = first.to_vec();
    asked_more.push(of_request(MIN * 120, MIN * 120, 45, Some(4.0)));
    asked_more.push(of_request(MIN * 300, MIN * 300, 30, Some(2.0)));
    let with_follow_ups = PastBuild::of(MadeKind::Website, None, &asked_more).unwrap();
    assert_eq!((with_follow_ups.time_ms, with_follow_ups.cost_usd), (alone.time_ms, alone.cost_usd), "the follow-ups changed nothing");
    assert!(!with_follow_ups.unsplit);
    let carried_on =
        [of_request(0, 0, 10, None), RoundRecord { ended: RoundEnd::Stopped, ..of_request(0, MIN * 15, 5, None) }, of_request(0, MIN * 60, 10, None)];
    assert!(PastBuild::of(MadeKind::Website, None, &carried_on).unwrap().time_ms > alone.time_ms, "a carried-on run's rounds are the build's");
}

/// Rounds saved before a round kept its request can't be told apart: they count as one build, as
/// before, and the estimate says its time and cost may include follow-ups. Every estimate says its
/// time includes waiting for the person.
#[test]
fn rounds_saved_before_requests_were_kept_count_together_and_the_estimate_says_so() {
    let old = [round(0, 10, RoundEnd::Checked, None), round(MIN * 100, 40, RoundEnd::Checked, None)];
    let b = PastBuild::of(MadeKind::App, None, &old).unwrap();
    assert!(b.unsplit && b.time_ms > 10 * MIN, "both old rounds count");
    let mut then_new = old.to_vec();
    then_new.push(of_request(MIN * 400, MIN * 400, 60, None));
    assert_eq!(PastBuild::of(MadeKind::App, None, &then_new).unwrap().time_ms, b.time_ms, "a request recorded after them isn't added");
    let unsplit = history(vec![b]).estimate(MadeKind::App, None);
    assert_eq!(unsplit.found.as_ref().map(|f| f.unsplit_builds), Some(1));
    assert!(unsplit.limits.iter().any(|l| l == UNSPLIT_LIMIT) && unsplit.limits.iter().any(|l| l == WAITING_LIMIT), "{:?}", unsplit.limits);
    let split = history(vec![PastBuild::of(MadeKind::App, None, &[of_request(0, 0, 10, None)]).unwrap()]).estimate(MadeKind::App, None);
    assert_eq!(split.limits, [WAITING_LIMIT], "split builds: only the waiting limit");
    assert!(History::default().estimate(MadeKind::App, None).limits.is_empty(), "no estimate, nothing to qualify");
}

/// A run's rounds name the request it works on: a new one when the person sent one or nothing was
/// recorded yet, else the last round's, which the run carries on.
#[test]
fn a_run_works_on_a_new_request_only_when_one_was_sent() {
    let dir = tempfile::tempdir().unwrap();
    let ws = project(dir.path(), "Site", TargetRef::None);
    assert_eq!(rounds::request_start(&ws.root, false, 5), Some(5), "nothing recorded yet: the first build starts now");
    rounds::record(&ws.root, of_request(5, 5, 10, None)).unwrap();
    assert_eq!(rounds::request_start(&ws.root, false, 900), Some(5), "Continue or Try again carries the request on");
    assert_eq!(rounds::request_start(&ws.root, true, 900), Some(900), "a follow-up is a new request");
    rounds::record(&ws.root, round(1000, 10, RoundEnd::Checked, None)).unwrap();
    assert_eq!(rounds::request_start(&ws.root, false, 2000), None, "after a round saved without one, carried on as unknown");
}

fn history(builds: Vec<PastBuild>) -> History {
    History { projects_read: builds.len(), builds, ..History::default() }
}

#[test]
fn the_estimate_rests_on_the_most_specific_history_there_is() {
    let h = history(vec![
        build(MadeKind::Website, Some("Claude Code"), 30, None),
        build(MadeKind::Website, Some("Claude Code"), 50, None),
        // The default builder of its time: not known, so it matches no named builder.
        build(MadeKind::Website, None, 70, None),
        build(MadeKind::Game, Some("Claude Code"), 200, None),
    ]);
    let basis = |kind, builder| h.estimate(kind, builder).found.map(|f| (f.basis, f.builds));
    let same = basis(MadeKind::Website, Some("Claude Code")).unwrap();
    assert_eq!(same.0, Basis::KindAndBuilder);
    let kind = basis(MadeKind::Website, Some("Codex")).unwrap();
    assert_eq!(kind.0, Basis::Kind, "no website was built with this builder: any builder's websites");
    assert!(kind.1 > same.1, "the wider basis rests on more builds, the unknown builder's among them");
    assert_eq!(basis(MadeKind::Website, None).unwrap().0, Basis::Kind, "no builder asked");
    let any = basis(MadeKind::App, Some("Claude Code")).unwrap();
    assert_eq!(any.0, Basis::Any, "no app was built here: every build");
    assert_eq!(any.1, h.builds.len());
}

#[test]
fn one_build_is_its_own_range_and_a_few_span_lowest_to_highest() {
    let one = history(vec![build(MadeKind::App, None, 82, Some(2.3))]).estimate(MadeKind::App, None).found.unwrap();
    assert_eq!(one.time.low_ms, one.time.high_ms);
    let cost = one.cost.unwrap();
    assert!((cost.low_usd - cost.high_usd).abs() < f64::EPSILON);

    let minutes = [40, 80, 55];
    let few = history(minutes.iter().map(|m| build(MadeKind::App, None, *m, None)).collect()).estimate(MadeKind::App, None).found.unwrap();
    assert!(few.time.low_ms < few.time.high_ms);
    for m in minutes {
        assert!((few.time.low_ms..=few.time.high_ms).contains(&(m * MIN)), "fewer than five: every build is inside the range");
    }
}

#[test]
fn from_five_builds_an_outlier_does_not_move_the_range() {
    let of = |minutes: &[u64]| {
        history(minutes.iter().map(|m| build(MadeKind::Game, None, *m, Some(*m as f64 / 10.0))).collect()).estimate(MadeKind::Game, None).found.unwrap()
    };
    let usual = of(&[20, 30, 40, 50, 60]);
    let with_outlier = of(&[20, 30, 40, 50, 6000]);
    assert!(usual.time.low_ms <= usual.time.high_ms);
    assert_eq!(usual.time, with_outlier.time, "the middle half doesn't reach the outlier");
    assert_eq!(usual.cost, with_outlier.cost);
    assert!(with_outlier.time.high_ms < 6000 * MIN);
    // Below five builds the same outlier is the top of the range: it is all there is to go on.
    let four = of(&[20, 30, 40, 6000]);
    assert!(four.time.high_ms > usual.time.high_ms);
}

#[test]
fn builds_that_reported_no_cost_give_time_but_not_cost() {
    let none = history(vec![build(MadeKind::Fresh, None, 10, None), build(MadeKind::Fresh, None, 20, None)]).estimate(MadeKind::Fresh, None).found.unwrap();
    assert_eq!(none.builds, 2);
    assert_eq!((none.cost, none.cost_kind, none.cost_builds), (None, None, 0));

    let some = history(vec![build(MadeKind::Fresh, None, 10, None), build(MadeKind::Fresh, None, 20, Some(1.0)), build(MadeKind::Fresh, None, 30, Some(3.0))])
        .estimate(MadeKind::Fresh, None)
        .found
        .unwrap();
    assert!(some.cost.is_some());
    assert!(some.cost_builds < some.builds, "the cost rests only on the builds that reported one");
}

#[test]
fn a_build_sums_its_rounds_and_needs_one_that_ran_to_its_check() {
    let failed = [round(0, 10, RoundEnd::Failed { why: "no".into() }, Some((1.0, true))), round(MIN * 20, 5, RoundEnd::Stopped, None)];
    assert!(PastBuild::of(MadeKind::App, None, &failed).is_none(), "nothing ran to its check");
    let mut rounds = failed.to_vec();
    rounds.push(round(MIN * 40, 20, RoundEnd::Checked, Some((2.0, true))));
    let b = PastBuild::of(MadeKind::App, Some(" Claude Code "), &rounds).unwrap();
    assert!(b.time_ms > 20 * MIN, "every round's time counts, the failed one's too");
    assert!(b.cost_usd.unwrap() > 2.0, "the cost of every round that reported one");
    assert_eq!(b.builder.as_deref(), Some("Claude Code"));
    assert!(PastBuild::of(MadeKind::App, Some("  "), &rounds).unwrap().builder.is_none(), "a blank name is no builder");
}

#[test]
fn whether_a_cost_was_billed_or_estimated_is_carried_through() {
    let kind_of = |rounds: &[RoundRecord]| {
        let b = PastBuild::of(MadeKind::Website, None, rounds).unwrap();
        history(vec![b]).estimate(MadeKind::Website, None).found.unwrap().cost_kind
    };
    assert_eq!(kind_of(&[round(0, 10, RoundEnd::Checked, Some((1.0, true)))]), Some(CostKind::Estimate));
    assert_eq!(kind_of(&[round(0, 10, RoundEnd::Checked, Some((1.0, false)))]), Some(CostKind::Billed));
    assert_eq!(
        kind_of(&[round(0, 10, RoundEnd::Checked, Some((1.0, false))), round(MIN * 20, 10, RoundEnd::Checked, Some((1.0, true)))]),
        Some(CostKind::PartEstimate)
    );
    assert_eq!(kind_of(&[round(0, 10, RoundEnd::Checked, None)]), None);
}

#[test]
fn no_history_is_no_estimate_with_its_reason() {
    let empty = History::default().estimate(MadeKind::Website, Some("Claude Code"));
    assert!(empty.found.is_none());
    assert_eq!(empty.none_reason, Some(NoneReason::NoProjects));
    let unfinished = History { projects_read: 3, ..History::default() }.estimate(MadeKind::Website, None);
    assert!(unfinished.found.is_none());
    assert_eq!(unfinished.none_reason, Some(NoneReason::NoFinishedBuilds));
    let found = history(vec![build(MadeKind::Game, None, 5, None)]).estimate(MadeKind::Website, None);
    assert!(found.found.is_some() && found.none_reason.is_none());
}

fn project(dir: &std::path::Path, name: &str, target: TargetRef) -> Workspace {
    Workspace::create(dir, name, "Make something", target).unwrap()
}

fn finished(ws: &Workspace, minutes: u64) {
    rounds::record(&ws.root, round(0, minutes, RoundEnd::Checked, Some((1.0, true)))).unwrap();
}

#[test]
fn unreadable_round_records_are_skipped_and_counted() {
    let dir = tempfile::tempdir().unwrap();
    let good = project(dir.path(), "Good", TargetRef::None);
    finished(&good, 30);
    let garbage = project(dir.path(), "Garbage", TargetRef::None);
    std::fs::write(garbage.root.join(rounds::ROUNDS_FILE), b"{ not json").unwrap();
    let newer = project(dir.path(), "Newer", TargetRef::None);
    std::fs::write(newer.root.join(rounds::ROUNDS_FILE), br#"{"version": 999, "next_round": 1, "rounds": []}"#).unwrap();
    let big = project(dir.path(), "Big", TargetRef::None);
    // Past rounds.json's size limit: refused by its length, before anything is read.
    std::fs::File::create(big.root.join(rounds::ROUNDS_FILE)).unwrap().set_len(64 * 1024 * 1024).unwrap();
    let none_yet = project(dir.path(), "Unbuilt", TargetRef::None);

    let h = History::gather(&[good, garbage, newer, big, none_yet]);
    assert_eq!(h.skipped, 3);
    assert_eq!(h.projects_read, 2, "a project with no rounds yet is read, not skipped");
    let e = h.estimate(MadeKind::Fresh, None);
    assert_eq!(e.found.unwrap().builds, 1, "the readable project still gives an estimate");
    assert_eq!(e.skipped, 3);
}

#[test]
fn only_the_first_projects_up_to_the_cap_are_read() {
    let dir = tempfile::tempdir().unwrap();
    let mut all: Vec<Workspace> = (0..MAX_PROJECTS).map(|i| project(dir.path(), &format!("Recent {i}"), TargetRef::None)).collect();
    // Past the cap (the oldest, in the order `Workspace::list_in` gives): their builds aren't read.
    for i in 0..2 {
        let old = project(dir.path(), &format!("Old {i}"), TargetRef::None);
        finished(&old, 30);
        all.push(old);
    }
    let h = History::gather(&all);
    assert_eq!(h.projects_read, MAX_PROJECTS);
    assert_eq!(h.left_out, 2);
    assert!(h.builds.is_empty(), "the builds past the cap weren't read");
    assert_eq!(h.estimate(MadeKind::Fresh, None).none_reason, Some(NoneReason::NoFinishedBuilds));
}

#[test]
fn a_projects_kind_comes_from_what_it_recorded() {
    let dir = tempfile::tempdir().unwrap();
    let mut ws = project(dir.path(), "Site", TargetRef::Website { url: "https://example.com".into() });
    assert_eq!(MadeKind::of(&ws.manifest), MadeKind::Website);
    ws.manifest.target = TargetRef::Local { path: dir.path().join("app.exe") };
    assert_eq!(MadeKind::of(&ws.manifest), MadeKind::App);
    ws.manifest.stack = craft_anything_engines::game::Builder::Godot.stack().to_string();
    assert_eq!(MadeKind::of(&ws.manifest), MadeKind::Game, "a game engine's stack makes it a game, whatever it recreates");
    ws.manifest.stack.clear();
    ws.manifest.target = TargetRef::None;
    assert_eq!(MadeKind::of(&ws.manifest), MadeKind::Fresh);
    ws.manifest.app_in_root = true;
    assert_eq!(MadeKind::of(&ws.manifest), MadeKind::Own);
}

#[test]
fn a_builds_builder_is_the_one_that_ran_most_of_its_rounds_else_the_projects() {
    let most = [by("Claude Code", 0), by("Claude Code", MIN * 20), by("Codex", MIN * 40)];
    assert_eq!(PastBuild::of(MadeKind::App, Some("Codex"), &most).unwrap().builder.as_deref(), Some("Claude Code"), "the rounds say who built it");
    let tie = [by("Claude Code", 0), by("Codex", MIN * 20)];
    assert_eq!(PastBuild::builder_of(&tie).as_deref(), Some("Codex"), "a tie goes to the one that ran the latest round");
    let before = [round(0, 10, RoundEnd::Checked, None)];
    assert_eq!(PastBuild::of(MadeKind::App, Some("Codex"), &before).unwrap().builder.as_deref(), Some("Codex"), "rounds from before: the project's choice");
    assert!(PastBuild::of(MadeKind::App, None, &before).unwrap().builder.is_none());
}

#[test]
fn a_build_left_on_automatic_counts_for_the_builder_that_ran_it() {
    let dir = tempfile::tempdir().unwrap();
    let ws = project(dir.path(), "Site", TargetRef::Website { url: "https://example.com".into() });
    assert!(ws.manifest.builder.is_none(), "Automatic: the project names no builder");
    rounds::record(&ws.root, by("Claude Code", 0)).unwrap();
    let e = History::gather(&[ws]).estimate(MadeKind::Website, Some("Claude Code"));
    assert_eq!(e.found.map(|f| f.basis), Some(Basis::KindAndBuilder));
}
