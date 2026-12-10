//! Turns the messy source JSON into the typed model in `models.rs`.
//!
//! Rules of this module:
//! - never panic on bad data; unrecognised input becomes an `Unknown(reason)`;
//! - never invent a value (missing price is not zero, unknown wifi is not good);
//! - keep the keyword lists below in one place so the heuristics are easy to review.

use std::collections::BTreeSet;
use std::fmt;

use serde_json::Value;

use crate::models::*;

/// Year assumed when availability text names a month but no year. Provisional:
/// the client has not confirmed the year.
pub const PROVISIONAL_YEAR: i32 = 2027;

const MANDATORY_CATERING_WORDS: [&str; 3] = ["mandatory", "compulsory", "verplicht"];
const SEPARATE_CATERING_WORDS: [&str; 4] = ["separate", "extra", "additional", "not included"];
const QUALIFIER_WORDS: [&str; 5] = ["most", "book", "ahead", "except", "prefer"];
const FAR_CITIES: [&str; 2] = ["amsterdam", "eindhoven"];
/// Words that make an availability text unsafe to read by keyword.
const AVAILABILITY_NEGATIONS: [&str; 12] = [
    "no",
    "not",
    "none",
    "never",
    "unavailable",
    "closed",
    "cannot",
    "without",
    "booked",
    "full",
    "reserved",
    "occupied",
];
/// Words ignored when comparing venue names for duplicates.
const NAME_STOPWORDS: [&str; 6] = ["het", "de", "the", "utrecht", "cs", "centraal"];

/// Attached to every venue whose capacity is a bare number. The report states it
/// once instead of repeating it for each venue.
pub const CAPACITY_CONFIG_WARNING: &str = "capacity configuration not stated: treated provisionally as seated plenary capacity (not verified as theatre seating)";

static NULL: Value = Value::Null;

// ---- file level -------------------------------------------------------------

/// Problems with the file as a whole. Individual bad records never cause these.
#[derive(Debug)]
pub enum DatasetError {
    InvalidJson(String),
    MissingVenues,
    Empty,
}

impl fmt::Display for DatasetError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            DatasetError::InvalidJson(e) => write!(f, "input is not valid JSON: {e}"),
            DatasetError::MissingVenues => {
                write!(f, "input JSON has no top-level \"venues\" array")
            }
            DatasetError::Empty => write!(f, "input contains no venue records"),
        }
    }
}

impl std::error::Error for DatasetError {}

/// Parses the whole file. File-level problems are errors; record-level problems
/// are collected in `Dataset::invalid` while valid records are kept.
pub fn parse_dataset(text: &str) -> Result<Dataset, DatasetError> {
    // Spreadsheet and editor exports often start with a UTF-8 byte-order mark.
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let root: Value =
        serde_json::from_str(text).map_err(|e| DatasetError::InvalidJson(e.to_string()))?;
    let records = root
        .get("venues")
        .and_then(Value::as_array)
        .ok_or(DatasetError::MissingVenues)?;
    if records.is_empty() {
        return Err(DatasetError::Empty);
    }

    let exported_at = text_of(root.get("exported_at").unwrap_or(&NULL));
    let source = text_of(root.get("source").unwrap_or(&NULL));
    let reference_year = exported_at.as_deref().and_then(year_prefix);

    let mut venues: Vec<Venue> = Vec::new();
    let mut invalid = Vec::new();
    let mut seen_ids = BTreeSet::new();

    for (position, raw) in records.iter().enumerate() {
        match normalize_venue(raw, reference_year) {
            Ok(venue) if !seen_ids.insert(venue.id.clone()) => invalid.push(InvalidRecord {
                position,
                id: Some(venue.id),
                reason: "duplicate id: an earlier record already uses it".to_string(),
                raw: raw.clone(),
            }),
            Ok(venue) => venues.push(venue),
            Err(reason) => invalid.push(InvalidRecord {
                position,
                id: text_of(raw.get("id").unwrap_or(&NULL)),
                reason,
                raw: raw.clone(),
            }),
        }
    }

    detect_duplicates(&mut venues);
    Ok(Dataset {
        exported_at,
        source,
        venues,
        invalid,
    })
}

fn year_prefix(timestamp: &str) -> Option<i32> {
    timestamp.get(..4)?.parse().ok()
}

// ---- record level -----------------------------------------------------------

/// Normalises one record. `Err` only when the record cannot be identified.
pub fn normalize_venue(raw: &Value, reference_year: Option<i32>) -> Result<Venue, String> {
    if !raw.is_object() {
        return Err("record is not a JSON object".to_string());
    }
    let id = text_of(field(raw, "id")).ok_or("id is missing or not a non-empty string")?;

    let mut warnings = Vec::new();
    let mut required_text = |key: &str, fallback: &str| {
        text_of(field(raw, key)).unwrap_or_else(|| {
            warnings.push(format!("{key} is missing"));
            fallback.to_string()
        })
    };
    let name = required_text("name", "(no name)");
    let city = required_text("city", "(no city)");
    let notes = text_of(field(raw, "notes")).unwrap_or_default();

    let location = parse_location(
        field(raw, "nearest_station"),
        field(raw, "city"),
        field(raw, "walk_minutes"),
    );
    if location.walk == Walk::Unknown {
        if let Some(text) = text_of(field(raw, "walk_minutes")) {
            warnings.push(format!(
                "walk time '{text}' was not understood (only minutes are read) and is treated as unknown"
            ));
        }
    }

    let capacity = parse_capacity(field(raw, "capacity"));
    if capacity.basis == CapacityBasis::NotStated && matches!(capacity.seated, Seated::Known { .. })
    {
        warnings.push(CAPACITY_CONFIG_WARNING.to_string());
    }

    Ok(Venue {
        id,
        name,
        city,
        capacity,
        breakouts: parse_breakouts(field(raw, "breakout_rooms")),
        pricing: parse_pricing(field(raw, "price"), field(raw, "catering_included"), &notes),
        accessibility: parse_accessibility(field(raw, "wheelchair_accessible"), &notes),
        wifi: classify_wifi(field(raw, "wifi")),
        daylight: classify_daylight(field(raw, "daylight")),
        availability: parse_availability(field(raw, "availability")),
        location,
        staleness: detect_staleness(&notes, reference_year),
        duplicates: Vec::new(),
        warnings,
        notes,
        raw: raw.clone(),
    })
}

// ---- small helpers ----------------------------------------------------------

fn field<'a>(raw: &'a Value, key: &str) -> &'a Value {
    raw.get(key).unwrap_or(&NULL)
}

