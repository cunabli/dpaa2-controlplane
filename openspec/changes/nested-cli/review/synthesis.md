# Synthesis: epic review of `nested-cli` (6.3, bead zkxr.27, HEAD 40474ea)

All paths are relative to the repository root.

The change delivers what it promised:
- one binary with four parents;
- a vetted JSON contract;
- one error catalogue;
- a layout held by tests;
- a banked board sitting.

Three real defects remain. All three can be fixed inside this change, and none of the findings touches a protected decision.
- Library error sentences reach the human without going through the catalogue. The one-voice rule breaks at one seam.
- A test-only pause switch ships in every product build.
- The plan table hides the pool census.

## 1. Merged findings ledger (most severe first)

Merges and drops:
- PASS1-F1 merges into CARRY-3.
- PASS1-F5 merges into PASS3-F1.
- PASS4-F1, F2 and F3 merge with CARRY-2: one seam, one parcel.
- PASS1-F2 appears once; Passes 1 and 3 agree on it.
- No unanchored staleness claim survived.
- No finding "fixes" a protected decision:
  - The census fix changes only the table layout, which protected item 2 leaves free.
  - The CARRY-5 fix targets the rev 9 script in object-mutations, never the committed rev 8 record (protected item 9).

### Breaks-a-claim

**CARRY-2 + PASS4-F1/F2/F3: the voice seam.**
- **Where:** the `From<&Error>` catch-all at `crates/dpaa2-cli/src/error/report.rs:73` lets 12 of 17 library error variants print their library `Display` text as the human sentence.
- **The known instance:** E0500, "errno 119 / no status copied back".
- **Siblings:**
  - E0003 passes raw tool stderr through verbatim.
  - E0401 prints "restool client-side refusal", which names the shim process.
  - E0400 puts the raw status byte in the sentence.
  - E0140 and E0143 print a kernel constant and a C macro name.
  - E0002 keeps the "(os error N)" suffix that the refusal path already strips (PASS4-F2).
- **A test pins the jargon in:** `report.rs:274-276` (PASS4-F3).
- **Disposition:** fix-in-change, in the CLI and the catalogue only, with no library edit (R27 holds). This is Parcel A.
- **Why the scans missed it:** this is the one place the "zero process references emitted" promise fails. The scans stay green because the literal lives in dpaa2-api, outside their scope.

**CARRY-3: TEST HOLD ships in the product (R23 breach and a sans-io leak).**
- **What it does:** `crates/dpaa2-tools/src/engine.rs:2921-2967` reads `DPAA2CTL_TEST_HOLD_BEFORE_CHILD_POPULATION` from the process environment inside the run, past main.rs's single read point (D2). It prints two banners with `eprintln!`, past the injected stderr.
- **Callers and history:**
  - It is called from `crates/dpaa2-cli/src/intent/apply/passes.rs:150,193`.
  - Its only consumer is `models/board/V-ROLLBACK-1/V-ROLLBACK-1.sh:393`.
  - The library half predates this span (bead lah.30); this span rewired its call.
- **Disposition:** fix-in-change, as Parcel B, pending one user ruling (open decision 1).
- **Pass 2's fix shape:**
  - Delete the env read and the `eprintln!` from dpaa2-tools.
  - dpaa2-cli reads the variable in main.rs, behind a non-default `board-witness` cargo feature, and passes it through `run` and `Context`.
  - The banners become `tracing::warn!` on the injected stderr.
  - The hold keeps its ADR-0024 ordering point.

**CARRY-5: V-DPSW-5's tap sees only restool.**
- **Cause:** `models/board/V-DPSW-5/V-DPSW-5.sh:120` filters bpftrace on `comm == "restool"`. On the portal backend, dpaa2ctl issues the ioctl itself under comm `dpaa2ctl`, so the capture is blind to it. The cause is the tap's scope, not the backend selection.
- **Rev 9 inherits the defect** (object-mutations 4.1) unless that task names it.
- **Disposition:** drop-to `openspec/changes/object-mutations/tasks.md` 4.1. Add that the rev 9 script filters on `comm == "restool" || comm == "dpaa2ctl"`.
- The rev 8 script stays untouched as a record.

