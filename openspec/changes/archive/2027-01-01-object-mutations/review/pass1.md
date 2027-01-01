# Pass 1 — Residue, deferrals, and verify re-run

## Gates

**`scripts/checks/quality-floor.sh`: PASS, exit 0.** One run, no retry. Capture: `target/gate-logs/review-pass1-floor.log`. No lane is non-green.

| Lane | Result |
|---|---|
| shell-sanity, shellcheck-suite, label-lookups, string-slots, gate-coverage, test-process-refs, test-root-constants | pass |
| descriptor-ir, embedded-inputs | PASS |
| cli-contract | PASS, 243 JSON snapshots |
| env-reads | PASS, 214 files |
| process-refs snapshots | 0 hits, 0 allowlisted, 0 stale rows |
| process-refs literals | 0 hits, 75 allowlisted, 0 stale rows |
| root-constants | 0 hits, 3 allowlisted, enforcing |
| cargo build, fmt, three clippy steps | pass |
| `cargo test -q --workspace` | 2788 passed, 0 failed, 0 ignored (95 result lines) |
| `cargo test -q -p dpaa2-cli --features board-witness` | 570 passed, 0 failed, 0 ignored (10 result lines) |
| `cargo doc --workspace --no-deps` | pass, with 2 distinct rustdoc warnings (PASS1-F4) |
| suite-vacuity | pass, 11 suites reached, V-OBJECT-1 among them |

**`openspec validate object-mutations --strict`:** valid.

**`git status`:** only `models/helpers/__pycache__/` and `openspec/changes/object-mutations/review/` are untracked. No tracked file is modified.

**Residue sweep (771 change-touched files that still exist):**
- `todo!`, `unimplemented!`, `dbg!`, `#[expect(dead_code)]`, `#[ignore]`: none. There is no `#[ignore]` anywhere under `crates/`.
- The family-table equality test carries no ignore: `crates/dpaa2-cli/tests/object/table.rs:155`, `the_rows_offer_exactly_the_mutating_verbs_the_library_carries`.
- `allow(dead_code)`: two hits, both test support and neither added by this change (`crates/dpaa2-cli/tests/common/mod.rs:3`, `crates/dpaa2-mc/tests/contract/mod.rs:732`).
- `ponytail:` marks: four hits, none added by this change (`crates/dpaa2-api/src/contract/fake.rs:1341`, `crates/dpaa2-api/src/core/model.rs:591`, `crates/dpaa2-verify/src/board/livediff.rs:559`, `scripts/checks/leak-scan.sh:20`).
- Commented-out code: none found on added `.rs` lines (pattern-based sweep).
- Pending `.snap.new` files: none.

**Root constants the detector of task 3.9.4 would miss:** none found. The patterns were widened to `dprc.1` inside longer strings, non-const `Dprc(1)` and `DprcId(1)`, comparisons of a raw id with 1, and uses of the named constants. The remaining uses are all accounted for:

| Use | Status |
|---|---|
| `crates/dpaa2-mc/src/restool.rs:61` `DEFAULT_CONTAINER` | Allowlisted. Its one production use is the `--root` default, `crates/dpaa2-cli/src/cli.rs:62`. |
| `crates/dpaa2-api/src/contract/fake.rs:340` `DEFAULT_ROOT` | Allowlisted. The fake is compiled only for tests and the `testkit` feature. |
| `crates/dpaa2-api/src/contract/recording.rs:383` `BOARD_ROOT`, compared at `:390` | Allowlisted; removal is assigned to bead 4g87, outcome O6. `Recording` itself is built in production (`crates/dpaa2-tools/src/orchestration/pipeline.rs:192`). The constant is read only on its `WireControl` path. The `.actuate(` calls found in dpaa2-tools and dpaa2-cli are in the object code, not the intent run, so the allowlist reason holds. |
| `Family::Dprc, 1` in `crates/dpaa2-api/src/intent/compiled.rs:657` and `intent/derive.rs:804` | Object key ordinals, not a root. |

## Findings

