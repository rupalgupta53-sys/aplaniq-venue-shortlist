# Requirements

Source of truth for the client brief: `Aplaniq_Engineer_Assignment.pdf` (quoted in PROJECT.md).
Status: **v3 — matches the implementation after Phase 4d and the Phase 6 remediation (2026-12-10).**
History: v1 first draft · v2 revised after review round 1 · v3 synchronised with the built code. Items introduced by the Phase 6 remediation are marked *(P6)*; they are corrections of confirmed defects (see `PHASE_6_REVIEW.md`), not decisions taken earlier.

## 1. Outcomes (exactly three)

| Outcome | Definition |
|---|---|
| **Eligible** | Every hard check is `Pass`, and the facts needed to recommend the venue (including total event cost) are established. |
| **Needs confirmation** | No hard check is `Fail`, but ≥ 1 important fact is `Unknown`/ambiguous. Each open point is listed as a confirmation reason with a follow-up action. |
| **Rejected** | ≥ 1 hard check is `Fail` (a *confirmed* failure). All failed checks are listed. |

Precedence: any `Fail` → Rejected; else any `Unknown` → Needs confirmation; else Eligible.
Eligible and Needs-confirmation venues are ranked in **separate lists** (never interleaved); Needs-confirmation scores are *indicative*. Rejected venues are never scored and are listed with reasons. Every input record appears exactly once (eligible + needs confirmation + rejected + invalid = total).

**Guiding rule *(P6)*:** free text is read by keywords. Where a text contains negation, a range, a qualifier, a mixed statement or digits that were not understood, a parser returns `Unknown` with the quoted text — never a confident `Pass` or `Fail`.

## 2. Hard checks (each returns `Pass`, `Fail(reason)` or `Unknown(reason)`)

| ID | Check | Pass | Fail (confirmed) | Unknown |
|---|---|---|---|---|
| H1 | **Seated plenary capacity ≥ headcount** (default 120; `--headcount`) | seated/theatre minimum ≥ headcount | seated maximum < headcount | not established: missing, 0, invalid, a range straddling the headcount (e.g. "80-120 seated" at 120), seated and standing figures in one text part |
| H2 | **≥ 3 breakout rooms** | count (lower bound) ≥ 3 | count < 3 | missing/ambiguous (e.g. "3 (one is the lounge)", "4+") |
| H3 | **Wheelchair access to ALL required spaces** (plenary + breakouts) | listing flag says accessible, no contradicting evidence (provisional: *not verified per room*; the report says so) | `false`; or the notes say the breakout rooms are reachable by stairs only (whatever the flag says) | `null`/"unknown"/partial ("ground floor only", "yes, except …")/unrecognised/conflicting |
| H4 | **Wi-Fi: reliability evidenced, no reported problems** | acceptable evidence with **high or medium** confidence (dedicated event network; fibre) | reported problems that are not negated or past: `weak`, `unstable`, `slow`, `not reliable`, `complaints reported`, … (advertised speed never outweighs them) | missing; guest-only; "fair"; partial coverage; speed only; a bare rating such as "good" (**low** confidence); a problem that is negated ("no complaints" alone) or resolved/past ("was terrible last year") |
| H5 | **Tue or Thu available in March (provisional 2027)** | listed as open (general availability) | the whole statement is a booking status for March/Q1 ("fully booked Q1 2027"); or only other weekdays are listed | `ask`/`unknown`; no month; another year; **negation or booking remarks** *(P6)*; booking status mixed with open days *(P6)*; weekday ranges other than Mon-Fri *(P6)* |
| H6 | **Connectivity information established** (nearest station + walk time) | station known and walking time read in minutes | — (never fails: distance is a *ranking* matter) | walk time missing or not plain minutes ("2 km", "5 min by bike", "10-15 min") *(P6)* |
| H7 | **Budget** (provisional €15,000) — see §4 | total event cost established and ≤ budget (all-in), or venue cost ≤ budget (`--catering-separate`, labelled venue-only) | the lowest plausible venue cost already exceeds the budget | price unknown, non-EUR, **a range / "from" / approximate price** *(P6)*, half-day price (duration unknown), catering amount unknown/mandatory/conflicting (all-in), VAT-dependent straddle, stale price |