/// Trimmed non-empty string, or None.
fn text_of(value: &Value) -> Option<String> {
    match value {
        Value::String(s) if !s.trim().is_empty() => Some(s.trim().to_string()),
        _ => None,
    }
}

/// All digit runs in the text, in order.
fn numbers_in(text: &str) -> Vec<u32> {
    let mut numbers = Vec::new();
    let mut current = String::new();
    for c in text.chars().chain(std::iter::once(' ')) {
        if c.is_ascii_digit() {
            current.push(c);
        } else if !current.is_empty() {
            if let Ok(n) = current.parse() {
                numbers.push(n);
            }
            current.clear();
        }
    }
    numbers
}

fn mentions_any(text: &str, words: &[&str]) -> bool {
    words.iter().any(|w| text.contains(w))
}

fn is_range(text: &str) -> bool {
    text.contains('-') || text.contains('–') || text.contains(" to ")
}

// ---- capacity ---------------------------------------------------------------

/// A non-negative whole number, accepting integer-valued floats such as `130.0`
/// (spreadsheet exports often write integers that way). `130.5` is rejected.
fn whole_number(number: &serde_json::Number) -> Option<u32> {
    if let Some(n) = number.as_u64() {
        return u32::try_from(n).ok();
    }
    let f = number.as_f64()?;
    (f.is_finite() && f >= 0.0 && f.fract() == 0.0 && f <= f64::from(u32::MAX)).then_some(f as u32)
}

fn unknown_capacity(reason: &str) -> Capacity {
    Capacity {
        seated: Seated::Unknown(reason.to_string()),
        standing: None,
        other_layouts: Vec::new(),
        basis: CapacityBasis::NotStated,
    }
}

fn single_figure(n: u64) -> Capacity {
    match u32::try_from(n) {
        Ok(0) | Err(_) => unknown_capacity(
            "capacity is 0 or out of range: treated as a broken value, not as zero capacity",
        ),
        Ok(n) => Capacity {
            seated: Seated::Known { min: n, max: n },
            ..unknown_capacity("")
        },
    }
}

/// Seated plenary capacity. Standing never counts as seated.
pub fn parse_capacity(value: &Value) -> Capacity {
    match value {
        Value::Number(n) => match whole_number(n) {
            Some(n) => single_figure(u64::from(n)),
            None => unknown_capacity("capacity is not a positive whole number"),
        },
        Value::String(s) => parse_capacity_text(s),
        Value::Object(map) => {
            let mut capacity = unknown_capacity("no seated or theatre figure in capacity object");
            for (key, figure) in map {
                let Some(n) = figure.as_number().and_then(whole_number) else {
                    continue;
                };
                let key_lower = key.to_lowercase();
                if key_lower.contains("standing") {
                    capacity.standing = Some(n);
                } else if n == 0 {
                    continue;
                } else if key_lower.contains("theatre") {
                    capacity.seated = Seated::Known { min: n, max: n };
                    capacity.basis = CapacityBasis::Theatre;
                } else if key_lower.contains("seated")
                    && matches!(capacity.seated, Seated::Unknown(_))
                {
                    capacity.seated = Seated::Known { min: n, max: n };
                    capacity.basis = CapacityBasis::Seated;
                } else {
                    capacity.other_layouts.push((key.clone(), n));
                }
            }
            capacity
        }
        Value::Null => unknown_capacity("capacity missing"),
        _ => unknown_capacity("capacity has an unrecognised type"),
    }
}

fn parse_capacity_text(text: &str) -> Capacity {
    let lower = text.trim().to_lowercase();
    let names_layout = mentions_any(&lower, &["seat", "theatre", "standing", "cabaret"]);

    if names_layout {
        // e.g. "90 seated / 130 standing" or "80-120 seated"
        let mut capacity = unknown_capacity("no seated or theatre figure in capacity text");
        for part in lower.split(['/', ',', ';']) {
            let figures = numbers_in(part);
            let says_standing = part.contains("standing");
            let says_seated = part.contains("theatre") || part.contains("seat");
            if figures.is_empty() {
                continue;
            }
            if says_standing && says_seated {
                // "seated 90 - 130 standing": which number is which is unclear.
                return unknown_capacity(
                    "seated and standing figures share one text part, so they cannot be told apart",
                );
            }
            // One figure, or an explicit range of two. Anything else is not used.
            let (min, max) = match figures.as_slice() {
                [n] => (*n, *n),
                [low, high] if is_range(part) && low <= high => (*low, *high),
                _ => continue,
            };
            if says_standing {
                capacity.standing = Some(max);
            } else if min == 0 {
                continue;
            } else if says_seated {
                if matches!(capacity.seated, Seated::Unknown(_)) {
                    capacity.seated = Seated::Known { min, max };
                    capacity.basis = if part.contains("theatre") {
                        CapacityBasis::Theatre
                    } else {
                        CapacityBasis::Seated
                    };
                }
            } else {
                capacity.other_layouts.push((part.trim().to_string(), max));
            }
        }
        return capacity;
    }

    let numbers = numbers_in(&lower);
    if is_range(&lower) {
        return match numbers.as_slice() {
            [min, max] if min <= max && *min > 0 => Capacity {
                seated: Seated::Known {
                    min: *min,
                    max: *max,
                },
                ..unknown_capacity("")
            },
            _ => unknown_capacity("capacity range is not recognised"),
        };
    }
    match (
        lower.chars().all(|c| c.is_ascii_digit()),
        numbers.as_slice(),
    ) {
        (true, [n]) => single_figure(u64::from(*n)),
        _ => unknown_capacity("capacity text is not recognised"),
    }
}

/// Number of breakout rooms. "3 (one is the lounge)" becomes the range 2..=3.
pub fn parse_breakouts(value: &Value) -> Breakouts {
    let known = |min, max, note| Breakouts::Known { min, max, note };
    match value {
        Value::Number(n) => match whole_number(n) {
            Some(n) => known(n, n, None),
            None => Breakouts::Unknown("breakout count is not a whole number".to_string()),
        },
        Value::String(s) => {
            let lower = s.trim().to_lowercase();
            let numbers = numbers_in(&lower);
            match numbers.as_slice() {
                [min, max] if is_range(&lower) && min <= max => known(*min, *max, None),
                [n] if lower.contains("lounge") => {
                    known(n.saturating_sub(1), *n, Some(s.trim().to_string()))
                }
                [n] if lower.chars().all(|c| c.is_ascii_digit()) => known(*n, *n, None),
                _ => Breakouts::Unknown(format!("breakout count not recognised: '{}'", s.trim())),
            }
        }
        Value::Null => Breakouts::Unknown("breakout count missing".to_string()),
        _ => Breakouts::Unknown("breakout count has an unrecognised type".to_string()),
    }
}

