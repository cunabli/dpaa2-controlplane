# Survey: adapter methods that are not "one MC command" (crates/dpaa2-mc/src)

Base path for all file references: `crates/dpaa2-mc/`.

Counting rules:
- A command is one restool invocation or one portal command frame. Object token open/close around a frame is not counted; it is noted.
- `dprc sync` is a restool invocation and is counted (marked `sync`).
- Restool busy retry (`src/restool.rs:1655`) and portal busy retry (`src/portal_backend.rs:396`) resend the same refused command and are not counted.
- Fleet order is source order. "x N" means once per row of an earlier answer.

## Read status

Read in full: `src/dispatch.rs`, `src/wire.rs`, `src/pool.rs`, `src/populate.rs`, `src/kernel.rs`, `src/portal.rs`, `src/probe.rs`, `src/lib.rs`, `tests/shim.rs`, `tests/not_carried_surface.rs`.

Partly read:
- `src/restool.rs`: read 280-839, 1480-3453, 3750-4549. Not read: 1-279, 840-1479 (free helpers, parsers, argv builders; grep shows no `self.run` there), 3453-3750, 4550-5185 (tests; grep of assertions only).
- `src/portal_backend.rs`: production code 1-2511 read in full. Tests: read 2900-3350 and 3420-4156, rest by grep.
- `tests/portal.rs`, `tests/contract/mod.rs`, `src/error_surface.rs` (test-only module): excerpts and grep only.

Not read: `src/parse.rs`, `src/portal_judgment.rs`, `src/equivalence.rs`, `src/retry.rs`, `src/runner.rs` (grep of fn lines only).

## Table 1. Methods that issue two or more MC commands

### 1a. RestoolMc (`src/restool.rs`)

| file:line | function | trait | ordered commands | family |
|---|---|---|---|---|
| src/restool.rs:521 | read_dpseci_over_portal (free fn, portal frames) | none | [open] GET_ATTR, GET_API_VERSION (token-less) [close] | dpseci |
| src/restool.rs:1547 | create_and_plug | inherent | create; dprc assign --plugged=1; dprc set-label | pool families, dpseci |
| src/restool.rs:1574 | pool_create | inherent | via create_and_plug: create; assign plugged; set-label | pool families, dpseci |
| src/restool.rs:1725 | observe_child | inherent | dprc info; dprc show | dprc |
| src/restool.rs:1805 | read_dpseci_attributes (pub) | inherent | same as :521 (GET_ATTR, GET_API_VERSION) | dpseci |
| src/restool.rs:1917 | observe | McControl | dprc show; dpni info x dpni; dpmac info x dpmac | census |
| src/restool.rs:1962 | observe_containers | McControl | dprc show; (dprc info, dprc show) x child | dprc |
| src/restool.rs:1978 | observe_container | McControl | dprc show; dprc info; dprc show (only the first if the child is absent) | dprc |
| src/restool.rs:1991 | read_inventory | McControl | dprc show; dpmac info x dpmac; dprc show mc.global --resources | census |
| src/restool.rs:2110 | observe_dpseci | McControl | restool dpseci info; portal GET_ATTR; GET_API_VERSION (one open/close) | dpseci |
| src/restool.rs:2130 | create_dpni | McControl | dpni create; set-label (no plug) | dpni |
| src/restool.rs:2147 | create_dpni_in | McControl | dpni create; set-label; assign plugged | dpni |
| src/restool.rs:2167 | connect | McControl | assign plugged; dprc connect; dprc sync | dpni |
| src/restool.rs:2176 | dprc_connect | McControl | dprc connect; sync | dpni/dprc |
| src/restool.rs:2193 | set_mac | McControl | dpni update; sync | dpni |
| src/restool.rs:2202 | set_label | McControl | set-label; sync | dpni |
| src/restool.rs:2225 | destroy | McControl | dpni destroy; sync | dpni |
| src/restool.rs:2293 | dpbp_create | McControl | create; assign plugged; set-label | dpbp |
| src/restool.rs:2305 | dpmcp_create | McControl | create; assign plugged; set-label | dpmcp |
| src/restool.rs:2318 | dpcon_create | McControl | create; assign plugged; set-label | dpcon |
| src/restool.rs:2333 | dpio_create | McControl | create; assign plugged; set-label | dpio |
| src/restool.rs:2344 | pool_destroy | McControl | destroy; sync | dpbp/dpcon/dpio/dpmcp |
| src/restool.rs:2357 | create_dpseci_in | McControl | create; assign plugged; set-label | dpseci |
| src/restool.rs:2370 | destroy_dpseci | McControl | destroy; sync; dprc show | dpseci |
| src/restool.rs:2400 | create_dpsw_in | McControl | create; set-label | dpsw |
| src/restool.rs:2422 | destroy_dpsw | McControl | destroy; sync; dprc show | dpsw |
| src/restool.rs:2440 | create_dpdmux_in | McControl | create; set-label | dpdmux |
| src/restool.rs:2462 | destroy_dpdmux | McControl | destroy; sync; dprc show | dpdmux |
| src/restool.rs:2489 | connect_switch_port | McControl | dprc connect; sync | dpsw |
| src/restool.rs:2507 | connect_demux_port | McControl | dprc connect; sync | dpdmux |

