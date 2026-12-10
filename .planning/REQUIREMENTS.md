# Requirements

Source of truth for the client brief: `Aplaniq_Engineer_Assignment.pdf` (quoted in PROJECT.md).
Status: **v2 — revised after review round 1 (2026-12-10).** Implementation not started.

## 1. Outcomes (exactly three)

| Outcome | Definition |
|---|---|
| **Eligible** | Every hard check is `Pass`, and the facts needed to recommend the venue (including total event cost) are established. |
| **Needs confirmation** | No hard check is `Fail`, but ≥ 1 important fact is `Unknown`/ambiguous. Each open point is listed as a confirmation reason. |
| **Rejected** | ≥ 1 hard check is `Fail` (a *confirmed* failure). All failed checks are listed. |

Precedence: any `Fail` → Rejected; else any `Unknown` → Needs confirmation; else Eligible.
Only Eligible venues form the ranked shortlist. Needs-confirmation venues are printed in a **separate section** (never interleaved), with an *indicative* score. Rejected venues are listed with reasons. Every input record appears exactly once.

## 2. Hard checks (each returns `Pass`, `Fail(reason)` or `Unknown(reason)`)

| ID | Check | Pass | Fail (confirmed) | Unknown |
|---|---|---|---|---|
| H1 | **Seated plenary capacity ≥ 120** | seated/theatre min ≥ 120 | seated max < 120 | seated capacity not established (0/invalid/missing; range straddles 120, e.g. 80–120) |
| H2 | **≥ 3 breakout rooms** | count (lower bound) ≥ 3 | count < 3 | missing/ambiguous (e.g. "3 (one is the lounge)") |
| H3 | **Wheelchair access to ALL required spaces** (plenary + breakouts) | confirmed | `false`, or text states a required room is not reachable (stairs-only) | `null`/"unknown"/partial/unrecognised |
| H4 | **Wi-Fi not weak, reliability evidenced** | Strong/Adequate | `weak`, `complaints reported` | missing, `guest wifi`, `fair`, partial (e.g. "4G backup only in casemates") |
| H5 | **Tue or Thu available in March (provisional 2027)** | reported open (general) | explicitly unavailable (`fully booked`) / no Tue-Thu open | `ask`/`unknown`/no month |
| H6 | **Connectivity information established** (nearest station + walk time known) | both known | — (never fails: distance is a *ranking* matter) | walk time missing |
| H7 | **Budget** (provisional €15,000, all-in) — see §4 | total event cost established and ≤ budget | known venue-only cost (lowest plausible) > budget | total cost not established (price unknown/non-EUR, catering amount unknown/mandatory/conflicting, VAT-dependent straddle) |

Notes
- H1 uses seated/theatre only. Standing and cabaret never satisfy plenary seating. A bare numeric capacity is treated as seated capacity **by assumption A2** and flagged "configuration not stated".
- H3: a bare `true` is trusted for all required rooms (the data has no room-level detail) — documented limitation. Text-based partial access is evaluated across *all* required spaces: v002 (breakouts stairs-only) = Fail; v017 (lift only to 1st floor, breakouts on 2nd) = not confirmed.
- H4: Unknown Wi-Fi never becomes a positive value.
- H5: General March availability does **not** prove availability on the (unchosen) event date. It passes the check but every shortlist entry carries "date to be confirmed with venue". Event year/date are not confirmed by the client; March 2027 is a provisional reference taken from the dataset.
- H6/location: no walking-distance limit exists. Amsterdam and Eindhoven venues are not auto-rejected; they are penalised in ranking.

## 3. Soft ranking (never overrides a hard result)

Score out of 100. Unknown → 0 points (no credit), always labelled "unknown". All weights live in one table.

| Criterion | Max | Scheme |
|---|---|---|
| Budget headroom | 25 | `25 × (budget − high estimate)/budget` when total established; otherwise 0 |
| Location | 20 | Utrecht Centraal by walk (≤5 min 20, ≤10 17, ≤15 14, else 10); other Utrecht station 12 (≤10 min) / 8; other city 6; Amsterdam/Eindhoven 2; walk unknown 0 |
| Daylight | 15 | yes 15, partial/limited/mixed 7, unknown 0, **known no −10 (penalty)** |
| Wi-Fi | 15 | strong 15, adequate 10, unclear 0 |
| Seated capacity fit | 10 | 120–180 → 10; 181–240 → 5; >240 → 0 |
| Day preference | 10 | Thursday open 10; Tuesday only 6 |
| Breakouts | 5 | ≥ 4 → 5; 3 → 3 |

Tie-break (deterministic): score ↓ → high cost estimate ↑ (unknown last) → venue id ↑. Input order never matters.

## 4. Pricing model (explicit categories)

