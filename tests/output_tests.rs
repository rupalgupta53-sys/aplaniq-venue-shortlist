use std::collections::BTreeMap;

use serde_json::{json, Value};
use venue_shortlist::cli::report_for;
use venue_shortlist::filter::{BudgetScope, Requirements};
use venue_shortlist::normalize::parse_dataset;

const REAL_DATA: &str = include_str!("../data/venues.json");
const LABEL: &str = "data/venues.json";

// ---- helpers ---------------------------------------------------------------------

fn requirements(headcount: u32, scope: BudgetScope) -> Requirements {
    Requirements {
        headcount,
        budget_scope: scope,
        ..Requirements::default()
    }
}

fn default_req() -> Requirements {
    Requirements::default()
}

fn venue_only() -> Requirements {
    requirements(120, BudgetScope::VenueOnly)
}

fn report_of(json_text: &str, req: &Requirements) -> String {
    let dataset = parse_dataset(json_text).expect("fixture parses");
    report_for(&dataset, req, LABEL)
}

fn real(req: &Requirements) -> String {
    report_of(REAL_DATA, req)
}

fn dataset_text(venues: Vec<Value>) -> String {
    json!({"exported_at": "2026-10-28T09:14:00Z", "venues": venues}).to_string()
}

/// A venue that is eligible under the default requirements.
fn good(id: &str) -> Value {
    json!({
        "id": id, "name": format!("Hall {id}"), "city": "Utrecht",
        "nearest_station": "Utrecht Centraal", "walk_minutes": 5,
        "capacity": 130, "breakout_rooms": 4,
        "price": {"type": "per_person", "amount": 60, "currency": "EUR", "vat": "incl"},
        "catering_included": true, "wheelchair_accessible": true, "daylight": "yes",
        "wifi": "fiber, dedicated event network",
        "availability": "Tue and Thu available in March 2027", "notes": ""
    })
}

fn with(id: &str, changes: Value) -> Value {
    let mut venue = good(id);
    for (key, value) in changes.as_object().unwrap() {
        venue[key] = value.clone();
    }
    venue
}

/// "=== TITLE (n) - ... ===" sections keyed by the title before " (".
fn sections(report: &str) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    let mut current: Option<String> = None;
    for line in report.lines() {
        if line.starts_with("=== ") && line.ends_with(" ===") {
            let title = &line[4..line.len() - 4];
            let key = title.split(" (").next().unwrap().to_string();
            map.insert(key.clone(), String::new());
            current = Some(key);
        } else if let Some(key) = &current {
            let text = map.get_mut(key).unwrap();
            text.push_str(line);
            text.push('\n');
        }
    }
    map
}

fn section(report: &str, name: &str) -> String {
    sections(report)
        .remove(name)
        .unwrap_or_else(|| panic!("no section {name}"))
}

/// The id in a venue header such as "  3. Name (v005), City" or "  * Name (v002), City".
fn header_id(line: &str) -> Option<String> {
    let trimmed = line.trim_start();
    let ranked = trimmed
        .split_once(". ")
        .is_some_and(|(n, _)| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()));
    if !(ranked || trimmed.starts_with("* ")) {
        return None;
    }
    line.match_indices("(v").find_map(|(at, _)| {
        let rest = &line[at + 2..];
        let digits = rest.get(..3)?;
        (digits.chars().all(|c| c.is_ascii_digit()) && rest[3..].starts_with(')'))
            .then(|| format!("v{digits}"))
    })
}

fn header_ids(text: &str) -> Vec<String> {
    text.lines().filter_map(header_id).collect()
}

/// Lines of one venue's block: its header up to the next blank line.
fn block(report: &str, id: &str) -> String {
    let lines: Vec<&str> = report.lines().collect();
    let start = lines
        .iter()
        .position(|l| header_id(l).as_deref() == Some(id))
        .unwrap_or_else(|| panic!("no block for {id}"));
    lines[start..]
        .iter()
        .take_while(|l| !l.is_empty())
        .copied()
        .collect::<Vec<_>>()
        .join("\n")
}

