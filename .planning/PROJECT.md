# PROJECT: venue-shortlist

Take-home for Aplaniq (≈3 h budget): a small Rust CLI that reads `data/venues.json`, normalises messy venue data, applies the client's hard requirements, ranks survivors with an explainable score and prints a deterministic shortlist.

## Client brief (verbatim)

> Hi! We're planning our yearly partner day, probably mid-March, a Thursday would be ideal but Tuesday works too. We're about 80 people, maybe 120 if the partners bring colleagues, we'll know in January. Needs to be near Utrecht Centraal or at least easy by train, half our people come from Amsterdam and Eindhoven. Budget is around €15k all-in, although I think catering might be a separate budget, need to check. We need one big room for the plenary and 3–4 breakout rooms. Last year's venue was too dark and the wifi was terrible, so please nothing like that. Oh and a few people use a wheelchair. Can you send me some options this week?

## Goal
Small, correct, explainable, maintainable. Judgment over feature count.

## Deliverables (assignment)
NOTES.md (≤ 2 pages; spec & assumptions / product decisions / review), agent-driven Rust CLI + tests, committed planning artifacts, honest git history, one documented run command, `cargo test` passes.

## Constraints
No UI/API/auth/DB/AWS. Rust; the only dependency is `serde_json`. Human review allowed; hand edits documented. Dataset preserved unmodified (`data/venues.json`, SHA-256 `7a943c84…c3a52`).

## Process notes (honest record)
- Supplied path `/mnt/data/venues.json` did not exist; dataset taken from `~/Desktop/Aplaniq_Engineer_Assignment/aplaniq-engineer-assignment/venues.json` (byte-identical copy verified).
- GSD harness not installed → planning artifacts maintained by hand under `.planning/` (GSD **not** used).
- Rust toolchain not installed at start of Phase 0; installed by the user before Phase 4 (rustc/cargo 1.100.1).
- All code was written by the agent; no hand edits by the user. Phase 6 was an independent review of the finished CLI (`PHASE_6_REVIEW.md`); its confirmed defects were then fixed with regression tests (see DECISIONS "Phase 6 remediation").

## Key documents
REQUIREMENTS.md (v3) · DECISIONS.md · DESIGN.md · ROADMAP.md · STATE.md · PHASE_6_REVIEW.md · research/DATASET_ANALYSIS.md