| ID | file:line | category | superseded-by | severity | disposition | verification |
|---|---|---|---|---|---|---|
| PASS1-F1 | Bead `dpaa2-controlplane-flx`, entry "nested-cli 6.3.1 (zkxr.52)"; code at `crates/dpaa2-mc/src/runner.rs:105-110` | stale: the entry says the runner prints `failed (exit Some(1))` and names this change's 4.1 sweep as owner. The code now prints `failed with exit code 1`. | Commit 'fix(mc): a failed restool run says its exit code in plain words' (task 4.1, R166) | misleads-a-reader | amend: add a "done" line to the flx entry | `bd show dpaa2-controlplane-flx \| grep -n -A6 'nested-cli 6.3.1'` shows the done line; test `a_failed_run_names_its_exit_code_or_the_signal_in_plain_words` passes |
| PASS1-F2 | Bead `dpaa2-controlplane-t4s`, `Acting` entry; `crates/dpaa2-tools/src/orchestration/mutation/command.rs:339`, `mutation/lifecycle.rs:145`, `mutation/interface.rs:317`, `mutation/families/dprc.rs:117`, `crates/dpaa2-mc/src/pool.rs:146`, `crates/dpaa2-mc/src/populate.rs:385` | stale: the entry makes deletion depend only on the engine driving wire primitives. The object verbs and the adapter's pool and populate passes also wrap their backends in `Acting`, so that condition alone does not free it. | Mutation tasks landed after the 1.1.1 entry (1.2 through 3.5) | misleads-a-reader | amend: t4s names all three user groups and cross-references bead 4g87, which does not mention `Acting` | `grep -rln 'Acting::new' crates/dpaa2-tools/src crates/dpaa2-mc/src` matches the users the entry lists |
| PASS1-F3 | `crates/dpaa2-cli/src/object/families/dpio.rs:12`, `crates/dpaa2-cli/src/object/families/dpcon.rs:12` | leak: the frontend's option defaults come from the adapter crate (`dpaa2_mc::pool::default_dpio_cfg`, `dpcon_default_priorities`). The flx layering entry names only the engine as caller and omits `dpcon_default_priorities`. design.md's two debts do not cover it. | n/a (new since the 1.1.1 entry) | carries-cost | drop-to `dpaa2-controlplane-flx`, extending the pool/populate entry; Pass 2 judges whether it also goes to 4g87 | `grep -rn 'dpaa2_mc::pool' crates/dpaa2-cli/src` returns only what the entry names |
| PASS1-F4 | `cargo doc` lane, `target/gate-logs/review-pass1-floor.log:637-649`; `.github/workflows/ci.yml:76` | guard-drift: the floor runs `cargo doc` without `-D warnings`, while the CI Docs job sets `RUSTDOCFLAGS: -D warnings`. Two `redundant_explicit_links` warnings in `dpaa2-mc` therefore pass the floor and would fail a CI job run with this toolchain. The warnings print no source path. No doc link added by this change in `dpaa2-mc` or `dpaa2-verify` matches, so they look older than the change; not proven against `main`. | n/a | carries-cost | drop-to `dpaa2-controlplane-flx`: remove the two redundant links and give the floor the CI flag | `RUSTDOCFLAGS='-D warnings' cargo doc --workspace --no-deps` exits 0 |

## Carries

Carry 7 is classified in full. The others have a location and a first classification for their owning pass.

