# Phase 6 — Independent code review of `venue-shortlist`

Reviewed: 2026-12-10, after Phase 4d. Reviewer stance: skeptical; passing tests were not taken as evidence of correctness.
No project file other than this document was created or changed. No version-control command was run.

How findings were verified: every defect below was **reproduced by running the compiled binary** (`target/debug/venue-shortlist --input <file>`) on a small scratch dataset, then traced to the cited code. Scratch inputs lived outside the repository. "Confirmed" means reproduced; "Risk" means reasoned from the code or the design but not shown to produce a wrong result on a realistic input.

---

## 1. Executive verdict: **PASS WITH FIXES**

- **No Critical defect.** On the 30 supplied records I found nothing that changes any outcome: the hand-derived outcome table, the 244 tests and the fuzz run (below) all agree, and every record is accounted for exactly once.
- **Five High defects**, all in free-text parsing, all of the same kind: a keyword parser returns a confident `Pass` or `Fail` where the text is negated, qualified or ambiguous. They produce *wrong Eligible* (negated availability, "unstable" Wi-Fi, price ranges read as a single low figure) and *wrong Rejected* (a stray number or a positive remark read as a failure). None is triggered by the supplied data, but the assignment explicitly warns about free-text availability and prices, and the live session may use other data.
- The architecture is sound and worth keeping (section 6). The fixes are small, local and share one principle: **when text contains negation, a range, a qualifier or digits the parser did not consume, return Unknown instead of Pass/Fail.**
- Deliverables still missing (NOTES.md, README.md), the time budget and the commit history are compliance risks that the remediation plan has to be sized around (section 2).

---

## 2. Assignment compliance

| Requirement (assignment PDF / master brief) | Status | Evidence |
|---|---|---|
| Rust CLI reads `venues.json`, cleans, filters on hard requirements, prints a ranked shortlist | Met | `cargo run` prints the report; 30/30 records accounted for |
| Normalises messy fields without silently inventing facts | **Mostly met** | Dutch thousands, USD, half-day, catering conflicts, unknown ≠ 0 are handled. **Exceptions:** price ranges (D-05), walk-time units (D-06), "N-M seated" capacity (D-07) are silently read as exact figures |
| Hard requirements separate from ranking | Met | `filter.rs` never reads scores; `ranking::score` returns `None` for Rejected; separate lists |
| Eligible / Needs confirmation / Rejected applied consistently | Met for the data; **see D-01…D-04** for text that is mis-classified | `classify` is the single decision point; Fail > Unknown > Pass tested |
| Explainable to a non-technical client | **Partly met** | Evidence and score breakdown are present, but the report is 728–849 lines, jargon-heavy ("assumed ceiling", "provisionally seated"), has no plain top-picks summary, and hides the raw listing text behind its own interpretation (D-08, D-16) |
| `cargo test` passes; one documented run command | Test: met (244 pass). Documented command: **README missing**. Default input is relative to the working directory (D-25) | |
| NOTES.md, ≤ 2 pages, three sections | **Not started** | Phase 7 |
| Commit agent artifacts, honest history incl. dead ends | **At risk** | Last known state: one commit (Phase 0–2); 4a–4d uncommitted. Dead ends are recorded in `DECISIONS.md` but not yet in history. Not re-verified here (no git commands run) |
| Planning artifacts readable by the reviewers | **Partly** | Several `.planning/` documents contradict the final code (D-15) |
| ≤ 3 hours | **At risk** | Project directory created 13:06; clock read 15:57 when this review began (≈ 2 h 51 min wall-clock, which includes waiting for review turns). NOTES.md must state the real figure |
| ≤ 3 questions to Joa | Not drafted | Candidates exist in `DECISIONS.md`; belongs in NOTES.md |
| No UI/API/DB/auth/AWS | Met | |
| Hand edits documented | Met | None made; all code agent-written |

---

## 3. Confirmed defects

Severity per the brief: Critical = materially wrong recommendation or data corruption; High = breaks a core requirement or misleads the client; Medium = important edge case, reliability or usability; Low = minor.

### High

