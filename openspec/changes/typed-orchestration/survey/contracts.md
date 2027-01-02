# Contract survey (HEAD 79fc16d4). Facts from code only.

## Scope notes / not read

- Read in full: contract/{mod,config,mc,wire,act,kernel,recording}.rs. contract/fake.rs was NOT read in full (3301 lines; grepped, plus a few excerpts).
- dpaa2-mc read: dispatch.rs lines 1-668 (non-test); restool.rs McControl impl, argv builders and helpers (not the whole file); portal_backend.rs wire_step, McControl, WireRead/WireControl impls; wire.rs 1-368.
- NOT read: portal.rs (portal::observe / observe_dpmac walk bodies), portal_backend read_dprc_facts/read_dpdmux_*/rows/child/mc_pools bodies, pool.rs and populate.rs bodies, engine.rs bodies. Portal per-method command counts marked "reads" are therefore not counted.
- Call-site searches are text scans (comments/strings blanked), `crates/*/src` only unless stated. "test" = inside a `#[cfg(test)]` item. fake.rs is `cfg(any(test, feature="testkit"))`; its non-`#[cfg(test)]` lines are counted as non-test.

## 1. trait McControl (crates/dpaa2-api/src/contract/mc.rs:240) - 41 methods, 0 with a default body

Sequence = restool backend verbs (one restool verb = one command; `(sync)` is `dprc sync`, a bus rescan, NOT counted for SINGLE/COMPOSITE). Production routes by LEDGER_PROJECTION = all 16 families Portal (dispatch.rs:40-57), so the "dispatch/portal" column is what the board runs; where `R` composes on dispatch, restool whole composite runs only when both the family and dprc are forced off the portal.

| # | method | mc.rs | signature | class | restool commands | kind | dispatch/portal difference | restool.rs | dispatch.rs |
|--|--|--|--|--|--|--|--|--|--|
| 1 | `root` | 243 | `() -> DprcId` | other | none (returns stored id) | NONE | stored `self.root` | 1913 | 271 |
| 2 | `observe` | 249 | `() -> ObservedTopology` | read | dprc show root; dpni info xN; dpmac info xM | COMPOSITE | portal census walk (portal::observe, not read) | 1917 | 275 |
| 3 | `read_inventory` | 263 | `() -> Inventory` | read | dprc show root; dpmac info xM; dprc show mc.global --resources | COMPOSITE | portal census + mc_pools reads | 1991 | 279 |
| 4 | `firmware_version` | 269 | `() -> McFirmwareVersion` | read | restool --mc-version | SINGLE | dispatch always portal: zero commands (answered from the open) | 2049 | 284 |
| 5 | `observe_dpmac` | 292 | `(DpmacId) -> DpmacObservation` | read | dpmac info | SINGLE | portal::observe_dpmac (not read) | 2074 | 288 |
| 6 | `observe_dpseci` | 312 | `(container, dpseci) -> DpseciDetail` | read | dpseci info; portal GET_ATTR + GET_API_VERSION | COMPOSITE | portal: GET_ATTR, GetTxQueue xN, get_api_version | 2110 | 292 |
| 7 | `create_dpni` | 328 | `(label, cfg) -> DpniId` | create | dpni create; dprc set-label (no plug) | COMPOSITE | Create{Dpni}; SetLabel (portal McControl itself: NotCarried) | 2130 | 298 |
| 8 | `create_dpni_in` | 346 | `(container, cfg, label) -> DpniId` | create | dpni create --container; set-label; assign plugged=1 | COMPOSITE | Create; SetLabel; SetPlugged | 2147 | 307 |
| 9 | `connect` | 357 | `(dpni, dpmac)` | connect | assign plugged=1; dprc connect; (dprc sync) | COMPOSITE | portal: Assign(plug)+Connect in one session, no rescan | 2167 | 321 |
| 10 | `dprc_connect` | 379 | `(ancestor, dpni, peer)` | connect | dprc connect; (sync) | SINGLE | Connect, no rescan | 2176 | 325 |
| 11 | `dprc_get_connection` | 394 | `(dpni) -> Option<ObjectRef>` | read | dpni info | SINGLE | portal GetConnection | 2181 | 329 |
| 12 | `dpni_get_link_state` | 409 | `(dpni) -> LinkState` | read | dpni info | SINGLE | portal GetLinkState | 2186 | 333 |
| 13 | `set_mac` | 415 | `(dpni, mac)` | config | dpni update --mac-addr; (sync) | SINGLE | portal: GetAttributes guard + SetPrimaryMac (2 commands) | 2193 | 337 |
| 14 | `set_label` | 424 | `(dpni, label)` | config | dprc set-label; (sync) | SINGLE | portal: parent walk reads + SetObjLabel | 2202 | 341 |
| 15 | `dprc_disconnect` | 433 | `(ancestor, dpni)` | connect | dprc disconnect (no sync) | SINGLE | Disconnect | 2219 | 345 |
| 16 | `destroy` | 439 | `(dpni)` | destroy | dpni destroy; (sync) | SINGLE | portal: driver guard, parent walk reads, DestroyDpni; no rescan | 2225 | 349 |
| 17 | `observe_containers` | 462 | `() -> BTreeMap<DprcId, ObservedContainer>` | read | dprc show root; per child: dprc info + dprc show | COMPOSITE | portal rows/child reads | 1962 | 353 |
| 18 | `observe_container` | 477 | `(id) -> Option<ObservedContainer>` | read | dprc show root; if present: dprc info + dprc show | COMPOSITE | portal rows/child reads | 1978 | 357 |
| 19 | `dprc_create` | 489 | `(parent, options, label) -> DprcId` | create | dprc create <parent> [--options] --label | SINGLE | portal CreateContainer(mask, label): one command | 2230 | 361 |
| 20 | `dprc_destroy` | 503 | `(container)` | destroy | dprc destroy | SINGLE | portal wire_destroy (guard, parent walk, DestroyContainer) | 2254 | 370 |
| 21 | `dprc_assign` | 514 | `(container, object, child?, plugged?)` | plug-assign | dprc assign [--child] [--plugged] | SINGLE | portal: move -> Assign; plug -> SetPlugged; both at once -> NotCarried | 2259 | 374 |
| 22 | `dprc_unassign` | 527 | `(parent, child, object)` | plug-assign | dprc unassign | SINGLE | Unassign | 2273 | 385 |
| 23 | `dprc_set_label` | 536 | `(container, label)` | config | dprc set-label | SINGLE | portal: parent walk + SetObjLabel | 2278 | 390 |
| 24 | `dprc_set_locked` | 544 | `(child, locked)` | config | dprc set-locked | SINGLE | portal: parent walk + SetLocked | 2288 | 394 |
| 25 | `dpbp_create` | 559 | `(container?, label) -> ObjectRef` | create | dpbp create; assign plugged=1; set-label | COMPOSITE | Create; SetPlugged; SetLabel | 2293 | 399 |
| 26 | `dpmcp_create` | 573 | `(container?, label) -> ObjectRef` | create | dpmcp create; assign plugged=1; set-label | COMPOSITE | Create; SetPlugged; SetLabel | 2305 | 416 |
| 27 | `dpcon_create` | 591 | `(container?, priorities, label) -> ObjectRef` | create | dpcon create --num-priorities; assign plugged=1; set-label | COMPOSITE | Create; SetPlugged; SetLabel | 2318 | 433 |
| 28 | `dpio_create` | 611 | `(container?, cfg, label) -> ObjectRef` | create | dpio create; assign plugged=1; set-label | COMPOSITE | Create{shape: None}; SetLabel; SetPlugged (label BEFORE plug); non-default cfg -> NotCarried | 2333 | 450 |
| 29 | `pool_destroy` | 631 | `(&ObjectRef)` | destroy | <family> destroy; (sync) | SINGLE | portal: pool families only, guard + walk + destroy, no rescan | 2344 | 496 |
| 30 | `create_dpseci_in` | 645 | `(container?, cfg, label) -> ObjectRef` | create | dpseci create; assign plugged=1; set-label | COMPOSITE | Create; SetPlugged; SetLabel | 2357 | 500 |
| 31 | `destroy_dpseci` | 662 | `(container?, &ObjectRef)` | destroy | dpseci destroy; (sync); dprc show (survival check) | COMPOSITE | portal: destroy then re-open/GET_ATTR expecting refusal | 2370 | 515 |
| 32 | `observe_dpsw` | 680 | `(container, dpsw) -> DpswDetail` | read | dpsw info | SINGLE | COMPOSITE on dispatch: portal GET_ATTR + Probe::DprcFacts | 2390 | 523 |
| 33 | `create_dpsw_in` | 692 | `(container?, cfg, label) -> ObjectRef` | create | dpsw create; set-label (no plug) | COMPOSITE | Create; SetLabel | 2400 | 548 |
| 34 | `destroy_dpsw` | 708 | `(container?, &ObjectRef)` | destroy | dpsw destroy; (sync); dprc show (survival check) | COMPOSITE | portal: destroy then attribute re-read | 2422 | 567 |
| 35 | `create_dpdmux_in` | 721 | `(container?, cfg, label) -> ObjectRef` | create | dpdmux create; set-label (no plug) | COMPOSITE | Create; SetLabel | 2440 | 571 |
| 36 | `destroy_dpdmux` | 736 | `(container?, &ObjectRef)` | destroy | dpdmux destroy; (sync); dprc show (survival check) | COMPOSITE | portal: destroy then attribute re-read | 2462 | 585 |
| 37 | `observe_dpdmux` | 752 | `(container, dpdmux) -> DpdmuxDetail` | read | dpdmux info | SINGLE | COMPOSITE on dispatch: Probe DpdmuxAttributes, DprcFacts, DpdmuxPorts (portal McControl: NotCarried) | 2481 | 593 |
| 38 | `connect_switch_port` | 768 | `(ancestor, dpsw, ifx, peer)` | connect | dprc connect; (sync) | SINGLE | Connect, no rescan | 2489 | 634 |
| 39 | `connect_demux_port` | 788 | `(ancestor, dpdmux, ifx, peer)` | connect | dprc connect; (sync) | SINGLE | Connect, no rescan | 2507 | 645 |
| 40 | `observe_pool` | 804 | `(container?, family) -> Vec<ObservedPoolObject>` | read | dprc show (filtered) | SINGLE | portal rows read | 2522 | 656 |
| 41 | `observe_objects` | 816 | `(container?) -> Vec<ObservedPoolObject>` | read | dprc show | SINGLE | portal rows read | 2539 | 664 |

