use serde_json::{json, Value};
use venue_shortlist::filter::*;
use venue_shortlist::models::*;
use venue_shortlist::normalize::{normalize_venue, parse_dataset};

const REAL_DATA: &str = include_str!("../data/venues.json");

// ---- helpers ---------------------------------------------------------------------

/// A venue that passes every check under the default requirements.
fn base() -> Value {
    json!({
        "id": "t1", "name": "Test Hall", "city": "Utrecht",
        "nearest_station": "Utrecht Centraal", "walk_minutes": 5,
        "capacity": 130, "breakout_rooms": 4,
        "price": {"type": "per_person", "amount": 60, "currency": "EUR", "vat": "incl"},
        "catering_included": true,
        "wheelchair_accessible": true,
        "daylight": "yes",
        "wifi": "fiber, dedicated event network",
        "availability": "Tue and Thu available in March 2027",
        "notes": ""
    })
}

fn with(changes: Value) -> Value {
    let mut venue = base();
    for (key, value) in changes.as_object().unwrap() {
        venue[key] = value.clone();
    }
    venue
}

fn venue_of(raw: Value) -> Venue {
    normalize_venue(&raw, Some(2026)).expect("fixture is a valid record")
}

fn run(raw: Value) -> (Outcome, Vec<CheckResult>) {
    run_with(raw, &Requirements::default())
}

fn run_with(raw: Value, req: &Requirements) -> (Outcome, Vec<CheckResult>) {
    let venue = venue_of(raw);
    let evaluation = evaluate(&venue, req);
    (evaluation.outcome, evaluation.results)
}

fn check_of(raw: Value, id: CheckId) -> Check {
    run(raw).1.into_iter().find(|r| r.id == id).unwrap().check
}

fn is_pass(check: &Check) -> bool {
    matches!(check, Check::Pass(_))
}
fn is_fail(check: &Check) -> bool {
    matches!(check, Check::Fail(_))
}
fn is_unknown(check: &Check) -> bool {
    matches!(check, Check::Unknown(_))
}
fn text(check: &Check) -> &str {
    match check {
        Check::Pass(t) | Check::Fail(t) | Check::Unknown(t) => t,
    }
}

fn budget_of(price: Value, catering: bool, req: &Requirements) -> Check {
    let (_, results) = run_with(
        with(json!({"price": price, "catering_included": catering})),
        req,
    );
    results
        .into_iter()
        .find(|r| r.id == CheckId::Budget)
        .unwrap()
        .check
}

fn per_day(amount: f64, vat: &str) -> Value {
    json!({"type": "per_day", "amount": amount, "currency": "EUR", "vat": vat})
}

fn venue_only() -> Requirements {
    Requirements {
        budget_scope: BudgetScope::VenueOnly,
        ..Requirements::default()
    }
}

// ---- baseline and outcome rules ----------------------------------------------------

#[test]
fn fully_confirmed_venue_is_eligible_and_every_check_passes() {
    let (outcome, results) = run(base());
    assert_eq!(outcome, Outcome::Eligible);
    assert_eq!(results.len(), 7);
    assert!(results.iter().all(|r| is_pass(&r.check)), "{results:?}");
    let ids: Vec<CheckId> = results.iter().map(|r| r.id).collect();
    let mut sorted = ids.clone();
    sorted.sort();
    assert_eq!(ids, sorted, "results come in a fixed order");
}

#[test]
fn fail_beats_unknown_beats_pass() {
    let pass = CheckResult {
        id: CheckId::Wifi,
        check: Check::Pass("ok".into()),
    };
    let unknown = CheckResult {
        id: CheckId::Budget,
        check: Check::Unknown("?".into()),
    };
    let fail = CheckResult {
        id: CheckId::Capacity,
        check: Check::Fail("no".into()),
    };
    assert_eq!(classify(std::slice::from_ref(&pass)), Outcome::Eligible);
    assert_eq!(
        classify(&[pass.clone(), unknown.clone()]),
        Outcome::NeedsConfirmation
    );
    assert_eq!(
        classify(&[unknown.clone(), fail.clone(), pass.clone()]),
        Outcome::Rejected
    );
    assert_eq!(classify(&[fail, unknown]), Outcome::Rejected);
}

#[test]
fn a_confirmed_failure_rejects_even_when_everything_else_is_excellent() {
    let (outcome, _) = run(with(json!({"capacity": 100})));
    assert_eq!(outcome, Outcome::Rejected);
}

#[test]
fn an_unknown_alone_needs_confirmation() {
    let (outcome, results) = run(with(json!({"wifi": null})));
    assert_eq!(outcome, Outcome::NeedsConfirmation);
    assert_eq!(results.iter().filter(|r| is_unknown(&r.check)).count(), 1);
}

#[test]
fn multiple_failures_and_unknowns_are_all_reported() {
    let raw = with(json!({
        "capacity": 60,                 // fail
        "breakout_rooms": 1,            // fail
        "wheelchair_accessible": null,  // unknown
        "wifi": "guest wifi",           // unknown
        "availability": "ask",          // unknown
        "walk_minutes": null            // unknown
    }));
    let venue = venue_of(raw);
    let evaluation = evaluate(&venue, &Requirements::default());
    assert_eq!(evaluation.outcome, Outcome::Rejected);

    let failed: Vec<CheckId> = evaluation.failures().iter().map(|(id, _)| *id).collect();
    assert_eq!(failed, [CheckId::Capacity, CheckId::Breakouts]);
    let open: Vec<CheckId> = evaluation.unknowns().iter().map(|(id, _)| *id).collect();
    assert_eq!(
        open,
        [
            CheckId::Accessibility,
            CheckId::Wifi,
            CheckId::Availability,
            CheckId::Connectivity
        ],
        "open questions are kept even for a rejected venue"
    );
}

#[test]
fn failures_in_every_check_at_once() {
    let raw = with(json!({
        "capacity": 10, "breakout_rooms": 0, "wheelchair_accessible": false,
        "wifi": "weak", "availability": "fully booked Q1 2027",
        "price": per_day(20000.0, "incl"), "catering_included": true
    }));
    let venue = venue_of(raw);
    let evaluation = evaluate(&venue, &Requirements::default());
    assert_eq!(evaluation.outcome, Outcome::Rejected);
    assert_eq!(evaluation.failures().len(), 6, "connectivity cannot fail");
    assert!(is_pass(evaluation.check(CheckId::Connectivity)));
}

