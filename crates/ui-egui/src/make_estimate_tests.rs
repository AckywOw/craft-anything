use super::*;
use craft_anything_engine::workspace::estimate::{CostSpan, NoneReason, TimeSpan};

const MIN: u64 = 60_000;

fn found(basis: Basis, builds: usize, cost: Option<(f64, f64, CostKind)>) -> Estimate {
    Estimate {
        found: Some(Found {
            basis,
            builds,
            time: TimeSpan { low_ms: 40 * MIN, high_ms: if builds == 1 { 40 * MIN } else { 80 * MIN } },
            cost_builds: if cost.is_some() { builds } else { 0 },
            cost: cost.map(|(low_usd, high_usd, _)| CostSpan { low_usd, high_usd }),
            cost_kind: cost.map(|c| c.2),
            unsplit_builds: 0,
        }),
        none_reason: None,
        projects_read: builds,
        skipped: 0,
        left_out: 0,
        limits: Vec::new(),
    }
}

fn has_digit(s: &str) -> bool {
    s.chars().any(|c| c.is_ascii_digit())
}

#[test]
fn with_history_the_line_gives_a_time_a_cost_and_its_basis() {
    let e = found(Basis::KindAndBuilder, 4, Some((1.5, 3.0, CostKind::Billed)));
    let Words::Found { time, cost, basis, .. } = words(&e, MadeKind::Website, Some("Claude Code")) else { panic!("history gives numbers") };
    assert!(has_digit(&time), "{time}");
    let Cost::Known { words, hover } = cost else { panic!("a reported cost is shown") };
    assert!(words.contains('$') && !words.contains("estimate"), "a billed cost isn't called an estimate: {words}");
    assert!(hover.is_none());
    assert!(basis.contains("website") && basis.contains("Claude Code") && basis.contains('4'), "it names what it rests on: {basis}");
}

#[test]
fn an_agents_cost_is_called_an_estimate_as_on_the_project_page() {
    let e = found(Basis::Kind, 3, Some((1.0, 2.0, CostKind::Estimate)));
    let Words::Found { cost: Cost::Known { words, hover }, .. } = words(&e, MadeKind::App, None) else { panic!() };
    assert!(words.contains("(estimate)"), "{words}");
    assert!(hover.is_some_and(|h| h.contains(usage::ESTIMATE_NOTE)), "the same note as the project's cost");
}

#[test]
fn without_a_reported_price_only_the_time_is_given() {
    let e = found(Basis::Kind, 2, None);
    let Words::Found { time, cost, .. } = words(&e, MadeKind::Game, None) else { panic!() };
    assert!(has_digit(&time));
    let Cost::Unknown(why) = cost else { panic!("no price: no cost") };
    assert!(!why.contains('$') && !has_digit(&why), "{why}");
}

#[test]
fn one_build_and_a_wider_basis_say_so() {
    let one = found(Basis::Kind, 1, Some((2.3, 2.3, CostKind::Billed)));
    let Words::Found { time, basis, .. } = words(&one, MadeKind::Website, None) else { panic!() };
    assert!(!time.contains('–'), "one build is one time, not a range: {time}");
    assert!(basis.contains("one earlier"), "{basis}");
    let any = found(Basis::Any, 3, None);
    let Words::Found { basis, .. } = words(&any, MadeKind::Website, Some("Claude Code")) else { panic!() };
    assert!(!basis.contains("website") && basis.contains("other kinds"), "builds of other kinds aren't called websites: {basis}");
}

/// What the records can't tell apart is said with the estimate: the time always includes waiting
/// for the person, and builds recorded before requests were kept apart may include later ones.
#[test]
fn the_estimate_says_what_its_records_cant_tell_apart() {
    let notes = |e: &Estimate| match words(e, MadeKind::Website, None) {
        Words::Found { notes, .. } => notes,
        Words::None(line) => panic!("{line}"),
    };
    let split = notes(&found(Basis::Kind, 3, None));
    assert!(split.iter().any(|n| n.contains("wait for your answers")), "{split:?}");
    let mut mixed = found(Basis::Kind, 3, None);
    if let Some(f) = mixed.found.as_mut() {
        f.unsplit_builds = 2;
    }
    let mixed = notes(&mixed);
    assert!(mixed.len() > split.len() && mixed.iter().any(|n| n.contains('2') && n.contains("later requests")), "{mixed:?}");
}

#[test]
fn with_no_history_one_line_and_no_number() {
    let e = Estimate { found: None, none_reason: Some(NoneReason::NoProjects), projects_read: 0, skipped: 0, left_out: 0, limits: Vec::new() };
    let Words::None(line) = words(&e, MadeKind::Website, Some("Claude Code")) else { panic!("no history gives no numbers") };
    assert!(!has_digit(&line) && !line.contains('$'), "{line}");
}

#[test]
fn the_limits_line_names_the_rounds_and_the_spending_limit() {
    let with = limits_words(7, Some(5.0));
    assert!(with.contains('7') && with.contains("$5.00"), "{with}");
    let without = limits_words(7, None);
    assert!(!without.contains('$'), "{without}");
    assert_ne!(limits_words(1, None), limits_words(2, None));
}

#[test]
fn the_kind_follows_the_draft() {
    let kinds = craft_anything_ai::rebuild::KindRegistry::built_in();
    let fresh = MakeDraft { request: "A recipe box".into(), ..Default::default() };
    let website = MakeDraft { url: "example.com".into(), ..fresh.clone() };
    let own = MakeDraft { mine: true, ..fresh.clone() };
    let kind = |d: &MakeDraft| draft_kind(&kinds, d);
    assert_eq!(kind(&fresh), MadeKind::Fresh);
    assert_eq!(kind(&website), MadeKind::Website);
    assert_eq!(kind(&own), MadeKind::Own);
    assert_ne!(kind(&website), kind(&fresh));
}

#[test]
fn only_the_newest_requests_answer_is_kept() {
    let mut me = MakeEstimate::default();
    let asked = Asked { kind: MadeKind::Website, builder: None };
    (me.asked, me.job) = (Some(asked.clone()), Some(2));
    me.done(1, Ok(serde_json::to_value(found(Basis::Kind, 2, None)).unwrap()));
    assert!(me.answer_for(&asked).is_none() && me.asking(), "an older request's answer is dropped");
    me.done(2, Ok(serde_json::to_value(found(Basis::Kind, 2, None)).unwrap()));
    assert!(matches!(me.answer_for(&asked), Some(Ok(_))));
    assert!(me.answer_for(&Asked { kind: MadeKind::Game, builder: None }).is_none(), "not shown for another choice");
}

#[test]
fn the_builder_is_named_only_when_the_estimate_rests_on_its_builds() {
    let basis_for = |b: Basis| match words(&found(b, 3, None), MadeKind::Website, Some("Claude Code")) {
        Words::Found { basis, .. } => basis,
        Words::None(line) => panic!("{line}"),
    };
    assert!(basis_for(Basis::KindAndBuilder).contains("Claude Code"));
    for wider in [Basis::Kind, Basis::Any] {
        let basis = basis_for(wider);
        assert!(!basis.contains("Claude Code"), "these builds weren't all by it: {basis}");
    }
}
