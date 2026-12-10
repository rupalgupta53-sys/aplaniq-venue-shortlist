//! Plain-text report for a normal terminal. Pure and deterministic: the same
//! dataset, ranking and requirements always give the same text.
//!
//! Markers: `+` positive factor, `-` reduced points, `?` unknown (earns no
//! points), `!` warning, `>` follow-up action, `x` failed requirement.

use std::collections::BTreeSet;

use serde_json::Value;

use crate::filter::*;
use crate::format::{eur, eur_exact, eur_near, sanitize};
use crate::models::*;
use crate::normalize::{estimate_cost, CAPACITY_CONFIG_WARNING, PROVISIONAL_YEAR};
use crate::ranking::*;

/// Wrapping width. Long warnings wrap; nothing is truncated.
const WIDTH: usize = 92;
/// Longest raw record echoed for an invalid record.
const RAW_LIMIT: usize = 400;

pub fn render(
    dataset: &Dataset,
    ranking: &Ranking,
    req: &Requirements,
    input_label: &str,
) -> String {
    let mut out = String::new();
    out.push_str("VENUE SHORTLIST - annual partner day\n");
    out.push_str("====================================\n");
    assumptions(&mut out, dataset, req, input_label);
    summary(&mut out, dataset, ranking, req);
    eligible_section(&mut out, ranking, req);
    review_section(&mut out, ranking, req);
    rejected_section(&mut out, ranking);
    invalid_section(&mut out, dataset);
    quality_section(&mut out, dataset, ranking, req);
    out
}

// ---- layout helpers -----------------------------------------------------------------

fn heading(out: &mut String, title: &str) {
    out.push_str(&format!("\n=== {title} ===\n"));
}

/// Greedy word wrap. `first` prefixes the first line, `rest` the others.
fn push_wrapped(out: &mut String, first: &str, rest: &str, text: &str) {
    let (first, text) = (sanitize(first), sanitize(text));
    let mut line = first;
    let mut has_word = false;
    let max_word = WIDTH.saturating_sub(rest.chars().count()).max(20);
    for piece in text.split_whitespace() {
        for word in split_long(piece, max_word) {
            let needed = line.chars().count() + usize::from(has_word) + word.chars().count();
            if has_word && needed > WIDTH {
                out.push_str(&line);
                out.push('\n');
                line = rest.to_string();
                has_word = false;
            }
            if has_word {
                line.push(' ');
            }
            line.push_str(&word);
            has_word = true;
        }
    }
    out.push_str(&line);
    out.push('\n');
}

/// Splits a word longer than `max` characters (e.g. compact JSON) into chunks.
fn split_long(word: &str, max: usize) -> Vec<String> {
    let chars: Vec<char> = word.chars().collect();
    chars.chunks(max).map(|c| c.iter().collect()).collect()
}

fn field(out: &mut String, indent: usize, label: &str, text: &str) {
    let first = format!("{}{:<16}", " ".repeat(indent), format!("{label}:"));
    let rest = " ".repeat(first.chars().count());
    push_wrapped(out, &first, &rest, text);
}

fn bullet(out: &mut String, indent: usize, marker: &str, text: &str) {
    let first = format!("{}{marker} ", " ".repeat(indent));
    let rest = " ".repeat(first.chars().count() + 1);
    push_wrapped(out, &first, &rest, text);
}

fn list(items: &[&str]) -> String {
    items.join(", ")
}

// ---- sections ------------------------------------------------------------------------

