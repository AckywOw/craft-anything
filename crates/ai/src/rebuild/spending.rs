//! The spending limit on builds billed to an API key (#399): before each builder turn, what API
//! keys were billed for the project's builds (`usage.json`'s `api_billed_usd`) is held against the
//! project's `build_budget_usd`. Subscription and local-model builds never count and are never
//! stopped by it. With a limit set, a cost that can't be known never counts as money left.

use crate::{AgentEvent, BackendConfig, Billing, billing_of};
use craft_anything_engine::tools::project_tools::{BUILD_BUDGET_TOOL, USAGE_RESET_TOOL};
use craft_anything_engine::workspace::{USAGE_FILE, UsageRead};
use craft_anything_evidence::{ErrorCode, ToolError};
use std::path::Path;

/// What the run knows about its builder's spending beside `usage.json`.
#[derive(Debug, Default)]
pub(super) struct SpendWatch {
    /// The builder is billed to an API key: only then does the limit hold it.
    pub key_billed: bool,
    /// A finished builder turn on the key reported no price or no usage, so what it cost isn't known.
    pub unaccounted: bool,
    /// Whether any report since it was last cleared left its cost unknown (see
    /// [`turn_unaccounted`]), whichever conversation it was. A builder turn clears it before it
    /// starts and reads it after, so its automatic retries count and other turns' reports don't.
    pub last_turn_unaccounted: bool,
}

/// Whether a builder on `config` is billed to an API key (our own loop on a paid service). A
/// coding agent's own sign-in reports its cost as an estimate, which isn't what a key was billed.
pub(super) fn key_billed(config: &BackendConfig) -> bool {
    billing_of(config) == Billing::ApiKey
}

/// A finished turn whose cost a key was billed isn't in usage.json: its report has no price, a
/// price that is only an estimate, tokens it couldn't count or no use at all, or the record of it
/// couldn't be saved (`recorded` false), which leaves usage.json at the figure before it.
pub(super) fn turn_unaccounted(e: &AgentEvent, recorded: bool) -> bool {
    match e {
        AgentEvent::TurnDone { input_tokens, output_tokens, tokens_unknown, cost_usd, cost_is_estimate, .. } => {
            !recorded
                || *tokens_unknown
                || *cost_is_estimate
                || !cost_usd.is_some_and(|c| c.is_finite() && c >= 0.0)
                || (*input_tokens == 0 && *output_tokens == 0)
        }
        _ => false,
    }
}

/// What the limit says before a builder turn.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Spend {
    Go,
    /// API keys were billed the limit or more.
    Reached {
        limit: f64,
        billed: f64,
    },
    /// The last finished turn's cost isn't known.
    UnknownTurn {
        limit: f64,
    },
    /// `usage.json` can't be read, so what was billed isn't known.
    Unreadable {
        limit: f64,
    },
}

/// The decision before a builder turn, from the project's limit (none: no limit), its usage record
/// and what the run saw.
pub(super) fn before_turn(limit: Option<f64>, usage: UsageRead, watch: &SpendWatch) -> Spend {
    let Some(limit) = limit else { return Spend::Go };
    if !watch.key_billed {
        return Spend::Go;
    }
    if watch.unaccounted {
        return Spend::UnknownTurn { limit };
    }
    match usage.known() {
        None => Spend::Unreadable { limit },
        Some(u) if u.api_billed_usd + 1e-9 >= limit => Spend::Reached { limit, billed: u.api_billed_usd },
        Some(_) => Spend::Go,
    }
}

/// The most the tool takes, so a raise from the card is one it would accept.
const MAX_LIMIT: f64 = 10_000.0;

/// What raising the limit from the card sets it to: what was billed plus as much again as the
/// limit (at least $5), in whole cents. None when the most the tool takes leaves no room past what
/// was billed: a raise there would change nothing.
pub(super) fn raised(limit: f64, billed: f64) -> Option<f64> {
    let next = billed.max(limit) + limit.max(5.0);
    let to = ((next * 100.0).ceil() / 100.0).min(MAX_LIMIT);
    (to > billed && to > limit).then_some(to)
}

fn usd(x: f64) -> String {
    format!("${x:.2}")
}

impl Spend {
    /// The approval card's title (an action the person allows) and detail.
    pub(super) fn card(&self) -> (String, String) {
        match *self {
            Spend::Go => (String::new(), String::new()),
            Spend::Reached { limit, billed } => (
                format!("Keep building past this project's {} spending limit", usd(limit)),
                match raised(limit, billed) {
                    Some(to) => format!(
                        "API keys have been billed {} for this project's builds. Allow to raise the limit to {} and carry on; don't allow to stop the build here.",
                        usd(billed),
                        usd(to)
                    ),
                    None => format!(
                        "API keys have been billed {} for this project's builds, and the limit can't be raised further. Allow to carry on for one more turn, with the limit as it is; don't allow to stop the build here.",
                        usd(billed)
                    ),
                },
            ),
            Spend::UnknownTurn { limit } => (
                "Keep building though the last turn's cost isn't known".to_string(),
                format!(
                    "This project has a {} spending limit, but the builder's AI reported no price or no usage for its last turn, so it can't be counted. Allow to carry on; don't allow to stop the build here.",
                    usd(limit)
                ),
            ),
            Spend::Unreadable { limit } => (
                "Keep building though this project's spending can't be read".to_string(),
                format!(
                    "{USAGE_FILE} can't be read, so what API keys were billed against this project's {} spending limit isn't known. Allow to carry on for one more turn; don't allow to stop the build here.",
                    usd(limit)
                ),
            ),
        }
    }

