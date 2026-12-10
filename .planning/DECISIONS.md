# Product & architecture decisions

Status: chronological log (v2 approved with revisions 2026-12-10, extended through Phase 6). Earlier entries are **not rewritten**: where a later decision changed them, the entry carries a "Superseded" note and the later section holds the current rule. For the current requirements see `REQUIREMENTS.md` (v3). Revisions marked ⟳.

## D1 — Headcount ⟳
- **Problem:** "80, maybe 120"; known in January.
- **Options:** 80 / 120 / tiered.
- **Selected:** 120 hard capacity (`--headcount` overrides). Capacity = **seated plenary**. Standing never counts. Object capacity → theatre value (v004: 140). If seated capacity can't be established (0, invalid, straddling range) → Unknown → Needs confirmation. Raw capacity value always kept and printed.
- **Normalisation notes:** `140/90 theatre/cabaret` → seated 140; `"90 seated / 130 standing"` → seated 90, standing 130 (ignored for H1); `"80-120"` → min 80, max 120 → straddles → Unknown; `0` → invalid → Unknown; bare number → seated by assumption A2 (flagged).
- **Trade-offs:** Excludes v008/v010/v019/v028 (known seated < 120). A2 is the one place we trust an unlabelled number; without it nothing could be decided.

## D2 — Location ⟳ (no hard walking limit)
- **Problem:** "near Utrecht Centraal OR easy by train".
- **Options:** hard walk limit (rejected: arbitrary); hard region filter (rejected: user wants Amsterdam/Eindhoven kept); ranking only.
- **Selected:** location is **ranking-only**. Station + walk known → H6 Pass; walk missing → Unknown (v011, v015) → Needs confirmation; H6 never Fails. Ranking: Utrecht Centraal by walk minutes > other Utrecht stations > other cities (Amersfoort, Den Bosch, …) > Amsterdam/Eindhoven (inconvenient for the other half, per dataset notes). Missing/unstated train info never scores as good. Walk time `"~10 min"` → 10 (approximate, flagged).
- **Trade-offs:** The dataset has no train times; the region tiers are an engineer-supplied table (A7), disclosed in the banner. v007 (35 min walk) is not rejected; it scores low and is flagged. Free-text transport notes (e.g. v015 "no public transport", v011 "15 min by bus") are displayed verbatim, not parsed.

## D3 — Budget / pricing ⟳
Full model in REQUIREMENTS §4. Summary:
- **Categories:** venue charge (per-day / per-half-day / per-person package), minimum spend, catering, VAT status per component, currency, estimate (venue-only vs total event cost).
- **Rules:** unknown ≠ 0; USD ≠ EUR; catering flag `true` doesn't count if notes contradict it; mandatory catering is never ignored; VAT treatment is per component with an assumed 21% ceiling (explicitly "not verified, not tax advice"); venue-only is distinguished from total event cost.
- **Outcomes:** known venue-only (low) > €15,000 → Rejected; total cost not established → Needs confirmation; otherwise Eligible.
- **Why `{low, high}`:** a single number would force a guess on VAT; `low` (as quoted) is used to *reject* (only certain overruns), `high` (assumed VAT) is used to *accept* (conservative).
- **Consequence to review:** under default all-in scope, catering-excluded venues (v001, v023, v026, …) are Needs confirmation because no catering amount is structured. A `--catering-separate` scope switch is proposed but **not approved/implemented**. *(Superseded: approved in review round 2 and implemented in 4b/4d.)*
- **v029 non-comparable:** priced USD 110 pp excl. VAT; the dataset provides no exchange rate or date, and rates move; converting would insert an invented number into a €15k decision. So no EUR cost, 0 budget points, Needs confirmation.

## D4 — Daylight (soft) ⟳
*(Weights superseded by the Phase 4c scoring table: daylight is now 10 points, known "no" −10; see `ranking.rs`.)* Ranking only. Yes 15, partial 7, unknown 0 (stays "unknown", no credit), **known no −10** (significant penalty). Never a hard check, never converts unknown to a value.

## D5 — Outcome classification ⟳
Exactly three: Eligible / Needs confirmation / Rejected (definitions in REQUIREMENTS §1). Separate output sections; reasons for every non-Eligible venue. Needs-confirmation venues carry an *indicative* score for the planner's call order; they are never interleaved with Eligible venues.

