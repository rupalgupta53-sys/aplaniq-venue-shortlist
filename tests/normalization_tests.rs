use serde_json::{json, Value};
use venue_shortlist::models::*;
use venue_shortlist::normalize::*;

const REAL_DATA: &str = include_str!("../data/venues.json");
const VAT: f64 = 0.21;

fn close(actual: f64, expected: f64) {
    assert!(
        (actual - expected).abs() < 0.01,
        "expected {expected}, got {actual}"
    );
}

fn real() -> Dataset {
    parse_dataset(REAL_DATA).expect("supplied dataset parses")
}

fn venue<'a>(dataset: &'a Dataset, id: &str) -> &'a Venue {
    dataset
        .venues
        .iter()
        .find(|v| v.id == id)
        .unwrap_or_else(|| panic!("{id} missing"))
}

fn seated(capacity: &Capacity) -> (u32, u32) {
    match capacity.seated {
        Seated::Known { min, max } => (min, max),
        ref other => panic!("expected known seated capacity, got {other:?}"),
    }
}

fn pricing(price: Value, catering: Value, notes: &str) -> Pricing {
    parse_pricing(&price, &catering, notes)
}

fn estimate(pricing: &Pricing, headcount: u32) -> CostEstimate {
    match estimate_cost(pricing, headcount, VAT) {
        Estimate::Known(c) => c,
        other => panic!("expected a known estimate, got {other:?}"),
    }
}

// ---- file level vs record level -------------------------------------------------

#[test]
fn malformed_json_is_a_file_level_error() {
    assert!(matches!(
        parse_dataset("{ not json"),
        Err(DatasetError::InvalidJson(_))
    ));
}