Rows: 30. Of these, McControl: 25; inherent or free: 5.

### 1b. PortalMc (`src/portal_backend.rs`, `src/portal.rs`)

| file:line | function | trait | ordered commands | family |
|---|---|---|---|---|
| src/portal_backend.rs:1444 | read_dprc_facts (under WireRead::read :1733) | inherent | tree walk; GET_CONNECTION x interface | dprc |
| src/portal_backend.rs:1491 | read_dpdmux_ports (under WireRead::read) | inherent | per interface GetMaxFrameLength, IfGetCounter x 12 (one open/close) | dpdmux |
| src/portal_backend.rs:1633 | rows | inherent | GET_OBJ_COUNT; GET_OBJ x N (one open/close) | dprc |
| src/portal_backend.rs:1640 | child | inherent | session GetAttributes; rows | dprc |
| src/portal_backend.rs:1669 | mc_pools | inherent | GET_POOL_COUNT; (GET_POOL, GET_RES_COUNT) x pool | dprc |
| src/portal_backend.rs:1792 | WireRead::read, DprtcAttributes arm | WireRead | GET_ATTR; get_api_version (one session) | dprtc |
| src/portal_backend.rs:1351 | wire_destroy | inherent | tree walk (count/get_obj per container); destroy | all |
| src/portal_backend.rs:992 | wire_step, via actuate :1825, arms Destroy, SetMac, Assign (:1247), Unassign (:1264), SetLocked (:1314) | WireControl | Destroy: walk, destroy. SetMac: GET_ATTR, SET_PRIM_MAC. Assign/Unassign: rows (move guard), verb. SetLocked: walk, SetLocked | by step |
| src/portal_backend.rs:1856 | observe (portal.rs:117, :142, :198) | McControl | per container: GET_OBJ_COUNT, GET_OBJ x N; per dpmac (own session) GET_ATTR, GET_MAC_ADDR, then GET_CONNECTION on the dprc token; per dpni (own session) GET_ATTR, GET_PRIMARY_MAC; recurses the tree | census |
| src/portal_backend.rs:1920 | read_inventory | McControl | census as above; mc_pools | census |
| src/portal_backend.rs:1970 | observe_dpmac (portal.rs:306) | McControl | GET_ATTR; GET_MAC_ADDR; GET_COUNTER x 28 (one open/close) | dpmac |
| src/portal_backend.rs:2006 | observe_dpseci | McControl | GET_ATTR; GET_TX_QUEUE x num_tx_queues; get_api_version (one open/close) | dpseci |
| src/portal_backend.rs:2055 | connect | McControl | Assign(plugged); Connect (one dprc session). Two actuations | dpni |
| src/portal_backend.rs:2124 | set_mac | McControl | GET_ATTR (guard); SET_PRIM_MAC (one open/close) | dpni |
| src/portal_backend.rs:2140 | set_label | McControl | parent walk; SetObjLabel | dpni |
| src/portal_backend.rs:2155 | destroy | McControl | (sysfs guard); parent walk; DestroyDpni | dpni |
| src/portal_backend.rs:2171 | observe_containers | McControl | rows(root); child x child dprc | dprc |
| src/portal_backend.rs:2182 | observe_container | McControl | rows(root); child | dprc |
| src/portal_backend.rs:2209 | dprc_destroy | McControl | wire_destroy: walk; DestroyContainer | dprc |
| src/portal_backend.rs:2216 | dprc_assign | McControl | (child, None): rows (guard), Assign. (None, plugged): one Assign only | any |
| src/portal_backend.rs:2244 | dprc_unassign | McControl | rows(child) (guard); Unassign | any |
| src/portal_backend.rs:2253 | dprc_set_label | McControl | parent walk; SetObjLabel | dprc |
| src/portal_backend.rs:2260 | dprc_set_locked | McControl | parent walk; SetLocked | dprc |
| src/portal_backend.rs:2305 | pool_destroy | McControl | wire_destroy: walk; destroy | pool families |
| src/portal_backend.rs:2324 | destroy_dpseci | McControl | walk; destroy; observe_dpseci absence re-read | dpseci |
| src/portal_backend.rs:2404 | destroy_dpsw | McControl | walk; destroy; observe_dpsw re-read | dpsw |
| src/portal_backend.rs:2430 | destroy_dpdmux | McControl | walk; destroy; read_dpdmux_attributes re-read | dpdmux |
| src/portal_backend.rs:2475 | observe_pool | McControl | observe_objects | pool families |
| src/portal_backend.rs:2488 | observe_objects | McControl | rows: GET_OBJ_COUNT; GET_OBJ x N | any |

