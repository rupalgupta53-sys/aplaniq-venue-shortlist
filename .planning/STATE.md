# State

Last updated: 2026-12-10

## Phase status
- Phase 0: done · Phase 1: done (v2) · Phase 2: done (v2, approved with revisions)
- Milestone commit for Phases 0–2: see `git log`.
- Phase 3 (design): drafted in `.planning/DESIGN.md`, **awaiting user approval**. No business logic written.

## Review round 1 — user decisions applied
D1 seated-only capacity (unestablished → Needs confirmation) · D2 location ranking-only, no walk limit, Amsterdam/Eindhoven kept & penalised, unknown transport not good · D3 explicit pricing categories, per-component VAT, USD non-comparable, mandatory catering never ignored, total cost unestablished → Needs confirmation · D4 daylight soft with penalty · D5 exactly three outcomes · availability is general only; year/date unconfirmed (March 2027 provisional) · duplicates flagged (v004/5, v009/10, v023/24), no attribute transfer · v002/v017 accessibility across all required spaces.

## Environment (checked 2026-12-10)
- git 2.45.2 ✔ (identity configured) · `rustc`/`cargo` NOT installed — user installs · GSD NOT installed (planning docs hand-maintained; GSD not used) · dataset SHA-256 `7a943c84…fc4e3a52` identical to supplied file.

## Open items for user
1. `--catering-separate` scope switch (yes/no)?
2. Bare numeric capacity = seated (assumption A2).
3. Stale rows (v010, v030): warning only, or Needs confirmation?

## Time log (actual, approximate)
- Session start ≈ 13:06. Phases 0–2 first draft ≈ 13:45; review-1 revisions + Phase 3 design ≈ +40 min. (Final figure goes in NOTES.md.)

## Manual/human edits
None to code (no code yet).
