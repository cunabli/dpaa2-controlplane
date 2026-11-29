# Pass 1: residue, deferrals and verify re-run (mc-portal-backend @ 4fb1195)

Two items break claims and are new, not pre-logged: the firmware assertion never runs on the production portal path (carry 7), and one committed test file `include_str!`s four gitignored files. `openspec validate` fails. The floor and the full test suite are green.

## Headline verify results
- **quality-floor.sh: PASS**, exit 0. All steps ran: shell-sanity, shellcheck-suite, label-lookups, string-slots, gate-coverage, descriptor-ir, build, fmt, clippy (with and without `--tests`), doc. The floor does not run `cargo test`. The pre-commit hook runs only `ledger_lint`.
- **cargo test --workspace: green.** 1,593 passed, 0 failed, 0 ignored, across 44 result lines. No suite failed.
  - Unit tests per crate: dpaa2_api 492, dpaa2_hal 139, dpaa2_mc 249, dpaa2_verify 247, dpaa2_tools 92, dpaa2_config 58, dpaa2_trace 3, dpaa2ctl 8.
  - Notable integration binaries: portal 54, shim 60, dprc_convergence 30, board_artifacts 25, vrollback1_intents 14, board_facts_pins 9, capture_corpus 8, convergence 8, admission_oracle 7, dpdmux_replay 7, rollback_cli 7, render 16, compile_fail 1, plus the v*_intents preflights (1–2 each).
  - My parse folded doc-test counts into the preceding binary's line.
- **descriptor-ir idempotence: PASS.** The second `sh scripts/checks/descriptor-ir.sh` printed `PASS: descriptor-ir`. `git status`/`git diff -- data/` are empty, so there is zero diff over data/.
- **`pnpm openspec validate mc-portal-backend`: FAIL** (openspec 1.5.0), 3 errors, all "must contain SHALL or MUST":
  - mc-backend: "Portal refusals equal restool's, or diverge recorded-better"
  - mc-portal-transport: "Frame encode and decode are pure functions"
  - provisioning-cli: "The incident lever is visible in the run report"
  - Each of these requirements does contain SHALL, but later in its body. The SHALL-first-line explanation was a hypothesis and does not fit "Frame encode", whose body opens with a sentence containing SHALL. The trigger is unconfirmed: run `openspec show mc-portal-backend --json --deltas-only` to see what the parser extracts.
  - The same class also fails at `validate --specs` for base capacity-census, reconciler, rollback and the untracked mc-portal-transport, and for portal-carried-surface. So the class pre-dates this change, but it blocks this change's archive. → PASS1-F3.

## Tree state
`git status`: clean tracked tree. Untracked entries: `.beads.gate.lock`, `.claude/agents/`, `models/helpers/__pycache__/`, `tmp/` (all named out of scope), `openspec/changes/mc-portal-backend/review/` (this review), and `openspec/specs/mc-portal-transport/` (carry 1). `results/` is gitignored (`.gitignore:14 /results`) and present only on this machine → PASS1-F2.

## Scaffolding and stale-wording sweep
- **`todo!`, `dbg!`, TODO/FIXME/XXX/HACK: none.**
- **`unimplemented!`**: only in the five trybuild compile-fail witnesses (`crates/dpaa2-hal/tests/compile_fail/*.rs`). They are intended there.
- **`#[allow(dead_code)]`**: one hit, `crates/dpaa2-verify/tests/board_suites/mod.rs:6` (epic commit 42d570e). It is the usual shared-test-module idiom and gives its reason. Acceptable, no finding.
- **Commented-out code:** a heuristic grep found none.
- **"NotCarried retires at 7.4":** none. `design.md:102` carries the re-anchored "not at 7.4" wording.
- **Markdown-ledger wording:** none.
- **`CmdId` in prose:** none.
- **create_args parser promise:** one conditional sentence at `design.md:334-335` → PASS1-F5 (minor).
- **unsafe:** the only `unsafe` block is `crates/dpaa2-hal/src/core/portal.rs:145`, under a scoped `#[allow(unsafe_code)]` at `:138` with a SAFETY comment. The other hits are lint config and doc comments:
  - workspace `Cargo.toml:36` sets `forbid`
  - `crates/dpaa2-hal/Cargo.toml:28` sets `deny`
  - `crates/dpaa2-mc/src/lib.rs:7` and `restool.rs:6-7` say "no unsafe"

  The "unsafe confined to portal.rs" claim holds.