| ID | file:line | category | superseded-by | severity | disposition | verification |
|---|---|---|---|---|---|---|
| CARRY-1 (Pass 2) | Admit piece: `crates/dpaa2-tools/src/orchestration/mutation/edge.rs:84-100`. `PairEnd` and `OtherEnd`: `mutation/families/dpci.rs:29`, `:45`, built at `:51`. `act_on_the_wire`: `mutation/command.rs:410`. `ActError` constructors: `crates/dpaa2-api/src/contract/act.rs:116-170`. Fake hooks: `crates/dpaa2-api/src/contract/fake.rs:165` onward. | simplify (to judge) | n/a | carries-cost | All five exist as described. Admit does run before the plugs. Point for Pass 2: `OtherEnd::new` checks against the object it is given, but `OtherEnd` does not keep it, so the type does not bind the peer to the object later connected. | Pass 2 judgment |
| CARRY-2 (Pass 3) | `openspec/changes/object-mutations/proposal.md:34-36` ('alters no business logic', 'never filled here'), `:40-41` (library operations out of scope), `:58-62` (crate touched, 'Two stated library exceptions') | doc-drift | R49 to R52 | misleads-a-reader | fix-in-change: bracketed supersession notes. None of the three passages has one. Pass 3 sweeps design.md. | `grep -n -A3 'alters no business logic' openspec/changes/object-mutations/proposal.md` shows a note |
| CARRY-3 (Pass 3) | `README.md:62-66` (usage rows), `README.md:74-78` (behaviour paragraph), `docs/adr/0029*:85` (decision 9), `api/README.md:104` (`invalid` rule) | voice | n/a | misleads-a-reader | Located, not judged. | Pass 3 reading |
| CARRY-4 (Pass 4) | `openspec/changes/object-mutations/design.md:430-431` (no-assign claim), `:438-449` (fake differences) | unproven | n/a | carries-cost | Likely fix-in-change, by offline test. The fake's audit as it stands does not suffice: its plug entries are only `plug_dpsw` and `plug_dpdmux` (`crates/dpaa2-api/src/contract/fake.rs:1455`, `:1459`), and no push is worded as a `dpni` assign. The test needs one more audit entry or a counting wrapper. | New test fails when a second assign is issued |
| CARRY-5 (Pass 4) | `models/orchestration/mutation.qnt`; `crates/dpaa2-verify/tests/mutation_replay.rs:231` (`every_frozen_verdict_rederives_through_judge`, the only `#[test]` the grep found there); `crates/dpaa2-tools/src/orchestration/mutation/verdict.rs`, `check.rs` | unproven | n/a | breaks-a-claim if a row is missing | The mutation verdict has a replay test. That file shows no separate test by name for the check, plug refusal, dpci, endpoint-role or demux judgments; Pass 4 must look elsewhere or record them missing. | Pass 4 table |
| CARRY-6 (Pass 3) | `openspec/changes/object-mutations/specs/` against `openspec/specs/cli-command-tree/spec.md:27`, `:42`; `mc-backend/spec.md:354`; `reconciler/spec.md:725` | doc-drift | n/a | breaks-a-claim if wrong | All four MODIFIED headers match a base header exactly. ADDED count is 8. Whole-requirement restatement and duplicate SHALLs are not checked. | Header grep done; Pass 3 compares bodies |
| CARRY-7 (own) | Beads `dpaa2-controlplane-flx` and `dpaa2-controlplane-t4s` | stale in part | See PASS1-F2, PASS1-F3 | misleads-a-reader | drop-to flx and t4s confirmed as homes, after the amendments in F2 and F3. Detail below. | Commands in F2 and F3 |
| CARRY-8 (Pass 4; user decides owner) | `models/board/README.md:114` (V-DPSW-5 row); `docs/upstream/findings.md:451-504` (finding 52) | doc-drift | n/a | misleads-a-reader | The ledger row records both the lead and the condition ('attacked offline before any re-sit'). Finding 52 records the failed probe and the Oops, but neither the open question nor the no-re-sit condition. Proposed: amend finding 52 with one sentence. Surface ownership to the user. | `sed -n 451,504p docs/upstream/findings.md \| grep -i 're-sit'` returns a line |
| CARRY-9 (Pass 3) | `design.md:392` (Not offered), `:404` (exposed by no verb); `crates/dpaa2-tools/src/orchestration/mutation/table.rs`; `scripts/ls-main` of the restool tree: `process_addmux` :377, `process_addsw` :591, `process_addni` :837, `process_listni` :1037, `process_listmac` :1086, `process_delete` :1200 | unproven | n/a | breaks-a-claim if an act is missing | Located, not judged. Two items to weigh: `ls-main` issues `restool dprc sync` (:473, :722, :1023), and design.md says the rescan has no verb. | Pass 3 act-by-act list |

**Carry 7 detail, each entry checked in source:**

| Entry | Result |
|---|---|
| flx, pool/populate layering (1.1.1) | True. `crates/dpaa2-mc/src/pool.rs` and `populate.rs` are generic over `McControl`/`KernelControl` and import `RestoolMc` only in pool.rs's test module. `crates/dpaa2-tools/src/engine.rs:62-63` imports all six named functions. Caller list incomplete (F3). |
| flx, `create_dpio_seat` | True. `crates/dpaa2-mc/src/pool.rs:231` still returns plain `Error`, and its only caller is the unit test at `:733`. |
| flx, target layout (R53) | True. `orchestration/pipeline.rs` and `orchestration/mutation/` exist; `engine.rs`, `link.rs` and `status.rs` are flat; the gate is in `lib.rs:58-96`. |
| flx, `driver_of` beside `bound_driver` (3.3) | True. `crates/dpaa2-api/src/contract/kernel.rs:128`, `:139`, `:169`. |
| flx, two entries from 3.4 | Correctly retracted in the bead. The `UplinkHeld` text (`crates/dpaa2-api/src/plan/dpdmux.rs:168-171`) and E0411 (`api/error/board.cue:190`) no longer say an uplink cannot be disconnected. |
| t4s, `Acting` | True that it exists with one verb table (`crates/dpaa2-api/src/contract/act.rs:202`, `:252`). Retirement condition incomplete (F2). |

## Footer

**Read:** the brief in full; the floor script and its capture; `root-constants.sh` and its allowlist; the relevant entries of beads flx, t4s, 4g87, zkxr.38, zkxr.75 and zkxr.76 (grep extracts); proposal.md lines 30-62; design.md lines 370-460; finding 52; part of the V-DPSW-5 ledger row; the source sites cited above.

**Deliberately not read:** the delta spec bodies, ADR texts, `mutation.qnt`, snapshot contents, the other ledger rows, and the bodies of the `ls-main` functions. These belong to Passes 2 to 4. Commented-out code was swept only in `.rs` files. `quint verify` was not run.

**Open questions:**
1. Which two doc links in `dpaa2-mc` raise the rustdoc warnings, and are they on `main` too? (F4)
2. Is the kernel rescan (`restool dprc sync`) an operator act under the epic's promise? (CARRY-9)
3. Who owns the failed interface-driver probe? The user names the owner. (CARRY-8)