#### D-01 — Negated availability is reported as open (wrong *Eligible*)
- **Where:** `src/normalize.rs`, `parse_availability` (lines 808–928). Weekday tokens are collected at 873–883 with no negation handling.
- **Repro:** `"availability": "No Tuesday or Thursday available in March"` and `"Tuesdays and Thursdays are not available in March"`.
- **Actual:** venue is **ELIGIBLE**; report says "listed as open on Tuesday and Thursday in March 2027".
- **Why wrong:** states the opposite of the listing and recommends a venue the listing says is unavailable. The raw text is not shown (D-08), so a reader cannot notice.
- **Fix:** if the text contains a negation cue (`no`, `not`, `n't`, `unavailable`, `closed`, `sold out`, `full`, `booked`) alongside a weekday or "available", return `Unknown("availability text is negated or ambiguous: '…'")`.

#### D-02 — Stray numbers are read as March dates (wrong *Rejected* / inverted preference)
- **Where:** `parse_availability`, lines 865–871 (`explicit_dates` = every 1–31 number when the text names March and has no "week").
- **Repro:** `"Tue/Thu in March, 3 slots left"` → **REJECTED** ("no Tuesday or Thursday listed"; 3 March 2027 is a Wednesday). `"Tue/Thu in March, 10 days notice"` → REJECTED. `"Thursdays in March (1 per month)"` → REJECTED. `"Thursdays in March, max 2 events per day"` → ELIGIBLE but shown as **"Tuesday only"** (2 March 2027 is a Tuesday), which also lowers the preferred-day score.
- **Why wrong:** a confirmed hard failure (or a flipped weekday) derived from an unrelated number.
- **Fix:** treat a number as a date only when it is adjacent to a weekday name or the month ("Tue 9", "9 March", "March 9"). Otherwise ignore it for date logic and attach the text as a qualifier. When digits remain unexplained, return `Unknown`.

#### D-03 — "Fully booked" without "except" is a hard failure even when March is described as open
- **Where:** `parse_availability`, lines 840–848.
- **Repro:** `"Fully booked in February; March open Tue/Thu"` → **REJECTED** ("not available in March: fully booked").
- **Why wrong:** a booking statement about another month becomes a confirmed March failure because "march" appears anywhere in the text.
- **Fix:** return `Unavailable` only if "fully booked" is the only availability claim (no weekday or "open"/"available" token); otherwise `Unknown`.

#### D-04 — Wi-Fi: negative wording is missed (wrong *Eligible*) and positive wording is read as a failure (wrong *Rejected*)
- **Where:** `classify_wifi`, `src/normalize.rs` lines 675–748; negative vocabulary is only `weak|poor|terrible|unreliable|bad` plus `complaint` (line 701 and neighbours); no negation handling.
- **Repro (actual outcome):**
  - `"fiber but unstable"` → **ELIGIBLE**, "Wi-Fi evidence is positive (medium confidence)".
  - `"fiber, not reliable"` → **ELIGIBLE**, positive.
  - `"fiber, no complaints"` → **REJECTED** ("Wi-Fi reported weak or unreliable").
  - `"fiber, not bad"` → REJECTED. `"fiber (complaints resolved in 2026)"` → REJECTED.
- **Why wrong:** the client's explicit complaint was bad Wi-Fi. A listing that *says* the Wi-Fi is unstable is recommended; a listing that says "no complaints" is thrown out.
- **Fix:** extend the problem vocabulary (`unstable`, `slow`, `spotty`, `patchy`, `drops`, `dropouts`, `congested`, `unreliable`, `not reliable`); if a problem word co-occurs with a negation or resolution cue (`no`, `not`, `without`, `resolved`, `fixed`), return `Unclear` (→ Needs confirmation), never Poor and never Acceptable.

#### D-05 — Price ranges and qualifiers collapse silently to the first number
- **Where:** `parse_amount` (348–390), used by `amount_of` (410–416) and `parse_price_text` (492–521). Only the first numeric token is read; nothing records that a range or qualifier was dropped.
- **Repro:** `{"type":"per_person","amount":"59-65",…}`, `"amount":"from 59"`, `"€59-65 per person incl. BTW"` → all **ELIGIBLE** with "Quoted price: €59 per person" and "total event cost up to €7,080". The upper bound (€7,800) is never shown.
- **Why wrong:** an optimistic, precise figure is invented from a range, with no assumption recorded and wording ("total event cost up to") that implies certainty. This is exactly the "do not silently invent" rule.
- **Fix:** if the text around the number contains a range separator, `from`, `vanaf`, `ca.`, `approx`, `tot`/`to` with a second number, return `Charge::Unknown("price is a range or approximate: '…'")` (simplest), or carry a low/high pair through `estimate_cost`.

