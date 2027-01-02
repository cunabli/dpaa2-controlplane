# Engine survey (read-only, facts from code)

Paths relative to `crates/`. `E` = `dpaa2-tools/src/engine.rs`, `M/` = `dpaa2-tools/src/orchestration/mutation/`, `P` = `dpaa2-tools/src/orchestration/pipeline.rs`.
Test caller files: `TC` = dpaa2-tools/tests/convergence.rs, `TD` = dpaa2-tools/tests/dprc_convergence.rs, `TL` = dpaa2-tools/tests/link/, `CT` = dpaa2-cli/tests/, `VT` = dpaa2-verify/tests/, `ET` = engine.rs `mod tests` (E:3127-6908).
A "call" below may go through `Acting::new(..)` (same method, ActError) or a `Recording` wrapper.

## 1. Functions in engine.rs (non-test, E:1-3126)

Total 66: 24 public, 42 private (count includes trait-impl `default`/`fmt` and 5 `LinkPoolCache` methods). Test-module functions are not listed. "same" = callers in engine.rs product code.
Kind: **W** mutates the board (directly or through a callee), **R** reads only, **P** pure (no port call).

| line | function (short signature) | vis | port calls, in order | kind | callers (product; test) |
|---|---|---|---|---|---|
| 88 | `ConvergeConfig::default()` | trait impl | none | P | Default users; tests |
| 194 | `pair_containers(desired, convergences)` | priv | none | P | 278; ET |
| 243 | `converge_containers(plan, mc, cfg) -> ContainerOutcome` | pub | observe_containers; [dispatch_container_step: dprc_create]*; observe_container per created | W | P:257; TD, CT intent/{status:154, plan/wiring:225, plan/budgets:345, apply/refusals:109}, VT restool_absent_preflight:102,106, ET |
| 322 | `plan_containers(plan, mc)` | pub | observe_containers | R | cli intent/plan/mod.rs:199; TD, VT preflight:99, ET |
| 337 | `plan_prune_report(plan, mc)` | pub | observe_containers | R | 373; cli intent/plan/mod.rs:200 |
| 367 | `prune_containers(plan, mc, kernel, cfg) -> PruneOutcome` | pub | plan_prune_report; per candidate: release_child_bindings, dispatch_candidate_teardown; observe_container per dispatched | W | P:286; TD, VT preflight:111, ET |
| 441 | `dispatch_candidate_teardown(candidate, id, mc)` | priv | dispatch_teardown_step per step | W | 415 |
| 494 | `root_dpni_candidates(observed, declared)` | priv | none | P | 535 |
| 525 | `prune_root_dpnis(plan, mc, kernel, cfg)` | pub | observe; per dpni: dprc_disconnect (if connected), kernel.unbind, destroy; observe | W | P:310; TD, ET |
| 600 | `release_child_bindings(mc, kernel, id)` | priv | kernel.bound_driver; kernel.unbind_current(dprc) if bound; observe_pool(id, Dpni); per dpni dprc_get_connection, dprc_disconnect(root) | W | 414 |
| 638 | `ReifyRefusal::fmt` | trait impl | none | P | Display |
| 659 | `reify_guard(plan)` | pub | none | P | dpaa2-tools/src/lib.rs:101; ET |
| 719 | `planned_root_dpsws(plan)` | priv | none | P | 980; ET |
| 731 | `switch_edges(plan, dpsw)` | priv | none | P | 898, 1165, 1224; ET |
| 763 | `Pending::interlock()` | pub | none | P | 902, 1363 |
| 770 | `container_pending(container, msg)` | priv | none | P | 838, 1217 |
| 785 | `ambiguity_refusal(rows)` | priv | none | P | 250, 327, 991, 1244, 2334 |
| 814 | `resolve_switch_peer(plan, cache, children, endpoint)` | priv | mc.root; cache.fabric_dpnis (observe_pool Dpni) | R | 902, 1225; ET |
| 859 | `dpni_facing_uplink(mc, dpmac)` | priv | observe; observe_containers; per child observe_pool(Dpni), dprc_get_connection | R | 924 |
| 890 | `dispatch_switch_create(plan, mc, cache, children, obj)` | priv | resolve peers; dpni_facing_uplink; [dprc_disconnect(root)]; create_dpsw_in(None); connect_switch_port per port; dprc_assign(root, dpsw, None, Some(true)) | W | 1069, 1076 |
| 976 | `plan_switches(plan, mc)` | pub | observe_pool(None, Dpsw); observe_dpsw per present | R | 1045, 1813; ET |
| 1037 | `converge_switches(plan, mc, kernel, cfg)` | pub | plan_switches; observe_containers; per work: dispatch_switch_create, or kernel.unbind_current, destroy_dpsw(None), dispatch_switch_create | W | P:274; ET |
| 1148 | `root_fabric_dpnis(plan)` | priv | none | P | 2709, 2873; ET |
| 1157 | `fabric_dpnis(plan)` | priv | none | P | 1149, 2393; ET |
| 1185 | `plan_demuxes(plan, mc)` | pub | observe_containers; per demux resolve_switch_peer, observe_pool(Dpmcp), observe_pool(Dpdmux), observe_dpdmux | R | 1357; cli intent/plan/mod.rs:203; CT plan/wiring:268, ET |
| 1294 | `dispatch_demux_steps(mc, kernel, obj, present, steps)` | priv | per MuxStep: dpmcp_create / create_dpdmux_in / connect_demux_port(uplink) / connect_demux_port(downlink) / kernel.unbind + destroy / dprc_assign(container, demux, None, Some(true)) | W | 1392 |
| 1351 | `converge_demuxes(plan, mc, kernel, cfg)` | pub | plan_demuxes; dispatch_demux_steps | W | P:280; ET |
| 1455 | `prune_family(plan, mc, kernel, cfg, family, destroy)` | pub | observe_pool(None, family); per candidate kernel.unbind_current, destroy closure (P:294 destroy_dpdmux / P:302 destroy_dpsw); observe_pool | W | P:293, P:301; ET |
| 1520 | `dispatch_teardown_step(step, id, mc)` | priv | dprc_destroy(id) or dprc_assign(id, obj, None, Some(false)) | W | 447 |
| 1550 | `dispatch_container_step(step, mc)` | priv | dprc_create(root, options, label) | W | 280 |
| 1613 | `root_declared(plan)` | priv | none | P | 533, 1203, 1663, 1740, 1960, 2144, 2263 |
| 1624 | `root_family_label(plan, family)` | priv | none | P | 1982, 2018; ET |
| 1635 | `ceiling_of(inventory, family)` | priv | none | P | 1674 |
| 1652 | `plan_pools(plan, mc)` | pub | read_inventory; plan_pools_with_inventory | R | 1930; P:323; TD, ET |
| 1658 | `plan_pools_with_inventory(plan, mc, inv)` | priv | observe_pool(None) x3 trio; observe_pool(None, Dpio) | R | 1654, 1812 |
| 1699 | `pending_demux_creates(plan, mc)` | priv | observe_containers; observe_pool(Dpdmux) per demux | R | 1873; ET |
| 1730 | `pending_child_creates(plan, mc)` | priv | observe_containers; observe_pool per child per trio family | R | 1878 |
| 1807 | `plan_admission(plan, mc)` | pub | read_inventory; plan_pools_with_inventory; plan_switches; pending_demux_creates; pending_child_creates | R | lib.rs:104; cli intent/plan/mod.rs:198; VT rollback_preflight, vadmit1_intents:71, preflight:82, ET |
| 1923 | `converge_pools(plan, mc, cfg, pass)` | pub | plan_pools; per trio family dpaa2_mc::dispatch_pool_deltas (see 1a); dpio_create x deficit (grow); observe_pool(Dpio) | W | P:246 (Grow), P:316 (Shrink); TD, CT plan/wiring:226, ET |
| 2120 | `child_tenants(plan)` | priv | none | P | 1734, 2149 |
| 2138 | `plan_population(plan, mc, kernel)` | pub | observe_containers; dpaa2_mc::plan_child_population per child | R | 2198, 2903; P:326; cli intent/plan/mod.rs:201; TD, ET |
| 2190 | `converge_population(plan, mc, kernel, cfg)` | pub | plan_population; observe_containers; per child dpaa2_mc::dispatch_child_population; KernelDriven unbound: kernel.dprc_kernel_bind; VFIO bound+unconverged: kernel.vfio_unbind, kernel.vfio_bind, plan_child_population; VFIO unbound: dpaa2_mc::vfio_handoff | W | P:263; TD, CT plan/{wiring:227, budgets:346}, VT preflight:107, ET |
| 2330 | `children_of(plan, observed)` | priv | none | P | 1063, 1202, 1709, 1739, 2147, 2266, 2715, 2842 |
| 2340 | `link_container_id(root, container, children)` | priv | none | P | 836, 1212, 1712, 2396, 2472-2473; ET |
| 2354 | `link_observe_scope(root, id)` | priv | none | P | 1220, 1308, 1715, 2401; ET |
| 2372 | `LinkPoolCache::new(mc)` | priv | none | P | 1064, 1204, 2719, 2844 |
| 2384 | `LinkPoolCache::fabric_dpnis` | priv | mc.root; dpni_rows per container | R | 840, 2550, 2577, 2875 |
| 2412 | `LinkPoolCache::link_ends` | priv | dpaa2_mc::observe_link_census (dprc_get_connection + dpni_rows) | R | 2477 |
| 2428 | `LinkPoolCache::dpni_rows(scope)` | priv | observe_pool(scope, Dpni), cached | R | 2401, 2420, 2533, 2551 |
| 2439 | `LinkPoolCache::invalidate(scope)` | priv | none | P | 2502 |
| 2450 | `resolve_link_edge(cache, plan, a, b, children)` | priv | mc.root; cache.link_ends | R | 2722, 2850; ET |
| 2491 | `materialize_link_end(mc, slot, cache)` | priv | create_dpni(label, cfg) if CreateRoot; mc.root | W | 2589, 2629, 2630 |
| 2519 | `plug_root_link_end(mc, end, cache, fresh)` | priv | mc.root; dpni_rows(None) if not fresh; dprc_assign(root, dpni, None, Some(true)) if unplugged | W | 2590, 2654, 2655 |
| 2544 | `root_fabric_dpnis_pending(cache, plan, children, consumers)` | priv | fabric_dpnis; dpni_rows(None) | R | 2778 |
| 2565 | `materialize_root_fabric_dpnis(mc, cache, plan, children, consumers)` | priv | mc.root; per consumer materialize_link_end, plug_root_link_end | W | 2802 |
| 2614 | `dispatch_link_edge(mc, cache, plan, verdict)` | priv | materialize_link_end x2; dprc_get_connection per non-fresh end; dprc_connect(ancestor); plug_root_link_end x2 | W | 2798 |
| 2696 | `converge_links(plan, mc, cfg)` | pub | observe_containers; resolve_link_edge; dprc_get_connection (pre-pass); dispatch_link_edge; materialize_root_fabric_dpnis; dprc_get_connection read-back | W | P:268; TL, CT plan/wiring:228, ET |
| 2840 | `plan_links(plan, mc)` | pub | observe_containers; resolve_link_edge; dprc_get_connection; fabric_dpnis | R | cli intent/plan/mod.rs:202; ET |
| 2898 | `link_obligations(plan, mc, kernel)` | pub | plan_population | R | cli intent/status.rs:116 |
| 2914 | `observe(mc, kernel)` | pub | mc.observe; kernel.netdev_of per dpni | R | 2975; P:331; cli intent/status:114, intent/plan/mod:189, object/families/dpmac:204, systemd/service/apply:105; TC, dpaa2-tools/tests/status/port.rs, CT object/families/dpmac |
| 2935 | `wait_ready(mc, timeout, interval)` | pub | mc.observe in retry loop | R | cli mc/wait_ready.rs:55 |
| 2963 | `ensure(desired, mc, kernel, cfg)` | pub | loop: observe; apply (pure reconcile_with between) | W | P:251; TC, tools tests/status/port.rs, CT object/families/dpmac:73, ET |
| 3023 | `apply(plan, observed, mc, kernel, created)` | pub (also re-exported lib.rs:23-27) | per Transition: create_dpni / connect / set_mac / kernel.bind / dprc_disconnect(root) / kernel.unbind / destroy / set_label | W | 3011 only |
| 3080 | `resolve(port, created, observed)` | priv | none | P | 3040, 3045, 3050 |
| 3093 | `unconverged_anchors(plan)` | priv | none | P | 3006 |
| 3112 | `log_plan(observed, plan)` | priv | none | P | 2978 |