Rows: 29. The multiplicity here is of two kinds: read fan-out (walks, enumerations, guards, re-reads) and two mutating commands (only `connect`).

Single-command on the portal (not in the table): actuate arms Create, Connect, Disconnect, CreateContainer, SetPlugged, SetLabel; fire_probe :757; assert_firmware; observe_dpsw :2343; dprc_create :2191; dprc_get_connection :2093; dpni_get_link_state :2108; dprc_connect :2084; connect_switch_port :2453; connect_demux_port :2463. probe_root_device is an open only (0 commands). The intent-level create_* verbs and observe_dpdmux return NotCarried (:2042-2054, :2269-2301, :2313, :2392, :2419, :2445). The Rescan step is a sysfs write (0 commands).

### 1c. DispatchMc (`src/dispatch.rs`)

| file:line | function | trait | ordered commands | family |
|---|---|---|---|---|
| src/dispatch.rs:161 | composed_create | inherent | create leg (:178); each After leg as a dprc primitive (:184-197) | by caller |
| src/dispatch.rs:298 | create_dpni | McControl | create; label | dpni |
| src/dispatch.rs:307 | create_dpni_in | McControl | create; label; plug | dpni |
| src/dispatch.rs:399 | dpbp_create | McControl | create; plug; label | dpbp |
| src/dispatch.rs:416 | dpmcp_create | McControl | create; plug; label | dpmcp |
| src/dispatch.rs:433 | dpcon_create | McControl | create; plug; label | dpcon |
| src/dispatch.rs:450 | dpio_create (hand-rolled) | McControl | create (:473); SetLabel (:479); SetPlugged (:492) | dpio |
| src/dispatch.rs:500 | create_dpseci_in | McControl | create; plug; label | dpseci |
| src/dispatch.rs:523 | observe_dpsw | McControl | observe_dpsw (:527); read DprcFacts (:532) | dpsw |
| src/dispatch.rs:548 | create_dpsw_in | McControl | create; label | dpsw |
| src/dispatch.rs:571 | create_dpdmux_in | McControl | create; label | dpdmux |
| src/dispatch.rs:593 | observe_dpdmux | McControl | read DpdmuxAttributes (:599); DprcFacts (:608); DpdmuxPorts (:617) | dpdmux |

Rows: 12. The create_* methods fall back to restool's composite when neither the target family nor dprc is on the portal. All other DispatchMc methods delegate one-to-one (and inherit the multiplicity of the chosen backend).

### 1d. wire.rs, kernel.rs, probe.rs