fn assumptions(out: &mut String, dataset: &Dataset, req: &Requirements, input_label: &str) {
    heading(out, "EVENT ASSUMPTIONS");
    let records = dataset.venues.len() + dataset.invalid.len();
    let exported = dataset
        .exported_at
        .as_deref()
        .map(|e| format!(", exported {e}"))
        .unwrap_or_default();
    field(
        out,
        2,
        "Input",
        &format!("{input_label} ({records} records{exported})"),
    );
    if let Some(source) = &dataset.source {
        field(out, 2, "Data source", source);
    }
    field(
        out,
        2,
        "Headcount",
        &format!(
            "{} guests: the seated plenary must hold {}; at least {} breakout rooms",
            req.headcount, req.headcount, req.min_breakouts
        ),
    );
    field(
        out,
        2,
        "Event period",
        &format!(
            "March {PROVISIONAL_YEAR}, provisional: the client has not confirmed the year or an \
             exact date (mid-March preferred). Listed availability is general and does not \
             prove a specific date."
        ),
    );
    field(
        out,
        2,
        "Preferred days",
        "Thursday preferred, Tuesday acceptable",
    );
    field(
        out,
        2,
        "Location",
        "near Utrecht Centraal or easy by train. Distance only affects ranking (no distance \
         limit); Amsterdam and Eindhoven venues rank lower but are not rejected for it.",
    );
    field(
        out,
        2,
        "Budget",
        &format!("{} (provisional)", eur(req.budget_eur)),
    );
    let scope = match req.budget_scope {
        BudgetScope::AllIn => {
            "all-in: venue and catering together; unknown catering costs need confirmation"
        }
        BudgetScope::VenueOnly => {
            "VENUE-ONLY assessment (--catering-separate): catering is not assessed, so no venue \
             below is shown as meeting the all-in budget"
        }
    };
    field(out, 2, "Budget scope", scope);
    field(
        out,
        2,
        "VAT",
        &format!(
            "where a price excludes VAT, the high estimate adds an assumed {:.0}% ceiling \
             (unverified, not tax advice)",
            req.vat_ceiling * 100.0
        ),
    );
    field(
        out,
        2,
        "Reading notes",
        "A bare capacity number is read as seated capacity (configuration not stated). \
         Estimates cover the venue charge only, not a total event cost. Wheelchair access is \
         the listing's flag, not checked per room. Availability is general, not a booked date.",
    );
    field(
        out,
        2,
        "Legend",
        "'Listing says' and 'Listing notes' quote the source as given; every other line is a \
         reading or a check. Markers: - reduced points, ? unknown (earns no points), ! warning, \
         > follow-up, x failed requirement.",
    );
}

fn summary(out: &mut String, dataset: &Dataset, ranking: &Ranking, req: &Requirements) {
    heading(out, "RESULT");
    let (e, n, r, i) = (
        ranking.eligible.len(),
        ranking.needs_confirmation.len(),
        ranking.rejected.len(),
        dataset.invalid.len(),
    );
    push_wrapped(
        out,
        "  ",
        "  ",
        &format!(
            "{e} eligible, {n} need confirmation, {r} rejected, {i} invalid record(s): {} in total.",
            e + n + r + i
        ),
    );
    top_picks(out, ranking, req);
}

/// Where the first-read answer is: a few lines, Eligible kept apart from Needs confirmation.
fn top_picks(out: &mut String, ranking: &Ranking, req: &Requirements) {
    out.push_str("  Recommended now (every hard requirement confirmed):\n");
    if ranking.eligible.is_empty() {
        out.push_str("    none under these requirements\n");
    }
    for r in ranking.eligible.iter().take(3) {
        let v = r.evaluation.venue;
        let line = format!(
            "#{} {} [{}] - {}/100 - {} - {}",
            r.rank,
            v.name,
            v.id,
            r.total,
            cost_short(&r.evaluation, req),
            walk_short(v)
        );
        push_wrapped(out, "    ", "       ", &line);
    }
    if ranking.eligible.len() > 3 {
        out.push_str(&format!(
            "    ... and {} more under ELIGIBLE VENUES\n",
            ranking.eligible.len() - 3
        ));
    }
    out.push_str(
        "  Worth confirming first (nothing failed, but facts are missing; not recommended yet):\n",
    );
    if ranking.needs_confirmation.is_empty() {
        out.push_str("    none\n");
    }
    for r in ranking.needs_confirmation.iter().take(3) {
        let v = r.evaluation.venue;
        let missing: Vec<&str> = r
            .evaluation
            .unknowns()
            .iter()
            .map(|(id, _)| plain_label(*id))
            .collect();
        let line = format!(
            "#{} {} [{}] - indicative {}/100 - missing: {}",
            r.rank,
            v.name,
            v.id,
            r.total,
            list(&missing)
        );
        push_wrapped(out, "    ", "       ", &line);
    }
    if ranking.needs_confirmation.len() > 3 {
        out.push_str(&format!(
            "    ... and {} more under NEEDS CONFIRMATION (indicative scores can exceed those above)\n",
            ranking.needs_confirmation.len() - 3
        ));
    }
}

