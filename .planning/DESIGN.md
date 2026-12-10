# Phase 3 — Implementation design (APPROVED 2026-12-10 with refinements; see DECISIONS "Final decisions")

> **Status note (Phase 6 remediation):** this is the design sketch approved at Phase 3. Several details changed during implementation (Wi-Fi model, estimates, CLI options, extra modules). The sections "As built" at the end list the differences; for current rules see `REQUIREMENTS.md` v3 and `DECISIONS.md`. The sketch below is kept as the record of the design that was approved.

Data flow (pure functions, no I/O outside main):
`read file → RawDataset → normalize_all → Vec<Venue> → detect_duplicates → evaluate → Vec<Evaluation> → rank → render`

## models.rs
```rust
// ---- raw (serde) ----
#[derive(Deserialize)] struct RawDataset { exported_at: Option<String>, source: Option<String>, venues: Vec<serde_json::Value> }
// Each venue is first a serde_json::Value so one bad record cannot fail the whole file;
// then deserialised leniently into RawVenue (all fields Option<Value>) per record.
struct RawVenue { id, name, city, nearest_station, walk_minutes, capacity, breakout_rooms,
                  price, catering_included, wheelchair_accessible, daylight, wifi, availability, notes } // Option<Value>

// ---- normalised ----
struct Venue { id: String, name: String, city: String, notes: String, raw: RawVenue /*kept*/,
  capacity: Capacity, breakouts: Breakouts, pricing: Pricing, access: Accessibility,
  wifi: Wifi, daylight: Daylight, availability: Availability, location: Location,
  duplicates: Vec<String>, parse_warnings: Vec<String> }

struct Capacity { seated: Seated, standing: Option<u32>, raw: String, note: Option<String> }
enum Seated { Known { min: u32, max: u32 }, Unknown(String) }          // 0 / invalid / absent → Unknown(reason)
enum Breakouts { Known { min: u32, max: u32 }, Unknown(String) }

struct Pricing { charge: Charge, min_spend: Option<f64>, catering: Catering, raw: String }
enum Charge { Quoted { unit: Unit, amount: f64, currency: Currency, vat: Vat }, Unknown(String) }
enum Unit { PerDay, PerHalfDay, PerPerson }   enum Vat { Incl, Excl, Unknown }
enum Currency { Eur, Other(String) }
enum Catering { Included, NotIncluded, Partial, MandatoryExtra(String), Conflicting(String), Unknown }
struct CostEstimate { low: f64, high: f64 }   // EUR, venue charge only, at headcount

enum Accessibility { Confirmed, Failed(String), Partial(String), Unknown(String) }
enum Wifi { Strong, Adequate, Unclear(String), Poor(String) }
enum Daylight { Yes, Partial, No, Unknown }
enum Availability { Open{thursday:bool, tuesday:bool, note:Option<String>}, Unavailable(String), Unknown(String) }
struct Location { station: Option<String>, walk: Walk, class: StationClass }
enum Walk { Minutes{ min: u32, approx: bool }, Unknown }
enum StationClass { UtrechtCentraal, OtherUtrecht, OtherCity, FarForOtherHalf /*Amsterdam, Eindhoven*/, Unknown }
```
All enums that can be "unknown" carry a human-readable reason. The raw value is retained on `Venue.raw` and echoed in output.

## normalize.rs  (pure, each independently testable)
```
parse_capacity(&Value) -> Capacity          parse_breakouts(&Value) -> Breakouts
parse_amount(&Value) -> Option<f64>         // "7.900" → 7900, "72.5" → 72.5, "€4.200" → 4200
parse_pricing(price:&Value, catering:&Value, notes:&str) -> Pricing
parse_accessibility(&Value, notes:&str) -> Accessibility
classify_wifi(&Value) -> Wifi               classify_daylight(&Value) -> Daylight
parse_availability(&Value) -> Availability  parse_location(station,city,walk) -> Location
normalize_venue(&Value) -> Venue            // never panics; bad fields → Unknown + parse_warnings
detect_duplicates(&mut [Venue])             // fills Venue.duplicates (symmetric); never removes
estimate_cost(&Pricing, headcount) -> Option<CostEstimate>   // None if unknown / non-EUR
```
Keyword lists (catering "mandatory", accessibility "stairs only", wifi terms) are `const` arrays at the top of the file.

## filter.rs
```rust
enum Check { Pass, Fail(String), Unknown(String) }
struct Requirements { headcount: u32, min_breakouts: u32, budget_eur: f64, vat_ceiling: f64 /*0.21*/ }
struct Evaluation { venue: Venue, checks: Vec<(CheckId, Check)>, outcome: Outcome }
enum Outcome { Eligible, NeedsConfirmation(Vec<String>), Rejected(Vec<String>) }
fn check_capacity / check_breakouts / check_access / check_wifi / check_availability / check_connectivity / check_budget
fn evaluate(&Venue, &Requirements) -> Evaluation     // outcome derived only from checks (Fail > Unknown > Pass)
```
Test hook: `Outcome` is computed by one small function `classify(&[Check])`.

## ranking.rs
```rust
struct ScoreLine { criterion: &'static str, points: i32, max: i32, reason: String }
struct Scored<'a> { eval: &'a Evaluation, total: i32, lines: Vec<ScoreLine>, high_cost: Option<f64> }
const WEIGHTS: ... (single table)
fn score(&Evaluation, &Requirements) -> Scored          // returns None-equivalent / panics-free: Rejected is not scorable (Option)
fn rank(Vec<Scored>) -> Vec<Scored>                     // sort_by: total ↓, high_cost ↑ (None last), id ↑  (total order, stable)
```
`score` takes only non-Rejected evaluations (`Option<Scored>`), so a high score cannot launder a hard failure.

