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
        Estimate::Unavailable(why) => panic!("expected an estimate, got: {why}"),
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
    assert!(matches!(v.wifi, Wifi::Unclear(_)));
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
fn half_day_price_spans_one_to_two_units() {
    let p = pricing(json!("€4.200 per dagdeel ex. BTW"), json!("partial"), "");
    let c = estimate(&p, 120);
    close(c.low, 4200.0);
    close(c.high, 8400.0 * 1.21);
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
    let result = parse_accessibility(&json!(true), "Breakouts upstairs, stairs only.");
    let Accessibility::Partial(why) = result else {
        panic!("conflicting evidence must not be Confirmed, got {result:?}")
    };
    assert!(why.contains("conflicting"));
}

// ---- wifi and daylight ------------------------------------------------------------

#[test]
fn wifi_with_stated_throughput_or_fibre_is_positive() {
    for strong in [
        "fiber 1 Gbps",
        "fiber, 1 Gbps, dedicated event network",
        "fiber 500 Mbps",
    ] {
        assert_eq!(classify_wifi(&json!(strong)), Wifi::Strong, "{strong}");
    }
    for adequate in ["fiber", "good", "fiber 50 Mbps"] {
        assert_eq!(
            classify_wifi(&json!(adequate)),
            Wifi::Adequate,
            "{adequate}"
        );
    }
}

#[test]
fn wifi_problems_are_poor() {
    assert!(matches!(classify_wifi(&json!("weak")), Wifi::Poor(_)));
    assert!(matches!(
        classify_wifi(&json!("complaints reported")),
        Wifi::Poor(_)
    ));
}

#[test]
fn insufficient_wifi_evidence_never_becomes_positive() {
    for vague in [
        json!(null),
        json!("guest wifi"),
        json!("fair"),
        json!("4G backup only in casemates"),
        json!("available"),
        json!(""),
    ] {
        assert!(matches!(classify_wifi(&vague), Wifi::Unclear(_)), "{vague}");
    }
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
    assert!(
        matches!(b.wifi, Wifi::Unclear(_)),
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
    assert_eq!(venue(&d, "v001").wifi, Wifi::Strong);
    assert_eq!(venue(&d, "v006").wifi, Wifi::Strong);
    assert_eq!(venue(&d, "v012").wifi, Wifi::Adequate);
    assert!(matches!(venue(&d, "v004").wifi, Wifi::Poor(_)));
    assert!(matches!(venue(&d, "v025").wifi, Wifi::Poor(_)));
    for unclear in ["v002", "v005", "v007", "v020"] {
        assert!(
            matches!(venue(&d, unclear).wifi, Wifi::Unclear(_)),
            "{unclear}"
        );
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