/// Short wording for the summary, where "budget" would hide that the catering price is missing.
fn plain_label(id: CheckId) -> &'static str {
    match id {
        CheckId::Budget => "total cost",
        CheckId::Connectivity => "transport details",
        other => other.label(),
    }
}

fn cost_short(e: &Evaluation, req: &Requirements) -> String {
    match &e.estimate {
        Estimate::Known(cost) if (cost.high - cost.low).abs() < 0.5 => format!(
            "venue cost {} for {} guests",
            eur_near(cost.high, req.budget_eur),
            req.headcount
        ),
        Estimate::Known(cost) => format!(
            "venue cost {} to {} for {} guests",
            eur_near(cost.low, req.budget_eur),
            eur_near(cost.high, req.budget_eur),
            req.headcount
        ),
        _ => "price not established".to_string(),
    }
}

fn walk_short(v: &Venue) -> String {
    match (&v.location.station, v.location.walk) {
        (Some(station), Walk::Minutes { minutes, approx }) => {
            format!(
                "{}{minutes} min from {station}",
                if approx { "about " } else { "" }
            )
        }
        (Some(station), Walk::Unknown) => format!("{station}, walking time unknown"),
        (None, _) => "no station listed".to_string(),
    }
}

fn eligible_section(out: &mut String, ranking: &Ranking, req: &Requirements) {
    heading(
        out,
        &format!(
            "ELIGIBLE VENUES ({}) - ranked; every hard requirement confirmed",
            ranking.eligible.len()
        ),
    );
    if ranking.eligible.is_empty() {
        out.push_str("  No venue is currently eligible under these requirements.\n");
    } else {
        push_wrapped(
            out,
            "  ",
            "  ",
            "Before booking any venue below, confirm: the exact date (availability is general), \
             wheelchair access to every room (the listing only gives a flag) and the event Wi-Fi \
             details.",
        );
    }
    for r in &ranking.eligible {
        venue_header(out, r, "score");
        capacity_lines(out, r.evaluation.venue, req);
        price_lines(out, &r.evaluation, req);
        field(out, 4, "Budget", &r.budget_assessment);
        field(out, 4, "Wi-Fi", check_text(&r.evaluation, CheckId::Wifi));
        field(
            out,
            4,
            "Accessibility",
            check_text(&r.evaluation, CheckId::Accessibility),
        );
        field(
            out,
            4,
            "Availability",
            check_text(&r.evaluation, CheckId::Availability),
        );
        listing_lines(out, r.evaluation.venue);
        score_lines(out, r, true);
        warning_lines(out, &r.evaluation);
    }
}

fn review_section(out: &mut String, ranking: &Ranking, req: &Requirements) {
    heading(
        out,
        &format!(
            "NEEDS CONFIRMATION ({}) - nothing failed, but important facts are unknown",
            ranking.needs_confirmation.len()
        ),
    );
    out.push_str(
        "  Scores here are indicative: unknown information earns no points. These venues are\n  \
         ranked separately and are not recommended until the follow-up is answered.\n",
    );
    if ranking.needs_confirmation.is_empty() {
        out.push_str("  No venue needs confirmation.\n");
    }
    for r in &ranking.needs_confirmation {
        venue_header(out, r, "indicative score");
        price_lines(out, &r.evaluation, req);
        listing_lines(out, r.evaluation.venue);
        score_lines(out, r, false);
        out.push_str("    Missing or uncertain:\n");
        for (id, why) in r.evaluation.unknowns() {
            bullet(out, 6, "?", &labelled(id, why));
        }
        for factor in &r.factors {
            if factor.id == FactorId::Daylight && factor.basis == Basis::Unknown {
                bullet(out, 6, "?", "natural daylight: not stated");
            }
        }
        out.push_str("    Follow-up:\n");
        for action in follow_ups(&r.evaluation, req) {
            bullet(out, 6, ">", &action);
        }
        warning_lines(out, &r.evaluation);
    }
}