### Misleads-a-reader

**CARRY-1: the plan table shows no census.**
- **This is a renderer gap, not a report-shape gap.** `crates/dpaa2-cli/src/intent/plan/mod.rs:63` wraps `census` in `JsonOnly`, which serde treats as transparent, so JSON already carries the census. The table blanks it at `report/mod.rs:179-193`.
- **Disposition:** fix-in-change, as Parcel C. Lift census out of `JsonOnly` and give it a table section. JSON stays unchanged.

**CARRY-4: a mid-run failure does not name its step.**
- **Where the name is lost:** at the `?` in `passes()` (`crates/dpaa2-cli/src/intent/apply/passes.rs:178-244`). `Run::Failed` carries no step.
- **The Recording seam cannot supply the act.** By protected spec (plan-rollback D3/D4), it records successes only.
- **The CLI already knows the step.**
- **Disposition, split in two:**
  - Naming the step: fix-in-change, as Parcel D. A CLI-side `Step` enum, one `.map_err` tag per engine entry, and a `step` slot in the run-failure catalogue detail.
  - Naming the object being acted on needs a library change: drop-to object-mutations tasks.md as a new line.

**CARRY-6: the dpci, dpdcei and dpdmai reads are unproven on hardware.**
- Confirmed: `openspec/changes/object-mutations/tasks.md` never mentions them.
- **Disposition:** drop-to object-mutations tasks.md as a new 4.x line. After create, run `object dpci|dpdcei|dpdmai show` on the board, and bank the verdict in the scripted sitting that 4.1 already files.

**PASS1-F2: stale rustdoc.**
- **Where:** `crates/dpaa2-verify/src/main.rs:37` still says "the dpaa2-tools 5.5 spelling" and `--southbound`. The flag has been `--backend` since 3a2b4ce.
- **Disposition:** fix-in-change, as a fixup into 3a2b4ce.

**PASS3-F2/F3: ROADMAP row 20 (`docs/ROADMAP.md:41`) has two stale points.**
- The mc verb is `objects`, not `tree`.
- The status tail still says the archive waits on the sitting, but the sitting is banked at 40474ea.
- **Disposition:** fix-in-change, as a fixup into the 6.2 docs commit 7644d96.

### Carries-cost

**PASS3-F1: openspec 2.2.0 refuses the change.**
- Two MODIFIED blocks in `openspec/changes/nested-cli/specs/provisioning-cli/spec.md:135,:193` drop current-spec scenarios without retiring them:
  - "Unprivileged status stays honest"
  - "An unobservable link state stays honest"
- The drop is intentional: typed refusals, task 5.5.1, f448aba/64a67fe.
- The pinned 1.5.0 accepts the change, but archiving under a newer CLI will refuse it.
- **Disposition:** open decision 2. If the scenarios are retired, that is a new commit under 6.3 (Parcel F).

**PASS2-F1: the layout test has a blind spot.**
- **Where:** `crates/dpaa2-cli/tests/cli/layout.rs:44-82`. A grouped import such as `use crate::{intent::check, …};` evades the reach scan, and that idiom already exists at `passes.rs:31-34`.
- **Disposition:** fix-in-change, as a fixup into the commit that added layout.rs, with the self-check case from Pass 2's verification row.

**CARRY-8 + PASS1-F6: bead `.40` still holds, and the floor needs RESTOOL_PATH from a worktree.**
- The pre-commit root misresolution is unfixed; 9c07d68 fixed only descriptor-ir's restool lookup.
- Siblings:
  - `scripts/checks/descriptor-ir.sh:32` and `cli-contract.sh:24` resolve their root the same way.
  - `hook-anchored-refs.sh:24` and `hook-offload-tripwire.sh:21` silently exit 0.
- It does not technically gate archive, but every commit in this span went through silently degraded hooks. It is worth fixing before the seal.
- **Disposition:** bead `.40` as written; it is already open, so no new bead. Whether PASS1-F6 folds in is open decision 6.