// ---- capacity ----------------------------------------------------------------------

#[test]
fn capacity_boundaries_around_the_required_120() {
    assert!(is_fail(&check_of(
        with(json!({"capacity": 119})),
        CheckId::Capacity
    )));
    assert!(is_pass(&check_of(
        with(json!({"capacity": 120})),
        CheckId::Capacity
    )));
    assert!(is_pass(&check_of(
        with(json!({"capacity": 121})),
        CheckId::Capacity
    )));
}

#[test]
fn capacity_ranges_pass_fail_or_need_confirmation() {
    assert!(is_pass(&check_of(
        with(json!({"capacity": "120-150"})),
        CheckId::Capacity
    )));
    assert!(is_fail(&check_of(
        with(json!({"capacity": "100-119"})),
        CheckId::Capacity
    )));
    let straddle = check_of(with(json!({"capacity": "80-120"})), CheckId::Capacity);
    assert!(is_unknown(&straddle));
    assert!(text(&straddle).contains("80-120"));
}

#[test]
fn standing_capacity_never_satisfies_the_seated_requirement() {
    let fail = check_of(
        with(json!({"capacity": "90 seated / 130 standing"})),
        CheckId::Capacity,
    );
    assert!(is_fail(&fail));
    assert!(text(&fail).contains("standing capacity 130 is not counted"));

    let only_standing = check_of(with(json!({"capacity": "300 standing"})), CheckId::Capacity);
    assert!(
        is_unknown(&only_standing),
        "no seated figure: must be confirmed"
    );
}

#[test]
fn missing_zero_or_invalid_capacity_needs_confirmation_not_rejection() {
    for bad in [json!(null), json!(0), json!("lots"), json!(-3)] {
        let check = check_of(with(json!({"capacity": bad})), CheckId::Capacity);
        assert!(is_unknown(&check), "{bad}");
    }
}

#[test]
fn theatre_figure_is_used_for_object_capacity() {
    let pass = check_of(
        with(json!({"capacity": {"plenary_theatre": 140, "plenary_cabaret": 90}})),
        CheckId::Capacity,
    );
    assert!(is_pass(&pass));
    assert!(text(&pass).contains("theatre"));
}

#[test]
fn bare_number_passes_but_says_the_configuration_is_not_stated() {
    let check = check_of(base(), CheckId::Capacity);
    assert!(is_pass(&check));
    assert!(text(&check).contains("configuration not stated"));
}

#[test]
fn headcount_is_a_parameter() {
    let req = Requirements {
        headcount: 80,
        ..Requirements::default()
    };
    let (outcome, _) = run_with(with(json!({"capacity": 85})), &req);
    assert_eq!(outcome, Outcome::Eligible);
    let (outcome, _) = run(with(json!({"capacity": 85})));
    assert_eq!(outcome, Outcome::Rejected);
}

// ---- breakout rooms ------------------------------------------------------------------

#[test]
fn breakout_room_boundaries() {
    for (rooms, expect_pass) in [
        (json!(0), false),
        (json!(2), false),
        (json!(3), true),
        (json!(4), true),
    ] {
        let check = check_of(with(json!({"breakout_rooms": rooms})), CheckId::Breakouts);
        assert_eq!(is_pass(&check), expect_pass, "{rooms}");
        assert_eq!(is_fail(&check), !expect_pass, "{rooms}");
    }
}

#[test]
fn ambiguous_breakout_counts_need_confirmation() {
    for ambiguous in [
        json!("2-3"),
        json!("3 (one is the lounge)"),
        json!(null),
        json!("several"),
    ] {
        let check = check_of(
            with(json!({"breakout_rooms": ambiguous})),
            CheckId::Breakouts,
        );
        assert!(is_unknown(&check), "{ambiguous}");
    }
    assert!(is_pass(&check_of(
        with(json!({"breakout_rooms": "4-6"})),
        CheckId::Breakouts
    )));
    assert!(is_fail(&check_of(
        with(json!({"breakout_rooms": "1-2"})),
        CheckId::Breakouts
    )));
}

// ---- accessibility across all required spaces -------------------------------------------

#[test]
fn accessibility_pass_fail_unknown() {
    assert!(is_pass(&check_of(base(), CheckId::Accessibility)));
    assert!(is_fail(&check_of(
        with(json!({"wheelchair_accessible": false})),
        CheckId::Accessibility
    )));
    for unknown in [json!(null), json!("unknown")] {
        assert!(is_unknown(&check_of(
            with(json!({"wheelchair_accessible": unknown})),
            CheckId::Accessibility
        )));
    }
}

#[test]
fn accessible_plenary_with_stairs_only_breakouts_fails() {
    let notes = "Plenary on ground floor, breakouts on 1st floor (stairs only).";
    for flag in [json!("ground floor only"), json!(true), json!("yes")] {
        let check = check_of(
            with(json!({"wheelchair_accessible": flag, "notes": notes})),
            CheckId::Accessibility,
        );
        assert!(is_fail(&check), "{flag}");
        assert!(text(&check).contains("breakout"));
    }
}

#[test]
fn access_confirmed_for_only_some_spaces_needs_confirmation() {
    for partial in [
        json!("yes, except casemate rooms"),
        json!("lift to 1st floor, breakout rooms on 2nd floor"),
        json!("ground floor only"),
    ] {
        let check = check_of(
            with(json!({"wheelchair_accessible": partial})),
            CheckId::Accessibility,
        );
        assert!(is_unknown(&check), "{partial}");
        assert!(text(&check).contains("not confirmed"));
    }
}

#[test]
fn accessible_flag_is_provisional_and_the_caveat_and_source_are_kept() {
    let venue = venue_of(with(json!({"wheelchair_accessible": "yes"})));
    let evaluation = evaluate(&venue, &Requirements::default());
    let check = evaluation.check(CheckId::Accessibility);
    assert!(is_pass(check));
    assert!(text(check).contains("provisionally accessible"));
    assert!(text(check).contains("not been independently verified"));
    assert!(
        text(check).contains("the listing says 'yes'"),
        "the source value is quoted"
    );
    assert!(
        !evaluation.warnings.iter().any(|w| w.contains("accessib")),
        "the caveat lives in the check evidence, not repeated as a warning"
    );
}