Mutating (W) functions: 21.

### 1a. dpaa2-mc functions that issue calls on the engine's behalf

| file:line | function | calls, in order | kind | engine call site |
|---|---|---|---|---|
| dpaa2-mc/src/pool.rs:136 | dispatch_pool_deltas | create_one (pool.rs:244: dpbp_create / dpmcp_create / dpcon_create) x create; observe_pool; per victim reclaim (pool.rs:303: dprc_assign(unplug) if plugged, then pool_destroy; McStatus 0xa on a managed victim is skipped as "drawn"); observe_pool | W | E:1983; populate.rs:429 |
| dpaa2-mc/src/populate.rs:380 | dispatch_child_population | per dpni: create_dpni_in if absent, dprc_connect(root) if needed; create_dpseci_in x N; destroy_dpseci x M; dispatch_pool_deltas per trio; observe_pool(Dpio); dpio_create x deficit; observe_pool x2; judge_dpseci | W | E:2269 |
| dpaa2-mc/src/populate.rs:252 | plan_child_population | observe_pool(Dpni); observe_link_census; dprc_get_connection; observe_pool trio; observe_pool(Dpio); kernel.bound_driver; judge_dpseci (populate.rs:213: observe_pool(Dpseci), observe_dpseci) | R | E:2155, 2309 |
| dpaa2-mc/src/populate.rs:121 | observe_link_census | rows_of; dprc_get_connection | R | E:2420 |
| dpaa2-mc/src/populate.rs:500 | vfio_handoff | kernel.vfio_set_override, vfio_bind, bound_driver | W | E:2322 |
| dpaa2-mc/src/pool.rs:69 | default_dpio_cfg | none | P | E:2020; populate.rs:454 |