Components kept **separate** and never merged silently:
1. **Venue charge** — `PerDay`, `PerHalfDay`, or `PerPerson package`; amount; currency; VAT status (`Incl`/`Excl`/`Unknown`) *of this component*.
2. **Minimum spend** — optional; VAT status not stated → treated as unknown VAT.
3. **Catering** — `Included`, `NotIncluded`, `Partial`, `MandatoryExtra(note)`, `Conflicting(note)`, `Unknown`. A `true` flag is downgraded to `Conflicting` when the venue notes contradict it; a `false` flag with notes saying catering is mandatory becomes `MandatoryExtra`. Catering amounts in free-text notes are shown verbatim, never parsed into numbers.
4. **Currency** — `EUR` or `Other(code)`. Non-EUR is **non-comparable** (no FX source in the data; any rate would be invented).
5. **Cost estimate** — `{low, high}` in EUR for the *venue charge only* at 120 pax, plus `venue_only` vs `total_event_cost` kept distinct: `low` = amount as quoted (VAT not added); `high` = `Excl`/`Unknown` amounts × (1 + assumed VAT 21%). The 21% rate is an **assumed ceiling for comparison only; not verified, not tax advice**; real VAT may differ per component (e.g. food vs room hire). Per-half-day price: range 1×–2× units (event length not fixed). `minimum_spend`: `low = max(low, min)`, `high = max(high, min × 1.21)`.

Budget decision (H7), default scope = **all-in** as the client stated:
- unknown / non-EUR / unparseable price → `Unknown` (never zero)
- `low > €15,000` → `Fail` (reject under provisional budget)
- catering `Included` and `high ≤ 15,000` → `Pass`
- catering `Included` but `low ≤ 15,000 < high` → `Unknown` (depends on VAT treatment)
- catering not included/partial/mandatory/conflicting/unknown → `Unknown` ("total event cost not established; venue-only €low–€high"; mandatory catering explicitly stated)

`--catering-separate` (approved): venue-only `high ≤ budget` passes H7 for catering-excluded venues, labelled "venue-only budget assessment"; mandatory/conflicting catering still produces warnings.

## 5. Functional requirements

- FR1 CLI `venue-shortlist [--input PATH] [--headcount N] [--budget EUR] [--catering-separate]`, `--help`; defaults `data/venues.json`, 120, 15000, all-in budget scope. `--catering-separate` = venue-only budget assessment, labelled as such; never claims the all-in budget is met; catering warnings kept.
- FR1a Empty dataset → application error, non-zero exit.
- FR1b Stale facts (notes: "rate from <earlier year>", "last updated <earlier year>") → H-check Unknown for the named facts (price; price+availability) → Needs confirmation; original text shown; unrelated fields unaffected.
- FR2 Malformed **file** → clear error + non-zero exit. A malformed **record** → reported as invalid/Needs-confirmation-style entry with reason; never aborts the run. (An unparseable record cannot pass hard checks; classified Rejected only if a *confirmed* failure exists, else Needs confirmation — it cannot be silently dropped.)
- FR3 Normalise every field into typed enums with explicit `Unknown`; retain the raw value beside each parsed value.
- FR4 Preserve ids; every input record appears exactly once in the output (eligible + needs-confirmation + rejected = N).
- FR5 Hard checks with reasons; Fail and Unknown distinguishable in types and output.
- FR6 Duplicate detection → warnings only (ids linked, manual review); never merge/remove; **no attribute transfer** between records.
- FR7 Ranked output with score breakdown for Eligible; indicative scores for Needs confirmation.
- FR8 Output: assumptions banner, eligible ranking, needs-confirmation (with reasons), rejected (with reasons), per-venue warnings, raw values for any normalised field the decision depended on.

## 6. Non-functional

Deterministic (no HashMap iteration, clock, randomness). `cargo run` locally; `cargo test` and `cargo fmt --check` clean. Dependencies: `serde`, `serde_json` only. Simple flat modules; readable over clever. All constants (budget, VAT ceiling, weights, headcount) in one place and printed in the banner.

## 7. Acceptance criteria

1. No Eligible venue has any `Fail` or `Unknown` hard check; no Needs-confirmation/Rejected venue appears in the ranked list.
2. v008 price parses to 7,900 (never 7.9); v003 `€4.200` → 4,200 per half-day, ex-VAT.
3. v027 (capacity 0) → Needs confirmation, not Rejected, not Eligible; the "up to 150" note is displayed but not used.
4. v029 (USD) has no EUR cost, is never ranked on price, Needs confirmation, reason shown.
5. v002 Rejected (breakouts stairs-only); v017 Rejected (seated 90); v020 never shown as accessible.
6. v004/v005, v009/v010, v023/v024 flagged for manual review; all six remain; v005 gets **no** transferred wifi/daylight values, only a "check v004" warning.
7. v018 shows mandatory-catering warning (if it reaches output) and is Rejected for explicit full booking.
8. Catering-excluded venues (e.g. v001) are Needs confirmation with venue-only cost shown — not Eligible — under default all-in scope.
9. Shuffling input order leaves output identical.
10. All 30 ids accounted for. Required tests exist and pass.

## 8. Out of scope

UI, API, DB, auth, AWS, live availability, currency conversion, travel-time lookups, booking/email, PDF, room-level accessibility data, parsing amounts from free-text notes, multi-event support.

## 9. Assumptions

- A1 Event year/date **not confirmed**; March 2027 is a provisional reference from the dataset; mid-March/Thursday not pinned to a date.
- A2 Bare numeric `capacity` is the seated plenary capacity (config not stated; flagged).
- A3 Assumed VAT ceiling 21% — comparison aid only, not verified, not tax advice.
- A4 Budget €15,000 provisional, interpreted all-in by default.
- A5 Availability text without a year is read as 2027.
- A6 Listing data is unverified (dataset `source`); all claims "per listing".
- A7 Region table for ranking (Utrecht CS / other Utrecht stations / Amsterdam & Eindhoven = far for the other half) is engineer-supplied, visible, and affects only ranking.
