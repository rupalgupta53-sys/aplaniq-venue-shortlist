//! Hard-requirement evaluation.
//!
//! Every check returns `Pass`, `Fail` (a confirmed failure) or `Unknown` (not
//! enough information), each with the evidence behind it. A venue is then
//! classified:
//!
//! - any `Fail`    -> `Rejected`
//! - else any `Unknown` -> `NeedsConfirmation`
//! - else          -> `Eligible`
//!
//! Nothing here looks at scores: ranking happens later and only sees venues
//! that were not rejected.

use crate::format::{eur as money, eur_near};
use crate::models::*;
use crate::normalize::{estimate_cost, PROVISIONAL_YEAR};

/// What the client needs, with the provisional values from the brief.
#[derive(Debug, Clone, PartialEq)]
pub struct Requirements {
    pub headcount: u32,
    pub min_breakouts: u32,
    pub budget_eur: f64,
    /// Assumed VAT ceiling for quotes that exclude VAT. Not verified tax advice.
    pub vat_ceiling: f64,
    pub budget_scope: BudgetScope,
}

impl Default for Requirements {
    fn default() -> Self {
        Requirements {
            headcount: 120,
            min_breakouts: 3,
            budget_eur: 15_000.0,
            vat_ceiling: 0.21,
            budget_scope: BudgetScope::AllIn,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum BudgetScope {
    /// The €15,000 is the whole event: unknown mandatory catering needs confirmation.
    AllIn,
    /// Only the venue is assessed (`--catering-separate`). Never claims the all-in budget.
    VenueOnly,
}

impl BudgetScope {
    pub fn label(self) -> &'static str {
        match self {
            BudgetScope::AllIn => "all-in budget (provisional)",
            BudgetScope::VenueOnly => "venue-only budget assessment (catering not assessed)",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum CheckId {
    Capacity,
    Breakouts,
    Accessibility,
    Wifi,
    Availability,
    Connectivity,
    Budget,
}

impl CheckId {
    pub fn label(self) -> &'static str {
        match self {
            CheckId::Capacity => "seated plenary capacity",
            CheckId::Breakouts => "breakout rooms",
            CheckId::Accessibility => "wheelchair accessibility",
            CheckId::Wifi => "Wi-Fi",
            CheckId::Availability => "availability",
            CheckId::Connectivity => "train connectivity",
            CheckId::Budget => "budget",
        }
    }
}

/// Outcome of one check; the string is the evidence for it.
#[derive(Debug, Clone, PartialEq)]
pub enum Check {
    Pass(String),
    /// Confirmed failure.
    Fail(String),
    /// Not enough information to pass or fail.
    Unknown(String),
}

#[derive(Debug, Clone, PartialEq)]
pub struct CheckResult {
    pub id: CheckId,
    pub check: Check,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Eligible,
    NeedsConfirmation,
    Rejected,
}

#[derive(Debug, Clone)]
pub struct Evaluation<'a> {
    pub venue: &'a Venue,
    pub scope: BudgetScope,
    /// Venue-only cost at the required headcount (`Estimate::Uncertain` and
    /// `Unavailable` carry why no total exists).
    pub estimate: Estimate,
    /// One result per check, in `CheckId` order.
    pub results: Vec<CheckResult>,
    pub outcome: Outcome,
    /// Non-blocking notes the planner should see.
    pub warnings: Vec<String>,
}

impl Evaluation<'_> {
    pub fn check(&self, id: CheckId) -> &Check {
        &self
            .results
            .iter()
            .find(|r| r.id == id)
            .expect("every check is always evaluated")
            .check
    }

    /// All confirmed failures (reasons for rejection).
    pub fn failures(&self) -> Vec<(CheckId, &str)> {
        self.collect(|c| match c {
            Check::Fail(why) => Some(why),
            _ => None,
        })
    }

    /// All open questions (reasons for needing confirmation). A rejected venue
    /// can have these too; they are kept.
    pub fn unknowns(&self) -> Vec<(CheckId, &str)> {
        self.collect(|c| match c {
            Check::Unknown(why) => Some(why),
            _ => None,
        })
    }

    fn collect<'s>(&'s self, pick: fn(&'s Check) -> Option<&'s String>) -> Vec<(CheckId, &'s str)> {
        self.results
            .iter()
            .filter_map(|r| pick(&r.check).map(|why| (r.id, why.as_str())))
            .collect()
    }
}

/// Fail beats Unknown beats Pass.
pub fn classify(results: &[CheckResult]) -> Outcome {
    if results.iter().any(|r| matches!(r.check, Check::Fail(_))) {
        Outcome::Rejected
    } else if results.iter().any(|r| matches!(r.check, Check::Unknown(_))) {
        Outcome::NeedsConfirmation
    } else {
        Outcome::Eligible
    }
}

// ---- evaluation ---------------------------------------------------------------

/// Evaluates every venue, in input order.
pub fn evaluate_all<'a>(venues: &'a [Venue], req: &Requirements) -> Vec<Evaluation<'a>> {
    let mut evaluations: Vec<Evaluation<'a>> = venues.iter().map(|v| evaluate(v, req)).collect();
    for evaluation in &mut evaluations {
        evaluation
            .warnings
            .extend(duplicate_context(evaluation.venue, venues));
    }
    evaluations
}