Totals by class: other 1, read 13, create 10, connect 5, config 4, destroy 6, plug-assign 2, bind 0. Total 41.
By kind (restool, sync excluded): NONE 1, COMPOSITE 18, SINGLE 22.
COMPOSITE split: 5 reads, 13 mutators. If `(sync)` were counted, these SINGLE mutators would become COMPOSITE: dprc_connect, set_mac, set_label, destroy, pool_destroy, connect_switch_port, connect_demux_port (7).


## 2a. `Primitive` (crates/dpaa2-api/src/contract/wire.rs:126), taken by `WireControl::actuate` (crates/dpaa2-api/src/contract/wire.rs:288)

| variant | file:line | fields | restool command (crates/dpaa2-mc/src/wire.rs) | portal (crates/dpaa2-mc/src/portal_backend.rs) |
|--|--|--|--|--|
| `CreateContainer` | crates/dpaa2-api/src/contract/wire.rs:128 | parent: DprcId, flags: Option<RestoolCreateFlags> | `dprc create <parent>` + flags (:166) | dprc create_container, default mask, no label; Some(flags) is NotCarried (:1304, :1020) |
| `Create` | crates/dpaa2-api/src/contract/wire.rs:135 | family, container: DprcId, flags: Option<RestoolCreateFlags>, shape: Option<CreateShape> | `<family> create` (:181-225) | per-family create on the dprc token (:995-1224) |
| `SetMac` | crates/dpaa2-api/src/contract/wire.rs:146 | dpni: DpniId, mac: MacAddr | `dpni update --mac-addr` (:226) | dpni get_attributes guard + set_primary_mac (:1226, :2124) |
| `Assign` | crates/dpaa2-api/src/contract/wire.rs:153 | parent: DprcId, object: ObjectRef, child: DprcId | `dprc assign --child` (:227) | move guard + dprc assign, plugged=false (:1247) |
| `Unassign` | crates/dpaa2-api/src/contract/wire.rs:162 | parent: DprcId, object: ObjectRef, child: DprcId | `dprc unassign` (:232) | dprc unassign (:1264) |
| `SetPlugged` | crates/dpaa2-api/src/contract/wire.rs:171 | container: DprcId, object: ObjectRef, plugged: bool | `dprc assign --plugged` (:237) | dprc assign (:1229) |
| `Connect` | crates/dpaa2-api/src/contract/wire.rs:180 | ancestor: DprcId, a: Endpoint, b: Endpoint | `dprc connect` (:242) | dprc connect (:1286) |
| `Disconnect` | crates/dpaa2-api/src/contract/wire.rs:189 | ancestor: DprcId, endpoint: Endpoint | `dprc disconnect` (:243) | dprc disconnect (:1295) |
| `Rescan` | crates/dpaa2-api/src/contract/wire.rs:196 | none | `dprc sync` (:245) | bus write, no MC command (:1320); dispatch always routes here |
| `SetLocked` | crates/dpaa2-api/src/contract/wire.rs:198 | container: DprcId, locked: bool | `dprc set-locked` (:246) | dprc set_locked on the parent (:1314, :2260) |
| `SetLabel` | crates/dpaa2-api/src/contract/wire.rs:206 | container: DprcId, object: ObjectRef, label: ConstructName | `dprc set-label` (container ignored) (:247) | dprc set_obj_label on container (:1281, :1326) |
| `Destroy` | crates/dpaa2-api/src/contract/wire.rs:215 | object: ObjectRef | `<family> destroy` (:251-254) | per-family destroy on the parent dprc token (:1225, :1351) |

Total: 12 variants. Outcome `Applied` (wire.rs:223) = Done or Created(ObjectRef).

## 2a-ii. `CreateShape` (crates/dpaa2-api/src/contract/wire.rs:51), carried by `Primitive::Create`

