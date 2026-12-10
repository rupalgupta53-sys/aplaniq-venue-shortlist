//! Domain types for the venue shortlist.
//!
//! Every messy source field is turned into an explicit enum with an `Unknown`
//! variant that carries the reason. The untouched source record is kept in
//! `Venue::raw` so that output can always show what the data actually said.

use serde_json::Value;

/// Result of reading the whole file: usable venues plus records that could not
/// be turned into a venue. Nothing is dropped silently.
#[derive(Debug, Clone)]
pub struct Dataset {
    pub exported_at: Option<String>,
    pub source: Option<String>,
    pub venues: Vec<Venue>,
    pub invalid: Vec<InvalidRecord>,
}

/// A record that cannot be evaluated at all (not an object, no usable id,
/// duplicate id). Kept with its raw value so it can be reported.
#[derive(Debug, Clone)]
pub struct InvalidRecord {
    /// Zero-based position in the `venues` array.
    pub position: usize,
    pub id: Option<String>,
    pub reason: String,
    pub raw: Value,
}

#[derive(Debug, Clone)]
pub struct Venue {
    pub id: String,
    pub name: String,
    pub city: String,
    pub notes: String,
    /// The original JSON record, unmodified.
    pub raw: Value,
    pub capacity: Capacity,
    pub breakouts: Breakouts,
    pub pricing: Pricing,
    pub accessibility: Accessibility,
    pub wifi: Wifi,
    pub daylight: Daylight,
    pub availability: Availability,
    pub location: Location,
    /// Set when the notes say some facts date from an earlier year.
    pub staleness: Option<Staleness>,
    /// Ids of venues that look like the same place. For manual review only.
    pub duplicates: Vec<String>,
    /// Normalisation notes that the planner should see.
    pub warnings: Vec<String>,
}

impl Venue {
    /// The raw value of a source field as display text ("(missing)" if absent).
    pub fn raw_text(&self, field: &str) -> String {
        match self.raw.get(field) {
            None => "(missing)".to_string(),
            Some(Value::String(s)) => s.clone(),
            Some(other) => other.to_string(),
        }
    }
}

// ---- capacity ---------------------------------------------------------------

