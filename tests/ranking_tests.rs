use std::cmp::Ordering;

use serde_json::{json, Value};
use venue_shortlist::filter::*;
use venue_shortlist::models::*;
use venue_shortlist::normalize::{classify_wifi, normalize_venue, parse_dataset};
use venue_shortlist::ranking::*;

const REAL_DATA: &str = include_str!("../data/venues.json");

// ---- helpers ---------------------------------------------------------------------

/// A venue that passes every check; scores 94 under the default requirements.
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

fn dataset_of(raws: Vec<Value>) -> Dataset {
    parse_dataset(&json!({"exported_at": "2026-10-28T09:14:00Z", "venues": raws}).to_string())
        .unwrap()
}

fn scored(raw: Value, req: &Requirements) -> Scored {
    let venue = venue_of(raw);
    let evaluation = evaluate(&venue, req);
    score(&evaluation, req).expect("fixture must not be rejected")
}

fn total(raw: Value) -> i32 {
    scored(raw, &Requirements::default()).total
}

fn factor(raw: Value, id: FactorId) -> Factor {
    factor_in(&scored(raw, &Requirements::default()), id)
}

fn factor_in(scored: &Scored, id: FactorId) -> Factor {
    scored.factors.iter().find(|f| f.id == id).unwrap().clone()
}

fn venue_only() -> Requirements {
    Requirements {
        budget_scope: BudgetScope::VenueOnly,
        ..Requirements::default()
    }
}

fn per_day(amount: f64, vat: &str) -> Value {
    json!({"type": "per_day", "amount": amount, "currency": "EUR", "vat": vat})
}

/// (id, total) of a ranked list.
fn summary(list: &[Ranked]) -> Vec<(String, i32)> {
    list.iter().map(|r| (r.id().to_string(), r.total)).collect()
}

fn pairs(items: &[(&str, i32)]) -> Vec<(String, i32)> {
    items.iter().map(|(id, t)| (id.to_string(), *t)).collect()
}

// ---- the 100-point model --------------------------------------------------------------

#[test]
fn factor_maximums_add_up_to_100() {
    assert_eq!(FactorId::ALL.iter().map(|f| f.max()).sum::<i32>(), 100);
    let s = scored(base(), &Requirements::default());
    let ids: Vec<FactorId> = s.factors.iter().map(|f| f.id).collect();
    assert_eq!(ids, FactorId::ALL);
    assert_eq!(s.total, s.factors.iter().map(|f| f.points).sum::<i32>());
}

#[test]
fn a_perfect_venue_scores_exactly_100() {
    let perfect = with(json!({
        "walk_minutes": 3,
        "price": per_day(1.0, "incl"),
        "availability": "Thursdays in March",
    }));
    let venue = venue_of(perfect);
    let evaluation = evaluate(&venue, &Requirements::default());
    assert_eq!(evaluation.outcome, Outcome::Eligible);
    let s = score(&evaluation, &Requirements::default()).unwrap();
    assert_eq!(s.total, 100);
    assert!(s.factors.iter().all(|f| f.points == f.max));
}

#[test]
fn a_venue_with_nothing_known_scores_zero_and_unknowns_never_earn_credit() {
    let nothing = json!({"id": "z", "name": "Mystery", "city": "Utrecht"});
    let venue = venue_of(nothing);
    let evaluation = evaluate(&venue, &Requirements::default());
    assert_eq!(evaluation.outcome, Outcome::NeedsConfirmation);
    let s = score(&evaluation, &Requirements::default()).unwrap();
    assert_eq!(s.total, 0);
    assert!(s.factors.iter().all(|f| f.basis == Basis::Unknown));
}

#[test]
fn known_dark_venue_scores_below_a_venue_with_unknown_daylight() {
    let dark = json!({"id": "z", "name": "Mystery", "city": "Utrecht", "daylight": "no"});
    let evaluation_venue = venue_of(dark);
    let s = score(
        &evaluate(&evaluation_venue, &Requirements::default()),
        &Requirements::default(),
    )
    .unwrap();
    assert_eq!(
        s.total, -10,
        "the penalty is real, so scores can go below zero"
    );
}

#[test]
fn unknown_information_never_earns_full_points() {
    // Every factor that is Unknown stays below its maximum, in either scope, on the real data.
    let dataset = parse_dataset(REAL_DATA).unwrap();
    for req in [Requirements::default(), venue_only()] {
        let ranking = rank(evaluate_all(&dataset.venues, &req), &req);
        for r in ranking.eligible.iter().chain(&ranking.needs_confirmation) {
            for f in &r.factors {
                if f.basis == Basis::Unknown {
                    assert!(f.points < f.max, "{} {:?}", r.id(), f.id);
                }
            }
        }
    }
}

