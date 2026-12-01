# Pass 1: residue, deferrals, and verify re-run (tier-c-families)

HEAD is 5efcf68. Every offline gate is green and the working tree is clean apart from the expected untracked entries. I found six issues (F1–F6). None of them breaks the core promise. The two that matter most:
- **F4:** the ROADMAP names a closed bead as a quality debt's home.
- **F6:** nothing in the code fails if a ledger row reads restool again (the claim is checked against the data, but no test enforces it).

## Gate re-run results

| gate | result | headline counts |
|---|---|---|
| `bash scripts/checks/quality-floor.sh` (end to end) | **PASS** (EXIT 0) | All steps green: shell-sanity, shellcheck-suite, label-lookups, string-slots, gate-coverage, descriptor-ir (PASS), embedded-inputs (PASS), cargo build, fmt --check, clippy `-D warnings` (lib and --tests), capture_corpus **8/8**, cargo doc, suite-vacuity **1/1** (reaches V-HAL-1, V-ROLLBACK-1, V-TIERC-S1-1, V-TIERC-S2-1). Output saved to `/home/caguado/.claude/jobs/1820f5ad/tmp/qf.txt` |
| `cargo test --workspace` | **PASS** (EXIT 0) | 91 test binaries: **1928 passed, 0 failed, 0 ignored**. Every suite is green. Output saved to `/home/caguado/.claude/jobs/1820f5ad/tmp/cargotest.txt` |
| `pnpm openspec validate tier-c-families --strict` | **PASS** | "Change 'tier-c-families' is valid" |
| `git status` | **clean** | Untracked: `.beads.gate.lock`, `.claude/agents/`, `models/helpers/__pycache__/`, `tmp/`, plus `openspec/changes/tier-c-families/review/`. That fifth entry is this review's own folder (brief and pass reports), so it is not a finding. No tracked changes. |

## Scaffolding sweep (123 change-touched files; `crates/dpaa2-api/src/contract/fake.rs` deleted)

- **`todo!`, `unimplemented!`, `dbg!`:** none.
- **Commented-out code:** none. The only hits are prose: `generate.rs:891` and `schema.cue:245`.
- **`TODO`:** one hit, at `docs/baseline/dpaiop.md:75`. It quotes the vendor flib, which literally says `TODO`. Not residue.
- **`#[allow(dead_code)]`:** one hit, at `crates/dpaa2-mc/tests/contract/mod.rs:723` (ca9614d). It carries a reason: the module is shared by test binaries and only the restool shim reads `TIER_C_INFO`. `#[expect]` would trip in the portal binary, so `allow` is correct. Not a finding.
- **`ponytail:` markers:** three exist (`fake.rs:910`, `capture.rs:636`, `livediff.rs:559`), all from earlier changes (pool-objects, dpsw-hardening, portal-carried-surface).
- **Unmarked shortcuts:** I grepped the change's diff for sleep, retry, heuristic and similar. The only hit is the bpftrace attach wait at `models/board/V-HAL-1/V-HAL-1.sh:147-148`. It copies the repo's `cap_wait_attach` idiom (used in 6 other suites) and refuses if the tap never attaches. **The change added no unmarked `ponytail:`-class simplification.**

## The six pre-logged carries

1. **Epic bead still open:** bead `dpaa2-controlplane-lvt1` is OPEN, has 27 children (all closed), and has no DEPENDS ON or BLOCKS edges, so nothing else rides it. **Classification:** acceptable as recorded; it closes at archive in the main loop.
2. **The two fixup commits:**
   - 19ee9ec (fixup of 615eb3a) changes 2 files (+14/−4):
     - `models/board/VERDICTS.json`: four `archive` stamps change from `tier-c-s1-2026-11-30.tar.gz` to `tier-c-s1-2026-12-01.tar.gz`.
     - It adds `models/board/evidence/tier-c-s1-2026-12-01.record.txt`, a 10-line archive record: four revision directories, tarball path, size, sha256, timestamp 2026-12-01T19:35:38Z.
   - f10cb12 (fixup of c87647a) changes 1 file (+1/−1): `models/COVERAGE.md:175`, the DPDCEI-I1 row, from "open" to "verified 2026-11-30 (V-TIERC-S1-1 rev4)". The target commit never touched COVERAGE.md, so this fixup adds a file to it.
   - Both are pure stamp/record amendments. No review conclusion depends on the squash.
   - **Classification:** acceptable as recorded (user autosquash). The archive date (12-01) is when the tarball was made, not the sitting date (11-30), so the two dates are consistent.