#[test]
fn unknown_accessibility_is_never_described_as_accessible() {
    let check = check_of(
        with(json!({"wheelchair_accessible": "unknown"})),
        CheckId::Accessibility,
    );
    assert!(is_unknown(&check));
    assert!(!text(&check).contains("listed as wheelchair accessible"));
}

// ---- wifi ----------------------------------------------------------------------------------

#[test]
fn wifi_evidence_pass_fail_unknown() {
    for ok in ["fiber, dedicated event network", "fiber", "fiber 500 Mbps"] {
        assert!(
            is_pass(&check_of(with(json!({"wifi": ok})), CheckId::Wifi)),
            "{ok}"
        );
    }
    for bad in ["weak", "complaints reported"] {
        assert!(
            is_fail(&check_of(with(json!({"wifi": bad})), CheckId::Wifi)),
            "{bad}"
        );
    }
    for vague in [
        json!(null),
        json!("guest wifi"),
        json!("fair"),
        json!("4G backup only in casemates"),
    ] {
        assert!(
            is_unknown(&check_of(with(json!({"wifi": vague})), CheckId::Wifi)),
            "{vague}"
        );
    }
}

#[test]
fn a_bare_good_rating_does_not_establish_reliable_wifi() {
    for rating in ["good", "excellent"] {
        let (outcome, results) = run(with(json!({"wifi": rating})));
        let wifi = &results
            .iter()
            .find(|r| r.id == CheckId::Wifi)
            .unwrap()
            .check;
        assert!(is_unknown(wifi), "{rating}");
        assert!(text(wifi).contains("low confidence"));
        assert!(text(wifi).contains("general statement"));
        assert_eq!(outcome, Outcome::NeedsConfirmation);
    }
}

#[test]
fn medium_confidence_wifi_passes_with_its_evidence_shown() {
    let check = check_of(with(json!({"wifi": "fiber"})), CheckId::Wifi);
    assert!(is_pass(&check));
    assert!(text(&check).contains("medium confidence"));
    assert!(text(&check).contains("fibre connection"));
}

#[test]
fn high_bandwidth_does_not_override_complaints() {
    let check = check_of(
        with(json!({"wifi": "fiber 1 Gbps, dedicated, complaints reported"})),
        CheckId::Wifi,
    );
    assert!(is_fail(&check));
    assert!(text(&check).contains("complaints reported"));
}

#[test]
fn bandwidth_alone_is_not_enough_to_pass() {
    assert!(is_unknown(&check_of(
        with(json!({"wifi": "1 Gbps"})),
        CheckId::Wifi
    )));
}

#[test]
fn wifi_result_shows_evidence_and_confidence() {
    let check = check_of(base(), CheckId::Wifi);
    assert!(is_pass(&check));
    assert!(text(&check).contains("high confidence"));
    assert!(text(&check).contains("dedicated event network"));
}

// ---- availability ----------------------------------------------------------------------------

#[test]
fn availability_pass_says_the_exact_date_is_still_to_confirm() {
    let check = check_of(base(), CheckId::Availability);
    assert!(is_pass(&check));
    assert!(text(&check).contains("exact date to be confirmed"));
    assert!(text(&check).contains("provisional"));
}

#[test]
fn availability_uncertainty_needs_confirmation() {
    for unsure in [
        "ask",
        "unknown",
        "Tue/Thu",
        "Tuesdays only",
        "Tue and Thu available in March 2026",
    ] {
        let check = check_of(with(json!({"availability": unsure})), CheckId::Availability);
        assert!(is_unknown(&check), "{unsure}");
    }
    assert!(is_unknown(&check_of(
        with(json!({"availability": null})),
        CheckId::Availability
    )));
}

#[test]
fn explicit_unavailability_fails() {
    for gone in ["fully booked Q1 2027", "Wednesdays in March"] {
        assert!(
            is_fail(&check_of(
                with(json!({"availability": gone})),
                CheckId::Availability
            )),
            "{gone}"
        );
    }
}

#[test]
fn qualified_availability_passes_with_the_caveat_visible() {
    let check = check_of(
        with(json!({"availability": "most Thursdays in March"})),
        CheckId::Availability,
    );
    assert!(is_pass(&check));
    assert!(text(&check).contains("most Thursdays in March"));
    assert!(text(&check).contains("Thursday only"));
}

// ---- connectivity ---------------------------------------------------------------------------------

#[test]
fn there_is_no_walking_limit() {
    for walk in [json!(1), json!(35), json!(90)] {
        let check = check_of(with(json!({"walk_minutes": walk})), CheckId::Connectivity);
        assert!(is_pass(&check), "{walk}");
    }
    let long = check_of(with(json!({"walk_minutes": 35})), CheckId::Connectivity);
    assert!(text(&long).contains("no walking limit"));
}

#[test]
fn other_cities_by_train_stay_candidates() {
    for (station, city) in [
        ("Amersfoort Centraal", "Amersfoort"),
        ("'s-Hertogenbosch", "Den Bosch"),
        ("Amsterdam Muiderpoort", "Amsterdam"),
        ("Eindhoven Strijp-S", "Eindhoven"),
    ] {
        let check = check_of(
            with(json!({"nearest_station": station, "city": city})),
            CheckId::Connectivity,
        );
        assert!(is_pass(&check), "{station}");
    }
}

#[test]
fn missing_transport_information_is_never_treated_as_good() {
    let no_walk = check_of(with(json!({"walk_minutes": null})), CheckId::Connectivity);
    assert!(is_unknown(&no_walk));
    assert!(text(&no_walk).contains("not stated"));
    assert!(is_unknown(&check_of(
        with(json!({"nearest_station": null})),
        CheckId::Connectivity
    )));
    assert!(is_unknown(&check_of(
        with(json!({"walk_minutes": "close by"})),
        CheckId::Connectivity
    )));
}

#[test]
fn approximate_walk_time_is_marked_as_approximate() {
    let check = check_of(
        with(json!({"walk_minutes": "~10 min"})),
        CheckId::Connectivity,
    );
    assert!(is_pass(&check));
    assert!(text(&check).contains("about 10"));
}

// ---- budget (default all-in scope) ------------------------------------------------------------------