fn rejected_section(out: &mut String, ranking: &Ranking) {
    heading(
        out,
        &format!(
            "REJECTED VENUES ({}) - at least one hard requirement failed",
            ranking.rejected.len()
        ),
    );
    if ranking.rejected.is_empty() {
        out.push_str("  No venue was rejected.\n");
    }
    for e in &ranking.rejected {
        let v = e.venue;
        out.push('\n');
        push_wrapped(
            out,
            &format!("  * {} ({}), {}", v.name, v.id, v.city),
            "    ",
            "",
        );
        for (id, why) in e.failures() {
            bullet(out, 4, "x", &labelled(id, why));
        }
        let open: Vec<&str> = e.unknowns().iter().map(|(id, _)| id.label()).collect();
        if !open.is_empty() {
            field(out, 4, "Also unknown", &list(&open));
        }
        warning_lines(out, e);
    }
}

fn invalid_section(out: &mut String, dataset: &Dataset) {
    heading(
        out,
        &format!(
            "INVALID RECORDS ({}) - not evaluated, never recommended",
            dataset.invalid.len()
        ),
    );
    if dataset.invalid.is_empty() {
        out.push_str("  None: every record could be read.\n");
    }
    let total = dataset.venues.len() + dataset.invalid.len();
    for record in &dataset.invalid {
        let id = sanitize(record.id.as_deref().unwrap_or("(none)"));
        out.push_str(&format!(
            "\n  Record {} of {total} (array index {}), id: {id}\n",
            record.position + 1,
            record.position
        ));
        field(out, 4, "Problem", &record.reason);
        let raw = record.raw.to_string();
        let shown = if raw.chars().count() > RAW_LIMIT {
            let cut: String = raw.chars().take(RAW_LIMIT).collect();
            format!(
                "{cut} ... ({} more characters)",
                raw.chars().count() - RAW_LIMIT
            )
        } else {
            raw
        };
        field(out, 4, "Raw data", &shown);
    }
}

// ---- venue details ----------------------------------------------------------------------

/// "label: reason", unless the reason already starts with the label.
fn labelled(id: CheckId, why: &str) -> String {
    let label = id.label();
    if why.to_lowercase().starts_with(&label.to_lowercase()) {
        why.to_string()
    } else {
        format!("{label}: {why}")
    }
}

fn check_text<'a>(e: &'a Evaluation, id: CheckId) -> &'a str {
    match e.check(id) {
        Check::Pass(t) | Check::Fail(t) | Check::Unknown(t) => t,
    }
}

fn venue_header(out: &mut String, r: &Ranked, score_label: &str) {
    let v = r.evaluation.venue;
    // The blank line is layout; push_wrapped replaces any newline in its text.
    out.push('\n');
    push_wrapped(
        out,
        &format!(
            "  {}. {} ({}), {}  -  {score_label} {}/100",
            r.rank, v.name, v.id, v.city, r.total
        ),
        "     ",
        "",
    );
}

fn range(min: u32, max: u32) -> String {
    if min == max {
        min.to_string()
    } else {
        format!("{min}-{max}")
    }
}

fn capacity_lines(out: &mut String, v: &Venue, req: &Requirements) {
    let seated = match &v.capacity.seated {
        Seated::Known { min, max } => {
            let basis = match v.capacity.basis {
                CapacityBasis::Theatre => " (theatre)",
                CapacityBasis::Seated => " (seated)",
                CapacityBasis::NotStated => "",
            };
            format!(
                "{} seated for {} guests{basis}",
                range(*min, *max),
                req.headcount
            )
        }
        Seated::Unknown(why) => format!("seated capacity not established ({why})"),
    };
    let standing = v
        .capacity
        .standing
        .map(|s| format!("; standing {s} is not counted"))
        .unwrap_or_default();
    field(
        out,
        4,
        "Capacity",
        &format!("{seated}{standing}. Listing: {}", v.raw_text("capacity")),
    );
    let breakouts = match &v.breakouts {
        Breakouts::Known { min, max, .. } => format!("{} rooms", range(*min, *max)),
        Breakouts::Unknown(why) => format!("not established ({why})"),
    };
    field(
        out,
        4,
        "Breakouts",
        &format!("{breakouts}. Listing: {}", v.raw_text("breakout_rooms")),
    );
}