**PASS1-F3: "dry-run" and "ensure" in rustdoc.**
- **The 5 span-touched lines are amended here** (Parcel F): `crates/dpaa2-api/src/plan/connect.rs:532` and `engine.rs:744,:1118,:1170,:2776`.
- **The ~27 older mentions:** drop-to object-mutations tasks.md 4.1 as a vocabulary-sweep line.

**PASS1-F4: probable scaffold residue.**
- **Where:** `crates/dpaa2-cli/src/commands.rs:86-87`, an `#[allow]` with the comment "a parent with no command yet".
- **Disposition:** fix-in-change, as a fixup into 10fd8c1, if clippy stays clean without it.

**PASS3-F4: the option ↔ report-key test is absent.**
- The spec promises it. It is vacuous today, because no attribute options exist yet.
- **Disposition:** drop-to object-mutations tasks.md 1.1, where attribute options first appear.

**PASS3-F5: "A command never waits on input" has no named check.** Open decision 3.

**PASS3-F6: the unit's single-ExecStart scenario is checked by inspection only.**
- The unit matches the spec today.
- **Disposition:** drop-to object-mutations tasks.md 4.1, in the packaging sweep.

### Surfaced, not decided

**CARRY-7: the parked 3.1.1 (bead `.45`, behind the OPEN `t799.14`).**
- The parked marker lives only in tasks.md.
- The delta spec (`specs/provisioning-cli/spec.md:5-6,:16-20`) still claims the unparked scope: "report every refusal that needs no board".
- The shipped `intent check` runs the loader only.
- If 3.1.1 leaves the change, the requirement and the scenario must be cut back to the loader's scope before archive. If it stays, the text is true for the end state.
- This is the user's close-out call (open decision 5).

## 2. Verdict on the core promise

**YES on four of five rows, NO on one.** The NO can be fixed inside the change (Parcel A).

| Claim | Verdict | Evidence |
|---|---|---|
| Four parents, closed tree | YES | Pass 2(a): the module tree mirrors the command tree; one `commands!` table; trycmd help cases; clap self-check; closed-vocabulary tests |
| Contract JSON vetted | YES | Pass 4(c): `cli-contract.sh` runs `cue vet -c` over api/ and every JSON snapshot, drift-gates `gen/error.json`, and pins 36+6 fixtures |
| Public codes from one catalogue | YES for codes, NO for sentences | Pass 4(b): published.txt pins 86 codes, and the removal, renumber and unmapped tests all bite. But the `report.rs:73` catch-all lets 12 variants speak library text |
| Zero process references emitted | NO (one leak) | The scans enforce and are green, and the help-tree walk exists. But E0401 emits "restool client-side refusal" at runtime through the same catch-all, below the scans' scope |
| Library untouched beyond admitted hunks | YES | Pass 2(c): every hunk is classified and every behavior hunk is admitted. The one unadmitted item is the test hold from before the span (CARRY-3) |

## 3. Verdict on architecture law

**YES on two of three rows, NO on the third until Parcel B lands.**

| Law | Verdict | Evidence |
|---|---|---|
| R31 layout held by tests | YES, with one guard hole | Pass 2(a): the self-checks prove each scan bites; the blind spot is grouped imports (PASS2-F1) |
| One macro table per contract | YES | Pass 2(b): `commands!`, `families!`, `report!`, `error_codes!`, each with its coverage test; no hand-written dispatch |
| No test-only switch in the product | NO | CARRY-3 |

**Rule-amendment nomination: YES.**
- The proposed check is a floor step that greps the non-test `src/` of the crates feeding the binary for `std::env::var` outside the declared read point (main.rs, D2).
- It would have caught carry 3 at `engine.rs:2948` while every gate was green. R23 failed silently because nothing mechanized it.
- It would be implemented inside Parcel B, with a small allowlist for declared read points.

## 4. Fix-in-change work, as parcels under epic zkxr (6.3 lines)

A defect this span introduced gets a fixup into its commit. Genuinely new work becomes new commits under 6.3.