### Medium

#### D-06 — Walk-time units and ranges are ignored
- **Where:** `parse_location`, `src/normalize.rs` lines 954–959 (first number in any string becomes minutes).
- **Repro:** `"walk_minutes": "2 km"` → "2 min walk (25/25 pts)"; `"1.5 km"` → 1 min; `"5 min by bike"` → 5 min walk; `"10-15 min"` → 10 min.
- **Why wrong:** a 2 km distance is scored as the best possible connectivity.
- **Fix:** accept only a plain number or `N min(ute)s` (with optional `~`/`about`); anything with `km`, `m`, `bike`, `car`, a range or a decimal becomes `Walk::Unknown`.

#### D-07 — "N-M seated" capacity is read as N (false *Rejected*), inconsistent with "N-M"
- **Where:** `parse_capacity_text`, lines 262–287 (takes `numbers_in(part).first()`).
- **Repro:** `"80-120 seated"` → **REJECTED** ("capacity 80 is below the required 120"); the same range without the word "seated" correctly gives Needs confirmation ("straddles").
- **Why wrong:** the upper bound is discarded and a confirmed failure is invented. Also `"seated 90 - 130 standing"` reads 90 as *standing* and leaves seated unknown.
- **Fix:** inside the layout branch, parse a range per part into `Known{min,max}`; if a part has two numbers and no range separator, return Unknown.

#### D-08 — The raw listing text is mostly invisible, and venue notes are never shown
- **Where:** `src/output.rs` (`eligible_section` ~197–230, `review_section` ~231–266, `capacity_lines` 370+). Raw values are printed only for capacity, breakouts and unusable prices.
- **Repro:** run the default report. For v014 (raw availability `"Tue/Thu in March"`, Wi-Fi `"fiber"`) neither raw string appears. v027's note "website says 'up to 150'" — the main clue for its follow-up — appears **0 times**; v005's note "Scraped from listing site." appears 0 times.
- **Why wrong:** the reader cannot compare the interpretation with the source, which is how D-01…D-05 would be caught by eye; it also contradicts "preserve source evidence".
- **Fix:** add a `Listing:` suffix (the raw value, quoted) to the Wi-Fi, availability, accessibility and daylight lines, and print `notes` for Needs-confirmation venues.

#### D-09 — Staleness detection is narrow and silently disabled without `exported_at`
- **Where:** `detect_staleness`, lines 993–1017 (two literal phrases: "rate from", "last updated"); reference year from `exported_at` in `parse_dataset` (line 54+).
- **Repro:** with `exported_at` 2026: `"Prices valid until 2024."`, `"Price list 2023"`, `"Updated: 2023-05"` → **ELIGIBLE**, no warning. With `exported_at` omitted, `"Rate from 2019 partner sheet."` → ELIGIBLE, no stale warning.
- **Why wrong:** expired prices are treated as current; the data-quality report says nothing.
- **Fix:** treat a 20xx year in the notes, near `price|rate|tarief|valid|updated|list`, that is earlier than the reference year as stale; when `exported_at` is missing, add a data-quality note "staleness cannot be assessed".

#### D-10 — Untrusted text is written to the terminal verbatim (escape sequences)
- **Where:** `src/output.rs`, `push_wrapped` (lines 46–70) splits on whitespace only.
- **Repro:** `"name": "Evil\u001b[2JHall"` → the ESC byte is present in stdout.
- **Why wrong:** the data is partner/scraped content; control sequences can clear the screen, retitle the terminal or hide text in a report people act on.
- **Fix:** replace `char::is_control` (except `\n`/`\t`) in every user-derived string before wrapping, e.g. with `�` or an escaped form.

#### D-11 — A UTF-8 byte-order mark makes valid JSON fail with an unhelpful message
- **Where:** `cli.rs` `load_dataset` (207–216) → `normalize::parse_dataset`.
- **Repro:** file starting with `EF BB BF` → `error: …: input is not valid JSON: expected value at line 1 column 1`.
- **Why wrong:** the data is described as a merged *spreadsheet* export; BOMs are common from Excel/Notepad. The message does not hint at the cause.
- **Fix:** strip a leading `\u{feff}` before parsing (one line).