#[test]
fn all_in_budget_boundaries_with_catering_included() {
    let req = Requirements::default();
    // VAT-inclusive prices: exactly on the budget passes, one cent over fails.
    assert!(is_pass(&budget_of(per_day(15000.0, "incl"), true, &req)));
    assert!(is_fail(&budget_of(per_day(15000.01, "incl"), true, &req)));
    assert!(is_pass(&budget_of(per_day(14999.99, "incl"), true, &req)));
}

#[test]
fn vat_dependent_budget_needs_confirmation() {
    let req = Requirements::default();
    // 12,400 excl VAT: 12,400 as quoted, 15,004 with the assumed 21% ceiling.
    let check = budget_of(per_day(12400.0, "excl"), true, &req);
    assert!(is_unknown(&check));
    assert!(text(&check).contains("VAT"));
    // 12,396 excl VAT stays under 15,000 even with the ceiling.
    assert!(is_pass(&budget_of(per_day(12396.0, "excl"), true, &req)));
    // 15,001 excl VAT already exceeds the budget as quoted.
    assert!(is_fail(&budget_of(per_day(15001.0, "excl"), true, &req)));
}

#[test]
fn per_person_and_per_day_prices_are_compared_on_the_same_basis() {
    let req = Requirements::default();
    // 120 x 125 = 15,000 incl: exactly the budget.
    let per_person = json!({"type": "per_person", "amount": 125, "currency": "EUR", "vat": "incl"});
    assert!(is_pass(&budget_of(per_person, true, &req)));
    let per_person_over =
        json!({"type": "per_person", "amount": 125.01, "currency": "EUR", "vat": "incl"});
    assert!(is_fail(&budget_of(per_person_over, true, &req)));
}

#[test]
fn unknown_prices_are_never_zero() {
    let req = Requirements::default();
    for price in [
        json!(null),
        json!("on request"),
        json!({"type": "per_day", "amount": 0, "currency": "EUR"}),
    ] {
        let check = budget_of(price.clone(), true, &req);
        assert!(is_unknown(&check), "{price}");
    }
}

#[test]
fn usd_prices_are_not_compared_with_euros() {
    let usd = json!({"type": "per_person", "amount": 10, "currency": "USD", "vat": "excl"});
    let check = budget_of(usd, true, &Requirements::default());
    assert!(is_unknown(&check));
    assert!(text(&check).contains("USD") && text(&check).contains("exchange rate"));
    // Even a tiny USD figure cannot make the venue pass; a huge one cannot fail it.
    let huge = json!({"type": "per_person", "amount": 99999, "currency": "USD", "vat": "excl"});
    assert!(is_unknown(&budget_of(huge, true, &Requirements::default())));
}

#[test]
fn all_in_without_included_catering_cannot_establish_the_total() {
    let req = Requirements::default();
    let price = per_day(9000.0, "incl");
    let not_included = budget_of(price.clone(), false, &req);
    assert!(is_unknown(&not_included));
    assert!(text(&not_included).contains("total event cost not established"));
    assert!(text(&not_included).contains("no catering price is listed"));
}

#[test]
fn mandatory_catering_is_never_ignored() {
    let raw = with(json!({
        "price": per_day(9000.0, "incl"),
        "catering_included": false,
        "notes": "Catering mandatory via in-house caterer (~€35 pp)."
    }));
    let venue = venue_of(raw);
    let evaluation = evaluate(&venue, &Requirements::default());
    let budget = evaluation.check(CheckId::Budget);
    assert!(is_unknown(budget));
    assert!(text(budget).contains("mandatory"));
    assert!(evaluation
        .warnings
        .iter()
        .any(|w| w.contains("mandatory catering")));
    assert_eq!(evaluation.outcome, Outcome::NeedsConfirmation);
}

#[test]
fn catering_flag_contradicted_by_notes_does_not_count_as_included() {
    let raw = with(json!({
        "price": per_day(9000.0, "incl"),
        "catering_included": true,
        "notes": "Catering is mandatory and billed separately."
    }));
    let (outcome, results) = run(raw);
    let budget = results.iter().find(|r| r.id == CheckId::Budget).unwrap();
    assert!(is_unknown(&budget.check));
    assert_eq!(outcome, Outcome::NeedsConfirmation);
}

#[test]
fn venue_cost_above_budget_fails_whatever_the_catering() {
    let req = Requirements::default();
    for catering in [true, false] {
        let check = budget_of(per_day(15500.0, "incl"), catering, &req);
        assert!(is_fail(&check), "catering={catering}");
    }
}

#[test]
fn minimum_spend_counts_towards_the_budget() {
    let price = json!({"type": "per_person", "amount": 50, "currency": "EUR", "vat": "incl", "minimum_spend": 16000});
    assert!(is_fail(&budget_of(price, true, &Requirements::default())));
}

#[test]
fn half_day_prices_need_confirmation_of_duration_and_terms() {
    let req = Requirements::default();
    let half_day = json!("€4.200 per dagdeel ex. BTW");
    let check = budget_of(half_day, true, &req);
    assert!(is_unknown(&check));
    assert!(text(&check).contains("duration") && text(&check).contains("booking terms"));
    // A single half-day unit above the budget is a confirmed failure.
    assert!(is_fail(&budget_of(
        json!("€15.500 per dagdeel incl. BTW"),
        true,
        &req
    )));
}

// ---- budget (--catering-separate) ---------------------------------------------------------------------

#[test]
fn catering_separate_assesses_venue_only_and_says_so() {
    let req = venue_only();
    let venue = venue_of(with(
        json!({"price": per_day(9000.0, "incl"), "catering_included": false}),
    ));
    let evaluation = evaluate(&venue, &req);
    let budget = evaluation.check(CheckId::Budget);
    assert!(is_pass(budget));
    assert!(text(budget).contains("venue-only"));
    assert!(text(budget).contains("all-in budget is not assessed"));
    assert_eq!(evaluation.scope, BudgetScope::VenueOnly);
    assert!(evaluation.warnings.iter().any(|w| w.contains("venue-only")));
    assert_eq!(evaluation.outcome, Outcome::Eligible);
}

#[test]
fn catering_separate_never_claims_all_in_compliance() {
    let req = venue_only();
    for catering in [true, false] {
        let check = budget_of(per_day(9000.0, "incl"), catering, &req);
        assert!(is_pass(&check));
        assert!(!text(&check).contains("within the provisional €15,000 all-in budget"));
        assert!(text(&check).contains("venue-only assessment"));
    }
}