### 1b. What some single McControl calls do in the restool shim (dpaa2-mc/src/restool.rs)

| method | restool commands, in order | line |
|---|---|---|
| create_dpni (root) | create, set-label | 2130 |
| create_dpni_in | create, set-label, assign plugged=1 | 2147 |
| connect | assign plugged=1, connect, sync | 2167 |
| dpbp/dpmcp/dpcon/dpio_create, create_dpseci_in | create, assign plugged=1, set-label (create_and_plug 1547) | 2293-2357 |
| create_dpsw_in / create_dpdmux_in | create, set-label | 2400 / 2440 |
| dprc_create | one create with --label | 2230 |

## 2. Engine mutations and the matching object verb

| engine site | engine act | object verb | difference / NONE detail |
|---|---|---|---|
| E:1569 dispatch_container_step | dprc_create | dprc create | same call |
| E:1528 dispatch_teardown_step | dprc_destroy | dprc destroy | same call |
| E:1533 dispatch_teardown_step | dprc_assign(id, obj, None, Some(false)) | dprc assign (plugged=false) | same call; verb first reads the holder |
| E:608 release_child_bindings | kernel.unbind_current(dprc) | dprc unbind | verb (dprc.rs:337-354) uses vfio_unbind when the driver is vfio-fsl-mc; engine uses unbind_current for any driver |
| E:615 release_child_bindings | dprc_disconnect(root, dpni) | dpni disconnect | same call |
| E:561 prune_root_dpnis | dprc_disconnect | dpni disconnect | same call |
| E:563 | kernel.unbind(dpni) | dpni unbind | same call |
| E:564 | destroy(dpni) | dpni destroy | same call |
| E:933 dispatch_switch_create | dprc_disconnect (sever uplink) | dpni disconnect | same call |
| E:947 | create_dpsw_in(None) | dpsw create | same call |
| E:952 | connect_switch_port | dpsw connect | same call; verb also reads the switch and may plug a dpni peer |
| E:957 | dprc_assign(root, dpsw, None, Some(true)) | dprc assign (object = the dpsw) | no dpsw verb plugs the switch itself; Containers::assign also runs plug_admitted |
| E:1074 converge_switches | kernel.unbind_current(dpsw) | dpsw unbind | same call |
| E:1075 | destroy_dpsw(None) | dpsw destroy | same call |
| E:1308 dispatch_demux_steps | dpmcp_create | dpmcp create | verb uses another path: wire Create, SetLabel, dprc_assign; engine's McControl call does create, plug, label |
| E:1315 | create_dpdmux_in | dpdmux create | same call |
| E:1319, E:1323 | connect_demux_port | dpdmux connect | same call; engine sends no peer plug here |
| E:1328-1329 | kernel.unbind(dpni), destroy(dpni) | dpni unbind, dpni destroy | same calls |
| E:1333 | dprc_assign(container, demux, plug) | dprc assign (object = the dpdmux) | no dpdmux verb plugs the demux |
| E:1494 prune_family | kernel.unbind_current(dpsw/dpdmux) | dpsw unbind / dpdmux unbind | same call |
| P:294 | destroy_dpdmux | dpdmux destroy | same call |
| P:302 | destroy_dpsw | dpsw destroy | same call |
| E:1983 -> pool.rs:252-254 (grow) | dpbp_create / dpmcp_create / dpcon_create | dpbp / dpmcp / dpcon create | verb issues Primitive::Create, SetLabel, dprc_assign (three acts, label before plug) |
| E:1983 -> pool.rs:310 (reclaim) | dprc_assign(unplug) | dprc assign (plugged=false) | NONE as one verb: the pool destroy verb does not unplug; engine treats an unplug refusal 0xa as "drawn" and skips |
| E:1983 -> pool.rs:317 | pool_destroy | dpbp/dpmcp/dpcon destroy | same call |
| E:2020; populate.rs:454 | dpio_create | dpio create | verb uses wire Create, SetLabel, dprc_assign |
| populate.rs:392 | create_dpni_in (create+label+plug) | dpni create (child) + dprc assign | NONE as one verb: the child dpni create verb leaves it unplugged (dpni.rs:83-86) |
| populate.rs:397 | dprc_connect(root) | dpni connect | same call; verb would first plug unplugged ends (EdgeConnectOperands plug flag) |
| populate.rs:413 | create_dpseci_in | dpseci create | verb uses wire Create(Dpseci), SetLabel, dprc_assign |
| populate.rs:419 | destroy_dpseci | dpseci destroy | same call |
| E:2298 converge_population | kernel.dprc_kernel_bind | dprc bind (KernelDriven) | same call; verb also checks the bound driver and fails if absent |
| E:2322 -> populate.rs:502-503 | vfio_set_override, vfio_bind | dprc bind (VfioConsumer) | same calls; verb checks the override between them |
| E:2306-2307 rebind | kernel.vfio_unbind, kernel.vfio_bind | NONE | dprc unbind + bind would also send vfio_set_override. HAL fact: vfio_unbind clears the override (dpaa2-mc/src/kernel.rs:190-197) and the engine rebind does not write it again |
| E:2500 materialize_link_end | create_dpni | dpni create (root) | same call (verb sets cfg.root_container = true) |
| E:2537 plug_root_link_end | dprc_assign(root, dpni, plug) | dprc assign | same call |
| E:2653 dispatch_link_edge | dprc_connect(ancestor, a, b) | dpni connect | same call; order differs: engine connects then plugs, the verb plugs then connects |
| E:3035 apply | create_dpni | dpni create | same call |
| E:3041 apply | connect(dpni, dpmac) (McControl::connect: plug+connect+sync) | dpni connect (Peer::Port) | verb uses dprc_assign then dprc_connect, not McControl::connect; no verb calls McControl::connect |
| E:3046 | set_mac | dpni config {mac} | verb adds a read-back check |
| E:3051 | kernel.bind(dpni) | dpni bind | verb also probes and fails on Pending/Deferred; engine only nudges |
| E:3055 | dprc_disconnect(root) | dpni disconnect | same call |
| E:3061 | kernel.unbind(dpni) | dpni unbind | same call |
| E:3065 | destroy | dpni destroy | same call |
| E:3071 | set_label(dpni) | dpni config {label} | verb adds a read-back check |

