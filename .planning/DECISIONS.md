# Product & architecture decisions

Status: **v2 — approved with revisions (2026-12-10).** Revisions marked ⟳.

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
- **Consequence to review:** under default all-in scope, catering-excluded venues (v001, v023, v026, …) are Needs confirmation because no catering amount is structured. A `--catering-separate` scope switch is proposed but **not approved/implemented**.
- **v029 non-comparable:** priced USD 110 pp excl. VAT; the dataset provides no exchange rate or date, and rates move; converting would insert an invented number into a €15k decision. So no EUR cost, 0 budget points, Needs confirmation.

## D4 — Daylight (soft) ⟳
Ranking only. Yes 15, partial 7, unknown 0 (stays "unknown", no credit), **known no −10** (significant penalty). Never a hard check, never converts unknown to a value.

## D5 — Outcome classification ⟳
Exactly three: Eligible / Needs confirmation / Rejected (definitions in REQUIREMENTS §1). Separate output sections; reasons for every non-Eligible venue. Needs-confirmation venues carry an *indicative* score for the planner's call order; they are never interleaved with Eligible venues.

## D6 — Availability ⟳
Parse to `Open / OpenQualified(note) / Unavailable / Unknown`; need Tue or Thu in March. General availability ≠ availability on the exact date (no date chosen): passes H5 but every output line says "date to be confirmed with venue". Explicit date lists (v009, v026) are shown. Year assumed 2027 (A1/A5), documented as provisional.

## D7 — Duplicates ⟳
Detect on normalised station + normalised core name (strip articles, `Utrecht`, `CS`, parentheses, subtitle after `—`; token-subset match). Result: `possible_duplicate_of` warnings. Expected clusters: v004/v005, v009/v010, v023/v024 — **flagged for manual review**, all kept, each evaluated on its own data. **No attribute transfer.** v005: warning reads "possible duplicate of v004, which reports `complaints reported` Wi-Fi and no plenary windows; v005's own Wi-Fi/daylight are unknown — verify; nothing inferred". v005 stays Needs confirmation on its own unknowns.

## D8 — Accessibility ⟳
`Confirmed / Failed / Partial / Unknown`; must hold for **all** required spaces (plenary + breakouts). v002: "ground floor only" + notes "breakouts on 1st floor (stairs only)" → Failed. v017: lift to 1st, breakouts on 2nd → Partial (not confirmed). Unknown never displays as accessible; wording is "not confirmed accessible".

## D9 — Wi-Fi
`Strong / Adequate / Unclear / Poor`. Poor (`weak`, `complaints reported`) → Fail. Unclear (null, `guest wifi`, `fair`, `4G backup only in casemates` – main rooms undescribed) → Unknown. Unclear never scores. "fiber" accepted as adequate evidence (limitation).

## D10 — Ranking determinism ⟳
Table in REQUIREMENTS §3; ties: score ↓, high cost ↑ (unknown last), id ↑. Hard failures can't be compensated: ranking function only accepts Eligible (and Needs-confirmation for indicative scoring) — Rejected venues are not scorable by type.

## D11 — Architecture
Flat modules: models → normalize → filter → ranking → output → main. Raw serde structs hold messy fields as `serde_json::Value` so no record fails deserialisation. `AppError` enum, no anyhow/thiserror. Hand-parsed args; no clap/regex/chrono.

## Open items for next review (do not block Phase 3 design)
1. `--catering-separate` scope switch: yes/no?
2. Bare numeric capacity = seated (A2): confirm.
3. Stale rows (v010 "2025 rate", v030 "last updated 2023"): warning only (current proposal) or Needs confirmation?
