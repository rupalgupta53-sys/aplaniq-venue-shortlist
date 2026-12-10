//! Explainable ranking of venues that were not rejected.
//!
//! Filtering decides *whether* a venue can be recommended; ranking only orders
//! the venues that survive. Consequences, enforced by the types:
//! - `Rejected` evaluations are never scored (`score` returns `None`);
//! - `Eligible` and `NeedsConfirmation` venues are ranked in separate lists and
//!   never mixed, so a high score cannot lift a venue past its outcome;
//! - ranking never changes an `Outcome`.
//!
//! # Score (100 points)
//!
//! | Factor                         | Max | Formula |
//! |--------------------------------|----:|---------|
//! | Train connectivity & proximity |  25 | tier base minus walk penalty (below), floor 0 |
//! | Budget & price confidence      |  20 | position (0-12) + price confidence (0-8) |
//! | Wi-Fi quality & confidence     |  20 | see `wifi_factor` |
//! | Natural daylight               |  10 | yes 10, partial 5, unknown 0, **no -10** |
//! | Capacity suitability           |  10 | see `capacity_factor` |
//! | Breakout-room suitability      |  10 | see `breakouts_factor` |
//! | Preferred event day            |   5 | Thursday 5 (4 if caveated), Tuesday only 3, otherwise 0 |
//!
//! Connectivity. Tier base: Utrecht Centraal 25, other Utrecht station 19,
//! other city 12, Amsterdam/Eindhoven 5, no station 0. Walk penalty: up to
//! 5 min 0, up to 10 min 3, up to 15 min 6, up to 20 min 9, longer 12. An
//! unknown walk time takes the largest penalty (unknown is never "good").
//! These are ranking gradients, not limits.
//!
//! Budget position (12 pts) is the headroom of the *high* cost estimate (VAT at
//! the assumed ceiling) below the budget: `12 x (budget - high) / budget`,
//! rounded, 0 when over. It is capped at 6 when the total event cost is not
//! established (all-in scope without included catering) or the price is stale.
//! Price confidence (8 pts): all-in total established 8; venue-only scope
//! within budget 5; VAT-dependent 4 (all-in) / 2 (venue-only); total not
//! established 3; stale price 1; half-day price 1; unknown/non-EUR price 0.
//! An unknown price is therefore never free: it scores 0 for both parts.
//!
//! Unknown information earns no credit and is listed as unknown. Poor Wi-Fi and
//! known-dark venues take negative points, so a venue's score can in principle
//! fall below zero.
//!
//! # Order
//!
//! Ties are broken in this order: higher total score, better established budget
//! position (better standing, then lower high-cost estimate), better
//! train-connectivity score, then venue id alphabetically.
//! Input order never matters.

use std::cmp::Ordering;

use crate::filter::{BudgetScope, Check, CheckId, Evaluation, Outcome, Requirements};
use crate::format::{eur, eur_near};
use crate::models::*;

// ---- factors ------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FactorId {
    Connectivity,
    Budget,
    Wifi,
    Daylight,
    Capacity,
    Breakouts,
    Day,
}

impl FactorId {
    pub const ALL: [FactorId; 7] = [
        FactorId::Connectivity,
        FactorId::Budget,
        FactorId::Wifi,
        FactorId::Daylight,
        FactorId::Capacity,
        FactorId::Breakouts,
        FactorId::Day,
    ];