Engine never calls: dprc_unassign, dprc_set_label, dprc_set_locked, actuate (no Primitive).

## 3. Verb table (M/table.rs:25-43) and the commands each verb issues

16 family rows (Dpaiop empty); 60 family+verb pairs. Reads (held_for, checks) are omitted; commands only. `W:` = WireControl Primitive, `MC:` = McControl method, `K:` = KernelControl. **[2+]** marks a sequence that can issue two or more commands; bracketed commands are conditional.

| family (table line) | verb | commands, in order | impl |
|---|---|---|---|
| dprc (27) | create | MC dprc_create | families/dprc.rs:117 |
| | destroy | MC dprc_destroy | :139 |
| | assign | MC dprc_assign (move and/or plug in one) | :166 |
| | unassign | MC dprc_unassign | :187 |
| | config **[2+]** | [MC dprc_set_label], [MC dprc_set_locked] | :213, :223 |
| | bind **[2+]** | Kernel: K dprc_kernel_bind. VFIO: K vfio_set_override, K vfio_bind | :312-323, :288 |
| | unbind | K vfio_unbind or K unbind_current | :346-349 |
| dpni (28) | create **[2+]** | root: MC create_dpni. child: W Create, W SetLabel (plug=false) | families/dpni.rs:73-91; command.rs:357 |
| | destroy | MC destroy | :106 |
| | connect **[2+]** | [MC dprc_assign object], [MC dprc_assign peer dpni], MC dprc_connect(root) | :114-127; edge.rs:110-124 |
| | disconnect | MC dprc_disconnect(root) | :126; edge.rs:128 |
| | config **[2+]** | [MC set_label], [MC set_mac] | :174, :183 |
| | bind | K bind | :211 |
| | unbind | K unbind | :240 |
| dpmac (29) | config | W SetLabel | families/dpmac.rs:11; command.rs:248 |
| dpbp (30), dpio (31), dpcon (32), dpmcp (33) | create **[2+]** | W Create, W SetLabel, [MC dprc_assign plug] | families/pool.rs:15-28; command.rs:357-405 |
| | destroy | MC pool_destroy | pool.rs:18-27 |
| | config | W SetLabel | command.rs:248 |
| dpseci (34) | create **[2+]** | W Create(Dpseci), W SetLabel, [MC dprc_assign] | families/dpseci.rs:16-18 |
| | destroy | MC destroy_dpseci | :21 |
| | config | W SetLabel | lifecycle.rs:49 |
| dpsw (35) | create | MC create_dpsw_in | families/dpsw.rs:31 |
| | destroy | MC destroy_dpsw | :34 |
| | connect **[2+]** | [MC dprc_assign peer dpni], MC connect_switch_port(root) | :105-120; interface.rs:215-228 |
| | disconnect | W Disconnect(root, interface) | interface.rs:255-259 |
| | config | W SetLabel | lifecycle.rs:49 |
| | unbind | K unbind_current | command.rs:458-463 |
| dpdmux (36) | create | MC create_dpdmux_in | families/dpdmux.rs:22 |
| | destroy | MC destroy_dpdmux | :25 |
| | connect **[2+]** | [MC dprc_assign peer dpni], MC connect_demux_port(root) | :29-43; interface.rs:215 |
| | disconnect | W Disconnect (a downlink facing a dpni is refused first) | interface.rs:242-259 |
| | config | W SetLabel | lifecycle.rs:49 |
| | unbind | K unbind_current | command.rs:458 |
| dpaiop (37) | (none) | - | - |
| dpci (38) | create **[2+]** | W Create(Dpci), W SetLabel (never plugged) | families/dpci.rs:21-24 |
| | destroy | W Destroy | command.rs:438 |
| | connect **[2+]** | [MC dprc_assign object], [MC dprc_assign peer], W Connect(root) | dpci.rs:83-101; edge.rs:110 |
| | disconnect | W Disconnect | dpci.rs:103-109 |
| | config | W SetLabel | lifecycle.rs:49 |
| dpdcei (39), dpdmai (40) | create **[2+]** | W Create, W SetLabel, [MC dprc_assign] | families/dpdcei.rs:12, dpdmai.rs:12 |
| | destroy | W Destroy | command.rs:438 |
| | config | W SetLabel | lifecycle.rs:49 |
| dprtc (41) | create **[2+]** | W Create(Dprtc), W SetLabel, [MC dprc_assign] | families/dprtc.rs:12 |
| | destroy | W Destroy | command.rs:438 |
| | config | W SetLabel | lifecycle.rs:49 |
| | unbind | K unbind_current | command.rs:458 |
| dpdbg (42) | create **[2+]** | W Create(Dpdbg), W SetLabel, [MC dprc_assign] | families/dpdbg.rs:12 |
| | destroy | W Destroy | command.rs:438 |
| | config | W SetLabel | lifecycle.rs:49 |

