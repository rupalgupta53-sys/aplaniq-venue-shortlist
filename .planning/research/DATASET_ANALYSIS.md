# Dataset analysis — data/venues.json

_v2 (2026-12-10): §6 and §8 revised after review round 1 (no hard walk limit; budget/catering model; outcome rules; seated-only capacity)._
_v3 (2026-12-10, Phase 6 remediation): §6 and §8 now describe the **implemented** behaviour and its test results; the earlier hand-derived dry run is kept only as a note in §8. The analysis of the raw data in §1–§5 and §7 is unchanged._

Source: `exported_at 2026-10-28`, "merged from partner spreadsheet + scraped listings (unverified)".
30 records, 30 unique ids (v001–v030). SHA-256 of `data/venues.json` equals the supplied file (unmodified).
Weekday check: 1 March 2027 is a Monday → Tuesdays 2/9/16/23/30, Thursdays 4/11/18/25. Specific dates in v002, v009, v026 are consistent with 2027.

## 1. Field-by-field format variation

| Field | Variations found | Records |
|---|---|---|
| `capacity` | plain number | most |
| | range string `"80-120"` | v002 |
| | seated/standing string `"90 seated / 130 standing"` | v017 |
| | object `{plenary_theatre, plenary_cabaret}` | v004 |
| | `0` (export broken; notes say "up to 150") | v027 |
| `breakout_rooms` | number; range `"4-6"` (v005); text `"3 (one is the lounge)"` (v002) | |
| `price` | object per_day / per_person | most |
| | free text `"€4.200 per dagdeel ex. BTW"` (Dutch, per half-day) | v003 |
| | free text `"on request"` | v017 |
| | `null` | v005 |
| | amount as **string** `"7.900"` (Dutch thousands separator → 7900, not 7.9) | v008 |
| | extra field `minimum_spend: 10000` | v009 |
| `price.vat` | `excl` / `incl` mixed; absent in free text except v003 ("ex. BTW") | |
| `price.currency` | EUR everywhere except **USD** (v029) — no FX rate in the data | v029 |
| `catering_included` | bool; `"partial"` (v003); `null` (v005) | |
| `wheelchair_accessible` | bool; `"ground floor only"` (v002); `"yes, except casemate rooms"` (v007); `"lift to 1st floor, breakout rooms on 2nd floor"` (v017); `"unknown"` string (v020); no `null` | |
| `daylight` | `yes`, `partial`, `no`, `limited`, `"no windows in plenary"`, `"yes, skylights"`, `"yes, fully glazed"`, `"yes, greenhouse"`, `"mixed — casemates have no windows"`, `null` | |
| `wifi` | `fiber`, `fiber 500 Mbps`, `fiber 1 Gbps`, `"fiber, 1 Gbps, dedicated event network"`, `good`, `fair`, `weak`, `guest wifi`, `complaints reported`, `"4G backup only in casemates"`, `null` | |
| `walk_minutes` | number; `"~10 min"` string (v002); `null` (v011, v015) | |
| `availability` | free text; see §4 | |

## 2. Hidden traps (things a naive parser gets wrong)