| variant | file:line | fields | restool command | portal create arm |
|--|--|--|--|--|
| `Dpni` | crates/dpaa2-api/src/contract/wire.rs:53 | DpniCfg | `dpni create` (crates/dpaa2-mc/src/wire.rs:118) | crates/dpaa2-mc/src/portal_backend.rs:1026 |
| `Dpsw` | crates/dpaa2-api/src/contract/wire.rs:56 | DpswCfg | `dpsw create` (crates/dpaa2-mc/src/wire.rs:119) | crates/dpaa2-mc/src/portal_backend.rs:1038 |
| `Dpdmux` | crates/dpaa2-api/src/contract/wire.rs:59 | DpdmuxCfg | `dpdmux create` (crates/dpaa2-mc/src/wire.rs:120) | crates/dpaa2-mc/src/portal_backend.rs:1050 |
| `Dpseci` | crates/dpaa2-api/src/contract/wire.rs:62 | DpseciCfg | `dpseci create` (crates/dpaa2-mc/src/wire.rs:121) | crates/dpaa2-mc/src/portal_backend.rs:1062 |
| `Dpbp` | crates/dpaa2-api/src/contract/wire.rs:65 | none | `dpbp create` (crates/dpaa2-mc/src/wire.rs:122) | crates/dpaa2-mc/src/portal_backend.rs:1076 |
| `Dpmcp` | crates/dpaa2-api/src/contract/wire.rs:68 | none | `dpmcp create` (crates/dpaa2-mc/src/wire.rs:123) | crates/dpaa2-mc/src/portal_backend.rs:1087 |
| `Dpcon` | crates/dpaa2-api/src/contract/wire.rs:71 | Priorities | `dpcon create` (crates/dpaa2-mc/src/wire.rs:124) | crates/dpaa2-mc/src/portal_backend.rs:1098 |
| `Dpio` | crates/dpaa2-api/src/contract/wire.rs:74 | DpioCfg | `dpio create` (crates/dpaa2-mc/src/wire.rs:128) | crates/dpaa2-mc/src/portal_backend.rs:1109 |
| `Dpci` | crates/dpaa2-api/src/contract/wire.rs:77 | dpci::Priorities | `dpci create` (crates/dpaa2-mc/src/wire.rs:130) | crates/dpaa2-mc/src/portal_backend.rs:1130 |
| `Dpdcei` | crates/dpaa2-api/src/contract/wire.rs:79 | DpdceiCfg | `dpdcei create` (crates/dpaa2-mc/src/wire.rs:134) | crates/dpaa2-mc/src/portal_backend.rs:1145 |
| `Dpdmai` | crates/dpaa2-api/src/contract/wire.rs:82 | DpdmaiCfg | `dpdmai create` (crates/dpaa2-mc/src/wire.rs:142) | crates/dpaa2-mc/src/portal_backend.rs:1165 |
| `Dprtc` | crates/dpaa2-api/src/contract/wire.rs:85 | none | `dprtc create` (crates/dpaa2-mc/src/wire.rs:150) | crates/dpaa2-mc/src/portal_backend.rs:1181 |
| `Dpdbg` | crates/dpaa2-api/src/contract/wire.rs:88 | none | `dpdbg create` (crates/dpaa2-mc/src/wire.rs:151) | crates/dpaa2-mc/src/portal_backend.rs:1195 |

Total: 13 variants.

## 2a-iii. `Probe` (crates/dpaa2-api/src/contract/wire.rs:296), taken by `WireRead::read` (crates/dpaa2-api/src/contract/wire.rs:423)

| variant | file:line | fields | restool command | portal commands (crates/dpaa2-mc/src/portal_backend.rs) |
|--|--|--|--|--|
| `DpdmuxAttributes` | crates/dpaa2-api/src/contract/wire.rs:298 | dpdmux: ObjectRef | `dpdmux info`, attribute half (crates/dpaa2-mc/src/wire.rs:289) | dpdmux get_attributes (:1735, :1398) |
| `DprcFacts` | crates/dpaa2-api/src/contract/wire.rs:304 | object: ObjectRef, interfaces: u32 | `dpsw info` (crates/dpaa2-mc/src/wire.rs:297) or `dpdmux info` (crates/dpaa2-mc/src/wire.rs:311); other families NotCarried (crates/dpaa2-mc/src/wire.rs:306) | walk of every container (get_obj_count + get_obj per row) then dprc get_connection per interface (:1738, :1444) |
| `DpdmuxPorts` | crates/dpaa2-api/src/contract/wire.rs:312 | dpdmux: ObjectRef, interfaces: u32, skip_uplink: bool | `dpdmux info`, port half (crates/dpaa2-mc/src/wire.rs:320) | per interface: get_max_frame_length + if_get_counter per counter (:1739, :1491) |
| `DpciAttributes` | crates/dpaa2-api/src/contract/wire.rs:322 | dpci: ObjectRef | `dpci info` (crates/dpaa2-mc/src/wire.rs:342) | dpci get_attributes (:1744) |
| `DpciPeer` | crates/dpaa2-api/src/contract/wire.rs:327 | dpci: ObjectRef | `dpci info` (crates/dpaa2-mc/src/wire.rs:345) | dpci get_peer_attributes (:1751) |
| `DpciLinkState` | crates/dpaa2-api/src/contract/wire.rs:332 | dpci: ObjectRef | `dpci info` (crates/dpaa2-mc/src/wire.rs:346) | dpci get_link_state (:1764) |
| `DpdceiAttributes` | crates/dpaa2-api/src/contract/wire.rs:337 | dpdcei: ObjectRef | `dpdcei info` (crates/dpaa2-mc/src/wire.rs:349) | dpdcei get_attributes (:1767) |
| `DpdmaiAttributes` | crates/dpaa2-api/src/contract/wire.rs:342 | dpdmai: ObjectRef | `dpdmai info` (crates/dpaa2-mc/src/wire.rs:352) | dpdmai get_attributes (:1781) |
| `DprtcAttributes` | crates/dpaa2-api/src/contract/wire.rs:347 | dprtc: ObjectRef | `dprtc info` (crates/dpaa2-mc/src/wire.rs:355) | dprtc get_attributes + get_api_version (:1792) |

Total: 9 variants.

## 2b. WireRead / KernelControl / CaptureSource methods

| trait | method | file:line | default body |
|--|--|--|--|
| WireRead | `read(&Probe) -> Result<Readback>` | crates/dpaa2-api/src/contract/wire.rs:423 | no |
| KernelControl | `bind` | crates/dpaa2-api/src/contract/kernel.rs:13 | no |
| KernelControl | `unbind` | crates/dpaa2-api/src/contract/kernel.rs:23 | no |
| KernelControl | `netdev_of` | crates/dpaa2-api/src/contract/kernel.rs:32 | no |
| KernelControl | `carrier` | crates/dpaa2-api/src/contract/kernel.rs:51 | no |
| KernelControl | `dpni_driver` | crates/dpaa2-api/src/contract/kernel.rs:63 | no |
| KernelControl | `vfio_set_override` | crates/dpaa2-api/src/contract/kernel.rs:86 | no |
| KernelControl | `vfio_bind` | crates/dpaa2-api/src/contract/kernel.rs:95 | no |
| KernelControl | `dprc_kernel_bind` | crates/dpaa2-api/src/contract/kernel.rs:110 | no |
| KernelControl | `vfio_unbind` | crates/dpaa2-api/src/contract/kernel.rs:119 | no |
| KernelControl | `bound_driver` | crates/dpaa2-api/src/contract/kernel.rs:128 | no |
| KernelControl | `driver_override` | crates/dpaa2-api/src/contract/kernel.rs:139 | no |
| KernelControl | `iommu_group` | crates/dpaa2-api/src/contract/kernel.rs:147 | no |
| KernelControl | `unbind_current` | crates/dpaa2-api/src/contract/kernel.rs:161 | no |
| KernelControl | `driver_of` | crates/dpaa2-api/src/contract/kernel.rs:169 | no |
| CaptureSource | `drain_captures` | crates/dpaa2-trace/src/core/capture.rs:208 | no |
| CaptureSource | `drain_attempts` | crates/dpaa2-trace/src/core/capture.rs:212 | yes |

