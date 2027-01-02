# Pass 1 — Residue, measures, and verify re-run

## 1. Verify re-run

| Check | Result |
|---|---|
| `scripts/checks/quality-floor.sh`, run once end to end | **PASS**, exit 0. Capture: `target/gate-logs/review-pass1-floor.log` |
| `typed-verbs.sh` (enforce=1) | backend-acts 0, flow-acts 0, root-lookups 0 |
| `root-constants.sh` | 0 hits, 2 allowlisted |
| `process-refs.sh` | snapshots 0 hits; literals 0 hits, 75 allowlisted, 0 stale rows |
| `cli-contract.sh` / `env-reads.sh` | PASS, 243 JSON snapshots / PASS, 225 files |
| build, fmt, clippy (product, `--tests`, `board-witness`) | clean under `-D warnings` |
| `cargo test -q --workspace` | 95 result lines, 2,794 passed, 0 failed, 0 ignored (doctests included) |
| `cargo test -q -p dpaa2-cli --features board-witness` | 11 result lines, 572 passed, 0 failed, 0 ignored |
| `suite-vacuity.sh` | 1 passed, reaching 11 suites |
| `openspec validate typed-orchestration --strict` | valid |
| `cargo doc --workspace --no-deps` | passes **with warnings**: 2 in `dpaa2-mc` ("redundant explicit link target"). `dpaa2-verify` reports 7, all counted as duplicates |

- No lane is non-green. The rustdoc warnings are the only noise.
- The log prints no file or line for those warnings.
- Whether they exist on `main` is **not checked**: that needs a build of `main`.

## 2. Measures

**How I counted.**
- Every `.rs` file under `crates/*/src` was read from git at `main` and at `HEAD`.
- Test lines are the span from each `#[cfg(test)]` that opens an inline `mod … {` to its closing brace at the same indentation. Everything else is product, including doc comments and blank lines.
- Four whole-file test modules declared as `#[cfg(test)] mod name;` count as product: `compile_tests`, `migration_ledger`, `whitelist_sweep`, `error_surface`. They are declared on both sides, so they do not explain the deltas.
- "Code only" is product minus comment-only and blank lines.

### 2.1 Product and test lines

| Unit | Product before | Product after | Δ | Test before | Test after | Δ |
|---|---:|---:|---:|---:|---:|---:|
| (i) `engine.rs` → `orchestration/passes/` | 3,126 | 3,286 | +160 | 3,782 | 4,218 | +436 |
| (ii) dpaa2-mc `dispatch.rs` | 668 | 593 | −75 | 1,502 | 1,490 | −12 |
| (ii) dpaa2-mc `restool.rs` | 2,553 | 2,468 | −85 | 2,632 | 2,623 | −9 |
| (ii) dpaa2-mc `wire.rs` | 369 | 369 | 0 | 917 | 960 | +43 |
| (iii) dpaa2-api `contract/` | 4,835 | 5,067 | +232 | 1,604 | 1,604 | 0 |
| (iv) `dpaa2-api/src` | 25,804 | 26,576 | +772 | 10,780 | 10,945 | +165 |
| (iv) `dpaa2-mc/src` | 9,688 | 8,689 | −999 | 9,975 | 8,499 | −1,476 |
| (iv) `dpaa2-tools/src` | 7,113 | 8,478 | +1,365 | 8,231 | 10,531 | +2,300 |
| (iv) `dpaa2-cli/src` | 13,122 | 13,147 | +25 | 3,459 | 3,474 | +15 |
| (iv) `dpaa2-verify/src` | 21,323 | 21,324 | +1 | 11,296 | 11,296 | 0 |
| (iv) `dpaa2-hal`, `dpaa2-config`, `dpaa2-trace` | 6,712 | 6,712 | 0 | 7,353 | 7,353 | 0 |
| **All `crates/*/src`** | **83,762** | **84,926** | **+1,164** | **51,094** | **52,098** | **+1,004** |

Integration test trees (`crates/*/tests`, total lines):