#### D-12 — A dataset containing only invalid records exits 0
- **Where:** `cli.rs` `run`/`execute` (225–237); `parse_dataset` only errors on an empty array.
- **Repro:** `{"venues":[42,{"name":"x"},null]}` → exit 0, "0 eligible, 0 need confirmation, 0 rejected, 3 invalid record(s)".
- **Recommendation (decision requested in the brief): return non-zero.** No shortlist can be produced, which is the same situation as an empty array (already exit 1); a script cannot tell success from "nothing usable". Keep mixed valid/invalid datasets at exit 0.
- **Fix:** new `AppError::NoUsableVenues` when `dataset.venues.is_empty()`; message lists the invalid records (position, reason) on stderr; exit 1.

#### D-13 — Integer-valued floats (`130.0`) are treated as unreadable
- **Where:** `parse_capacity` (`n.as_u64()`, ~line 221), `parse_breakouts` (312+), `parse_location` walk (946–953).
- **Repro (raw JSON text):** `"capacity": 130.0`, `"breakout_rooms": 4.0`, `"walk_minutes": 5.0` → each moves an otherwise perfect venue to **NEEDS CONFIRMATION** with "not a whole number"/"walk time not stated".
- **Why wrong:** spreadsheet/pandas exports commonly emit `130.0` for integer columns with blanks. Safe direction (nothing is invented) but real facts are lost.
- **Fix:** accept an `f64` with zero fractional part (`n.as_f64().filter(|f| f.fract() == 0.0 && *f >= 0.0)`).

#### D-14 — Currency spellings other than "EUR" are treated as foreign
- **Where:** `currency_from_code` (392–397).
- **Repro:** `"currency": "€"`, `"euro"`, `"EURO"`, `"Euros"` → Needs confirmation, "priced in €: the dataset has no exchange rate".
- **Why wrong:** misleading reason; euros are euros.
- **Fix:** map `€`, `EUR`, `EURO`, `EUROS` (case-insensitive) to `Currency::Eur`.

#### D-15 — Planning documents contradict the final code
- **Where / evidence (grep):** `REQUIREMENTS.md` §3 lists weights 25/20/15/15/10/10/5 (code: 25/20/20/10/10/10/5; formulas differ); `REQUIREMENTS.md` FR1 line 72, `DESIGN.md` line 81 and `DECISIONS.md` line 56 list `--budget` (removed); `research/DATASET_ANALYSIS.md` §8 shows "Eligible (6)" including v030 (now Needs confirmation) and the earlier Wi-Fi tiers; REQUIREMENTS H4 still says Strong/Adequate pass.
- **Why wrong:** `.planning/` is a deliverable the assignment says will be read. A reader following it gets the wrong rules.
- **Fix:** update the four documents (or mark the superseded sections and point to `ranking.rs` module docs and `DECISIONS.md` "Final decisions").

#### D-16 — The report is long and repetitive enough to hurt a non-technical reader
- **Measured on the default run (728 lines):** NEEDS CONFIRMATION is 393 lines (54%); ELIGIBLE averages 34.8 lines per venue, NC 29.0; 149 lines are "+/−/?" recap bullets that restate fields printed just above (Wi-Fi, day, capacity, breakouts); "capacity configuration not stated" appears 27 times; "not a total event cost" 16 times; the accessibility caveat 5 times.
- **Assessment:** not a correctness bug, but it materially harms the client-facing goal. The answer (5 venues) is buried; there is no plain-language summary; terms like "assumed ceiling" and "provisionally seated" need translation.
- **Fix (no new flag):** (a) a 6–10 line "Top picks" summary under RESULT (name, score, price range, 1-line caveat); (b) drop the "+" recap bullets and keep "Score:" plus the "−" and "?" bullets; (c) show the bare-number capacity caveat once, in the banner, not 27 times; (d) in NC blocks drop positives, keep open questions and follow-ups. Estimated saving ≈ 250 lines (≈ 35%) without losing any evidence.

### Low

#### D-17 — Stdout write failures are ignored
- **Where:** `src/main.rs` line 11 (`let _ = …write_all(…)`).
- **Repro:** run with stdout redirected to `/dev/full` → exit 0, no message.
- **Fix:** ignore only `ErrorKind::BrokenPipe`; otherwise print an error and exit 1.