// ---- connectivity (25) ---------------------------------------------------------------------

fn connectivity(station: &str, city: &str, walk: Value) -> Factor {
    factor(
        with(json!({"nearest_station": station, "city": city, "walk_minutes": walk})),
        FactorId::Connectivity,
    )
}

#[test]
fn utrecht_centraal_scores_by_walking_time_without_a_limit() {
    for (walk, points) in [
        (1, 25),
        (5, 25),
        (6, 22),
        (10, 22),
        (15, 19),
        (20, 16),
        (21, 13),
        (90, 13),
    ] {
        let f = connectivity("Utrecht Centraal", "Utrecht", json!(walk));
        assert_eq!(f.points, points, "{walk} min");
        assert_eq!(f.basis, Basis::Established);
    }
}

#[test]
fn shorter_walks_never_score_lower() {
    let mut previous = i32::MAX;
    for walk in 0..=60 {
        let points = connectivity("Utrecht Centraal", "Utrecht", json!(walk)).points;
        assert!(points <= previous, "{walk}");
        previous = points;
    }
}

#[test]
fn station_tiers_are_ordered() {
    let cs = connectivity("Utrecht Centraal", "Utrecht", json!(5)).points;
    let other_utrecht = connectivity("Utrecht Zuilen", "Utrecht", json!(5)).points;
    let other_city = connectivity("Amersfoort Centraal", "Amersfoort", json!(5)).points;
    let far = connectivity("Eindhoven Strijp-S", "Eindhoven", json!(5)).points;
    assert_eq!((cs, other_utrecht, other_city, far), (25, 19, 12, 5));
}

#[test]
fn unknown_transport_is_scored_as_the_worst_case_and_flagged() {
    let f = connectivity("Utrecht Centraal", "Utrecht", json!(null));
    assert_eq!((f.points, f.basis), (13, Basis::Unknown));
    assert!(f.detail.contains("not stated"));
    let none = factor(
        with(json!({"nearest_station": null})),
        FactorId::Connectivity,
    );
    assert_eq!((none.points, none.basis), (0, Basis::Unknown));
}

// ---- budget and price confidence (20) ---------------------------------------------------------

fn budget(price: Value, catering: bool, req: &Requirements) -> Factor {
    factor_in(
        &scored(
            with(json!({"price": price, "catering_included": catering})),
            req,
        ),
        FactorId::Budget,
    )
}

#[test]
fn established_all_in_price_scores_headroom_plus_full_confidence() {
    let req = Requirements::default();
    // 7,200 of 15,000: position 6/12, confidence 8/8.
    let f = budget(per_day(7200.0, "incl"), true, &req);
    assert_eq!((f.points, f.basis), (14, Basis::Established));
    assert!(f.detail.contains("position 6/12") && f.detail.contains("confidence 8/8"));
    // Cheaper scores higher, dearer lower.
    assert_eq!(budget(per_day(3000.0, "incl"), true, &req).points, 18);
    assert_eq!(budget(per_day(14500.0, "incl"), true, &req).points, 8);
}

#[test]
fn per_person_and_per_day_prices_are_compared_on_normalised_totals() {
    let req = Requirements::default();
    let per_person = json!({"type": "per_person", "amount": 60, "currency": "EUR", "vat": "incl"});
    assert_eq!(
        budget(per_person, true, &req).points,
        budget(per_day(7200.0, "incl"), true, &req).points
    );
}

#[test]
fn vat_exclusive_prices_are_scored_at_the_vat_ceiling() {
    let req = Requirements::default();
    let incl = budget(per_day(7200.0, "incl"), true, &req).points;
    let excl = budget(per_day(7200.0, "excl"), true, &req).points;
    assert!(excl < incl, "{excl} vs {incl}");
}

#[test]
fn catering_not_in_the_price_caps_position_and_lowers_confidence() {
    let req = Requirements::default();
    let f = budget(per_day(3000.0, "incl"), false, &req);
    // Position capped at 6 (not 10), confidence 3: the total is not established.
    assert_eq!((f.points, f.basis), (9, Basis::Unknown));
    assert!(f.detail.contains("not established"));
    assert!(f.points < budget(per_day(3000.0, "incl"), true, &req).points);
}

#[test]
fn venue_only_scope_scores_lower_confidence_and_says_so() {
    let f = budget(per_day(7200.0, "incl"), false, &venue_only());
    assert_eq!(f.points, 11);
    assert_eq!(f.basis, Basis::Established);
    assert!(f.detail.contains("venue-only"));
}