Family+verb pairs marked [2+]: 18 (dprc config, bind; dpni create, connect, config; dpbp, dpio, dpcon, dpmcp create; dpseci create; dpsw connect; dpdmux connect; dpci create, connect; dpdcei, dpdmai, dprtc, dpdbg create).

## 4. Mutating McControl calls in dpaa2-tools/src outside engine.rs (test modules excluded)

| file:line | function | method |
|---|---|---|
| P:294 | passes (demux prune closure) | destroy_dpdmux |
| P:302 | passes (switch prune closure) | destroy_dpsw |
| M/command.rs:341 | plug | dprc_assign |
| M/families/dpdmux.rs:22 / :25 / :42 | Demuxes create / destroy / connect | create_dpdmux_in / destroy_dpdmux / connect_demux_port |
| M/families/dpni.rs:88 / :106 / :125 / :126 / :174 / :183 | NetworkInterfaces create / destroy / connect / disconnect / config / config | create_dpni / destroy / dprc_connect / dprc_disconnect / set_label / set_mac |
| M/families/dprc.rs:117 / :139 / :166 / :187 / :213 / :223 | Containers create / destroy / assign / unassign / config / config | dprc_create / dprc_destroy / dprc_assign / dprc_unassign / dprc_set_label / dprc_set_locked |
| M/families/dpseci.rs:21 | CryptoInterfaces destroy | destroy_dpseci |
| M/families/dpsw.rs:31 / :34 / :119 | Switches create / destroy / connect | create_dpsw_in / destroy_dpsw / connect_switch_port |
| M/families/pool.rs:18 / :21 / :24 / :27 | the four pool destroys | pool_destroy |