#### D-18 — Station names are matched case- and spelling-sensitively
- **Where:** `normalize_station` (933–941) and `parse_location` line 968 (`name == "Utrecht Centraal"`).
- **Repro:** `"Utrecht Central"`, `"Utrecht C.S."`, `"utrecht centraal"` → classed "other Utrecht station" (−6 points) and **not** flagged as duplicates of the same venue listed with "Utrecht Centraal".
- **Fix:** case-insensitive comparison; map `central`, `c.s.`, `cs`, `centraal station`.

#### D-19 — Whole-euro rounding produces a self-contradictory message near the budget
- **Where:** `format::eur` via `filter::money` (`filter.rs` line 14; `check_budget` 426–431).
- **Repro:** per-day price 15000.40 incl. VAT, catering included → "venue cost of at least €15,000 (as quoted) exceeds the provisional €15,000 budget". At 15000.60 it reads "€15,001 … €15,000".
- **Assessment:** real but narrow (only costs within €0.50 above the budget; needs cent-level prices or VAT products). Worth fixing because it is a three-line change: use `eur_exact` in `Fail` messages, or when the two rounded figures are equal.

#### D-20 — Daylight vocabulary misses the client's own complaint
- **Where:** `classify_daylight` (769–790).
- **Repro:** `"yes, but dark"` → Yes (10/10 pts). `"dark"`, `"windowless"`, `"no natural light"` → Unknown (0 pts, no penalty) although the client said "last year's venue was too dark".
- **Fix:** add `dark`, `windowless`, `no natural`, `no daylight` → No; a `yes … but/except` → Partial.

#### D-21 — Accessibility flag text: "stairs only" is honoured only in the notes; plain positives are over-cautious
- **Where:** `parse_accessibility` (619–673).
- **Repro:** flag `"yes, but breakouts are stairs only"` → Needs confirmation (should be Rejected under the stairs-only rule); `"yes, fully accessible"`, `"wheelchair accessible"`, `"Y"` → Needs confirmation (safe direction, but loses a clear positive).
- **Fix:** run the same stairs-only/breakout detection on the flag text; accept `starts_with("yes")` with no qualifier words as Confirmed.

#### D-22 — Catering keyword `extra`/`separate` creates false conflicts
- **Where:** `SEPARATE_CATERING_WORDS`, `parse_catering` (525–545).
- **Repro:** flag true + notes `"Catering included, no extra cost."` → Needs confirmation ("contradictory"). Safe direction, but noisy.
- **Fix:** ignore a keyword preceded by `no`/`without`.

#### D-23 — Follow-up list drops the catering question when the price is stale; one fallback is unreachable
- **Where:** `output.rs` `budget_follow_up` (601–638) returns on the stale branch first; `follow_ups` line 595–597 fallback ("Confirm daylight…") can never run because every Needs-confirmation venue has ≥ 1 open check.
- **Repro:** notes `"Rate from 2025…"` + catering not included → only "Request a current price", no request for a catering quote.
- **Fix:** let `budget_follow_up` return a list, or combine the sentences; delete the dead fallback.

#### D-24 — Test hygiene
- `tests/output_tests.rs` ~lines 237–256: placeholder needle `"1. "` is skipped via `continue` (dead code).
- `tests/cli_tests.rs` line 241: the permission-denied test `return`s silently when run as root, so it reports "passed" without testing anything.
- `tests/ranking_tests.rs` ~line 592: tie-break tests force equal totals by mutating `Ranked.total`, i.e. they test `compare` on a state the ranker cannot produce.
- **Fix:** delete the dead needle; mark the permission test `#[ignore]`-style or print a visible skip; build real ties from inputs where possible.

#### D-25 — `--input` consumes the next token even when it looks like an option; default path is cwd-relative
- **Where:** `cli.rs` `parse_args` (166–174, 183–190).
- **Repro:** `--input --headcount 80` → "unknown argument '80'" (confusing). Running the binary from `/tmp` with no arguments → "input file not found: data/venues.json".
- **Fix:** reject a value starting with `--`; document "run from the repository root" in README.

---

## 4. Potential risks and limitations (not confirmed defects)