Notes
- H1 uses seated/theatre only. Standing and cabaret figures never satisfy plenary seating. A bare numeric capacity is treated as seated by assumption **A2** (stated once in the report banner). Integer-valued floats (`130.0`) read like integers; `130.5` does not *(P6)*.
- H3: a bare `true` is trusted for all required rooms because the data has no room-level detail — a documented limitation, shown as "provisionally accessible".
- H5: general March availability does **not** prove availability on the (unchosen) event date; every Pass says "exact date to be confirmed". Numbers count as dates only after a single weekday ("Tue 9") or before the month ("9 March"); other numbers are kept as a caveat *(P6)*.
- H6/location: no walking-distance limit exists. Amsterdam and Eindhoven venues are not rejected for distance; they score low.
- **Stale facts:** a sentence that pairs a year before the export year with a subject and a freshness marker ("Rate from 2025", "Prices valid until 2024", "Price list 2023") or an update marker ("Last updated 2023") marks only the facts it is about (price; price + availability) as stale. A stale fact turns the Pass **and** the Fail of the check that depends on it into `Unknown`. Unrelated years are ignored. Without a usable `exported_at` stale listings cannot be detected, and the report says so *(P6)*.

## 3. Soft ranking (never overrides a hard result)

Score out of 100; the formulas and thresholds are documented in the module docs of `src/ranking.rs` (single source of truth). Unknown information earns no points and never the maximum.

| Factor | Max | Summary |
|---|---:|---|
| Train connectivity & proximity | 25 | tier (Utrecht Centraal 25, other Utrecht station 19, other city 12, Amsterdam/Eindhoven 5) minus a walk penalty of 0–12; unknown walk takes the largest penalty |
| Budget & price confidence | 20 | headroom position (0–12, capped at 6 when the total or price is not established) + price confidence (0–8) |
| Wi-Fi quality & confidence | 20 | high 20, medium 15, low 6, unclear 0, **poor −20** |
| Natural daylight | 10 | yes 10, partial 5, unknown 0, **known no −10** |
| Capacity suitability | 10 | 10 up to 1.5× the headcount, 7 up to 2×, 3 beyond; 4 when a range straddles the headcount |
| Breakout-room suitability | 10 | ≥ 4 rooms 10; exactly 3 → 8; straddling range 4 |
| Preferred event day | 5 | Thursday 5 (4 with a caveat), Tuesday only 3, otherwise 0 |

Tie-break (deterministic): total score ↓ → budget standing, then lower high-cost estimate → connectivity points ↓ → venue id ↑. Input order never matters.

## 4. Pricing model (explicit categories)

Components kept **separate** and never merged silently:
1. **Venue charge** — `PerDay`, `PerHalfDay` or `PerPerson` package; amount; currency; VAT status (`Incl`/`Excl`/`Unknown`) *of this component*.
2. **Minimum spend** — optional; VAT status not stated → unknown VAT; an unreadable minimum spend is recorded as an assumption, not dropped *(P6)*.
3. **Catering** — `Included`, `NotIncluded`, `Partial`, `MandatoryExtra(note)`, `Conflicting(note)`, `Unknown`. A `true` flag is downgraded to `Conflicting` when the notes contradict it; a `false` flag with notes saying catering is mandatory becomes `MandatoryExtra`. Catering amounts in notes are shown verbatim, never parsed.
4. **Currency** — `EUR` (also "€", "euro", "euros") or `Other(code)`. Non-EUR is **non-comparable**: no FX source in the data, so any rate would be invented.
5. **Price text** *(P6)* — only a text with exactly one exact amount is read. A range ("59-65"), a "from"/approximate price ("from 59", "ca. 59", "~59") and several prices in one text give an unusable price (`Unknown` with the quoted text); nothing is read from the first number.
6. **Cost estimate** — `{low, high}` in EUR for the *venue charge only* at the headcount: `low` = amount as quoted; `high` = `Excl`/`Unknown` amounts × (1 + assumed VAT 21%). The 21% rate is an **assumed ceiling for comparison only; not verified, not tax advice**. A **half-day price is preserved as quoted and gets no total** (`Estimate::Uncertain`): event duration and booking terms must be confirmed; only a single unit already above the budget is a confirmed failure. `minimum_spend`: `low = max(low, min)`, `high = max(high, min × 1.21)`.
7. **Display precision** *(P6)* — whole euros with thousands separators, except an amount within €1 of the budget shows cents ("€15,000.40" against "€15,000").

Budget decision (H7), default scope = **all-in** as the client stated:
- unknown / non-EUR / inexact / half-day price → `Unknown` (never zero)
- `low > budget` → `Fail`
- catering `Included` and `high ≤ budget` → `Pass`
- catering `Included` but `low ≤ budget < high` → `Unknown` (VAT-dependent)
- catering not included/partial/mandatory/conflicting/unknown → `Unknown` ("total event cost not established; venue-only €low–€high")

`--catering-separate`: venue cost `high ≤ budget` passes, labelled "venue-only budget assessment"; the all-in budget is never claimed; catering warnings are kept.

## 5. Functional requirements