**Parcel F: text and spec amendments (S, first; no code).**
- **Fixups:**
  - PASS3-F2 and F3 → 7644d96.
  - PASS1-F2 → 3a2b4ce.
  - PASS1-F4 → 10fd8c1, checked by clippy.
  - PASS1-F3's five lines → the commit that touched each, otherwise one text commit under 6.3.
- **New commits under 6.3:**
  - The PASS3-F1 scenario retirement, if decision 2 says retire.
  - The CARRY-7 cutback, if decision 5 says leave.
- **A separate commit with the `Change: object-mutations` trailer**, adding tasks.md lines for:
  - CARRY-5: the widened tap filter in rev 9.
  - CARRY-6: the on-board proof of dpci, dpdcei and dpdmai.
  - CARRY-4's per-act half.
  - PASS3-F4: the option ↔ key walker at 1.1.
  - PASS3-F6: the ExecStart pin.
  - The rest of PASS1-F3: the vocabulary sweep.
- **Acceptance:** both openspec CLIs validate strict green (if retired); the greps in each finding's verification row pass.

**Parcel A: one voice (M).**
- **Covers:** CARRY-2 and PASS4-F1, F2 and F3.
- **Work:**
  - Route every `From<&Error>` arm through `Reason::of`.
  - Add catalogue `detail` rows with `{slot}`s for the variants whose payload matters: E0500, E0403, E0400, E0401, E0003, E0100 (per decision 4), E0140/E0141, E0143-E0145, E0404-E0409.
  - Add `Detailed` impls for `PortalAmbiguous` and `McStatus`.
  - Strip the Io suffix.
  - Re-export `gen/error.json`.
  - Fix the test that pins the jargon.
- **Commits:** new commits under 6.3. No library edit.
- **Acceptance:** a unit test per variant yields catalogue text; the PASS4-F1 grep over snapshots is empty; the cli-contract.sh drift gate is green.

**Parcel C: census in the plan table (S, independent).**
- **Covers:** CARRY-1. New commit under 6.3.
- **Acceptance:** the insta plan-table snapshot shows census rows; `cue vet -c` is green; the JSON is byte-identical.

**Parcel D: name the failed step (S/M, after Parcel A, because it uses the same catalogue-detail mechanism).**
- **Covers:** the CLI half of CARRY-4. New commit under 6.3.
- **Work:**
  - A `Step` enum with one variant per engine entry.
  - `.map_err` tags.
  - `Run::Failed` gains `step`.
  - The renderer fills the catalogue `step` slot.
- **Acceptance:** a fake that fails the Nth create produces a report naming the step; the detail vets under api/error/.

**Parcel B: the test hold leaves the product (M, after decision 1).**
- **CARRY-3 steps 1 and 3,** under either ruling: delete the env read and the `eprintln!` from dpaa2-tools; the banners go through tracing to the injected stderr; the ordering point is kept.
- **Step 2,** the feature gate with the read in main.rs, only if decision 1 says feature.
- **The nominated floor check** for env reads outside main.rs.
- **PASS2-F1's reach-scan fix,** as a fixup into the layout.rs commit.
- **Commits:** new commits under 6.3 for the hold itself. Its library half predates the span, so there is no fixup target.
- **Acceptance:**
  - The CARRY-3 greps are empty.
  - The V-ROLLBACK-1 offline preflight is green against the witness build.
  - The new floor check goes red on a planted `env::var` and stays green on the tree.

**Bead `.40` (S, already filed, no new bead).**
- Fix the root resolution in the five scripts.
- Add a self-test in test-lints.
- Fold in PASS1-F6, per decision 6.

**Order:**
- F → A → D.
- C, B and `.40` are independent once their decisions are made.
- Parcel B blocks nothing else, but it must land before archive, because the architecture-law verdict is NO without it.

## Open user decisions, with recommendations

1. **Carry 3: a feature-gated witness build, or a recorded R23 exception?**
   - Recommended: the feature gate (`board-witness`, non-default).
   - The hold serves exactly one suite step, and V-ROLLBACK-1 step 2 can state that it needs the witness build.
   - The counterargument is that the sitting should prove the identical product binary. It is real but narrow: the hold only pauses.
   - Steps 1 and 3 of the fix apply either way.