Totals: WireRead 1, KernelControl 14, CaptureSource 2.

## 3. Primitive / Probe coverage of each COMPOSITE McControl method

Commands are the restool sequence of section 1. `sync` maps to `Primitive::Rescan`.

Mutators (13):

| method | trait | restool impl | coverage per command | missing |
|--|--|--|--|--|
| `create_dpni` | crates/dpaa2-api/src/contract/mc.rs:328 | crates/dpaa2-mc/src/restool.rs:2130 | dpni create: Create{Dpni}; set-label: SetLabel | none |
| `create_dpni_in` | crates/dpaa2-api/src/contract/mc.rs:346 | crates/dpaa2-mc/src/restool.rs:2147 | dpni create: Create{Dpni}; set-label: SetLabel; assign: SetPlugged | none |
| `connect` | crates/dpaa2-api/src/contract/mc.rs:357 | crates/dpaa2-mc/src/restool.rs:2167 | assign plugged: SetPlugged; connect: Connect; sync: Rescan | none |
| `dpbp_create` | crates/dpaa2-api/src/contract/mc.rs:559 | crates/dpaa2-mc/src/restool.rs:2293 | create: Create{Dpbp}; assign: SetPlugged; set-label: SetLabel | none |
| `dpmcp_create` | crates/dpaa2-api/src/contract/mc.rs:573 | crates/dpaa2-mc/src/restool.rs:2305 | create: Create{Dpmcp}; assign: SetPlugged; set-label: SetLabel | none |
| `dpcon_create` | crates/dpaa2-api/src/contract/mc.rs:591 | crates/dpaa2-mc/src/restool.rs:2318 | create: Create{Dpcon}; assign: SetPlugged; set-label: SetLabel | none |
| `dpio_create` | crates/dpaa2-api/src/contract/mc.rs:611 | crates/dpaa2-mc/src/restool.rs:2333 | create: Create{Dpio}; assign: SetPlugged; set-label: SetLabel | none |
| `create_dpseci_in` | crates/dpaa2-api/src/contract/mc.rs:645 | crates/dpaa2-mc/src/restool.rs:2357 | create: Create{Dpseci}; assign: SetPlugged; set-label: SetLabel | none |
| `destroy_dpseci` | crates/dpaa2-api/src/contract/mc.rs:662 | crates/dpaa2-mc/src/restool.rs:2370 | destroy: Destroy; sync: Rescan; dprc show: not covered | container-listing probe (`dprc show`) |
| `create_dpsw_in` | crates/dpaa2-api/src/contract/mc.rs:692 | crates/dpaa2-mc/src/restool.rs:2400 | create: Create{Dpsw}; set-label: SetLabel | none |
| `destroy_dpsw` | crates/dpaa2-api/src/contract/mc.rs:708 | crates/dpaa2-mc/src/restool.rs:2422 | destroy: Destroy; sync: Rescan; dprc show: not covered | container-listing probe (`dprc show`) |
| `create_dpdmux_in` | crates/dpaa2-api/src/contract/mc.rs:721 | crates/dpaa2-mc/src/restool.rs:2440 | create: Create{Dpdmux}; set-label: SetLabel | none |
| `destroy_dpdmux` | crates/dpaa2-api/src/contract/mc.rs:736 | crates/dpaa2-mc/src/restool.rs:2462 | destroy: Destroy; sync: Rescan; dprc show: not covered | container-listing probe (`dprc show`) |

Reads (5). `Primitive` has no read variant:

| method | trait | restool impl | coverage per command | missing probes |
|--|--|--|--|--|
| `observe` | crates/dpaa2-api/src/contract/mc.rs:249 | crates/dpaa2-mc/src/restool.rs:1917 | dprc show, dpni info, dpmac info: none covered | container listing, dpni info, dpmac info |
| `read_inventory` | crates/dpaa2-api/src/contract/mc.rs:263 | crates/dpaa2-mc/src/restool.rs:1991 | dprc show, dpmac info, dprc show --resources: none covered | container listing, dpmac info, MC resource listing |
| `observe_dpseci` | crates/dpaa2-api/src/contract/mc.rs:312 | crates/dpaa2-mc/src/restool.rs:2110 | dpseci info, GET_ATTR, GET_API_VERSION: none covered | dpseci attributes (queues, priorities, options), dpseci API version |
| `observe_containers` | crates/dpaa2-api/src/contract/mc.rs:462 | crates/dpaa2-mc/src/restool.rs:1962 | dprc show, dprc info: none covered | container listing, dprc info (options) |
| `observe_container` | crates/dpaa2-api/src/contract/mc.rs:477 | crates/dpaa2-mc/src/restool.rs:1978 | dprc show, dprc info: none covered | container listing, dprc info (options) |

No missing `Primitive` for any composite. Missing probes, distinct: container listing (`dprc show`), MC resource listing, dprc info, dpni info, dpmac info, dpseci attributes and API version. `Probe::DprcFacts` reads one object's plugged bit and ports, not a listing, and restool refuses it outside dpsw and dpdmux.

SINGLE in the restool sense but composed from Probes by dispatch: `observe_dpsw` (crates/dpaa2-mc/src/dispatch.rs:523: portal attributes + DprcFacts), `observe_dpdmux` (dispatch.rs:593: DpdmuxAttributes, DprcFacts, DpdmuxPorts). Primitive gaps of SINGLE mutators: `dprc_create` (mc.rs:489; CreateContainer has no typed options or label) and `dprc_assign` (mc.rs:514; no one primitive for move and plug together).

## 4. `verbs!` table (crates/dpaa2-api/src/contract/act.rs:252-350) and `Acting`

`ActVerb` (act.rs:31) has: Create, Destroy, Connect, Disconnect, Assign, Unassign, Config, Bind, Unbind. `facade!` (act.rs:354) gives forwarding trait impls for both seams plus an inherent ActError method per `act` row. Row classes: `answer` (infallible, no Result), `read`, `act`.