- FR1 CLI `venue-shortlist [--input PATH] [--headcount N] [--catering-separate]`, `-h/--help`; defaults `data/venues.json`, 120, all-in. The budget (€15,000) is the provisional default in `Requirements`, **not** a flag. Exit codes: 0 success, 1 file/data problem, 2 usage error.
- FR1a Empty `venues` array → application error, exit 1.
- FR1b A dataset in which **every** record is invalid → exit 1 with a clear message, but the report listing the invalid records is still printed *(P6)*. Mixed valid/invalid datasets succeed (exit 0) and list the invalid ones.
- FR1c A UTF-8 byte-order mark at the start of the file is accepted *(P6)*.
- FR2 Malformed **file** → clear error + non-zero exit. A malformed **record** is listed (position, id if any, reason, raw data up to 400 characters, truncation marked) and never aborts the run or appears as a venue.
- FR3 Normalise every field into typed enums with explicit `Unknown`; the raw record is kept on every venue and the source text is quoted in the report ("Listing says", "Listing notes") *(P6)*.
- FR4 Preserve ids; every input record appears exactly once in the output.
- FR5 Hard checks with evidence; Fail and Unknown distinguishable in types and output.
- FR6 Duplicate detection → warnings only (ids linked, manual review); never merge/remove; **no attribute transfer**.
- FR7 Ranked output with score breakdown for Eligible; indicative scores, open questions and follow-up actions for Needs confirmation.
- FR8 Report sections: assumptions, **result with top picks** (Eligible and Needs confirmation kept apart) *(P6)*, eligible, needs confirmation, rejected, invalid records, data-quality report. Shared caveats (bare-number capacity, estimates are venue-only, flag-only accessibility, general availability) are stated once in the banner instead of per venue *(P6)*.
- FR9 Untrusted text is sanitised for display (control characters, escape sequences, line breaks, bidirectional overrides); the stored source record is never modified *(P6)*.

## 6. Non-functional

Deterministic (no HashMap iteration, clock or randomness; lists sorted by id). `cargo run` locally; `cargo test`, `cargo fmt --check` and `cargo clippy --all-targets --all-features -- -D warnings` clean. Dependency: `serde_json` only (records are parsed as `serde_json::Value`, so `serde` itself is not needed). Flat modules `models`, `normalize`, `filter`, `ranking`, `output`, `cli`, `format`; readable over clever. Output lines ≤ 92 characters.

## 7. Acceptance criteria

1. No Eligible venue has any `Fail` or `Unknown` hard check; no Needs-confirmation or Rejected venue appears in a recommended section or in the top picks.
2. v008 price parses to 7,900 (never 7.9); v003 `€4.200` → 4,200 per half-day, excl. VAT, **no total estimated**.
3. v027 (capacity 0) → Needs confirmation; its note "up to 150" is shown only as an unverified listing note, never as a capacity.
4. v029 (USD) has no EUR cost, earns no budget points, Needs confirmation.
5. v002 Rejected (breakouts stairs-only); v017 Rejected (seated 90); v020 never shown as accessible.
6. v004/v005, v009/v010, v023/v024 flagged for manual review; all six remain; v005 inherits nothing from v004.
7. v018 Rejected for being fully booked, mandatory-catering warning shown.
8. Default scope on the supplied data: **5 Eligible** (v009, v006, v012, v021, v014), **13 Needs confirmation**, **12 Rejected**; with `--catering-separate` 8 Eligible; with `--headcount 80` 7 Eligible.
9. Shuffling the input order leaves the whole report identical.
10. All 30 ids accounted for; the report has no control characters.
11. Negated, mixed or number-laden availability text, problem-describing Wi-Fi text, price ranges, distance units and seated ranges behave as specified in §2 and §4 *(P6)* (regression tests exist for every confirmed defect).

## 8. Out of scope

UI, API, DB, auth, AWS, live availability, currency conversion, travel-time lookups, booking/email, PDF, room-level accessibility data, parsing amounts from free-text notes, Dutch weekday names, multi-event support.

## 9. Assumptions

- A1 Event year/date **not confirmed**; March 2027 is a provisional reference from the dataset; mid-March/Thursday not pinned to a date.
- A2 Bare numeric `capacity` is the seated plenary capacity (configuration not stated; stated once in the banner).
- A3 Assumed VAT ceiling 21% — comparison aid only, not verified, not tax advice.
- A4 Budget €15,000 provisional, interpreted all-in by default.
- A5 Availability text without a year is read as 2027.
- A6 Listing data is unverified (dataset `source`); all claims are "per listing".
- A7 The region table for ranking (Utrecht Centraal / other Utrecht stations / Amsterdam & Eindhoven = far for the other half) is engineer-supplied, visible, and affects only ranking.
- A8 *(P6)* A one-day event: "per person per day" is read as a single day; a half-day price is never multiplied.
- A9 *(P6)* Walking time is only read as minutes; other distance units are not converted.
- A10 *(P6)* The stale-listing phrases above are the only ones recognised; unrecognised wording is not treated as stale and no stale year is invented.