Total: 26 call sites (2 in pipeline.rs, 24 in mutation/).
Also in dpaa2-tools/src: WireControl `actuate` at M/command.rs:391 (create_on_the_wire) and :419 (act_on_the_wire).
Outside dpaa2-tools but reached from P:219: dpaa2-api/src/plan/rollback_exec.rs:174-180 (destroy, dprc_destroy, pool_destroy, destroy_dpseci, destroy_dpsw, destroy_dpdmux, dprc_disconnect) and kernel calls :156-185.

## 5. holding / holding_one (M/command.rs)

- `pub fn holding(mc, object) -> Option<(Option<DprcId>, ObservedPoolObject)>` (command.rs:128-133): `holding_one(mc, row.object == object)`.
- `fn holding_one(mc, wanted)` (command.rs:138-159): observe_objects(None); if no match, observe_containers, then observe_objects(Some(child)) per child until a match. No mutation.

| call site | callee | context |
|---|---|---|
| M/command.rs:132 | holding_one | holding |
| M/command.rs:192 | holding_one | plug_admitted (predicate also calls kernel.driver_of) |
| M/command.rs:375 | holding_one | create_on_the_wire, singleton check |
| M/command.rs:215 | holding | held_for |
| dpaa2-cli/src/object/verbs.rs:543 | holding | `held` wrapper |

Test sites of holding: command.rs:894; lifecycle.rs:356, 513; families/dpmac.rs:52; dprc.rs:426; dpni.rs:412, 465; dpseci.rs:179; dpsw.rs:302, 321, 334, 364, 389; dpdmux.rs:240, 262, 277, 290, 315, 350. Re-export: M/mod.rs:16. (`holding` at dpaa2-mc/src/populate.rs:572 and command.rs:643 are unrelated test helpers.)