// ---- pricing ----------------------------------------------------------------

#[derive(Debug, Clone, PartialEq)]
pub struct ParsedAmount {
    pub value: f64,
    /// Set when a separator had to be interpreted.
    pub note: Option<String>,
}

/// Reads the first number in the text. A single '.' or ',' followed by exactly
/// three digits (and at most three digits before it) is a thousands separator,
/// so "7.900" is 7900, not 7.9. Otherwise '.' or ',' is a decimal separator.
pub fn parse_amount(text: &str) -> Option<ParsedAmount> {
    let start = text.find(|c: char| c.is_ascii_digit())?;
    let token: String = text[start..]
        .chars()
        .take_while(|c| c.is_ascii_digit() || *c == '.' || *c == ',')
        .collect();
    let token = token.trim_end_matches(['.', ',']);

    let dots = token.matches('.').count();
    let commas = token.matches(',').count();
    let mut note = None;

    let normalized = if dots > 0 && commas > 0 {
        // The separator that appears last is the decimal one.
        let decimal = if token.rfind('.') > token.rfind(',') {
            '.'
        } else {
            ','
        };
        let thousands = if decimal == '.' { ',' } else { '.' };
        token.replace(thousands, "").replace(decimal, ".")
    } else if dots + commas > 0 {
        let sep = if dots > 0 { '.' } else { ',' };
        let count = dots + commas;
        let last = token.rfind(sep)?;
        let after = token.len() - last - 1;
        let before = token.find(sep)?;
        if count > 1 || (after == 3 && (1..=3).contains(&before)) {
            let cleaned = token.replace(sep, "");
            note = Some(format!(
                "'{token}' read as {cleaned}: '{sep}' treated as a thousands separator"
            ));
            cleaned
        } else {
            token.replace(',', ".")
        }
    } else {
        token.to_string()
    };

    let value: f64 = normalized.parse().ok()?;
    Some(ParsedAmount { value, note })
}

/// Euro spellings that are safe to accept. Any other currency stays foreign.
fn currency_from_code(code: &str) -> Currency {
    match code.trim().to_uppercase().trim_end_matches('.') {
        "EUR" | "€" | "EURO" | "EUROS" => Currency::Eur,
        other => Currency::Other(other.to_string()),
    }
}

fn vat_from_text(text: &str) -> Vat {
    let lower = text.to_lowercase();
    if mentions_any(&lower, &["excl", "ex.", "ex btw", "exclusief"]) {
        Vat::Excl
    } else if lower.contains("incl") {
        Vat::Incl
    } else {
        Vat::Unknown
    }
}

/// Words that make a price approximate, a floor or a cap rather than an amount.
const APPROXIMATE_PRICE_WORDS: [&str; 16] = [
    "from",
    "vanaf",
    "ca",
    "circa",
    "approx",
    "approximately",
    "about",
    "around",
    "tot",
    "min",
    "max",
    "minimum",
    "maximum",
    "starting",
    "upto",
    "estimated",
];

/// The amount in a price text, only when the text names exactly one exact
/// amount. A range ("59-65"), a "from" or approximate price and several prices
/// in one text all return the reason instead of a figure: reading the first
/// number would invent a precise price.
fn exact_amount(text: &str) -> Result<ParsedAmount, String> {
    let lower = text.to_lowercase();
    let Some(start) = lower.find(|c: char| c.is_ascii_digit()) else {
        return Err(format!("price has no amount: '{}'", text.trim()));
    };
    let tokens: Vec<&str> = lower
        .split(|c: char| !c.is_alphanumeric())
        .filter(|t| !t.is_empty())
        .collect();
    let inexact = |what: &str| {
        Err(format!(
            "price is {what}, so no exact amount is known: '{}'",
            text.trim()
        ))
    };
    if lower.contains('~')
        || lower.contains("up to")
        || lower.contains("at least")
        || lower.contains("as low as")
        || tokens.iter().any(|t| APPROXIMATE_PRICE_WORDS.contains(t))
    {
        return inexact("approximate or a 'from' price");
    }

    let currency_marks = lower.matches(['€', '$']).count()
        + tokens
            .iter()
            .filter(|t| matches!(**t, "eur" | "euro" | "euros" | "usd"))
            .count();
    if currency_marks >= 2 {
        return inexact("a range or lists several prices");
    }

    let first_len: usize = lower[start..]
        .chars()
        .take_while(|c| c.is_ascii_digit() || *c == '.' || *c == ',')
        .map(char::len_utf8)
        .sum();
    let rest = lower[start + first_len..].trim_start();
    let next_is_amount = |after: &str| {
        after
            .trim_start()
            .starts_with(|c: char| c.is_ascii_digit() || c == '€' || c == '$')
    };
    for dash in ['-', '\u{2013}', '\u{2014}', '/'] {
        if let Some(after) = rest.strip_prefix(dash) {
            if next_is_amount(after) {
                return inexact("a range or lists several prices");
            }
        }
    }
    for word in ["to", "tot", "or", "of", "en", "and"] {
        if let Some(after) = rest.strip_prefix(word) {
            if after.starts_with(' ') && next_is_amount(after) {
                return inexact("a range or lists several prices");
            }
        }
    }
    parse_amount(text).ok_or_else(|| format!("price amount unreadable: '{}'", text.trim()))
}

fn amount_of(value: &Value) -> Result<ParsedAmount, String> {
    match value {
        Value::Number(n) => n
            .as_f64()
            .map(|value| ParsedAmount { value, note: None })
            .ok_or_else(|| "price amount is not a usable number".to_string()),
        Value::String(s) => exact_amount(s),
        _ => Err("price amount missing".to_string()),
    }
}

/// Builds the venue charge; every missing piece makes the whole charge unknown
/// (never zero).
fn build_charge(
    unit: Option<Unit>,
    amount: Result<ParsedAmount, String>,
    currency: Option<Currency>,
    vat: Vat,
    assumptions: &mut Vec<String>,
) -> Charge {
    let Some(unit) = unit else {
        return Charge::Unknown("price unit (per day / per person) not stated".to_string());
    };
    let amount = match amount {
        Ok(amount) if amount.value > 0.0 => amount,
        Ok(_) => return Charge::Unknown("price amount is zero or negative".to_string()),
        Err(why) => return Charge::Unknown(why),
    };
    let Some(currency) = currency else {
        return Charge::Unknown("price currency not stated".to_string());
    };
    assumptions.extend(amount.note);
    Charge::Quoted(Quote {
        unit,
        amount: amount.value,
        currency,
        vat,
    })
}