| file | result |
|---|---|
| src/wire.rs | No multi-command rows. actuate :363 uses take :155 for exactly one restool spawn per primitive (test :533-539). WireRead::read :284 spawns one `info` per probe. |
| src/kernel.rs | SysfsKernel issues no MC command. Multi-write sysfs methods, for reference: dprc_kernel_bind :175, vfio_unbind :190, set_vfio_override :248. |
| src/probe.rs:43 | observe_bind_probe (free fn over the seams, not an adapter method): observe_pool x 4 families (:52-54). Caller: crates/dpaa2-tools/src/orchestration/mutation/families/dpni.rs:212. |

**Table 1 total: 71 adapter rows (30 restool + 29 portal + 12 dispatch), plus 1 note row (observe_bind_probe).** The Portal WireControl row groups five step arms.

## Table 2. `composed_create` call sites (`src/dispatch.rs`, definition :161)

| file:line | enclosing method | family | leg list |
|---|---|---|---|
| src/dispatch.rs:303 | create_dpni | dpni | [Label] |
| src/dispatch.rs:317 | create_dpni_in | dpni | [Label, Plug] |
| src/dispatch.rs:408 | dpbp_create | dpbp | [Plug, Label] |
| src/dispatch.rs:425 | dpmcp_create | dpmcp | [Plug, Label] |
| src/dispatch.rs:444 | dpcon_create | dpcon | [Plug, Label] |
| src/dispatch.rs:512 | create_dpseci_in | dpseci | [Plug, Label] |
| src/dispatch.rs:559 | create_dpsw_in | dpsw | [Label] |
| src/dispatch.rs:582 | create_dpdmux_in | dpdmux | [Label] |

**Total: 8.** dpio_create (:450-494) does not use composed_create; it issues create, Label, Plug by hand.

## Table 3. Label and similar helper calls made inside other methods of restool.rs

### 3a. `stamp_label` (definition src/restool.rs:1589)

| file:line | enclosing method |
|---|---|
| src/restool.rs:1558 | create_and_plug |
| src/restool.rs:2141 | create_dpni |
| src/restool.rs:2162 | create_dpni_in |
| src/restool.rs:2207 | set_label |
| src/restool.rs:2412 | create_dpsw_in |
| src/restool.rs:2452 | create_dpdmux_in |

### 3b. Similar helpers

| helper (definition) | call sites |
|---|---|
| assign_plugged (src/restool.rs:1598) | :1557 (create_and_plug), :2163 (create_dpni_in), :2171 (connect) |
| sync (src/restool.rs:1609) | :2173, :2178, :2199, :2208, :2227, :2352, :2372, :2424, :2464, :2501, :2519 |

`dprc_set_label` (:2278) builds the set-label argv itself, without stamp_label. Outside restool.rs, wire_set_label (src/portal_backend.rs:1326) is called at :1285 (wire_step), :2143 (set_label), :2256 (dprc_set_label).

**Total: stamp_label 6; assign_plugged 3; sync 11.**

## Table 4. Composite create helpers

