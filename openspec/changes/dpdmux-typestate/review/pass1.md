# PASS 1: residue, deferrals, verify re-run (dpdmux-typestate)

**Headline: one gate is red.** The COVERAGE ledger lint (`ledger_lint::the_four_ledgers_agree`) fails, so the brief's line "workspace tests … recorded green at the seals" does not hold on main as of 898b278. Every other offline gate is green.

## Gate re-run results
- **`cargo test --workspace --no-fail-fast`: FAILED, 1 failure.** 66 suites; 1209 passed, 1 failed, 0 ignored.
  - Failing: `-p dpaa2-verify --test ledger_lint` → `the_four_ledgers_agree` panicked at crates/dpaa2-verify/tests/ledger_lint.rs:81: `R8 ledger: suite V-DPDMUX-4 ledger status says **passed** but the index has no passing entry`.
  - The dpdmux suites are green: dpdmux_replay 7, vdpdmux4_intents 1 (other runs 2/16), board_artifacts 7.
- **Quint `pnpm model:typecheck`: PASS** (exit 0).
- **Quint `model:test`, touched subset: PASS.** dpdmux 13, main 70, dpmac 16, orchestration 11; board/intent tails 22 and 10 passing, job exit 0. Full chain not run.
- **COVERAGE ledger lint: FAIL** (same failure, see F1).
- **`sh -n`: PASS** on both V-DPDMUX-3.sh and V-DPDMUX-4.sh.
- **`scripts/checks/quality-floor.sh`: PASS**.
- **`openspec validate dpdmux-typestate`: valid**, 13 warnings, all ">500 characters": formal-models ×4, intent-compiler ×2, mbt-harness ×3, mc-backend ×1, reconciler ×2, system-integration ×1.

