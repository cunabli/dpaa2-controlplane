# Pass 1: residue, deferrals and the verify re-run (nested-cli, branch ux/nested-cli at 40474ea)

Paths below are relative to the repository root. Scratchpad logs are session-scoped and not kept.

## Gate results
- **quality-floor.sh: PASS, but only with `RESTOOL_PATH` set.**
  - Run plain from the worktree, it FAILS at step 6/18, `descriptor-ir.sh`, with "restool tree not found": the default restool location is derived from the checkout path and misses from a linked worktree. 9c07d68 added this env knob on purpose.
  - The re-run with `RESTOOL_PATH=<checkout>/../restool` passed all 18 gates, then printed PASS with EXIT=0.
  - Cargo tests: 95 test binaries, 2257 passed, 0 failed, 0 ignored. Clippy (lib and tests) is clean at `-D warnings`. fmt, doc and suite-vacuity are green.
- **openspec validate --strict: VALID with the repo-pinned CLI.**
  - `node_modules/.bin/openspec` 1.5.0 (package.json `^1.5.0`) reports "Change 'nested-cli' is valid", EXIT=0.
  - The global mise `openspec` 2.2.0 gives EXIT=1: 2 ERRORs and 13 WARNINGs (see PASS1-F5).
- **git status: clean** apart from `?? models/helpers/__pycache__/` and `?? openspec/changes/nested-cli/review/`. The floor left no changes behind.

## Residue sweep (689 change-touched files, `git diff --name-only f5175d8..40474ea`)
- **`todo!` / `unimplemented!` / `dbg!`:** none.
- **`#[allow(dead_code)]`:** two, both in test-support modules with a stated reason, so not findings: `crates/dpaa2-cli/tests/common/mod.rs:3` and `crates/dpaa2-verify/tests/vacuity/mod.rs:6`.
- **Other `#[allow]`s in dpaa2-cli/src:**
  - `object/table.rs:26,43` (non_camel_case) and `error/refusal.rs:262` (unreachable_patterns) are macro-generated and justified.
  - `commands.rs:87` is in question; see PASS1-F4.
- **Commented-out code:** none found in dpaa2-cli/src, dpaa2-tools/src, or dpaa2-api/src/contract.
- **`ponytail:` markers:** the three in touched files are all marked with ceiling and upgrade path: `dpaa2-api/src/contract/fake.rs:975`, `dpaa2-mc/src/retry.rs:18`, `dpaa2-verify/src/board/fitcheck.rs:112`. No unmarked simplification of that class was found.
- **Direct stdio writes:** the only `eprintln!`/`println!` in dpaa2-cli/src (outside main.rs) and dpaa2-tools/src are the two TEST HOLD lines (carry 3).
- **Old flat command names in present tense:**
  - The `--container=` hits in `dpaa2-mc/src/restool.rs`, `portal_backend.rs:3384` and `fitcheck.rs:400` are legitimate restool argv.
  - Real hits are PASS1-F2 and PASS1-F3.
  - Board suites are excluded under protected item 9.

## `std::env::var` reads in non-test code of dpaa2-cli and dpaa2-tools (feeds carry 3)
| Site | Variable | Consumer |
|---|---|---|
| `crates/dpaa2-cli/src/main.rs:11` | NO_COLOR, CLICOLOR_FORCE, TERM, COLORTERM | `TerminalFacts` passed into `dpaa2_cli::run`. This is the single sans-io read point (design D2). Fine. |
| `crates/dpaa2-tools/src/engine.rs:2948` (`test_hold_from_env`) | `DPAA2CTL_TEST_HOLD_BEFORE_CHILD_POPULATION` | Called from `crates/dpaa2-cli/src/intent/apply/passes.rs:150`. The pause runs at `passes.rs:193` via `engine::run_test_hold` (engine.rs:2958-2967, `eprintln!` at :2960 and :2964). Board consumer: `models/board/V-ROLLBACK-1/V-ROLLBACK-1.sh:393`. |