| Crate | Before | After |
|---|---:|---:|
| dpaa2-api | 1,357 | 1,357 |
| dpaa2-cli | 16,261 | 16,394 |
| dpaa2-mc | 3,092 | 3,187 |
| dpaa2-tools | 2,364 | 2,579 |
| dpaa2-verify | 15,686 | 15,749 |

### 2.2 Code only

| Unit | Before | After | Δ |
|---|---:|---:|---:|
| engine → `passes/` | 2,176 | 2,303 | +127 |
| dpaa2-api | 15,497 | 16,026 | +529 |
| dpaa2-mc | 7,067 | 6,463 | −604 |
| dpaa2-tools | 5,010 | 5,861 | +851 |
| dpaa2-cli | 10,283 | 10,305 | +22 |
| **These four crates** | **37,857** | **38,655** | **+798** |

dpaa2-verify, dpaa2-hal, dpaa2-config and dpaa2-trace are unchanged in code lines.

### 2.3 Where the product lines went

| File | Product before | Product after |
|---|---:|---:|
| `families/verbs.rs` (new) | – | 482 (322 code), plus 186 test |
| `orchestration/run.rs` (new) | – | 346 (213 code), no test module |
| `pool.rs` (dpaa2-mc → dpaa2-tools) | 319 | 295 |
| `populate.rs` → `orchestration/population.rs` | 507 | 508 |
| `contract/recording.rs` | 521 | 623 |
| `contract/act.rs` | 394 | 468 |
| `contract/kernel.rs` | 170 | 208 |
| `contract/wire.rs` | 425 | 437 |
| `contract/fake.rs` | 2,449 | 2,459 |
| `contract/mc.rs` | 817 | 813 |
| `mutation/command.rs` | 620 | 685 |
| `orchestration/pipeline.rs` | 442 | 434 |

**Plain reading for order (C).**
- Product lines went **up** by 1,164 (about 800 of them code), not down.
- dpaa2-mc fell by 999 lines, but 826 of those are `pool.rs` and `populate.rs`, which now sit in dpaa2-tools at 803. The real saving in the backend crate is 173 product lines.
- The new verb table and run (828 lines), `contract/` (+232) and `passes/` (+160) outweigh it.
- Whether variance fell is for Pass 3.

### 2.4 `orchestration/passes/` by file

| File | Product | Test | Product functions |
|---|---:|---:|---:|
| `mod.rs` | 171 | 4,218 | 8 |
| `links.rs` | 645 | 0 | 16 |
| `containers.rs` | 457 | 0 | 9 |
| `switches.rs` | 373 | 0 | 7 |
| `demuxes.rs` | 308 | 0 | 3 |
| `population.rs` | 283 | 0 | 3 |
| `pools.rs` | 277 | 0 | 5 |
| `admission.rs` | 273 | 0 | 5 |
| `ports.rs` | 257 | 0 | 7 |
| `prune.rs` | 242 | 0 | 3 |

### 2.5 `McControl` methods

| Trait | Before | After | Difference |
|---|---:|---:|---|
| `McControl` | 41 | **40** | `root` deleted |
| `KernelControl` | 14 | 14 | – |
| `WireControl` | 1 | 1 | – |
| `WireRead` | 1 | 1 | – |

The 40 are 13 reads, 17 single changes and 10 row issuers. The attempt plan says "13 reads and 14 single-command changes", so its 14 does not add up.
- Reads (13): `observe`, `read_inventory`, `firmware_version`, `observe_dpmac`, `observe_dpseci`, `dprc_get_connection`, `dpni_get_link_state`, `observe_containers`, `observe_container`, `observe_dpsw`, `observe_dpdmux`, `observe_pool`, `observe_objects`.
- Row issuers (10): `create_dpni`, `create_dpni_in`, `connect`, `dpbp_create`, `dpmcp_create`, `dpcon_create`, `dpio_create`, `create_dpseci_in`, `create_dpsw_in`, `create_dpdmux_in`.