pub fn parse_pricing(price: &Value, catering_flag: &Value, notes: &str) -> Pricing {
    let mut assumptions = Vec::new();
    let mut min_spend = None;

    let charge = match price {
        Value::Object(map) => {
            let get = |key: &str| map.get(key).unwrap_or(&NULL);
            let unit = match text_of(get("type")).map(|t| t.to_lowercase()).as_deref() {
                Some("per_day") => Some(Unit::PerDay),
                Some("per_half_day") => Some(Unit::PerHalfDay),
                Some("per_person") => Some(Unit::PerPerson),
                _ => None,
            };
            let currency = text_of(get("currency")).map(|c| currency_from_code(&c));
            let vat = text_of(get("vat")).map_or(Vat::Unknown, |v| vat_from_text(&v));
            match (amount_of(get("minimum_spend")), &currency) {
                (Ok(min), Some(currency)) => {
                    min_spend = Some(Money {
                        amount: min.value,
                        currency: currency.clone(),
                        // The source does not say whether the minimum includes VAT.
                        vat: Vat::Unknown,
                    });
                }
                (Err(why), _) if !get("minimum_spend").is_null() => assumptions.push(format!(
                    "minimum spend '{}' was not used: {why}",
                    get("minimum_spend")
                )),
                _ => {}
            }
            build_charge(
                unit,
                amount_of(get("amount")),
                currency,
                vat,
                &mut assumptions,
            )
        }
        Value::String(text) => parse_price_text(text, &mut assumptions),
        Value::Null => Charge::Unknown("price missing".to_string()),
        _ => Charge::Unknown("price has an unrecognised type".to_string()),
    };

    let (catering, catering_note) = parse_catering(catering_flag, notes);
    Pricing {
        charge,
        min_spend,
        catering,
        catering_note,
        assumptions,
    }
}

/// Free-text prices such as "€4.200 per dagdeel ex. BTW".
fn parse_price_text(text: &str, assumptions: &mut Vec<String>) -> Charge {
    let lower = text.to_lowercase();
    let amount = exact_amount(text);
    let unit = if mentions_any(&lower, &["dagdeel", "half day", "half-day", "halve dag"]) {
        Some(Unit::PerHalfDay)
    } else if mentions_any(&lower, &["per persoon", "per person", " pp", "p.p."]) {
        Some(Unit::PerPerson)
    } else if mentions_any(&lower, &["per dag", "per day", "/day"]) {
        Some(Unit::PerDay)
    } else {
        None
    };
    let words: Vec<&str> = lower
        .split(|c: char| !c.is_alphanumeric())
        .filter(|t| !t.is_empty())
        .collect();
    let currency =
        if lower.contains('€') || words.iter().any(|w| matches!(*w, "eur" | "euro" | "euros")) {
            Some(Currency::Eur)
        } else if lower.contains('$') || lower.contains("usd") {
            Some(Currency::Other("USD".to_string()))
        } else {
            None
        };
    if amount.is_ok() {
        assumptions.push(format!("price read from free text: '{}'", text.trim()));
    }
    build_charge(unit, amount, currency, vat_from_text(&lower), assumptions)
}

/// Combines the catering flag with the notes. A flag never overrides notes that
/// contradict it, and mandatory catering is never dropped.
pub fn parse_catering(flag: &Value, notes: &str) -> (Catering, Option<String>) {
    let lower = notes.to_lowercase();
    let mentions_catering = lower.contains("catering") || lower.contains("caterer");
    let mandatory = mentions_catering && mentions_any(&lower, &MANDATORY_CATERING_WORDS);
    let separate = mentions_catering && mentions_any(&lower, &SEPARATE_CATERING_WORDS);
    let note = mentions_catering.then(|| notes.trim().to_string());

    let catering = match flag {
        Value::Bool(true) if mandatory || separate => Catering::Conflicting(format!(
            "catering flagged as included, but notes say otherwise: '{}'",
            notes.trim()
        )),
        Value::Bool(true) => Catering::Included,
        _ if mandatory => Catering::MandatoryExtra(notes.trim().to_string()),
        Value::Bool(false) => Catering::NotIncluded,
        Value::String(s) if s.trim().eq_ignore_ascii_case("partial") => Catering::Partial,
        Value::Null => Catering::Unknown("catering flag missing".to_string()),
        other => Catering::Unknown(format!("catering flag not recognised: {other}")),
    };
    (catering, note)
}

/// Venue-only cost in EUR at `headcount`, with the calculation spelled out.
/// `vat_rate` is an assumed ceiling (e.g. 0.21), not a verified tax rate.
/// A half-day price is returned as `Uncertain`: it is never multiplied, because
/// neither the event duration nor the booking terms are known.
pub fn estimate_cost(pricing: &Pricing, headcount: u32, vat_rate: f64) -> Estimate {
    let quote = match &pricing.charge {
        Charge::Quoted(q) => q,
        Charge::Unknown(reason) => {
            return Estimate::Unavailable(format!("venue charge unknown: {reason}"))
        }
    };
    if let Currency::Other(code) = &quote.currency {
        return Estimate::Unavailable(format!(
            "priced in {code}: the dataset has no exchange rate, so it cannot be compared with EUR"
        ));
    }

    let units = match quote.unit {
        Unit::PerDay => 1.0,
        Unit::PerPerson => f64::from(headcount),
        Unit::PerHalfDay => {
            return Estimate::Uncertain(UncertainCost {
                quoted: quote.amount,
                unit: quote.unit,
                vat: quote.vat,
                reason: format!(
                    "priced per half-day ({:.2}): event duration and booking terms are not \
                     stated, so no total is estimated",
                    quote.amount
                ),
            })
        }
    };

    let mut steps = Vec::new();
    let mut low = quote.amount * units;
    let base = low;
    steps.push(format!(
        "venue charge {:.2} x {units} ({:?}) = {low:.2} as quoted",
        quote.amount, quote.unit
    ));

    let mut high = match quote.vat {
        Vat::Incl => base,
        Vat::Excl | Vat::Unknown => {
            let gross = base * (1.0 + vat_rate);
            steps.push(format!(
                "VAT not included in quote: assumed ceiling {:.0}% (unverified) -> {gross:.2}",
                vat_rate * 100.0
            ));
            gross
        }
    };

    if let Some(min) = &pricing.min_spend {
        if min.currency != Currency::Eur {
            return Estimate::Unavailable("minimum spend is not in EUR".to_string());
        }
        low = low.max(min.amount);
        high = high.max(min.amount * (1.0 + vat_rate));
        steps.push(format!(
            "minimum spend {:.2} (VAT status unknown) applied as a floor",
            min.amount
        ));
    }

    Estimate::Known(CostEstimate { low, high, steps })
}