pub fn evaluate<'a>(venue: &'a Venue, req: &Requirements) -> Evaluation<'a> {
    let estimate = estimate_cost(&venue.pricing, req.headcount, req.vat_ceiling);
    let stale = venue.staleness.as_ref();

    let results = vec![
        CheckResult {
            id: CheckId::Capacity,
            check: check_capacity(&venue.capacity, req),
        },
        CheckResult {
            id: CheckId::Breakouts,
            check: check_breakouts(&venue.breakouts, req),
        },
        CheckResult {
            id: CheckId::Accessibility,
            check: check_accessibility(
                &venue.accessibility,
                &venue.raw_text("wheelchair_accessible"),
            ),
        },
        CheckResult {
            id: CheckId::Wifi,
            check: check_wifi(&venue.wifi),
        },
        CheckResult {
            id: CheckId::Availability,
            check: downgrade_if_stale(
                check_availability(&venue.availability),
                stale,
                Fact::Availability,
            ),
        },
        CheckResult {
            id: CheckId::Connectivity,
            check: check_connectivity(&venue.location),
        },
        CheckResult {
            id: CheckId::Budget,
            check: downgrade_if_stale(
                check_budget(&venue.pricing, &estimate, req),
                stale,
                Fact::Price,
            ),
        },
    ];

    let outcome = classify(&results);
    Evaluation {
        venue,
        scope: req.budget_scope,
        warnings: collect_warnings(venue, req),
        estimate,
        results,
        outcome,
    }
}

// ---- individual checks ----------------------------------------------------------

fn range_text(min: u32, max: u32) -> String {
    if min == max {
        min.to_string()
    } else {
        format!("{min}-{max}")
    }
}

/// Seated plenary capacity. Standing and cabaret figures never count.
pub fn check_capacity(capacity: &Capacity, req: &Requirements) -> Check {
    let target = req.headcount;
    let standing = capacity
        .standing
        .map(|s| format!(" (standing capacity {s} is not counted)"))
        .unwrap_or_default();

    match &capacity.seated {
        Seated::Unknown(why) => Check::Unknown(format!(
            "seated plenary capacity not established: {why}{standing}"
        )),
        Seated::Known { min, max } => {
            let range = range_text(*min, *max);
            if *min >= target {
                let basis = match capacity.basis {
                    CapacityBasis::Theatre => " (theatre)",
                    CapacityBasis::Seated => " (seated)",
                    CapacityBasis::NotStated => {
                        " (configuration not stated; provisionally treated as seated)"
                    }
                };
                Check::Pass(format!(
                    "seated plenary capacity {range} meets the required {target}{basis}"
                ))
            } else if *max < target {
                Check::Fail(format!(
                    "seated plenary capacity {range} is below the required {target}{standing}"
                ))
            } else {
                Check::Unknown(format!(
                    "seated plenary capacity {range} straddles the required {target}; confirm \
                     the seated figure"
                ))
            }
        }
    }
}

pub fn check_breakouts(breakouts: &Breakouts, req: &Requirements) -> Check {
    let needed = req.min_breakouts;
    match breakouts {
        Breakouts::Unknown(why) => Check::Unknown(format!("breakout rooms not established: {why}")),
        Breakouts::Known { min, max, note } => {
            let range = range_text(*min, *max);
            let note = note
                .as_ref()
                .map(|n| format!(" ('{n}')"))
                .unwrap_or_default();
            if *min >= needed {
                Check::Pass(format!("{range} breakout rooms (need {needed}){note}"))
            } else if *max < needed {
                Check::Fail(format!(
                    "only {range} breakout rooms, {needed} needed{note}"
                ))
            } else {
                Check::Unknown(format!(
                    "{range} breakout rooms: unclear whether {needed} usable rooms exist{note}"
                ))
            }
        }
    }
}

/// Access must hold for every required space (plenary and all breakouts).
/// `source` is the listing's own value, quoted in the evidence.
pub fn check_accessibility(accessibility: &Accessibility, source: &str) -> Check {
    match accessibility {
        Accessibility::Confirmed => Check::Pass(format!(
            "provisionally accessible: the listing says '{source}'; room-level accessibility \
             (plenary and each breakout) has not been independently verified"
        )),
        Accessibility::Failed(why) => Check::Fail(format!(
            "not wheelchair accessible across all required spaces: {why}"
        )),
        Accessibility::Partial(why) => Check::Unknown(format!(
            "accessibility of all required spaces (plenary and breakouts) is not confirmed: {why}"
        )),
        Accessibility::Unknown(why) => {
            Check::Unknown(format!("wheelchair accessibility not confirmed: {why}"))
        }
    }
}