#[test]
fn catering_separate_keeps_the_catering_warnings() {
    let raw = with(json!({
        "price": per_day(9000.0, "incl"),
        "catering_included": false,
        "notes": "Catering mandatory via in-house caterer (~€35 pp)."
    }));
    let venue = venue_of(raw);
    let evaluation = evaluate(&venue, &venue_only());
    assert!(is_pass(evaluation.check(CheckId::Budget)));
    assert!(evaluation
        .warnings
        .iter()
        .any(|w| w.contains("mandatory catering")));
}

#[test]
fn catering_separate_still_fails_venue_costs_over_budget_and_still_needs_prices() {
    let req = venue_only();
    assert!(is_fail(&budget_of(per_day(15001.0, "incl"), false, &req)));
    assert!(is_unknown(&budget_of(json!(null), false, &req)));
    assert!(
        is_unknown(&budget_of(per_day(12400.0, "excl"), false, &req)),
        "VAT-dependent"
    );
    let usd = json!({"type": "per_day", "amount": 1000, "currency": "USD", "vat": "excl"});
    assert!(is_unknown(&budget_of(usd, false, &req)));
}

// ---- stale information ------------------------------------------------------------------------------------

#[test]
fn stale_price_makes_the_budget_unconfirmed_but_not_other_checks() {
    let raw = with(json!({"notes": "Rate from 2025 partner sheet."}));
    let venue = venue_of(raw);
    let evaluation = evaluate(&venue, &Requirements::default());
    let budget = evaluation.check(CheckId::Budget);
    assert!(is_unknown(budget));
    assert!(text(budget).contains("stale price") && text(budget).contains("2025"));
    assert!(
        text(budget).contains("Rate from 2025 partner sheet."),
        "original text kept"
    );
    for id in [
        CheckId::Capacity,
        CheckId::Breakouts,
        CheckId::Accessibility,
        CheckId::Wifi,
        CheckId::Availability,
        CheckId::Connectivity,
    ] {
        assert!(is_pass(evaluation.check(id)), "{id:?} must be unaffected");
    }
    assert_eq!(evaluation.outcome, Outcome::NeedsConfirmation);
    assert!(evaluation
        .warnings
        .iter()
        .any(|w| w.contains("stale information")));
}

#[test]
fn stale_listing_affects_price_and_availability_only() {
    let venue = venue_of(with(json!({"notes": "Park pavilion. Last updated 2023."})));
    let evaluation = evaluate(&venue, &Requirements::default());
    assert!(is_unknown(evaluation.check(CheckId::Budget)));
    assert!(is_unknown(evaluation.check(CheckId::Availability)));
    assert!(text(evaluation.check(CheckId::Availability)).contains("stale availability"));
    for id in [
        CheckId::Capacity,
        CheckId::Breakouts,
        CheckId::Accessibility,
        CheckId::Wifi,
        CheckId::Connectivity,
    ] {
        assert!(is_pass(evaluation.check(id)), "{id:?}");
    }
    assert_eq!(evaluation.outcome, Outcome::NeedsConfirmation);
}

#[test]
fn stale_data_turns_a_would_be_failure_into_a_question() {
    // Over budget and fully booked according to a 2023 listing: not a confirmed failure.
    let raw = with(json!({
        "notes": "Last updated 2023.",
        "price": per_day(20000.0, "incl"),
        "availability": "fully booked Q1 2027"
    }));
    let (outcome, results) = run(raw);
    assert_eq!(outcome, Outcome::NeedsConfirmation);
    assert!(results.iter().all(|r| !is_fail(&r.check)));
}

#[test]
fn stale_data_does_not_hide_an_independent_confirmed_failure() {
    let raw = with(json!({"notes": "Last updated 2023.", "capacity": 50}));
    let (outcome, _) = run(raw);
    assert_eq!(outcome, Outcome::Rejected);
}

#[test]
fn current_year_notes_are_not_stale() {
    let (outcome, _) = run(with(json!({"notes": "Rate from 2026 partner sheet."})));
    assert_eq!(outcome, Outcome::Eligible);
}

// ---- warnings and duplicates ---------------------------------------------------------------------------------

#[test]
fn duplicate_context_reports_the_other_records_problems_without_borrowing_them() {
    let dataset = parse_dataset(
        &json!({"exported_at": "2026-10-28T09:14:00Z", "venues": [
            {"id": "a", "name": "Spoorhuis Utrecht", "city": "Utrecht", "nearest_station": "Utrecht Centraal",
             "walk_minutes": 3, "wifi": "complaints reported", "daylight": "no windows in plenary"},
            {"id": "b", "name": "Het Spoorhuis (Utrecht CS)", "city": "Utrecht", "nearest_station": "Utrecht Centraal",
             "walk_minutes": 2, "wifi": null, "daylight": null}
        ]})
        .to_string(),
    )
    .unwrap();
    let evaluations = evaluate_all(&dataset.venues, &Requirements::default());
    let (a, b) = (&evaluations[0], &evaluations[1]);

    assert!(b
        .warnings
        .iter()
        .any(|w| w.contains("possible duplicate of a")));
    assert!(b
        .warnings
        .iter()
        .any(|w| w.contains("a reports poor Wi-Fi") && w.contains("nothing is inferred")));
    assert!(b.warnings.iter().any(|w| w.contains("a reports daylight")));
    // b keeps its own unknown values: it needs confirmation, it is not rejected for a's wifi.
    assert!(is_unknown(b.check(CheckId::Wifi)));
    assert_ne!(b.outcome, Outcome::Rejected);
    // a is rejected on its own evidence.
    assert!(is_fail(a.check(CheckId::Wifi)));
    assert!(a
        .warnings
        .iter()
        .any(|w| w.contains("possible duplicate of b")));
}

// ---- the real dataset ------------------------------------------------------------------------------------------

fn ids_with(evaluations: &[Evaluation], outcome: Outcome) -> Vec<String> {
    evaluations
        .iter()
        .filter(|e| e.outcome == outcome)
        .map(|e| e.venue.id.clone())
        .collect()
}

#[test]
fn all_thirty_real_venues_get_exactly_one_outcome() {
    let dataset = parse_dataset(REAL_DATA).unwrap();
    let evaluations = evaluate_all(&dataset.venues, &Requirements::default());
    assert_eq!(evaluations.len(), 30);
    let eligible = ids_with(&evaluations, Outcome::Eligible);
    let review = ids_with(&evaluations, Outcome::NeedsConfirmation);
    let rejected = ids_with(&evaluations, Outcome::Rejected);
    assert_eq!(eligible.len() + review.len() + rejected.len(), 30);
}