// ---- accessibility, wifi, daylight --------------------------------------------

/// Wheelchair access across all required spaces (plenary and breakouts).
pub fn parse_accessibility(value: &Value, notes: &str) -> Accessibility {
    let notes_lower = notes.to_lowercase();
    let stairs_only = notes_lower.contains("stairs only");
    // Breakouts reachable only by stairs fail the requirement, whatever the flag says.
    if stairs_only && notes_lower.contains("breakout") {
        return Accessibility::Failed(format!(
            "notes say the breakout rooms are reachable by stairs only: '{}'",
            notes.trim()
        ));
    }
    match value {
        Value::Bool(true) if stairs_only => Accessibility::Partial(
            "listed as accessible, but notes mention stairs only (conflicting evidence)"
                .to_string(),
        ),
        Value::Bool(true) => Accessibility::Confirmed,
        Value::Bool(false) => {
            Accessibility::Failed("listed as not wheelchair accessible".to_string())
        }
        Value::String(s) => {
            let lower = s.trim().to_lowercase();
            let partial = |why: &str| {
                if stairs_only {
                    Accessibility::Failed(format!("'{}' and notes say stairs only", s.trim()))
                } else {
                    Accessibility::Partial(format!("{why}: '{}'", s.trim()))
                }
            };
            if lower.is_empty() || matches!(lower.as_str(), "unknown" | "n/a" | "?") {
                Accessibility::Unknown("accessibility stated as unknown".to_string())
            } else if lower == "no" || lower == "false" {
                Accessibility::Failed("listed as not wheelchair accessible".to_string())
            } else if lower.starts_with("yes") && lower.contains("except") {
                partial("accessible with exceptions")
            } else if lower == "yes" || lower == "true" {
                if stairs_only {
                    Accessibility::Partial(
                        "listed as accessible, but notes mention stairs only (conflicting evidence)"
                            .to_string(),
                    )
                } else {
                    Accessibility::Confirmed
                }
            } else if mentions_any(&lower, &["ground floor only", "lift", "elevator"]) {
                partial("access limited to some floors")
            } else {
                Accessibility::Unknown(format!("accessibility text not recognised: '{}'", s.trim()))
            }
        }
        Value::Null => Accessibility::Unknown("accessibility missing".to_string()),
        _ => Accessibility::Unknown("accessibility has an unrecognised type".to_string()),
    }
}

/// Words that describe a Wi-Fi problem.
const WIFI_PROBLEM_WORDS: [&str; 17] = [
    "weak",
    "poor",
    "poorly",
    "terrible",
    "awful",
    "bad",
    "unstable",
    "unreliable",
    "slow",
    "spotty",
    "patchy",
    "flaky",
    "laggy",
    "congested",
    "overloaded",
    "unusable",
    "lag",
];
/// Problem words matched by their start ("complaints", "complained", "problems").
const WIFI_PROBLEM_PREFIXES: [&str; 8] = [
    "complain",
    "problem",
    "issue",
    "trouble",
    "outage",
    "disconnect",
    "interrupt",
    "dropout",
];
/// Quality words that become a problem when negated ("not reliable").
const WIFI_QUALITY_WORDS: [&str; 12] = [
    "reliable",
    "stable",
    "good",
    "great",
    "excellent",
    "fast",
    "strong",
    "decent",
    "solid",
    "ok",
    "okay",
    "sufficient",
];
const WIFI_NEGATIONS: [&str; 17] = [
    "no", "not", "never", "without", "hardly", "none", "nothing", "isn", "aren", "don", "doesn",
    "didn", "wasn", "weren", "cannot", "couldn", "wouldn",
];
/// Words that tie a problem to the past or to a fix, so its present state is unclear.
const WIFI_CONTEXT_CUES: [&str; 14] = [
    "resolved",
    "fixed",
    "solved",
    "improved",
    "upgraded",
    "replaced",
    "was",
    "were",
    "previously",
    "formerly",
    "last",
    "used",
    "earlier",
    "since",
];

fn is_wifi_problem(token: &str) -> bool {
    WIFI_PROBLEM_WORDS.contains(&token)
        || token.starts_with("drop") && token.len() <= 8
        || WIFI_PROBLEM_PREFIXES.iter().any(|p| token.starts_with(p))
}

/// True when a negation sits within three words before `tokens[at]` in the same
/// clause ("no complaints", "not very reliable"); "but" ends the negation's reach.
fn wifi_negated(tokens: &[&str], at: usize) -> bool {
    for back in 1..=3 {
        let Some(index) = at.checked_sub(back) else {
            break;
        };
        if tokens[index] == "but" {
            break;
        }
        if WIFI_NEGATIONS.contains(&tokens[index]) {
            return true;
        }
    }
    false
}