#[test]
fn missing_price_is_not_free() {
    let req = Requirements::default();
    for price in [json!(null), json!("on request")] {
        let f = budget(price, true, &req);
        assert_eq!((f.points, f.basis), (0, Basis::Unknown));
        assert!(f.detail.contains("never free"));
    }
    // An unknown price scores below even a very expensive known one.
    assert!(
        budget(json!(null), true, &req).points
            < budget(per_day(14500.0, "incl"), true, &req).points
    );
}

#[test]
fn usd_prices_stay_unknown_whatever_the_amount() {
    let req = Requirements::default();
    for amount in [1.0, 110.0, 99999.0] {
        let usd = json!({"type": "per_person", "amount": amount, "currency": "USD", "vat": "excl"});
        let f = budget(usd, true, &req);
        assert_eq!((f.points, f.basis), (0, Basis::Unknown));
        assert!(f.detail.contains("USD"));
    }
}

#[test]
fn half_day_price_is_not_multiplied_or_compared() {
    let f = budget(
        json!("€4.200 per dagdeel ex. BTW"),
        true,
        &Requirements::default(),
    );
    assert_eq!((f.points, f.basis), (1, Basis::Unknown));
    assert!(f.detail.contains("€4,200") && f.detail.contains("booking terms"));
}

#[test]
fn stale_price_earns_little_confidence() {
    let f = factor(
        with(json!({"notes": "Rate from 2025 partner sheet."})),
        FactorId::Budget,
    );
    // Position capped at 6, confidence 1.
    assert_eq!((f.points, f.basis), (7, Basis::Unknown));
    assert!(f.detail.contains("stale"));
}

// ---- wifi (20) --------------------------------------------------------------------------------

fn wifi_points(text: &str) -> (i32, Basis) {
    let f = wifi_factor(&classify_wifi(&json!(text)));
    (f.points, f.basis)
}

#[test]
fn wifi_points_follow_evidence_and_confidence() {
    assert_eq!(
        wifi_points("fiber, 1 Gbps, dedicated event network"),
        (20, Basis::Established)
    );
    assert_eq!(wifi_points("fiber"), (15, Basis::Established));
    assert_eq!(wifi_points("fiber 500 Mbps"), (15, Basis::Established));
    assert_eq!(
        wifi_points("good"),
        (6, Basis::Unknown),
        "low confidence is unconfirmed"
    );
    assert_eq!(wifi_points("guest wifi"), (0, Basis::Unknown));
    assert_eq!(wifi_points("1 Gbps"), (0, Basis::Unknown), "speed alone");
}

#[test]
fn poor_wifi_takes_a_substantial_penalty_whatever_the_bandwidth() {
    assert_eq!(wifi_points("weak").0, -20);
    assert_eq!(wifi_points("complaints reported").0, -20);
    assert_eq!(
        wifi_points("fiber 1 Gbps, dedicated, complaints reported").0,
        -20
    );
}

#[test]
fn low_confidence_wifi_scores_less_and_the_venue_needs_confirmation() {
    let venue = venue_of(with(json!({"wifi": "good"})));
    let evaluation = evaluate(&venue, &Requirements::default());
    assert_eq!(evaluation.outcome, Outcome::NeedsConfirmation);
    let s = score(&evaluation, &Requirements::default()).unwrap();
    assert_eq!(
        s.total,
        total(base()) - 14,
        "dedicated network 20 -> general rating 6"
    );
}

// ---- daylight (10) --------------------------------------------------------------------------------

#[test]
fn daylight_is_a_preference_with_a_penalty_for_known_dark_venues() {
    for (text, points, basis) in [
        (json!("yes, skylights"), 10, Basis::Established),
        (json!("partial"), 5, Basis::Established),
        (json!(null), 0, Basis::Unknown),
        (json!("no windows in plenary"), -10, Basis::Established),
    ] {
        let f = factor(with(json!({"daylight": text})), FactorId::Daylight);
        assert_eq!((f.points, f.basis), (points, basis), "{text}");
    }
}

#[test]
fn a_dark_venue_stays_eligible_but_ranks_below_a_bright_twin() {
    let dataset = dataset_of(vec![
        with(json!({"id": "dark", "daylight": "no"})),
        with(json!({"id": "bright", "name": "Bright Hall", "nearest_station": "Utrecht CS"})),
    ]);
    let req = Requirements::default();
    let ranking = rank(evaluate_all(&dataset.venues, &req), &req);
    let ids: Vec<&str> = ranking.eligible.iter().map(|r| r.id()).collect();
    assert_eq!(ids, ["bright", "dark"]);
    assert_eq!(ranking.eligible[1].evaluation.outcome, Outcome::Eligible);
}