pub fn check_wifi(wifi: &Wifi) -> Check {
    let detail = wifi.describe();
    match wifi.verdict {
        // A bare rating such as "good" is a claim, not evidence of reliability.
        WifiVerdict::Acceptable if wifi.confidence == Confidence::Low => Check::Unknown(format!(
            "Wi-Fi is supported only by a general statement, which does not establish \
             reliability ({detail})"
        )),
        WifiVerdict::Acceptable => Check::Pass(format!("Wi-Fi evidence is positive ({detail})")),
        WifiVerdict::Poor => Check::Fail(format!("Wi-Fi reported weak or unreliable ({detail})")),
        WifiVerdict::Unclear => {
            Check::Unknown(format!("Wi-Fi reliability not evidenced ({detail})"))
        }
    }
}

/// General March availability only; never proves a specific date.
pub fn check_availability(availability: &Availability) -> Check {
    match availability {
        Availability::Open(days) => {
            let who = match (days.tuesday, days.thursday) {
                (true, true) => "Tuesday and Thursday",
                (true, false) => "Tuesday only",
                _ => "Thursday only",
            };
            let caveat = days
                .qualifier
                .as_ref()
                .map(|q| format!("; caveat in listing: '{q}'"))
                .unwrap_or_default();
            Check::Pass(format!(
                "listed as open on {who} in March {PROVISIONAL_YEAR} (provisional year; general \
                 availability, exact date to be confirmed){caveat}"
            ))
        }
        Availability::Unavailable(why) => Check::Fail(format!("not available in March: {why}")),
        Availability::Unknown(why) => {
            Check::Unknown(format!("availability not established: {why}"))
        }
    }
}

/// Train connectivity. Walking distance only affects ranking: there is no
/// walking limit, so this check never fails. It is Unknown when the dataset
/// gives no usable station or walking information.
pub fn check_connectivity(location: &Location) -> Check {
    let Some(station) = &location.station else {
        return Check::Unknown("no nearest station listed".to_string());
    };
    match location.walk {
        Walk::Minutes { minutes, approx } => {
            let about = if approx { "about " } else { "" };
            Check::Pass(format!(
                "{station}, {about}{minutes} min walk (walking distance affects ranking only; \
                 no walking limit applies)"
            ))
        }
        Walk::Unknown => Check::Unknown(format!(
            "nearest station {station}, but the walk or onward transport is not stated"
        )),
    }
}

fn catering_reason(catering: &Catering) -> String {
    match catering {
        Catering::Included => "catering is included".to_string(),
        Catering::NotIncluded => {
            "catering is not included in the quote and no catering price is listed".to_string()
        }
        Catering::Partial => "catering is only partly included".to_string(),
        Catering::MandatoryExtra(note) => {
            format!("catering is mandatory and extra, with no structured price ('{note}')")
        }
        Catering::Conflicting(note) => format!("catering status is contradictory ({note})"),
        Catering::Unknown(why) => format!("catering status unknown ({why})"),
    }
}

/// Provisional budget. Unknown costs are never zero; a failure needs the
/// lowest plausible cost to exceed the budget.
pub fn check_budget(pricing: &Pricing, estimate: &Estimate, req: &Requirements) -> Check {
    let budget = req.budget_eur;
    match estimate {
        Estimate::Unavailable(why) => Check::Unknown(format!("cost cannot be established: {why}")),
        Estimate::Uncertain(uncertain) => {
            if uncertain.quoted > budget {
                Check::Fail(format!(
                    "a single half-day unit already costs {} as quoted, above the {} budget",
                    eur_near(uncertain.quoted, budget),
                    money(budget)
                ))
            } else {
                Check::Unknown(uncertain.reason.clone())
            }
        }
        Estimate::Known(cost) => {
            if cost.low > budget {
                return Check::Fail(format!(
                    "venue cost of at least {} (as quoted) exceeds the provisional {} budget",
                    eur_near(cost.low, budget),
                    money(budget)
                ));
            }
            let vat_dependent = || {
                Check::Unknown(format!(
                    "venue cost is {} as quoted but {} with the assumed VAT ceiling; the budget \
                     outcome depends on the VAT treatment",
                    eur_near(cost.low, budget),
                    eur_near(cost.high, budget)
                ))
            };
            match req.budget_scope {
                BudgetScope::AllIn => {
                    if pricing.catering != Catering::Included {
                        Check::Unknown(format!(
                            "total event cost not established: {}; venue-only cost is {}-{}",
                            catering_reason(&pricing.catering),
                            eur_near(cost.low, budget),
                            eur_near(cost.high, budget)
                        ))
                    } else if cost.high <= budget {
                        Check::Pass(format!(
                            "total event cost up to {} (catering included in the quote, VAT at \
                             the assumed ceiling) is within the provisional {} all-in budget",
                            eur_near(cost.high, budget),
                            money(budget)
                        ))
                    } else {
                        vat_dependent()
                    }
                }
                BudgetScope::VenueOnly => {
                    if cost.high <= budget {
                        Check::Pass(format!(
                            "venue cost up to {} is within {} (venue-only assessment: catering is \
                             not part of it, so the all-in budget is not assessed)",
                            eur_near(cost.high, budget),
                            money(budget)
                        ))
                    } else {
                        vat_dependent()
                    }
                }
            }
        }
    }
}