    pub fn label(self) -> &'static str {
        match self {
            FactorId::Connectivity => "train connectivity & proximity",
            FactorId::Budget => "budget & price confidence",
            FactorId::Wifi => "Wi-Fi quality & confidence",
            FactorId::Daylight => "natural daylight",
            FactorId::Capacity => "capacity suitability",
            FactorId::Breakouts => "breakout-room suitability",
            FactorId::Day => "preferred event day",
        }
    }

    pub fn max(self) -> i32 {
        match self {
            FactorId::Connectivity => 25,
            FactorId::Budget | FactorId::Wifi => 20,
            FactorId::Daylight | FactorId::Capacity | FactorId::Breakouts => 10,
            FactorId::Day => 5,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Basis {
    /// Based on information the listing provides.
    Established,
    /// Information missing or unconfirmed: reflected in the score.
    Unknown,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Factor {
    pub id: FactorId,
    pub points: i32,
    pub max: i32,
    pub basis: Basis,
    pub detail: String,
}

impl Factor {
    fn new(id: FactorId, points: i32, basis: Basis, detail: String) -> Factor {
        Factor {
            id,
            points,
            max: id.max(),
            basis,
            detail,
        }
    }

    /// "Wi-Fi quality & confidence: medium confidence; evidence: ... (15/20)"
    pub fn line(&self) -> String {
        format!(
            "{}: {} ({}/{} pts)",
            self.id.label(),
            self.detail,
            self.points,
            self.max
        )
    }
}

pub fn connectivity_factor(location: &Location) -> Factor {
    let id = FactorId::Connectivity;
    let (base, tier) = match location.class {
        StationClass::UtrechtCentraal => (25, "Utrecht Centraal"),
        StationClass::OtherUtrecht => (19, "other Utrecht station"),
        StationClass::OtherCity => (12, "station outside Utrecht"),
        StationClass::FarForOtherHalf => {
            (5, "Amsterdam/Eindhoven station (far for the other half)")
        }
        StationClass::Unknown => {
            return Factor::new(
                id,
                0,
                Basis::Unknown,
                "no nearest station listed".to_string(),
            )
        }
    };
    let station = location.station.as_deref().unwrap_or("station");
    let (penalty, walk, basis) = match location.walk {
        Walk::Minutes { minutes, approx } => {
            let penalty = match minutes {
                0..=5 => 0,
                6..=10 => 3,
                11..=15 => 6,
                16..=20 => 9,
                _ => 12,
            };
            let about = if approx { "about " } else { "" };
            (
                penalty,
                format!("{about}{minutes} min walk"),
                Basis::Established,
            )
        }
        Walk::Unknown => (
            12,
            "walk time not stated (scored as the longest walk)".to_string(),
            Basis::Unknown,
        ),
    };
    let place = if station == tier {
        station.to_string()
    } else {
        format!("{station} ({tier})")
    };
    Factor::new(
        id,
        (base - penalty).max(0),
        basis,
        format!("{place}, {walk}"),
    )
}

/// Standing of the budget position, best first. Used for tie-breaking.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum BudgetStanding {
    Established,
    VatDependent,
    TotalNotEstablished,
    StalePrice,
    QuotedUncertain,
    NotEstablished,
}

fn price_is_stale(venue: &Venue) -> bool {
    venue
        .staleness
        .as_ref()
        .is_some_and(|s| s.facts.contains(&Fact::Price))
}

pub fn budget_standing(evaluation: &Evaluation, req: &Requirements) -> BudgetStanding {
    match &evaluation.estimate {
        Estimate::Unavailable(_) => BudgetStanding::NotEstablished,
        Estimate::Uncertain(_) => BudgetStanding::QuotedUncertain,
        Estimate::Known(_) if price_is_stale(evaluation.venue) => BudgetStanding::StalePrice,
        Estimate::Known(cost) => {
            if matches!(evaluation.check(CheckId::Budget), Check::Pass(_)) {
                BudgetStanding::Established
            } else if cost.low <= req.budget_eur && cost.high > req.budget_eur {
                BudgetStanding::VatDependent
            } else {
                BudgetStanding::TotalNotEstablished
            }
        }
    }
}

pub fn budget_factor(evaluation: &Evaluation, req: &Requirements) -> Factor {
    let id = FactorId::Budget;
    let budget = req.budget_eur;
    let cost = match &evaluation.estimate {
        Estimate::Unavailable(why) => {
            return Factor::new(
                id,
                0,
                Basis::Unknown,
                format!("price cannot be established, scored as unknown (never free): {why}"),
            )
        }
        Estimate::Uncertain(u) => {
            return Factor::new(
                id,
                1,
                Basis::Unknown,
                format!(
                    "half-day price {} as quoted; no total can be derived until duration and \
                     booking terms are confirmed",
                    eur(u.quoted)
                ),
            )
        }
        Estimate::Known(cost) => cost,
    };

    let standing = budget_standing(evaluation, req);
    let headroom = ((budget - cost.high) / budget).clamp(0.0, 1.0);
    let mut position = (12.0 * headroom).round() as i32;
    let total_known = req.budget_scope == BudgetScope::VenueOnly
        || evaluation.venue.pricing.catering == Catering::Included;
    if !total_known || standing == BudgetStanding::StalePrice {
        position = position.min(6);
    }
    let (confidence, note) = match (standing, req.budget_scope) {
        (BudgetStanding::StalePrice, _) => (1, "stale price: revalidate"),
        (BudgetStanding::Established, BudgetScope::AllIn) => (8, "all-in total established"),
        (BudgetStanding::Established, BudgetScope::VenueOnly) => {
            (5, "venue-only assessment (catering not assessed)")
        }
        (BudgetStanding::VatDependent, BudgetScope::AllIn) => (4, "depends on the VAT treatment"),
        (BudgetStanding::VatDependent, BudgetScope::VenueOnly) => {
            (2, "venue-only, depends on the VAT treatment")
        }
        _ => (3, "total event cost not established (catering)"),
    };
    let basis = if standing == BudgetStanding::Established {
        Basis::Established
    } else {
        Basis::Unknown
    };
    let range = if (cost.low - cost.high).abs() < 0.5 {
        eur_near(cost.high, budget)
    } else {
        format!(
            "{}-{}",
            eur_near(cost.low, budget),
            eur_near(cost.high, budget)
        )
    };
    Factor::new(
        id,
        position + confidence,
        basis,
        format!(
            "venue cost {range} at {} guests vs {} budget: position {position}/12, price \
             confidence {confidence}/8 ({note})",
            req.headcount,
            eur(budget)
        ),
    )
}

pub fn wifi_factor(wifi: &Wifi) -> Factor {
    let id = FactorId::Wifi;
    let detail = wifi.describe();
    let (points, basis, verdict) = match (wifi.verdict, wifi.confidence) {
        (WifiVerdict::Poor, _) => (-20, Basis::Established, "reported weak/unreliable"),
        (WifiVerdict::Acceptable, Confidence::High) => (20, Basis::Established, "positive"),
        (WifiVerdict::Acceptable, Confidence::Medium) => (15, Basis::Established, "positive"),
        (WifiVerdict::Acceptable, Confidence::Low) => {
            (6, Basis::Unknown, "general statement only, not confirmed")
        }
        (WifiVerdict::Unclear, _) => (0, Basis::Unknown, "reliability not evidenced"),
    };
    Factor::new(id, points, basis, format!("{verdict} ({detail})"))
}

pub fn daylight_factor(daylight: Daylight) -> Factor {
    let id = FactorId::Daylight;
    let (points, basis, detail) = match daylight {
        Daylight::Yes => (10, Basis::Established, "daylight available"),
        Daylight::Partial => (5, Basis::Established, "partial or limited daylight"),
        Daylight::No => (-10, Basis::Established, "known to lack daylight (penalty)"),
        Daylight::Unknown => (0, Basis::Unknown, "daylight not stated"),
    };
    Factor::new(id, points, basis, detail.to_string())
}

pub fn capacity_factor(capacity: &Capacity, req: &Requirements) -> Factor {
    let id = FactorId::Capacity;
    let target = req.headcount;
    match &capacity.seated {
        Seated::Unknown(why) => Factor::new(
            id,
            0,
            Basis::Unknown,
            format!("seated capacity not established: {why}"),
        ),
        Seated::Known { min, max } if *min < target && *max >= target => Factor::new(
            id,
            4,
            Basis::Unknown,
            format!("seated capacity {min}-{max} straddles the required {target}"),
        ),
        Seated::Known { min, .. } if *min < target => Factor::new(
            id,
            0,
            Basis::Established,
            format!("seated capacity {min} is below the required {target}"),
        ),
        Seated::Known { min, .. } => {
            let ratio = f64::from(*min) / f64::from(target);
            let (points, fit) = if ratio <= 1.5 {
                (10, "comfortable fit")
            } else if ratio <= 2.0 {
                (7, "more than 1.5x the guests")
            } else {
                (3, "more than twice the guests")
            };
            Factor::new(
                id,
                points,
                Basis::Established,
                format!("seated capacity {min} for {target} guests: {fit}"),
            )
        }
    }
}

pub fn breakouts_factor(breakouts: &Breakouts, req: &Requirements) -> Factor {
    let id = FactorId::Breakouts;
    let needed = req.min_breakouts;
    match breakouts {
        Breakouts::Unknown(why) => Factor::new(
            id,
            0,
            Basis::Unknown,
            format!("breakout count not established: {why}"),
        ),
        Breakouts::Known { min, max, .. } if *min < needed && *max >= needed => Factor::new(
            id,
            4,
            Basis::Unknown,
            format!("{min}-{max} breakout rooms: unclear whether {needed} usable rooms exist"),
        ),
        Breakouts::Known { min, .. } if *min < needed => Factor::new(
            id,
            0,
            Basis::Established,
            format!("only {min} breakout rooms, {needed} needed"),
        ),
        Breakouts::Known { min, .. } if *min == needed => Factor::new(
            id,
            8,
            Basis::Established,
            format!("{min} breakout rooms: meets the need exactly"),
        ),
        Breakouts::Known { min, .. } => Factor::new(
            id,
            10,
            Basis::Established,
            format!("{min} breakout rooms: spare capacity"),
        ),
    }
}

/// Scored from the availability text only when the availability check itself
/// passed; a stale or uncertain listing earns nothing.
pub fn day_factor(availability: &Availability, availability_check: &Check) -> Factor {
    let id = FactorId::Day;
    match (availability, availability_check) {
        (Availability::Open(days), Check::Pass(_)) if days.thursday => {
            let (points, caveat) = match days.qualifier {
                None => (5, ""),
                Some(_) => (4, " (listing carries a caveat)"),
            };
            Factor::new(
                id,
                points,
                Basis::Established,
                format!("Thursday (preferred) open{caveat}"),
            )
        }
        (Availability::Open(days), Check::Pass(_)) if days.tuesday => Factor::new(
            id,
            3,
            Basis::Established,
            "only Tuesday (acceptable) open".to_string(),
        ),
        _ => Factor::new(
            id,
            0,
            Basis::Unknown,
            "event day availability not established".to_string(),
        ),
    }
}

// ---- scoring -----------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq)]
pub struct Scored {
    pub total: i32,
    /// One factor per `FactorId::ALL`, in that order.
    pub factors: Vec<Factor>,
}

/// Scores a venue that was not rejected. Rejected venues are never scored.
pub fn score(evaluation: &Evaluation, req: &Requirements) -> Option<Scored> {
    if evaluation.outcome == Outcome::Rejected {
        return None;
    }
    let venue = evaluation.venue;
    let factors = vec![
        connectivity_factor(&venue.location),
        budget_factor(evaluation, req),
        wifi_factor(&venue.wifi),
        daylight_factor(venue.daylight),
        capacity_factor(&venue.capacity, req),
        breakouts_factor(&venue.breakouts, req),
        day_factor(&venue.availability, evaluation.check(CheckId::Availability)),
    ];
    Some(Scored {
        total: factors.iter().map(|f| f.points).sum(),
        factors,
    })
}

// ---- ranking ------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub struct Ranked<'a> {
    /// Position within its own list (1 = best).
    pub rank: usize,
    pub evaluation: Evaluation<'a>,
    pub total: i32,
    pub factors: Vec<Factor>,
    /// Factors earning at least half their points, on established data.
    pub positives: Vec<String>,
    /// Factors earning under half their points (including negative points), on established data.
    pub penalties: Vec<String>,
    /// Factors whose information is missing or unconfirmed.
    pub unknowns: Vec<String>,
    /// Scope label plus the budget check's evidence.
    pub budget_assessment: String,
    pub standing: BudgetStanding,
    /// High cost estimate, when one exists (tie-break).
    pub cost_high: Option<f64>,
    /// Possible duplicates that rank higher in the same list. Informational:
    /// duplicates get no bonus or penalty and nothing is removed.
    pub listed_below: Vec<String>,
}

impl Ranked<'_> {
    pub fn id(&self) -> &str {
        &self.evaluation.venue.id
    }

    pub fn points(&self, id: FactorId) -> i32 {
        self.factors
            .iter()
            .find(|f| f.id == id)
            .map_or(0, |f| f.points)
    }
}