## D6 — Availability ⟳
Parse to `Open / OpenQualified(note) / Unavailable / Unknown`; need Tue or Thu in March. General availability ≠ availability on the exact date (no date chosen): passes H5 but every output line says "date to be confirmed with venue". Explicit date lists (v009, v026) are shown. Year assumed 2027 (A1/A5), documented as provisional.

## D7 — Duplicates ⟳
Detect on normalised station + normalised core name (strip articles, `Utrecht`, `CS`, parentheses, subtitle after `—`; token-subset match). Result: `possible_duplicate_of` warnings. Expected clusters: v004/v005, v009/v010, v023/v024 — **flagged for manual review**, all kept, each evaluated on its own data. **No attribute transfer.** v005: warning reads "possible duplicate of v004, which reports `complaints reported` Wi-Fi and no plenary windows; v005's own Wi-Fi/daylight are unknown — verify; nothing inferred". v005 stays Needs confirmation on its own unknowns.

## D8 — Accessibility ⟳
`Confirmed / Failed / Partial / Unknown`; must hold for **all** required spaces (plenary + breakouts). v002: "ground floor only" + notes "breakouts on 1st floor (stairs only)" → Failed. v017: lift to 1st, breakouts on 2nd → Partial (not confirmed). Unknown never displays as accessible; wording is "not confirmed accessible".

## D9 — Wi-Fi
*(Superseded in Phases 4b and 6: verdict, confidence and evidence are separate; see "Phase 4b refinements" and "Phase 6 remediation" below.)* `Strong / Adequate / Unclear / Poor`. Poor (`weak`, `complaints reported`) → Fail. Unclear (null, `guest wifi`, `fair`, `4G backup only in casemates` – main rooms undescribed) → Unknown. Unclear never scores. "fiber" accepted as adequate evidence (limitation).

## D10 — Ranking determinism ⟳
Table in REQUIREMENTS §3; ties: score ↓, high cost ↑ (unknown last), id ↑. Hard failures can't be compensated: ranking function only accepts Eligible (and Needs-confirmation for indicative scoring) — Rejected venues are not scorable by type.

## D11 — Architecture
Flat modules: models → normalize → filter → ranking → output → main. Raw serde structs hold messy fields as `serde_json::Value` so no record fails deserialisation. `AppError` enum, no anyhow/thiserror. Hand-parsed args; no clap/regex/chrono.

## Final decisions (review round 2, 2026-12-10)
1. **`--catering-separate`** approved (implemented in 4b/4d). Default = all-in. With the flag: venue-only cost is assessed on its own and labelled "venue-only budget assessment"; the output must not claim the all-in budget is met; all catering warnings are kept.
2. **Bare numeric capacity** = provisional seated capacity (A2); raw value kept; warning "configuration not stated"; never described as verified theatre seating.
3. **Stale information**: critical stale facts → Needs confirmation (not rejection). v010: price (2025 rate); v030: price and availability (last updated 2023). Original text preserved; the facts to revalidate are named; unrelated fields (capacity, access, wifi…) are not invalidated. (`Venue::staleness`; the Needs-confirmation rule is applied in 4b.)
4. **Empty dataset** → clear error, non-zero exit (`DatasetError::Empty`; exit code in 4d).
5. Architecture refinements: file-level errors (`DatasetError`) separate from record-level problems (`Dataset::invalid`); domain enums, no generic wrappers; raw record kept on every `Venue`; price components kept separate (charge, minimum spend, catering status + verbatim note, VAT per component, currency, estimate, assumptions list); `estimate_cost` returns the calculation steps; ranking takes only non-rejected evaluations; focused CLI (`--input`, `--headcount`, `--budget`, `--catering-separate`, `--help`). *(`--budget` was dropped in Phase 4d; see below.)*

## Implementation notes (Phase 4a)
- `src/lib.rs` added (integration tests in `tests/` need a library crate); `main.rs` is a placeholder until 4d.
- `serde` dropped from Cargo.toml: records are parsed as `serde_json::Value`, so only `serde_json` is needed.
- Availability with weekdays but **no month** is `Unknown` (v008 "Tuesdays only", v020 "Tuesdays", v025 "Tue/Thu"). This is stricter than the first dry-run table, which read them as open; outcomes are unchanged (v008, v025 are rejected on other grounds; v020 is already Needs confirmation).
- Specific-date detection heuristic: numbers count as March dates only if the text names March and does not mention "week(s)" (so "book 6 weeks ahead" is a lead time). Covered by tests.
- Half-day price (v003): cost range spans 1–2 units because event length is not fixed.