// ---- preferred day (5) ------------------------------------------------------------------------------

#[test]
fn thursday_is_preferred_and_tuesday_is_acceptable() {
    let day = |text: &str| factor(with(json!({"availability": text})), FactorId::Day).points;
    assert_eq!(day("Tue and Thu available in March 2027"), 5);
    assert_eq!(day("Thursdays in March"), 5);
    assert_eq!(day("Tuesdays in March"), 3);
    assert_eq!(day("most Thursdays in March"), 4, "caveated Thursday");
    assert!(day("Thursdays in March") > day("Tuesdays in March"));
}

#[test]
fn unknown_or_stale_availability_earns_no_day_points() {
    for raw in [
        with(json!({"availability": "ask"})),
        with(json!({"notes": "Last updated 2023."})),
    ] {
        let f = factor(raw, FactorId::Day);
        assert_eq!((f.points, f.basis), (0, Basis::Unknown));
    }
}

// ---- capacity (10) and breakouts (10) ---------------------------------------------------------------------

fn capacity(value: Value, headcount: u32) -> Factor {
    let c = venue_shortlist::normalize::parse_capacity(&value);
    let req = Requirements {
        headcount,
        ..Requirements::default()
    };
    capacity_factor(&c, &req)
}

#[test]
fn capacity_scores_fit_and_penalises_oversized_venues() {
    for (cap, points) in [
        (120, 10),
        (150, 10),
        (180, 10),
        (181, 7),
        (240, 7),
        (241, 3),
        (400, 3),
    ] {
        assert_eq!(capacity(json!(cap), 120).points, points, "{cap}");
    }
    // The headcount parameter moves the thresholds.
    assert_eq!(capacity(json!(120), 80).points, 10);
    assert_eq!(capacity(json!(125), 80).points, 7);
}

#[test]
fn unclear_capacity_earns_little_and_is_marked_unknown() {
    let straddle = capacity(json!("80-120"), 120);
    assert_eq!((straddle.points, straddle.basis), (4, Basis::Unknown));
    let missing = capacity(json!(0), 120);
    assert_eq!((missing.points, missing.basis), (0, Basis::Unknown));
    assert_eq!(capacity(json!("90 seated / 130 standing"), 120).points, 0);
}

fn breakouts(value: Value) -> Factor {
    let b = venue_shortlist::normalize::parse_breakouts(&value);
    breakouts_factor(&b, &Requirements::default())
}

#[test]
fn breakout_rooms_score_by_suitability() {
    assert_eq!(breakouts(json!(3)).points, 8);
    assert_eq!(breakouts(json!(4)).points, 10);
    assert_eq!(breakouts(json!(6)).points, 10);
    assert_eq!(breakouts(json!("4-6")).points, 10);
    let unclear = breakouts(json!("3 (one is the lounge)"));
    assert_eq!((unclear.points, unclear.basis), (4, Basis::Unknown));
    assert_eq!(
        (breakouts(json!(null)).points, breakouts(json!(null)).basis),
        (0, Basis::Unknown)
    );
    assert_eq!(breakouts(json!(2)).points, 0);
}

// ---- filtering and ranking together ---------------------------------------------------------------------

#[test]
fn rejected_venues_are_never_scored_or_ranked() {
    let ideal_but_too_small = with(json!({"id": "small", "capacity": 100}));
    let venue = venue_of(ideal_but_too_small.clone());
    let evaluation = evaluate(&venue, &Requirements::default());
    assert_eq!(evaluation.outcome, Outcome::Rejected);
    assert!(score(&evaluation, &Requirements::default()).is_none());

    let dataset = dataset_of(vec![ideal_but_too_small, with(json!({"id": "fine"}))]);
    let req = Requirements::default();
    let ranking = rank(evaluate_all(&dataset.venues, &req), &req);
    assert_eq!(ranking.eligible.len(), 1);
    assert!(ranking.needs_confirmation.is_empty());
    assert_eq!(ranking.rejected.len(), 1);
    assert_eq!(ranking.rejected[0].venue.id, "small");
}

#[test]
fn poor_wifi_venues_are_rejected_before_ranking_can_see_them() {
    let dataset = dataset_of(vec![with(
        json!({"id": "slow", "wifi": "fiber 1 Gbps, complaints reported"}),
    )]);
    let req = Requirements::default();
    let ranking = rank(evaluate_all(&dataset.venues, &req), &req);
    assert!(ranking.eligible.is_empty() && ranking.needs_confirmation.is_empty());
    assert_eq!(ranking.rejected.len(), 1);
}