1. **v008 `"7.900"`** — parsing as 7.9 would make a €7,900/day venue look free. Same pitfall in v003 `"€4.200"`. Rule: `.` followed by exactly 3 digits and no `,` = thousands separator.
2. **v027 capacity `0`** — a broken export value, not "zero capacity". Treat as *unknown*; the "up to 150" in `notes` is an unverified marketing maximum (not necessarily a seated plenary) and must not be promoted to a structured value.
3. **v004 is last year's venue** (notes: "partner day, March 2026 via Aplaniq") with `complaints reported` wifi and `no windows in plenary` — exactly what the client said to avoid.
4. **v005 is probably the same venue as v004** ("Het Spoorhuis (Utrecht CS)", scraped, mostly `null`). Its unknown wifi/daylight must not be read as good; the duplicate link to v004's known problems must be surfaced.
5. **v018 `catering_included: false` but notes: catering mandatory via in-house caterer (~€35 pp)** — "false" is misleading; real cost is higher than the headline. Same pattern at v023 (catering via partner ~€40 pp, optional-ish).
6. **v002 `"80-120"`** is a range, not a capacity of 120; and `"3 (one is the lounge)"` means 2 proper breakouts. Its breakouts are on the 1st floor, stairs only, while accessibility is "ground floor only" → breakouts **inaccessible**.
7. **v017** `"90 seated / 130 standing"` — standing capacity is irrelevant for a plenary; seated = 90. Accessibility: lift only to 1st floor, breakouts on 2nd → breakouts unconfirmed.
8. **v004** `plenary_theatre 140 / plenary_cabaret 90` — theatre style is the right basis for a plenary; cabaret applies to workshop layouts.
9. **v009 `minimum_spend: 10000`** — total = max(min_spend, per-person × headcount). VAT status of the minimum is not stated.
10. **v029 priced in USD** — cannot be compared with EUR budget without an FX rate we do not have. Must not be silently treated as EUR.
11. **v003 `per dagdeel`** = per half-day; a full-day event is not necessarily one unit.
12. **Stale rows**: v010 ("rate from 2025 partner sheet"), v030 ("last updated 2023"). Availability/price may be out of date.
13. **v012 "most Thursdays in March"**, **v006 "Mon-Fri, book 6 weeks ahead"** — qualified availability, not a guarantee.
14. **v025 availability "Tue/Thu"** has no month → cannot be matched to March.
15. **v011** `nearest_station: Utrecht Centraal`, `walk_minutes: null`, notes "15 min by bus": the structured station field overstates proximity. Walk time unknown.
16. **v007** `wheelchair: "yes, except casemate rooms"` while casemates also have no daylight and 4G-only wifi — breakouts likely in casemates; needs checking but venue is 35 min walk from Maarssen anyway.
17. Station names inconsistent: `Utrecht CS` (v010) vs `Utrecht Centraal`; `'s-Hertogenbosch`.
18. `city` inconsistent: `"Utrecht (Maarssen)"`.

## 3. Potential duplicates (keep all records; never auto-merge)

| Cluster | Evidence | Differences | Risk |
|---|---|---|---|
| v004 / v005 | "Spoorhuis Utrecht" vs "Het Spoorhuis (Utrecht CS)"; same station; walk 3 vs 2 | v005 capacity 180, scraped, mostly null | v005 may inherit v004's wifi/daylight problems |
| v009 / v010 | "Hotel Domzicht" vs "Hotel Domzicht Utrecht"; station `Utrecht Centraal` vs `Utrecht CS`; walk 9 vs 10 | cap 120 vs 110; same €/pp family (95 vs 89, both excl) ; v010 rate from 2025 | v010 is likely the stale listing; capacity conflict |
| v023 / v024 | "Hub Moreelse" vs "HUB Moreelse — Event Floor"; walk 1; cap 120; 4 breakouts | €8,900 vs €9,400/day; wifi "fiber 1 Gbps" vs "fiber"; availability ask | Notes say venue lists it separately → may be a different space/package, not a duplicate |

Detection approach: normalised name (lowercase, strip punctuation/"het"/"de"/city suffix/parenthetical) + same normalised station (alias `CS`→`Centraal`). Output = a *warning* linking ids. Each record is still evaluated independently.

## 4. Availability free-text patterns (for March 2027, Tue/Thu acceptable)