#[derive(Debug, Clone)]
pub struct Ranking<'a> {
    /// Eligible venues only, best first.
    pub eligible: Vec<Ranked<'a>>,
    /// Needs-confirmation venues, best first (indicative scores; never mixed with `eligible`).
    pub needs_confirmation: Vec<Ranked<'a>>,
    /// Rejected venues: not scored, ordered by id.
    pub rejected: Vec<Evaluation<'a>>,
}

fn cost_order(a: Option<f64>, b: Option<f64>) -> Ordering {
    match (a, b) {
        (Some(a), Some(b)) => a.total_cmp(&b),
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        (None, None) => Ordering::Equal,
    }
}

/// Total order: score, budget position, connectivity, id.
pub fn compare(a: &Ranked, b: &Ranked) -> Ordering {
    b.total
        .cmp(&a.total)
        .then(a.standing.cmp(&b.standing))
        .then(cost_order(a.cost_high, b.cost_high))
        .then(
            b.points(FactorId::Connectivity)
                .cmp(&a.points(FactorId::Connectivity)),
        )
        .then(a.id().cmp(b.id()))
}

fn build<'a>(evaluation: Evaluation<'a>, scored: Scored, req: &Requirements) -> Ranked<'a> {
    let mut positives = Vec::new();
    let mut penalties = Vec::new();
    let mut unknowns = Vec::new();
    for factor in &scored.factors {
        match factor.basis {
            Basis::Unknown => unknowns.push(factor.line()),
            Basis::Established if factor.points * 2 >= factor.max => positives.push(factor.line()),
            Basis::Established => penalties.push(factor.line()),
        }
    }
    let budget_assessment = format!(
        "{}: {}",
        evaluation.scope.label(),
        match evaluation.check(CheckId::Budget) {
            Check::Pass(t) | Check::Fail(t) | Check::Unknown(t) => t,
        }
    );
    let cost_high = match &evaluation.estimate {
        Estimate::Known(cost) => Some(cost.high),
        _ => None,
    };
    Ranked {
        rank: 0,
        standing: budget_standing(&evaluation, req),
        evaluation,
        total: scored.total,
        factors: scored.factors,
        positives,
        penalties,
        unknowns,
        budget_assessment,
        cost_high,
        listed_below: Vec::new(),
    }
}