## Phase 4b refinements (review round 3, 2026-12-10)
- **Wi-Fi (D9 revised):** verdict, confidence and evidence are separate (`Wifi { verdict, confidence, evidence }`). Reported complaints/weak always win (Poor, high confidence) even next to "1 Gbps". Dedicated event network = Acceptable/High; fibre = Acceptable/Medium; a general "good" = Acceptable/Low; bandwidth alone, guest-only, "fair", partial coverage, not described = Unclear (-> Needs confirmation). The 100 Mbps threshold from 4a was removed.
- **Half-day pricing (D3 revised):** the quoted v003 price is preserved; `Estimate::Uncertain` carries it with no total (never doubled, never assumed to cover the event). Budget = Unknown ("event duration and booking terms to be confirmed"), or Fail only if one single unit already exceeds the budget.
- **Accessibility (D8 revised):** notes saying breakouts are reachable by stairs only -> Failed, whatever the flag says. Partial or conflicting evidence -> Unknown.
- **Connectivity (H6):** never fails (no walking limit); Unknown when station or walk time is missing.
- **Stale facts:** a stale fact turns Pass *and* Fail of the check that depends on it into Unknown (price -> budget; price+availability for "last updated"). Independent failures still reject.
- **Budget scope:** default all-in (catering must be Included to Pass); `--catering-separate` = `BudgetScope::VenueOnly`, labelled "venue-only budget assessment", never claims all-in compliance; catering warnings kept.
- **Golden result (default scope):** Eligible v006, v009, v012, v014, v021 (5) · Needs confirmation v001, v005, v007, v011, v013, v015, v020, v023, v024, v026, v027, v029, v030 (13) · Rejected v002, v003, v004, v008, v010, v016, v017, v018, v019, v022, v025, v028 (12). With `--catering-separate`, Eligible adds v001, v023, v026 (8).

## Phase 4c: ranking (review round 4, 2026-12-10)
- **Wi-Fi policy (D9 revised again):** Acceptable + High/Medium confidence = Pass (evidence shown); Acceptable + Low confidence (a bare "good") = Unknown; Unclear = Unknown; Poor = Fail. A general statement does not establish reliability.
- **Accessibility:** the listing flag provisionally establishes access; the Pass message and a warning say room-level accessibility (plenary and each breakout) has not been independently verified and quote the source value. Stairs-only breakouts remain a hard failure.
- **Score (100):** connectivity & proximity 25 · budget & price confidence 20 · Wi-Fi 20 · daylight 10 · capacity 10 · breakouts 10 · preferred day 5. Formulas and thresholds are documented in the `src/ranking.rs` module docs (single source of truth). Unknown data earns no credit and never the maximum; known-dark daylight (-10) and poor Wi-Fi (-20) are penalties, so scores can go below zero.
- **Scope of scoring:** only Eligible and Needs-confirmation venues; they are ranked in separate lists (never mixed). Rejected venues are not scorable (`score` returns `None`) and are returned sorted by id. Ranking never changes an outcome.
- **Tie-break:** total score, budget standing then lower cost, connectivity points, venue id. Input order never matters (tested by shuffling).
- **Duplicates:** no bonus, no penalty, nothing removed. A venue that ranks below a possible duplicate in the same list carries `listed_below` so output can group them.
- **Explainability:** per-factor points with basis (established/unknown), positives/penalties/unknowns, budget assessment with scope label, `why_ranked_above(a, b)`.

## Phase 4d: CLI and report (review round 5, 2026-12-10)
- **CLI:** `--input`, `--headcount`, `--catering-separate`, `--help` only (`--budget` dropped: the EUR 15,000 is the provisional default in `Requirements`). Duplicate or unknown options and invalid headcounts are usage errors (exit 2); file, JSON and dataset problems exit 1. Hand-written parsing, no new dependencies.
- **Structure:** `cli.rs` (arguments, errors, flow), `output.rs` (pure report rendering), `format.rs` (shared euro formatting), thin `main.rs`.
- **Report:** assumptions, result line, ELIGIBLE, NEEDS CONFIRMATION (open questions + follow-up actions), REJECTED (each failed requirement), INVALID RECORDS (position, id, reason, raw data), DATA QUALITY REPORT (accounting, duplicate groups, unknown values, stale facts, normalisation notes). Quoted price, estimate and catering are separate lines; venue-only vs all-in is labelled on every budget line.
- **Accessibility evidence** (source value and the "not independently verified" caveat) now lives in the check message instead of a repeated warning.
- **Bugs found while testing the report:** label and value ran together for a 15-character label; data-quality notes followed input-file order (fixed: sorted by id).