| helper | definition | callers |
|---|---|---|
| create_and_plug | src/restool.rs:1547 | src/restool.rs:1581 (pool_create) only |
| pool_create | src/restool.rs:1574 | src/restool.rs:2302 (dpbp), :2315 (dpmcp), :2330 (dpcon), :2341 (dpio), :2365 (dpseci) |
| composed_create | src/dispatch.rs:161 | the 8 sites in table 2 |
| create_dpio_seat | src/pool.rs:231 | no non-test caller in crates/*/src (test src/pool.rs:733; re-exported src/lib.rs:46) |
| create_labelled | does not exist | none |

`create_shaped` (src/portal_backend.rs:189; callers :1034, :1046, :1058, :1070) sends a single frame and is not a composite.

**Total: 4 existing composite helpers (create_labelled is absent).**

## Table 5. pool.rs and populate.rs public functions

| file:line | function | what it does; commands/acts | callers (crates/*/src) |
|---|---|---|---|
| src/pool.rs:56 | dpcon_default_priorities | pure; none | crates/dpaa2-cli/src/object/families/dpcon.rs:114; crates/dpaa2-tools/src/orchestration/mutation/families/pool.rs:95; src/pool.rs:254 |
| src/pool.rs:69 | default_dpio_cfg | pure; none | src/dispatch.rs:460; src/populate.rs:454; crates/dpaa2-cli/src/object/families/dpio.rs:137,140; crates/dpaa2-tools/src/orchestration/mutation/families/pool.rs:78; crates/dpaa2-tools/src/engine.rs:2020; tests in src/dispatch.rs:1161,1720,1732 and src/populate.rs:735 |
| src/pool.rs:136 | dispatch_pool_deltas | applies pool deltas: create acts via create_one (:151, private at :244, one create act each); observe_pool (:159); reclaim per victim (:171, :199); final observe_pool (:205). reclaim (:303, private) = dprc_assign plugged=false if plugged (:310), then pool_destroy (:317): unplug then destroy | src/populate.rs:429; crates/dpaa2-tools/src/engine.rs:1983 |
| src/pool.rs:231 | create_dpio_seat | dpmcp_create (:237), then dpio_create (:238) | none outside tests (src/pool.rs:733) |
| src/populate.rs:91 | ChildPopulation::converged | pure; none | (pure predicate; callers not listed) |
| src/populate.rs:121 | observe_link_census | per link container rows_of(scope), then dprc_get_connection per claimable row (:138) | src/populate.rs:284; crates/dpaa2-tools/src/engine.rs:2420 |
| src/populate.rs:252 | plan_child_population | read-only: observe_pool Dpni (:263); link census (:284); dprc_get_connection (:304); observe_pool per TRIO family (:320); observe_pool Dpio (:336); kernel bound_driver (:339); judge_dpseci (:342; observe_pool Dpseci + observe_dpseci per labelled row) | crates/dpaa2-tools/src/engine.rs:2155, :2309 |
| src/populate.rs:380 | dispatch_child_population | create_dpni_in (:392) and dprc_connect (:397) per dpni; create_dpseci_in (:413); destroy_dpseci (:419); dispatch_pool_deltas per TRIO family (:429); observe_pool Dpio (:451); dpio_create loop (:454); observe_pool (:458, :461); judge_dpseci (:472) | crates/dpaa2-tools/src/engine.rs:2269 |
| src/populate.rs:500 | vfio_handoff | kernel vfio_set_override, vfio_bind, bound_driver; no MC command | crates/dpaa2-tools/src/engine.rs:2322; src/kernel.rs:411 (test) |

Private in populate.rs: planned_peer :106, planned_link_peer :159, planned_dpseci_cfgs :181, unobservable_reason :196, judge_dpseci :213.

**Total: 9 public functions (4 in pool.rs, 5 in populate.rs).**

## Table 6. Unit/integration tests that assert command order within a multi-command method

