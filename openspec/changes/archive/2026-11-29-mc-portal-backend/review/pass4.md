# Pass 4: spec/docs alignment (mc-portal-backend @ 4fb1195)

Verdict in one line: the four deltas are fully witnessed (41 of 42 scenarios have a live executing check or a banked one-time proof); the one soft scenario is the firmware-assertion claim PASS1-F1 already broke; the doc set (design/tasks/ROADMAP/ADRs/baseline/findings/data-README) is a coherent end-state with two amendable doc defects (the stale create_args sentence, and ADR evidence citations pointing at gitignored `results/` while the banked rows carry `archive: null`).

## Per-scenario witness table

All paths relative to the repository root.

### mc-portal-transport (8 requirements, 14 scenarios)
| Scenario | Executing check | Verdict |
|---|---|---|
| Encode matches the banked restool capture | per-family encode fixtures in crates/dpaa2-hal/src/families/*.rs + the offline byte-differential crates/dpaa2-verify/tests/capture_corpus.rs (e.g. :242 bracketing_chatter_causes_no_failure) | witnessed |
| Round-trip property holds | proptest block crates/dpaa2-hal/src/core/frame.rs:363-390 (+ named round-trip tests :320/:338/:349) | witnessed |
| Every encodable verb resolves against the policy table | crates/dpaa2-hal/src/families/whitelist_sweep.rs:175 every_constructible_command_resolves_to_an_accepted_row + :227 the_sweep_covers_every_variant | witnessed |
| A write outside the whitelist cannot be built | crates/dpaa2-hal/tests/compile_fail/foreign_verb.rs (+ refused_command.rs) via tests/compile_fail.rs trybuild | witnessed |
| Commands require the matching open handle | crates/dpaa2-hal/tests/compile_fail/cross_family_verb.rs + use_after_close.rs | witnessed |
| Close reports the firmware's verdict | crates/dpaa2-hal/src/core/handle.rs:267/:278/:288 | witnessed |
| A leaked handle is audited, not silently closed | crates/dpaa2-hal/src/core/handle.rs:314 dropping_an_open_handle_records_one_leak_and_sends_nothing (+ :330/:346) | witnessed |
| Concurrent issue does not compile | crates/dpaa2-hal/tests/compile_fail/concurrent_issue.rs + clone_handle.rs | witnessed |
| Version mismatch refuses before any command | crates/dpaa2-hal/src/core/firmware.rs:219 a_mismatch_names_both_versions_returns_the_carrier_and_sends_nothing_more — hal level only; the shipped PortalMc::open (crates/dpaa2-mc/src/portal_backend.rs:518) never mints `Asserted`, so the "before any other command" claim is unexecuted on the production path | witnessed-at-hal / broken on shipped path → PASS1-F1 (see PASS4-F5) |
| Firmware authorization keeps its firmware identity | crates/dpaa2-mc/src/portal_judgment.rs:188 | witnessed |
| Missing capability is refused before the ioctl | crates/dpaa2-mc/src/portal_judgment.rs:200 (+ :210/:219/:229 for the EPERM split) | witnessed |
| Every MC status has a mapping row | crates/dpaa2-hal/src/core/frame.rs:349 status_code_round_trips_every_byte + proptest :366 (unknown code = raw escape) + the mc-status register lint (crates/dpaa2-verify/src/board/mcstatus.rs table, cited at docs/baseline/mc-status.md:41-44, ledger_lint in pre-commit) | witnessed |
| The workspace lint witnesses the confinement | workspace Cargo.toml:36 forbid + scoped allow at crates/dpaa2-hal/src/core/portal.rs:138; executes in scripts/checks/quality-floor.sh clippy steps (Pass 1 re-ran green) | witnessed |
| The encoded id carries the pinned version | crates/dpaa2-hal/src/families/migration_ledger.rs:205 the_exported_ledger_pins_the_encoded_versions + :248 seeded-violation twin | witnessed |

### mc-backend (7 requirements, 11 scenarios)
| Scenario | Executing check | Verdict |
|---|---|---|
| Both backends satisfy the same contract | mc_contract_suite! (crates/dpaa2-mc/tests/contract/mod.rs:55) instantiated at tests/portal.rs:630-631 and tests/shim.rs:689-690 — same macro, no forks | witnessed |
| A cross-family wire rides the verb owner's backend | crates/dpaa2-mc/src/dispatch.rs:1105 a_migrated_dpni_creates_on_the_portal_while_dprc_labels_plugs_and_wires_on_restool | witnessed |
| A premature flip fails the build | crates/dpaa2-hal/src/families/migration_ledger.rs:194 + seeded twin :211 | witnessed |
| Observation verbs cannot be undercounted | migration_ledger.rs:199 every_portal_family_has_every_catalogued_verb_encoded + seeded twin :229 | witnessed |
| The lever wins over the ledger | crates/dpaa2-mc/src/dispatch.rs:1284 the_lever_sends_every_method_to_restool | witnessed |
| A busy root portal does not abort the run | crates/dpaa2-mc/src/portal_backend.rs:2235 busy_twice_then_answered_carries_three_opens + :2243 exhaustion typed | witnessed |
| Corpus rows agree across backends | crates/dpaa2-mc/src/error_surface.rs:367 corpus_rows_agree_across_backends | witnessed |
| A stale divergence record fails the gate | error_surface.rs:375 (+ :393 misclassified direction) — the D14 twin-side re-derivation | witnessed |
| A journaled actuation carries its frames | crates/dpaa2-mc/tests/portal.rs:1105 a_journaled_create_carries_its_whole_session | witnessed |
| A refused send journals its frame and errno | crates/dpaa2-mc/src/portal_backend.rs:2359 a_refused_send_journals_its_frame_and_errno | witnessed |
| A busy-retried send journals every attempt | portal_backend.rs:2301 a_busy_retried_open_journals_every_attempt_and_one_pair + crates/dpaa2-trace/src/core/capture.rs:202 (N+1 / 1-capture view) | witnessed |

### mbt-harness (7 requirements, 14 scenarios)
| Scenario | Executing check | Verdict |
|---|---|---|
| One suite, two backends | crates/dpaa2-verify/tests/suite_identity.rs:236 one_frozen_suite_walks_unedited_under_both_forced_backends | witnessed |
| Per-command match ignores stream shape | crates/dpaa2-verify/tests/capture_corpus.rs:242 bracketing_chatter_causes_no_failure | witnessed |
| A layout drift is caught offline | capture_corpus.rs:223 a_seeded_drift_names_family_verb_and_byte | witnessed |
| Every frame is accounted or the gate fails | capture_corpus.rs:173 a_missing_frame_trips_the_pinned_total (conservation partition; the deliberate V-LINK-5 breaker at tests/board_artifacts.rs:703 proves the law bites) | witnessed |
| An uncovered verb is reported, never passed | capture_corpus.rs:185 losing_a_covered_verb_trips_the_uncovered_law + src/board/differential.rs:339 check_uncovered (allowlist both directions) | witnessed |
| Identical settled state passes the family | crates/dpaa2-verify/src/board/livediff.rs:1691 identical_settled_state_is_equal + :1765 seeded divergence; one-time proofs = the ten banked V-FLIP-* verdict rows in models/board/VERDICTS.json | witnessed + one-time-proof |
| A timing-only divergence is not a verdict | livediff.rs:1792 a_timing_only_delta_is_a_settle_window_finding | witnessed |
| Both backends observe the same family state | one-time proof per family: banked V-FLIP-{DPIO…DPRC} verdict rows (the D19 observe-differential implementation itself shipped under portal-carried-surface, out of this review's scope) | one-time-proof |
| The portal's live frames answer to the banked corpus | same sitting records + the offline byte-differential re-render (capture_corpus.rs) over the tapped legs; banked per flip | one-time-proof |
| The journal is cross-checked at the boundary | crates/dpaa2-verify/src/board/referee.rs (header :1-26 states the law; :362 a_seeded_mismatch_fails_naming_the_step, :506 partition buckets); board leg banked at the flip sittings | witnessed + one-time-proof |
| Divergence attributes to the family under gate | crates/dpaa2-verify/tests/board_artifacts.rs:1090 a_route_differs_from_the_ledger_on_exactly_the_routed_family | witnessed |
| A route to the ledger's own backend is a fixpoint | board_artifacts.rs per-family route tests asserting `route.projection() == ledger` (:807, :835, :862, :889, :915, :941 …) | witnessed |
| The overcommit witness is reachable again | banked V-ROLLBACK-1-rev11 row (models/board/VERDICTS.json:1521, pass 8/8, 2026-11-28) + ADR-0024 amendment retiring the deferral | one-time-proof |
| Contention stays an honest unknown until sat | crates/dpaa2-verify/tests/ledger_lint.rs:98 (V-CONTENTION-1 renders unknown-with-trigger) + models/board/V-CONTENTION-1/README.md | witnessed |

### provisioning-cli (2 requirements, 3 scenarios)
| Scenario | Executing check | Verdict |
|---|---|---|
| Default rides the ledger | crates/dpaa2-tools/tests/southbound_cli.rs + snapshot southbound_cli__default_rides_ledger.snap | witnessed |
| Intent files carry no transport | southbound_cli.rs:58 parse refusal on a `southbound` key in topology | witnessed |
| A forced run says so | southbound_cli.rs:32-43 + snapshot southbound_cli__forced_run_names_lever.snap | witnessed |

## Doc-coherence verifications (no finding)
- design.md is a coherent end-state: D5 carries the re-anchored NotCarried text verbatim ("retires when the last of those producers goes, not at this change's close", design.md:95-103) and D13 agrees; the D16 rewrite reads as settled law; the Open Questions read as answered (7.x order "settled at the 7.x grilling, amended at the 7.1 re-grill"; sitting count delegated to logistics — and resolved in practice). No "retires at 7.4", no md-ledger wording, no "CmdId" (Pass 1 sweep confirmed, re-checked in design.md).
- tasks.md 39/39 ticks tell one story; 8.3's "COVERAGE rows this change settles" resolved to none with the 4fb1195 commit body as the record — protected item 22, not a gap. No sealed task text names an overturned decision without its supersession living in design.md.
- ROADMAP.md:30 row 10 records the demotion honestly: ten families flipped with named suite revs, tier-C explicitly left on restool (#13 row 33 intact, deps 10+17 unchanged), and an "Owed:" list mapping every leftover to its bead (lah.29, djr, 2ft, c76, cwn, 2f9, 94k).
- docs/baseline/mc-status.md carries the portal-witnessed rows (V-FLIP-DPSW-1, V-FLIP-DPRC-1) with the raised-by attribution and the code tie-in (mcstatus.rs + hal McStatus sweep) stated at :41-44.
- ADR-0027 (new): atemporal, stable IDs only (beads lah.18/5u1/ogz, design D4/D9/D10), residence rule matches the shipped crate (Pass 1 carry 10 confirmed the zero-dep leaf). ADR-0026 status names task 4.1 as minting surface; ledger listed as the first new resident (:144) — matches data/README.md (`ledger.cue`, authored campaign state, flip cites gate evidence). ADR-0004 shows only its pre-change amendments (§6 2026-08-23, §7 2026-08-29, §8 2026-10-12) — the "executed, not amended" claim holds. No commit hashes in any of the four ADRs (regex sweep clean).
- ADR-0011 decision 1 amendment matches shipped code exactly (drained managed-pool row in a non-empty listing = Counted(0), empty listing = Unknown; code pin at crates/dpaa2-mc/src/restool.rs:3345 per Pass 1 carry 8). ADR-0024 retirement cites rev 11 (not an earlier short witness), task 8.2, beads lah.30/.30.1, and keeps the restool-transport record standing — matches what shipped.
- data/README.md end state consistent with D5 (no IR text in a binary; documents are renderings; ledger authored by hand with evidence obligation).

## Findings
| ID | file:line | category | superseded-by | severity | disposition | verification |
|---|---|---|---|---|---|---|
| PASS4-F1 | openspec/changes/mc-portal-backend/design.md:334 | stale — "the flag parser is built only when a campaign suite needs portal-side overrides" reads as a pending promise | lah.22.3 closed wont-do (protected item 6) | misleads-a-reader | amend: append "(no suite ever needed one; lah.22.3 closed wont-do)" — confirms PASS1-F5, same fix | `grep -n 'lah.22.3' openspec/changes/mc-portal-backend/design.md` non-empty |
| PASS4-F2 | openspec/changes/mc-portal-backend/specs/{mc-portal-transport/spec.md:12, mc-backend/spec.md:70, provisioning-cli/spec.md:23} | constraint-hole — `openspec validate` fails on three requirement headers, blocking /opsx:archive | — | breaks-a-claim | amend requirement wording until validate passes — confirms PASS1-F3; the three base-spec failures (capacity-census/reconciler/rollback) are pre-existing and go to their own bead | `pnpm openspec validate mc-portal-backend` exits 0 |
| PASS4-F3 | openspec/specs/mc-portal-transport/spec.md:1 | stale artifact — untracked premature archive-sync output; content equal in substance to what archive will regenerate (Pass 1 diffed) | the 19:29:57 sync, tracked siblings restored 19:31:42 | carries-cost | delete before archive — confirms PASS1-F6; do not short-circuit /opsx:archive's own delta-vs-base sync | `git status --short openspec/specs` empty, then archive |
| PASS4-F4 | docs/adr/0024-…:85 (`results/V-ROLLBACK-1-rev11`) and docs/adr/0011-…:61-63 (`results/V-ROLLBACK-1-rev9/pool-*.txt`) vs models/board/VERDICTS.json:1529 and :1346 (`"archive": null`) | doc-drift — both ADRs cite gitignored, machine-local `results/` paths as evidence while the banked rev-11 and MVP-rev-7 verdict rows carry no archive path, breaking the protected-item-21 convention (evidence outside the checkout, path stamped in VERDICTS.json). The suite-rev citations themselves are stable; only the path leg dangles | — | amend: stamp the archive paths in VERDICTS.json once the rev-7/rev-11 evidence is tarred to ~/dpaa2-board-evidence, and point the ADR citations at the suite rev + VERDICTS row (coordinate with Pass 5, whose evidence-resolution mandate this touches) | `grep -n '"archive": null' models/board/VERDICTS.json` returns no campaign-era rows; `grep -rn 'results/V-ROLLBACK' docs/adr` empty |
| PASS4-F5 | openspec/changes/mc-portal-backend/specs/mc-portal-transport/spec.md:80-89 vs crates/dpaa2-mc/src/portal_backend.rs:518 | constraint-hole (doc side of PASS1-F1) — the delta's "read the firmware version before carrying any other command" is witnessed only by the hal unit test (firmware.rs:219); the shipped PortalMc never executes the assertion, so the requirement as written is unmet at HEAD | — | follow-up bead (same bead as PASS1-F1): either wire `Asserted` into `PortalMc::open` or re-scope the requirement to the hal seam before archive — the spec and the code must agree one way or the other | `grep -rn 'Asserted' crates/dpaa2-mc/src` non-empty, or the spec delta re-worded and validate green |

No other UNWITNESSED scenario exists; no tasks.md tick contradicts a late ruling; ROADMAP row 10 and the four ADR touches match what shipped.

## Footer
**Read:** brief + pass1 in full; all four spec deltas in full; proposal.md, design.md, tasks.md in full; ADR-0027 and ADR-0024 in full; ADR-0011 in full; ADR-0004 (amendment-marker grep) and ADR-0026 (amendment grep); ROADMAP rows 1-38 (row 10/13/17 in full); docs/baseline/mc-status.md in full; data/README.md in full; mc-response-surface.md headings (§4.4 confirmed present); VERDICTS.json V-MVP-1/V-ROLLBACK-1 entries; targeted test-location greps across dpaa2-hal/mc/api/trace/verify/tools (~20 greps, each hit listed in the table).

**Deliberately not read:** hal encoder bodies and data/ resident contents (Pass 2); engine/dispatch internals beyond test-name location (Pass 3); board suite scripts, flip-row evidence-id resolution in ledger.cue, and the remaining VERDICTS entries (Pass 5); portal-carried-surface change content (out of scope, including the D19 implementation); mc-response-surface.md body prose beyond the heading sweep (Pass 1 found no stale-wording hits in it).

**Open questions:** (1) Does /opsx:archive tolerate the three SHALL-validation failures or hard-stop — PASS4-F2's fix must land first either way. (2) Whether the rev-7/rev-11 evidence tarballs exist yet outside the checkout (archive:null may just mean "not yet tarred") — Pass 5 can answer from the board-evidence convention; the ADR citation amendment in PASS4-F4 stands regardless. (3) Whether the D19 observe-differential's per-family one-time proofs are individually legible inside each V-FLIP verdict record (I verified the rows exist, not their internal observe-leg fields — Pass 5's re-derivation mandate covers it).