| Pattern | Records | Interpretation |
|---|---|---|
| `Tue and Thu available in March 2027`, `Tue/Thu March 2027 open`, `Tue/Thu in March`, `Tue and Thu in March` | v001, v004, v011, v013, v014, v015, v019, v021, v023, v027, v028, v029, v030 | Tue + Thu open in March (year assumed 2027 where omitted) |
| `Thursdays in March` / `Thursdays only, except 18 March` / `most Thursdays in March` | v002, v007, v012, v017, v022 | Thu only; v002 minus 18th; v012 qualified ("most") |
| `Tuesdays only` / `Tuesdays` | v008, v020 | Tue only (acceptable but not preferred) |
| `Mon-Fri in March, book 6 weeks ahead` / `weekdays in March` | v006, v016 | Tue+Thu included; v006 has lead-time |
| `fully booked except 9 and 11 March` | v009 | Tue 9, Thu 11 open |
| `Tue 9, 16, 23 March; Thu 11, 25 March` | v026 | explicit dates |
| `Tue/Thu in March, Tuesdays preferred by venue` | v023 | Tue+Thu |
| `fully booked Q1 2027` | v018 | **unavailable** |
| `ask` / `unknown` | v003, v005, v010, v024 | **unknown** — never "available" |
| `Tue/Thu` (no month) | v025 | month unknown |

A date-by-date parser is over-engineering. Proposal: parse to `{weekdays_open, exceptions, explicit_dates, qualifier}` with an enum verdict `Open / OpenQualified / Unavailable / Unknown`, plus the raw text always retained and shown.

## 5. Accessibility classification (proposed)

`Confirmed` (true, or "yes"), `Failed` (false, or text stating stairs-only / inaccessible rooms), `Partial` (some rooms confirmed, required rooms not), `Unknown` (null / "unknown" / unrecognised text). Hard check requires plenary **and** breakouts confirmed.

- Confirmed: v001, v004, v005, v006, v008–v016, v018, v019, v021, v023–v030
- Failed: v003 (`false`), v022 (`false`), v002 (breakouts stairs-only)
- Partial/needs confirm: v007 (casemates), v017 (breakouts on 2nd floor, lift to 1st — not confirmed for all required rooms)
- v002 is **Failed** because notes say the breakouts are stairs-only (all required spaces must be accessible)
- Unknown: v020

Note: a bare `true` says nothing about *which* rooms. Dataset gives no finer detail; documented as a limitation, not guessed.

## 6. Wi-Fi classification (as implemented)

The verdict, the confidence in it and the evidence are kept apart (`Wifi { verdict, confidence, evidence }`); a speed is evidence, never proof of reliability, and never outweighs a reported problem.

| Verdict / confidence | Evidence | Supplied records |
|---|---|---|
| Acceptable / **high** | dedicated event network | v001 |
| Acceptable / **medium** | fibre connection (a stated speed is recorded but does not change the confidence) | 22 records: v006, v008, v009, v010, v011, v012, v013, v014, v015, v016, v017, v018, v019, v021, v022, v023, v024, v026, v027, v028, v029, v030 (`fiber`, `fiber 500 Mbps`, `fiber 1 Gbps`) |
| Acceptable / **low** → Unknown | a bare rating such as `good` | v003 (rejected for other reasons) |
| Unclear → Unknown | not described (`null`), `guest wifi`, `fair`, partial coverage (`4G backup only in casemates`), speed only, a negated problem alone, a resolved/past problem | v005, v002, v020, v007 |
| Poor → Fail | a reported problem that is not negated or past: `weak`, `complaints reported`, `unstable`, `not reliable`, … | v025, v004 |

Negation and tense are read per clause (Phase 6): "fiber, no complaints" stays acceptable on the fibre evidence; "fiber but unstable" and "fiber, not reliable" are Poor; "fiber (complaints resolved in 2026)" is Unclear. "fiber" alone is evidence of an uplink, not of in-room event Wi-Fi quality; accepted as medium-confidence evidence and documented as a limitation.

## 7. Daylight classification (proposed; soft)

Yes: `yes`, `yes, skylights`, `yes, fully glazed`, `yes, greenhouse` · Partial: `partial`, `limited`, `mixed — casemates…` · No: `no`, `no windows in plenary` · Unknown: `null`.

## 8. Per-record outcome as implemented (headcount 120, budget €15,000 all-in, assumed VAT ceiling 21%)