## Findings
| ID | file:line | category | superseded-by | severity | disposition | verification |
|---|---|---|---|---|---|---|
| PASS1-F1 | `crates/dpaa2-tools/src/engine.rs:2948`, `:2960`, `:2964`; `crates/dpaa2-cli/src/intent/apply/passes.rs:150` | leak | — | breaks-a-claim | fix-in-change (merge with CARRY-3) | `grep -rn 'env::var\|eprintln!' crates/dpaa2-cli/src crates/dpaa2-tools/src` hits only main.rs; a test-only gate in non-test code gets a floor check |
| PASS1-F2 | `crates/dpaa2-verify/src/main.rs:37` | doc-drift | 3a2b4ce plus nested-cli task 4.1: dpaa2ctl's flag is now `--backend` (`crates/dpaa2-cli/src/cli.rs:147`) | misleads-a-reader | fix-in-change | `grep -n 'dpaa2-tools 5.5 spelling' crates/dpaa2-verify/src/main.rs` returns nothing |
| PASS1-F3 | `crates/dpaa2-api/src/plan/connect.rs:532`; `crates/dpaa2-tools/src/engine.rs:744`, `:1118`, `:1170`, `:2776` | doc-drift | d1ad3a6 (CONTEXT.md:145 "Plan … _Avoid_: dry-run, preview") and 3a2b4ce | carries-cost | drop-to a library vocabulary sweep in object-mutations tasks.md 4.1 (docs), or amend those 5 lines only | `grep -rn 'dry-run' crates/dpaa2-tools/src crates/dpaa2-api/src/plan/connect.rs` |
| PASS1-F4 | `crates/dpaa2-cli/src/commands.rs:86-87` | dead (probable) | Every parent now has commands (c284aae mc, a89838e/b023a62 intent, the object and systemd tasks); the allow dates from the 10fd8c1 scaffold | carries-cost | fix-in-change (fixup into 10fd8c1) if clippy stays clean without it; keep it if the `@parent` unit test needs it | Remove the allow, then `cargo clippy --workspace --tests -- -D warnings` |
| PASS1-F5 | `openspec/changes/nested-cli/specs/provisioning-cli/spec.md:135`, `:193` | constraint-hole | — | carries-cost | amend (Pass 3 owns) | `openspec` 2.2.0 `validate nested-cli --strict` exits 0 |
| PASS1-F6 | `scripts/checks/descriptor-ir.sh:43` | guard-drift | — | carries-cost | fix-in-change (fold into CARRY-8's bead `.40`) | `sh scripts/checks/quality-floor.sh` passes from the worktree with no env set, or the floor prints the hint up front |

What each finding is:
- **PASS1-F1** (Pass 2 owns this as part of carry 3): the test-only hold has two problems beyond R23.
  - The env read sits in the library, not in main.rs's single read point. The run function reads the process environment mid-command and so escapes the sans-io `run(args, …)` seam.
  - Both banners use `eprintln!` and bypass the stderr writer passed into `run`, so tests cannot capture them.
  - A malformed value refuses through `refusals::unclassified(refusal)`. That refusal is a library-formatted sentence naming an env var, so it is also a voice breach.
- **PASS1-F2:** the rustdoc says the `--southbound` forcing is "the dpaa2-tools 5.5 spelling". dpaa2ctl no longer has `--southbound` (it is `--backend` now), so the text is stale.
- **PASS1-F3:** library rustdoc still says `ensure`/`dry-run` in present tense for the read-only plan twin. There are about 32 "dry-run" mentions across library crates, most of them older than this change. These lines are comment-only and touched in this span.
- **PASS1-F4:** the comment reads "A parent with no command yet leaves `context` unused". It looks like scaffold residue.
- **PASS1-F5:** the pinned 1.5.0 accepts the change, but 2.2.0 strict flags two MODIFIED blocks that drop current-spec scenarios: "Unprivileged status stays honest" and "An unobservable link state stays honest".
  - The drop looks intentional: typed refusals (f448aba/64a67fe) reverse those scenarios into "a refused read fails the command".
  - But nothing in the delta says the scenarios are retired, and archive under a newer CLI will refuse.
  - Fix: retire them explicitly (REMOVED or a rename note) rather than copy them back.
- **PASS1-F6:** the floor does not pass from a linked worktree without `RESTOOL_PATH`. The sitting record says "floor green", but a reviewer can only reproduce that with an undocumented env var. The FAIL message does name the variable.

## Carries
| ID | location | category | superseded-by | severity | disposition | verification |
|---|---|---|---|---|---|---|
| CARRY-1 | `crates/dpaa2-cli/src/intent/plan/mod.rs:63` (`census: JsonOnly<Vec<Census>>`), built at `:221` from `budgets.rs:348`; `JsonOnly` cell is `report/mod.rs:182-187` (empty cell) | constraint-hole (renderer gap, not report-shape) | — | misleads-a-reader | fix-in-change (Pass 4 to confirm) | insta snapshot of the `intent plan` table shows the census rows |
| CARRY-2 | `crates/dpaa2-api/src/core/error.rs:77`; `crates/dpaa2-cli/src/error/report.rs:73`; `api/error/run.cue:4` | voice | — | breaks-a-claim | fix-in-change (CLI-side and catalogue only, no library change) | `grep -rn 'copied back\|errno' crates/dpaa2-cli/tests/snapshots` finds no table/stderr hit |
| CARRY-3 | `crates/dpaa2-tools/src/engine.rs:2921-2967`; `crates/dpaa2-cli/src/intent/apply/passes.rs:150`, `:193`; board consumer `models/board/V-ROLLBACK-1/V-ROLLBACK-1.sh:393` | leak / constraint-hole | — | breaks-a-claim | fix-in-change (Pass 2 to shape the move) | `grep -rn 'TEST HOLD\|TEST_HOLD' crates/*/src` finds no hit outside a dev-only cfg or verbose path; V-ROLLBACK-1 offline preflight still green |
| CARRY-4 | `crates/dpaa2-api/src/contract/recording.rs:68-71`, `:103-108`; `crates/dpaa2-cli/src/intent/apply/passes.rs:133-136` | constraint-hole | — | misleads-a-reader | Pass 2 to decide | Unit test: a fake that fails the Nth create produces an error report naming that act |
| CARRY-5 | `models/board/V-DPSW-5/V-DPSW-5.sh:110-120` (CAP_PROG filter `comm == "restool"`) | constraint-hole (tap scope) | — | breaks-a-claim (for rev 9) | fix-in-change or drop-to object-mutations tasks.md 4.1 | `grep -n 'comm ==' models/board/V-DPSW-5/V-DPSW-5.sh` shows dpaa2ctl in the filter |
| CARRY-6 | `openspec/changes/object-mutations/tasks.md` (23 lines; no match for dpci, dpdcei or dpdmai) | constraint-hole | — | misleads-a-reader | drop-to object-mutations tasks.md (new line) | `grep -nE 'dpci\|dpdcei\|dpdmai' openspec/changes/object-mutations/tasks.md` finds the line |
| CARRY-7 | `openspec/changes/nested-cli/tasks.md:23`; spec `openspec/changes/nested-cli/specs/provisioning-cli/spec.md:5-6`, `:16-20` | doc-drift (spec vs shipped) | — | misleads-a-reader | surfaced for the user's close-out call; not judged | — |
| CARRY-8 | `scripts/checks/shellcheck-suite.sh:14`; same pattern at `descriptor-ir.sh:32` and `cli-contract.sh:24`; `hook-anchored-refs.sh:24` and `hook-offload-tripwire.sh:21` silently `exit 0` | guard-drift | — | carries-cost (a gate silently skips) | fix-in-change (bead `.40` as written) | `GIT_DIR=$(git rev-parse --git-dir) sh scripts/checks/shellcheck-suite.sh` from the worktree prints no doubled path and no skip; self-test added to test-lints |

Detail on each carry:
- **CARRY-1:** the plan report type carries the census, and JSON carries it. The table deliberately blanks it through the `JsonOnly` wrapper, so this is a renderer choice, not a missing field. Five plan fields are `JsonOnly`: unchanged, routes, warnings, drift, census. The fix is to give census a table section in the CLI renderer only.
- **CARRY-2:**
  - **Cause:** E0500 has no catalogue `detail`. `Reason::from(&Error)` takes the catch-all arm `_ => Self::new(code, error)` (report.rs:73), so the library's Display text becomes the sentence.
  - **Status byte is already in JSON:** `firmware_status` is set for `PortalAmbiguous{status:Some}` at report.rs:76-81. The raw errno is not a JSON field.
  - **Siblings:** every library error variant reaching the catch-all arm speaks in library words. That is Pass 4's sibling sweep.
  - **Fix:** a catalogue detail for E0500, plus a `Detailed` impl for PortalAmbiguous and McStatus.
- **CARRY-3:**
  - **Gate:** the env var above, read inside library code (see PASS1-F1).
  - **Banners:** `eprintln!` to the process stderr on every product run that sets the variable.
  - **Only consumer:** V-ROLLBACK-1 step 2. That suite passed rev 12 at 5.10. Hold history: rev 9 in the README (`models/board/README.md:208`), and ADR-0024.
  - **Can it leave the product path?** Yes. Options:
    - (a) gate parse and run behind a dev-only cargo feature or `cfg`, with the board build enabling it;
    - (b) read the variable in main.rs and pass it through `run`/`Context`, with the banners going to the injected stderr at `-v`.
  - **R23 compliance needs (a).** (b) fixes only the sans-io leak.
  - A floor check that greps non-test `src/` for `env::var` outside main.rs would have caught this (the rule-amendment candidate).
- **CARRY-4:**
  - **The seam records only acts that succeeded.** `record()` is "Called only on a verb that returned `Ok`". A failing create returns early through `?` before anything is recorded.
  - **The error carries no step either.** `Run::Failed { error, disposition }` holds no act identity, so the failed act's name is lost at the seam.
  - **The CLI can still fix it without touching the library.** It can wrap its own presentation-side decorator around `Recording` that remembers the verb and label in flight, or name the act the engine pass was in (grow, ports, containers, population, links) from `passes()`, which already knows the pass. That keeps it inside R27.
  - **Only a per-act name with object identity needs more.** That means `recording.rs` or `ActuationRecord` gaining an attempted-act record, which is a library change.
  - Pass 2 decides.
- **CARRY-5:** the tap is a system-wide bpftrace filter on `comm == "restool"` with restool's SEND_MC_COMMAND. On the portal backend, dpaa2ctl issues the ioctl itself (comm `dpaa2ctl`), so only restool children and the suite's own restool read-backs are seen.
  - **Cause:** tap scope, not suite backend selection. The suite never pins a backend; no `--backend` appears in the script.
  - **Rev 9 inherits it** unless object-mutations task 4.1 names the widened filter. Today 4.1 (`openspec/changes/object-mutations/tasks.md:22`) mentions only traffic and teardown.
- **CARRY-6:** confirmed. No object-mutations task names the on-hardware proof of the dpci, dpdcei and dpdmai object show reads. The only text is task 4.1, which covers docs and the V-DPSW-5 rev 9 re-sit. That absence is itself the finding. Disposition: add a 4.x line ("after create, `object show dpci|dpdcei|dpdmai` read on the board, banked in a verdict").
- **CARRY-7:**
  - **Bead `.45`:** IN_PROGRESS. Its prerequisite `t799.14` is OPEN.
  - **What 1511ec3 marked:** only tasks.md (`[Parked: …]`), not the spec.
  - **The spec still claims the shipped scope.** The requirement says `check` "SHALL … report every refusal that needs no board", and the scenario "Check needs no board" says an invalid file "reports each refusal". Today check runs only the loader.
  - Pass 3 to confirm.
- **CARRY-8:**
  - **The defect still holds.** Simulated without committing: with the hook environment's `GIT_DIR` exported, `git -C scripts/checks rev-parse --show-toplevel` returns `<checkout>/scripts/checks`, the doubled path the bead describes.
  - **9c07d68 fixed only `descriptor-ir`'s restool lookup,** not root resolution, and no check script's root resolution changed in the span.
  - **Siblings with the same pattern:** `descriptor-ir.sh:32` and `cli-contract.sh:24`. `hook-anchored-refs.sh:24` and `hook-offload-tripwire.sh:21` silently `exit 0`.
  - **Gates archive?** Not technically: the floor itself passes without hook env. But a pre-commit gate silently skips for every commit made from a linked worktree, which is how this change was built.

## Footer
- **Read:**
  - The brief, in full.
  - Both floor logs and both openspec validate captures.
  - Code: `quality-floor.sh`, the root lines of `descriptor-ir.sh`, `pre-commit-lints.sh`, `.githooks/pre-commit`, the 9c07d68 stat, dpaa2-cli `main.rs`, `passes.rs:100-200`, `engine.rs:2915-2967`, `recording.rs:56-108`, `error/report.rs:55-120`, `api/error/run.cue` E0500/E0501, `intent/plan/mod.rs:55-66`, `report/mod.rs:182`, and `commands.rs:82-92`.
  - Suites, specs and tasks: the V-DPSW-5 tap header, the V-ROLLBACK-1 hold line, object-mutations tasks.md, the provisioning-cli delta around check and the two MODIFIED blocks.
  - Beads `.40`, `.45` and `t799.14`.
- **Deliberately not read:** snapshots and trycmd cases; board-suite bodies beyond the carry lines; epic notes and bead `.27`; ADR texts; object-mutations content beyond carries 5 and 6. `cue vet` was not run separately; the floor's `cli-contract.sh` gate covers it and passed.
- **Open questions:**
  1. Should the floor document or auto-derive `RESTOOL_PATH` for linked worktrees (PASS1-F6)? Fold it into `.40`?
  2. Should the change pin the openspec CLI to 1.5.0 for archive, or retire the two dropped scenarios now so newer CLIs accept it (PASS1-F5)?
  3. Carry 3: is a dev-only cargo feature acceptable for the V-ROLLBACK-1 board build? That is the user's ruling on R23 versus the ADR-0024 witness.