### 2.6 Verb rows: 19 (13 ruled creates, 5 legacy creates, 1 connect)

All 13 ruled creates are issued by one mutation function, in `crates/dpaa2-tools/src/orchestration/mutation/command.rs`. Backend callers are the thin `McControl` methods, reached by the passes through the run.

| Row | Kind | Mutation caller (`command.rs`) | Product callers in the backends and the fake |
|---|---|---|---|
| `DpbpCreate` | ruled | :400 | none |
| `DpniCreate` | ruled, no legacy | :396 | `dispatch.rs`:266, :279; `restool.rs`:2080, :2093; `fake.rs`:1181, :1195 |
| `DpmcpCreate` | ruled | :401 | none |
| `DpconCreate` | ruled | :403 | none |
| `DpioCreate` | ruled | :405 | **`dispatch.rs`:417** (reconciler route, see F1) |
| `DpseciCreate` | ruled | :399 | none |
| `DpswCreate` | ruled, no legacy | :397 | `dispatch.rs`:482; `restool.rs`:2339; `fake.rs`:1661 |
| `DpdmuxCreate` | ruled, no legacy | :398 | `dispatch.rs`:503; `restool.rs`:2369; `fake.rs`:1739 |
| `DpciCreate` | ruled, no legacy | :406 | none |
| `DpdceiCreate` | ruled, no legacy | :407 | none |
| `DpdmaiCreate` | ruled, no legacy | :408 | none |
| `DprtcCreate` | ruled, no legacy | :409 | none |
| `DpdbgCreate` | ruled, no legacy | :410 | none |
| `LegacyDpbpCreate` | legacy | none | `dispatch.rs`:369; `restool.rs`:2236; `fake.rs`:1576 |
| `LegacyDpmcpCreate` | legacy | none | `dispatch.rs`:380; `restool.rs`:2250; `fake.rs`:1584 |
| `LegacyDpconCreate` | legacy | none | `dispatch.rs`:395; `restool.rs`:2265; `fake.rs`:1593 |
| `LegacyDpioCreate` | legacy | none | `restool.rs`:2277; `fake.rs`:1603; **not dispatch** |
| `LegacyDpseciCreate` | legacy | none | `dispatch.rs`:435; `restool.rs`:2300; `fake.rs`:1626 |
| `DpniConnect` | connect | none | `restool.rs`:2102 only |

- No row is without a product caller, and no legacy row is called by the mutation.
- The fake's `connect` (`crates/dpaa2-api/src/contract/fake.rs`:1199) issues no row and sets no plug. The portal connect is N7. So the connect row has one issuer out of three backends.

### 2.7 Functions, `engine.rs` against `passes/`

| | Engine | `passes/` |
|---|---:|---:|
| Product functions | 66 | 66 |
| Functions in the tests module | 166 | 167 |
| Total | 232 | 233 |
| `#[test]` functions | 65 | 65 |

- The brief's 198 is **not reproduced**. I counted every line that opens a `fn`, nested and generic ones included.
- **Product functions on one side only: none**, by name and multiplicity.
- **Test functions on one side only: one**, `all_ensure_passes_on` (`crates/dpaa2-tools/src/orchestration/passes/mod.rs`:2017), a helper taking a root.
- Of 65 distinct product names, 28 have identical text (signature and visibility included, indentation ignored) and 37 differ. Nearly all of the 37 are within a line or two of their old length. Only `pending_demux_creates` (26 → 30) and `plan_links` (50 → 54) grow by 4. Pass 2 can start from this list.

*Identical (28):* `default`, `plan_containers`, `plan_prune_report`, `root_dpni_candidates`, `fmt`, `reify_guard`, `interlock`, `container_pending`, `ambiguity_refusal`, `dpni_facing_uplink`, `prune_family`, `root_declared`, `ceiling_of`, `plan_pools`, `pending_child_creates`, `plan_population`, `children_of`, `link_container_id`, `link_observe_scope`, `link_ends`, `dpni_rows`, `invalidate`, `link_obligations`, `observe`, `wait_ready`, `resolve`, `unconverged_anchors`, `log_plan`.