fn finish(mut list: Vec<Ranked>) -> Vec<Ranked> {
    list.sort_by(compare);
    for position in 0..list.len() {
        list[position].rank = position + 1;
        let better: Vec<String> = list[..position]
            .iter()
            .map(|r| r.id().to_string())
            .filter(|id| list[position].evaluation.venue.duplicates.contains(id))
            .collect();
        list[position].listed_below = better;
    }
    list
}

/// Ranks evaluated venues. The outcome of every venue is left untouched.
pub fn rank<'a>(evaluations: Vec<Evaluation<'a>>, req: &Requirements) -> Ranking<'a> {
    let mut eligible = Vec::new();
    let mut needs_confirmation = Vec::new();
    let mut rejected = Vec::new();
    for evaluation in evaluations {
        match score(&evaluation, req) {
            None => rejected.push(evaluation),
            Some(scored) => {
                let ranked = build(evaluation, scored, req);
                match ranked.evaluation.outcome {
                    Outcome::Eligible => eligible.push(ranked),
                    _ => needs_confirmation.push(ranked),
                }
            }
        }
    }
    rejected.sort_by(|a, b| a.venue.id.cmp(&b.venue.id));
    Ranking {
        eligible: finish(eligible),
        needs_confirmation: finish(needs_confirmation),
        rejected,
    }
}