| # | seam | row | class | ActVerb | act.rs |
|--|--|--|--|--|--|
| 1 | McControl | `root` | answer |  | 256 |
| 2 | McControl | `observe` | read |  | 257 |
| 3 | McControl | `read_inventory` | read |  | 258 |
| 4 | McControl | `firmware_version` | read |  | 259 |
| 5 | McControl | `observe_dpmac` | read |  | 260 |
| 6 | McControl | `observe_dpseci` | read |  | 261 |
| 7 | McControl | `create_dpni` | act | Create | 262 |
| 8 | McControl | `create_dpni_in` | act | Create | 264 |
| 9 | McControl | `connect` | act | Connect | 266 |
| 10 | McControl | `dprc_connect` | act | Connect | 268 |
| 11 | McControl | `dprc_get_connection` | read |  | 270 |
| 12 | McControl | `dpni_get_link_state` | read |  | 271 |
| 13 | McControl | `set_mac` | act | Config | 272 |
| 14 | McControl | `set_label` | act | Config | 274 |
| 15 | McControl | `dprc_disconnect` | act | Disconnect | 276 |
| 16 | McControl | `destroy` | act | Destroy | 278 |
| 17 | McControl | `observe_containers` | read |  | 280 |
| 18 | McControl | `observe_container` | read |  | 281 |
| 19 | McControl | `dprc_create` | act | Create | 282 |
| 20 | McControl | `dprc_destroy` | act | Destroy | 284 |
| 21 | McControl | `dprc_assign` | act | Assign | 286 |
| 22 | McControl | `dprc_unassign` | act | Unassign | 288 |
| 23 | McControl | `dprc_set_label` | act | Config | 290 |
| 24 | McControl | `dprc_set_locked` | act | Config | 292 |
| 25 | McControl | `dpbp_create` | act | Create | 294 |
| 26 | McControl | `dpmcp_create` | act | Create | 296 |
| 27 | McControl | `dpcon_create` | act | Create | 298 |
| 28 | McControl | `dpio_create` | act | Create | 300 |
| 29 | McControl | `pool_destroy` | act | Destroy | 302 |
| 30 | McControl | `create_dpseci_in` | act | Create | 304 |
| 31 | McControl | `destroy_dpseci` | act | Destroy | 306 |
| 32 | McControl | `observe_dpsw` | read |  | 308 |
| 33 | McControl | `create_dpsw_in` | act | Create | 309 |
| 34 | McControl | `destroy_dpsw` | act | Destroy | 311 |
| 35 | McControl | `create_dpdmux_in` | act | Create | 313 |
| 36 | McControl | `destroy_dpdmux` | act | Destroy | 315 |
| 37 | McControl | `observe_dpdmux` | read |  | 317 |
| 38 | McControl | `connect_switch_port` | act | Connect | 318 |
| 39 | McControl | `connect_demux_port` | act | Connect | 320 |
| 40 | McControl | `observe_pool` | read |  | 322 |
| 41 | McControl | `observe_objects` | read |  | 323 |
| 42 | KernelControl | `bind` | act | Bind | 326 |
| 43 | KernelControl | `unbind` | act | Unbind | 328 |
| 44 | KernelControl | `netdev_of` | read |  | 330 |
| 45 | KernelControl | `carrier` | read |  | 331 |
| 46 | KernelControl | `dpni_driver` | read |  | 332 |
| 47 | KernelControl | `vfio_set_override` | act | Bind | 333 |
| 48 | KernelControl | `vfio_bind` | act | Bind | 335 |
| 49 | KernelControl | `dprc_kernel_bind` | act | Bind | 337 |
| 50 | KernelControl | `vfio_unbind` | act | Unbind | 339 |
| 51 | KernelControl | `bound_driver` | read |  | 341 |
| 52 | KernelControl | `driver_override` | read |  | 342 |
| 53 | KernelControl | `iommu_group` | read |  | 343 |
| 54 | KernelControl | `unbind_current` | act | Unbind | 344 |
| 55 | KernelControl | `driver_of` | read |  | 346 |

Totals: 55 rows: McControl answer=1, McControl read=13, McControl act=27, KernelControl act=7, KernelControl read=7.

### Users of `Acting` (excluding act.rs; `dpaa2-cli/src/object/read_back.rs` has an unrelated local struct of the same name)

| group | file | non-test sites (line fn) | n | test sites | n |
|--|--|--|--|--|--|
| engine | crates/dpaa2-tools/src/engine.rs | 531 prune_root_dpnis; 532 prune_root_dpnis; 605 release_child_bindings; 606 release_child_bindings; 897 dispatch_switch_create; 1043 converge_switches; 1044 converge_switches; 1301 dispatch_demux_steps; 1302 dispatch_demux_steps; 1461 prune_family; 1463 prune_family; 1464 prune_family; 1525 dispatch_teardown_step; 1554 dispatch_container_step; 1929 converge_pools; 2196 converge_population; 2197 converge_population; 2496 materialize_link_end; 2525 plug_root_link_end; 2620 dispatch_link_edge; 3030 apply; 3031 apply | 22 | - | 0 |
| object verbs | crates/dpaa2-tools/src/orchestration/mutation/command.rs | 341 plug; 463 unbind | 2 | 834 a_listed_pool_object_destroyed_on_the_fake_is_done; 853 destroying_an_unlisted_object_on_the_fake_is_absent; 870 a_refused_unplug_on_the_fake_is_refused_unchanged_and_names_its_act; 938 a_pool_create_read_through_a_container_listing_is_done | 4 |
| object verbs | crates/dpaa2-tools/src/orchestration/mutation/families/dpdmux.rs | 25 macro body | 1 | - | 0 |
| object verbs | crates/dpaa2-tools/src/orchestration/mutation/families/dpni.rs | 88 create; 106 destroy; 125 macro body; 126 macro body; 169 config; 211 bind; 240 unbind | 7 | - | 0 |
| object verbs | crates/dpaa2-tools/src/orchestration/mutation/families/dprc.rs | 117 create; 139 destroy; 166 assign; 187 unassign; 208 config; 288 bind_to_vfio; 310 bind; 346 unbind | 8 | - | 0 |
| object verbs | crates/dpaa2-tools/src/orchestration/mutation/families/dpseci.rs | 21 macro body | 1 | - | 0 |
| object verbs | crates/dpaa2-tools/src/orchestration/mutation/families/dpsw.rs | 34 macro body | 1 | - | 0 |
| object verbs | crates/dpaa2-tools/src/orchestration/mutation/families/pool.rs | 18 macro body; 21 macro body; 24 macro body; 27 macro body | 4 | - | 0 |
| object verbs | crates/dpaa2-tools/src/orchestration/mutation/interface.rs | 317 connect | 1 | - | 0 |
| object verbs | crates/dpaa2-tools/src/orchestration/mutation/lifecycle.rs | 145 macro body | 1 | - | 0 |
| object verbs | crates/dpaa2-tools/src/orchestration/mutation/verbs.rs | - | 0 | 162 create; 186 destroy; 205 config | 3 |
| adapter | crates/dpaa2-mc/src/pool.rs | 146 dispatch_pool_deltas; 250 create_one; 308 reclaim | 3 | - | 0 |
| adapter | crates/dpaa2-mc/src/populate.rs | 385 dispatch_child_population; 501 vfio_handoff | 2 | - | 0 |

Totals (textual `Acting::new` / `&Acting<` sites): engine: 22 non-test, 0 test, object verbs: 26 non-test, 7 test, adapter: 5 non-test, 0 test, other: 0 non-test, 0 test. lifecycle.rs:145 and interface.rs:317 are macro definitions, so each expands once per family that invokes it. Test modules inside act.rs also use it.

## 5. `.root()` call sites on McControl / Acting values (`crates/*/src`)

### Non-test