fn unit_text(unit: Unit) -> &'static str {
    match unit {
        Unit::PerDay => "per day",
        Unit::PerHalfDay => "per half-day",
        Unit::PerPerson => "per person",
    }
}

fn vat_text(vat: Vat) -> &'static str {
    match vat {
        Vat::Incl => "incl. VAT",
        Vat::Excl => "excl. VAT",
        Vat::Unknown => "VAT status not stated",
    }
}

fn catering_text(pricing: &Pricing) -> String {
    let base = match &pricing.catering {
        Catering::Included => "included in the quoted price".to_string(),
        Catering::NotIncluded => "not included; the listing gives no catering price".to_string(),
        Catering::Partial => "only partly included; no price for the rest".to_string(),
        Catering::MandatoryExtra(note) => {
            format!("mandatory and extra, with no price in the listing ('{note}')")
        }
        Catering::Conflicting(note) => format!("contradictory information: {note}"),
        Catering::Unknown(why) => format!("unknown ({why})"),
    };
    match (&pricing.catering, &pricing.catering_note) {
        (Catering::NotIncluded | Catering::Partial | Catering::Unknown(_), Some(note)) => {
            format!("{base}. Listing note: '{note}'")
        }
        _ => base,
    }
}

/// Quoted price, estimate and catering, kept visibly apart.
fn price_lines(out: &mut String, e: &Evaluation, req: &Requirements) {
    let pricing = &e.venue.pricing;
    let quoted = match &pricing.charge {
        Charge::Quoted(q) => {
            let amount = match &q.currency {
                Currency::Eur => eur_exact(q.amount),
                Currency::Other(code) => format!("{code} {}", q.amount),
            };
            format!("{amount} {}, {}", unit_text(q.unit), vat_text(q.vat))
        }
        Charge::Unknown(why) => format!(
            "none usable ({why}). Listing: {}",
            e.venue.raw_text("price")
        ),
    };
    field(out, 4, "Quoted price", &quoted);
    if let Some(min) = &pricing.min_spend {
        let amount = match &min.currency {
            Currency::Eur => eur_exact(min.amount),
            Currency::Other(code) => format!("{code} {}", min.amount),
        };
        field(
            out,
            4,
            "Minimum spend",
            &format!("{amount} ({})", vat_text(min.vat)),
        );
    }
    let estimate = match &e.estimate {
        Estimate::Known(cost) => {
            let amount = if (cost.high - cost.low).abs() < 0.5 {
                eur_near(cost.high, req.budget_eur)
            } else {
                format!(
                    "{} to {}",
                    eur_near(cost.low, req.budget_eur),
                    eur_near(cost.high, req.budget_eur)
                )
            };
            let vat = match &pricing.charge {
                Charge::Quoted(q) if q.vat == Vat::Incl => "VAT included in the quote".to_string(),
                _ => format!(
                    "high figure adds an assumed {:.0}% VAT",
                    req.vat_ceiling * 100.0
                ),
            };
            format!(
                "{amount} for {} guests (venue charge only; {vat})",
                req.headcount
            )
        }
        Estimate::Uncertain(u) => format!("none: {}", u.reason),
        Estimate::Unavailable(why) => format!("none: {why}"),
    };
    field(out, 4, "Estimate", &estimate);
    field(out, 4, "Catering", &catering_text(pricing));
}

fn short_name(id: FactorId) -> &'static str {
    match id {
        FactorId::Connectivity => "location",
        FactorId::Budget => "budget",
        FactorId::Wifi => "Wi-Fi",
        FactorId::Daylight => "daylight",
        FactorId::Capacity => "capacity",
        FactorId::Breakouts => "breakouts",
        FactorId::Day => "day",
    }
}