| # | Risk | Why it matters / mitigation |
|---|---|---|
| R-1 | **Keyword-based free-text parsing is the dominant correctness risk.** Every wrong `Fail` loses a venue; every wrong `Pass` misleads the client (D-01…D-05, D-20, D-21). | Adopt the "ambiguity → Unknown" rule for all parsers and keep a regression corpus of odd phrasings. |
| R-2 | **Venue-only mode compares bases that differ.** In `--catering-separate`, a per-person package that includes catering (e.g. v006) is scored on the same budget scale as a rental-only venue (v001). The package price over-states the venue-only cost (safe direction) but the ranking mixes two bases. | Mark "includes catering" in ranking lines, or note it in the scope banner. Design trade-off, labelled. |
| R-3 | **"Total event cost" wording** (`filter.rs` 451–456, report) for a package price assumes the package covers everything; AV, extra drinks, service fees are unknown. | Consider "package price" instead of "total event cost". |
| R-4 | **Needs-confirmation scores can exceed Eligible scores** (all-in default: v001 83, v023 80 vs top Eligible v009 80). Labels say "indicative", but a skimming client may read v001 as #1. | Different presentation (e.g. no score shown, or rank-only within the list). |
| R-5 | **Accessibility rests on a bare flag for 100% of Eligible venues** and the "all required spaces" requirement cannot be confirmed from this data. Caveat is printed per venue; there is no single "confirm before booking" checklist for Eligible venues. | Add a short common checklist under ELIGIBLE (access, exact date, Wi-Fi spec). |
| R-6 | **Availability is general March only**; the mid-March/Thursday wish is only a day-score. Acceptable and honestly labelled ("exact date to be confirmed" on every Pass; banner says so). Risk is the word "Eligible". | Section subtitle could say "date to be confirmed". |
| R-7 | **Bare numeric capacity = seated** for 27/30 venues (approved assumption A2). | Already surfaced; fix the 27× repetition (D-16). |
| R-8 | **Duplicate detection** (same station + name subset): false positives possible for short shared names ("Studio" vs "Studio Wilhelmina"); false negatives from station spelling (D-18). Output is a warning only, so impact is low. | Acceptable. |
| R-9 | **Location tiers and walk penalties** are judgment constants (Amsterdam/Eindhoven = far; buckets of 5 min). Disclosed in the banner. | Acceptable; keep in NOTES. |
| R-10 | **One-day event assumed**: "per person per day" is read as a single day. Matches the brief ("partner day"). | Mention in NOTES. |
| R-11 | **Time and history**: wall-clock is at the 3-hour mark with README, NOTES and commits outstanding. | Size remediation (section 7); record real time in NOTES. |
| R-12 | **Deliberate-breakage checks have limits.** They were hand-picked by the author (≈ 27 mutants over four phases, no mutation tool), show that *those* rules are guarded, and cannot show that a rule is *missing* — which is exactly what D-01…D-05 are. One attempted mutant was only a compile error and counts for nothing. | Treat as a smoke test, not coverage evidence. `cargo-mutants` would be the systematic tool if the user wants to install it. |

---

## 5. Test coverage gaps and proposed tests

Verified positives first: the integration tests do run the compiled binary (8 tests via `CARGO_BIN_EXE_venue-shortlist`: help, bad arguments, missing file, bad JSON, defaults, all options, determinism). Weaknesses: output tests assert exact English sentences (119 `contains("…")` calls in `output_tests.rs`), so wording changes break them without behaviour changing; real-dataset rankings pin numbers produced by the implementation (checked by hand only for the first nine).

