# Pass 2 — The engine's guarantees, function by function

Scope executed: `main`'s `crates/dpaa2-tools/src/engine.rs` (product body, lines 1–3,126) against the reviewed tree's `crates/dpaa2-tools/src/orchestration/{passes/,run.rs,pipeline.rs,pool.rs,population.rs}` and `orchestration/mutation/command.rs`. Starting point: Pass 1 §2.7 (28 identical, 37 changed product functions; none on one side only).

## (a) Function map

All 66 old product functions have a home; no product function is gone; no new pass function lacks an ancestor. The only genuinely new surface is `orchestration/run.rs` (the `Run` type and its methods), ancestored by design D8 on the `McControl` calls it wraps, plus `create_by_row` / `create_on_the_wire` in `mutation/command.rs` (the mutation's row driver, ancestored on the deleted dpaa2-mc composite helpers).

**Identical (28, verified by Pass 1 text compare; spot-checked this pass):** `default`, `plan_containers`, `plan_prune_report`, `root_dpni_candidates`, `fmt`, `reify_guard`, `interlock`, `container_pending`, `ambiguity_refusal`, `dpni_facing_uplink`, `prune_family`, `root_declared`, `ceiling_of`, `plan_pools`, `pending_child_creates`, `plan_population`, `children_of`, `link_container_id`, `link_observe_scope`, `link_ends`, `dpni_rows`, `invalidate`, `link_obligations`, `observe`, `wait_ready`, `resolve`, `unconverged_anchors`, `log_plan`. These keep bare `&M`/`&K` receivers; they read only.

**Changed (37), old place = `crates/dpaa2-tools/src/engine.rs`, each read on both sides:**

| Function | New place | Changed how |
|---|---|---|
| `pair_containers` | `passes/containers.rs:89` | visibility only (`pub(super)`); body identical |
| `converge_containers` | `containers.rs:138` | `mc: &M` → `run: &Run<M,K>`; reads via `run.mc()`; dispatch via `run` |
| `prune_containers` | `containers.rs:263` | `(mc, kernel)` → `run`; same gates, order, verdicts |
| `dispatch_candidate_teardown` | `containers.rs:337` | receiver `run`; same attribution funnel |
| `dispatch_teardown_step` | `containers.rs:402` | destroy via `Acting::new(run.mc()).dprc_destroy`; unplug via `run.dprc_assign`; same step mapping and refusal text |
| `dispatch_container_step` | `containers.rs:431` | parent = `run.root()` (was `mc.root()`); create via `run.dprc_create` |
| `release_child_bindings` | `containers.rs:375` | `(mc, kernel, id)` → `(run, id)`; disconnect ancestor `run.root()`; same read-first on both seams |
| `prune_root_dpnis` | `passes/prune.rs:85` | `(mc, kernel)` → `run`; same disconnect→unbind→destroy order; disconnect ancestor `run.root()` |
| `planned_root_dpsws`, `switch_edges` | `passes/switches.rs:73,:85` | visibility only |
| `resolve_switch_peer` | `switches.rs:106` | `cache.mc.root()` → `cache.root` (cache carries the run's root); `pub(super)` |
| `dispatch_switch_create` | `switches.rs:182` | create/connect/plug via `run.create_dpsw_in`/`run.connect_switch_port`/`run.dprc_assign`; sever disconnect via `Acting(run.mc())` at `run.root()`; same step order, same interposition |
| `plan_switches` | `switches.rs:268` | receiver `run`; `observe_dpsw(run.root(), …)` |
| `converge_switches` | `switches.rs:330` | `(mc, kernel)` → `run`; recreate's unbind/destroy via Acting over the run's backends |
| `root_fabric_dpnis`, `fabric_dpnis` | `passes/links.rs:34,:43` | visibility only |
| `plan_demuxes` | `passes/demuxes.rs:90` | receiver `run`; root from run; `LinkPoolCache::new(run)` |
| `dispatch_demux_steps` | `demuxes.rs:200` | `(mc, kernel, …)` → `(run, …)`; companion/create/connects/plug via run; endpoint teardown `kernel.unbind` + `mc.destroy` via Acting; same step order |
| `converge_demuxes` | `demuxes.rs:256` | receiver `run`; same pending/refused/gate/dispatch order |
| `root_family_label` | `passes/pools.rs:64` | visibility only |
| `plan_pools_with_inventory` | `pools.rs:98` | `pub(super)` (crosses files); body identical |
| `converge_pools` | `pools.rs:166` | receiver `run`; `dispatch_pool_deltas(run, …)`; seat grow via `run.dpio_create`; `default_dpio_cfg` now from `dpaa2_api::families::dpio` (was `dpaa2_mc`) |
| `pending_demux_creates` | `passes/admission.rs:78` | receiver `run`; `pub(super)` |
| `plan_admission` | `admission.rs:190` | receiver `run`; feeds `plan_switches(plan, run)` and `pending_demux_creates(plan, run)`; fold identical |
| `child_tenants` | `passes/population.rs:78` | visibility only |
| `converge_population` | `population.rs:148` | `(mc, kernel)` → `run`; `dispatch_child_population(run, …)`; same consent/gate/judge/bind order |
| `LinkPoolCache::new` | `links.rs:104` | `fn new(mc: &M)` → `pub(super) fn new<K>(run: &Run<M,K>)`; cache gains a `root` field so no `.root()` backend call |
| `resolve_link_edge` | `links.rs:183` | `cache.mc.root()` → `cache.root` |
| `materialize_link_end` | `links.rs:224` | two-backend generic `<M, C>` → `(run, slot, cache)`; create via `run.create_dpni`; container `run.root()` |
| `plug_root_link_end` | `links.rs:251` | receiver `run`; plug via `run.dprc_assign` |
| `root_fabric_dpnis_pending` | `links.rs:275` | visibility + cache root; body same |
| `materialize_root_fabric_dpnis` | `links.rs:296` | receiver `run` |
| `dispatch_link_edge` | `links.rs:345` | connect via `run.dprc_connect(a.dpni, peer)`; the typed `ancestor` of `WireTransition::ConnectWire` is now **discarded** (`{ a, b, .. }`, links.rs:383) — see PASS2-F1 |
| `converge_links` | `links.rs:428` | receiver `run`; root/children/cache from run; same refuse-before-gate-before-dispatch order |
| `plan_links` | `links.rs:573` | receiver `run` |
| `ensure` | `passes/ports.rs:97` | `(mc, kernel)` → `run`; same loop, loop-breaker, gate, deadline order; `created` map still run-scoped |
| `apply` | `ports.rs:156` | Create/Connect/SetLabel via run; SetMac/Bind/Disconnect/Unbind/Destroy via Acting over the run's backends; Disconnect ancestor `run.root()` |

**Pipeline (not in the 66):** `converge` now takes `Run<M,K>` and calls `run.recording()` (both layers get `.with_root(run.root())`, `pipeline.rs:189` vs `main` building two rootless `Recording::new`); `passes()` identical stage list and stop logic; `Step` renamed `Pass`, enum `Run` renamed `RunOutcome`; `Pass::ALL` (`pipeline.rs:122-138`) equals `main`'s `Step::ALL` element for element. **Moved drivers:** `dispatch_pool_deltas`, `create_dpio_seat`, `create_one`, `reclaim`, `select_reclaimable` (`orchestration/pool.rs`) and `dispatch_child_population`, `plan_child_population`, `vfio_handoff`, `observe_link_census` (`orchestration/population.rs`) keep their bodies; creates/connects/assigns rerouted through `run`, destroys (`pool_destroy`, `destroy_dpseci`) and kernel writes stay direct via Acting; victim selection, busy-0xa discovery, seat order (dpmcp before dpio) unchanged against `crates/dpaa2-mc/src/{pool,populate}.rs` on `main`.

## (b) Guarantees, pass by pass

| Guarantee | Holds | Evidence |
|---|---|---|
| Order of board changes | YES | Every dispatch loop body maps the same typed steps to the same backend calls in the same order (all 37 bodies compared above); pipeline stage order `Pass::ALL` == `main` `Step::ALL` (`pipeline.rs:122-138`); connects now all issue at `run.root()`, equal because `connect_ancestor(root)` returns `root` by contract (`crates/dpaa2-api/src/plan/connect.rs:264`) — see PASS2-F1 for the discarded carrier |
| Idempotence (second run = identity) | YES | Converged early-returns preserved verbatim (`links.rs:443`, `pools.rs:198-201`, `switches.rs:338-345`, `containers.rs:147-149`, `demuxes.rs` hitless headline); the 65 engine tests moved whole and pass (Pass 1 §1, §2.7), including the idempotence witnesses |
| Level-triggered, no persisted state | YES | Every pass re-observes at entry (`observe_containers`/`observe`/`observe_pool` first call in each body); `Run` holds only backends, root, journal (`run.rs:29-34`), journal dies with the run (`rollback.rs:185-187`); `ensure`'s same-run `created` map unchanged (`ports.rs:105`) |
| Each refusal and its error | YES | All eleven outcome/refusal types moved text-identical: `Outcome`, `ContainerOutcome`, `PruneOutcome`, `RootDpniPruneOutcome`, `FamilyPruneOutcome`, `SwitchOutcome`, `DemuxOutcome`, `PoolOutcome`, `PopulationOutcome`, `DriftCause`, `LinkOutcome`, `ReifyRefusal`, `Pending`, `ambiguity_refusal` (compared side by side); every `Error::Backend` message string unchanged. The one changed error text is the verb path's stopped-create (N5, Pass 5's) |
| Journal row per change; rollback reverses it | YES, with one unproven new case | Journal written only by `Recording` (`recording.rs:88-112`); the pipeline's `run.recording()` is the product wrap (`run.rs:70-77`; the only other product wrap is the verify harness, `crates/dpaa2-verify/src/main.rs:821`); `apply_failure_policy` consumes the same recording layers (`pipeline.rs:213`). New partial row is in `journal.iter()` so the executor reverses it by construction, but no test proves it — PASS2-F2 |
| Admission and budget judgments | YES | `plan_admission` fold identical (`admission.rs:190-273` vs `engine.rs:1807-1889` on `main`); one-snapshot rule kept (single `read_inventory`); fixpoint tests intact (`crates/dpaa2-verify/tests/admission_oracle.rs:131,:142`) |
| Readiness waits | YES | `wait_ready` byte-identical (`ports.rs:69-91`) |
| Link, heal, prune behaviour | YES | `converge_links` resolve→refuse→gate→dispatch→read-back identical; rebind heal cycle identical (`population.rs:259-276`); all four prune passes keep both gates, teardown orders, and survivor checks |
| Outcome and drift-cause values the frontend maps | YES | `DriftCause`, all outcome enums and their fields unchanged; frontend-visible renames are only `Step`→`Pass`, `Run`→`RunOutcome` (pipeline types, dpaa2-cli updated in-change) |

## (c) Self-application (CLAUDE.md rule 6)

- Converged-intent fixpoint: present, `crates/dpaa2-verify/tests/admission_oracle.rs:131` (`converged_intent_re_admits_against_zero_free`) and `:142`.
- Twin-side verdict re-derivation: present, `crates/dpaa2-verify/tests/orchestration_replay.rs:152` (`check_pair`), exercised at `:272`.
- **Stopped-create error (new judgment): has its checks.** Derivation in `crates/dpaa2-api/src/contract/act.rs:220-242` (`named`); executing tests `crates/dpaa2-api/src/families/verbs.rs:590` (`a_failed_create_names_no_object`) and `:599` (`a_create_that_names_no_object_stops_the_verb`); pipeline-side `a_refused_verb_fails_the_run_in_its_step_under_the_policy` (`pipeline.rs:504`) asserts the failure names its act.
- **Partial journal row (new judgment): checks incomplete.** Writer side is checked (`crates/dpaa2-mc/tests/shim.rs:175` partial row; its sibling proves the no-row negative). But the promise at `crates/dpaa2-api/src/plan/rollback.rs:181` ("Rollback reverses the row either way") has no test, `rollback_exec.rs` contains no partial-aware code or test, and the replay/conformance oracle in dpaa2-verify never reads the `partial` field (zero hits crate-wide) — so the new judgment has neither its fixpoint-style reversal check nor a twin-side re-derivation. PASS2-F2.

## (d) Reads

The reconciler gained none of the mutation's reads or checks: no pass imports or performs `held_for`/`listed_label`/`placement`/`Accepted` checks (those live only in `mutation/command.rs:330-471`); every pass still sends whole sequences through the run's thin methods and judges by its own census re-read. It lost none of its own: per-pass board-read expressions are textually identical on both sides — containers: 1 `observe_containers` + 1 `observe_container` per touched; container prune: 1 + per-candidate (`bound_driver`, `observe_pool(Dpni)`, per-row `dprc_get_connection`) + per-dispatched `observe_container`; root-dpni prune: 2 `observe`; pools: `read_inventory` + 4 `observe_pool` (plan) + 2 per dispatched family + 1 dpio post-read; population: 2 `observe_containers` + per-child plan reads + read-back; links: 1 `observe_containers` + 1 cached `observe_pool` per container + 2 `dprc_get_connection` per both-present edge + 1 per actuated; switches: `observe_pool(Dpsw)` + `observe_dpsw` per present + `observe_containers` + `dpni_facing_uplink`'s sweep; demuxes: `observe_containers` + per-demux 2 `observe_pool` + `observe_dpdmux`; admission: the one-inventory fold plus the two estimates. The only deleted lookups are `.root()` calls (never a board command on any backend; now the run's field), so wire traffic is identical.