#[test]
fn real_dataset_outcomes_match_the_hand_derived_table() {
    let dataset = parse_dataset(REAL_DATA).unwrap();
    let evaluations = evaluate_all(&dataset.venues, &Requirements::default());

    assert_eq!(
        ids_with(&evaluations, Outcome::Eligible),
        ["v006", "v009", "v012", "v014", "v021"]
    );
    assert_eq!(
        ids_with(&evaluations, Outcome::NeedsConfirmation),
        [
            "v001", "v005", "v007", "v011", "v013", "v015", "v020", "v023", "v024", "v026", "v027",
            "v029", "v030"
        ]
    );
    assert_eq!(
        ids_with(&evaluations, Outcome::Rejected),
        [
            "v002", "v003", "v004", "v008", "v010", "v016", "v017", "v018", "v019", "v022", "v025",
            "v028"
        ]
    );
}

#[test]
fn every_eligible_real_venue_has_all_checks_passing() {
    let dataset = parse_dataset(REAL_DATA).unwrap();
    for e in evaluate_all(&dataset.venues, &Requirements::default()) {
        let all_pass = e.results.iter().all(|r| is_pass(&r.check));
        assert_eq!(e.outcome == Outcome::Eligible, all_pass, "{}", e.venue.id);
        assert_eq!(e.results.len(), 7, "{}", e.venue.id);
    }
}

fn evaluation_of<'a>(evaluations: &'a [Evaluation<'a>], id: &str) -> &'a Evaluation<'a> {
    evaluations.iter().find(|e| e.venue.id == id).unwrap()
}

#[test]
fn real_dataset_reasons_for_the_notable_venues() {
    let dataset = parse_dataset(REAL_DATA).unwrap();
    let all = evaluate_all(&dataset.venues, &Requirements::default());
    let failed = |id: &str| -> Vec<CheckId> {
        evaluation_of(&all, id)
            .failures()
            .iter()
            .map(|(c, _)| *c)
            .collect()
    };
    let open = |id: &str| -> Vec<CheckId> {
        evaluation_of(&all, id)
            .unknowns()
            .iter()
            .map(|(c, _)| *c)
            .collect()
    };

    // v002: breakouts reachable by stairs only; capacity and breakout count also unclear.
    assert_eq!(failed("v002"), [CheckId::Accessibility]);
    assert_eq!(
        open("v002"),
        [CheckId::Capacity, CheckId::Breakouts, CheckId::Wifi]
    );
    // v004: last year's venue, Wi-Fi complaints.
    assert_eq!(failed("v004"), [CheckId::Wifi]);
    // v017: standing 130 does not make up for seated 90.
    assert_eq!(failed("v017"), [CheckId::Capacity]);
    assert!(evaluation_of(&all, "v017").failures()[0]
        .1
        .contains("standing capacity 130 is not counted"));
    // v016: too few breakouts and over budget, both confirmed.
    assert_eq!(failed("v016"), [CheckId::Breakouts, CheckId::Budget]);
    // v018: fully booked.
    assert_eq!(failed("v018"), [CheckId::Availability]);
    // v010: too small, and its stale 2025 price is a question rather than a failure.
    assert_eq!(failed("v010"), [CheckId::Capacity]);
    assert!(open("v010").contains(&CheckId::Budget));
    // v027: broken capacity export needs confirmation, not rejection.
    assert!(failed("v027").is_empty());
    assert_eq!(open("v027"), [CheckId::Capacity]);
    // v029: USD price is not comparable.
    assert_eq!(open("v029"), [CheckId::Budget]);
    // v020: accessibility unknown, never confirmed.
    assert!(open("v020").contains(&CheckId::Accessibility));
    // v030: otherwise fine, but its 2023 listing makes price and availability stale.
    assert_eq!(open("v030"), [CheckId::Availability, CheckId::Budget]);
    // v011 / v015: no walking or transport information.
    assert!(open("v011").contains(&CheckId::Connectivity));
    assert_eq!(open("v015"), [CheckId::Connectivity]);
    // v014 (Eindhoven) and v013 (Amsterdam) are not rejected for their location.
    assert_eq!(evaluation_of(&all, "v014").outcome, Outcome::Eligible);
    assert!(failed("v013").is_empty());
}

#[test]
fn real_dataset_v005_is_not_rejected_for_v004s_problems_but_is_pointed_at_them() {
    let dataset = parse_dataset(REAL_DATA).unwrap();
    let all = evaluate_all(&dataset.venues, &Requirements::default());
    let v005 = evaluation_of(&all, "v005");
    assert_eq!(v005.outcome, Outcome::NeedsConfirmation);
    assert!(v005.failures().is_empty());
    assert!(is_unknown(v005.check(CheckId::Wifi)));
    assert!(v005
        .warnings
        .iter()
        .any(|w| w.contains("v004 reports poor Wi-Fi")));
    assert!(v005
        .warnings
        .iter()
        .any(|w| w.contains("v004 reports daylight")));
}

#[test]
fn real_dataset_duplicates_and_mandatory_catering_are_flagged() {
    let dataset = parse_dataset(REAL_DATA).unwrap();
    let all = evaluate_all(&dataset.venues, &Requirements::default());
    for (id, other) in [
        ("v004", "v005"),
        ("v005", "v004"),
        ("v009", "v010"),
        ("v010", "v009"),
        ("v023", "v024"),
        ("v024", "v023"),
    ] {
        let needle = format!("possible duplicate of {other}");
        assert!(
            evaluation_of(&all, id)
                .warnings
                .iter()
                .any(|w| w.contains(&needle)),
            "{id}"
        );
    }
    assert!(evaluation_of(&all, "v018")
        .warnings
        .iter()
        .any(|w| w.contains("mandatory catering")));
}