## Phase 6 remediation (2026-12-10) — corrections of confirmed review defects
These are corrections made **during the Phase 6 remediation**, after the independent review (`PHASE_6_REVIEW.md`), not decisions taken earlier. Each has regression tests.
- **Ambiguity returns Unknown.** Every keyword parser now returns `Unknown` (quoting the text) when the text contains negation, a range, a qualifier, a mixed statement, or digits it did not understand, instead of a confident `Pass` or `Fail`.
- **Availability (D-01…D-03).** Negation or booking remarks, booking status mixed with open days, and weekday ranges other than Mon-Fri → `Unknown`. Numbers are March dates only after a single weekday ("Tue 9") or before the month ("9 March"); other numbers stay a visible caveat. A booking status is read only when it is the whole statement ("fully booked Q1 2027", "fully booked except 9 and 11 March"). *Alternative considered:* splitting the text into clauses and reading the March clause ("Fully booked in February; March open Tue/Thu" → open). Rejected for now: more code and more ways to be wrong; `Unknown` is safe.
- **Wi-Fi (D-04).** Problems and quality words are read per clause with a three-word negation window that "but" ends. Clear problems (including "not reliable") → Poor; negated problems ("no complaints") add nothing and neither condemn nor confirm; a problem tied to the past or a fix ("resolved", "was", "last year") → Unclear. Advertised speed still never outweighs a reported problem.
- **Prices (D-05).** Only a text with exactly one exact amount is read; ranges, "from"/approximate prices and several prices give an unusable price (`Unknown`, quoted text). *Alternative considered:* carrying a low/high pair through `estimate_cost`. Deferred: needs a model change and the dataset has no such price.
- **Walking time (D-06).** Plain minutes only ("6", "~10 min", "about 7 minutes"); km/m, ranges, decimals and other transport → unknown with a venue warning quoting the text.
- **Seated ranges (D-07).** "80-120 seated" is a seated range (min 80, max 120); at 80 guests it passes, at 100/120 it needs confirmation, at 130 it fails. "seated 90 - 130 standing" is not guessed.
- **Integer-valued floats (D-13)** read like integers; **euro spellings (D-14)** "€", "euro", "euros" are EUR; other currencies are never converted.
- **Stale listings (D-09).** A year before the export year counts only in a sentence that has both a subject (rate/price/availability…) and a freshness marker (from/valid/until/list/vanaf/geldig…), or an update marker ("updated"…). Only the facts the sentence is about are marked. Without `exported_at` the data-quality report says staleness cannot be assessed. Wording that is not recognised is not treated as stale and no year is invented.
- **All-invalid datasets (D-12): decision made now: exit code 1** (`AppError::NoUsableVenues`), with the invalid-record report still printed on stdout and the message on stderr. Mixed datasets keep exit 0.
- **Input and display safety (D-10, D-11).** A UTF-8 BOM is skipped. Control characters, escape sequences, line breaks and bidirectional overrides in displayed source text are replaced; the stored record is untouched. The blank line between venue blocks comes from the layout code, not from text that gets sanitised (a bug introduced and caught during this remediation).
- **Report (D-08, D-16).** The first screen is a top-picks summary (up to three Eligible, up to three Needs confirmation, kept apart, plain labels such as "total cost"). Per venue: "Listing says" (availability, Wi-Fi, wheelchair, daylight) and "Listing notes" quote the source, bounded to 120/300 characters, sanitised and marked unverified; a note on a venue with unknown capacity is labelled "any figure in it is not used as seated capacity". Shared caveats are stated once in the banner; the "+" recap bullets became one "Strengths:" line. Default report: 555–586 lines (was 728).
- **Rounding (D-19).** `format::eur_near`: whole euros, except an amount within €1 of the budget shows cents, so "€15,000.40" is never printed as "€15,000". Used in check evidence, score explanations and the report. No redesign needed.
- **Tests changed deliberately** (everything else of the original 244 passes unchanged): three output tests whose wording moved (estimate sentence; "+" bullet recap → "Strengths:"; the bare-number capacity warning moved to the banner), one filtering test re-pointed at the new accessibility evidence (4d), and one expectation that `VAT included in the quote` replaced `VAT is included…`. No assertion about behaviour was weakened.
- **Not done (deferred, low priority from the review):** D-17 stdout write errors, D-18 station spelling, D-20/D-21 daylight and accessibility wording, D-22 catering keyword, D-23 follow-up merging, D-24 test hygiene, D-25 option parsing.