fn score_lines(out: &mut String, r: &Ranked, show_unknowns: bool) {
    let parts: Vec<String> = r
        .factors
        .iter()
        .map(|f| format!("{} {}/{}", short_name(f.id), f.points, f.max))
        .collect();
    field(
        out,
        4,
        "Score",
        &format!("{} = {}", parts.join(", "), r.total),
    );
    let strengths: Vec<&str> = r
        .factors
        .iter()
        .filter(|f| f.basis == Basis::Established && f.points * 2 >= f.max)
        .map(|f| short_name(f.id))
        .collect();
    if !strengths.is_empty() {
        field(out, 4, "Strengths", &list(&strengths));
    }
    for line in &r.penalties {
        bullet(out, 6, "-", line);
    }
    if show_unknowns {
        for line in &r.unknowns {
            bullet(out, 6, "?", line);
        }
    }
    if !r.listed_below.is_empty() {
        bullet(
            out,
            6,
            "!",
            &format!(
                "listed below {}, a possible duplicate of the same venue (manual review)",
                r.listed_below.join(", ")
            ),
        );
    }
}

fn warning_lines(out: &mut String, e: &Evaluation) {
    // The bare-number capacity caveat is stated once in the banner.
    for warning in e.warnings.iter().filter(|w| *w != CAPACITY_CONFIG_WARNING) {
        bullet(out, 4, "!", warning);
    }
}

/// Longest source text echoed for one listing field or the notes.
const LISTING_FIELD_LIMIT: usize = 120;
const LISTING_NOTES_LIMIT: usize = 300;

fn shorten(text: &str, limit: usize) -> String {
    if text.chars().count() <= limit {
        text.to_string()
    } else {
        let cut: String = text.chars().take(limit).collect();
        format!("{cut}... (truncated)")
    }
}

/// A source value as the listing gave it, quoted, bounded and safe to print.
fn listing_value(v: &Venue, key: &str) -> String {
    match v.raw.get(key) {
        None => "(not given)".to_string(),
        Some(Value::Null) => "null".to_string(),
        Some(Value::String(s)) => format!("\"{}\"", shorten(&sanitize(s), LISTING_FIELD_LIMIT)),
        Some(other) => shorten(&sanitize(&other.to_string()), LISTING_FIELD_LIMIT),
    }
}

/// The raw listing text behind the readings above, kept apart from them.
fn listing_lines(out: &mut String, v: &Venue) {
    let says = [
        ("availability", "availability"),
        ("Wi-Fi", "wifi"),
        ("wheelchair", "wheelchair_accessible"),
        ("daylight", "daylight"),
    ]
    .iter()
    .map(|(label, key)| format!("{label} {}", listing_value(v, key)))
    .collect::<Vec<_>>()
    .join("; ");
    field(out, 4, "Listing says", &says);
    if !v.notes.trim().is_empty() {
        let mut note = format!(
            "\"{}\" (source text, unverified)",
            shorten(&sanitize(&v.notes), LISTING_NOTES_LIMIT)
        );
        if matches!(v.capacity.seated, Seated::Unknown(_))
            && v.notes.chars().any(|c| c.is_ascii_digit())
        {
            note.push_str("; any figure in it is not used as seated capacity");
        }
        field(out, 4, "Listing notes", &note);
    }
}

/// What to ask the venue, one action per open question.
fn follow_ups(e: &Evaluation, req: &Requirements) -> Vec<String> {
    let venue = e.venue;
    let mut actions = Vec::new();
    for (id, _) in e.unknowns() {
        let action = match id {
            CheckId::Capacity => format!(
                "Ask for the seated (theatre-style) plenary capacity for {} guests.",
                req.headcount
            ),
            CheckId::Breakouts => format!(
                "Confirm how many usable breakout rooms exist (at least {} needed).",
                req.min_breakouts
            ),
            CheckId::Accessibility => {
                "Confirm step-free wheelchair access to the plenary and every breakout room."
                    .to_string()
            }
            CheckId::Wifi => {
                "Ask for event Wi-Fi details: dedicated network, capacity for the group, and any \
                 past complaints."
                    .to_string()
            }
            CheckId::Availability => match &venue.staleness {
                Some(s) if s.facts.contains(&Fact::Availability) => format!(
                    "Revalidate availability: the listing dates from {}.",
                    s.year
                ),
                _ => format!(
                    "Confirm a specific Tuesday or Thursday in March {PROVISIONAL_YEAR} \
                     (provisional year)."
                ),
            },
            CheckId::Connectivity => {
                "Confirm the walking or transport connection from the nearest station.".to_string()
            }
            CheckId::Budget => budget_follow_up(e),
        };
        if !actions.contains(&action) {
            actions.push(action);
        }
    }
    if actions.is_empty() {
        actions.push("Confirm daylight in the plenary and breakout rooms.".to_string());
    }
    actions
}

