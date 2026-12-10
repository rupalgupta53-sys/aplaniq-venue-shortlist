# Roadmap

| Phase | Scope | Gate |
|---|---|---|
| 0 | Environment, structure, dataset copy, git init | done |
| 1 | Requirements + dataset analysis | done (v2, revised after review 1) |
| 2 | Product/architecture decisions (DECISIONS.md) | done — approved with revisions (v2) |
| — | **Milestone commit: Phase 0–2 planning** | approved by user; made after doc update |
| 3 | Implementation design (module APIs, types) — `DESIGN.md` | done — approved with refinements |
| 4a | `models.rs` + `normalize.rs` + normalisation tests | **done** — 70 tests green, fmt/clippy clean; awaiting review |
| 4b | `filter.rs` + filtering tests | **done** — 135 tests green, fmt/clippy clean; awaiting review |
| 4c | `ranking.rs` + ranking tests | **done** — 182 tests green, fmt/clippy clean; awaiting review |
| 4d | `output.rs` + `main.rs` + CLI/error tests | **done** — 244 tests green, fmt/clippy (-D warnings) clean; awaiting review |
| 5 | Remaining tests (malformed JSON, missing file, empty dataset, invalid record, duplicates, order-shuffle determinism) | covered within 4a–4d (CLI, output and integration tests) |
| 6 | Independent review (`PHASE_6_REVIEW.md`: PASS WITH FIXES, 5 High / 11 Medium / 9 Low) | done |
| 6b | Remediation: P0 (D-01…D-07, D-10…D-12), P1 (D-08, D-09, D-13…D-16), D-19 rounding; regression tests for every confirmed defect | **done** — 316 tests green, fmt/clippy (-D warnings) clean; awaiting review. Deferred low items listed in DECISIONS |
| 7 | README.md, NOTES.md (≤ 2 pages, three sections) | |
| 8 | `cargo fmt --check`, `cargo test`, `cargo run -- --help`, `cargo run`; git inspection | |

Rust toolchain installed by the user (rustc/cargo 1.100.1).

Time budget: Phases 0–3 ≈ 1 h; 4–5 ≈ 1 h 30; 6–8 ≈ 30 min. Actual time tracked in STATE.md.