#[test]
fn a_higher_score_never_lifts_a_venue_past_its_outcome() {
    let dataset = dataset_of(vec![
        // Catering unpriced: best-looking venue, but the total cost is not established.
        with(json!({"id": "strong", "catering_included": false})),
        // Confirmed on every check, but a weak fit.
        with(json!({
            "id": "weak", "walk_minutes": 40, "availability": "Tuesdays in March",
            "price": {"type": "per_person", "amount": 120, "currency": "EUR", "vat": "incl"},
            "wifi": "fiber", "daylight": "partial", "capacity": 200, "breakout_rooms": 3
        })),
    ]);
    let req = Requirements::default();
    let evaluations = evaluate_all(&dataset.venues, &req);
    let outcomes_before: Vec<Outcome> = evaluations.iter().map(|e| e.outcome).collect();
    let ranking = rank(evaluations, &req);

    assert_eq!(summary(&ranking.eligible), pairs(&[("weak", 59)]));
    assert_eq!(
        summary(&ranking.needs_confirmation),
        pairs(&[("strong", 89)])
    );
    assert!(ranking.needs_confirmation[0].total > ranking.eligible[0].total);

    // Ranking leaves every outcome as filtering decided it.
    assert_eq!(
        ranking.needs_confirmation[0].evaluation.outcome,
        outcomes_before[0]
    );
    assert_eq!(ranking.eligible[0].evaluation.outcome, outcomes_before[1]);
}

#[test]
fn every_ranked_venue_sits_in_the_list_matching_its_outcome() {
    let dataset = parse_dataset(REAL_DATA).unwrap();
    for req in [Requirements::default(), venue_only()] {
        let ranking = rank(evaluate_all(&dataset.venues, &req), &req);
        assert!(ranking
            .eligible
            .iter()
            .all(|r| r.evaluation.outcome == Outcome::Eligible));
        assert!(ranking
            .needs_confirmation
            .iter()
            .all(|r| r.evaluation.outcome == Outcome::NeedsConfirmation));
        assert!(ranking
            .rejected
            .iter()
            .all(|e| e.outcome == Outcome::Rejected));
        let count =
            ranking.eligible.len() + ranking.needs_confirmation.len() + ranking.rejected.len();
        assert_eq!(count, 30, "every venue is accounted for");
    }
}

// ---- ties and determinism ------------------------------------------------------------------------------------

fn ranked_pair<'a>(a: &'a Venue, b: &'a Venue, req: &Requirements) -> Vec<Ranked<'a>> {
    let mut all = rank(vec![evaluate(a, req), evaluate(b, req)], req);
    all.eligible.append(&mut all.needs_confirmation);
    all.eligible
}

#[test]
fn equal_scores_fall_back_to_venue_id_whatever_the_input_order() {
    let dataset = dataset_of(vec![
        with(json!({"id": "b", "name": "Hall B", "nearest_station": "Utrecht CS"})),
        with(json!({"id": "a", "name": "Hall A", "nearest_station": "Utrecht CS"})),
        with(json!({"id": "c", "name": "Hall C", "nearest_station": "Utrecht CS"})),
    ]);
    let req = Requirements::default();
    for order in [[0, 1, 2], [2, 1, 0], [1, 2, 0]] {
        let venues: Vec<Venue> = order.iter().map(|i| dataset.venues[*i].clone()).collect();
        let ranking = rank(evaluate_all(&venues, &req), &req);
        let ids: Vec<&str> = ranking.eligible.iter().map(|r| r.id()).collect();
        assert_eq!(ids, ["a", "b", "c"]);
        assert_eq!(ranking.eligible[0].rank, 1);
    }
    let venues = &dataset.venues;
    let pair = ranked_pair(&venues[0], &venues[1], &req);
    assert!(why_ranked_above(&pair[0], &pair[1]).contains("venue id (a before b)"));
}

/// Two ranked venues forced to the same total, to exercise one tie-break at a time.
fn tied<'a>(a: &'a Venue, b: &'a Venue, req: &Requirements) -> (Ranked<'a>, Ranked<'a>) {
    let mut pair = ranked_pair(a, b, req);
    let mut second = pair.pop().unwrap();
    let first = pair.pop().unwrap();
    second.total = first.total;
    if first.id() == a.id {
        (first, second)
    } else {
        (second, first)
    }
}

#[test]
fn tie_break_one_is_the_score() {
    let req = Requirements::default();
    let (rich, poor) = (
        venue_of(with(json!({"id": "z"}))),
        venue_of(with(json!({"id": "a", "daylight": "no"}))),
    );
    let pair = ranked_pair(&rich, &poor, &req);
    assert_eq!(pair[0].id(), "z", "a higher score beats an earlier id");
    assert!(why_ranked_above(&pair[0], &pair[1]).contains("natural daylight +20"));
}