- **ponytail markers:** the epic added one, `crates/dpaa2-verify/src/board/referee.rs:169` (b0f80b6), and it is marked. The portal retry backoff reuses `PORTAL_OPEN_BACKOFF`, which is already marked at `crates/dpaa2-mc/src/restool.rs:70`. I found no unmarked simplification of that class.

## Carry classification
| # | Located at | Classification | Suggested disposition |
|---|---|---|---|
| 1 | `openspec/specs/mc-portal-transport/spec.md` (untracked, mtime 19:29:57, 3 min after the 4fb1195 seal at 19:26:51) | **A premature archive sync, partly reverted** (inferred from mtimes; I could not see what ran). It is not a CLI side effect. The evidence: the three tracked sibling base specs (mbt-harness, mc-backend, provisioning-cli) have identical mtimes of 19:31:42.47–.48 but content equal to HEAD, so they were written and then restored (git restore/checkout). Only the new, untracked capability dir survived. Its content is the change delta reformatted the way a sync rebuilds a new spec: `# Spec Delta` became `# mc-portal-transport Specification`, `## ADDED Requirements` became `## Requirements`, blank lines dropped, 8 of 8 requirements present. So it is identical in substance to what archive would write. | **Delete before archive.** Archive will regenerate it. Leaving it risks the ADDED requirements colliding as "already exists" (I did not test this). Verify: `git status --short openspec/specs` is empty, then archive. |
| 2 | bead `lah` OPEN; `bd show lah` CHILDREN: 0 open, and no open `lah.*` in `bd list --status open --limit 500` | Nothing else rides it | Main loop closes it at archive. Not a finding. |
| 3 | bead `b70` OPEN; all five DEPENDS-ON closed (v8n, 6pd, eim, 9sm.3, chn); acceptance ("bd ready lists it + user go") was met when #10 was proposed (9064bf8, 2026-11-06) | Vestigial gate | Close with reason: "gate satisfied 2026-11-06, #10 proposed 9064bf8 and delivered 4fb1195". |
| 4 | Every named bead resolves: 2ft, c76, djr, t4s, 6h9, v9g, 2f9, cwn, ixr, 4m0, 4nx, 5u1, 9zr, dla, asm, qtk, flx are OPEN, jrr is DEFERRED, 94k is OPEN. The t4s drift pin is at `crates/dpaa2-mc/src/wire.rs:808,861,969,1002,1028` and `portal_backend.rs:1389`. | Recorded | Leftovers with no bead: PASS1-F1 (Asserted), PASS1-F2 (results/ fixtures), PASS1-F3 (validate), PASS1-F4 (vacuity reach). |
| 5 | bead `0gc` CLOSED 2026-11-21; its close reason records the 7.x grilling ruling. Code: `crates/dpaa2-hal/src/families/dprc.rs:714-715` `CreateContainer(pub u32, pub Option<Label>)` with "None is the all-zero label field (bead 0gc)". | Recorded, not silently absorbed. The brief's wording ("flags:None, no label") is slightly off: it shipped as an `Option<Label>` operand at the hal level. | Recorded-acceptable. |
| 6 | **V-LINK-5:** durable, at `crates/dpaa2-verify/tests/board_artifacts.rs:167-177` (RETIRED plus `PLAN_DRIFT = ["V-LINK-5"]`, lah.25.4). **The 2 semantic PLAN_DRIFT re-blesses (V-DPCI-1 link_up, V-DPRC-1 driver_bound):** no repo or bead record. Also, the brief's "12 drifted plans under exact PLAN_DRIFT" does NOT match HEAD: PLAN_DRIFT has one entry. **restool pin d9fbfc6/lf-6.6.52:** already recorded in `data/_fixtures/accept.cue:13-14`; the sibling checkout is environment state. **Offload-tripwire reword and mise pin:** session or user tooling, with no mise file in the repo. | Mixed | The 2 semantic re-blesses need a bead if they are still live. Reconcile the "12" against HEAD (open question). The rest stays user-tracked. |
| 7 | `crates/dpaa2-mc/src/portal_backend.rs:518-541` (`PortalMc::open`) and `:455-464` (`ReopeningPortal::carry`) | **Confirmed gap.** `Asserted` is never used in dpaa2-mc or dpaa2-tools; `grep -rn Asserted crates/dpaa2-mc crates/dpaa2-tools` is empty. It is minted only in hal tests and the sweep. The capability self-read that lah.9's grilling slotted "beside the 2.4 Asserted firmware witness" shipped as `HeldCapabilities::read` at `:534`. The firmware witness did not. | PASS1-F1 → follow-up bead. |
| 8 | Each fix has an offline pin naming its rev:<br>• **rev 6:** `crates/dpaa2-api/src/plan/admission.rs:496` (plus `:114`), `crates/dpaa2-tools/src/engine.rs:5390`, `crates/dpaa2-tools/tests/vrollback1_intents.rs:245,255`<br>• **rev 9:** `crates/dpaa2-mc/src/restool.rs:3345` (plus `:141`), `vrollback1_intents.rs:510`<br>• **rev 10:** `vrollback1_intents.rs:571-662`, `crates/dpaa2-tools/tests/render.rs:425`<br>• **Twin side:** `models/intent/main.qnt:45-46` | Present | Recorded-acceptable, except the rev-10 pins compile against gitignored files (PASS1-F2). |
| 9 | Lint at `crates/dpaa2-tools/tests/vrollback1_intents.rs:860` (`every_suite_grep_is_preflighted_or_named_live_only`). It reads only `models/board/V-ROLLBACK-1/V-ROLLBACK-1.sh` (`:827`). README `models/board/README.md:177-189` says "Three rules hold for every suite". | Partial: covers 1 suite. It runs under `cargo test`, not quality-floor.sh. | PASS1-F4 → follow-up bead. |
| 10 | `crates/dpaa2-trace/Cargo.toml`: `[dependencies]` is empty. Dependents: api, mc, tools, verify. `Attempt` fields (seq, command, outcome, family, verb) at `crates/dpaa2-trace/src/core/capture.rs:38-48`; family, verb and outcome have consumers in mc/verify. | Holds (zero-dependency leaf below dpaa2-api) | Pass 3 owns the N+1 tee depth. Recorded-acceptable. |