#[test]
fn missing_venues_array_is_a_file_level_error() {
    assert!(matches!(
        parse_dataset(r#"{"source": "x"}"#),
        Err(DatasetError::MissingVenues)
    ));
    assert!(matches!(
        parse_dataset("[]"),
        Err(DatasetError::MissingVenues)
    ));
}

#[test]
fn empty_dataset_is_a_clear_error() {
    let err = parse_dataset(r#"{"venues": []}"#).unwrap_err();
    assert!(matches!(err, DatasetError::Empty));
    assert!(err.to_string().contains("no venue records"));
}

#[test]
fn bad_records_are_kept_aside_and_valid_records_survive() {
    let text = json!({
        "venues": [
            {"id": "a", "name": "Alpha", "city": "Utrecht"},
            42,
            {"name": "no id"},
            {"id": "a", "name": "Same id again"},
            {"id": "b", "name": "Beta", "city": "Utrecht"}
        ]
    })
    .to_string();
    let dataset = parse_dataset(&text).unwrap();

    let ids: Vec<&str> = dataset.venues.iter().map(|v| v.id.as_str()).collect();
    assert_eq!(ids, ["a", "b"], "valid records must not be lost");

    let positions: Vec<usize> = dataset.invalid.iter().map(|r| r.position).collect();
    assert_eq!(positions, [1, 2, 3]);
    assert!(dataset.invalid[0].reason.contains("not a JSON object"));
    assert!(dataset.invalid[1].reason.contains("id"));
    assert!(dataset.invalid[2].reason.contains("duplicate id"));
    assert_eq!(dataset.invalid[2].id.as_deref(), Some("a"));
    assert_eq!(dataset.invalid[0].raw, json!(42), "raw value is preserved");
}

#[test]
fn record_with_unreadable_fields_is_still_a_venue_with_unknowns() {
    let dataset = parse_dataset(
        &json!({"venues": [{"id": "x", "capacity": [1, 2], "price": true, "wifi": 5}]}).to_string(),
    )
    .unwrap();
    let v = &dataset.venues[0];
    assert!(matches!(v.capacity.seated, Seated::Unknown(_)));
    assert!(matches!(v.pricing.charge, Charge::Unknown(_)));
    assert_eq!(v.wifi.verdict, WifiVerdict::Unclear);
    assert!(dataset.invalid.is_empty());
}

// ---- capacity -------------------------------------------------------------------

#[test]
fn numeric_capacity_is_seated_by_assumption_and_flagged() {
    let c = parse_capacity(&json!(150));
    assert_eq!(seated(&c), (150, 150));
    assert_eq!(c.basis, CapacityBasis::NotStated);

    let dataset = real();
    let v001 = venue(&dataset, "v001");
    assert!(v001
        .warnings
        .iter()
        .any(|w| w.contains("configuration not stated")));
}

#[test]
fn capacity_range_keeps_both_ends() {
    assert_eq!(seated(&parse_capacity(&json!("80-120"))), (80, 120));
    assert_eq!(seated(&parse_capacity(&json!("80–120"))), (80, 120));
}

#[test]
fn reversed_or_incomplete_range_is_unknown() {
    assert!(matches!(
        parse_capacity(&json!("120-80")).seated,
        Seated::Unknown(_)
    ));
    assert!(matches!(
        parse_capacity(&json!("80-")).seated,
        Seated::Unknown(_)
    ));
}

#[test]
fn standing_capacity_never_becomes_seated() {
    let c = parse_capacity(&json!("90 seated / 130 standing"));
    assert_eq!(seated(&c), (90, 90));
    assert_eq!(c.standing, Some(130));
    assert_eq!(c.basis, CapacityBasis::Seated);

    let only_standing = parse_capacity(&json!("200 standing"));
    assert!(matches!(only_standing.seated, Seated::Unknown(_)));
    assert_eq!(only_standing.standing, Some(200));
}

#[test]
fn theatre_is_the_plenary_figure_and_cabaret_is_kept_aside() {
    let c = parse_capacity(&json!({"plenary_theatre": 140, "plenary_cabaret": 90}));
    assert_eq!(seated(&c), (140, 140));
    assert_eq!(c.basis, CapacityBasis::Theatre);
    assert_eq!(c.other_layouts, vec![("plenary_cabaret".to_string(), 90)]);
}

#[test]
fn object_capacity_without_seated_figure_is_unknown() {
    let c = parse_capacity(&json!({"standing": 300, "cabaret": 100}));
    assert!(matches!(c.seated, Seated::Unknown(_)));
    assert_eq!(c.standing, Some(300));
}

#[test]
fn zero_and_invalid_capacity_are_unknown_not_zero() {
    for bad in [
        json!(0),
        json!(-5),
        json!(120.5),
        json!("lots"),
        json!(null),
        json!(true),
    ] {
        assert!(
            matches!(parse_capacity(&bad).seated, Seated::Unknown(_)),
            "{bad} should be unknown"
        );
    }
    let Seated::Unknown(reason) = parse_capacity(&json!(0)).seated else {
        unreachable!()
    };
    assert!(reason.contains("broken"));
}

#[test]
fn breakouts_numbers_ranges_and_lounge() {
    assert_eq!(
        parse_breakouts(&json!(4)),
        Breakouts::Known {
            min: 4,
            max: 4,
            note: None
        }
    );
    assert_eq!(
        parse_breakouts(&json!("4-6")),
        Breakouts::Known {
            min: 4,
            max: 6,
            note: None
        }
    );
    // One of the three listed rooms is a lounge, so only 2 are certain.
    let Breakouts::Known { min, max, note } = parse_breakouts(&json!("3 (one is the lounge)"))
    else {
        panic!("expected known range")
    };
    assert_eq!((min, max), (2, 3));
    assert!(note.is_some());
    assert!(matches!(
        parse_breakouts(&json!(null)),
        Breakouts::Unknown(_)
    ));
    assert!(matches!(
        parse_breakouts(&json!("several")),
        Breakouts::Unknown(_)
    ));
}

// ---- amounts ----------------------------------------------------------------------

#[test]
fn dutch_thousands_separator_is_not_a_decimal_point() {
    let a = parse_amount("7.900").unwrap();
    assert_eq!(a.value, 7900.0, "7.900 must not become 7.9");
    assert!(a.note.unwrap().contains("thousands"));
    assert_eq!(parse_amount("€4.200 per dagdeel").unwrap().value, 4200.0);
    assert_eq!(parse_amount("1.234.567").unwrap().value, 1_234_567.0);
}

#[test]
fn decimals_and_mixed_separators() {
    let plain = parse_amount("72.5").unwrap();
    assert_eq!(plain.value, 72.5);
    assert!(plain.note.is_none());
    assert_eq!(parse_amount("72,5").unwrap().value, 72.5);
    assert_eq!(parse_amount("1.234,50").unwrap().value, 1234.5);
    assert_eq!(parse_amount("1,234.50").unwrap().value, 1234.5);
    assert_eq!(parse_amount("59").unwrap().value, 59.0);
}

#[test]
fn text_without_a_number_has_no_amount() {
    assert!(parse_amount("on request").is_none());
    assert!(parse_amount("").is_none());
}

// ---- pricing ----------------------------------------------------------------------

#[test]
fn per_person_price_with_vat_and_currency() {
    let p = pricing(
        json!({"type": "per_person", "amount": 59, "currency": "EUR", "vat": "excl"}),
        json!(true),
        "",
    );
    let Charge::Quoted(q) = p.charge else {
        panic!("expected quote")
    };
    assert_eq!(q.unit, Unit::PerPerson);
    assert_eq!(q.amount, 59.0);
    assert_eq!(q.currency, Currency::Eur);
    assert_eq!(q.vat, Vat::Excl);
}

#[test]
fn per_day_price_incl_vat() {
    let p = pricing(
        json!({"type": "per_day", "amount": 7200, "currency": "EUR", "vat": "incl"}),
        json!(false),
        "",
    );
    let Charge::Quoted(q) = p.charge else {
        panic!("expected quote")
    };
    assert_eq!((q.unit, q.vat), (Unit::PerDay, Vat::Incl));
}

#[test]
fn amount_given_as_dutch_string_is_read_and_the_reading_is_recorded() {
    let p = pricing(
        json!({"type": "per_day", "amount": "7.900", "currency": "EUR", "vat": "excl"}),
        json!(false),
        "",
    );
    let Charge::Quoted(q) = &p.charge else {
        panic!("expected quote")
    };
    assert_eq!(q.amount, 7900.0);
    assert!(p.assumptions.iter().any(|a| a.contains("thousands")));
}

#[test]
fn free_text_price_per_half_day_excl_vat() {
    let p = pricing(json!("€4.200 per dagdeel ex. BTW"), json!("partial"), "");
    let Charge::Quoted(q) = &p.charge else {
        panic!("expected quote")
    };
    assert_eq!(q.unit, Unit::PerHalfDay);
    assert_eq!(q.amount, 4200.0);
    assert_eq!(q.vat, Vat::Excl);
    assert_eq!(p.catering, Catering::Partial);
    assert!(!p.assumptions.is_empty(), "free-text reading is recorded");
}

#[test]
fn missing_or_unreadable_prices_are_unknown_never_zero() {
    for bad in [
        json!(null),
        json!("on request"),
        json!("€500"),
        json!({"type": "per_day", "amount": 0, "currency": "EUR", "vat": "excl"}),
        json!({"type": "per_day", "currency": "EUR"}),
        json!({"type": "weekly", "amount": 10, "currency": "EUR"}),
        json!({"type": "per_day", "amount": 10}),
        json!(12),
    ] {
        let p = pricing(bad.clone(), json!(true), "");
        assert!(
            matches!(p.charge, Charge::Unknown(_)),
            "{bad} should be unknown"
        );
        assert!(matches!(
            estimate_cost(&p, 120, VAT),
            Estimate::Unavailable(_)
        ));
    }
}

#[test]
fn vat_status_defaults_to_unknown_when_not_stated() {
    let p = pricing(
        json!({"type": "per_day", "amount": 100, "currency": "EUR"}),
        json!(true),
        "",
    );
    let Charge::Quoted(q) = p.charge else {
        panic!("expected quote")
    };
    assert_eq!(q.vat, Vat::Unknown);
}

#[test]
fn usd_price_is_kept_but_not_comparable() {
    let p = pricing(
        json!({"type": "per_person", "amount": 110, "currency": "USD", "vat": "excl"}),
        json!(true),
        "",
    );
    let Charge::Quoted(q) = &p.charge else {
        panic!("expected quote")
    };
    assert_eq!(q.currency, Currency::Other("USD".to_string()));
    let Estimate::Unavailable(reason) = estimate_cost(&p, 120, VAT) else {
        panic!("USD must not produce a EUR estimate")
    };
    assert!(reason.contains("USD") && reason.contains("exchange rate"));
}

#[test]
fn minimum_spend_is_a_separate_component() {
    let p = pricing(
        json!({"type": "per_person", "amount": 95, "currency": "EUR", "vat": "excl", "minimum_spend": 10000}),
        json!(true),
        "",
    );
    let min = p.min_spend.as_ref().expect("minimum spend kept");
    assert_eq!(min.amount, 10000.0);
    assert_eq!(min.vat, Vat::Unknown);
}

// ---- cost estimates ---------------------------------------------------------------

#[test]
fn per_day_excl_vat_gives_quoted_low_and_vat_ceiling_high() {
    let p = pricing(
        json!({"type": "per_day", "amount": 9800, "currency": "EUR", "vat": "excl"}),
        json!(false),
        "",
    );
    let c = estimate(&p, 120);
    close(c.low, 9800.0);
    close(c.high, 11858.0);
    assert!(c
        .steps
        .iter()
        .any(|s| s.contains("21%") && s.contains("unverified")));
}

#[test]
fn per_person_cost_scales_with_headcount() {
    let p = pricing(
        json!({"type": "per_person", "amount": 59, "currency": "EUR", "vat": "excl"}),
        json!(true),
        "",
    );
    let c120 = estimate(&p, 120);
    close(c120.low, 7080.0);
    close(c120.high, 8566.8);
    let c80 = estimate(&p, 80);
    close(c80.low, 4720.0);
}

#[test]
fn vat_inclusive_price_gets_no_extra_vat() {
    let p = pricing(
        json!({"type": "per_person", "amount": 64, "currency": "EUR", "vat": "incl"}),
        json!(true),
        "",
    );
    let c = estimate(&p, 120);
    close(c.low, 7680.0);
    close(c.high, 7680.0);
}

#[test]
fn per_day_and_per_person_are_compared_on_the_same_basis() {
    // 120 x 80 EUR incl = 9600 vs a 9600 EUR/day incl venue: identical totals.
    let per_person = pricing(
        json!({"type": "per_person", "amount": 80, "currency": "EUR", "vat": "incl"}),
        json!(true),
        "",
    );
    let per_day = pricing(
        json!({"type": "per_day", "amount": 9600, "currency": "EUR", "vat": "incl"}),
        json!(true),
        "",
    );
    let (pp, pd) = (estimate(&per_person, 120), estimate(&per_day, 120));
    close(pp.low, pd.low);
    close(pp.high, pd.high);
}

#[test]
fn half_day_price_is_preserved_and_never_multiplied() {
    let p = pricing(json!("€4.200 per dagdeel ex. BTW"), json!("partial"), "");
    // The original reading stays available on the pricing.
    let Charge::Quoted(q) = &p.charge else {
        panic!("expected quote")
    };
    assert_eq!(
        (q.unit, q.amount, q.vat),
        (Unit::PerHalfDay, 4200.0, Vat::Excl)
    );

    let Estimate::Uncertain(u) = estimate_cost(&p, 120, VAT) else {
        panic!("a half-day price must not produce a total")
    };
    assert_eq!(u.quoted, 4200.0, "not doubled, not VAT-adjusted");
    assert_eq!((u.unit, u.vat), (Unit::PerHalfDay, Vat::Excl));
    assert!(u.reason.contains("duration") && u.reason.contains("booking terms"));
}

#[test]
fn minimum_spend_raises_the_floor_only_when_it_binds() {
    let base = json!({"type": "per_person", "amount": 95, "currency": "EUR", "vat": "excl"});
    let mut not_binding = base.clone();
    not_binding["minimum_spend"] = json!(10000);
    let c = estimate(&pricing(not_binding, json!(true), ""), 120);
    close(c.low, 11400.0);
    close(c.high, 13794.0);

    let mut binding = base;
    binding["minimum_spend"] = json!(12000);
    let c = estimate(&pricing(binding, json!(true), ""), 120);
    close(c.low, 12000.0);
    close(c.high, 14520.0);
}

// ---- catering ---------------------------------------------------------------------

#[test]
fn catering_flag_values() {
    assert_eq!(parse_catering(&json!(true), "").0, Catering::Included);
    assert_eq!(parse_catering(&json!(false), "").0, Catering::NotIncluded);
    assert_eq!(parse_catering(&json!("partial"), "").0, Catering::Partial);
    assert!(matches!(
        parse_catering(&json!(null), "").0,
        Catering::Unknown(_)
    ));
    assert!(matches!(
        parse_catering(&json!("maybe"), "").0,
        Catering::Unknown(_)
    ));
}

#[test]
fn mandatory_catering_in_notes_overrides_a_false_flag() {
    let notes = "Cheap per person but catering mandatory via in-house caterer (~€35 pp).";
    let (catering, note) = parse_catering(&json!(false), notes);
    assert!(matches!(catering, Catering::MandatoryExtra(_)));
    assert_eq!(note.as_deref(), Some(notes));
}

#[test]
fn included_flag_contradicted_by_notes_is_conflicting() {
    let (catering, _) =
        parse_catering(&json!(true), "Catering is mandatory and billed separately.");
    assert!(matches!(catering, Catering::Conflicting(_)));
}

#[test]
fn optional_catering_note_is_shown_but_not_turned_into_a_cost() {
    let (catering, note) = parse_catering(&json!(false), "Catering via partner, ~€40 pp.");
    assert_eq!(catering, Catering::NotIncluded);
    assert_eq!(note.as_deref(), Some("Catering via partner, ~€40 pp."));
    let (_, none) = parse_catering(&json!(true), "Day package incl. lunch, coffee, drinks.");
    assert!(none.is_none());
}

// ---- accessibility ----------------------------------------------------------------

#[test]
fn accessibility_basic_values() {
    assert_eq!(
        parse_accessibility(&json!(true), ""),
        Accessibility::Confirmed
    );
    assert_eq!(
        parse_accessibility(&json!("yes"), ""),
        Accessibility::Confirmed
    );
    assert!(matches!(
        parse_accessibility(&json!(false), ""),
        Accessibility::Failed(_)
    ));
    assert!(matches!(
        parse_accessibility(&json!("no"), ""),
        Accessibility::Failed(_)
    ));
}

#[test]
fn unknown_accessibility_never_becomes_confirmed() {
    for unknown in [
        json!("unknown"),
        json!(null),
        json!(""),
        json!("tbd"),
        json!(3),
    ] {
        assert!(
            matches!(parse_accessibility(&unknown, ""), Accessibility::Unknown(_)),
            "{unknown} must stay unknown"
        );
    }
}

#[test]
fn partial_access_is_not_confirmed() {
    assert!(matches!(
        parse_accessibility(&json!("yes, except casemate rooms"), ""),
        Accessibility::Partial(_)
    ));
    assert!(matches!(
        parse_accessibility(&json!("lift to 1st floor, breakout rooms on 2nd floor"), ""),
        Accessibility::Partial(_)
    ));
    assert!(matches!(
        parse_accessibility(&json!("ground floor only"), "Plenary on ground floor."),
        Accessibility::Partial(_)
    ));
}

#[test]
fn ground_floor_only_with_stairs_only_breakouts_fails() {
    let notes = "Plenary on ground floor, breakouts on 1st floor (stairs only).";
    assert!(matches!(
        parse_accessibility(&json!("ground floor only"), notes),
        Accessibility::Failed(_)
    ));
}

#[test]
fn accessible_flag_contradicted_by_notes_is_not_confirmed() {
    let result = parse_accessibility(&json!(true), "Roof terrace is stairs only.");
    let Accessibility::Partial(why) = result else {
        panic!("conflicting evidence must not be Confirmed, got {result:?}")
    };
    assert!(why.contains("conflicting"));
}

#[test]
fn breakouts_reachable_only_by_stairs_fail_whatever_the_flag_says() {
    let notes = "Plenary on ground floor, breakouts upstairs (stairs only).";
    for flag in [json!(true), json!("yes"), json!(null), json!("unknown")] {
        let result = parse_accessibility(&flag, notes);
        assert!(
            matches!(&result, Accessibility::Failed(why) if why.contains("breakout")),
            "{flag}: {result:?}"
        );
    }
}

// ---- wifi and daylight ------------------------------------------------------------

fn wifi(text: &str) -> Wifi {
    classify_wifi(&json!(text))
}

#[test]
fn dedicated_event_network_is_high_confidence_evidence() {
    let w = wifi("fiber, 1 Gbps, dedicated event network");
    assert_eq!(
        (w.verdict, w.confidence),
        (WifiVerdict::Acceptable, Confidence::High)
    );
    assert!(w.evidence.contains(&WifiEvidence::DedicatedEventNetwork));
    assert!(w.evidence.contains(&WifiEvidence::Fiber));
    assert!(w
        .evidence
        .contains(&WifiEvidence::Bandwidth { mbps: 1000.0 }));
}

#[test]
fn fibre_is_medium_confidence_evidence() {
    for text in ["fiber", "fiber 500 Mbps", "fiber 1 Gbps"] {
        let w = wifi(text);
        assert_eq!(
            (w.verdict, w.confidence),
            (WifiVerdict::Acceptable, Confidence::Medium),
            "{text}"
        );
    }
}

#[test]
fn a_general_rating_is_low_confidence_evidence() {
    let w = wifi("good");
    assert_eq!(
        (w.verdict, w.confidence),
        (WifiVerdict::Acceptable, Confidence::Low)
    );
    assert_eq!(w.evidence, vec![WifiEvidence::GoodRating]);
}

#[test]
fn bandwidth_alone_is_not_evidence_of_reliability() {
    for text in ["1 Gbps", "500 Mbps"] {
        let w = wifi(text);
        assert_eq!(w.verdict, WifiVerdict::Unclear, "{text}");
        assert!(matches!(w.evidence[0], WifiEvidence::Bandwidth { .. }));
    }
}

#[test]
fn reported_problems_override_advertised_bandwidth() {
    let w = wifi("fiber 1 Gbps, complaints reported");
    assert_eq!(
        (w.verdict, w.confidence),
        (WifiVerdict::Poor, Confidence::High)
    );
    // The positive-looking evidence is still recorded, just outvoted.
    assert!(w
        .evidence
        .contains(&WifiEvidence::Bandwidth { mbps: 1000.0 }));
    assert!(w
        .evidence
        .iter()
        .any(|e| matches!(e, WifiEvidence::ReportedComplaints(_))));

    for text in [
        "weak",
        "complaints reported",
        "dedicated network but unreliable",
    ] {
        assert_eq!(wifi(text).verdict, WifiVerdict::Poor, "{text}");
    }
}

#[test]
fn insufficient_wifi_evidence_never_becomes_positive() {
    for vague in [
        json!(null),
        json!("guest wifi"),
        json!("fair"),
        json!("4G backup only in casemates"),
        json!("fiber, guest wifi"),
        json!("available"),
        json!(""),
    ] {
        let w = classify_wifi(&vague);
        assert_eq!(
            (w.verdict, w.confidence),
            (WifiVerdict::Unclear, Confidence::Low),
            "{vague}"
        );
    }
    assert_eq!(
        classify_wifi(&json!(null)).evidence,
        vec![WifiEvidence::NotDescribed]
    );
    assert!(wifi("guest wifi")
        .evidence
        .contains(&WifiEvidence::GuestOnly));
}

#[test]
fn daylight_classes() {
    for yes in [
        "yes",
        "yes, skylights",
        "yes, fully glazed",
        "yes, greenhouse",
    ] {
        assert_eq!(classify_daylight(&json!(yes)), Daylight::Yes, "{yes}");
    }
    for partial in ["partial", "limited", "mixed — casemates have no windows"] {
        assert_eq!(
            classify_daylight(&json!(partial)),
            Daylight::Partial,
            "{partial}"
        );
    }
    for no in ["no", "no windows in plenary"] {
        assert_eq!(classify_daylight(&json!(no)), Daylight::No, "{no}");
    }
    assert_eq!(classify_daylight(&json!(null)), Daylight::Unknown);
    assert_eq!(classify_daylight(&json!("bright-ish")), Daylight::Unknown);
}

// ---- availability -----------------------------------------------------------------

fn open_days(text: &str) -> OpenDays {
    match parse_availability(&json!(text)) {
        Availability::Open(days) => days,
        other => panic!("'{text}' should be open, got {other:?}"),
    }
}

#[test]
fn march_2027_weekdays_are_computed_correctly() {
    // 1 March 2027 is a Monday, so the 9th is a Tuesday and the 11th a Thursday.
    let days = open_days("March 2027: fully booked except 9 and 11 March");
    assert!(days.tuesday && days.thursday);
    assert_eq!(days.dates, vec![9, 11]);
    // The 10th is a Wednesday: nothing usable.
    assert!(matches!(
        parse_availability(&json!("fully booked except 10 March")),
        Availability::Unavailable(_)
    ));
}

#[test]
fn general_availability_patterns() {
    let both = open_days("Tue and Thu available in March 2027");
    assert!(both.tuesday && both.thursday && both.qualifier.is_none());

    let slash = open_days("Tue/Thu in March");
    assert!(slash.tuesday && slash.thursday);

    let thursdays = open_days("Thursdays in March");
    assert!(thursdays.thursday && !thursdays.tuesday);

    let weekdays = open_days("weekdays in March");
    assert!(weekdays.tuesday && weekdays.thursday);
}

#[test]
fn qualified_availability_keeps_the_caveat() {
    let most = open_days("most Thursdays in March");
    assert!(most.thursday && !most.tuesday);
    assert!(most.qualifier.is_some());

    let lead_time = open_days("Mon-Fri in March, book 6 weeks ahead");
    assert!(lead_time.tuesday && lead_time.thursday);
    assert!(lead_time.qualifier.unwrap().contains("6 weeks"));
    assert!(lead_time.dates.is_empty(), "'6' is a lead time, not a date");

    let exception = open_days("March: Thursdays only, except 18 March");
    assert!(exception.thursday && !exception.tuesday);
    assert!(exception.qualifier.is_some());
}

#[test]
fn explicit_dates_are_mapped_to_weekdays() {
    let days = open_days("Tue 9, 16, 23 March; Thu 11, 25 March");
    assert!(days.tuesday && days.thursday);
    assert_eq!(days.dates, vec![9, 16, 23, 11, 25]);
}

#[test]
fn fully_booked_is_unavailable() {
    assert!(matches!(
        parse_availability(&json!("fully booked Q1 2027")),
        Availability::Unavailable(_)
    ));
}

#[test]
fn ask_unknown_and_missing_availability_are_unknown() {
    for unknown in [json!("ask"), json!("unknown"), json!(null), json!("")] {
        assert!(
            matches!(parse_availability(&unknown), Availability::Unknown(_)),
            "{unknown}"
        );
    }
}

#[test]
fn availability_without_a_month_is_unknown() {
    for text in ["Tue/Thu", "Tuesdays only", "Tuesdays"] {
        assert!(
            matches!(parse_availability(&json!(text)), Availability::Unknown(_)),
            "{text}"
        );
    }
}

#[test]
fn availability_for_another_year_or_other_weekdays_is_not_open() {
    assert!(matches!(
        parse_availability(&json!("Tue and Thu available in March 2026")),
        Availability::Unknown(_)
    ));
    assert!(matches!(
        parse_availability(&json!("Wednesdays in March")),
        Availability::Unavailable(_)
    ));
}

// ---- location ---------------------------------------------------------------------

fn location(station: &str, city: &str, walk: Value) -> Location {
    parse_location(&json!(station), &json!(city), &walk)
}

#[test]
fn station_aliases_are_unified() {
    let cs = location("Utrecht CS", "Utrecht", json!(10));
    assert_eq!(cs.station.as_deref(), Some("Utrecht Centraal"));
    assert_eq!(cs.class, StationClass::UtrechtCentraal);
}

#[test]
fn station_classes_for_ranking() {
    assert_eq!(
        location("Utrecht Zuilen", "Utrecht", json!(12)).class,
        StationClass::OtherUtrecht
    );
    assert_eq!(
        location("Amersfoort Centraal", "Amersfoort", json!(4)).class,
        StationClass::OtherCity
    );
    assert_eq!(
        location("'s-Hertogenbosch", "Den Bosch", json!(9)).class,
        StationClass::OtherCity
    );
    assert_eq!(
        location("Maarssen", "Utrecht (Maarssen)", json!(35)).class,
        StationClass::OtherCity
    );
    assert_eq!(
        location("Amsterdam Muiderpoort", "Amsterdam", json!(11)).class,
        StationClass::FarForOtherHalf
    );
    assert_eq!(
        location("Eindhoven Strijp-S", "Eindhoven", json!(5)).class,
        StationClass::FarForOtherHalf
    );
    assert_eq!(
        parse_location(&json!(null), &json!("Utrecht"), &json!(5)).class,
        StationClass::Unknown
    );
}

#[test]
fn walk_minutes_numbers_text_and_missing() {
    assert_eq!(
        location("Utrecht Centraal", "Utrecht", json!(6)).walk,
        Walk::Minutes {
            minutes: 6,
            approx: false
        }
    );
    assert_eq!(
        location("Utrecht Centraal", "Utrecht", json!("~10 min")).walk,
        Walk::Minutes {
            minutes: 10,
            approx: true
        }
    );
    assert_eq!(
        location("Utrecht Centraal", "Utrecht", json!(null)).walk,
        Walk::Unknown
    );
    assert_eq!(
        location("Utrecht Centraal", "Utrecht", json!("close")).walk,
        Walk::Unknown
    );
}

// ---- staleness --------------------------------------------------------------------

#[test]
fn old_rate_marks_only_price_as_stale() {
    let stale = detect_staleness("Rate from 2025 partner sheet.", Some(2026)).unwrap();
    assert_eq!(stale.facts, vec![Fact::Price]);
    assert_eq!(stale.year, 2025);
    assert_eq!(stale.evidence, "Rate from 2025 partner sheet.");
}

#[test]
fn old_listing_marks_price_and_availability_as_stale() {
    let stale = detect_staleness("Park pavilion. Last updated 2023.", Some(2026)).unwrap();
    assert_eq!(stale.facts, vec![Fact::Price, Fact::Availability]);
    assert_eq!(stale.year, 2023);
}

#[test]
fn current_or_unrelated_notes_are_not_stale() {
    assert!(detect_staleness("Rate from 2026 partner sheet.", Some(2026)).is_none());
    assert!(detect_staleness("Modern, functional.", Some(2026)).is_none());
    assert!(detect_staleness("Rate from 2020.", None).is_none());
}

// ---- duplicates -------------------------------------------------------------------

fn dataset_of(venues: Vec<Value>) -> Dataset {
    parse_dataset(&json!({ "venues": venues }).to_string()).unwrap()
}

fn listing(id: &str, name: &str, station: &str) -> Value {
    json!({"id": id, "name": name, "city": "Utrecht", "nearest_station": station})
}

#[test]
fn duplicate_looking_venues_are_flagged_both_ways_and_kept() {
    let dataset = dataset_of(vec![
        listing("a", "Hotel Domzicht", "Utrecht Centraal"),
        listing("b", "Hotel Domzicht Utrecht", "Utrecht CS"),
        listing("c", "Villa Oudegracht", "Utrecht Centraal"),
    ]);
    assert_eq!(dataset.venues.len(), 3, "nothing is removed");
    assert_eq!(venue(&dataset, "a").duplicates, ["b"]);
    assert_eq!(venue(&dataset, "b").duplicates, ["a"]);
    assert!(venue(&dataset, "c").duplicates.is_empty());
}

#[test]
fn same_name_at_a_different_station_is_not_flagged() {
    let dataset = dataset_of(vec![
        listing("a", "Hub Moreelse", "Utrecht Centraal"),
        listing("b", "Hub Moreelse", "Amersfoort Centraal"),
    ]);
    assert!(venue(&dataset, "a").duplicates.is_empty());
}

#[test]
fn duplicates_do_not_share_attributes() {
    let dataset = dataset_of(vec![
        json!({"id": "a", "name": "Spoorhuis Utrecht", "nearest_station": "Utrecht Centraal", "wifi": "complaints reported", "daylight": "no"}),
        json!({"id": "b", "name": "Het Spoorhuis (Utrecht CS)", "nearest_station": "Utrecht Centraal", "wifi": null, "daylight": null}),
    ]);
    let b = venue(&dataset, "b");
    assert_eq!(b.duplicates, ["a"]);
    assert_eq!(
        b.wifi.verdict,
        WifiVerdict::Unclear,
        "no wifi value is borrowed from the duplicate"
    );
    assert_eq!(b.daylight, Daylight::Unknown);
}

// ---- the supplied dataset ---------------------------------------------------------

#[test]
fn all_thirty_records_are_loaded_with_ids_and_raw_values_preserved() {
    let dataset = real();
    assert_eq!(dataset.venues.len(), 30);
    assert!(dataset.invalid.is_empty());
    assert_eq!(dataset.exported_at.as_deref(), Some("2026-10-28T09:14:00Z"));

    let original: Value = serde_json::from_str(REAL_DATA).unwrap();
    let originals = original["venues"].as_array().unwrap();
    for (venue, raw) in dataset.venues.iter().zip(originals) {
        assert_eq!(&venue.raw, raw, "{} raw record changed", venue.id);
        assert_eq!(raw["id"], venue.id.as_str());
    }
    assert_eq!(dataset.venues[0].id, "v001");
    assert_eq!(dataset.venues[29].id, "v030");
}

#[test]
fn real_data_duplicate_clusters_are_exactly_the_three_expected() {
    let dataset = real();
    let flagged: Vec<(&str, Vec<&str>)> = dataset
        .venues
        .iter()
        .filter(|v| !v.duplicates.is_empty())
        .map(|v| {
            (
                v.id.as_str(),
                v.duplicates.iter().map(String::as_str).collect(),
            )
        })
        .collect();
    assert_eq!(
        flagged,
        vec![
            ("v004", vec!["v005"]),
            ("v005", vec!["v004"]),
            ("v009", vec!["v010"]),
            ("v010", vec!["v009"]),
            ("v023", vec!["v024"]),
            ("v024", vec!["v023"]),
        ]
    );
}

#[test]
fn real_data_capacity_traps() {
    let d = real();
    // Theatre vs cabaret.
    let v004 = venue(&d, "v004");
    assert_eq!(seated(&v004.capacity), (140, 140));
    assert_eq!(v004.capacity.basis, CapacityBasis::Theatre);
    // Seated vs standing.
    let v017 = venue(&d, "v017");
    assert_eq!(seated(&v017.capacity), (90, 90));
    assert_eq!(v017.capacity.standing, Some(130));
    // Range.
    assert_eq!(seated(&venue(&d, "v002").capacity), (80, 120));
    // Broken export value; the "up to 150" note must not be used.
    let v027 = venue(&d, "v027");
    assert!(matches!(v027.capacity.seated, Seated::Unknown(_)));
    assert!(v027.notes.contains("up to 150"));
    // Breakout oddities.
    assert_eq!(
        venue(&d, "v005").breakouts,
        Breakouts::Known {
            min: 4,
            max: 6,
            note: None
        }
    );
    assert!(matches!(
        venue(&d, "v002").breakouts,
        Breakouts::Known { min: 2, max: 3, .. }
    ));
}

#[test]
fn real_data_pricing_traps() {
    let d = real();

    let v008 = venue(&d, "v008");
    let c = estimate(&v008.pricing, 120);
    close(c.low, 7900.0);
    close(c.high, 9559.0);

    let Charge::Quoted(v003) = &venue(&d, "v003").pricing.charge else {
        panic!()
    };
    assert_eq!(
        (v003.unit, v003.amount, v003.vat),
        (Unit::PerHalfDay, 4200.0, Vat::Excl)
    );
    assert_eq!(venue(&d, "v003").pricing.catering, Catering::Partial);
    let Estimate::Uncertain(u) = estimate_cost(&venue(&d, "v003").pricing, 120, VAT) else {
        panic!("v003's half-day price must stay uncertain")
    };
    assert_eq!(u.quoted, 4200.0);

    assert!(matches!(
        venue(&d, "v005").pricing.charge,
        Charge::Unknown(_)
    ));
    assert!(
        matches!(venue(&d, "v017").pricing.charge, Charge::Unknown(_)),
        "on request"
    );
    assert!(matches!(
        estimate_cost(&venue(&d, "v029").pricing, 120, VAT),
        Estimate::Unavailable(_)
    ));

    let v009 = venue(&d, "v009");
    assert_eq!(v009.pricing.min_spend.as_ref().unwrap().amount, 10000.0);
    let c = estimate(&v009.pricing, 120);
    close(c.low, 11400.0);
    close(c.high, 13794.0);

    let c = estimate(&venue(&d, "v006").pricing, 120);
    close(c.low, 7080.0);
    close(c.high, 8566.8);
    let c = estimate(&venue(&d, "v014").pricing, 120);
    close(c.low, 6600.0);
    close(c.high, 6600.0);
}

#[test]
fn real_data_catering_contradictions() {
    let d = real();
    assert!(matches!(
        venue(&d, "v018").pricing.catering,
        Catering::MandatoryExtra(_)
    ));
    assert_eq!(venue(&d, "v023").pricing.catering, Catering::NotIncluded);
    assert!(venue(&d, "v023").pricing.catering_note.is_some());
    assert_eq!(venue(&d, "v009").pricing.catering, Catering::Included);
    assert_eq!(venue(&d, "v001").pricing.catering, Catering::NotIncluded);
    assert!(matches!(
        venue(&d, "v005").pricing.catering,
        Catering::Unknown(_)
    ));
}

#[test]
fn real_data_accessibility() {
    let d = real();
    assert!(matches!(
        venue(&d, "v002").accessibility,
        Accessibility::Failed(_)
    ));
    assert!(matches!(
        venue(&d, "v017").accessibility,
        Accessibility::Partial(_)
    ));
    assert!(matches!(
        venue(&d, "v007").accessibility,
        Accessibility::Partial(_)
    ));
    assert!(matches!(
        venue(&d, "v020").accessibility,
        Accessibility::Unknown(_)
    ));
    assert!(matches!(
        venue(&d, "v003").accessibility,
        Accessibility::Failed(_)
    ));
    assert!(matches!(
        venue(&d, "v022").accessibility,
        Accessibility::Failed(_)
    ));
    assert_eq!(venue(&d, "v001").accessibility, Accessibility::Confirmed);
}

#[test]
fn real_data_wifi_and_daylight() {
    let d = real();
    let rated = |id: &str| {
        let w = &venue(&d, id).wifi;
        (w.verdict, w.confidence)
    };
    assert_eq!(rated("v001"), (WifiVerdict::Acceptable, Confidence::High));
    assert_eq!(rated("v006"), (WifiVerdict::Acceptable, Confidence::Medium));
    assert_eq!(rated("v012"), (WifiVerdict::Acceptable, Confidence::Medium));
    assert_eq!(rated("v004").0, WifiVerdict::Poor);
    assert_eq!(rated("v025").0, WifiVerdict::Poor);
    for unclear in ["v002", "v005", "v007", "v020"] {
        assert_eq!(rated(unclear).0, WifiVerdict::Unclear, "{unclear}");
    }
    assert_eq!(venue(&d, "v004").daylight, Daylight::No);
    assert_eq!(venue(&d, "v016").daylight, Daylight::No);
    assert_eq!(venue(&d, "v005").daylight, Daylight::Unknown);
    assert_eq!(venue(&d, "v007").daylight, Daylight::Partial);
}

#[test]
fn real_data_availability_summary() {
    let d = real();
    let mut open = 0;
    let mut unknown = Vec::new();
    let mut unavailable = Vec::new();
    for v in &d.venues {
        match &v.availability {
            Availability::Open(days) => {
                assert!(days.tuesday || days.thursday, "{}", v.id);
                open += 1;
            }
            Availability::Unknown(_) => unknown.push(v.id.as_str()),
            Availability::Unavailable(_) => unavailable.push(v.id.as_str()),
        }
    }
    assert_eq!(unavailable, ["v018"]);
    assert_eq!(
        unknown,
        ["v003", "v005", "v008", "v010", "v020", "v024", "v025"]
    );
    assert_eq!(open, 22);
}

#[test]
fn real_data_location() {
    let d = real();
    assert_eq!(
        venue(&d, "v010").location.station.as_deref(),
        Some("Utrecht Centraal")
    );
    assert_eq!(
        venue(&d, "v002").location.walk,
        Walk::Minutes {
            minutes: 10,
            approx: true
        }
    );
    assert_eq!(venue(&d, "v011").location.walk, Walk::Unknown);
    assert_eq!(venue(&d, "v015").location.walk, Walk::Unknown);
    assert_eq!(venue(&d, "v006").location.class, StationClass::OtherUtrecht);
    assert_eq!(venue(&d, "v021").location.class, StationClass::OtherCity);
    assert_eq!(
        venue(&d, "v013").location.class,
        StationClass::FarForOtherHalf
    );
    assert_eq!(
        venue(&d, "v014").location.class,
        StationClass::FarForOtherHalf
    );
}

#[test]
fn real_data_stale_records_only_affect_time_sensitive_facts() {
    let d = real();
    let stale: Vec<&str> = d
        .venues
        .iter()
        .filter(|v| v.staleness.is_some())
        .map(|v| v.id.as_str())
        .collect();
    assert_eq!(stale, ["v010", "v030"]);

    let v010 = venue(&d, "v010").staleness.as_ref().unwrap();
    assert_eq!(
        (v010.facts.as_slice(), v010.year),
        (&[Fact::Price][..], 2025)
    );
    let v030 = venue(&d, "v030").staleness.as_ref().unwrap();
    assert_eq!(v030.facts, vec![Fact::Price, Fact::Availability]);

    // Unrelated fields of a stale record are still normalised normally.
    assert_eq!(seated(&venue(&d, "v030").capacity), (120, 120));
    assert_eq!(venue(&d, "v030").accessibility, Accessibility::Confirmed);
}

// ======================================================================================
// Phase 6 remediation: regression tests for confirmed review defects
// ======================================================================================

fn availability(text: &str) -> Availability {
    parse_availability(&json!(text))
}

fn assert_unknown_availability(text: &str) {
    assert!(
        matches!(availability(text), Availability::Unknown(_)),
        "'{text}' must be Unknown, got {:?}",
        availability(text)
    );
}

// ---- D-01: negated availability must never read as open ------------------------------

#[test]
fn negated_availability_is_unknown_never_open() {
    for text in [
        "No Tuesday or Thursday available in March",
        "Tuesdays and Thursdays are not available in March",
        "Not available in March 2027",
        "Thursdays unavailable in March",
        "Closed on Tuesdays and Thursdays in March",
        "Tue/Thu in March - can't confirm",
        "Tue and Thu in March are booked",
        "Thu 11 March reserved",
        "Tue/Thu in March, none left",
    ] {
        assert_unknown_availability(text);
    }
}

#[test]
fn the_negation_explanation_quotes_the_listing() {
    let Availability::Unknown(why) = availability("No Tuesday or Thursday available in March")
    else {
        panic!("expected unknown")
    };
    assert!(why.contains("negation"));
    assert!(why.contains("No Tuesday or Thursday available in March"));
}

// ---- D-02: numbers are only dates when they look like dates --------------------------

#[test]
fn numbers_that_are_not_dates_do_not_change_the_weekdays() {
    for (text, tuesday, thursday) in [
        ("Tue/Thu in March, 3 slots left", true, true),
        ("Tue/Thu in March, 10 days notice", true, true),
        ("Thursdays in March, max 2 events per day", false, true),
        ("Thursdays in March (1 per month)", false, true),
        ("Tue/Thu in March 3 slots left", true, true),
        ("Tuesdays in March, 2 rooms free", true, false),
    ] {
        let Availability::Open(days) = availability(text) else {
            panic!("'{text}' should be open, got {:?}", availability(text))
        };
        assert_eq!((days.tuesday, days.thursday), (tuesday, thursday), "{text}");
        assert!(days.dates.is_empty(), "{text}: no number is a date here");
        assert_eq!(
            days.qualifier.as_deref(),
            Some(text),
            "{text}: the unexplained number stays visible as a caveat"
        );
    }
}

#[test]
fn numbers_next_to_a_weekday_or_the_month_are_still_dates() {
    let days = open_days("Tue 9, 16 March; Thu 11 and 25 March");
    assert_eq!(days.dates, vec![9, 16, 11, 25]);
    assert!(days.tuesday && days.thursday);
    assert!(days.qualifier.is_none(), "every number was a date");

    let days = open_days("Tuesday 9th March");
    assert_eq!(days.dates, vec![9]);
    assert!(days.tuesday && !days.thursday);

    // 10 March 2027 is a Wednesday.
    assert!(matches!(
        availability("Wed 10 March"),
        Availability::Unavailable(_)
    ));
}

// ---- D-03: a booking status is only read when it is the whole statement --------------

#[test]
fn fully_booked_in_another_month_is_not_a_march_failure() {
    for text in [
        "Fully booked in February; March open Tue/Thu",
        "Fully booked in February",
        "Fully booked in April, Tue/Thu in March",
        "March: Tue/Thu available, fully booked in January",
    ] {
        assert_unknown_availability(text);
    }
}

#[test]
fn a_whole_statement_booking_status_still_applies() {
    assert!(matches!(
        availability("fully booked Q1 2027"),
        Availability::Unavailable(_)
    ));
    assert!(matches!(
        availability("Fully booked in March 2027"),
        Availability::Unavailable(_)
    ));
    let days = open_days("March 2027: fully booked except 9 and 11 March");
    assert_eq!(days.dates, vec![9, 11]);
}

// ---- weekday ranges are not guessed ---------------------------------------------------

#[test]
fn weekday_ranges_other_than_mon_fri_are_unknown() {
    for text in [
        "Mon-Wed in March",
        "Tue to Thu in March",
        "Tuesday - Thursday, March",
    ] {
        assert_unknown_availability(text);
    }
    assert!(open_days("Mon-Fri in March").thursday);
}

// ---- D-04: Wi-Fi negation, scope and vocabulary --------------------------------------

fn verdict(text: &str) -> WifiVerdict {
    classify_wifi(&json!(text)).verdict
}

#[test]
fn stated_wifi_problems_are_poor_even_next_to_good_words() {
    for text in [
        "fiber but unstable",
        "fiber, not reliable",
        "fiber 1 Gbps, unreliable",
        "dedicated network, slow",
        "fiber, spotty in the breakout rooms",
        "fiber, frequent dropouts",
        "fiber, not very reliable",
        "fiber, wifi not good",
        "fiber, problems reported",
    ] {
        assert_eq!(verdict(text), WifiVerdict::Poor, "{text}");
    }
    // The positive-looking evidence is still recorded, just outvoted.
    let w = classify_wifi(&json!("fiber but unstable"));
    assert!(w.evidence.contains(&WifiEvidence::Fiber));
    assert!(w
        .evidence
        .iter()
        .any(|e| matches!(e, WifiEvidence::ReportedWeak(t) if t.contains("unstable"))));
}

#[test]
fn a_negated_problem_is_not_a_reported_problem() {
    for text in [
        "fiber, no complaints",
        "fiber, not bad",
        "fiber without issues",
        "fiber, never any problems",
        "fiber, no complaints reported",
    ] {
        let w = classify_wifi(&json!(text));
        assert_eq!(w.verdict, WifiVerdict::Acceptable, "{text}");
        assert_eq!(
            w.confidence,
            Confidence::Medium,
            "{text}: the fibre is the evidence"
        );
        assert!(
            w.evidence
                .iter()
                .any(|e| matches!(e, WifiEvidence::NegatedProblem(_))),
            "{text}"
        );
    }
}

#[test]
fn a_negated_problem_alone_is_not_evidence_of_reliability() {
    for text in ["no complaints", "not bad", "no issues"] {
        let w = classify_wifi(&json!(text));
        assert_eq!(w.verdict, WifiVerdict::Unclear, "{text}");
        assert_eq!(w.confidence, Confidence::Low);
    }
}

#[test]
fn resolved_or_past_problems_are_unclear_not_poor_and_not_acceptable() {
    for text in [
        "fiber (complaints resolved in 2026)",
        "fiber, wifi was terrible last year",
        "fiber, previously unstable",
        "fiber; problems fixed",
        "dedicated network, issues since solved",
    ] {
        let w = classify_wifi(&json!(text));
        assert_eq!(w.verdict, WifiVerdict::Unclear, "{text}");
        assert!(
            w.evidence
                .iter()
                .any(|e| matches!(e, WifiEvidence::Ambiguous(_))),
            "{text}"
        );
    }
}

#[test]
fn negation_does_not_reach_across_a_comma_or_but() {
    // "no" belongs to the first clause; "unstable" is a plain problem in the second.
    assert_eq!(verdict("no guest wifi, unstable"), WifiVerdict::Poor);
    assert_eq!(
        verdict("fiber, no complaints but unstable"),
        WifiVerdict::Poor
    );
}

#[test]
fn negated_infrastructure_is_not_counted_as_evidence() {
    for text in ["no fiber", "not fibre, wifi only", "no dedicated network"] {
        assert_eq!(verdict(text), WifiVerdict::Unclear, "{text}");
    }
}

#[test]
fn the_supplied_wifi_wording_is_unchanged() {
    assert_eq!(verdict("complaints reported"), WifiVerdict::Poor);
    assert_eq!(verdict("weak"), WifiVerdict::Poor);
    assert_eq!(verdict("guest wifi"), WifiVerdict::Unclear);
    assert_eq!(verdict("4G backup only in casemates"), WifiVerdict::Unclear);
    assert_eq!(
        classify_wifi(&json!("fiber, 1 Gbps, dedicated event network")).confidence,
        Confidence::High
    );
}

// ---- D-05: a range or approximate price is never an exact amount ---------------------

fn price_charge(price: Value) -> Charge {
    pricing(price, json!(true), "").charge
}

#[test]
fn price_ranges_and_from_prices_are_not_exact_amounts() {
    for price in [
        json!({"type": "per_person", "amount": "59-65", "currency": "EUR", "vat": "incl"}),
        json!({"type": "per_person", "amount": "59 - 65", "currency": "EUR", "vat": "incl"}),
        json!({"type": "per_person", "amount": "59–65", "currency": "EUR", "vat": "incl"}),
        json!({"type": "per_person", "amount": "from 59", "currency": "EUR", "vat": "incl"}),
        json!({"type": "per_person", "amount": "vanaf 59", "currency": "EUR", "vat": "incl"}),
        json!({"type": "per_person", "amount": "~59", "currency": "EUR", "vat": "incl"}),
        json!({"type": "per_person", "amount": "up to 59", "currency": "EUR", "vat": "incl"}),
        json!({"type": "per_person", "amount": "59 to 65", "currency": "EUR", "vat": "incl"}),
        json!({"type": "per_person", "amount": "59/65", "currency": "EUR", "vat": "incl"}),
        json!("€59-65 per person incl. BTW"),
        json!("from €59 per person, excl. VAT"),
        json!("ca. €59 per person incl. BTW"),
        json!("€59 per person or €4.200 per day"),
        json!("€59 per person, min 20 persons"),
    ] {
        let Charge::Unknown(why) = price_charge(price.clone()) else {
            panic!("{price} must not give an exact price")
        };
        assert!(
            why.contains("no exact amount is known") || why.contains("range"),
            "{price}: {why}"
        );
    }
}

#[test]
fn an_inexact_price_gives_no_estimate_and_keeps_the_original_text() {
    let p = pricing(json!("€59-65 per person incl. BTW"), json!(true), "");
    let Estimate::Unavailable(why) = estimate_cost(&p, 120, VAT) else {
        panic!("a range must not produce a total")
    };
    assert!(why.contains("€59-65 per person incl. BTW"), "{why}");
    assert!(
        p.assumptions.is_empty(),
        "nothing was read, so nothing is claimed"
    );
}

#[test]
fn exact_prices_with_separators_and_trailing_text_still_parse() {
    for (price, expected) in [
        (json!("€9.800,- per dag excl. BTW"), 9800.0),
        (json!("€4.200 per dagdeel ex. BTW"), 4200.0),
        (json!("€ 72,50 per persoon incl. BTW"), 72.5),
        (json!("€40 pp incl. BTW"), 40.0),
        (
            json!({"type":"per_day","amount":"9.800,50","currency":"EUR","vat":"excl"}),
            9800.5,
        ),
    ] {
        let Charge::Quoted(q) = price_charge(price.clone()) else {
            panic!("{price} should be an exact price")
        };
        assert_eq!(q.amount, expected, "{price}");
    }
}

#[test]
fn an_unreadable_minimum_spend_is_recorded_not_silently_dropped() {
    let p = pricing(
        json!({"type":"per_person","amount":95,"currency":"EUR","vat":"excl","minimum_spend":"from 10.000"}),
        json!(true),
        "",
    );
    assert!(p.min_spend.is_none());
    assert!(p
        .assumptions
        .iter()
        .any(|a| a.contains("minimum spend") && a.contains("not used")));
}

// ---- D-14: euro spellings -------------------------------------------------------------

#[test]
fn common_euro_spellings_are_euros_and_other_currencies_are_not_converted() {
    for code in ["EUR", "eur", "€", "euro", "EURO", "Euros", " eur "] {
        let p = pricing(
            json!({"type":"per_person","amount":60,"currency":code,"vat":"incl"}),
            json!(true),
            "",
        );
        let Charge::Quoted(q) = p.charge else {
            panic!("{code}")
        };
        assert_eq!(q.currency, Currency::Eur, "{code:?}");
    }
    for code in ["USD", "$", "GBP", "CHF"] {
        let p = pricing(
            json!({"type":"per_person","amount":60,"currency":code,"vat":"incl"}),
            json!(true),
            "",
        );
        let Charge::Quoted(q) = &p.charge else {
            panic!("{code}")
        };
        assert!(matches!(q.currency, Currency::Other(_)), "{code}");
        assert!(
            matches!(estimate_cost(&p, 120, VAT), Estimate::Unavailable(_)),
            "{code}"
        );
    }
}

#[test]
fn free_text_prices_recognise_euro_words_but_not_look_alikes() {
    let Charge::Quoted(q) = price_charge(json!("60 euro per person incl. BTW")) else {
        panic!("euro word")
    };
    assert_eq!(q.currency, Currency::Eur);
    // "eur" inside another word is not a currency.
    assert!(matches!(
        price_charge(json!("60 neuronal per person incl. BTW")),
        Charge::Unknown(_)
    ));
}

// ---- D-06: walk time is only read when it is clearly minutes -------------------------

fn walk_of(value: Value) -> Walk {
    parse_location(&json!("Utrecht Centraal"), &json!("Utrecht"), &value).walk
}

#[test]
fn only_plain_minutes_are_read_as_walking_time() {
    for (value, minutes, approx) in [
        (json!(6), 6, false),
        (json!(6.0), 6, false),
        (json!("6"), 6, false),
        (json!("6 min"), 6, false),
        (json!("6 minutes"), 6, false),
        (json!("10min"), 10, false),
        (json!("~10 min"), 10, true),
        (json!("~ 10 min"), 10, true),
        (json!("about 7 minutes"), 7, true),
        (json!("approx. 12 min"), 12, true),
        (json!("ca. 5 min"), 5, true),
    ] {
        assert_eq!(
            walk_of(value.clone()),
            Walk::Minutes { minutes, approx },
            "{value}"
        );
    }
}

#[test]
fn distances_ranges_and_other_transport_are_unknown_never_minutes() {
    for text in [
        "2 km",
        "1.5 km",
        "800 m",
        "2km",
        "10-15 min",
        "10 to 15 min",
        "5 min by bike",
        "5 min by car",
        "7.5 min",
        "close",
        "",
        "min 5",
        "5 min 10 sec",
        "1 hour",
    ] {
        assert_eq!(walk_of(json!(text)), Walk::Unknown, "{text:?}");
    }
    for number in [json!(-3), json!(7.5), json!(null), json!(true)] {
        assert_eq!(walk_of(number.clone()), Walk::Unknown, "{number}");
    }
}

#[test]
fn an_unreadable_walk_text_is_reported_with_the_original_wording() {
    let raw = json!({"id": "x", "name": "X", "city": "Utrecht", "nearest_station": "Utrecht Centraal", "walk_minutes": "2 km"});
    let venue = normalize_venue(&raw, Some(2026)).unwrap();
    assert_eq!(venue.location.walk, Walk::Unknown);
    assert!(venue
        .warnings
        .iter()
        .any(|w| w.contains("'2 km'") && w.contains("not understood")));
    assert_eq!(
        venue.raw["walk_minutes"], "2 km",
        "the source value is untouched"
    );
}

// ---- D-07: explicit seated ranges ----------------------------------------------------

#[test]
fn an_explicit_seated_range_keeps_both_ends() {
    for (text, min, max, basis) in [
        ("80-120 seated", 80, 120, CapacityBasis::Seated),
        ("80 - 120 seated", 80, 120, CapacityBasis::Seated),
        ("120-150 seats", 120, 150, CapacityBasis::Seated),
        ("100-140 theatre", 100, 140, CapacityBasis::Theatre),
        ("90 seated", 90, 90, CapacityBasis::Seated),
    ] {
        let c = parse_capacity(&json!(text));
        assert_eq!(c.seated, Seated::Known { min, max }, "{text}");
        assert_eq!(c.basis, basis, "{text}");
    }
}

#[test]
fn a_seated_range_is_kept_apart_from_standing_and_other_layouts() {
    let c = parse_capacity(&json!("80-120 seated / 150-200 standing"));
    assert_eq!(c.seated, Seated::Known { min: 80, max: 120 });
    assert_eq!(c.standing, Some(200));

    let c = parse_capacity(&json!("100-150 standing"));
    assert!(
        matches!(c.seated, Seated::Unknown(_)),
        "standing never becomes seated"
    );
    assert_eq!(c.standing, Some(150));

    let c = parse_capacity(&json!("120 theatre / 60-80 cabaret"));
    assert_eq!(c.seated, Seated::Known { min: 120, max: 120 });
    assert_eq!(c.other_layouts, vec![("60-80 cabaret".to_string(), 80)]);
}

#[test]
fn seated_and_standing_in_one_part_are_not_guessed() {
    for text in ["seated 90 - 130 standing", "90 seated 130 standing"] {
        let c = parse_capacity(&json!(text));
        assert!(matches!(c.seated, Seated::Unknown(_)), "{text}");
        assert_eq!(c.standing, None, "{text}: no figure is assigned");
    }
}

#[test]
fn a_reversed_or_three_figure_seated_text_is_not_used() {
    for text in ["120-80 seated", "80-100-120 seated"] {
        assert!(
            matches!(parse_capacity(&json!(text)).seated, Seated::Unknown(_)),
            "{text}"
        );
    }
}

// ---- D-13: integer-valued floats ------------------------------------------------------

#[test]
fn integer_valued_floats_are_read_like_integers() {
    assert_eq!(parse_capacity(&json!(130.0)), parse_capacity(&json!(130)));
    assert_eq!(parse_breakouts(&json!(4.0)), parse_breakouts(&json!(4)));
    assert_eq!(walk_of(json!(5.0)), walk_of(json!(5)));
    let c = parse_capacity(&json!({"plenary_theatre": 140.0, "standing": 200.0}));
    assert_eq!(c.seated, Seated::Known { min: 140, max: 140 });
    assert_eq!(c.standing, Some(200));
}

#[test]
fn non_integral_negative_or_oversized_numbers_are_still_rejected() {
    for number in [
        json!(130.5),
        json!(-1.0),
        json!(-130),
        json!(1e12),
        json!(0.0),
        json!(0),
    ] {
        assert!(
            matches!(parse_capacity(&number).seated, Seated::Unknown(_)),
            "{number}"
        );
    }
    for number in [json!(4.5), json!(-4.0), json!(1e12)] {
        assert!(
            matches!(parse_breakouts(&number), Breakouts::Unknown(_)),
            "{number}"
        );
    }
    assert!(matches!(
        parse_breakouts(&json!(0.0)),
        Breakouts::Known { min: 0, max: 0, .. }
    ));
}

// ---- D-11: UTF-8 byte-order mark ------------------------------------------------------

#[test]
fn a_utf8_byte_order_mark_is_accepted() {
    let body = json!({"venues": [{"id": "a", "name": "Alpha", "city": "Utrecht"}]}).to_string();
    let with_bom = format!("\u{feff}{body}");
    let dataset = parse_dataset(&with_bom).expect("BOM is skipped");
    assert_eq!(dataset.venues.len(), 1);
    assert_eq!(dataset.venues[0].name, "Alpha");
    // Without a BOM nothing changes; garbage after a BOM is still an error.
    assert!(parse_dataset(&body).is_ok());
    assert!(matches!(
        parse_dataset("\u{feff}{ nope"),
        Err(DatasetError::InvalidJson(_))
    ));
}

// ---- D-09: stale-listing phrases --------------------------------------------------------

fn stale_facts(notes: &str) -> Option<(Vec<Fact>, i32)> {
    detect_staleness(notes, Some(2026)).map(|s| (s.facts, s.year))
}

#[test]
fn common_stale_price_phrases_are_recognised() {
    for notes in [
        "Rate from 2025 partner sheet.",
        "Prices valid until 2024.",
        "Price list 2023",
        "Pricing from 2022 brochure.",
        "Tarief vanaf 2024 geldig",
        "Great venue. Tarieven valid till 2025; catering extra.",
    ] {
        let (facts, _) = stale_facts(notes).unwrap_or_else(|| panic!("'{notes}' should be stale"));
        assert_eq!(facts, vec![Fact::Price], "{notes}: only price is affected");
    }
    assert_eq!(stale_facts("Price list 2023").unwrap().1, 2023);
}

#[test]
fn update_markers_make_price_and_availability_stale() {
    for notes in [
        "Last updated 2023.",
        "Updated: 2023-05",
        "Listing refreshed 2021.",
        "Data verified in 2022",
    ] {
        let (facts, _) = stale_facts(notes).unwrap_or_else(|| panic!("'{notes}'"));
        assert_eq!(facts, vec![Fact::Price, Fact::Availability], "{notes}");
    }
}

#[test]
fn an_availability_statement_with_an_old_date_marks_only_availability() {
    let (facts, year) = stale_facts("Availability list from 2022.").unwrap();
    assert_eq!((facts, year), (vec![Fact::Availability], 2022));
}

#[test]
fn unrelated_or_current_years_are_not_evidence_of_staleness() {
    for notes in [
        "Renovated in 2019.",
        "Founded 1998. Rebuilt 2015.",
        "Previous booking: partner day, March 2026 (via Aplaniq).",
        "Prices include lunch since 2020.",
        "Prices increased in 2022.",
        "Rate from 2026 partner sheet.",
        "Prices valid until 2028.",
        "Last updated 2026.",
        "Updated 1999",
        "Rate from 20250 partner sheet.",
        "Modern, functional.",
        "",
    ] {
        assert!(stale_facts(notes).is_none(), "'{notes}' must not be stale");
    }
}

#[test]
fn staleness_is_scoped_per_sentence_and_the_oldest_year_is_reported() {
    let (facts, year) =
        stale_facts("Rate from 2025. Availability list from 2022. Renovated 2010.").unwrap();
    assert_eq!(facts, vec![Fact::Price, Fact::Availability]);
    assert_eq!(year, 2022);
    // A year in one sentence does not combine with a subject in another.
    assert!(stale_facts("Renovated in 2019. Prices valid for large groups.").is_none());
}

#[test]
fn staleness_keeps_the_original_notes_as_evidence_and_needs_an_export_year() {
    let notes = "Prices valid until 2024.";
    let stale = detect_staleness(notes, Some(2026)).unwrap();
    assert_eq!(stale.evidence, notes);
    assert!(detect_staleness(notes, None).is_none());
}