fn budget_follow_up(e: &Evaluation) -> String {
    let venue = e.venue;
    if let Some(s) = venue
        .staleness
        .as_ref()
        .filter(|s| s.facts.contains(&Fact::Price))
    {
        return format!(
            "Request a current price: the listing's price dates from {}.",
            s.year
        );
    }
    match (&e.estimate, &venue.pricing.charge) {
        (Estimate::Unavailable(_), Charge::Quoted(q)) => match &q.currency {
            Currency::Other(code) => format!(
                "Request a EUR quote: the price is in {code}, which is not compared with euros."
            ),
            Currency::Eur => "Clarify the currency of the minimum spend.".to_string(),
        },
        (Estimate::Unavailable(_), Charge::Unknown(_)) => {
            "Request a price quote: the listing has no usable price.".to_string()
        }
        (Estimate::Uncertain(_), _) => {
            "Confirm the event duration and booking terms for the half-day price.".to_string()
        }
        _ if e.scope == BudgetScope::AllIn && venue.pricing.catering != Catering::Included => {
            "Request a total quote including catering (mandatory catering, if any) and confirm \
             the VAT treatment."
                .to_string()
        }
        _ => "Confirm the VAT treatment: the cost fits the budget only if VAT is included."
            .to_string(),
    }
}

// ---- data quality ------------------------------------------------------------------------------

/// Groups of venues that look like the same place, merged transitively.
fn duplicate_groups(venues: &[Venue]) -> Vec<BTreeSet<&str>> {
    let mut groups: Vec<BTreeSet<&str>> = Vec::new();
    for venue in venues.iter().filter(|v| !v.duplicates.is_empty()) {
        let mut members: BTreeSet<&str> = venue.duplicates.iter().map(String::as_str).collect();
        members.insert(venue.id.as_str());
        let (overlapping, separate): (Vec<_>, Vec<_>) = groups
            .into_iter()
            .partition(|g| g.iter().any(|id| members.contains(id)));
        groups = separate;
        for group in overlapping {
            members.extend(group);
        }
        groups.push(members);
    }
    groups.sort();
    groups
}

fn ids_where(venues: &[Venue], keep: impl Fn(&Venue) -> bool) -> Vec<&str> {
    let mut ids: Vec<&str> = venues
        .iter()
        .filter(|v| keep(v))
        .map(|v| v.id.as_str())
        .collect();
    ids.sort();
    ids
}

fn unknown_line(out: &mut String, label: &str, ids: &[&str]) {
    if !ids.is_empty() {
        bullet(
            out,
            4,
            "?",
            &format!("{label} ({}): {}", ids.len(), list(ids)),
        );
    }
}