/// Why `a` is listed above `b`: the score gap by factor, or the tie-break used.
pub fn why_ranked_above(a: &Ranked, b: &Ranked) -> String {
    if a.total != b.total {
        let differences: Vec<String> = a
            .factors
            .iter()
            .zip(&b.factors)
            .filter(|(fa, fb)| fa.points != fb.points)
            .map(|(fa, fb)| {
                format!(
                    "{} {:+} ({} vs {})",
                    fa.id.label(),
                    fa.points - fb.points,
                    fa.points,
                    fb.points
                )
            })
            .collect();
        return format!(
            "{} scores {} vs {} for {}; differences: {}",
            a.id(),
            a.total,
            b.total,
            b.id(),
            differences.join(", ")
        );
    }
    let tie = "equal scores; tie broken by";
    if a.standing != b.standing {
        format!(
            "{tie} budget standing ({:?} vs {:?})",
            a.standing, b.standing
        )
    } else if cost_order(a.cost_high, b.cost_high) != Ordering::Equal {
        format!("{tie} lower estimated venue cost")
    } else if a.points(FactorId::Connectivity) != b.points(FactorId::Connectivity) {
        format!(
            "{tie} train connectivity ({} vs {} pts)",
            a.points(FactorId::Connectivity),
            b.points(FactorId::Connectivity)
        )
    } else {
        format!("{tie} venue id ({} before {})", a.id(), b.id())
    }
}