/// Seated plenary capacity. Standing and other layouts are kept but never
/// count towards the seated requirement.
#[derive(Debug, Clone, PartialEq)]
pub struct Capacity {
    pub seated: Seated,
    pub standing: Option<u32>,
    /// Non-seated-plenary layouts such as cabaret, as named in the source.
    pub other_layouts: Vec<(String, u32)>,
    pub basis: CapacityBasis,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Seated {
    /// Inclusive range; `min == max` for a single figure.
    Known {
        min: u32,
        max: u32,
    },
    Unknown(String),
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum CapacityBasis {
    Theatre,
    Seated,
    /// A bare number or range: assumed (not verified) to be seated capacity.
    NotStated,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Breakouts {
    Known {
        min: u32,
        max: u32,
        note: Option<String>,
    },
    Unknown(String),
}

// ---- pricing ----------------------------------------------------------------

/// Price components, kept separate. There is deliberately no catering amount:
/// the dataset has none in structured form.
#[derive(Debug, Clone, PartialEq)]
pub struct Pricing {
    pub charge: Charge,
    pub min_spend: Option<Money>,
    pub catering: Catering,
    /// Venue note that mentions catering, shown verbatim (never parsed).
    pub catering_note: Option<String>,
    /// How the price was read, e.g. "'7.900' read as 7900".
    pub assumptions: Vec<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Charge {
    Quoted(Quote),
    Unknown(String),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Quote {
    pub unit: Unit,
    pub amount: f64,
    pub currency: Currency,
    pub vat: Vat,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Money {
    pub amount: f64,
    pub currency: Currency,
    pub vat: Vat,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Unit {
    PerDay,
    /// Quoted per half-day; how many units an event needs is not known.
    PerHalfDay,
    /// Per-person package (may or may not include catering; see `Catering`).
    PerPerson,
}

/// VAT status of the component it is attached to.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Vat {
    Incl,
    Excl,
    Unknown,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Currency {
    Eur,
    Other(String),
}

#[derive(Debug, Clone, PartialEq)]
pub enum Catering {
    Included,
    NotIncluded,
    Partial,
    /// Flag says not included, but notes say catering is mandatory.
    MandatoryExtra(String),
    /// Flag says included, but notes contradict it.
    Conflicting(String),
    Unknown(String),
}

/// Venue-only cost in EUR at a given headcount. Not the total event cost.
#[derive(Debug, Clone, PartialEq)]
pub struct CostEstimate {
    /// As quoted: VAT is not added.
    pub low: f64,
    /// Conservative: VAT added with the assumed ceiling where VAT is not included.
    pub high: f64,
    /// Human-readable calculation, one line per step.
    pub steps: Vec<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Estimate {
    Known(CostEstimate),
    /// A price exists but the total cannot be derived from it (half-day price:
    /// duration and booking terms unknown).
    Uncertain(UncertainCost),
    /// Unknown price or non-comparable currency; never treated as zero.
    Unavailable(String),
}

/// The quoted price, preserved as stated, with no total.
#[derive(Debug, Clone, PartialEq)]
pub struct UncertainCost {
    pub quoted: f64,
    pub unit: Unit,
    pub vat: Vat,
    pub reason: String,
}

// ---- other attributes ---------------------------------------------------------

#[derive(Debug, Clone, PartialEq)]
pub enum Accessibility {
    /// Listed as accessible with no contradicting evidence.
    Confirmed,
    /// Listed as not accessible, or a required space is stated unreachable.
    Failed(String),
    /// Some spaces confirmed, but not all required spaces; or conflicting evidence.
    Partial(String),
    Unknown(String),
}

/// Wi-Fi assessment. The verdict, how sure we are of it, and the evidence it
/// rests on are kept apart: bandwidth alone is never proof of reliability, and
/// an advertised speed cannot outweigh reported problems.
#[derive(Debug, Clone, PartialEq)]
pub struct Wifi {
    pub verdict: WifiVerdict,
    pub confidence: Confidence,
    pub evidence: Vec<WifiEvidence>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum WifiVerdict {
    /// Positive evidence of a reliable connection and no reported problems.
    Acceptable,
    /// Explicit reports of weak/unreliable Wi-Fi.
    Poor,
    /// Not described, guest-only, partial coverage, a mere "fair", or speed only.
    Unclear,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Confidence {
    /// Dedicated event network, or explicit reports of a problem.
    High,
    /// Fibre connection.
    Medium,
    /// A general rating only, or no usable evidence.
    Low,
}

#[derive(Debug, Clone, PartialEq)]
pub enum WifiEvidence {
    DedicatedEventNetwork,
    Fiber,
    /// Advertised bandwidth; informative but not evidence of reliability.
    Bandwidth {
        mbps: f64,
    },
    GoodRating,
    FairRating,
    GuestOnly,
    PartialCoverage(String),
    ReportedComplaints(String),
    ReportedWeak(String),
    /// A problem word that the text negates ("no complaints", "not bad"). Not
    /// evidence of a problem, and not evidence of reliability either.
    NegatedProblem(String),
    /// A problem mentioned together with "resolved", "was", "last year" and the
    /// like: the current state cannot be read from it.
    Ambiguous(String),
    NotDescribed,
    Unrecognised(String),
}

impl WifiEvidence {
    pub fn describe(&self) -> String {
        match self {
            WifiEvidence::DedicatedEventNetwork => "dedicated event network".to_string(),
            WifiEvidence::Fiber => "fibre connection".to_string(),
            WifiEvidence::Bandwidth { mbps } => format!("advertised {mbps:.0} Mbps"),
            WifiEvidence::GoodRating => "rated good".to_string(),
            WifiEvidence::FairRating => "rated only fair".to_string(),
            WifiEvidence::GuestOnly => "guest Wi-Fi".to_string(),
            WifiEvidence::PartialCoverage(t) => format!("partial coverage ('{t}')"),
            WifiEvidence::ReportedComplaints(t) => format!("complaints reported ('{t}')"),
            WifiEvidence::ReportedWeak(t) => format!("reported weak/poor ('{t}')"),
            WifiEvidence::NegatedProblem(t) => format!("no problem stated ('{t}')"),
            WifiEvidence::Ambiguous(t) => {
                format!("problem mentioned but unclear whether current ('{t}')")
            }
            WifiEvidence::NotDescribed => "not described".to_string(),
            WifiEvidence::Unrecognised(t) => format!("unrecognised text '{t}'"),
        }
    }
}

impl Wifi {
    /// "medium confidence; evidence: fibre connection, advertised 500 Mbps"
    pub fn describe(&self) -> String {
        let confidence = match self.confidence {
            Confidence::High => "high",
            Confidence::Medium => "medium",
            Confidence::Low => "low",
        };
        let evidence: Vec<String> = self.evidence.iter().map(WifiEvidence::describe).collect();
        format!("{confidence} confidence; evidence: {}", evidence.join(", "))
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Daylight {
    Yes,
    Partial,
    No,
    Unknown,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Availability {
    Open(OpenDays),
    Unavailable(String),
    Unknown(String),
}

/// General availability in March (provisional year 2027). This is not a
/// booking for any particular date.
#[derive(Debug, Clone, PartialEq)]
pub struct OpenDays {
    pub tuesday: bool,
    pub thursday: bool,
    /// Day-of-month numbers when the source lists specific March dates.
    pub dates: Vec<u32>,
    /// Source text, when it carries caveats ("most", "book ahead", exceptions).
    pub qualifier: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Location {
    /// Station name with "CS" normalised to "Centraal".
    pub station: Option<String>,
    pub walk: Walk,
    pub class: StationClass,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Walk {
    Minutes { minutes: u32, approx: bool },
    Unknown,
}

/// Ranking tiers only; the dataset has no train times.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum StationClass {
    UtrechtCentraal,
    OtherUtrecht,
    OtherCity,
    /// Amsterdam / Eindhoven: inconvenient for the other half of the group.
    FarForOtherHalf,
    Unknown,
}

// ---- staleness --------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Fact {
    Price,
    Availability,
}

/// Facts that the notes say come from an earlier year and need revalidation.
/// Other fields (capacity, accessibility, ...) are not affected.
#[derive(Debug, Clone, PartialEq)]
pub struct Staleness {
    pub facts: Vec<Fact>,
    pub year: i32,
    /// The original notes text.
    pub evidence: String,
}