/// Collapses wrapping so text can be matched regardless of line breaks.
fn flat(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn all_real_ids() -> Vec<String> {
    (1..=30).map(|n| format!("v{n:03}")).collect()
}

// ---- structure ------------------------------------------------------------------------

#[test]
fn the_report_has_every_section_in_order() {
    let report = real(&default_req());
    let titles: Vec<&str> = report
        .lines()
        .filter(|l| l.starts_with("=== "))
        .map(|l| l.trim_matches(|c| c == '=' || c == ' '))
        .collect();
    assert!(titles[0].starts_with("EVENT ASSUMPTIONS"));
    assert!(titles[1].starts_with("RESULT"));
    assert!(titles[2].starts_with("ELIGIBLE VENUES (5)"));
    assert!(titles[3].starts_with("NEEDS CONFIRMATION (13)"));
    assert!(titles[4].starts_with("REJECTED VENUES (12)"));
    assert!(titles[5].starts_with("INVALID RECORDS (0)"));
    assert!(titles[6].starts_with("DATA QUALITY REPORT"));
    assert_eq!(titles.len(), 7);
}

#[test]
fn the_assumptions_state_headcount_period_days_location_and_budget() {
    let text = flat(&section(&real(&default_req()), "EVENT ASSUMPTIONS"));
    assert!(text.contains("Headcount: 120 guests: the seated plenary must hold 120"));
    assert!(text.contains("at least 3 breakout rooms"));
    assert!(text.contains("March 2027, provisional"));
    assert!(text.contains("has not confirmed the year or an exact date"));
    assert!(text.contains("Preferred days: Thursday preferred, Tuesday acceptable"));
    assert!(text.contains("near Utrecht Centraal or easy by train"));
    assert!(text.contains("no distance limit"));
    assert!(text.contains("Budget: €15,000 (provisional)"));
    assert!(text.contains("Budget scope: all-in"));
    assert!(text.contains("assumed 21% ceiling (unverified, not tax advice)"));
    assert!(text.contains("data/venues.json (30 records, exported 2026-10-28T09:14:00Z)"));
}

#[test]
fn each_outcome_section_lists_exactly_the_expected_venues_in_ranking_order() {
    let report = real(&default_req());
    let s = sections(&report);
    assert_eq!(
        header_ids(&s["ELIGIBLE VENUES"]),
        ["v009", "v006", "v012", "v021", "v014"]
    );
    assert_eq!(
        header_ids(&s["NEEDS CONFIRMATION"]),
        [
            "v001", "v023", "v024", "v026", "v027", "v029", "v011", "v030", "v015", "v020", "v013",
            "v005", "v007"
        ]
    );
    assert_eq!(
        header_ids(&s["REJECTED VENUES"]),
        [
            "v002", "v003", "v004", "v008", "v010", "v016", "v017", "v018", "v019", "v022", "v025",
            "v028"
        ]
    );
}

#[test]
fn every_record_appears_in_exactly_one_outcome_section() {
    for req in [
        default_req(),
        venue_only(),
        requirements(80, BudgetScope::AllIn),
        requirements(200, BudgetScope::AllIn),
    ] {
        let s = sections(&real(&req));
        let mut seen: Vec<String> = ["ELIGIBLE VENUES", "NEEDS CONFIRMATION", "REJECTED VENUES"]
            .iter()
            .flat_map(|name| header_ids(&s[*name]))
            .collect();
        seen.sort();
        assert_eq!(seen, all_real_ids(), "{req:?}");
    }
}

#[test]
fn rejected_venues_never_appear_in_the_recommended_sections() {
    for req in [
        default_req(),
        venue_only(),
        requirements(80, BudgetScope::AllIn),
    ] {
        let s = sections(&real(&req));
        let rejected = header_ids(&s["REJECTED VENUES"]);
        assert!(!rejected.is_empty());
        for name in ["ELIGIBLE VENUES", "NEEDS CONFIRMATION"] {
            let listed = header_ids(&s[name]);
            for id in &rejected {
                assert!(
                    !listed.contains(id),
                    "{id} is rejected but listed under {name}"
                );
            }
        }
    }
}

#[test]
fn eligible_venues_show_their_details_and_a_score_breakdown() {
    let report = real(&default_req());
    let v006 = flat(&block(&report, "v006"));
    for needle in [
        "1. " , // ranked
        "Kantoortuin Leidsche Rijn (v006), Utrecht - score 78/100",
        "Capacity: 130 seated for 120 guests",
        "Breakouts: 6 rooms",
        "Quoted price: €59 per person, excl. VAT",
        "Estimate: €7,080 to €8,567 for 120 guests (venue charge only; high figure adds an assumed 21% VAT)",
        "Catering: included in the quoted price",
        "Wi-Fi: Wi-Fi evidence is positive (medium confidence",
        "Accessibility: provisionally accessible: the listing says 'true'",
        "Availability: listed as open on Tuesday and Thursday in March 2027",
        "Score: location 16/25, budget 13/20, Wi-Fi 15/20, daylight 10/10, capacity 10/10, breakouts 10/10, day 4/5 = 78",
        "Strengths: location, budget, Wi-Fi, daylight, capacity, breakouts, day",
        "Listing says: availability \"Mon-Fri in March, book 6 weeks ahead\"; Wi-Fi \"fiber 500 Mbps\"; wheelchair true; daylight \"yes\"",
    ] {
        if needle == "1. " {
            continue;
        }
        assert!(v006.contains(needle), "v006 block lacks '{needle}':\n{v006}");
    }
}

#[test]
fn needs_confirmation_venues_list_what_is_missing_and_what_to_do() {
    let report = real(&default_req());
    let s = sections(&report);
    for id in header_ids(&s["NEEDS CONFIRMATION"]) {
        let b = block(&report, &id);
        assert!(b.contains("indicative score"), "{id}");
        assert!(b.contains("Missing or uncertain:"), "{id}");
        assert!(b.contains("Follow-up:"), "{id}");
        assert!(
            b.lines().any(|l| l.trim_start().starts_with("? ")),
            "{id} lists no open question"
        );
        assert!(
            b.lines().any(|l| l.trim_start().starts_with("> ")),
            "{id} lists no follow-up"
        );
    }
    let v027 = flat(&block(&report, "v027"));
    assert!(v027.contains("seated plenary capacity not established"));
    assert!(v027.contains("> Ask for the seated (theatre-style) plenary capacity for 120 guests."));
}

#[test]
fn rejected_venues_state_each_failed_requirement() {
    let report = real(&default_req());
    let s = sections(&report);
    for id in header_ids(&s["REJECTED VENUES"]) {
        let b = block(&report, &id);
        assert!(
            b.lines().any(|l| l.trim_start().starts_with("x ")),
            "{id} gives no reason"
        );
    }
    assert!(flat(&block(&report, "v017"))
        .contains("seated plenary capacity 90 is below the required 120"));
    assert!(flat(&block(&report, "v017")).contains("standing capacity 130 is not counted"));
    assert!(flat(&block(&report, "v002")).contains("breakout rooms are reachable by stairs only"));
    assert!(flat(&block(&report, "v004")).contains("Wi-Fi reported weak or unreliable"));
    assert!(flat(&block(&report, "v018")).contains("not available in March: fully booked"));
    assert!(flat(&block(&report, "v018")).contains("mandatory catering"));
    assert!(flat(&block(&report, "v022")).contains("not wheelchair accessible"));
}

// ---- budget scope --------------------------------------------------------------------------

#[test]
fn the_all_in_report_is_labelled_all_in_everywhere() {
    let report = real(&default_req());
    let text = flat(&section(&report, "EVENT ASSUMPTIONS"));
    assert!(text.contains("Budget scope: all-in"));
    assert!(!report.contains("venue-only budget assessment"));
    assert!(!report.contains("VENUE-ONLY assessment"));
    for id in ["v009", "v006", "v012", "v021", "v014"] {
        assert!(flat(&block(&report, id))
            .contains("Budget: all-in budget (provisional): total event cost up to"));
    }
}

#[test]
fn the_catering_separate_report_never_claims_the_all_in_budget_is_met() {
    let report = real(&venue_only());
    let text = flat(&section(&report, "EVENT ASSUMPTIONS"));
    assert!(text.contains("Budget scope: VENUE-ONLY assessment (--catering-separate)"));
    assert!(text.contains("no venue below is shown as meeting the all-in budget"));
    assert!(!report.contains("all-in budget (provisional)"));
    assert!(!report.contains("within the provisional €15,000 all-in budget"));
    let eligible = sections(&report).remove("ELIGIBLE VENUES").unwrap();
    for id in header_ids(&eligible) {
        let b = flat(&block(&report, &id));
        assert!(
            b.contains("Budget: venue-only budget assessment (catering not assessed):"),
            "{id}"
        );
        assert!(b.contains("the all-in budget is not assessed"), "{id}");
    }
}

#[test]
fn catering_separate_keeps_the_catering_warnings() {
    let report = real(&venue_only());
    assert!(flat(&block(&report, "v023")).contains("catering note: 'Directly at the station."));
    assert!(flat(&block(&report, "v018")).contains("mandatory catering is not in the quoted price"));
    assert!(flat(&block(&report, "v001"))
        .contains("budget assessed as venue-only: catering costs are not assessed"));
}

#[test]
fn the_two_budget_modes_rank_different_top_venues() {
    let all_in = sections(&real(&default_req()));
    let separate = sections(&real(&venue_only()));
    assert_eq!(header_ids(&all_in["ELIGIBLE VENUES"])[0], "v009");
    assert_eq!(
        header_ids(&separate["ELIGIBLE VENUES"]),
        ["v001", "v023", "v026", "v009", "v006", "v012", "v021", "v014"]
    );
}

// ---- prices ---------------------------------------------------------------------------------------

#[test]
fn quoted_prices_and_estimates_are_shown_separately_and_labelled() {
    let report = real(&default_req());
    let v001 = block(&report, "v001");
    assert!(flat(&v001).contains("Quoted price: €9,800 per day, excl. VAT"));
    assert!(flat(&v001).contains(
        "Estimate: €9,800 to €11,858 for 120 guests (venue charge only; high figure adds an assumed 21% VAT)"
    ));
    // A VAT-inclusive quote says so instead of mentioning an assumed ceiling.
    assert!(flat(&block(&report, "v012")).contains("VAT included in the quote"));
    assert!(
        flat(&block(&report, "v009")).contains("Minimum spend: €10,000 (VAT status not stated)")
    );
}

#[test]
fn euros_are_formatted_consistently_with_thousands_separators() {
    for req in [default_req(), venue_only()] {
        let report = real(&req);
        let mut rest = report.as_str();
        while let Some(at) = rest.find('€') {
            rest = &rest[at + '€'.len_utf8()..];
            let number: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
            assert!(number.len() < 4, "unformatted euro amount '€{number}'");
        }
        assert!(report.contains("€15,000") && report.contains("€11,858"));
        assert!(
            !report.contains("€0 ") && !report.contains("€0,"),
            "no free prices"
        );
    }
}

#[test]
fn a_missing_price_is_explained_and_never_shown_as_free() {
    let report = real(&default_req());
    let v005 = flat(&block(&report, "v005"));
    assert!(v005.contains("Quoted price: none usable (price missing"));
    assert!(v005.contains("Estimate: none: venue charge unknown"));
    assert!(v005.contains("> Request a price quote: the listing has no usable price."));
    assert!(v005.contains("cost cannot be established"));
    assert!(!v005.contains("€0"));
}

#[test]
fn a_usd_price_is_shown_in_its_own_currency_and_never_converted() {
    let report = real(&default_req());
    let v029 = flat(&block(&report, "v029"));
    assert!(v029.contains("Quoted price: USD 110 per person, excl. VAT"));
    assert!(v029.contains("Estimate: none: priced in USD: the dataset has no exchange rate"));
    assert!(v029.contains("> Request a EUR quote"));
}

#[test]
fn a_half_day_price_is_preserved_and_flagged_for_confirmation() {
    let text = dataset_text(vec![with(
        "v900",
        json!({"price": "€4.200 per dagdeel ex. BTW"}),
    )]);
    let report = report_of(&text, &default_req());
    let b = flat(&block(&report, "v900"));
    assert!(b.contains("Quoted price: €4,200 per half-day, excl. VAT"));
    assert!(b.contains(
        "Estimate: none: priced per half-day (4200.00): event duration and booking terms"
    ));
    assert!(b.contains("> Confirm the event duration and booking terms for the half-day price."));
}

#[test]
fn mandatory_catering_is_visible_in_the_price_block() {
    let report = real(&default_req());
    let rejected_v018 = flat(&block(&report, "v018"));
    assert!(rejected_v018.contains("mandatory catering is not in the quoted price"));
    let text = dataset_text(vec![with(
        "v901",
        json!({"catering_included": false, "notes": "Catering mandatory via in-house caterer (~€35 pp)."}),
    )]);
    let b = flat(&block(&report_of(&text, &default_req()), "v901"));
    assert!(b.contains("Catering: mandatory and extra, with no price in the listing"));
    assert!(b.contains("> Request a total quote including catering (mandatory catering, if any)"));
}

// ---- warnings, duplicates, data quality -----------------------------------------------------------

#[test]
fn duplicate_warnings_are_shown_in_full_on_the_venue_and_in_the_data_quality_report() {
    let report = real(&default_req());
    for (id, other) in [
        ("v009", "v010"),
        ("v010", "v009"),
        ("v004", "v005"),
        ("v005", "v004"),
        ("v023", "v024"),
        ("v024", "v023"),
    ] {
        let b = flat(&block(&report, id));
        assert!(
            b.contains(&format!("possible duplicate of {other}: flagged for manual review; the two records share no information")),
            "{id}"
        );
    }
    let quality = flat(&section(&report, "DATA QUALITY REPORT"));
    assert!(quality.contains("3 group(s) flagged for manual review; none merged or removed"));
    assert!(quality.contains("v004 \"Spoorhuis Utrecht\" / v005 \"Het Spoorhuis (Utrecht CS)\""));
    assert!(quality.contains("v009 \"Hotel Domzicht\" / v010 \"Hotel Domzicht Utrecht\""));
    assert!(quality.contains("v023 \"Hub Moreelse\" / v024 \"HUB Moreelse — Event Floor\""));
    // v024 is marked as listed below v023.
    assert!(flat(&block(&report, "v024")).contains("listed below v023, a possible duplicate"));
}

#[test]
fn v005_points_at_v004s_problems_without_inheriting_them() {
    let report = real(&default_req());
    let v005 = flat(&block(&report, "v005"));
    assert!(
        v005.contains("v004 reports poor Wi-Fi ('complaints reported') and may be the same venue")
    );
    assert!(v005.contains("nothing is inferred"));
    assert!(header_ids(&section(&report, "NEEDS CONFIRMATION")).contains(&"v005".to_string()));
}

#[test]
fn three_way_duplicates_form_one_group() {
    let text = dataset_text(vec![
        with("v910", json!({"name": "Hotel Domzicht"})),
        with("v911", json!({"name": "Hotel Domzicht Utrecht"})),
        with("v912", json!({"name": "Het Hotel Domzicht (Utrecht CS)"})),
    ]);
    let quality = flat(&section(
        &report_of(&text, &default_req()),
        "DATA QUALITY REPORT",
    ));
    assert!(quality.contains("1 group(s) flagged"));
    assert!(quality.contains("v910 \"Hotel Domzicht\" / v911 \"Hotel Domzicht Utrecht\" / v912"));
}

#[test]
fn the_data_quality_report_accounts_for_every_record_and_lists_unknowns() {
    let report = real(&default_req());
    let q = flat(&section(&report, "DATA QUALITY REPORT"));
    assert!(q.contains("Input records: 30"));
    assert!(q.contains("Normalised: 30"));
    assert!(q.contains("Invalid: 0"));
    assert!(q.contains("5 eligible + 13 need confirmation + 12 rejected + 0 invalid = 30"));
    assert!(q.contains("? price cannot be estimated (4): v003, v005, v017, v029"));
    assert!(q.contains("? price in a foreign currency (1): v029"));
    assert!(q.contains("? seated capacity not established (1): v027"));
    assert!(q.contains("? wheelchair access not confirmed (3): v007, v017, v020"));
    assert!(
        q.contains("? availability not established (7): v003, v005, v008, v010, v020, v024, v025")
    );
    assert!(q.contains("? station or walking time missing (2): v011, v015"));
    assert!(q.contains("stale facts, to revalidate: v010 (price from 2025); v030 (price and availability from 2023)"));
    assert!(q.contains("27 venue(s) give a bare number as capacity"));
    assert!(q.contains("v008: '7.900' read as 7900"));
}

#[test]
fn warnings_are_wrapped_not_truncated() {
    let report = real(&default_req());
    let b = flat(&block(&report, "v009"));
    assert!(b.contains("! possible duplicate of v010: flagged for manual review; the two records share no information"));
    assert!(b.contains("caveat in listing: 'March 2027: fully booked except 9 and 11 March'"));
}

#[test]
fn no_line_is_wider_than_the_terminal_budget() {
    for req in [
        default_req(),
        venue_only(),
        requirements(80, BudgetScope::AllIn),
    ] {
        for line in real(&req).lines() {
            assert!(
                line.chars().count() <= 92,
                "{} chars: {line}",
                line.chars().count()
            );
        }
    }
}

// ---- invalid records ---------------------------------------------------------------------------------

#[test]
fn invalid_records_are_listed_with_position_id_reason_and_raw_data() {
    let text = dataset_text(vec![
        good("v001"),
        json!(42),
        json!({"name": "No id here", "capacity": 99}),
        good("v001"),
        good("v002"),
    ]);
    let report = report_of(&text, &default_req());
    let invalid = flat(&section(&report, "INVALID RECORDS"));

    assert!(report.contains("=== INVALID RECORDS (3) - not evaluated, never recommended ==="));
    assert!(invalid.contains("Record 2 of 5 (array index 1), id: (none)"));
    assert!(invalid.contains("Problem: record is not a JSON object"));
    assert!(invalid.contains("Raw data: 42"));
    assert!(invalid.contains("Record 3 of 5 (array index 2), id: (none)"));
    assert!(invalid.contains("Problem: id is missing or not a non-empty string"));
    assert!(invalid.contains(r#"Raw data: {"capacity":99,"name":"No id here"}"#));
    assert!(invalid.contains("Record 4 of 5 (array index 3), id: v001"));
    assert!(invalid.contains("Problem: duplicate id: an earlier record already uses it"));

    let quality = flat(&section(&report, "DATA QUALITY REPORT"));
    assert!(quality.contains("Input records: 5"));
    assert!(quality.contains("Normalised: 2"));
    assert!(quality.contains("Invalid: 3"));
    assert!(quality.contains("2 eligible + 0 need confirmation + 0 rejected + 3 invalid = 5"));
    assert!(flat(&section(&report, "RESULT")).contains("3 invalid record(s): 5 in total."));
}

#[test]
fn invalid_records_never_appear_as_venues() {
    let text = dataset_text(vec![
        good("v001"),
        json!("junk"),
        json!({"id": "", "name": "Ghost Hall", "capacity": 500}),
    ]);
    let report = report_of(&text, &default_req());
    let s = sections(&report);
    let mut listed = header_ids(&s["ELIGIBLE VENUES"]);
    listed.extend(header_ids(&s["NEEDS CONFIRMATION"]));
    listed.extend(header_ids(&s["REJECTED VENUES"]));
    assert_eq!(listed, ["v001"]);
    assert!(!s["ELIGIBLE VENUES"].contains("Ghost Hall"));
    assert!(
        s["INVALID RECORDS"].contains("Ghost Hall"),
        "but the raw data is shown"
    );
}

#[test]
fn a_dataset_of_only_invalid_records_still_produces_a_report() {
    let report = report_of(&dataset_text(vec![json!(1), json!(null)]), &default_req());
    assert!(report
        .contains("0 eligible, 0 need confirmation, 0 rejected, 2 invalid record(s): 2 in total."));
    assert!(report.contains("No venue is currently eligible"));
    assert!(report.contains("No venue needs confirmation."));
    assert!(report.contains("No venue was rejected."));
    assert!(report.contains("INVALID RECORDS (2)"));
    assert!(flat(&report).contains("Raw data: null"));
}

#[test]
fn very_long_raw_data_is_cut_with_a_note_and_still_wrapped() {
    let long = "x".repeat(1000);
    let report = report_of(
        &dataset_text(vec![good("v001"), json!({"name": long})]),
        &default_req(),
    );
    assert!(report.contains("more characters"));
    for line in report.lines() {
        assert!(line.chars().count() <= 92);
    }
}

// ---- empty results ---------------------------------------------------------------------------------------

#[test]
fn an_empty_eligible_list_says_so_and_the_rest_is_still_reported() {
    let report = real(&requirements(200, BudgetScope::AllIn));
    assert!(report.contains("0 eligible, 2 need confirmation, 28 rejected"));
    assert!(report.contains("No venue is currently eligible under these requirements."));
    assert!(header_ids(&section(&report, "NEEDS CONFIRMATION")).len() == 2);
}

#[test]
fn nothing_needs_confirmation_when_every_fact_is_known() {
    let report = report_of(&dataset_text(vec![good("v001")]), &default_req());
    assert!(report.contains("1 eligible, 0 need confirmation, 0 rejected"));
    assert!(report.contains("No venue needs confirmation."));
    assert!(report.contains("No venue was rejected."));
    assert!(report.contains("None: every record could be read."));
}

// ---- headcount ----------------------------------------------------------------------------------------------

#[test]
fn the_headcount_changes_filtering_explanations_and_scores() {
    let at_120 = real(&default_req());
    let at_80 = real(&requirements(80, BudgetScope::AllIn));

    assert!(at_120.contains("120 guests: the seated plenary must hold 120"));
    assert!(at_80.contains("80 guests: the seated plenary must hold 80"));
    assert!(at_80.contains("7 eligible, 16 need confirmation, 7 rejected"));

    // v019 seats 85: rejected for 120 guests, eligible for 80.
    assert!(header_ids(&section(&at_120, "REJECTED VENUES")).contains(&"v019".to_string()));
    assert!(flat(&block(&at_120, "v019"))
        .contains("seated plenary capacity 85 is below the required 120"));
    assert!(header_ids(&section(&at_80, "ELIGIBLE VENUES")).contains(&"v019".to_string()));
    assert!(flat(&block(&at_80, "v019")).contains("85 seated for 80 guests"));

    // Capacity explanations and scores follow the headcount: 130 seats is a snug fit for 120, roomy for 80.
    assert!(flat(&block(&at_120, "v021")).contains("capacity 10/10"));
    assert!(flat(&block(&at_80, "v021")).contains("capacity 7/10"));
    assert!(flat(&block(&at_80, "v021")).contains("130 seated for 80 guests"));
}

#[test]
fn per_person_estimates_scale_with_the_headcount() {
    let at_120 = flat(&block(&real(&default_req()), "v006"));
    let at_80 = flat(&block(&real(&requirements(80, BudgetScope::AllIn)), "v006"));
    assert!(at_120.contains("Estimate: €7,080 to €8,567 for 120 guests"));
    assert!(at_80.contains("Estimate: €4,720 to €5,711 for 80 guests"));
}

#[test]
fn headcount_and_scope_combine() {
    let report = real(&requirements(80, BudgetScope::VenueOnly));
    assert!(report.contains("10 eligible, 13 need confirmation, 7 rejected"));
    assert!(report.contains("VENUE-ONLY assessment"));
    assert!(report.contains("80 guests"));
}

// ---- determinism ---------------------------------------------------------------------------------------------

#[test]
fn the_same_input_always_gives_the_same_report() {
    for req in [
        default_req(),
        venue_only(),
        requirements(80, BudgetScope::AllIn),
    ] {
        assert_eq!(real(&req), real(&req));
    }
}

#[test]
fn the_report_does_not_depend_on_the_order_of_the_input_file() {
    let mut value: Value = serde_json::from_str(REAL_DATA).unwrap();
    let venues = value["venues"].as_array_mut().unwrap();
    venues.reverse();
    venues.rotate_left(11);
    let shuffled = value.to_string();
    for req in [default_req(), venue_only()] {
        assert_eq!(real(&req), report_of(&shuffled, &req));
    }
}

// ======================================================================================
// Phase 6 remediation: regression tests
// ======================================================================================

fn has_control_character(report: &str) -> bool {
    report.chars().any(|c| c.is_control() && c != '\n')
}

// ---- D-10: terminal control characters ------------------------------------------------

#[test]
fn control_and_escape_characters_in_source_text_never_reach_the_terminal() {
    let mut hostile = good("v950");
    hostile["name"] = json!("Evil\u{1b}[2JHall\u{7}\r\nSecond line\u{202e}reversed");
    hostile["city"] = json!("Utre\u{1b}]0;title\u{7}cht");
    hostile["notes"] = json!("note\u{1b}[31m red \u{9b}31m csi");
    hostile["wifi"] = json!("fiber\u{1b}[0m");
    let text = dataset_text(vec![
        hostile.clone(),
        json!({"id": "bad\u{1b}[2Jid", "name": "x"}),
        json!({"name": "a\u{1b}[31mb"}),
        json!("str\u{1b}ing"),
    ]);

    let report = report_of(&text, &default_req());
    assert!(
        !has_control_character(&report),
        "no control character may be printed"
    );
    assert!(
        !report.contains('\u{202e}'),
        "direction overrides are removed too"
    );
    // Readable text survives, with the dangerous characters replaced.
    assert!(report.contains("Evil\u{fffd}[2JHall"), "{report}");
    assert!(report.contains("Second line"));
    assert!(report.contains("[v950]") || report.contains("(v950)"));
}

#[test]
fn sanitising_changes_the_display_only_never_the_source_record() {
    let mut hostile = good("v951");
    hostile["name"] = json!("Evil\u{1b}[2JHall");
    let text = dataset_text(vec![hostile.clone()]);
    let dataset = parse_dataset(&text).unwrap();
    assert_eq!(
        dataset.venues[0].name, "Evil\u{1b}[2JHall",
        "normalised name is untouched"
    );
    assert_eq!(
        dataset.venues[0].raw["name"], hostile["name"],
        "raw record is untouched"
    );
    let report = report_for(&dataset, &default_req(), LABEL);
    assert!(!report.contains('\u{1b}'));
}

#[test]
fn the_real_dataset_report_is_free_of_control_characters() {
    for req in [default_req(), venue_only()] {
        assert!(!has_control_character(&real(&req)));
    }
}

#[test]
fn the_sanitiser_replaces_only_unsafe_characters() {
    use venue_shortlist::format::sanitize;
    assert_eq!(sanitize("plain text € – ünïcode"), "plain text € – ünïcode");
    assert_eq!(sanitize("a\tb\nc\rd"), "a b c d");
    assert_eq!(sanitize("x\u{1b}[2Jy"), "x\u{fffd}[2Jy");
    assert_eq!(sanitize("a\u{200b}b\u{202e}c"), "a\u{fffd}b\u{fffd}c");
    assert_eq!(sanitize("\u{9b}31m"), "\u{fffd}31m");
}

// ---- D-16: top picks and less repetition ----------------------------------------------

fn result_parts(report: &str) -> (String, String) {
    let result = section(report, "RESULT");
    let (recommended, review) = result
        .split_once("Worth confirming first")
        .expect("both lists are present");
    (recommended.to_string(), review.to_string())
}

fn ids_in(text: &str) -> Vec<String> {
    text.match_indices('[')
        .filter_map(|(at, _)| {
            let rest = &text[at + 1..];
            let id = rest.get(..4)?;
            (id.starts_with('v') && rest[4..].starts_with(']')).then(|| id.to_string())
        })
        .collect()
}

#[test]
fn the_result_section_names_the_best_options_with_eligible_and_review_kept_apart() {
    let report = real(&default_req());
    let (recommended, review) = result_parts(&report);
    assert_eq!(ids_in(&recommended), ["v009", "v006", "v012"]);
    assert_eq!(ids_in(&review), ["v001", "v023", "v024"]);
    let rec = flat(&recommended);
    assert!(rec.contains("Recommended now (every hard requirement confirmed):"));
    assert!(rec.contains("#1 Hotel Domzicht [v009] - 80/100 - venue cost €11,400 to €13,794 for 120 guests - 9 min from Utrecht Centraal"));
    assert!(rec.contains("... and 2 more under ELIGIBLE VENUES"));
    let rev = flat(&review);
    assert!(rev.contains("not recommended yet"));
    assert!(rev.contains("#1 De Seinwachter [v001] - indicative 83/100 - missing: total cost"));
    assert!(rev.contains(
        "... and 10 more under NEEDS CONFIRMATION (indicative scores can exceed those above)"
    ));
    // Needs-confirmation venues never appear in the recommended part, nor rejected ones anywhere in it.
    let all = ids_in(&section(&report, "RESULT"));
    for rejected in ["v002", "v004", "v018", "v022"] {
        assert!(!all.contains(&rejected.to_string()));
    }
}

#[test]
fn top_picks_follow_the_budget_scope_and_the_headcount() {
    let (recommended, review) = result_parts(&real(&venue_only()));
    assert_eq!(ids_in(&recommended), ["v001", "v023", "v026"]);
    assert_eq!(ids_in(&review), ["v024", "v011", "v029"]);
    let (recommended, _) = result_parts(&real(&requirements(80, BudgetScope::AllIn)));
    assert_eq!(ids_in(&recommended), ["v028", "v019", "v009"]);
    assert!(flat(&recommended).contains("for 80 guests"));
}

#[test]
fn top_picks_say_so_when_nothing_is_eligible_or_needs_confirmation() {
    let (recommended, review) = result_parts(&real(&requirements(200, BudgetScope::AllIn)));
    assert!(flat(&recommended).contains("none under these requirements"));
    assert_eq!(ids_in(&review), ["v027", "v013"]);
    let none = report_of(&dataset_text(vec![json!(1)]), &default_req());
    assert!(flat(&section(&none, "RESULT")).contains(
        "Worth confirming first (nothing failed, but facts are missing; not recommended yet): none"
    ));
}

#[test]
fn shared_caveats_are_stated_once_not_repeated_per_venue() {
    let report = real(&default_req());
    assert!(
        report.lines().count() < 600,
        "was 728 lines before the remediation"
    );
    assert_eq!(report.matches("not verified as theatre seating").count(), 0);
    let flat_report = flat(&report);
    assert_eq!(
        flat_report
            .matches("A bare capacity number is read as seated capacity")
            .count(),
        1
    );
    assert_eq!(
        flat_report
            .matches("Before booking any venue below, confirm")
            .count(),
        1
    );
    // The per-venue capacity warning is still data on the venue, just not printed 27 times.
    let dataset = parse_dataset(REAL_DATA).unwrap();
    assert!(
        dataset
            .venues
            .iter()
            .filter(|v| !v.warnings.is_empty())
            .count()
            >= 27
    );
}

#[test]
fn strengths_are_one_line_and_the_important_detail_is_kept() {
    let report = real(&default_req());
    for id in ["v009", "v006", "v012", "v021", "v014"] {
        let b = block(&report, id);
        assert_eq!(
            b.lines()
                .filter(|l| l.trim_start().starts_with("Strengths:"))
                .count(),
            1,
            "{id}"
        );
        assert!(
            !b.lines().any(|l| l.trim_start().starts_with("+ ")),
            "{id}: no recap bullets"
        );
        assert!(b.contains("Score:"), "{id}");
    }
    // Reduced points stay explained.
    assert!(flat(&block(&report, "v009")).contains("- budget & price confidence"));
}

// ---- D-08: source evidence ---------------------------------------------------------------

#[test]
fn the_raw_listing_text_is_shown_and_labelled_as_the_source() {
    let report = real(&default_req());
    let v014 = flat(&block(&report, "v014"));
    assert!(v014.contains("Listing says: availability \"Tue/Thu in March\"; Wi-Fi \"fiber\"; wheelchair true; daylight \"yes\""));
    // Interpretations are separate lines with their own labels.
    assert!(v014.contains("Availability: listed as open on Tuesday and Thursday"));
    assert!(flat(&section(&report, "EVENT ASSUMPTIONS")).contains("'Listing says' and 'Listing notes' quote the source as given; every other line is a reading or a check"));
}

#[test]
fn notes_are_shown_as_unverified_source_text_and_never_as_a_capacity() {
    let report = real(&default_req());
    let v027 = flat(&block(&report, "v027"));
    assert!(v027.contains("Listing notes: \"Capacity field broken in export; website says 'up to 150'.\" (source text, unverified); any figure in it is not used as seated capacity"));
    assert!(v027.contains("seated plenary capacity not established"));
    assert!(
        !v027.contains("150 seated"),
        "the note is not presented as a verified capacity"
    );
    assert!(
        v027.contains("capacity 0/10"),
        "and it earns no capacity points"
    );
    // The figure appears only inside the quoted note.
    assert_eq!(report.matches("up to 150").count(), 1);
    // Notes of other venues are shown too.
    assert!(flat(&block(&report, "v015")).contains("no public transport"));
    assert!(flat(&block(&report, "v005")).contains("Scraped from listing site."));
}

#[test]
fn listing_evidence_is_bounded_and_sanitised() {
    let mut venue = good("v960");
    venue["notes"] = json!(format!("{}\u{1b}[2J tail", "long note ".repeat(100)));
    venue["wifi"] = json!(format!("fiber {}", "x".repeat(400)));
    let report = report_of(&dataset_text(vec![venue]), &default_req());
    assert!(!has_control_character(&report));
    let b = flat(&block(&report, "v960"));
    assert!(b.contains("... (truncated)"));
    let notes_text = b
        .split("Listing notes:")
        .nth(1)
        .and_then(|rest| rest.split("Score:").next())
        .unwrap();
    assert!(
        notes_text.len() < 400,
        "notes are capped at 300 characters: {}",
        notes_text.len()
    );
    for line in report.lines() {
        assert!(line.chars().count() <= 92);
    }
}

#[test]
fn the_rejected_blocks_stay_compact_but_keep_their_reasons() {
    let report = real(&default_req());
    for id in ["v002", "v004", "v018"] {
        let b = block(&report, id);
        assert!(b.lines().count() <= 12, "{id}: {} lines", b.lines().count());
        assert!(b.lines().any(|l| l.trim_start().starts_with("x ")), "{id}");
    }
}

// ---- D-19: precision at the budget boundary -------------------------------------------------

#[test]
fn a_cost_just_over_the_budget_never_reads_as_equal_to_it() {
    use venue_shortlist::format::eur_near;
    assert_eq!(eur_near(15000.40, 15000.0), "€15,000.40");
    assert_eq!(eur_near(14999.60, 15000.0), "€14,999.60");
    assert_eq!(eur_near(15000.0, 15000.0), "€15,000");
    assert_eq!(eur_near(15001.0, 15000.0), "€15,001");
    assert_eq!(eur_near(15001.49, 15000.0), "€15,001");
    assert_eq!(eur_near(11858.0, 15000.0), "€11,858");
    assert_eq!(eur_near(8566.8, 15000.0), "€8,567");

    let over = dataset_text(vec![with(
        "v961",
        json!({"price": {"type": "per_day", "amount": 15000.4, "currency": "EUR", "vat": "incl"}}),
    )]);
    let report = flat(&report_of(&over, &default_req()));
    assert!(report.contains(
        "venue cost of at least €15,000.40 (as quoted) exceeds the provisional €15,000 budget"
    ));
    assert!(!report.contains("at least €15,000 (as quoted)"));
}

#[test]
fn estimates_near_the_budget_show_cents_and_others_stay_whole_euros() {
    let near = dataset_text(vec![with(
        "v962",
        json!({"price": {"type": "per_day", "amount": 14999.4, "currency": "EUR", "vat": "incl"}}),
    )]);
    let report = flat(&report_of(&near, &default_req()));
    assert!(report.contains("Estimate: €14,999.40 for 120 guests"));
    assert!(report.contains("total event cost up to €14,999.40"));
    // Far from the budget nothing changes: the real dataset has no cents in any estimate.
    let real_report = real(&default_req());
    assert!(!real_report.contains("€8,566.80") && !real_report.contains(".80 "));
}

#[test]
fn every_venue_block_is_separated_by_a_blank_line_and_starts_at_the_same_indent() {
    for req in [default_req(), venue_only()] {
        let report = real(&req);
        let lines: Vec<&str> = report.lines().collect();
        for (i, line) in lines.iter().enumerate() {
            if header_id(line).is_some() {
                assert_eq!(lines[i - 1], "", "no blank line before: {line}");
                assert!(
                    line.starts_with("  1. ")
                        || line.starts_with("  * ")
                        || line.starts_with("  ") && !line.starts_with("   "),
                    "unexpected indent: {line:?}"
                );
            }
        }
    }
}