This table was first derived by hand and is now pinned by the golden tests (`filtering_tests.rs`, `ranking_tests.rs`, `output_tests.rs`). One difference from the first hand-derived version: **v030 is Needs confirmation, not Eligible**, because the stale-data rule added in Phase 4b makes its price and availability ("Last updated 2023") unconfirmed.
Cost = venue charge at 120 pax, `low`(as quoted)–`high`(assumed VAT on excl). "cat" = catering stated included.

**Eligible (5)** — total cost established ≤ €15k, all other checks pass:
v009 (€11,400–13,794, cat; min spend 10,000 not binding; avail 9 & 11 Mar only; score 80) · v006 (€7,080–8,567, cat; Leidsche Rijn station; 78) · v012 (€7,680, cat; Amersfoort; "most Thursdays"; 75) · v021 (€8,160, cat; Den Bosch; 72) · v014 (€6,600, cat; **Eindhoven**, ranks last on location; 70).

**Needs confirmation (13)**
| id | Open points |
|---|---|
| v001 | catering not included → total event cost not established (venue-only €9,800–11,858) |
| v005 | price, wifi, daylight, availability, catering all null; possible duplicate of v004 (no transfer) |
| v007 | wifi unclear (casemates 4G only), access partial (casemates), 35-min walk (ranking only) |
| v011 | walk time unknown; catering not included (venue-only €11,000–13,310) |
| v013 | **Amsterdam** (ranking penalty); catering not included; €14,500–17,545 straddles budget depending on VAT |
| v015 | walk time unknown (notes: "no public transport"); price €14,280 incl, catering included |
| v020 | wheelchair "unknown"; wifi "fair"; catering not included |
| v023 | catering not included (notes: partner caterer ~€40 pp, not parsed); possible duplicate of v024 |
| v024 | availability "ask"; catering not included; possible duplicate of v023 |
| v026 | catering not included (venue-only €7,200 incl) |
| v027 | seated capacity not established (`0`; note "up to 150" unused) |
| v029 | price in USD — non-comparable; no EUR cost |
| v030 | price and availability stale ("Last updated 2023"): the passing budget and availability checks are unconfirmed |

**Rejected (12)** — confirmed failure(s):
v002 (breakouts stairs-only; capacity 80–120 and breakout count also ambiguous) · v003 (seated 60; wheelchair false; breakouts 5 ok) · v004 (wifi complaints) · v008 (seated 100) · v010 (seated 110) · v016 (2 breakouts; venue-only ≥ €18,000 > budget) · v017 (seated 90; standing 130 ignored) · v018 (fully booked Q1 2027; mandatory catering flagged) · v019 (seated 85) · v022 (wheelchair false) · v025 (seated 70, 2 breakouts, weak wifi) · v028 (seated 100).

Counts: 5 + 13 + 12 = 30 ✔. With `--catering-separate`: 8 Eligible (adds v001, v023, v026), 10 Needs confirmation, 12 Rejected. With `--headcount 80`: 7 Eligible, 16 Needs confirmation, 7 Rejected.

Observations
- Under strict all-in scope only catering-inclusive venues are Eligible; the strongest-fit venues without a catering price (v001, v023, v026) sit in Needs confirmation. This is the direct consequence of "if total cost cannot be established, use Needs confirmation" and is flagged for review (see DECISIONS "open items").
- v014 (Eindhoven) is Eligible under "not auto-rejected"; expect it to rank last because of the location component. Same for v013 once its cost is confirmed.
- Daylight as hard vs soft changes no outcome (v004, v016, v018 fail elsewhere).
- Duplicates: v004/v005, v009/v010, v023/v024 — flagged for manual review; none removed.
- Weekday sanity: v026 and v009 dates match 2027 weekdays; consistent with provisional year.

## 9. Data-quality risks summary

Silent mis-parse (v008 price), misleading booleans (v018 catering, v011 station), unknown-as-default (v005), currency (v029), stale rows (v010, v030), cross-record conflict (duplicates), broken numeric (v027), qualified availability (v006, v012), unlabelled capacity configuration (bare numbers). All data is unverified (`source` says so): output says "per listing".