## output.rs
`render(&Report, &Requirements) -> String` (pure; main prints). Sections: banner (assumptions, constants), Eligible ranking (score breakdown, positive reasons, warnings), Needs confirmation (reasons, indicative score, separate), Rejected (all failed checks), duplicate review notes, accounting line `N = e + c + r`. Raw capacity/price/availability text printed for traceability. Wording: "not confirmed accessible", "cost unknown", "date to be confirmed".

## main.rs
Hand-rolled args (`--input`, `--headcount`, `--budget`, `--help`) *(as built: `--input`, `--headcount`, `--catering-separate`, `--help`; there is no `--budget`)*. `run(args) -> Result<String, AppError>`; `main` prints and sets exit code. `AppError { Io(path, err), Json(err), NoVenues, BadArgs(String) }` with `Display`. Empty `venues` array → success with a "no venues" message? **Proposal: error `NoVenues`** (non-zero exit), covered by test.

## Tests (map to brief)
- `normalization_tests.rs`: capacity (number, range, seated/standing, theatre/cabaret, 0, invalid), amounts ("7.900", "72.5", "€4.200"), pricing (missing, per person/day/half-day, VAT, USD, free text "on request", minimum spend), catering conflicts (v018 mandatory), accessibility (unknown, partial, v002 stairs-only, conflicting), wifi/daylight classes, availability patterns, duplicates (the three clusters + a non-duplicate).
- `filtering_tests.rs`: each check Pass/Fail/Unknown; outcome precedence; v027 NC; v029 NC; v001 NC (catering excluded); v002/v017 Rejected.
- `ranking_tests.rs`: determinism incl. shuffled input, ties by cost then id, unknown budget → 0 pts, breakdown sums to total, Rejected not scorable, Eligible/NC never interleaved.
- Integration over `data/venues.json`: the golden table from DATASET_ANALYSIS §8 (6 / 12 / 12), plus malformed JSON, missing file, empty dataset, invalid record, duplicate-looking venues. Tests assert **business outcomes** with small hand-written fixtures, not re-implementations of the logic.

## Risks in the design
1. `Value`-based raw parsing is verbose but guarantees no record is silently lost.
2. Keyword-based notes parsing (catering/stairs) is the weakest spot; limited to 3 explicit keyword lists and covered by tests on the real records.
3. f64 for money is acceptable for estimates; tests compare with tolerance; output rounds to whole euros.

## As built in Phase 4a (deviations from the sketch above)
- `Dataset { venues, invalid }` instead of a `Record` enum; `InvalidRecord` keeps position, id, reason and raw value.
- `Venue` keeps the whole raw record (`raw`) instead of a separate `RawVenue`; `Venue::raw_text(field)` for display.
- `Pricing.catering_note` and `Pricing.assumptions` added; `Estimate::{Known(CostEstimate), Unavailable(reason)}` with `CostEstimate { low, high, steps }`.
- `Availability::Open(OpenDays { tuesday, thursday, dates, qualifier })`.
- `Staleness { facts, year, evidence }` added (stale-data policy).
- `Wifi`/`Accessibility` keep reason strings; `Daylight` has no reason.

## As built in Phases 4b–4d and the Phase 6 remediation (differences from the sketch above)
- **Modules:** `models`, `normalize`, `filter`, `ranking`, `output` (pure report text), `cli` (arguments, `AppError`, flow, `execute`), `format` (euro formatting, `sanitize`); `src/lib.rs` exposes them so `tests/` can use them; `main.rs` is a thin wrapper that prints the report, sends errors to stderr and sets the exit code.
- **Wi-Fi:** `Wifi { verdict: WifiVerdict, confidence: Confidence, evidence: Vec<WifiEvidence> }` replaces `Strong/Adequate/Unclear/Poor`; evidence includes `NegatedProblem` and `Ambiguous` (Phase 6).
- **Estimates:** `Estimate::{Known(CostEstimate{low, high, steps}), Uncertain(UncertainCost), Unavailable(reason)}`; a half-day price is `Uncertain` (never multiplied).
- **Filter:** `Requirements { headcount, min_breakouts, budget_eur, vat_ceiling, budget_scope }`, `BudgetScope::{AllIn, VenueOnly}`, `Check::{Pass(evidence), Fail(evidence), Unknown(evidence)}`, `Outcome` has no payload (reasons come from `failures()`/`unknowns()`); `evaluate_all` adds duplicate context. Stale facts downgrade Pass and Fail of the dependent check to Unknown.
- **Ranking:** 7 factors (25/20/20/10/10/10/5), `Scored`, `Ranked`, `Ranking { eligible, needs_confirmation, rejected }`, `compare`, `why_ranked_above`; `score` returns `None` for Rejected.
- **Errors:** `AppError::{Usage, Read, Dataset, NoUsableVenues}` (exit codes 2, 1, 1, 1); `NoUsableVenues` carries the report so the invalid records are still printed.
- **Dataset:** `Dataset { venues, invalid }`; the raw record is kept on `Venue.raw`; `InvalidRecord` keeps position, id, reason and raw value.
- **Parsing (Phase 6):** token-based availability parser with explicit ambiguity rules; per-clause Wi-Fi reading; `exact_amount` guard before `parse_amount`; `parse_walk_text`; `whole_number` for integer-valued floats; sentence-level `detect_staleness`.
- **Dependencies:** only `serde_json` (records are `serde_json::Value`; `serde` was dropped).