| Gap | Proposed test |
|---|---|
| Negated availability (D-01) | `availability_with_negation_is_unknown`: for `"No Tuesday or Thursday available in March"`, `"Tuesdays and Thursdays are not available in March"`, `"Not available in March 2027"` → `Availability::Unknown`, outcome ≠ Eligible |
| Numbers that are not dates (D-02) | `numbers_that_are_not_dates_do_not_change_the_weekdays`: `"Tue/Thu in March, 3 slots left"`, `"…, 10 days notice"`, `"Thursdays in March, max 2 events per day"` → Open with the stated weekdays, not Unavailable, not Tuesday-only |
| "Fully booked" for another month (D-03) | `fully_booked_elsewhere_is_not_a_march_failure` |
| Wi-Fi negation/vocabulary (D-04) | table test: `"fiber but unstable"`, `"fiber, not reliable"`, `"slow"`, `"spotty"` → Poor or Unclear (never Acceptable); `"fiber, no complaints"`, `"not bad"`, `"complaints resolved"` → Unclear (never Poor) |
| Price ranges (D-05) | `price_ranges_and_qualifiers_are_not_exact_prices`: `"59-65"`, `"from 59"`, `"€59-65 per person"`, `"ca. €59"` → `Charge::Unknown` (or range), venue not Eligible |
| Walk units (D-06) | `"2 km"`, `"1.5 km"`, `"5 min by bike"`, `"10-15 min"` → `Walk::Unknown`; `"~10 min"`, `"about 7 minutes"` still parsed |
| Seated range (D-07) | `"80-120 seated"` → `Known{80,120}` → Needs confirmation (not Rejected) at 120 |
| Raw text visibility (D-08) | report for v014 contains the raw `"Tue/Thu in March"` and v027 report contains `up to 150` |
| Staleness variants (D-09) | `"Prices valid until 2024"`, `"Price list 2023"` → stale; missing `exported_at` → data-quality note |
| Control characters (D-10) | name with `\x1b[2J` → no `\x1b` in the report |
| BOM (D-11) | file with BOM parses |
| All-invalid exit code (D-12) | binary test: all-invalid file → exit 1 and message lists the invalid records; mixed file → exit 0 |
| Float integers (D-13) | `130.0`, `4.0`, `5.0` accepted; `130.5` stays unknown |
| Currency spellings (D-14) | `"€"`, `"euro"`, `"EURO"` → EUR |
| Rounding (D-19) | 15000.40 per-day → message does not show equal "€15,000 … €15,000" |
| Interactions never tested together | (a) stale price + `--catering-separate` + ranking order; (b) `--headcount` ≠ 120 together with a per-person minimum spend; (c) stale availability + unknown Wi-Fi + duplicate in the same venue (all warnings and follow-ups present exactly once); (d) headcount 1 and `u32::MAX` produce a report (the fuzz did; add one fixed test) |
| `--input` token handling (D-25) | `--input --headcount 80` gives a clear message |
| Permission test (D-24) | make the root-skip visible |

---

## 6. Positive findings worth preserving

- **Type-driven separation of concerns.** `ranking::score` returns `None` for Rejected; `Eligible` and `NeedsConfirmation` are ranked in separate lists; `classify` is the only place that turns checks into an outcome. A high score cannot override a failure by construction.
- **Record-level isolation.** File problems (`DatasetError`) are distinct from record problems (`Dataset::invalid`); invalid records are listed with position, id, reason and raw data (truncation is marked "… (N more characters)"); duplicate ids are kept as invalid rather than overwritten. **Verified by fuzz:** 24 runs (6 batches × 4 CLI modes, 150 hostile records each: wrong types, 5,000-character strings, `1e308`, NUL bytes, emoji, nested objects) → **0 panics, 0 non-zero exits, and every record accounted for exactly once.**
- **Conservative handling of unknowns.** Unknown price ≠ 0, USD never converted, half-day price never multiplied, mandatory catering and contradicting notes handled, stale facts downgrade only the checks they affect, duplicates flagged without attribute transfer (v005 is pointed at v004 but inherits nothing).
- **Determinism.** Total-order tie-break (score → budget standing → cost → connectivity → id), id-sorted data-quality lists, tests that shuffle the input file and the venue list, identical output across runs.
- **Headcount is a single source of truth.** `120` appears once (`Requirements::default()`); it reaches the capacity check, explanations, price estimates, capacity score and banner (confirmed by grep and by the headcount tests).
- **`--catering-separate` is labelled everywhere.** The banner, every budget line and the filter evidence say "venue-only"; no string claims the all-in budget is met (tested).
- **Explanations.** Evidence strings on every check, per-factor points with established/unknown basis, `why_ranked_above`, and honest caveats ("provisionally accessible", "exact date to be confirmed").
- **Hygiene.** One runtime dependency (`serde_json`), `clippy -D warnings` clean, no `unsafe`, no `unwrap` on data paths, clear usage/IO/data error messages with distinct exit codes (0/1/2).

---

## 7. Prioritised remediation plan