| file:line | enclosing fn | source |
|--|--|--|
| crates/dpaa2-api/src/contract/recording.rs:85 | root | `self.backend.root()` |
| crates/dpaa2-api/src/contract/recording.rs:135 | connect | `ancestor: self.backend.root(),` |
| crates/dpaa2-cli/src/intent/plan/mod.rs:228 | plan | `wiring::links(&compiled.plan, &links, mc.root(), &root, &mut wiring);` |
| crates/dpaa2-cli/src/intent/plan/mod.rs:230 | plan | `wiring::demuxes(&demuxes, mc.root(), &root, &children, &mut wiring);` |
| crates/dpaa2-cli/src/object/families/dpdmux.rs:234 | read | `let detail = mc.observe_dpdmux(holder.unwrap_or_else(\|\| mc.root()), id.object)?;` |
| crates/dpaa2-cli/src/object/families/dpmac.rs:140 | uplinks | `let mut rows = status::dpdmux_details(mc, mc.root())?;` |
| crates/dpaa2-cli/src/object/families/dpseci.rs:186 | read | `let detail = mc.observe_dpseci(holder.unwrap_or_else(\|\| mc.root()), id.object)?;` |
| crates/dpaa2-cli/src/object/families/dpsw.rs:265 | read | `let detail = mc.observe_dpsw(holder.unwrap_or_else(\|\| mc.root()), id.object)?;` |
| crates/dpaa2-mc/src/pool.rs:311 | reclaim | `container.unwrap_or_else(\|\| mc.root()),` |
| crates/dpaa2-mc/src/populate.rs:397 | dispatch_child_population | `mc.dprc_connect(mc.root(), id, peer)?;` |
| crates/dpaa2-mc/src/portal_backend.rs:2326 | destroy_dpseci | `match self.observe_dpseci(self.root(), *dpseci) {` |
| crates/dpaa2-mc/src/portal_backend.rs:2406 | destroy_dpsw | `match self.observe_dpsw(container.unwrap_or_else(\|\| self.root()), *dpsw) {` |
| crates/dpaa2-tools/src/engine.rs:561 | prune_root_dpnis | `mc.dprc_disconnect(mc.root(), *dpni)?;` |
| crates/dpaa2-tools/src/engine.rs:615 | release_child_bindings | `mc.dprc_disconnect(mc.root(), dpni)?;` |
| crates/dpaa2-tools/src/engine.rs:836 | resolve_switch_peer | `if link_container_id(cache.mc.root(), member.container(), children).is_none() {` |
| crates/dpaa2-tools/src/engine.rs:933 | dispatch_switch_create | `mc.dprc_disconnect(mc.root(), *dpni)?;` |
| crates/dpaa2-tools/src/engine.rs:952 | dispatch_switch_create | `mc.connect_switch_port(mc.root(), dpsw, ifx, endpoint)?;` |
| crates/dpaa2-tools/src/engine.rs:957 | dispatch_switch_create | `mc.dprc_assign(mc.root(), dpsw, None, Some(true))?;` |
| crates/dpaa2-tools/src/engine.rs:998 | plan_switches | `let face = observed_face_of(&mc.observe_dpsw(mc.root(), row)?);` |
| crates/dpaa2-tools/src/engine.rs:1201 | plan_demuxes | `let root = mc.root();` |
| crates/dpaa2-tools/src/engine.rs:1303 | dispatch_demux_steps | `let root = mc.root();` |
| crates/dpaa2-tools/src/engine.rs:1562 | dispatch_container_step | `Container::Root => mc.root(),` |
| crates/dpaa2-tools/src/engine.rs:1708 | pending_demux_creates | `let root = mc.root();` |
| crates/dpaa2-tools/src/engine.rs:2392 | fabric_dpnis | `let root = self.mc.root();` |
| crates/dpaa2-tools/src/engine.rs:2470 | resolve_link_edge | `let root = cache.mc.root();` |
| crates/dpaa2-tools/src/engine.rs:2505 | materialize_link_end | `container: mc.root(),` |
| crates/dpaa2-tools/src/engine.rs:2526 | plug_root_link_end | `let root = mc.root();` |
| crates/dpaa2-tools/src/engine.rs:2572 | materialize_root_fabric_dpnis | `let root = mc.root();` |
| crates/dpaa2-tools/src/engine.rs:2642 | dispatch_link_edge | `mc.root(),` |
| crates/dpaa2-tools/src/engine.rs:2713 | converge_links | `let root = mc.root();` |
| crates/dpaa2-tools/src/engine.rs:2841 | plan_links | `let root = mc.root();` |
| crates/dpaa2-tools/src/engine.rs:3055 | apply | `mc.dprc_disconnect(mc.root(), *dpni)?;` |
| crates/dpaa2-tools/src/orchestration/mutation/command.rs:163 | child | `let root = mc.root();` |
| crates/dpaa2-tools/src/orchestration/mutation/command.rs:216 | held_for | `Ok(Some((holder, row))) => Ok((holder.unwrap_or_else(\|\| mc.root()), row)),` |
| crates/dpaa2-tools/src/orchestration/mutation/command.rs:386 | create_on_the_wire | `container: container.unwrap_or_else(\|\| mc.root()),` |
| crates/dpaa2-tools/src/orchestration/mutation/families/dpci.rs:97 | interface connect closure (macro body) | `ancestor: mc.root(),` |
| crates/dpaa2-tools/src/orchestration/mutation/families/dpci.rs:105 | interface disconnect closure (macro body) | `ancestor: mc.root(),` |
| crates/dpaa2-tools/src/orchestration/mutation/families/dpdmux.rs:42 | connect closure (macro body) | `acting.connect_demux_port(acting.root(), interface.object(), interface.index, peer);` |
| crates/dpaa2-tools/src/orchestration/mutation/families/dpni.rs:125 | connect closure (macro body) | `connect \|mc, interface, peer\| Acting::new(mc).dprc_connect(mc.root(), interface, peer),` |
| crates/dpaa2-tools/src/orchestration/mutation/families/dpni.rs:126 | disconnect closure (macro body) | `disconnect \|mc, interface\| Acting::new(mc).dprc_disconnect(mc.root(), interface);` |
| crates/dpaa2-tools/src/orchestration/mutation/families/dprc.rs:118 | create | `operands.parent.unwrap_or_else(\|\| mc.root()),` |
| crates/dpaa2-tools/src/orchestration/mutation/families/dprc.rs:186 | unassign | `let root = mc.root();` |
| crates/dpaa2-tools/src/orchestration/mutation/families/dpsw.rs:119 | connect closure (macro body) | `acting.connect_switch_port(acting.root(), interface.object(), interface.index, peer);` |
| crates/dpaa2-tools/src/orchestration/mutation/interface.rs:256 | disconnect | `ancestor: mc.root(),` |

| file | count |
|--|--|
| crates/dpaa2-api/src/contract/recording.rs | 2 |
| crates/dpaa2-cli/src/intent/plan/mod.rs | 2 |
| crates/dpaa2-cli/src/object/families/dpdmux.rs | 1 |
| crates/dpaa2-cli/src/object/families/dpmac.rs | 1 |
| crates/dpaa2-cli/src/object/families/dpseci.rs | 1 |
| crates/dpaa2-cli/src/object/families/dpsw.rs | 1 |
| crates/dpaa2-mc/src/pool.rs | 1 |
| crates/dpaa2-mc/src/populate.rs | 1 |
| crates/dpaa2-mc/src/portal_backend.rs | 2 |
| crates/dpaa2-tools/src/engine.rs | 20 |
| crates/dpaa2-tools/src/orchestration/mutation/command.rs | 3 |
| crates/dpaa2-tools/src/orchestration/mutation/families/dpci.rs | 2 |
| crates/dpaa2-tools/src/orchestration/mutation/families/dpdmux.rs | 1 |
| crates/dpaa2-tools/src/orchestration/mutation/families/dpni.rs | 2 |
| crates/dpaa2-tools/src/orchestration/mutation/families/dprc.rs | 2 |
| crates/dpaa2-tools/src/orchestration/mutation/families/dpsw.rs | 1 |
| crates/dpaa2-tools/src/orchestration/mutation/interface.rs | 1 |

**Non-test total: 44**

### Test