#[test]
fn real_dataset_with_catering_separate() {
    let dataset = parse_dataset(REAL_DATA).unwrap();
    let all = evaluate_all(&dataset.venues, &venue_only());
    assert_eq!(
        ids_with(&all, Outcome::Eligible),
        ["v001", "v006", "v009", "v012", "v014", "v021", "v023", "v026"]
    );
    for e in &all {
        assert_eq!(e.scope, BudgetScope::VenueOnly);
        if e.outcome == Outcome::Eligible {
            assert!(
                text(e.check(CheckId::Budget)).contains("venue-only"),
                "{}",
                e.venue.id
            );
        }
    }
    // v013: 14,500 excl VAT is under budget as quoted but not with the VAT ceiling.
    let v013 = evaluation_of(&all, "v013");
    assert_eq!(v013.outcome, Outcome::NeedsConfirmation);
    assert!(text(v013.check(CheckId::Budget)).contains("VAT"));
    // v018 is still rejected for being fully booked, and its mandatory catering is still flagged.
    let v018 = evaluation_of(&all, "v018");
    assert_eq!(v018.outcome, Outcome::Rejected);
    assert!(v018
        .warnings
        .iter()
        .any(|w| w.contains("mandatory catering")));
}

#[test]
fn real_dataset_with_a_smaller_headcount_admits_smaller_venues() {
    let dataset = parse_dataset(REAL_DATA).unwrap();
    let req = Requirements {
        headcount: 80,
        ..Requirements::default()
    };
    let at_80 = evaluate_all(&dataset.venues, &req);
    let at_120 = evaluate_all(&dataset.venues, &Requirements::default());
    // v019 seats 85: rejected for 120 guests, eligible for 80.
    assert_eq!(evaluation_of(&at_120, "v019").outcome, Outcome::Rejected);
    assert_eq!(evaluation_of(&at_80, "v019").outcome, Outcome::Eligible);
}

#[test]
fn evaluation_is_independent_of_input_order() {
    let dataset = parse_dataset(REAL_DATA).unwrap();
    let forward = evaluate_all(&dataset.venues, &Requirements::default());
    let mut reversed_venues = dataset.venues.clone();
    reversed_venues.reverse();
    let backward = evaluate_all(&reversed_venues, &Requirements::default());
    for e in &forward {
        let same = evaluation_of(&backward, &e.venue.id);
        assert_eq!(e.outcome, same.outcome, "{}", e.venue.id);
        assert_eq!(e.results, same.results, "{}", e.venue.id);
    }
}

// ======================================================================================
// Phase 6 remediation: outcome-level regression tests for the confirmed review defects
// ======================================================================================

fn outcome_of(changes: Value) -> Outcome {
    run(with(changes)).0
}

fn outcome_at(changes: Value, req: &Requirements) -> Outcome {
    run_with(with(changes), req).0
}

fn headcount(n: u32) -> Requirements {
    Requirements {
        headcount: n,
        ..Requirements::default()
    }
}

#[test]
fn ambiguous_availability_never_makes_a_venue_eligible_or_rejected() {
    // D-01 (negation) and D-03 (booking status of another month).
    for text in [
        "No Tuesday or Thursday available in March",
        "Tuesdays and Thursdays are not available in March",
        "Fully booked in February; March open Tue/Thu",
    ] {
        let (outcome, results) = run(with(json!({"availability": text})));
        assert_eq!(outcome, Outcome::NeedsConfirmation, "{text}");
        let check = &results
            .iter()
            .find(|r| r.id == CheckId::Availability)
            .unwrap()
            .check;
        assert!(is_unknown(check), "{text}");
        assert!(
            text_of_check(check).contains(text),
            "the explanation quotes the listing"
        );
    }
}

fn text_of_check(check: &Check) -> &str {
    text(check)
}

#[test]
fn a_stray_number_in_the_availability_text_does_not_reject_or_flip_the_weekday() {
    // D-02: these used to be Rejected, or silently "Tuesday only".
    for text in [
        "Tue/Thu in March, 3 slots left",
        "Tue/Thu in March, 10 days notice",
        "Thursdays in March (1 per month)",
    ] {
        assert_eq!(
            outcome_of(json!({"availability": text})),
            Outcome::Eligible,
            "{text}"
        );
    }
    let check = check_of(
        with(json!({"availability": "Thursdays in March, max 2 events per day"})),
        CheckId::Availability,
    );
    assert!(is_pass(&check));
    assert!(text(&check).contains("Thursday only"), "{}", text(&check));
    assert!(text(&check).contains("caveat in listing"));
}

#[test]
fn wifi_that_is_described_as_a_problem_is_rejected_and_no_complaints_is_not() {
    // D-04.
    for bad in [
        "fiber but unstable",
        "fiber, not reliable",
        "fiber 1 Gbps, slow",
    ] {
        assert_eq!(outcome_of(json!({"wifi": bad})), Outcome::Rejected, "{bad}");
    }
    for fine in [
        "fiber, no complaints",
        "fiber, not bad",
        "fiber without issues",
    ] {
        assert_eq!(
            outcome_of(json!({"wifi": fine})),
            Outcome::Eligible,
            "{fine}"
        );
    }
    for unclear in [
        "fiber (complaints resolved in 2026)",
        "fiber, wifi was terrible last year",
    ] {
        assert_eq!(
            outcome_of(json!({"wifi": unclear})),
            Outcome::NeedsConfirmation,
            "{unclear}"
        );
    }
}

#[test]
fn a_price_range_or_from_price_never_passes_the_budget() {
    // D-05, in both budget scopes.
    for price in [
        json!({"type": "per_person", "amount": "59-65", "currency": "EUR", "vat": "incl"}),
        json!({"type": "per_person", "amount": "from 59", "currency": "EUR", "vat": "incl"}),
        json!("€59-65 per person incl. BTW"),
    ] {
        for req in [Requirements::default(), venue_only()] {
            let (outcome, results) = run_with(with(json!({"price": price.clone()})), &req);
            assert_eq!(outcome, Outcome::NeedsConfirmation, "{price}");
            let budget = &results
                .iter()
                .find(|r| r.id == CheckId::Budget)
                .unwrap()
                .check;
            assert!(is_unknown(budget), "{price}");
            assert!(
                text(budget).contains("no exact amount is known"),
                "{}",
                text(budget)
            );
        }
    }
}

#[test]
fn a_distance_or_unsupported_unit_is_unknown_connectivity_not_a_perfect_walk() {
    // D-06.
    for walk in ["2 km", "1.5 km", "5 min by bike", "10-15 min"] {
        let (outcome, results) = run(with(json!({"walk_minutes": walk})));
        assert_eq!(outcome, Outcome::NeedsConfirmation, "{walk}");
        let check = &results
            .iter()
            .find(|r| r.id == CheckId::Connectivity)
            .unwrap()
            .check;
        assert!(is_unknown(check), "{walk}");
    }
}