/// A stale fact cannot confirm or refute a requirement that depends on it:
/// Pass and Fail both become Unknown. Other checks are untouched.
fn downgrade_if_stale(check: Check, stale: Option<&Staleness>, fact: Fact) -> Check {
    let Some(stale) = stale.filter(|s| s.facts.contains(&fact)) else {
        return check;
    };
    let label = match fact {
        Fact::Price => "price",
        Fact::Availability => "availability",
    };
    match check {
        Check::Unknown(_) => check,
        Check::Pass(why) | Check::Fail(why) => Check::Unknown(format!(
            "{why} - but this rests on a stale {label} (listing from {}: '{}'); revalidate",
            stale.year, stale.evidence
        )),
    }
}

// ---- warnings -------------------------------------------------------------------

fn collect_warnings(venue: &Venue, req: &Requirements) -> Vec<String> {
    let mut warnings = venue.warnings.clone();

    for other in &venue.duplicates {
        warnings.push(format!(
            "possible duplicate of {other}: flagged for manual review; the two records share no \
             information"
        ));
    }
    if let Some(stale) = &venue.staleness {
        let facts: Vec<&str> = stale
            .facts
            .iter()
            .map(|f| match f {
                Fact::Price => "price",
                Fact::Availability => "availability",
            })
            .collect();
        warnings.push(format!(
            "stale information ({}) from {}: '{}'; revalidate, other fields are unaffected",
            facts.join(" and "),
            stale.year,
            stale.evidence
        ));
    }

    let pricing = &venue.pricing;
    match &pricing.catering {
        Catering::MandatoryExtra(note) => warnings.push(format!(
            "mandatory catering is not in the quoted price and has no structured price: '{note}'"
        )),
        Catering::Conflicting(note) => {
            warnings.push(format!("catering information is contradictory: {note}"))
        }
        Catering::Partial => warnings.push("catering is only partly included".to_string()),
        Catering::NotIncluded | Catering::Unknown(_) | Catering::Included => {}
    }
    if let (Some(note), false) = (
        &pricing.catering_note,
        matches!(
            pricing.catering,
            Catering::MandatoryExtra(_) | Catering::Conflicting(_)
        ),
    ) {
        warnings.push(format!("catering note: '{note}'"));
    }
    warnings.extend(pricing.assumptions.iter().cloned());
    if req.budget_scope == BudgetScope::VenueOnly {
        warnings.push("budget assessed as venue-only: catering costs are not assessed".to_string());
    }

    match venue.location.class {
        StationClass::FarForOtherHalf => warnings.push(
            "far from one half of the group (Amsterdam/Eindhoven): travel inconvenience affects \
             ranking"
                .to_string(),
        ),
        StationClass::OtherCity => warnings.push(
            "outside Utrecht: train time from Amsterdam/Eindhoven is not in the dataset"
                .to_string(),
        ),
        _ => {}
    }
    warnings
}

/// For a possible duplicate, report the other record's *known problems* where
/// this record has nothing evidenced, so the planner checks them. Nothing is
/// copied across: this record's own values stay as they are.
fn duplicate_context(venue: &Venue, all: &[Venue]) -> Vec<String> {
    let mut notes = Vec::new();
    for other in all.iter().filter(|o| venue.duplicates.contains(&o.id)) {
        if other.wifi.verdict == WifiVerdict::Poor && venue.wifi.verdict == WifiVerdict::Unclear {
            notes.push(format!(
                "{} reports poor Wi-Fi ('{}') and may be the same venue; this record's Wi-Fi is \
                 not evidenced - verify, nothing is inferred",
                other.id,
                other.raw_text("wifi")
            ));
        }
        if other.daylight == Daylight::No && venue.daylight == Daylight::Unknown {
            notes.push(format!(
                "{} reports daylight '{}' and may be the same venue; this record's daylight is \
                 unknown - verify, nothing is inferred",
                other.id,
                other.raw_text("daylight")
            ));
        }
    }
    notes
}