Indirect callers, `held_for` (command.rs:210): command.rs:231, 253, 272, 337; interface.rs:146; dpni.rs:208; dprc.rs:160; dpsw.rs:33; dpdmux.rs:24; dpseci.rs:20.
CLI `held` callers: object/pool.rs:45; object/read_back.rs:298; object/families/{dpci:184, dpdbg:87, dpdcei:151, dpdmai:162, dpdmux:233, dpni:324, dprtc:127, dpseci:185, dpsw:264}.

## 6. Passes of pipeline::converge (P:182-343)

| # | step | engine function(s) | line |
|---|---|---|---|
| gate | (before steps) | crate::ensure_gate -> engine::reify_guard, engine::plan_admission (lib.rs:96-108) | P:195 |
| 1 | PoolGrow | converge_pools(Grow) | 246 |
| 2 | Ports | ensure (-> observe, apply) | 251 |
| 3 | Containers | converge_containers | 257 |
| 4 | Population | converge_population | 263 |
| 5 | Links | converge_links | 268 |
| 6 | Switches | converge_switches | 274 |
| 7 | Demuxes | converge_demuxes | 280 |
| 8 | ContainerPrune | prune_containers | 286 |
| 9 | DemuxPrune | prune_family(Dpdmux, destroy_dpdmux) | 293 |
| 10 | SwitchPrune | prune_family(Dpsw, destroy_dpsw) | 301 |
| 11 | RootDpniPrune | prune_root_dpnis | 310 |
| 12 | PoolShrink | converge_pools(Shrink) | 316 |
| 13 | PoolRead | plan_pools | 323 |
| 14 | PopulationRead | plan_population | 326 |
| 15 | Observe (skipped when Ports hit the deadline) | observe | 331 |
| on error | failure policy | dpaa2_api apply_failure_policy (no engine function) | 219 |

## 7. dpaa2-cli/src calls into dpaa2_tools::engine

| file:line | function called |
|---|---|
| intent/status.rs:114 | observe |
| intent/status.rs:116 | link_obligations |
| intent/plan/mod.rs:189 | observe |
| intent/plan/mod.rs:198 | plan_admission |
| intent/plan/mod.rs:199 | plan_containers |
| intent/plan/mod.rs:200 | plan_prune_report |
| intent/plan/mod.rs:201 | plan_population |
| intent/plan/mod.rs:202 | plan_links |
| intent/plan/mod.rs:203 | plan_demuxes |
| mc/wait_ready.rs:55 | wait_ready |
| object/families/dpmac.rs:204 | observe |
| systemd/service/apply.rs:105 | observe |

12 call sites, 9 distinct functions, all read-only. Other cli/src `engine::` uses are types only (ConvergeConfig, outcome enums, DemuxVerdict/Work, LinkDryRun, SwitchVerdict/Work, Admission at intent/plan/budgets.rs:90). Mutation from cli runs through pipeline::converge and the mutation verbs.

`created_standing`: defined dpaa2-cli/src/object/read_back.rs:182 (method on `Reads<Read>`). One caller: read_back.rs:147 (`Mutating::visit`, product). On `Verdict::FailedChanged` whose after-reading is an object list and whose failed act names `ActObject::Existing`, it re-reads that object (`Reading::Object`) and replaces the after-reading; the list stays if that read fails.

## 8. dpaa2-verify/src

Engine functions: none in src (`dpaa2-tools` is a dev-dependency only; tests/ use plan_admission, plan_containers, converge_*, prune_containers).

McControl:
| file:line | use |
|---|---|
| main.rs:1007-1013 | read_census(&dyn McControl): observe, observe_containers (closures at :895, :900-901) |
| main.rs:1019-1032 | dead_read: observe_dpsw |
| main.rs:1037-1069 | lock_step: **mutates**: dprc_create :1050, dprc_set_label :1058, dprc_set_locked :1065-1066, dprc_destroy :1067; reads observe_container :1061 (closure at :905) |
| main.rs:1264-1266 | trait ObserveMc: McControl + WireRead; read calls main.rs:1110-1210 (read_inventory, observe, dprc_get_connection, observe_pool, dpni_get_link_state, observe_dpsw/dpdmux/dpseci) |

WireControl / drive_wire (product code; test modules start at main.rs:1879, livediff 1592, teardown 504, adapter 1674, driver 1249, safety 306, generate 1641):
| file:line | use |
|---|---|
| main.rs:11 | import Recording, WireControl |
| main.rs:806 | fn drive_wire<W: WireControl + CaptureSource> (passes the wire to drive_trace_with, optionally wrapped in Recording) |
| main.rs:687, 699 | drive_wire calls (DispatchMc / RestoolMc) |
| main.rs:2453, 2559 | test: TapWire impl; drive_wire call |
| board/driver.rs:389, 415, 462, 525 | &dyn WireControl parameters; actuate at :648 |
| board/livediff.rs:703-705 | trait LegWire: WireControl; Primitive::Create :910, :1301; actuate :928, :946, :1308, :1325 |
| board/teardown.rs:291-292, 300-489 | destroy(), rebuild_steps(), teardown steps; actuate :292, :302, :318, :399 |
| board/adapter.rs:1023-1132 | Actuation::Wire(Primitive) construction (no actuate in product code) |
| board/safety.rs:218-259 | check_primitive(&Primitive) |
| test-only | driver.rs:1631, 1686; livediff.rs:1652; adapter.rs:1877; generate.rs:3232-3375 |