*Changed (37):* `pair_containers`, `converge_containers`, `prune_containers`, `dispatch_candidate_teardown`, `prune_root_dpnis`, `release_child_bindings`, `planned_root_dpsws`, `switch_edges`, `resolve_switch_peer`, `dispatch_switch_create`, `plan_switches`, `converge_switches`, `root_fabric_dpnis`, `fabric_dpnis`, `plan_demuxes`, `dispatch_demux_steps`, `converge_demuxes`, `dispatch_teardown_step`, `dispatch_container_step`, `root_family_label`, `plan_pools_with_inventory`, `pending_demux_creates`, `plan_admission`, `converge_pools`, `child_tenants`, `converge_population`, `new`, `resolve_link_edge`, `materialize_link_end`, `plug_root_link_end`, `root_fabric_dpnis_pending`, `materialize_root_fabric_dpnis`, `dispatch_link_edge`, `converge_links`, `plan_links`, `ensure`, `apply`.

### 2.8 Test names (feed for Pass 5)

`#[test]` attributes: 2,587 → 2,588. dpaa2-api 573 → 580, dpaa2-mc 340 → 309, dpaa2-tools 290 → 315; other crates unchanged. Ten names exist only on `main`, ten only on the branch.

| Only on `main` (10) | Only on the branch (10) |
|---|---|
| `root_answers_the_container_the_dispatch_was_built_with` | `each_dpbp_row_issues_its_acts_in_its_order` |
| `root_answers_the_container_the_portal_was_built_with` | `a_failed_leg_names_its_act_and_the_created_object` |
| `root_answers_the_container_the_shim_was_built_with` | `a_failed_leg_lists_the_acts_that_landed_and_stops_the_error_on_the_object` |
| `vfio_handoff_sets_override_binds_and_classifies_the_driver_link` | `vfio_handoff_over_sysfs_writes_override_and_bind_then_classifies_the_link` |
| `composite_topology_verbs_render_the_primitive_step` | `a_failed_create_names_no_object` |
| `composite_container_and_lifecycle_verbs_render_the_primitive_step` | `a_create_that_names_no_object_stops_the_verb` |
| `composite_dpni_creates_render_the_primitive_steps` | `the_fake_board_lists_a_dpbp_its_acts_made` |
| `composite_dpsw_create_renders_the_primitive_steps` | `a_kernel_write_is_carried_by_its_one_method_and_never_on_the_wire` |
| `composite_dpseci_create_renders_the_primitive_steps` | `the_verb_table_renders_the_restool_steps` |
| `composite_dpdmux_create_renders_the_primitive_steps` | `a_dpbp_create_refused_at_its_label_leaves_a_partial_row_naming_the_dpbp`, `a_dpbp_create_refused_at_its_create_leaves_no_row` |

