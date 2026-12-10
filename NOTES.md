# NOTES

## 1. Spec and assumptions

**The problem.** An event manager wants options for a yearly partner day: 80 people, maybe 120, a Thursday (or Tuesday) in mid-March, near Utrecht Centraal or easy by train, about €15k, one plenary plus 3–4 breakouts, good light and Wi-Fi, wheelchair access. The data is 30 merged, unverified listings with mixed units, VAT, currencies and free text. The CLI cleans it, applies the must-haves, ranks what is left and explains every outcome.

**Hard versus preferences.** Hard: seated plenary ≥ headcount; ≥ 3 breakouts; wheelchair access to plenary *and* breakouts; Wi-Fi not reported bad and positively evidenced; a Tuesday/Thursday in March listed; connectivity information; budget not exceeded. Ranking only: closeness to Utrecht Centraal, budget headroom, Wi-Fi, daylight, capacity fit, breakouts, Thursday over Tuesday.

**Assumptions the client has not confirmed** (all printed in the report banner):
- **120 guests**, as hard seated capacity (`--headcount` changes it). Standing never counts; a bare number is read as seated.
- **€15,000 provisional, read as all-in.** `--catering-separate` gives the venue-only reading.
- **March 2027** comes from the dataset, not the client. Availability means "listed open on a Tue/Thu in March", never a booked date.
- **Location:** Utrecht Centraal best, then other Utrecht stations, Amersfoort/Den Bosch, with Amsterdam/Eindhoven kept but penalised. No walking limit. The tiers are my judgment; the data has no train times.
- **VAT:** quotes excluding VAT get an assumed 21% on the high estimate (not tax advice). One-day event; a half-day price is never doubled.

**Questions for Joa**
1. Which exact date, and is the year 2027?
2. Is the €15k all-in, including catering and VAT? (It decides between 5 Eligible venues and 8.)
3. Is 120 the number to plan for, and how long a train ride from Amsterdam/Eindhoven is acceptable?

## 2. Product decisions

1. **Plan for 120, not 80.** An undersized room cannot be fixed in January; an oversized one only costs money. Trade-off: venues that suit 80 (v019, v028) are rejected at 120; `--headcount 80` brings them back (7 Eligible).
2. **Unknown is never a pass and never zero.** Three outcomes only: Eligible, Needs confirmation, Rejected. A confirmed failure beats an unknown, and rejected venues are never scored, so ranking cannot rescue them. An unknown, USD, ranged or half-day price gives no total. Trade-off: under all-in only 5 of 30 venues are Eligible, and good fits without a catering price (v001, v023, v026) wait in Needs confirmation. The client gets phone calls, not guesses.
3. **Two budget readings.** The client was unsure whether catering is inside the €15k, so the default is all-in and `--catering-separate` is venue-only, labelled everywhere. Trade-off: in venue-only mode a per-person package (catering included) is compared with rental-only prices.
4. **Duplicates are flagged, never merged** (v004/v005, v009/v010, v023/v024). v005 may be last year's too-dark v004, but inherits nothing, only a warning. Trade-off: one place can appear twice.
5. **Explainable, deterministic ranking.** A 100-point score (25/20/20/10/10/10/5) with per-factor points; ties by budget, connectivity, then id. Trade-off: the weights are judgment, and indicative scores in Needs confirmation can exceed Eligible ones (v001 83 vs v009 80), so the lists stay separate.

## 3. Review of agent output

**Process.** Claude Code wrote all the code in approval-gated phases and I constrained it: I rejected a 25-minute walking limit, ruled that a half-day price is never doubled, that a bare "good" does not establish reliable Wi-Fi and that stale facts need confirmation rather than rejection, and approved a `--catering-separate` flag. GSD was not installed, so `.planning/` was kept by hand.

**Independent review.** I then had the agent re-review the finished CLI as a sceptic, reproducing every finding on the compiled binary: **25 defects (0 Critical, 5 High, 11 Medium, 9 Low)**, none changing the 30 supplied outcomes. The five High ones were keyword parsers answering confidently on negated or ambiguous text:
- *Availability:* "No Tuesday or Thursday available in March" was **Eligible**; now Unknown.
- *Stray numbers as dates:* "Tue/Thu in March, 3 slots left" was **Rejected**. Numbers now count as dates only after a weekday or before the month.
- *"Fully booked in February; March open Tue/Thu"* was **Rejected**; a booking status is now read only as the whole statement.
- *Wi-Fi:* "fiber but unstable" was Eligible, "fiber, no complaints" Rejected; now read per clause with negation scope.
- *Prices:* "59-65" and "from 59" became exactly €59; now an unusable price.

Medium fixes: "2 km" scored as a 2-minute walk, "80-120 seated" rejected on its lower bound, a byte-order mark breaking the file, terminal escape characters, an all-invalid file exiting 0 (now 1, report still printed), hidden raw listing text, narrow stale-data detection, planning documents contradicting the code. The 728-line report became 586 lines with a top-picks summary. Earlier, the agent also left clippy failures, a label running into its value and an always-true test assertion; all were fixed.

**A regression test catching a real issue.** The new display sanitiser replaced the newline between venue blocks, so the blank lines vanished. Old tests used `contains` and passed; newly written tests measuring one venue block failed (a block ran to 59 lines), and a guard test now pins the layout.

**Verification (run at the end).** `cargo test`: **316 passed, 0 failed**. `cargo fmt --check` and `cargo clippy --all-targets --all-features -- -D warnings`: clean. I also deliberately broke twelve of the fixes and each break failed tests, but such hand-picked checks cannot show a *missing* rule, which is how the High defects slipped through.

**Deferred.** Stdout write errors are ignored; "Utrecht Central" is not unified with "Utrecht Centraal"; "yes, but dark" scores as bright; a catering keyword can raise a false conflict; a stale-price follow-up hides the catering question; some test hygiene; `--input` can swallow an option-like value. Ambiguous availability returns Unknown, losing what a clause-by-clause reading could keep.

**Time.** About 3 h 20 min of wall-clock, from creating the directory (13:06) to finishing the remediation (about 16:26), including waits for review. That exceeds the three-hour guideline. **Next:** the deferred items and clause-level availability, roughly 1–1.5 h.