    /// Why the build stopped (under Auto mode, or when the person didn't allow it), and how to
    /// carry on.
    pub(super) fn stopped(&self, project: &Path) -> ToolError {
        let cli = BUILD_BUDGET_TOOL.replace('_', "-");
        let raise = |to: Option<f64>| match to {
            Some(to) => format!(
                "To raise the limit: craft-anything-cli {cli} --project \"{}\" --budget-usd {to}, then press Try again. Builds on a subscription or a model on your own computer don't count against it.",
                project.display()
            ),
            None => format!(
                "The limit can't be raised further. To remove it: craft-anything-cli {cli} --project \"{}\" --no-limit, then press Try again. Builds on a subscription or a model on your own computer don't count against it.",
                project.display()
            ),
        };
        match *self {
            Spend::Go => ToolError::internal("the spending limit stopped a build it allowed"),
            Spend::Reached { limit, billed } => ToolError::new(
                ErrorCode::OverLimit,
                format!("The build stopped at this project's {} spending limit: API keys have been billed {} for its builds.", usd(limit), usd(billed)),
            )
            .with_remediation(raise(raised(limit, billed))),
            Spend::UnknownTurn { limit } => ToolError::new(
                ErrorCode::OverLimit,
                format!(
                    "The build stopped: the builder's AI reported no price or no usage for its last turn, so what is left of this project's {} spending limit isn't known.",
                    usd(limit)
                ),
            )
            .with_remediation("Press Try again to carry on anyway (that turn isn't counted), or choose an AI whose price Craft Anything knows."),
            Spend::Unreadable { limit } => ToolError::new(
                ErrorCode::OverLimit,
                format!(
                    "The build stopped: {USAGE_FILE} can't be read, so what API keys were billed against this project's {} spending limit isn't known.",
                    usd(limit)
                ),
            )
            .with_remediation(format!("Set it aside and start counting again with {USAGE_RESET_TOOL} (the project screen offers it too), then press Try again.")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use craft_anything_engine::workspace::ProjectUsage;

    fn billed(usd: f64) -> UsageRead {
        UsageRead::Known(ProjectUsage { api_billed_usd: usd, cost_usd: usd, priced: true, ..ProjectUsage::default() })
    }

    /// #399: only what API keys were billed counts, at or past the limit; a subscription or
    /// local build is never stopped, and with no limit nothing stops.
    #[test]
    fn a_key_billed_build_stops_at_its_limit_and_nothing_else_does() {
        let key = SpendWatch { key_billed: true, ..SpendWatch::default() };
        let plan = SpendWatch::default();
        assert_eq!(before_turn(Some(10.0), billed(4.0), &key), Spend::Go, "under the limit");
        assert!(matches!(before_turn(Some(10.0), billed(10.0), &key), Spend::Reached { .. }), "at the limit");
        assert!(matches!(before_turn(Some(10.0), billed(12.0), &key), Spend::Reached { .. }), "past it");
        // A subscription's estimate is in cost_usd only, and a plan's build isn't held by the limit.
        let estimated = UsageRead::Known(ProjectUsage { cost_usd: 50.0, priced: true, ..ProjectUsage::default() });
        assert_eq!(before_turn(Some(10.0), estimated, &key), Spend::Go, "an estimate isn't money billed");
        assert_eq!(before_turn(Some(10.0), billed(50.0), &plan), Spend::Go, "a build not on a key is never stopped");
        assert_eq!(before_turn(None, billed(50.0), &key), Spend::Go, "no limit");
    }

    /// With a limit set, a cost that isn't known never counts as money left.
    #[test]
    fn an_unknown_cost_stops_a_key_billed_build() {
        let key = SpendWatch { key_billed: true, ..SpendWatch::default() };
        assert!(matches!(before_turn(Some(10.0), UsageRead::Unreadable, &key), Spend::Unreadable { .. }));
        let unpriced = SpendWatch { key_billed: true, unaccounted: true, ..SpendWatch::default() };
        assert!(matches!(before_turn(Some(10.0), billed(0.0), &unpriced), Spend::UnknownTurn { .. }));
        let done = |input, cost| AgentEvent::TurnDone {
            backend: "x".into(),
            input_tokens: input,
            output_tokens: 5,
            tokens_unknown: false,
            cost_usd: cost,
            cost_is_estimate: false,
        };
        assert!(!turn_unaccounted(&done(100, Some(0.01)), true), "a priced turn counts");
        assert!(turn_unaccounted(&done(100, None), true), "no price");
        assert!(turn_unaccounted(&done(100, Some(2.0)), false), "a priced turn whose record couldn't be saved isn't counted");
        let silent = AgentEvent::TurnDone {
            backend: "x".into(),
            input_tokens: 0,
            output_tokens: 0,
            tokens_unknown: false,
            cost_usd: Some(0.0),
            cost_is_estimate: false,
        };
        assert!(turn_unaccounted(&silent, true), "no use reported");
    }

    /// A raise from the card clears what was billed, so the next turn isn't stopped at once. At
    /// the most the tool takes, no raise is promised, and the stop says how to remove the limit.
    #[test]
    fn a_raise_from_the_card_leaves_room() {
        for (limit, spent) in [(10.0, 10.0), (10.0, 31.5), (0.0, 0.0)] {
            let to = raised(limit, spent).unwrap();
            assert!(to > spent && to > limit, "{limit} {spent} → {to}");
        }
        let capped = Spend::Reached { limit: MAX_LIMIT, billed: MAX_LIMIT };
        assert_eq!(raised(MAX_LIMIT, MAX_LIMIT), None);
        let (_, detail) = capped.card();
        assert!(detail.contains("one more turn") && !detail.contains("raise the limit to"), "{detail}");
        let fix = capped.stopped(Path::new("p")).remediation.unwrap_or_default();
        assert!(fix.contains("--no-limit") && !fix.contains("--budget-usd"), "{fix}");
    }
}