## Findings
| ID | file:line | category | superseded-by | severity | disposition | verification |
|---|---|---|---|---|---|---|
| PASS1-F1 | crates/dpaa2-mc/src/portal_backend.rs:518 | constraint-hole: the production `PortalMc::open` seats `ReopeningPortal` with no `Asserted` wrap and no GET_VERSION anywhere in dpaa2-mc. Spec mc-portal-transport "Single-version firmware assertion at startup" (delta `specs/mc-portal-transport/spec.md:80-89`) and task 2.4 ("before any other command") hold only at hal level, not on the shipped path. | — | breaks-a-claim | follow-up bead: wrap the carrier in `Asserted::new` in `PortalMc::open` (one assertion per backend, before the first command); or amend the spec to a hal-level claim | `grep -rn 'Asserted' crates/dpaa2-mc/src` is non-empty, plus a portal_backend test: a mismatching GET_VERSION makes open refuse with zero further frames carried |
| PASS1-F2 | crates/dpaa2-tools/tests/vrollback1_intents.rs:616 (also :617, :661, :662) | constraint-hole: `include_str!("../../../results/V-ROLLBACK-1-rev10/…")` reads four files that are gitignored (`.gitignore:14 /results`; `git ls-files results` = 0). On a fresh clone, `cargo test`, and therefore the floor's `cargo clippy --tests`, fails to compile. Added by ca2551f. | — | breaks-a-claim | amend: commit the four captures as tracked fixtures (inline consts like the sibling v*_intents, or `tests/snapshots/`) | `git ls-files` covers every `include_str!` target: `grep -rnoE 'include_(str\|bytes)!\("[^"]*results/' crates/` is empty; then the floor passes in a fresh `git worktree` |
| PASS1-F3 | openspec/changes/mc-portal-backend/specs/provisioning-cli/spec.md:23 (also mc-backend/spec.md:70, mc-portal-transport/spec.md:12) | constraint-hole: `openspec validate` fails, which blocks /opsx:archive. The trigger is unconfirmed: each requirement contains SHALL later in its body. | — | breaks-a-claim | amend: reword each requirement until validate passes (first run `openspec show mc-portal-backend --json --deltas-only` to see what the parser extracts). The 3 pre-existing base-spec failures (capacity-census/reconciler/rollback) go to a separate bead. | `pnpm openspec validate mc-portal-backend` exits 0 |
| PASS1-F4 | models/board/README.md:180 vs crates/dpaa2-tools/tests/vrollback1_intents.rs:827 | guard-drift: the README claims the grep-vacuity rule for every suite, but the lint `include_str!`s only V-ROLLBACK-1.sh. The other committed suites with preflights (V-ADMIT-1, V-MVP-1, V-DPCON-1, …) are unlinted. | — | misleads-a-reader | follow-up bead: generalize `suite_step_greps` over every suite that has a preflight file, or scope the README sentence to V-ROLLBACK-1 | mutation: add an unnamed `grep -q` to V-MVP-1.sh; `cargo test -p dpaa2-tools` fails |
| PASS1-F5 | openspec/changes/mc-portal-backend/design.md:334 | stale: "the flag parser is built only when a campaign suite needs portal-side overrides" still reads as pending | lah.22.3 closed wont-do (protected item 6) | misleads-a-reader | amend: append "(no campaign suite needed one; lah.22.3 closed wont-do)" | `grep -n 'lah.22.3' openspec/changes/mc-portal-backend/design.md` |
| PASS1-F6 | openspec/specs/mc-portal-transport/spec.md:1 | stale artifact: an untracked premature sync output (carry 1) | archive sync run at 19:29:57, tracked siblings restored at 19:31:42 | carries-cost | delete before archive | `git status --short openspec/specs` is empty |