#[test]
fn an_explicit_seated_range_is_judged_against_the_headcount() {
    // D-07: "80-120 seated".
    let seated = json!({"capacity": "80-120 seated"});
    assert_eq!(
        outcome_at(seated.clone(), &headcount(80)),
        Outcome::Eligible,
        "80 guests fit for sure"
    );
    assert_eq!(
        outcome_at(seated.clone(), &headcount(100)),
        Outcome::NeedsConfirmation
    );
    assert_eq!(
        outcome_at(seated.clone(), &headcount(120)),
        Outcome::NeedsConfirmation,
        "the maximum is not established"
    );
    assert_eq!(
        outcome_at(seated, &headcount(130)),
        Outcome::Rejected,
        "even the maximum is too small"
    );

    let check = check_of(
        with(json!({"capacity": "80-120 seated"})),
        CheckId::Capacity,
    );
    assert!(is_unknown(&check));
    assert!(text(&check).contains("80-120") && text(&check).contains("straddles"));
}

#[test]
fn standing_ranges_and_mixed_text_never_satisfy_the_seated_requirement() {
    for capacity in [
        "100-300 standing",
        "seated 90 - 130 standing",
        "400 standing",
    ] {
        let check = check_of(with(json!({"capacity": capacity})), CheckId::Capacity);
        assert!(is_unknown(&check), "{capacity}: {check:?}");
    }
}

#[test]
fn integer_valued_floats_and_euro_spellings_do_not_cost_a_venue_its_standing() {
    // D-13 and D-14.
    let raw = r#"{"venues":[{"id":"f1","name":"Float Hall","city":"Utrecht","nearest_station":"Utrecht Centraal",
        "walk_minutes":5.0,"capacity":130.0,"breakout_rooms":4.0,
        "price":{"type":"per_person","amount":60,"currency":"€","vat":"incl"},"catering_included":true,
        "wheelchair_accessible":true,"daylight":"yes","wifi":"fiber, dedicated event network",
        "availability":"Tue and Thu available in March 2027","notes":""}]}"#;
    let dataset = parse_dataset(raw).unwrap();
    let evaluations = evaluate_all(&dataset.venues, &Requirements::default());
    assert_eq!(evaluations[0].outcome, Outcome::Eligible);
    for currency in ["euro", "EURO", "Euros"] {
        assert_eq!(
            outcome_of(
                json!({"price": {"type": "per_person", "amount": 60, "currency": currency, "vat": "incl"}})
            ),
            Outcome::Eligible,
            "{currency}"
        );
    }
    // Foreign currencies are still never compared with euros.
    assert_eq!(
        outcome_of(
            json!({"price": {"type": "per_person", "amount": 60, "currency": "USD", "vat": "incl"}})
        ),
        Outcome::NeedsConfirmation
    );
    // A fractional count stays unreadable.
    assert_eq!(
        outcome_of(json!({"capacity": 130.5})),
        Outcome::NeedsConfirmation
    );
}

#[test]
fn stale_price_phrases_send_the_venue_to_needs_confirmation_but_unrelated_years_do_not() {
    // D-09.
    for notes in [
        "Prices valid until 2024.",
        "Price list 2023",
        "Rate from 2025 partner sheet.",
    ] {
        let (outcome, results) = run(with(json!({"notes": notes})));
        assert_eq!(outcome, Outcome::NeedsConfirmation, "{notes}");
        let budget = &results
            .iter()
            .find(|r| r.id == CheckId::Budget)
            .unwrap()
            .check;
        assert!(text(budget).contains("stale price"), "{notes}");
        assert!(text(budget).contains(notes), "the original text is kept");
        for other in results.iter().filter(|r| r.id != CheckId::Budget) {
            assert!(
                is_pass(&other.check),
                "{notes}: {:?} must be unaffected",
                other.id
            );
        }
    }
    for notes in [
        "Renovated in 2019.",
        "Previous booking: March 2026.",
        "Prices include lunch since 2020.",
    ] {
        assert_eq!(
            outcome_of(json!({"notes": notes})),
            Outcome::Eligible,
            "{notes}"
        );
    }
}

#[test]
fn headcount_and_catering_mode_still_combine_with_the_new_readings() {
    // A seated range, a stale price and --catering-separate together.
    let changes = json!({"capacity": "80-120 seated", "notes": "Price list 2023"});
    assert_eq!(
        outcome_at(changes.clone(), &headcount(80)),
        Outcome::NeedsConfirmation,
        "stale price"
    );
    let req = Requirements {
        headcount: 80,
        budget_scope: BudgetScope::VenueOnly,
        ..Requirements::default()
    };
    let (outcome, results) = run_with(with(changes), &req);
    assert_eq!(outcome, Outcome::NeedsConfirmation);
    let capacity = &results
        .iter()
        .find(|r| r.id == CheckId::Capacity)
        .unwrap()
        .check;
    assert!(
        is_pass(capacity),
        "capacity is judged on its own, not on the stale price"
    );
}

// ---- D-19: budget boundary precision ------------------------------------------------------

#[test]
fn budget_messages_do_not_blur_a_cost_just_over_or_under_the_budget() {
    let req = Requirements::default();
    let over = budget_of(per_day(15000.4, "incl"), true, &req);
    assert!(is_fail(&over));
    assert!(
        text(&over).contains("at least €15,000.40 (as quoted)"),
        "{}",
        text(&over)
    );
    assert!(text(&over).contains("provisional €15,000 budget"));

    let under = budget_of(per_day(14999.6, "incl"), true, &req);
    assert!(is_pass(&under));
    assert!(
        text(&under).contains("up to €14,999.60"),
        "{}",
        text(&under)
    );

    let exact = budget_of(per_day(15000.0, "incl"), true, &req);
    assert!(is_pass(&exact));
    assert!(text(&exact).contains("up to €15,000 "), "{}", text(&exact));
    assert!(!text(&exact).contains("15,000.00"));

    // Far from the budget the whole-euro figure is kept.
    assert!(text(&budget_of(per_day(9000.0, "incl"), true, &req)).contains("up to €9,000 "));
}