#[test]
fn tie_break_two_is_the_budget_position_before_connectivity_or_id() {
    let req = Requirements::default();
    // Same capacity unknown -> both need confirmation; one has an established budget, one does not.
    let established = venue_of(with(json!({"id": "x", "capacity": null})));
    let unestablished = venue_of(with(
        json!({"id": "a", "capacity": null, "catering_included": false}),
    ));
    let (x, a) = tied(&established, &unestablished, &req);
    assert_eq!(x.total, a.total);
    assert_eq!(
        compare(&x, &a),
        Ordering::Less,
        "established budget first, despite id 'x' > 'a'"
    );
    assert!(why_ranked_above(&x, &a).contains("budget standing"));

    // Same standing: the lower cost wins before connectivity or id.
    let cheap = venue_of(with(json!({"id": "z", "price": per_day(4000.0, "incl")})));
    let dear = venue_of(with(json!({"id": "a", "price": per_day(9000.0, "incl")})));
    let (cheap, dear) = tied(&cheap, &dear, &req);
    assert_eq!(compare(&cheap, &dear), Ordering::Less);
    assert!(why_ranked_above(&cheap, &dear).contains("lower estimated venue cost"));
}

#[test]
fn tie_break_three_is_train_connectivity_before_id() {
    let req = Requirements::default();
    let near = venue_of(with(json!({"id": "z", "walk_minutes": 3})));
    let far = venue_of(with(json!({"id": "a", "walk_minutes": 12})));
    let (near, far) = tied(&near, &far, &req);
    assert_eq!(compare(&near, &far), Ordering::Less);
    assert!(why_ranked_above(&near, &far).contains("train connectivity"));
}

#[test]
fn ranking_is_independent_of_input_order_on_the_real_dataset() {
    let dataset = parse_dataset(REAL_DATA).unwrap();
    for req in [Requirements::default(), venue_only()] {
        let reference = rank(evaluate_all(&dataset.venues, &req), &req);
        let mut shuffled = dataset.venues.clone();
        shuffled.reverse();
        shuffled.rotate_left(7);
        let again = rank(evaluate_all(&shuffled, &req), &req);
        assert_eq!(summary(&reference.eligible), summary(&again.eligible));
        assert_eq!(
            summary(&reference.needs_confirmation),
            summary(&again.needs_confirmation)
        );
        let ids = |r: &Ranking| {
            r.rejected
                .iter()
                .map(|e| e.venue.id.clone())
                .collect::<Vec<_>>()
        };
        assert_eq!(ids(&reference), ids(&again));
    }
}

// ---- duplicates ------------------------------------------------------------------------------------------------------

#[test]
fn duplicates_get_no_bonus_penalty_or_removal() {
    let alone = dataset_of(vec![with(json!({"id": "a", "name": "Hotel Domzicht"}))]);
    let twins = dataset_of(vec![
        with(json!({"id": "a", "name": "Hotel Domzicht"})),
        with(json!({"id": "b", "name": "Hotel Domzicht Utrecht", "nearest_station": "Utrecht CS"})),
    ]);
    let req = Requirements::default();
    let single = rank(evaluate_all(&alone.venues, &req), &req);
    let both = rank(evaluate_all(&twins.venues, &req), &req);

    assert_eq!(both.eligible.len(), 2, "nothing is discarded");
    assert_eq!(
        both.eligible[0].total, single.eligible[0].total,
        "no score change from the twin"
    );
    assert!(both.eligible[0].listed_below.is_empty());
    assert_eq!(both.eligible[1].listed_below, ["a"]);
    assert!(both.eligible[1]
        .evaluation
        .warnings
        .iter()
        .any(|w| w.contains("possible duplicate of a")));
}

#[test]
fn duplicates_in_different_lists_are_not_marked_as_listed_below() {
    // v009 is eligible, v010 is rejected: v010 is never ranked, so nothing to compare.
    let dataset = parse_dataset(REAL_DATA).unwrap();
    let req = Requirements::default();
    let ranking = rank(evaluate_all(&dataset.venues, &req), &req);
    let v009 = ranking.eligible.iter().find(|r| r.id() == "v009").unwrap();
    assert!(v009.listed_below.is_empty());
    assert!(v009
        .evaluation
        .warnings
        .iter()
        .any(|w| w.contains("possible duplicate of v010")));
}

// ---- explainability ----------------------------------------------------------------------------------------------------