fn quality_section(out: &mut String, dataset: &Dataset, ranking: &Ranking, req: &Requirements) {
    heading(out, "DATA QUALITY REPORT");
    let venues = &dataset.venues;
    let total = venues.len() + dataset.invalid.len();
    let (e, n, r, i) = (
        ranking.eligible.len(),
        ranking.needs_confirmation.len(),
        ranking.rejected.len(),
        dataset.invalid.len(),
    );
    field(out, 2, "Input records", &total.to_string());
    field(out, 2, "Normalised", &venues.len().to_string());
    field(out, 2, "Invalid", &i.to_string());
    field(
        out,
        2,
        "Accounting",
        &format!(
            "{e} eligible + {n} need confirmation + {r} rejected + {i} invalid = {}",
            e + n + r + i
        ),
    );

    let groups = duplicate_groups(venues);
    field(
        out,
        2,
        "Duplicates",
        &format!(
            "{} group(s) flagged for manual review; none merged or removed",
            groups.len()
        ),
    );
    for group in &groups {
        let names: Vec<String> = group
            .iter()
            .filter_map(|id| venues.iter().find(|v| v.id == *id))
            .map(|v| format!("{} \"{}\"", v.id, v.name))
            .collect();
        bullet(out, 4, "!", &names.join(" / "));
    }

    out.push_str("  Important unknown values (listing gives no usable information):\n");
    let is_priced = |v: &Venue| {
        matches!(
            estimate_cost(&v.pricing, req.headcount, req.vat_ceiling),
            Estimate::Known(_)
        )
    };
    unknown_line(
        out,
        "price cannot be estimated",
        &ids_where(venues, |v| !is_priced(v)),
    );
    unknown_line(
        out,
        "price in a foreign currency",
        &ids_where(
            venues,
            |v| matches!(&v.pricing.charge, Charge::Quoted(q) if q.currency != Currency::Eur),
        ),
    );
    unknown_line(
        out,
        "catering not included or unknown",
        &ids_where(venues, |v| v.pricing.catering != Catering::Included),
    );
    unknown_line(
        out,
        "seated capacity not established",
        &ids_where(venues, |v| matches!(v.capacity.seated, Seated::Unknown(_))),
    );
    unknown_line(
        out,
        "breakout count unclear",
        &ids_where(
            venues,
            |v| !matches!(&v.breakouts, Breakouts::Known { min, max, .. } if min == max || *min >= req.min_breakouts || *max < req.min_breakouts),
        ),
    );
    unknown_line(
        out,
        "wheelchair access not confirmed",
        &ids_where(venues, |v| {
            matches!(
                v.accessibility,
                Accessibility::Partial(_) | Accessibility::Unknown(_)
            )
        }),
    );
    unknown_line(
        out,
        "Wi-Fi reliability not evidenced",
        &ids_where(venues, |v| {
            v.wifi.verdict == WifiVerdict::Unclear
                || (v.wifi.verdict == WifiVerdict::Acceptable
                    && v.wifi.confidence == Confidence::Low)
        }),
    );
    unknown_line(
        out,
        "availability not established",
        &ids_where(venues, |v| {
            matches!(v.availability, Availability::Unknown(_))
        }),
    );
    unknown_line(
        out,
        "station or walking time missing",
        &ids_where(venues, |v| {
            v.location.station.is_none() || v.location.walk == Walk::Unknown
        }),
    );
    unknown_line(
        out,
        "daylight not stated",
        &ids_where(venues, |v| v.daylight == Daylight::Unknown),
    );

    // Lists below follow venue id, never the order of the input file.
    let mut by_id: Vec<&Venue> = venues.iter().collect();
    by_id.sort_by(|a, b| a.id.cmp(&b.id));

    let stale: Vec<String> = by_id
        .iter()
        .filter_map(|v| {
            v.staleness.as_ref().map(|s| {
                let facts: Vec<&str> = s
                    .facts
                    .iter()
                    .map(|f| match f {
                        Fact::Price => "price",
                        Fact::Availability => "availability",
                    })
                    .collect();
                format!("{} ({} from {})", v.id, facts.join(" and "), s.year)
            })
        })
        .collect();
    if !stale.is_empty() {
        bullet(
            out,
            4,
            "!",
            &format!("stale facts, to revalidate: {}", stale.join("; ")),
        );
    }

    let bare = ids_where(venues, |v| {
        v.capacity.basis == CapacityBasis::NotStated
            && matches!(v.capacity.seated, Seated::Known { .. })
    });
    out.push_str("  Normalisation notes:\n");
    let export_year = dataset
        .exported_at
        .as_deref()
        .and_then(|e| e.get(..4)?.parse::<i32>().ok());
    if export_year.is_none() {
        bullet(
            out,
            4,
            "!",
            "the file has no usable export date, so listings that look out of date cannot be \
             detected.",
        );
    }
    bullet(
        out,
        4,
        "!",
        &format!(
            "{} venue(s) give a bare number as capacity; it is provisionally treated as seated \
             plenary capacity (configuration not stated).",
            bare.len()
        ),
    );
    for v in &by_id {
        for note in &v.pricing.assumptions {
            bullet(out, 4, "!", &format!("{}: {note}", v.id));
        }
    }
    bullet(
        out,
        4,
        "!",
        "Accessibility 'yes' is taken from the listing; room-level access is not independently \
         verified.",
    );
}