## Deferral carriers (all resolve)
- DPDK-CUSTOM witness: design.md:68-71 + COVERAGE.md:158 cite #10/#13. OK.
- VEPA and downlink MAC: ADR-0013:750-752 (§10, design D5) + L167 "VEB is pinned". OK.
- Uplink re-home + journal gap: ADR-0022:131-146 (bullet naming the trigger and bead 17y.27, CLOSED). OK.
- Resetable-mask CANNOT: design.md:117 (D8) + models/families/dpdmux.qnt:227-229 (#10 trigger). OK.
- Fresh-board dry-run exit: bead dpaa2-controlplane-eim (P2, open); V-DPDMUX-4.sh:217-222 cites it and only RECORDs the exit. OK.

## Scaffolding sweep (epic-touched files, corpus excluded)
- No `todo!`, `unimplemented!`, `dbg!`, `#[allow(dead_code)]`, `#[ignore]`, FIXME/TODO/XXX, or `ponytail:` in those files.
- Commented-out-code grep: one prose hint line in a suite ("# if 0 endpoint=dpmac.7 …"). Not a finding.
- "un-disconnectable" hits all describe the dpni pairing, the downlink (V-DPDMUX-2, still true), or recorded history — none claims the dpmac uplink.
- "deferred-plug" at V-DPDMUX-4.sh:284/304 is conditional failure-voice text, not a claim.
- Sync wording V-DPDMUX-4.sh:310-325 is the fallback; "PASS … without a sync" is primary. Fine.
- "Conservative destroy-only uplink" outside the annotated task row: two hits → F2.

## Findings
| ID | file:line | category | superseded-by | severity | disposition | verification |
|---|---|---|---|---|---|---|
| PASS1-F1 | models/board/VERDICTS.json (no `V-DPDMUX-4` key; V-DPDMUX-3 entry ends ~L268) vs models/board/README.md:117 (`**passed** (structural) 2026-11-01 rev 1`) | guard-drift | — | breaks-a-claim (ledger-lint gate red, contrary to "recorded green at the seals") | amend: add `"V-DPDMUX-4": {"V-DPDMUX-4-rev1": {...}}` entry; precedent V-DPSW-5-rev6 at VERDICTS.json:935-946 (also hand-authored dpaa2ctl suite). Introduced by 2a5f170 (task 9.2): README status changed without touching the index; lint (5fc81a1) predates it. | `cargo test -p dpaa2-verify --test ledger_lint` green; `grep -n '"V-DPDMUX-4"' models/board/VERDICTS.json` |
| PASS1-F2 | openspec/changes/dpdmux-typestate/specs/reconciler/spec.md:37-40 and specs/formal-models/spec.md:74-76 | stale | 51443b8 (task 9.1, severed-witness upgrade) | misleads-a-reader (at archive these become main-spec SHALLs saying the uplink "SHALL start destroy-only … upgraded only if", a condition already fired) | amend both to the settled law (uplink severed-witness per V-DPDMUX-3 rev 1, downlink destroy-only); also removes 2 of the 13 >500-char warnings. design.md:72-78 (D3) stays as decision record. mbt-harness spec.md:84-85 is board-program process text; Pass 4 to judge. | `grep -nE 'start destroy-only' openspec/changes/dpdmux-typestate/specs/` empty; validate shows 11 warnings |
| PASS1-F3 | crates/dpaa2-api/src/plan/connect.rs:695-699 (`labeled(rows,id).into_iter().next()`, first label match; from 6249793, task 1.x ckx lift) | simplify (unmarked cut corner) | — | carries-cost (same-label rows resolve to row 1) | follow-up: already filed as bead chn, scope exact — fold fix there, no new bead; marker comment alone blocked by comment-density lint, rides chn's code change | chn's two-run two-member software-fabric engine test |
| PASS1-F4 | crates/dpaa2-api/src/contract/recording.rs:321 ("Unrecorded: a demux edge dies with its dpdmux, no undo to journal (dpdmux-typestate design D3)", from 51443b8) | doc-drift | 898b278 (ADR-0022 bullet / 17y.27 ruling) | misleads-a-reader (true for in-run demuxes, silent on the accepted pre-existing-demux gap; "no undo" reads wrong now the uplink disconnects cleanly) | amend on next code change touching recording.rs (carry 2): append "accepted gap: pre-existing demux uplink, ADR-0022; revisit: uplink re-home" | `grep -n 'ADR-0022' crates/dpaa2-api/src/contract/recording.rs` |

No duplication findings. The protected vdpdmux4_intents operand pin and V-DPSW-5 cap_stop idiom were not flagged.

## Five pre-logged carries
1. **Audit beads** — all filed and open, scopes still match the sealed code:
   - 6pd: derive.rs:307 `attaches_to_hw_fabric` → Origin::Attach; nothing creates it; fails at engine.rs:745 `resolve_switch_peer` (bead's quoted L770-779 now ~L745); converge_links at engine.rs:2532; squashed fix (engine.rs:1064-1068 `root_demux_consumers` + connect.rs:699 `LinkSlot::CreateRoot`) covers demux consumers only.
   - v8n: fake.rs:1207-1230 `create_dpdmux_in` synthesizes no detail; rider holds.
   - chn: connect.rs:695-699 first match (= F3); cited lines still exact; first step (confirming two-run test) stands.
   - ovn: board/ioctl-portal question, no code site; still a valid open question.
2. **recording.rs breadcrumb**: recording.rs:321; fix-worthy as a rider on the next code change (F4), not standalone.
3. **Bare refs**: ADR-0013:531 ("task 3.1"), :664 ("task 3.4"); board_artifacts.rs:193 AND a second at :225 ("task 4.1", not in the brief). Pre-existing; recorded-acceptable under bead 9ig (open) — add L225 to 9ig's sweep.
4. **Step-0 truncated capture**: recorded-acceptable, reader-visible at README.md:117 ("7 of the 8 captures … stays in the local evidence"); 7 corpus files tracked; no corpus/README — #10 finds the note via the ledger row. Optional improvement, low value.
5. **Long-requirement warnings**: 13, cosmetic; fix only the 2 that F2 touches anyway.

## No unmarked ponytail-class simplification
Only F3 (connect.rs:695-699), covered by chn. V-DPDMUX-3.sh:55-56 `pool_capture` "best-effort" is observation-only evidence capture, not a finding.

## Footer
- Read: brief in full; epic trailer file list; VERDICTS.json (V-DPDMUX-3, V-DPSW-5 slices); ledger.rs R8; README.md:117; ADR-0013:740-756; ADR-0022:8-16,101-146; connect.qnt:50-80; connect.rs:88-104,690-700; recording.rs:321 + blame; fake.rs:1205-1240; engine.rs:1060-1075; reconciler spec:30-48; formal-models spec:68-78; design.md:68-82; bd show eim/17y.27/6pd/v8n/chn/ovn/9ig; gate outputs.
- Deliberately not read: models/board/V-DPDMUX-4/corpus/ (filenames only); results/; 2b2c40e; .beads.gate.lock; .claude/agents/.
- Open questions: (a) was F1 hidden at the 9.2/10.1 seals because only a subset of suites ran — check the seal procedure for a missing ledger_lint; (b) source of V-DPDMUX-4 `source_hash`/`steps` values — needs the operator's evidence dir, out of scope for this pass; (c) mbt-harness spec.md:84-85 conditional wording — Pass 4's call.