/// Wi-Fi assessment from the listing text. Reported problems win over advertised
/// speed; speed alone is not evidence of reliability. Negation and past or
/// resolved problems are read per clause: where the present state is unclear the
/// result is `Unclear`, never a guess in either direction.
pub fn classify_wifi(value: &Value) -> Wifi {
    let Some(text) = text_of(value) else {
        return Wifi {
            verdict: WifiVerdict::Unclear,
            confidence: Confidence::Low,
            evidence: vec![WifiEvidence::NotDescribed],
        };
    };
    let lower = text.to_lowercase();

    let mut positive = Vec::new();
    let mut findings = Vec::new();
    for clause in lower.split([',', ';', '.', '(', ')', ':', '\n']) {
        let tokens: Vec<&str> = clause
            .split(|c: char| !c.is_alphanumeric())
            .filter(|t| !t.is_empty())
            .collect();
        let clause_text = clause.trim().to_string();
        let has_cue = tokens.iter().any(|t| WIFI_CONTEXT_CUES.contains(t));
        for (at, token) in tokens.iter().enumerate() {
            let negated = wifi_negated(&tokens, at);
            if is_wifi_problem(token) {
                findings.push(if negated {
                    WifiEvidence::NegatedProblem(clause_text.clone())
                } else if has_cue {
                    WifiEvidence::Ambiguous(clause_text.clone())
                } else if token.starts_with("complain") {
                    WifiEvidence::ReportedComplaints(clause_text.clone())
                } else {
                    WifiEvidence::ReportedWeak(clause_text.clone())
                });
            } else if WIFI_QUALITY_WORDS.contains(token) {
                if negated {
                    findings.push(if has_cue {
                        WifiEvidence::Ambiguous(clause_text.clone())
                    } else {
                        WifiEvidence::ReportedWeak(clause_text.clone())
                    });
                } else if matches!(*token, "good" | "excellent") {
                    positive.push(WifiEvidence::GoodRating);
                }
            } else if matches!(*token, "fiber" | "fibre" | "dedicated") {
                if negated {
                    findings.push(WifiEvidence::Ambiguous(clause_text.clone()));
                } else if *token == "dedicated" {
                    positive.push(WifiEvidence::DedicatedEventNetwork);
                } else {
                    positive.push(WifiEvidence::Fiber);
                }
            }
        }
    }

    let mut evidence = Vec::new();
    for wanted in [WifiEvidence::DedicatedEventNetwork, WifiEvidence::Fiber] {
        if positive.contains(&wanted) {
            evidence.push(wanted);
        }
    }
    if let Some(mbps) = bandwidth_mbps(&lower) {
        evidence.push(WifiEvidence::Bandwidth { mbps });
    }
    if positive.contains(&WifiEvidence::GoodRating) {
        evidence.push(WifiEvidence::GoodRating);
    }
    evidence.extend(findings);
    if lower.contains("guest") {
        evidence.push(WifiEvidence::GuestOnly);
    }
    if lower.contains("fair") {
        evidence.push(WifiEvidence::FairRating);
    }
    if mentions_any(&lower, &["backup only", "only in"]) {
        evidence.push(WifiEvidence::PartialCoverage(text.clone()));
    }
    if evidence.is_empty() {
        evidence.push(WifiEvidence::Unrecognised(text));
    }

    let has = |wanted: fn(&WifiEvidence) -> bool| evidence.iter().any(wanted);
    let (verdict, confidence) = if has(|e| {
        matches!(
            e,
            WifiEvidence::ReportedComplaints(_) | WifiEvidence::ReportedWeak(_)
        )
    }) {
        (WifiVerdict::Poor, Confidence::High)
    } else if has(|e| {
        matches!(
            e,
            WifiEvidence::Ambiguous(_)
                | WifiEvidence::GuestOnly
                | WifiEvidence::FairRating
                | WifiEvidence::PartialCoverage(_)
        )
    }) {
        (WifiVerdict::Unclear, Confidence::Low)
    } else if has(|e| matches!(e, WifiEvidence::DedicatedEventNetwork)) {
        (WifiVerdict::Acceptable, Confidence::High)
    } else if has(|e| matches!(e, WifiEvidence::Fiber)) {
        (WifiVerdict::Acceptable, Confidence::Medium)
    } else if has(|e| matches!(e, WifiEvidence::GoodRating)) {
        (WifiVerdict::Acceptable, Confidence::Low)
    } else {
        // Speed alone, nothing recognisable: not evidence of reliability.
        (WifiVerdict::Unclear, Confidence::Low)
    };
    Wifi {
        verdict,
        confidence,
        evidence,
    }
}

/// Advertised bandwidth in Mbps ("1 Gbps" -> 1000), if the text gives one.
fn bandwidth_mbps(lower: &str) -> Option<f64> {
    let figure_before = |unit: &str| -> Option<f64> {
        let before = &lower[..lower.find(unit)?];
        let digits: String = before
            .trim_end()
            .chars()
            .rev()
            .take_while(|c| c.is_ascii_digit() || *c == '.')
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect();
        digits.parse().ok()
    };
    figure_before("gbps")
        .map(|g| g * 1000.0)
        .or_else(|| figure_before("mbps"))
}

pub fn classify_daylight(value: &Value) -> Daylight {
    match value {
        Value::Bool(true) => Daylight::Yes,
        Value::Bool(false) => Daylight::No,
        Value::String(s) => {
            let lower = s.trim().to_lowercase();
            if lower.starts_with("yes") {
                Daylight::Yes
            } else if mentions_any(&lower, &["partial", "limited", "mixed"]) {
                Daylight::Partial
            } else if lower == "no" || lower.starts_with("no windows") {
                Daylight::No
            } else {
                Daylight::Unknown
            }
        }
        _ => Daylight::Unknown,
    }
}

// ---- availability -------------------------------------------------------------

/// 0 = Sunday ... 6 = Saturday (Sakamoto's algorithm).
fn weekday(year: i32, month: i32, day: i32) -> i32 {
    const OFFSETS: [i32; 12] = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4];
    let y = if month < 3 { year - 1 } else { year };
    (y + y / 4 - y / 100 + y / 400 + OFFSETS[(month - 1) as usize] + day) % 7
}

/// Which of Tuesday / Thursday the given March days fall on.
fn tue_thu_of_march_days(days: &[u32]) -> (bool, bool) {
    let weekdays: Vec<i32> = days
        .iter()
        .map(|d| weekday(PROVISIONAL_YEAR, 3, *d as i32))
        .collect();
    (weekdays.contains(&2), weekdays.contains(&4))
}

/// A token such as "9" or "11th" read as a day of the month.
fn day_token(token: &str) -> Option<u32> {
    let split = token
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(token.len());
    let (digits, suffix) = token.split_at(split);
    if !(suffix.is_empty() || matches!(suffix, "st" | "nd" | "rd" | "th")) {
        return None;
    }
    digits.parse::<u32>().ok().filter(|n| (1..=31).contains(n))
}

/// Day of the week (0 = Monday) and whether the word is generic ("Thursdays")
/// rather than naming one day ("Thu", "Thursday").
fn weekday_of(token: &str) -> Option<(u8, bool)> {
    let index = match token {
        "mon" | "monday" | "mondays" => 0,
        "tue" | "tues" | "tuesday" | "tuesdays" => 1,
        "wed" | "weds" | "wednesday" | "wednesdays" => 2,
        "thu" | "thur" | "thurs" | "thursday" | "thursdays" => 3,
        "fri" | "friday" | "fridays" => 4,
        "sat" | "saturday" | "saturdays" => 5,
        "sun" | "sunday" | "sundays" => 6,
        _ => return None,
    };
    Some((index, token.ends_with("days")))
}