## 9. Typestates in dpaa2-api/src/families

Only dprc.rs has a typestate: `Container<S: Phase>` (dprc.rs:655-661). Phases: Declared, Created, Populated, Locked, Emptied, Destroyed (528-553), Plugged{bind: VfioBind} (559). Marker traits Active, UnpluggedFace, LiveFace, UnlockedHolder (497-584).

| impl (line) | methods |
|---|---|
| Declared (707) | declare, create -> Created |
| UnpluggedFace (739) | create_resident, assign_in (-> ResidentStep/Populated), spawn_grandchild, lock -> Locked |
| LiveFace (800) | connect_endpoints, empty -> Emptied, destroy -> Destroyed |
| UnlockedHolder (859) | plug_resident, unplug_resident, move_out |
| Populated (911, 992) | plug -> Plugged, connect_wire |
| Plugged (939, 1025) | vfio, bind_vfio, unbind_vfio, connect_wire, disconnect_wire, create_resident_deferred, destroy_resident_stale |
| Emptied (1130) | destroy -> Destroyed |
| Locked (1140) | create_resident, assign_in, spawn_grandchild, connect_endpoints, plug_resident, unplug_resident, move_out, destroy (all refuse), unlock -> Created/Populated |
| Active (1198) | set_label, bus_remove_event |

Non-test callers in crates/*/src: **none**. Only users: dpaa2-api/src/plan/dprc.rs:1300-1309 (inside cfg(test) from :957), dpaa2-api/tests/consumer_containers.rs:229, 239, dpaa2-verify/tests/dprc_replay.rs, dpaa2-verify/tests/link_replay.rs:125-213, 656, and compile_fail doctests in dprc.rs (920, 1008, 1037, 1080, 1109).

| family file | typestate | note |
|---|---|---|
| dpci, dpdcei, dpdmai | none | config/attribute value types |
| dpdmux | none | sum types (Steering, with compile_fail at :138) |
| dpio | none (`DpioSeat` struct with a `probed` flag) | create / mark_probed (:252); non-test src caller: dpaa2-verify/src/intent/dpio_itf.rs:106 (replay oracle) |
| dpmac | none | observation enums |
| dpni | none (`Dpni` value, immutable cfg) | create, set_primary_mac (:653); callers only tests (dpni.rs:1282-1288, VT dpni_replay.rs:178, 208) |
| dprtc | none | DprtcAttributes only |
| dpseci | none | DpseciCfg with compile_fail |
| dpsw | none (`SwitchData` with a runtime `SwitchPhase` enum, :715, :746) | no transition methods |
| pool_lifecycle | none | PoolCensus builders, disposition functions; compile_fail at :61 |

## 10. Totals

| table | count |
|---|---|
| 1 engine.rs functions | 66 (24 pub, 42 private); 21 mutating |
| 1a dpaa2-mc helpers | 6 |
| 2 engine mutation rows | see the table; rows with no single matching verb: pool reclaim unplug+destroy, create_dpni_in, vfio rebind (NONE); McControl::connect has no verb using it |
| 3 verb table | 16 family rows, 15 with verbs; 60 family+verb pairs |
| 3 pairs with 2+ commands | 18 |
| 4 direct mutating McControl sites outside engine.rs | 26 |
| 5 holding/holding_one product call sites | 5 (3 holding_one, 2 holding) |
| 6 passes | 15 steps plus the gate |
| 7 cli engine call sites | 12 (9 functions) |
| 8 verify src | 0 engine calls; 5 mutating McControl call sites, all in lock_step (create, set_label, set_locked x2, destroy); 2 product drive_wire calls plus 1 test call |
| 9 family files | 12 files, 1 with a typestate, 0 non-test callers of its transitions |

## Coverage

Read in full: engine.rs non-test part (1-3126), pipeline.rs, mutation/{command, lifecycle, table, verbs, interface, edge, mod, check, verdict}.rs (check and verdict issue no port calls), families/{dpni, dprc, dpci, dpseci, dpmac, dprtc, dpdcei, dpdmai, dpdbg, dpdmux, mod}.rs, the non-test parts of dpsw.rs and pool.rs.
Not read: engine.rs test module (3127-6908; grep only for callers); test modules of families/dpsw.rs and pool.rs; dpaa2-mc only the functions cited; dpaa2-verify/src by grep plus cited excerpts; dpaa2-api families other than dprc by grep/excerpts; the real backends other than restool (portal) not read.
No cargo or git commands run; no repo file edited.