2. **PASS3-F1: retire the two scenarios in the delta, or pin openspec at 1.5.0 for archive?**
   - Recommended: retire them. It is the durable fix.
3. **PASS3-F5: add a check for "never waits on input", or accept it as held by construction?**
   - Recommended: one trycmd case with stdin closed.
4. **E0100 Config payload: a verbatim `{reason}` slot, or review each text?**
   - Recommended: the verbatim slot now.
   - object-mutations' vocabulary sweep can absorb the long tail.
5. **Carry 7: does 3.1.1 (bead `.45`) leave the change?**
   - This is the user's call.
   - If pressed: it leaves, and the delta is cut back to the loader's scope, because `t799.14` is OPEN with no date.
6. **PASS1-F6: fold the RESTOOL_PATH worktree gap into `.40`?**
   - Recommended: yes. It is the same family of defect, and the bead already exists.

The review itself changed nothing. Nothing is pushed.

## Addendum: finding missed by the passes, and the close-out decisions

### REVIEW-F1: help text sits outside the catalogue, and its style is not professional or consistent

- **Severity:** breaks-a-claim.
- **Category:** voice.
- **Raised by:** the user at close-out.
- **Where:** option and command help is written in `#[arg(help = …)]` attributes in `crates/dpaa2-cli/src/cli.rs`, not in the CUE catalogue under `api/`. The rule this breaks: every sentence a human reads from the binary comes from the catalogue.
- **Why the passes missed it:** Pass 4 judged help text only for plain words and process references. It did not check where the text comes from, or its style.
- **Style problems:**
  - Help lines differ in purpose, tone, length and formatting.
  - Some single help lines run past 200 characters. For example, `--backend` explains both values and the migration record in one sentence on the `-h` page.
  - Some lines repeat what clap already prints, such as "(default)" next to `[default: auto]`.
- **Disposition:** fix-in-change, folded into Parcel A, which becomes "one voice: catalogue and help". The work has three parts:
  1. **Help text moves into the catalogue.** It sits beside the error entries, is vetted by the same CUE schema, and is filled into the clap tree from the embedded export.
  2. **One written style rule covers every human sentence:**
     - purpose: each line says what the thing is for, not how it works inside;
     - tone: active voice, present tense, no internal labels;
     - size: `-h` shows one line of about 60 characters or fewer, `--help` adds a multi-line paragraph;
     - formatting: no backticks or markup in terminal text, and no restating of clap's `[default]` or `[possible values]`.
  3. **The rule is applied to every help line and every catalogue sentence,** with a test that holds the size limit.

### Close-out decisions (user, 2026-12-19)

1. **Carry 3:** a non-default `board-witness` cargo feature in dpaa2-cli, read in main.rs. Accepted.
2. **PASS3-F1:** the two old scenarios are marked REMOVED in the provisioning-cli delta, each naming its replacement. Accepted.
3. **PASS3-F5:** one trycmd case runs with stdin closed. Accepted.
4. **Voice:** the scope widens to REVIEW-F1. Every human sentence, help included, comes from the catalogue under one style.
5. **Carry 7:** 3.1.1 leaves this change.
   - Why: landing its prerequisite `t799.14` on this branch would force rebasing the whole quint-lean-models campaign at merge.
   - Where it goes: bead `zkxr.45` is re-parented under epic `t799`, and the review no longer depends on it.
   - Why it cannot be forgotten: the order `t799.14` → `zkxr.45` → `t799.13` holds, and `t799` cannot close while it is open.
   - What happens in this change (Parcel F): the nested-cli delta's `intent check` requirement and scenario are cut back to the loader's refusals, and tasks.md 3.1.1 is marked as moved.
6. **PASS1-F6:** the floor's `RESTOOL_PATH` gap folds into bead `.40`, which runs first.

**Execution order:**
1. `.40`.
2. The review folder commit.
3. Parcel F.
4. Parcel A (voice and help), then Parcel D.

Parcels C and B are independent of that order.
