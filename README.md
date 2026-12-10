# venue-shortlist

A small Rust command-line tool that turns a messy venue file into an explainable shortlist for a company partner day.

It reads `data/venues.json` (30 venue records merged from a partner spreadsheet and scraped listings), cleans up the inconsistent fields, applies the client's must-have requirements, ranks the venues that qualify, and prints a plain-text report that says **why** each venue is recommended, needs a phone call, or was rejected. It never invents missing facts: unknown information stays unknown and is never treated as a pass or as a zero cost.

No UI, API, database or network access. One runtime dependency (`serde_json`).

## Prerequisites

- Rust and Cargo. Developed and tested with 1.100.1; use a current stable toolchain (older versions were not tried). Install with [rustup](https://rustup.rs).

## Build and run

Run everything from the repository root; the default input path is relative to the working directory.

```sh
cargo build                                   # optional: `cargo run` builds as needed
cargo run -- --input data/venues.json         # the supplied dataset (same as plain `cargo run`)
cargo run -- --help
```

The report goes to stdout, errors to stderr.

### Options

| Option | Meaning | Default |
|---|---|---|
| `--input <PATH>` (or `--input=PATH`) | Venue data file (JSON) | `data/venues.json` |
| `--headcount <N>` | Guests the **seated plenary** must hold; a positive whole number | `120` |
| `--catering-separate` | Assess the **venue cost only**, because catering has its own budget (see below) | all-in |
| `-h`, `--help` | Show usage and exit | |

Other arguments are rejected with a message and exit code 2. An option given twice is an error. The budget (€15,000) is not an option.

```sh
cargo run -- --headcount 80
cargo run -- --catering-separate
cargo run -- --input data/venues.json --headcount 80 --catering-separate
```

Exit codes: `0` success · `1` file or data problem (missing or unreadable file, invalid JSON, no `venues` array, empty array, or **every** record invalid) · `2` invalid command line.

## Default assumptions

These come from the client's message and were **not confirmed**; they are printed at the top of every report.

- **120 guests** (the client said "80, maybe 120"); the plenary must hold that many *seated*. Standing capacity never counts.
- **€15,000** provisional budget, read as **all-in** (venue and catering together).
- **March 2027**, Tuesday or Thursday (Thursday preferred). The year comes from the dataset, not from the client.
- **VAT:** where a quote excludes VAT, the high estimate adds an assumed 21% ceiling. It is a comparison aid, not tax advice.
- **Location:** near Utrecht Centraal or easy by train. Distance only affects ranking; there is no walking limit, and Amsterdam/Eindhoven venues are ranked lower, not rejected.
- A bare number in the capacity field is read as seated capacity (the report says so once).

## How venues are classified

Every valid record gets exactly one outcome. Seven hard checks each return Pass, Fail or Unknown: seated plenary capacity, at least 3 breakout rooms, wheelchair access across plenary **and** breakouts, Wi-Fi (not reported weak, and positively evidenced), a Tuesday or Thursday in March, train-connectivity information, and the budget.

| Outcome | Rule |
|---|---|
| **Eligible** | Every check passes. Ranked. |
| **Needs confirmation** | Nothing failed, but at least one important fact is unknown (for example a missing catering price, unknown accessibility, an unreadable price). Listed separately with the open questions and follow-up actions, and ranked on its own list with an *indicative* score. |
| **Rejected** | At least one check **confirmed a failure**. A failure always beats an unknown. Never scored or ranked; every failed requirement is listed. |

Ranking only orders venues that were not rejected and can never rescue a failed requirement. The 100-point score is: train connectivity and proximity 25, budget and price confidence 20, Wi-Fi 20, natural daylight 10, capacity fit 10, breakout rooms 10, preferred day (Thursday over Tuesday) 5. Unknown information earns no points; known-dark venues and poor Wi-Fi lose points. Ties are broken by budget position, then connectivity, then venue id, so the output is deterministic and independent of input order. The formulas are documented in the module docs of `src/ranking.rs`.

### All-in versus venue-only

- **All-in (default):** the €15,000 covers venue and catering. A venue is only Eligible when its total is established, so a venue with no catering price lands in *Needs confirmation* even if its rental alone fits.
- **`--catering-separate`:** only the venue cost is assessed, and the report says so everywhere ("VENUE-ONLY assessment"). It never claims the all-in budget is met, and catering warnings are kept. Note that a per-person package price may already include catering, so in this mode packages and rental-only prices are not strictly like-for-like.

In both modes a price range, a "from" price or a half-day price gives **no total** (it needs confirmation), a price in another currency is shown but never converted or compared with euros, and an unknown price is never zero.

## Invalid records and data quality

- A record that cannot be evaluated (not an object, no usable id, duplicate id) never stops the run and is never shown as a venue. It is listed under **INVALID RECORDS** with its position, id (if any), the reason and its raw data (capped at 400 characters, truncation marked).
- If **every** record is invalid the tool exits with code 1, but still prints that report.
- The **DATA QUALITY REPORT** accounts for every record (eligible + needs confirmation + rejected + invalid = input), flags possible duplicate listings for manual review (they are kept, not merged, and share no information), lists unknown values, stale listings ("Last updated 2023") and the readings the parser had to assume.
- Each venue block quotes the raw listing text ("Listing says", "Listing notes") apart from the tool's reading of it. Untrusted text is sanitised for the terminal; the source data is never modified. A UTF-8 byte-order mark at the start of the file is accepted.

## Tests and lint

```sh
cargo test
cargo fmt --check
cargo clippy --all-targets --all-features -- -D warnings
```

The tests are in `tests/` (normalisation, filtering, ranking, output, and CLI tests that run the compiled binary). The hand-derived outcome for all 30 supplied venues is pinned in them.

## Limitations

- **Availability is not a booking.** It means the listing says a Tuesday or Thursday in March is open. The exact date is always still to be confirmed.
- **Accessibility comes from the listing flag**, which has no room-level detail. Eligible venues are only "provisionally accessible"; access to every room must be verified. Notes saying the breakout rooms are stairs-only do reject a venue.
- **Ambiguous free text returns Unknown.** Negation ("not available"), mixed statements, ranges and unexplained numbers are not guessed, so some venues land in *Needs confirmation* that a person could read easily.
- **Keyword-based parsing cannot understand every wording.** It is tested on the supplied data and on known awkward variants, nothing more. Dutch weekday names are not read.
- **Foreign currencies are not converted.** There is no exchange-rate source in the data.
- Staleness is detected only from a few recognised phrases and the file's `exported_at` year; unrecognised wording is not treated as stale.
- Walking time is read only when given as plain minutes; train times to Amsterdam/Eindhoven are not in the dataset.
- Known smaller gaps are listed in `NOTES.md` and `.planning/PHASE_6_REVIEW.md`.

## Project layout

```
src/models.rs      data types (raw record kept on every venue, explicit Unknown values)
src/normalize.rs   parsing of the messy fields, duplicate and staleness detection
src/filter.rs      the seven hard checks and the three outcomes
src/ranking.rs     explainable 100-point score and deterministic ordering
src/output.rs      the text report            src/cli.rs   arguments, errors, program flow
src/format.rs      euro formatting, display sanitising
data/venues.json   the supplied dataset, unmodified
.planning/         requirements, decisions, design, state, dataset analysis, Phase 6 review
```

The planning documents were maintained by hand (the GSD harness was not installed).