Size is estimated for an experienced developer driving the agent; the time budget is already spent, so only P0 and P1 are recommended before the documentation phase.

**P0 — correctness of confident outputs (≈ 45–60 min incl. tests)**
1. D-01, D-02, D-03: availability — negation, number-as-date, "fully booked" scope → `Unknown` on ambiguity.
2. D-04: Wi-Fi vocabulary and negation → `Unclear` on ambiguity.
3. D-05: price ranges/qualifiers → `Charge::Unknown`.
4. D-06, D-07: walk units, "N-M seated".
5. D-12: all-invalid → exit 1.
6. D-10, D-11: control characters, BOM (one-liners).

**P1 — explainability and deliverable consistency (≈ 30–40 min)**
7. D-08: show raw listing text and notes.
8. D-09: widen staleness + missing-`exported_at` note.
9. D-13, D-14: float integers, currency spellings.
10. D-15: bring `.planning/` documents in line with the code.
11. D-16(a,c): top-picks summary and single capacity caveat (the least invasive length reduction).

**P2 — polish (if time remains)**
12. D-16(b,d), D-19, D-17, D-18, D-20…D-25, R-2/R-4 wording, test hygiene.

**After fixes:** rerun fmt/test/clippy and the four `cargo run` commands; then Phase 7 (README, NOTES with the real time, ≤ 3 questions for Joa and the real list of issues found in agent output — this review's confirmed defects are genuine material for the "Review" section), and commit each phase honestly.

---

## 8. Remediation status (added 2026-12-10, after the fixes; the findings above are unchanged)

| Finding | Status | Where tested |
|---|---|---|
| D-01, D-02, D-03 availability | Fixed: ambiguity → Unknown; numbers are dates only next to a weekday or the month; booking status read only when it is the whole statement; weekday ranges other than Mon-Fri → Unknown | `normalization_tests` (negation, numbers, booking, ranges), `filtering_tests` (outcomes) |
| D-04 Wi-Fi | Fixed: per-clause negation scope, extended problem vocabulary, resolved/past problems → Unclear | `normalization_tests`, `filtering_tests`, `ranking_tests` |
| D-05 price ranges | Fixed: ranges, "from"/approximate prices and several prices → unusable price (Unknown, quoted) | `normalization_tests`, `filtering_tests` (both scopes), `ranking_tests` |
| D-06 walk units | Fixed: plain minutes only; other units → unknown + venue warning | all three suites |
| D-07 seated ranges | Fixed: explicit seated range kept; judged against the headcount (80 pass, 100/120 confirm, 130 reject) | all three suites |
| D-08 source evidence | Fixed: "Listing says" / "Listing notes", bounded and sanitised; note not used as capacity | `output_tests` |
| D-09 staleness | Fixed for recognised phrases; unrecognised wording is deliberately not treated as stale; missing `exported_at` reported | `normalization_tests`, `filtering_tests`, `output_tests` |
| D-10 control characters | Fixed (display only; stored record untouched) | `output_tests` |
| D-11 BOM | Fixed | `normalization_tests`, `cli_tests` |
| D-12 all-invalid exit code | Fixed: exit 1, invalid-record report still printed on stdout, message on stderr; mixed datasets exit 0 | `cli_tests` (library and real binary) |
| D-13 integer-valued floats | Fixed | `normalization_tests`, `filtering_tests` |
| D-14 currency spellings | Fixed ("€", "euro", "euros"); other currencies still not converted | `normalization_tests`, `filtering_tests` |
| D-15 planning documents | Fixed: REQUIREMENTS v3, DESIGN/DECISIONS annotated, DATASET_ANALYSIS §6/§8 updated, PROJECT/ROADMAP/STATE refreshed | — |
| D-16 report length/usability | Fixed: top-picks summary, shared caveats once, "Strengths:" line; 728 → 555 lines (default) | `output_tests` |
| D-19 rounding | Fixed: `eur_near` shows cents within €1 of the budget | `filtering_tests`, `ranking_tests`, `output_tests` |
| D-17, D-18, D-20…D-25 | **Not fixed** (deferred as approved) | — |

Side effects found and fixed during the remediation: the sanitiser briefly removed the blank lines between venue blocks (guard test added); an early draft of the multi-price check only looked at the text right after the first number (caught by a regression test, fixed).