#[test]
fn a_ranked_venue_explains_its_score() {
    let dataset = parse_dataset(REAL_DATA).unwrap();
    let req = Requirements::default();
    let ranking = rank(evaluate_all(&dataset.venues, &req), &req);

    for r in ranking.eligible.iter().chain(&ranking.needs_confirmation) {
        assert_eq!(
            r.total,
            r.factors.iter().map(|f| f.points).sum::<i32>(),
            "{}",
            r.id()
        );
        let described = r.positives.len() + r.penalties.len() + r.unknowns.len();
        assert_eq!(
            described,
            7,
            "every factor is explained exactly once: {}",
            r.id()
        );
        assert!(r
            .budget_assessment
            .starts_with("all-in budget (provisional)"));
    }

    let v009 = ranking.eligible.iter().find(|r| r.id() == "v009").unwrap();
    assert!(v009
        .positives
        .iter()
        .any(|l| l.contains("Utrecht Centraal") && l.contains("22/25")));
    assert!(v009
        .penalties
        .iter()
        .any(|l| l.contains("budget") && l.contains("9/20")));
    assert!(v009.unknowns.is_empty());

    let v005 = ranking
        .needs_confirmation
        .iter()
        .find(|r| r.id() == "v005")
        .unwrap();
    assert_eq!(v005.unknowns.len(), 4, "budget, wifi, daylight, day");
    assert!(v005.unknowns.iter().any(|l| l.contains("Wi-Fi")));
    assert!(v005
        .evaluation
        .warnings
        .iter()
        .any(|w| w.contains("v004 reports poor Wi-Fi")));
}

#[test]
fn the_order_of_two_venues_can_be_explained_factor_by_factor() {
    let dataset = parse_dataset(REAL_DATA).unwrap();
    let req = Requirements::default();
    let ranking = rank(evaluate_all(&dataset.venues, &req), &req);
    let (v009, v006) = (&ranking.eligible[0], &ranking.eligible[1]);
    assert_eq!((v009.id(), v006.id()), ("v009", "v006"));
    let why = why_ranked_above(v009, v006);
    assert_eq!(
        why,
        "v009 scores 80 vs 78 for v006; differences: train connectivity & proximity +6 (22 vs 16), \
         budget & price confidence -4 (9 vs 13)"
    );
}

// ---- the real dataset -----------------------------------------------------------------------------------------------------

#[test]
fn real_dataset_ranking_with_the_all_in_default() {
    let dataset = parse_dataset(REAL_DATA).unwrap();
    let req = Requirements::default();
    let ranking = rank(evaluate_all(&dataset.venues, &req), &req);

    assert_eq!(
        summary(&ranking.eligible),
        pairs(&[
            ("v009", 80),
            ("v006", 78),
            ("v012", 75),
            ("v021", 72),
            ("v014", 70)
        ])
    );
    assert_eq!(
        summary(&ranking.needs_confirmation),
        pairs(&[
            ("v001", 83),
            ("v023", 80),
            ("v024", 76),
            ("v026", 75),
            ("v027", 69),
            ("v029", 69),
            ("v011", 67),
            ("v030", 67),
            ("v015", 59),
            ("v020", 50),
            ("v013", 47),
            ("v005", 45),
            ("v007", 38),
        ])
    );
    let rejected: Vec<&str> = ranking
        .rejected
        .iter()
        .map(|e| e.venue.id.as_str())
        .collect();
    assert_eq!(
        rejected,
        [
            "v002", "v003", "v004", "v008", "v010", "v016", "v017", "v018", "v019", "v022", "v025",
            "v028"
        ]
    );
    // v014 (Eindhoven) stays eligible but is last; v013 (Amsterdam) is near the bottom of the review list.
    assert_eq!(ranking.eligible.last().unwrap().id(), "v014");
    // v023 outranks its possible duplicate v024, which is marked as listed below it.
    let v024 = ranking
        .needs_confirmation
        .iter()
        .find(|r| r.id() == "v024")
        .unwrap();
    assert_eq!(v024.listed_below, ["v023"]);
}

#[test]
fn real_dataset_ties_are_broken_by_the_documented_rules() {
    let dataset = parse_dataset(REAL_DATA).unwrap();
    let req = Requirements::default();
    let ranking = rank(evaluate_all(&dataset.venues, &req), &req);
    let review = &ranking.needs_confirmation;
    let position = |id: &str| review.iter().position(|r| r.id() == id).unwrap();

    // v027 and v029 both score 69: v027's budget is established, v029's (USD) is not.
    assert!(position("v027") < position("v029"));
    assert!(
        why_ranked_above(&review[position("v027")], &review[position("v029")])
            .contains("budget standing")
    );
    // v011 and v030 both score 67: v030's price is stale.
    assert!(position("v011") < position("v030"));
}