## (e) The run

Built once where the frontend assembles the backends (`crates/dpaa2-cli/src/board.rs:196-226`, both the restool and the dispatch seat); private fields, one constructor (`run.rs:29-47`); no code path reads the root from a backend (`McControl::root` deleted, Pass 1 §2.5; `root-lookups` detector enforcing at 0, `scripts/checks/typed-verbs.sh:139-142`); no product function takes a bare root beside a run (the only bare-root product signatures are the pure helpers `link_container_id`/`link_observe_scope`, `passes/mod.rs:154,:168`, which take no backend); the pipeline's `run.recording()` is the product journal writer (`pipeline.rs:189`; the verify harness's own wrap at `crates/dpaa2-verify/src/main.rs:821` is the one other, deliberate, site).

## Findings

| ID | file:line | category | superseded-by | severity | disposition | verification |
|---|---|---|---|---|---|---|
| PASS2-F1 | `crates/dpaa2-tools/src/orchestration/passes/links.rs:383` (pattern `ConnectWire { a, b, .. }`) against `crates/dpaa2-api/src/plan/connect.rs:334` (the typed `ancestor` field) and `run.rs:257` (connect pinned to the run's root) | constraint-hole. The old engine dispatched the connect at the transition's resolved `ancestor` (`engine.rs:2651-2653` on `main`); the new dispatch discards that field and issues at `run.root()`. Equal today only because `connect_ancestor(root)` returns `root` by contract (`connect.rs:261-264`); if the resolution ever narrows, the run silently overrides the plan's typed answer | n/a | carries-cost | amend: destructure `ancestor` and `debug_assert_eq!(ancestor, run.root())`, or have `run.dprc_connect` take the typed ancestor; one line either way | `grep -n 'ConnectWire { a, b' crates/dpaa2-tools/src/orchestration/passes/links.rs` shows the field consumed or asserted |
| PASS2-F2 | `crates/dpaa2-api/src/plan/rollback.rs:181-182` (the promise and the `partial` field) against `crates/dpaa2-api/src/plan/rollback_exec.rs` (no partial-aware code or test) and dpaa2-verify (no reader of `partial` crate-wide) | unproven. The new partial-row judgment has its writer check (`crates/dpaa2-mc/tests/shim.rs:175`) but no test that rollback reverses a partial row, and no twin-side re-derivation in replay/conformance (rule 6) | n/a | breaks-a-claim (the spec line "A verb that fails after an act landed leaves a partial row … rollback reverses it" is untested on the reversal half) | fix-in-change for the reversal test (journal one partial `DpniCreated` row, run `apply_failure_policy`, assert the dpni is destroyed); surface-for-user for the replay-twin half, since teaching the conformance oracle the `partial` field may touch the known-unwritten O2 model addition (protected decision 3) | a test in `rollback_exec.rs` or `crates/dpaa2-verify/tests/` greps for `partial` and passes; `grep -rn partial crates/dpaa2-verify/src/intent` non-empty |
| PASS2-F3 | `crates/dpaa2-tools/src/orchestration/passes/links.rs:635-645` (`link_obligations(plan, mc, kernel)`) beside every sibling pass taking `run` | simplify. The one pass-family function still on bare backends; its caller hands it `run.mc(), run.kernel()` anyway. Harmless (reads only) but the seam lets a caller pair a foreign backend with a run | n/a | carries-cost | drop-to Pass 3's consolidation list (fold with the other bare-backend read functions `plan_containers`/`plan_prune_report`/`plan_pools`/`plan_population`/`observe`/`wait_ready`: either all on `&M` reads-only by convention, or all on the run) | a stated convention in `passes/mod.rs` docs, or uniform receivers; `grep -n 'mc: &M' crates/dpaa2-tools/src/orchestration/passes/*.rs` |
| PASS2-F4 | `crates/dpaa2-tools/src/orchestration/passes/ports.rs:162-163` and `pools.rs:172`, `population.rs:153-154`, `prune.rs:90-91`, `switches.rs:335-336`, `demuxes.rs:206-207`, `containers.rs:379-380` | duplicate. Seven passes open with the same two lines `let mc = &Acting::new(run.mc()); let kernel = &Acting::new(run.kernel());` to reach the non-verb single changes. Both sites: the repeated preludes and `run.rs`'s wrapped methods. Fold: `Run::acting_mc()`/`acting_kernel()` accessors (or one-act methods for destroy/disconnect/unbind as D2's successor decides); deletes ~14 lines; readability cost nil | n/a | carries-cost | hold-for-stage-8 (the destroy/disconnect one-act surface is exactly what default D2 deferred; adding accessors now churns the unsealed stack for little) | `grep -cn 'Acting::new(run\.' crates/dpaa2-tools/src/orchestration` drops to 0 after the fold |

## Notes owned by this pass

| ID | file:line | category | superseded-by | severity | disposition | verification |
|---|---|---|---|---|---|---|
| NOTE-2 | `crates/dpaa2-tools/src/orchestration/run.rs:57-65` (`mc()`, `kernel()`); the 14+5 sites of Pass 1 §2.9 plus `pipeline.rs:285,:293` and `pool.rs:293`, `population.rs:420,:503-504` | **Judged: 'the run is the only caller of a verb' holds in fact.** Every create, label, plug and connect in the flow code goes through a `run.*` method (verified in all ten pass bodies, `pool.rs` and `population.rs`); the flow-acts detector covers exactly those act kinds and enforces 0 (`typed-verbs.sh:131-135`). The 19 direct calls are destroy, unbind, bind, disconnect and set-MAC — single changes outside the verb vocabulary by default D2 — issued via `Acting` over the run's own (recording) backends, so policy and journal visibility equal `main`. The detector does not see them **by stated scope** (its pattern lists no destroy/disconnect/set-MAC), not through a pattern hole; the one textual weakness is the excuse regex `run[.][a-z_]+[(]` (`typed-verbs.sh:135`), which excuses any local *named* `run` regardless of type — that hole belongs to N17 (Pass 3) | n/a | carries-cost | keep for stages 1-7 (D2 stands); recommend the synthesis carry "destroy/disconnect rows or run one-act methods" as a stage-8/later consolidation beside D2's review | `TYPED_VERBS_ENFORCE=1 scripts/checks/typed-verbs.sh` stays 0; `grep -cn 'Acting::new(run\.' crates/dpaa2-tools/src/orchestration` names every non-verb site |
| NOTE-9 | `crates/dpaa2-api/src/contract/act.rs:453-461` (`by_reference!` emitting `impl<B: Seam + ?Sized> Seam for &B`); `contract/wire.rs:291,:432` | **Judged: sound and needed.** A `Run` owns its backends by value, so a run over borrowed backends needs `&B: McControl` — used in product-shaped tests (`crates/dpaa2-verify/tests/restool_absent_preflight.rs:86`, many dpaa2-cli tests `Run::new(&board, …)`). The impls are plain forwarding, total per trait (a missing method is a compile error), the standard library idiom; no behaviour, no journal or policy bypass (a forwarded `&Recording<B>` still records) | n/a | carries-cost (four more impls to read) | keep | `cargo build` fails if a trait method lacks its forward; `grep -n 'for &B' crates/dpaa2-api/src/contract/{act,wire}.rs` |
| NOTE-10 | `crates/dpaa2-api/src/contract/recording.rs:172-176` (the rootless-connect `Error::Config` refusal), `:60` (`root: Option<DprcId>`), `:80` (`with_root`) | **Judged: unreachable in product; a runtime guard where a typestate would do.** Both product constructors set the root — `run.rs:72-73` (`run.recording()`) and `crates/dpaa2-verify/src/main.rs:821`; only test-built layers can hit the refusal. The refusal is correct-by-refusal (it never sends the connect it cannot journal), but an `Option` root on a layer whose product form always has one is a representable invalid state, against the typestate tenet | n/a | carries-cost | keep as is in this change; fold `with_root` into the constructor (root a required parameter) with stage 8's cleanup, deleting the `Option` and the refusal | `grep -rn 'Recording::new' crates --include='*.rs'` shows every product site chained with `.with_root`; after the fold, `grep -n 'root: Option' crates/dpaa2-api/src/contract/recording.rs` is empty |

## (f) Software gaps

- **Nothing the old engine did is homeless.** 66/66 product functions mapped; every refusal, gate, order, read-back and outcome value carried (table (b)).
- **Done twice:** the ten sequence orders exist in the dpaa2-api rows and again in each backend's thin methods — protected decision 1/2, recorded not judged here (Pass 3 mandate h). `create_dpio_seat` still restates dpmcp-before-dpio with no product caller — already PASS1-F4, not re-filed. The seven `Acting` preludes are PASS2-F4.
- **Reaching around the run:** none found. The bare-backend read functions ((a) identical list, PASS2-F3) receive the run's own backends from the pipeline (`pipeline.rs:232`); the direct single changes go through the run's backends under `Acting`; no pass constructs a backend, reads a root, or writes the journal itself.

## Footer

**Read in full:** the brief and `pass1.md`; `main`'s `crates/dpaa2-tools/src/engine.rs:1-3126` (whole product body); in the reviewed tree: all ten `orchestration/passes/*.rs` product bodies, `orchestration/run.rs`, `orchestration/pipeline.rs` (and `main`'s pipeline.rs product body), `orchestration/pool.rs:1-310`, `scripts/checks/typed-verbs.sh`, `contract/recording.rs:1-165` plus its root/connect sections, `mutation/command.rs:330-479`, `rollback.rs:180-254`, `act.rs:220-309` and the `by_reference!` site.