/// General March availability. Never proves availability on a specific date.
///
/// The text is read by keywords, so anything that could change the meaning
/// (negation, booking remarks, weekday ranges, a booking status mixed with open
/// days) returns `Unknown` instead of a guess. Numbers count as dates only
/// when they follow a single weekday ("Tue 9") or precede the month ("9 March").
pub fn parse_availability(value: &Value) -> Availability {
    let Some(text) = text_of(value) else {
        return Availability::Unknown("availability missing".to_string());
    };
    let lower = text.to_lowercase();
    if matches!(lower.as_str(), "ask" | "unknown" | "n/a") {
        return Availability::Unknown(format!("availability is '{text}'"));
    }
    let unclear = |why: &str| Availability::Unknown(format!("{why}: '{text}'"));

    let tokens: Vec<&str> = lower
        .split(|c: char| !c.is_alphanumeric())
        .filter(|t| !t.is_empty())
        .collect();
    if let Some(year) = tokens
        .iter()
        .filter_map(|t| t.parse::<u32>().ok())
        .find(|n| *n >= 1000)
    {
        if i64::from(year) != i64::from(PROVISIONAL_YEAR) {
            return Availability::Unknown(format!(
                "availability refers to {year}, not the provisional {PROVISIONAL_YEAR}"
            ));
        }
    }

    let weekdays: Vec<u8> = tokens
        .iter()
        .filter_map(|t| weekday_of(t))
        .map(|(day, _)| day)
        .collect();
    let weekdays_range =
        (weekdays.contains(&0) && weekdays.contains(&4)) || tokens.contains(&"weekdays");
    let march = tokens.iter().any(|t| matches!(*t, "march" | "mar"));
    let qualifier_words = mentions_any(&lower, &QUALIFIER_WORDS);

    // A booking status is only read when it is the whole statement.
    if lower.contains("fully booked")
        || lower.contains("fully-booked")
        || lower.contains("sold out")
    {
        let says_open = tokens
            .iter()
            .any(|t| matches!(*t, "open" | "available" | "free" | "vacant"));
        if !weekdays.is_empty() || weekdays_range || says_open {
            return unclear(
                "a booking status and open days are mixed in one text, so no period can be relied on",
            );
        }
        let Some(except_at) = tokens.iter().position(|t| *t == "except") else {
            return if march || tokens.contains(&"q1") {
                Availability::Unavailable(format!("fully booked: '{text}'"))
            } else {
                Availability::Unknown(format!("fully booked, but period unclear: '{text}'"))
            };
        };
        // "fully booked except 9 and 11 March" lists the open days.
        let dates: Vec<u32> = tokens[except_at + 1..]
            .iter()
            .filter_map(|t| day_token(t))
            .collect();
        let (tuesday, thursday) = tue_thu_of_march_days(&dates);
        return if !march {
            Availability::Unknown(format!("open dates listed without a month: '{text}'"))
        } else if tuesday || thursday {
            Availability::Open(OpenDays {
                tuesday,
                thursday,
                dates,
                qualifier: Some(text.clone()),
            })
        } else {
            Availability::Unavailable(format!("no Tuesday or Thursday open: '{text}'"))
        };
    }

    if tokens.iter().any(|t| AVAILABILITY_NEGATIONS.contains(t))
        || lower.contains("n't")
        || lower.contains("n\u{2019}t")
    {
        return unclear("the text contains a negation or booking remark and is not interpreted");
    }
    let range_cue = lower.contains('-')
        || lower.contains('\u{2013}')
        || tokens
            .iter()
            .any(|t| matches!(*t, "to" | "till" | "until" | "through" | "thru"));
    if weekdays.len() >= 2 && range_cue && !weekdays_range {
        return unclear("a weekday range cannot be read reliably");
    }

    // Dates before an "except" clause; numbers after it are exceptions.
    let except_at = tokens.iter().position(|t| *t == "except");
    let before = &tokens[..except_at.unwrap_or(tokens.len())];
    let mut counted = vec![false; before.len()];
    let mut in_list = false;
    for (i, token) in before.iter().enumerate() {
        if day_token(token).is_some() {
            let after_weekday = i > 0 && matches!(weekday_of(before[i - 1]), Some((_, false)));
            let before_month = matches!(before.get(i + 1), Some(&"march") | Some(&"mar"));
            in_list = after_weekday || in_list || before_month;
            counted[i] = in_list;
        } else if *token != "and" {
            in_list = false;
        }
    }
    for i in (0..before.len()).rev() {
        if day_token(before[i]).is_some()
            && !counted[i]
            && before.get(i + 1) == Some(&"and")
            && counted.get(i + 2) == Some(&true)
        {
            counted[i] = true;
        }
    }
    let explicit_dates: Vec<u32> = before
        .iter()
        .zip(&counted)
        .filter(|(_, counted)| **counted)
        .filter_map(|(t, _)| day_token(t))
        .collect();
    // A number that is not a date ("3 slots left") is kept as a caveat.
    let unexplained_number = before
        .iter()
        .zip(&counted)
        .any(|(t, counted)| day_token(t).is_some() && !counted);
    let qualifier = (qualifier_words || unexplained_number).then(|| text.clone());

    let (tuesday, thursday) = if explicit_dates.is_empty() {
        (
            weekdays_range || weekdays.contains(&1),
            weekdays_range || weekdays.contains(&3),
        )
    } else {
        tue_thu_of_march_days(&explicit_dates)
    };
    let any_weekday = weekdays_range || !weekdays.is_empty();

    if tuesday || thursday {
        if march {
            Availability::Open(OpenDays {
                tuesday,
                thursday,
                dates: explicit_dates,
                qualifier,
            })
        } else {
            Availability::Unknown(format!("weekdays stated but no month: '{text}'"))
        }
    } else if any_weekday && march {
        Availability::Unavailable(format!("no Tuesday or Thursday listed: '{text}'"))
    } else {
        Availability::Unknown(format!("availability text not recognised: '{text}'"))
    }
}

// ---- location -------------------------------------------------------------------

/// "Utrecht CS" and "Utrecht Centraal" are the same station.
fn normalize_station(name: &str) -> String {
    let mut words: Vec<&str> = name.split_whitespace().collect();
    if let Some(last) = words.last_mut() {
        if last.eq_ignore_ascii_case("cs") {
            *last = "Centraal";
        }
    }
    words.join(" ")
}