3. **Zero restool rows, re-derived:** `data/dpaa2/lx2160a/gen/lx2160a.json` has 122 ledger rows: **118 portal, 4 unreachable, 0 restool**. The four unreachable rows are `dpaiop.close`, `dpaiop.get_attr`, `dpaiop.get_sl_version` and `dpaiop.get_state`. `LEDGER_PROJECTION` (`crates/dpaa2-mc/src/dispatch.rs:39-56`) sends all 16 families to the portal, and the drift test (`dispatch.rs:700`) passes. **Classification:** the claim is confirmed, but no compiled check enforces it (F6).
4. **Token-0 probe outcome:** it is banked at `docs/findings/mc-status-errno-witnesses.md:50` and `:54-55` ("it banked 0x8, and the declaration keeps `unknown`"). The capture file is `models/board/V-TIERC-S2-1/corpus/capture-refusal-probes-portal-dpaiop-api-version-token0.mc`. The Open Question still stands at `openspec/changes/tier-c-families/design.md:164-168`. **Classification:** acceptable as recorded under protected item 13.
5. **User-named mandate (source-read claims):** handed to Passes 3 and 4. Counts of `**[read]**` (source-only) markers:

   | file | `[read]` markers |
   |---|---|
   | `docs/baseline/dpci.md` | 20 |
   | `docs/baseline/dpaiop.md` | 18 |
   | `docs/baseline/dpdcei.md` | 18 |
   | `docs/baseline/dpdbg.md` | 20 |
   | `docs/baseline/dpdmai.md` | 19 |
   | `docs/baseline/dprtc.md` | 18 |
   | `docs/baseline/mc-ioctl-policy.md` | 18 |
   | findings doc | 0 |
   | ADR-0026 | 0 |

   516d3df is the precedent (it only touched `mc-ioctl-policy.md`). **Classification:** open; Pass 3 sweeps the prose, Pass 4 checks the witnesses exist. Pass 1 did not judge each claim.
6. **Deferral ledger:** the endgame's debt list is at `docs/ROADMAP.md:64-75`. Eight of the nine named beads are OPEN: djr, 2ft, c76, cwn, 2f9, t4s, flx, 6h9. **`lah.29` is CLOSED** (closed 2026-11-28, sealed a3786d0). Its scope was writing the catalogue row for the V-CONTENTION-1 named unknown. No open bead owns actually running that sitting: `bd search contention` returns only lah.29. **Classification:** a real finding (F4). Separately, the COVERAGE rows that still defer to #13 have no bead (F3).

## Findings

**PASS1-F1** · `crates/dpaa2-hal/src/families/migration_ledger.rs:289` · stale · superseded-by: b66a75a (6.3 flips) and 93b3806 (7.3 flips). The line was written at c1c41a6 (task 2.1), before any flip. Every tier-C family now has portal rows, so `undercounted_verbs` (line 120) covers them. The comment "Restool-backed families sit outside the undercount gate" is no longer true. · misleads-a-reader · amend (the test stays as a verb-by-verb pin backing up the undercount gate) · verification: `grep -n 'Restool-backed families sit outside' crates/dpaa2-hal/src/families/migration_ledger.rs` returns nothing.

**PASS1-F2** · `crates/dpaa2-verify/src/board/teardown.rs:298` · stale · superseded-by: b9dd23c (task 5.1, "the production rescan rides the kernel bus write"; D7 / R-3.7-2). The rustdoc says "the rescan, dprc-owned, still routes to restool, by design". The rescan now writes to the bus instead (test `dispatch.rs:1926` `a_rescan_writes_the_bus_and_spawns_no_restool`). The line comes from mc-portal-backend (500a772), outside the change's touched-file list. · misleads-a-reader · amend · verification: `grep -rn 'still routes to restool' crates/` returns nothing.