#[test]
fn real_dataset_ranking_with_catering_separate() {
    let dataset = parse_dataset(REAL_DATA).unwrap();
    let req = venue_only();
    let ranking = rank(evaluate_all(&dataset.venues, &req), &req);

    assert_eq!(
        summary(&ranking.eligible),
        pairs(&[
            ("v001", 85),
            ("v023", 82),
            ("v026", 77),
            ("v009", 77),
            ("v006", 75),
            ("v012", 72),
            ("v021", 69),
            ("v014", 67),
        ])
    );
    assert_eq!(
        summary(&ranking.needs_confirmation),
        pairs(&[
            ("v024", 78),
            ("v011", 69),
            ("v029", 69),
            ("v030", 67),
            ("v027", 66),
            ("v015", 56),
            ("v020", 52),
            ("v013", 45),
            ("v005", 45),
            ("v007", 35),
        ])
    );
    for r in &ranking.eligible {
        assert!(
            r.budget_assessment
                .starts_with("venue-only budget assessment"),
            "{}",
            r.id()
        );
        assert!(!r.budget_assessment.contains("all-in budget (provisional)"));
    }
    // v026 and v009 both score 77: the cheaper venue-only cost wins the tie.
    let position = |id: &str| ranking.eligible.iter().position(|r| r.id() == id).unwrap();
    assert!(position("v026") < position("v009"));
}

// ======================================================================================
// Phase 6 remediation: ranking regression tests
// ======================================================================================

#[test]
fn an_unreadable_walk_scores_as_unknown_not_as_a_perfect_location() {
    for walk in ["2 km", "1.5 km", "5 min by bike"] {
        let f = connectivity("Utrecht Centraal", "Utrecht", json!(walk));
        assert_eq!((f.points, f.basis), (13, Basis::Unknown), "{walk}");
        assert!(f.detail.contains("not stated"));
    }
    assert_eq!(
        connectivity("Utrecht Centraal", "Utrecht", json!("~10 min")).points,
        22
    );
}

#[test]
fn a_price_range_earns_no_budget_points_and_is_marked_unknown() {
    let req = Requirements::default();
    for price in [
        json!({"type": "per_person", "amount": "59-65", "currency": "EUR", "vat": "incl"}),
        json!({"type": "per_person", "amount": "from 59", "currency": "EUR", "vat": "incl"}),
    ] {
        let f = budget(price.clone(), true, &req);
        assert_eq!((f.points, f.basis), (0, Basis::Unknown), "{price}");
        assert!(
            f.detail.contains("no exact amount is known"),
            "{}",
            f.detail
        );
    }
}

#[test]
fn an_explicit_seated_range_scores_by_headcount() {
    let c = venue_shortlist::normalize::parse_capacity(&json!("80-120 seated"));
    let at = |headcount: u32| {
        capacity_factor(
            &c,
            &Requirements {
                headcount,
                ..Requirements::default()
            },
        )
    };
    assert_eq!(
        (at(120).points, at(120).basis),
        (4, Basis::Unknown),
        "maximum not established"
    );
    assert_eq!((at(80).points, at(80).basis), (10, Basis::Established));
    assert_eq!(at(130).points, 0);
}

#[test]
fn wifi_that_is_ambiguous_or_negated_scores_by_what_is_actually_evidenced() {
    assert_eq!(
        wifi_points("fiber, no complaints"),
        (15, Basis::Established)
    );
    assert_eq!(
        wifi_points("fiber (complaints resolved in 2026)"),
        (0, Basis::Unknown)
    );
    assert_eq!(wifi_points("fiber but unstable").0, -20);
    assert_eq!(wifi_points("fiber, not reliable").0, -20);
}

#[test]
fn budget_explanations_keep_cents_near_the_budget() {
    let req = Requirements::default();
    let f = budget(per_day(14999.4, "incl"), true, &req);
    assert!(
        f.detail
            .contains("venue cost €14,999.40 at 120 guests vs €15,000 budget"),
        "{}",
        f.detail
    );
    let far = budget(per_day(9000.0, "incl"), true, &req);
    assert!(far.detail.contains("venue cost €9,000 at 120 guests"));
}

#[test]
fn the_capacity_explanation_no_longer_repeats_the_configuration_caveat() {
    let f = capacity(json!(130), 120);
    assert_eq!(f.points, 10);
    assert!(
        !f.detail.contains("configuration not stated"),
        "{}",
        f.detail
    );
}