| file:line | test | order asserted |
|---|---|---|
| src/restool.rs:2779 | dprc_connect_renders_ancestor_form_without_the_root_plug | connect first, 2 calls |
| src/restool.rs:2812 | connect_switch_port_renders_the_sub_indexed_endpoint | calls[0] = connect |
| src/restool.rs:2852 | connect_demux_port_renders_the_sub_indexed_endpoint | calls[0] and calls[2] = connect (implies connect, sync, connect, sync) |
| src/restool.rs:3785 | dpbp_create_renders_bare_container_stamps_and_plugs | create, assign, set-label |
| src/restool.rs:3811 | pool_create_in_a_child_plugs_in_that_child_not_the_root | create, assign, set-label |
| src/restool.rs:3838 | create_dpni_in_renders_cfg_container_stamp_then_child_plug | create, set-label, assign (len 3) |
| src/restool.rs:3879 | dpmcp_create_renders_bare_container | calls[0] = create (first position only) |
| src/restool.rs:3897 | dpcon_create_renders_num_priorities | calls[0] = create (first position only) |
| src/restool.rs:3929 | dpio_create_renders_channel_mode_and_priorities | calls[0] = create (first position only) |
| src/restool.rs:3964 | dpio_create_renders_no_channel_mode | calls[0] = create (first position only) |
| src/restool.rs:3986 | pool_destroy_renders_family_destroy_then_sync | destroy, sync |
| src/restool.rs:4296 | create_dpseci_in_renders_create_then_plug_then_stamp | create, assign, set-label |
| src/restool.rs:4457 | create_dpsw_in_renders_create_then_stamp_without_plugging | create, set-label (len 2) |
| src/restool.rs:4567 | create_dpdmux_in_renders_create_then_stamp_without_plugging | create, set-label (len 2) |
| tests/shim.rs:242 | create_renders_create_then_stamp_only | create, set-label |
| tests/shim.rs:376 | set_mac_uses_dpni_update | calls[0] = update (first position only) |
| tests/shim.rs:388 | connect_plugs_then_issues_edge_then_sync | assign, connect, sync |
| tests/shim.rs:411 | destroy_issues_destroy_then_sync | destroy, sync |
| src/wire.rs:1013 | composite_topology_verbs_render_the_primitive_step | dprc_connect: c[0] = connect, c[1] = sync; others c[0] |
| src/wire.rs:1064 | composite_container_and_lifecycle_verbs_render_the_primitive_step | dpbp/dpmcp/dpcon: create, plug, label (:1139-1165); destroy/pool_destroy c[0] |
| src/wire.rs:1174 | composite_dpni_creates_render_the_primitive_steps | [create, label] and [create, label, plug] |
| src/wire.rs:1207 | composite_dpsw_create_renders_the_primitive_steps | [create, label] |
| src/wire.rs:1233 | composite_dpseci_create_renders_the_primitive_steps | [create, plug, label] |
| src/wire.rs:1265 | composite_dpdmux_create_renders_the_primitive_steps | [create, label] |
| src/dispatch.rs:1251 | a_migrated_dpni_creates_on_the_portal_while_dprc_labels_plugs_and_wires_on_restool | carrier/family sequence [create, dprc] and [create, dprc, dprc] |
| src/dispatch.rs:1282 | a_flipped_dpsw_creates_on_the_portal_and_labels_on_restool | create, label |
| src/dispatch.rs:1308 | a_flipped_dpdmux_creates_on_the_portal_and_labels_on_restool | create, label |
| src/dispatch.rs:1324 | a_flipped_dpdmux_observes_its_own_reads_on_the_portal_and_dprc_facts_on_restool | portal, restool dprc, portal |
| src/dispatch.rs:1435 | a_flipped_dpseci_creates_on_the_portal_and_plugs_then_labels_on_restool | create, plug, label (carriers) |
| src/dispatch.rs:1717 | a_flipped_dpio_creates_on_the_portal_and_labels_and_plugs_on_restool | create, label, plug (carriers) |
| src/dispatch.rs:2151 | an_all_portal_composite_drains_every_legs_frames | create, set_plugged, set_label (dpbp) |
| tests/portal.rs:1181 | a_flipped_dpseci_create_plugs_then_labels_on_restool | restool calls: assign plugged, set-label (after portal create) |
| src/portal_backend.rs:3831 | the_portal_carries_the_topology_primitives | within SetMac: GetAttributes (verbs[5]) then SetPrimaryMac (verbs[6]) |
| src/portal.rs:517 | dpmac_observation_decodes_the_captured_fields | open, GET_ATTR, GET_MAC_ADDR, GET_COUNTER..., close |
| src/portal.rs:826 | a_full_census_decodes_the_captured_fields | full census frame order (expected list :897-919) |
| src/pool.rs:473 | surplus_destroy_reclaims_the_ours_dpbp_through_the_probe | unplug before destroy |
| src/pool.rs:714 | create_dpio_seat_orders_dpmcp_before_dpio | dpmcp before dpio |

**Total: 37** (of which 5 assert only the first position: restool.rs:3879, :3897, :3929, :3964 and shim.rs:376).

Related tests that assert a count but no order: src/restool.rs:3085 observe_container_scopes_spawns_to_one_child (3 calls).

Checked and not order-sensitive: tests/contract/mod.rs create/label/plug cases (labels and plugged are separate lists, :160-180 and pool_created), tests/portal.rs:1221, :1336, :1392. The list for portal_backend.rs tests, tests/portal.rs and tests/contract/mod.rs rests partly on grep, not a full read.

## Totals

| table | count |
|---|---|
| 1. multi-command methods | 71 (restool 30, portal 29, dispatch 12) + 1 note row |
| 2. composed_create call sites | 8 |
| 3. stamp_label call sites | 6 (plus assign_plugged 3, sync 11) |
| 4. composite create helpers | 4 existing (create_labelled absent) |
| 5. pool.rs + populate.rs public functions | 9 |
| 6. order-asserting tests | 37 |