## Footer
**Read:**
- the brief in full
- `quality-floor.sh` and its output
- the full `cargo test` output
- descriptor-ir re-run plus `git status data/`
- openspec validate (change, `--specs`, portal-carried-surface)
- carry-1 diffs and mtimes
- the portal.rs unsafe site
- `portal_backend.rs:455-550`
- hal `firmware.rs` grep
- `vrollback1_intents.rs:820-900` and its `results/` references
- README "Sitting vacuity"
- `board_artifacts.rs:165-177`
- `design.md:320-344`, `tasks.md:32-34` and `:128-147`
- bd show for lah, b70, 0gc, lah.9 and the 21 deferral beads
- blame on the ponytail and `allow(dead_code)` sites
- the ca2551f stat

**Deliberately not read:** hal family encoders and data/ residents (Pass 2), engine/dispatch/trace internals beyond carry 10's dependency check (Pass 3), ADRs, ROADMAP and mc-status (Pass 4), board suites and VERDICTS (Pass 5), portal-carried-surface content, `.claude/worktrees/*` (stale worktree copies surfaced in greps and were ignored).

**Open questions:**
1. The brief's "12 drifted plans / 2 semantic under exact PLAN_DRIFT" vs HEAD's single-entry `PLAN_DRIFT=["V-LINK-5"]`: is the 12-plan set uncommitted session state? If so, carry 6's two semantic re-blesses have no durable record.
2. Who ran the 19:29 archive sync and restore? The disposition (delete) is the same either way.
3. Did `openspec validate mc-portal-backend` ever pass at a seal, or did a CLI upgrade outside package.json bring in the stricter SHALL check?