(The last right-hand cell holds two names and the left column's ten are one per row, so the right column also totals ten once the VFIO rename is counted.)

### 2.9 Board changes outside a verb row in `passes/` (feed for N2)

| Kind | Sites | Count |
|---|---|---:|
| Destroy, unbind, bind | `containers.rs`:382, :409; `demuxes.rs`:233, :234; `population.rs`:263, :264; `ports.rs`:183, :193, :197; `prune.rs`:122, :123, :225; `switches.rs`:366, :367 | 14 |
| Disconnect, set-MAC | `containers.rs`:389; `ports.rs`:178, :187; `prune.rs`:120; `switches.rs`:225 | 5 |

- The brief says 12 for the first kind.
- Outside `passes/` in the same flow: `pipeline.rs`:286, :294; `pool.rs`:293; `population.rs`:420, :503, :504.
- By its pattern, the flow-acts detector names none of these verbs. It covers create, label, plug and connect only.

## 3. Residue sweep

| Pattern, in change-touched files | Result |
|---|---|
| `todo!`, `unimplemented!`, `dbg!`, `#[ignore]` | none |
| `#[allow(dead_code)]` | 2, both in test support and not added by this change: `crates/dpaa2-cli/tests/common/mod.rs`:3, `crates/dpaa2-mc/tests/contract/mod.rs`:732 |
| `#[expect(dead_code)]` | none |
| Lint `allow`s in the diff | moved with their functions; no new kind |
| Commented-out code | none |
| `ponytail:` | 1, not added by this change: `crates/dpaa2-api/src/contract/fake.rs`:1368 |
| Live path naming `engine.rs`, or dpaa2-mc `pool.rs` / `populate.rs` | none. The only `engine.rs` hit outside this change's folder and the archive is the banked `models/board/V-MVP-1/record/V-MVP-1-rev7.sh`:342, correctly left alone |
| Prose still naming an "engine" that no longer exists as a unit | yes, see F5 |

## 4. Findings

| ID | file:line | category | superseded-by | severity | disposition | verification |
|---|---|---|---|---|---|---|
| PASS1-F1 | `crates/dpaa2-mc/src/dispatch.rs`:417, reached from `passes/pools.rs`:263 and `orchestration/population.rs`:455; contradicted by `crates/dpaa2-api/src/families/verbs.rs`:10-12 and :365 | doc-drift. On the portal route the reconciler issues the **ruled** `DpioCreate` (label, then plug), while restool and the fake issue `LegacyDpioCreate`. The order equals `main`'s, so behaviour is unchanged. But the table says the legacy row is "the reconciler's dpio create", which is false on that route, and the fake exercises the other order | n/a | misleads-a-reader | amend the two comments now; hold-for-stage-8 for the route difference, which goes with the legacy rows | `grep -n 'DpioCreate::new' crates/dpaa2-mc/src/*.rs crates/dpaa2-api/src/contract/fake.rs` |
| PASS1-F2 | `crates/dpaa2-api/src/contract/kernel.rs`:172-208; `contract/act.rs`:37 | dead. `KernelWrite`, its `carry`, and `Act::Kernel` have no product constructor; the only uses are the test at `families/verbs.rs`:634-652. No row yields a kernel write | n/a | carries-cost | surface-for-user: write the VFIO row (F3) or delete the type, which overturns default D9 of the attempt plan | `git grep -nE 'KernelWrite::\|Act::Kernel' -- crates` shows a product issuer, or nothing |
| PASS1-F3 | `openspec/changes/typed-orchestration/design.md`:95-97 against `crates/dpaa2-tools/src/orchestration/population.rs`:501-504 | doc-drift. Design D7 says the container's VFIO bind (override, then bind) "is a row". It is a hand-written pair of calls. The same two writes are also issued by the mutation at `mutation/families/dprc.rs`:315 and :284 | n/a | breaks-a-claim | fix-in-change, decided with F2. Fold: one `VfioBind` row both sites issue; it deletes the second statement of the order. Cost: the mutation must keep its checks between the acts | a VFIO row in `families/verbs.rs`, or D7 reworded |
| PASS1-F4 | `crates/dpaa2-tools/src/orchestration/pool.rs`:206 | dead. `create_dpio_seat` is public with no product caller; only its own test (`pool.rs`:688) calls it. Already so on `main`; task 5.1 moved it. Four doc sites point at it: `contract/mc.rs`:602, `pool.rs`:36 and :221, `population.rs`:372, `passes/pools.rs`:155 | n/a (dead before this change) | carries-cost | surface-for-user. Deleting it and its test drops a pinned dpmcp-before-dpio order that no product path uses | `git grep -n 'create_dpio_seat' -- crates` |
| PASS1-F5 | `crates/dpaa2-tools/src/orchestration/pipeline.rs`:4, :85; `passes/mod.rs`:226, :619, :807, :1214; `orchestration/mod.rs`:1; `contract/act.rs`:262-263 | stale. Prose names "one engine entry", "the engine seam", "the engine's order". `act.rs` also says `Acting` "goes away when the engine drives wire primitives directly", while `Run` now wraps every call in `Acting` | task 7.1, 'refactor(tools): the engine is passes that ask the run for verbs'; for `act.rs`, also task 6.1 | misleads-a-reader | amend | `grep -rnE 'engine (entry\|seam\|library)' crates/dpaa2-tools/src` returns 0; the `Acting` comment states its present role |
| PASS1-F6 | `crates/dpaa2-tools/Cargo.toml`:17 against `docs/architecture.md`:105 | doc-drift. The new architecture table says `dpaa2-tools` depends on `dpaa2-api` and `dpaa2-trace`. The manifest also lists `dpaa2-mc` (N14) and `dpaa2-hal`. No file of the crate names `dpaa2_hal`; the line is unused on `main` too | n/a | misleads-a-reader | fix-in-change: delete the `dpaa2-hal` line; `dpaa2-mc` goes with N14 | `git grep -n dpaa2_hal -- crates/dpaa2-tools` is empty; the floor is green after the deletion |
| PASS1-F7 | `cargo doc` lane; `target/gate-logs/review-pass1-floor.log`, `cargo doc` section | guard-drift. The floor runs rustdoc without denying warnings, so 2 `dpaa2-mc` link warnings pass. Origin against `main` not checked | n/a | carries-cost | drop-to the seed bead `dpaa2-controlplane-4g87`, unless a build of `main` shows this change added them | `cargo doc --workspace --no-deps` prints no warning |
| PASS1-F8 | `openspec/changes/typed-orchestration/attempt-plan.md`, the `McControl` ruling | doc-drift. "13 reads and 14 single-command changes" beside 10 sequences makes 37; the trait has 40, with 17 single changes | n/a | misleads-a-reader | amend; Pass 3 classifies the methods | count `fn` in `trait McControl`, `contract/mc.rs` |

## 5. Notes

| ID | file:line | category | superseded-by | severity | disposition | verification |
|---|---|---|---|---|---|---|
| NOTE-1 | `crates/dpaa2-tools/src/orchestration/passes/mod.rs`:172-4389 | simplify. **Confirmed.** 171 product lines and 4,218 test lines; 65 tests. Modules (lines / tests): `links` 388/7, `healing` 183/4, `pool` 403/9, `population` 140/2, `switched` 908/15, `demuxed` 1,087/18, `matrix` 1,011/9; one test sits outside these. The product files hold no tests | n/a | carries-cost | fix-in-change; layout to Pass 3. The modules map almost one to one onto the pass files. `matrix` uses fixtures of `switched`, so shared fixtures need their own home | 65 `#[test]` before and after; `mod.rs` under about 250 lines |
| NOTE-12 | `models/board/V-DPDMUX-4/intent-shared-uplink.toml`:10; `models/board/V-MVP-1/V-MVP-1.sh`:357-358; `models/board/V-ROLLBACK-1/V-ROLLBACK-1.sh`:77-78 | stale comments, already fixed. **Confirmed, harmless by this evidence.** All three are live suite inputs, comment lines only. No file under any `record/` or `corpus/` changed. V-MVP-1's banked text is the separate `record/V-MVP-1-rev7.sh`, untouched. The new paths to `r1_intent` and `plan_admission` resolve. None of the three got a `rev:` line for the edit | task 7.1 | misleads-a-reader | keep as is; Pass 4 rules on the record rule | `git diff --stat main..HEAD -- 'models/board/*/record' 'models/board/*/corpus'` is empty |
| NOTE-14 | `crates/dpaa2-tools/Cargo.toml`:16; sole product use `mutation/families/dpni.rs`:17, :209; definition `crates/dpaa2-mc/src/probe.rs`:43-61 | leak. **Confirmed.** It is the only product use of `dpaa2_mc` in the crate. The function reads through the two contract traits and calls a dpaa2-api judgment; it uses nothing of the backend crate. Outside dpaa2-mc no other crate calls it | task 5.1 (the pool and population sequences left, this one stayed) | breaks-a-claim (`docs/architecture.md`:105) | fix-in-change: move `probe.rs` and its tests to dpaa2-tools `orchestration/`, and make `dpaa2-mc` a dev-dependency. The tests in `orchestration/pool.rs`:310 and `population.rs`:529 still need it | `git grep -n dpaa2_mc -- crates/dpaa2-tools/src` shows test modules only; the floor is green |
| NOTE-15 | `crates/dpaa2-api/src/contract/recording.rs`:705 | stale. **Confirmed.** The test shows that the recording **layer's** root, set by `with_root`, is the ancestor journaled; its own comment at :702 says so | task 6.1, 'refactor(tools): the run holds the root and is the only caller of a verb' | misleads-a-reader | amend: rename to `a_plain_connect_journals_the_layers_root`, with a ledger line | the old name greps to 0; the test passes |
| NOTE-16 | `crates/dpaa2-tools/src/orchestration/passes/mod.rs`:4240 | **Located; the claim does not hold.** "(D5 row 8)" sits in the doc comment that opens at :4235, which names the change matcher-unification at :4236. The other D5 references in the file name it on their own or the next line. D5 exists in that archived design | n/a | carries-cost | keep as is; optionally repeat the change name inside the parenthesis when NOTE-1 moves the test | `grep -nE 'D5 row' crates/dpaa2-tools/src/orchestration/passes/mod.rs` |
| NOTE-18 | rows `crates/dpaa2-api/src/families/verbs.rs`:344, :352, :370; callers `mutation/command.rs`:401, :403, :399; test `verbs.rs`:613 | rows: **alive**. `DpmcpCreate`, `DpconCreate` and `DpseciCreate` each have exactly one product caller, the mutation. Test: duplicate. `the_fake_board_lists_a_dpbp_its_acts_made` proved the fake can carry a row before any fake create did | for the test, task 3.1, 'refactor(api): the fake board creates through its own single changes' | carries-cost | keep the rows; delete the test, with a ledger line. Fold: the shared scenario `a_create_in_the_root_lists_the_object_labelled_and_plugged_by_role` (`mutation/lifecycle.rs`:566-578), run for dpbp at `mutation/families/pool.rs`:124, drives the same row through the fake. Cost: dpaa2-api loses its own crate-local proof | `git grep -nE '(Dpmcp\|Dpcon\|Dpseci)Create::new' -- crates/dpaa2-tools`; the floor is green |

## Footer

**Read.**
- In full: the brief; `tasks.md` and `attempt-plan.md`; `families/verbs.rs`; `orchestration/run.rs`; `typed-verbs.sh`; `quality-floor.sh`.
- In part: `orchestration/pool.rs`, `population.rs`, `mutation/command.rs`, `mutation/lifecycle.rs`, `contract/{act,kernel,recording,fake}.rs`, `dispatch.rs`, `probe.rs`, `wire.rs`, `docs/architecture.md`, `design.md`, and the diff of `models/`, ADR-0023, the findings doc and the formal-models spec.
- By script: every `.rs` file under `crates/*/src` and `crates/*/tests`, both sides, for the counts and name sets.

**Deliberately not read.**
- The bodies of the 37 changed pass functions (Pass 2), the test diffs (Pass 5), the delta specs and ADR texts (Pass 4), and the detectors' patterns for holes (Pass 3).
- Nothing was built on `main`. No `pnpm`, `quint verify` or install was run, and nothing was BLOCKED. No tracked file was changed.

**Open questions.**
1. Do the two rustdoc link warnings exist on `main`? This needs a build of `main`.
2. How was the brief's figure of 198 functions counted? I get 232 on `main` and 233 on the branch.
3. F2 and F3 are one decision: does the VFIO bind become a row in this change, or does the kernel half of the act type go?
4. Only restool issues the connect row. Should the fake's `connect` plug the dpni as the row does? Passes 3 and 5 meet this under N7 and the fake mandate.