| file:line | enclosing fn | source |
|--|--|--|
| crates/dpaa2-api/src/contract/fake.rs:3132 | a_board_on_another_root_lists_and_creates_by_it | `assert_eq!(backend.root(), root);` |
| crates/dpaa2-api/src/contract/fake.rs:3199 | the_default_board_is_opened_at_dprc_1 | `assert_eq!(backend.root(), FakeBackend::DEFAULT_ROOT);` |
| crates/dpaa2-api/src/contract/fake.rs:3212 | child_of | `backend.root(),` |
| crates/dpaa2-api/src/contract/recording.rs:580 | dpdmux_create_journals_the_observed_id | `board.root(),` |
| crates/dpaa2-mc/src/dispatch.rs:1128 | root_answers_the_container_the_dispatch_was_built_with | `assert_eq!(mc.root(), DprcId::new(5));` |
| crates/dpaa2-mc/src/dispatch.rs:1129 | root_answers_the_container_the_dispatch_was_built_with | `assert_eq!(dispatch(&LEDGER_PROJECTION, false).root(), DprcId::new(1));` |
| crates/dpaa2-mc/src/populate.rs:580 | holding | `mc.root(),` |
| crates/dpaa2-mc/src/portal_backend.rs:2742 | root_answers_the_container_the_portal_was_built_with | `assert_eq!(backend.root(), DprcId::new(root));` |
| crates/dpaa2-mc/src/restool.rs:2691 | root_answers_the_container_the_shim_was_built_with | `assert_eq!(mc.root(), root);` |
| crates/dpaa2-tools/src/engine.rs:5248 | fabric_relation | `let Some(id) = link_container_id(mc.root(), container, &children) else {` |
| crates/dpaa2-tools/src/engine.rs:5252 | fabric_relation | `.observe_pool(link_observe_scope(mc.root(), id), Family::Dpni)` |

| file | count |
|--|--|
| crates/dpaa2-api/src/contract/fake.rs | 3 |
| crates/dpaa2-api/src/contract/recording.rs | 1 |
| crates/dpaa2-mc/src/dispatch.rs | 2 |
| crates/dpaa2-mc/src/populate.rs | 1 |
| crates/dpaa2-mc/src/portal_backend.rs | 1 |
| crates/dpaa2-mc/src/restool.rs | 1 |
| crates/dpaa2-tools/src/engine.rs | 2 |

**Test total: 11**

`mc.root()` is also passed as the parameter `root` into helpers (see section 8). recording.rs:383 separately hard-codes `const BOARD_ROOT = DprcId::new(1)` for the wire journal (not a `.root()` call).

## 6. `Recording` (crates/dpaa2-api/src/contract/recording.rs:56)
Implements: McControl (:83, where B: McControl+CaptureSource), WireControl (:369, B: WireControl+CaptureSource), KernelControl (:453, B: KernelControl). It does NOT implement WireRead or CaptureSource. Constructor: `Recording::new` (:65).

| used as | constructed at | kind |
|--|--|--|
| McControl | crates/dpaa2-tools/src/orchestration/pipeline.rs:192 (`converge`, pub at :182) | product (called from dpaa2-cli/src/intent/apply/passes.rs:102; also test pipeline.rs:492) |
| KernelControl | crates/dpaa2-tools/src/orchestration/pipeline.rs:193 | product (same) |
| WireControl | crates/dpaa2-verify/src/main.rs:821 (`drive_wire`, :806) | dpaa2-verify product (callers main.rs:687, :699; test :2559) |
| McControl | crates/dpaa2-api/src/contract/recording.rs:551,585,606,625,652,671 | unit tests |
| KernelControl | recording.rs:692 | unit test |
| WireControl | recording.rs:751,799,806,815 | unit tests |
| McControl (and other seams per test) | crates/dpaa2-mc/tests/portal.rs:1271; crates/dpaa2-mc/tests/shim.rs:149 | integration tests |
| McControl | crates/dpaa2-tools/tests/dprc_convergence.rs:188 | integration test |
| McControl (per test) | crates/dpaa2-verify/tests/conformance_triage.rs:72, journal_lift.rs:22, rollback_overcommit.rs:96 and :246, disposition.rs:30, orchestration_conformance.rs:25, conformance_replay.rs:54, conformance_corpus.rs:58 | dpaa2-verify tests |

Totals: 3 traits; 3 product/harness sites (2 product, 1 verify binary), 11 unit-test sites, 3 mc/tools integration sites, 8 verify-test sites = 25. The trait used at integration/verify-test sites was not checked per test.

## 7. Implementors

| McControl implementor | file:line | kind |
|--|--|--|
| `Acting<'_, B>` (macro `facade!`) | crates/dpaa2-api/src/contract/act.rs:357 (expanded :393) | product |
| `Failing` (macro `failing!`) | crates/dpaa2-api/src/contract/act.rs:416 | test |
| `FakeBackend` | crates/dpaa2-api/src/contract/fake.rs:1023 | testkit |
| `Recording<B>` | crates/dpaa2-api/src/contract/recording.rs:83 | product |
| `RestoolMc<R>` | crates/dpaa2-mc/src/restool.rs:1912 | product |
| `PortalMc<C>` | crates/dpaa2-mc/src/portal_backend.rs:1851 | product |
| `DispatchMc<R,P>` | crates/dpaa2-mc/src/dispatch.rs:266-269 | product |
| `Tag` | crates/dpaa2-mc/src/dispatch.rs:803 | test |
| `Shared` | crates/dpaa2-cli/tests/common/board.rs:78 | test |
| `SpawnCounter` | crates/dpaa2-tools/tests/link/spawns.rs:106 | test |

**McControl: 10** (5 product: Acting, Recording, RestoolMc, PortalMc, DispatchMc; 1 testkit; 4 test).

| WireControl implementor | file:line | kind |
|--|--|--|
| `FakeBackend` | crates/dpaa2-api/src/contract/fake.rs:2238 | testkit |
| `FakeWire` | crates/dpaa2-api/src/contract/fake.rs:2434 | testkit |
| `Recording<B>` | crates/dpaa2-api/src/contract/recording.rs:369 | product |
| `Wire` | crates/dpaa2-api/src/contract/recording.rs:721 | test |
| `DispatchMc<R,P>` | crates/dpaa2-mc/src/dispatch.rs:210 | product |
| `Tag` | crates/dpaa2-mc/src/dispatch.rs:986 | test |
| `RestoolMc<R>` | crates/dpaa2-mc/src/wire.rs:362 | product |
| `PortalMc<C>` | crates/dpaa2-mc/src/portal_backend.rs:1824 | product |
| `TapWire` | crates/dpaa2-verify/src/main.rs:2453 | test |
| `FakeMc` | crates/dpaa2-verify/src/board/livediff.rs:1652 | test |
| `Journaled` | crates/dpaa2-verify/src/board/driver.rs:1631 | test |
| `Retried` | crates/dpaa2-verify/src/board/driver.rs:1686 | test |
| `Counting` | crates/dpaa2-verify/tests/board_artifacts.rs:724 | test |
| `Shared` | crates/dpaa2-cli/tests/common/board.rs:328 | test |

**WireControl: 14** (4 product, 2 testkit, 8 test).

## 8. Functions taking a bare root/ancestor container id (`crates/*/src`)
Caller counts: src non-test / src test / integration tests (`crates/*/tests`).

