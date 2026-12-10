# Roadmap

| Phase | Scope | Gate |
|---|---|---|
| 0 | Environment, structure, dataset copy, git init | done |
| 1 | Requirements + dataset analysis | done (v2, revised after review 1) |
| 2 | Product/architecture decisions (DECISIONS.md) | done — approved with revisions (v2) |
| — | **Milestone commit: Phase 0–2 planning** | approved by user; made after doc update |
| 3 | Implementation design (module APIs, types) — `DESIGN.md` | **awaiting approval** (no code) |
| 4a | `models.rs` + `normalize.rs` + normalisation tests | `cargo test` green, diff reviewed |
| 4b | `filter.rs` + filtering tests | green, diff reviewed |
| 4c | `ranking.rs` + ranking tests | green, diff reviewed |
| 4d | `output.rs` + `main.rs` + CLI/error tests | green, output reviewed against the golden table in DATASET_ANALYSIS §8 |
| 5 | Remaining tests (malformed JSON, missing file, empty dataset, invalid record, duplicates, order-shuffle determinism) | green |
| 6 | Independent review; fix; record real findings for NOTES.md | |
| 7 | README.md, NOTES.md (≤ 2 pages, three sections) | |
| 8 | `cargo fmt --check`, `cargo test`, `cargo run -- --help`, `cargo run`; git inspection | |

Blocker for Phase 4: Rust toolchain (`rustc`/`cargo`) — **user will install it**; I will not install it.

Time budget: Phases 0–3 ≈ 1 h; 4–5 ≈ 1 h 30; 6–8 ≈ 30 min. Actual time tracked in STATE.md.