**Read in part (targeted greps/reads):** `orchestration/population.rs` (all mutation sites and signatures), `main`'s `crates/dpaa2-mc/src/{pool,populate}.rs` (mutation sites only), `plan/connect.rs` (ancestor contract), `families/verbs.rs` (test names), `dpaa2-verify` (`admission_oracle.rs`, `orchestration_replay.rs`, `restool_absent_preflight.rs`, partial-field sweep), `dpaa2-cli/src/board.rs:160-240`, `crates/dpaa2-mc/tests/shim.rs` (grep only).

**Deliberately not read:** the 4,218 test lines of `passes/mod.rs` (Pass 1 pinned test identity; Pass 5 owns test diffs); the mutation family files beyond `command.rs` and signature greps; `dispatch.rs`/`restool.rs`/`portal_backend.rs` (Pass 5); the delta specs and ADR texts (Pass 4); `verbs.rs` row bodies beyond the named tests (Pass 3). Nothing was run; no file changed.

**Open questions:**
1. PASS2-F2's twin half: should the conformance oracle learn the `partial` field now (Rust-only change) or is it coupled to the unwritten O2 model addition? User call per protected decision 3.
2. Is the verify harness's own `Recording` wrap (`crates/dpaa2-verify/src/main.rs:821`) inside or outside the "pipeline's recording form is the only journal writer" claim? This pass read it as a deliberate harness twin; the synthesis should confirm.
3. The destroy/disconnect/set-MAC one-act surface (NOTE-2, PASS2-F4) — does D2's successor land with stage 8 or later? Affects whether the `Acting` preludes are worth folding now.