| file:line | signature (short) | callers |
|--|--|--|
| dpaa2-api/src/plan/connect.rs:266 | `pub fn connect_ancestor(root, _left, _right) -> DprcId` | 1 (connect.rs:373) / 4 / 0 |
| dpaa2-api/src/plan/connect.rs:369 | `WireTransition::connect_wire(root, a, b)` | 4 (dprc.rs:1021,1060; connect.rs:455,625) / 8 / 2 |
| dpaa2-api/src/families/dprc.rs:1020 | `connect_wire(&self, root, a: WireEnd, b: WireEnd)` | 0 / 1 (:1664) / 0 |
| dpaa2-api/src/families/dprc.rs:1054 | `connect_wire(&self, root, a: VisibleEndpoint, b)` | 0 / 1 (:1683) / 0 |
| dpaa2-api/src/plan/connect.rs:449 | `reconnect_wire(root, proof, side, new_peer)` | 0 / 1 (:1267) / 1 (link_replay.rs:562) |
| dpaa2-api/src/plan/connect.rs:583 | `pub fn plan_wire(root, a, b, a_observed, b_observed)` | 4 (engine.rs:2641,2738,2761,2855) / 9 / 1 (link_replay.rs:335) |
| dpaa2-api/src/plan/connect.rs:704 | `pub fn link_edge_plan(root, label, a, b)` | 1 (engine.rs:2478) / 6 / 0 |
| dpaa2-tools/src/engine.rs:2340 | `link_container_id(root, container, children)` | 6 (:836,1212,1712,2396,2472,2473) / 1 / 0 |
| dpaa2-tools/src/engine.rs:2354 | `link_observe_scope(root, id)` | 4 (:1220,1308,1715,2401) / 1 / 0 |
| dpaa2-cli/src/intent/plan/wiring.rs:138 | `board_container(id, board_root, root: &ContainerName)` | 2 (wiring.rs:184,300) / 0 / 0 |
| dpaa2-cli/src/intent/plan/wiring.rs:162 | `wiring::links(plan, links, board_root, root, out)` | 1 (plan/mod.rs:228) / 0 / 0 |
| dpaa2-cli/src/intent/plan/wiring.rs:241 | `wiring::demuxes(work, board_root, root, children, out)` | 1 (plan/mod.rs:230) / 0 / 0 |
| dpaa2-mc/src/portal_backend.rs:841 | `port_connect(ancestor, object, ifx, peer) -> Primitive` | 2 (:2460,:2470) / 0 / 0 |
| dpaa2-api/src/contract/recording.rs:423 | `connect_record(ancestor, a, b)` | 1 (:416) / 0 / 0 |
| dpaa2-verify/src/intent/lift.rs:206 | `root_ancestor(ancestor)` (validates it) | 2 (:161,:176) / 0 / 0 |
| dpaa2-mc/src/portal.rs:117 | `observe(carrier, caps, root: u32)` | 2 (portal_backend.rs:1857,1921) / 0 / 0 for `portal::observe`; in-module test calls not counted |
| dpaa2-mc/src/portal.rs:142 | `walk(carrier, caps, root: u32, each)` | 3 (portal.rs:124; portal_backend.rs:713,1447) / 0 / 0 |

Constructors that take the root (textual `Type::name(` sites across src + tests, test/non-test not split unless stated):

| file:line | constructor | call sites by file |
|--|--|--|
| dpaa2-mc/src/restool.rs:1504 | `RestoolMc::new(root)` | verify main.rs 3 |
| dpaa2-mc/src/restool.rs:1511 | `RestoolMc::with_runner(runner, root)` | 103 textual sites, test/non-test not split: restool.rs 71, shim.rs 13, pool.rs 4, mc tests/portal.rs 3, cli tests/object/dispatch.rs 2, and 1 each cli board.rs, cli tests/mc/objects.rs, error_surface.rs, portal_backend.rs, wire.rs, verify adapter.rs, driver.rs, generate.rs, main.rs, tests/suite_identity.rs |
| dpaa2-mc/src/portal_backend.rs:602 | `PortalMc::open(root)` | 5: cli board.rs 1, portal_backend.rs 1, verify main.rs 3 |
| dpaa2-mc/src/portal_backend.rs:635 | `PortalMc::new(carrier, caps, root: u32, ..)` | 21: portal_backend.rs 12, mc tests/portal.rs 3, dispatch.rs 2, error_surface.rs 2, verify generate.rs 1, tests/suite_identity.rs 1 |
| dpaa2-mc/src/dispatch.rs:87 | `DispatchMc::new(restool, portal, root, force)` | 2: cli board.rs 1, dispatch.rs 1 |
| dpaa2-mc/src/dispatch.rs:94 | `DispatchMc::with_projection(.., root, ..)` | 13: dispatch.rs 5, mc tests/portal.rs 4, verify main.rs 2, tests/board_artifacts.rs 1, tests/suite_identity.rs 1 |
| dpaa2-mc/src/kernel.rs:41 | `SysfsKernel::new(root)` | 1: cli board.rs |
| dpaa2-api/src/contract/fake.rs:392 | `FakeBackend::with_root(root)` | 0 non-test / 10 test |
| dpaa2-cli/src/board.rs:196 | `BoardVisitor seat(.., root, backend, ..)` (test doubles commands.rs:178, read_back.rs:855) | 12 `.seat(` sites: intent/apply/mod.rs:102, plan/mod.rs:145, status.rs:72, mc/capacity.rs:32, mc/objects.rs:43, mc/version.rs:29, mc/wait_ready.rs:35, object/dispatch.rs:35,83, object/read_back.rs:114, trace.rs:28,41 (not checked which pass root) |

Test-only helpers: engine.rs:6355 `with_headroom_at(c, root)` (2 callers), lifecycle.rs:324 `board_on(root)` (9 callers).

Trait methods with an `ancestor: DprcId` parameter (McControl, section 1): dprc_connect, dprc_disconnect, connect_switch_port, connect_demux_port. Their non-test consumer call sites (excluding forwarding impls):
- dprc_connect: engine.rs:2653; mc/populate.rs:397; tools mutation/families/dpni.rs:125
- dprc_disconnect: engine.rs:561,615,933,3055; api/plan/rollback_exec.rs:180; dpni.rs:126
- connect_switch_port: engine.rs:952; families/dpsw.rs:119
- connect_demux_port: engine.rs:1319,1323; families/dpdmux.rs:42

`child` (tools/orchestration/mutation/command.rs:162) is `child(mc, container: Option<DprcId>)`: takes the McControl and reads `mc.root()` itself, no loose root. `wiring::links` / `demuxes` are listed above. No other parameter named root/board_root/ancestor of type DprcId/u32 was found by the scan (names searched: root, board_root, run_root, mc_root, ancestor, anc, root_id, root_container, parent_root, each with `_` prefix allowed).

**Section 8 totals:** 17 free/associated functions in the first table, 8 constructor/seat entries, 2 test helpers, 4 trait methods (times their impls).

## 9. Totals
| table | total |
|--|--|
| 1 McControl methods | 41 (read 13, create 10, destroy 6, connect 5, plug-assign 2, config 4, bind 0, other 1); 18 COMPOSITE, 22 SINGLE, 1 none; 0 defaults |
| 2 Primitive / CreateShape / Probe | 12 / 13 / 9 |
| 2 WireRead / KernelControl / CaptureSource methods | 1 / 14 / 2 |
| 3 COMPOSITE | 18 = 5 reads (no primitive) + 13 mutators; 3 mutators miss a survival read |
| 4 verbs! rows | 55 (McControl 41, KernelControl 14) |
| 4 Acting sites | engine 22+0 test, object verbs 26+7 test, adapter 5+0 test, other 0+0 test |
| 5 .root() sites | 44 non-test, 11 test |
| 6 Recording | 3 traits, 25 construction sites |
| 7 implementors | McControl 10, WireControl 14 |
| 8 | see above |