/// Walking minutes from a number or a plain text such as "~10 min", "about 7
/// minutes" or "6". Other units (km, m), ranges, decimals and other means of
/// transport ("5 min by bike") are not read: a wrong figure would score a
/// distant venue as close.
pub fn parse_walk_text(text: &str) -> Option<(u32, bool)> {
    let lower = text.trim().to_lowercase().replace('~', " approx ");
    let mut approx = false;
    let mut words = Vec::new();
    for word in lower.split_whitespace() {
        if matches!(
            word,
            "approx" | "approx." | "approximately" | "about" | "ca" | "ca." | "circa" | "around"
        ) {
            approx = true;
        } else {
            words.push(word);
        }
    }
    let (number, unit) = match words.as_slice() {
        [single] => {
            // "10min" or "10"
            let split = single
                .find(|c: char| !c.is_ascii_digit())
                .unwrap_or(single.len());
            let (digits, unit) = single.split_at(split);
            (digits, if unit.is_empty() { None } else { Some(unit) })
        }
        [number, unit] => (*number, Some(*unit)),
        _ => return None,
    };
    if !matches!(
        unit,
        None | Some("min" | "min." | "mins" | "minute" | "minutes")
    ) {
        return None;
    }
    if number.is_empty() || !number.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    number.parse().ok().map(|minutes| (minutes, approx))
}

pub fn parse_location(station: &Value, city: &Value, walk: &Value) -> Location {
    let station = text_of(station).map(|s| normalize_station(&s));
    let walk = match walk {
        Value::Number(n) => whole_number(n).map_or(Walk::Unknown, |minutes| Walk::Minutes {
            minutes,
            approx: false,
        }),
        Value::String(s) => parse_walk_text(s).map_or(Walk::Unknown, |(minutes, approx)| {
            Walk::Minutes { minutes, approx }
        }),
        _ => Walk::Unknown,
    };

    let city_lower = text_of(city).unwrap_or_default().to_lowercase();
    let class = match &station {
        None => StationClass::Unknown,
        Some(name) => {
            let lower = name.to_lowercase();
            if name == "Utrecht Centraal" {
                StationClass::UtrechtCentraal
            } else if FAR_CITIES
                .iter()
                .any(|c| lower.contains(c) || city_lower.contains(c))
            {
                StationClass::FarForOtherHalf
            } else if lower.starts_with("utrecht ") {
                StationClass::OtherUtrecht
            } else {
                StationClass::OtherCity
            }
        }
    };
    Location {
        station,
        walk,
        class,
    }
}

// ---- staleness and duplicates -----------------------------------------------------

/// Words that say a listing or its price list was last refreshed.
const UPDATE_MARKERS: [&str; 5] = ["updated", "refreshed", "verified", "checked", "revised"];
/// What a price statement is about.
const PRICE_SUBJECTS: [&str; 9] = [
    "rate", "rates", "price", "prices", "pricing", "tarief", "tarieven", "tariff", "fees",
];
const AVAILABILITY_SUBJECTS: [&str; 3] = ["availability", "calendar", "agenda"];
/// Words that tie a subject to a date of validity ("rate from 2025", "valid until 2024").
const FRESHNESS_MARKERS: [&str; 12] = [
    "from",
    "valid",
    "until",
    "till",
    "list",
    "sheet",
    "dated",
    "version",
    "effective",
    "vanaf",
    "geldig",
    "tot",
];

/// Looks for notes that date price or availability information to a year before
/// the export year. A year counts only in the same sentence as a subject and a
/// freshness marker ("Rate from 2025", "Prices valid until 2024", "Price list
/// 2023") or an update marker ("Last updated 2023"), so unrelated years
/// ("Renovated in 2019", "booked in March 2026") are never evidence of
/// staleness. Only the facts the sentence is about are marked, and the original
/// notes are kept as the evidence.
pub fn detect_staleness(notes: &str, reference_year: Option<i32>) -> Option<Staleness> {
    let reference_year = reference_year?;
    let lower = notes.to_lowercase();
    let mut facts: Vec<Fact> = Vec::new();
    let mut oldest: Option<i32> = None;

    for sentence in lower.split(['.', ';', '\n', '|']) {
        let tokens: Vec<&str> = sentence
            .split(|c: char| !c.is_alphanumeric())
            .filter(|t| !t.is_empty())
            .collect();
        let year = tokens
            .iter()
            .filter_map(|t| t.parse::<i32>().ok())
            .find(|y| (2000..=2100).contains(y) && *y < reference_year);
        let Some(year) = year else {
            continue;
        };
        let says = |words: &[&str]| tokens.iter().any(|t| words.contains(t));
        let mut found = Vec::new();
        if says(&UPDATE_MARKERS) {
            found.extend([Fact::Price, Fact::Availability]);
        } else if says(&FRESHNESS_MARKERS) {
            if says(&PRICE_SUBJECTS) {
                found.push(Fact::Price);
            }
            if says(&AVAILABILITY_SUBJECTS) {
                found.push(Fact::Availability);
            }
        }
        if found.is_empty() {
            continue;
        }
        for fact in found {
            if !facts.contains(&fact) {
                facts.push(fact);
            }
        }
        oldest = Some(oldest.map_or(year, |o| o.min(year)));
    }

    let year = oldest?;
    facts.sort_by_key(|f| matches!(f, Fact::Availability));
    Some(Staleness {
        facts,
        year,
        evidence: notes.trim().to_string(),
    })
}

/// Words of the venue name that identify it, without articles, city and
/// station words ("Het Spoorhuis (Utrecht CS)" -> {"spoorhuis"}).
fn core_name(name: &str) -> BTreeSet<String> {
    name.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|t| !t.is_empty() && !NAME_STOPWORDS.contains(t))
        .map(str::to_string)
        .collect()
}

/// Flags venues that share a station and whose core names are the same or one
/// contains the other. Fills `Venue::duplicates` symmetrically; removes nothing
/// and copies no attributes between records.
pub fn detect_duplicates(venues: &mut [Venue]) {
    let keys: Vec<(Option<String>, BTreeSet<String>)> = venues
        .iter()
        .map(|v| (v.location.station.clone(), core_name(&v.name)))
        .collect();

    for i in 0..venues.len() {
        for j in (i + 1)..venues.len() {
            let (station_i, name_i) = &keys[i];
            let (station_j, name_j) = &keys[j];
            let similar = !name_i.is_empty()
                && !name_j.is_empty()
                && station_i.is_some()
                && station_i == station_j
                && (name_i.is_subset(name_j) || name_j.is_subset(name_i));
            if similar {
                let (id_i, id_j) = (venues[i].id.clone(), venues[j].id.clone());
                venues[i].duplicates.push(id_j);
                venues[j].duplicates.push(id_i);
            }
        }
    }
    for venue in venues.iter_mut() {
        venue.duplicates.sort();
    }
}