**PASS1-F3** · `models/COVERAGE.md:169,170,171,172,178,179,181,187` · stale / doc-drift · superseded-by: c87647a (task 8.1 register sweep) and f10cb12. f10cb12 amended only the sibling DPDCEI-I1 row (line 175). The rows for DPAIOP-I4, DPCI-I1, DPCI-I2, DPCI-I3, DPDCEI-I4, DPDMAI-I1, DPDMAI-I3 and DPRTC-I4 still read "deferred | `tier-c-families` (#13)" or "→ #13". The baseline registers already dispose these (e.g. `docs/baseline/dpdmai.md:144` "moot by…"). The change being archived cannot stay their home, and pointing at a roadmap number is the phrasing protected item 9 removed. · misleads-a-reader · amend (copy each register disposition into its COVERAGE row; fold into the 8.1 fixup or add a new commit) · verification: `grep -n '#13' models/COVERAGE.md` returns only historical verified text, no deferral.

**PASS1-F4** · `docs/ROADMAP.md:64-65` · doc-drift (named debt without an open bead; carry 6) · superseded-by: not a staleness claim. lah.29 was closed 2026-11-28 (a3786d0), before c87aaf8 wrote this line on 2026-11-30. "each already has a home" points the V-CONTENTION-1 sitting at a closed bead. That bead delivered the named-unknown row; `models/board/README.md:133` says "named unknown, not yet sat", and no open bead owns the sitting. · breaks-a-claim ("each already has a home") · follow-up bead (V-CONTENTION-1 sitting) then amend the ROADMAP to cite it · verification: `bd show <new-id>` shows OPEN, and `grep -n 'lah.29' docs/ROADMAP.md` no longer appears in the endgame list.

**PASS1-F5** · `crates/dpaa2-verify/src/board/differential.rs:456-478` and `crates/dpaa2-verify/tests/capture_corpus.rs:167` · dead / simplify · superseded-by: 93b3806 (zero restool rows). `check_ledger` accepts an undecodable verb only if its row's backend is `"restool"`. No such rows exist any more, so the check can only pass when there are no undecodable verbs, which `capture_corpus.rs:186` already asserts. Both docstrings still describe a working restool allowance. · carries-cost · amend the docstrings (or fold into the empty-undecodable assertion); Pass 2 judges · verification: `grep -n 'restool-backed' crates/dpaa2-verify/src/board/differential.rs crates/dpaa2-verify/tests/capture_corpus.rs` returns nothing, and `cargo test -p dpaa2-verify --test capture_corpus` stays 8/8.

**PASS1-F6** · `crates/dpaa2-mc/src/dispatch.rs:684` with `crates/dpaa2-hal/src/families/migration_ledger.rs:190-220` · constraint-hole (carry 3) · superseded-by: n/a. The core promise "zero restool rows" has no direct compiled check. The drift check enforces it indirectly for 121 of 122 rows (all-portal projection), but it skips `dpmng`. Nothing in migration_ledger checks that no row's backend is `restool`, so if `dpmng.get_version` went back to restool every gate would stay green. · carries-cost · follow-up bead: one migration_ledger test asserting that no exported row has backend `restool` · verification: change one row in `gen/lx2160a.json` to `"restool"`; `cargo test -p dpaa2-hal migration_ledger` must fail.

## Footer

**What I read:** the brief in full; the quality-floor, cargo test and openspec captures; the change's file list; scaffolding and stale-wording greps over the touched files plus a repo-wide rescan/restool grep; `migration_ledger.rs` (100-140, 280-300); `dispatch.rs` (39-135, 663-700, 1740-1775, 1915-1935); `differential.rs:450-480`; `capture_corpus.rs:160-186`; `teardown.rs:290-305`; `board_artifacts.rs:785-800`; the ROADMAP endgame; the COVERAGE rows mentioning #13; the token-0 lines of the findings doc and `design.md:164-168`; both fixup diffs and their targets' stats; `bd show` for lvt1 and lah.29 and the status line of each debt bead; the attach loop in `V-HAL-1.sh`.

**What I deliberately did not read:** the full bodies of the six registers and mc-ioctl-policy (Pass 3 / carry 5); the board corpora, transcripts and records (Pass 4); the family sum modules, portal_backend arms and CUE schema logic (Pass 2); trace-consolidation content.

**Open questions:**
- (a) Should F3's COVERAGE rows be a fold into the pending f10cb12 fixup? That would widen a fixup awaiting user autosquash, so the user decides.
- (b) F5: does any production (non-test) caller of `check_ledger` exist? I did not grep beyond the docstrings; Pass 2 should confirm.
- (c) `docs/baseline/traffic-inventory.md:71,73` (V-DPCI-2, V-DPDMAI-1, with "none" in the last column) may need the same register-disposition sync as F3. Pass 3 should check.
