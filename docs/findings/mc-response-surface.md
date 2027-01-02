# MC response decode surface

Study K1 for change #10 (bead dpaa2-controlplane-lah.15.1). It maps the response side of
every MC command the 38 `McControl` methods need, so the portal backend
(mc-portal-backend task 5.1, ADR-0021) can be designed against facts, not the encode surface alone.
Anchors: ADR-0004 §4 (single pinned firmware), ADR-0021 (the `/dev/dprc.N` portal),
ADR-0026 (the descriptor IR and its command allowlist), ADR-0018 (policy stays in
`dpaa2-mc`).

## 0. Sources, provenance, and method

| Source | What it gives |
|---|---|
| `data/dpaa2/invocations.cue` | adapter/harness path → restool flib calls → catalogued verb ids (113 catalogued verbs in `data/dpaa2/gen/dpaa2.json`) |
| `restool/` (sibling checkout `../restool` from the repo root) | `mc_v10/fsl_*_cmd.h` rsp structs, `mc_v10/*.c` flib decode bodies, `*_commands.c` composites |
| `crates/dpaa2-api/src/contract/mc.rs:222-781` | the 38 `McControl` methods |
| `crates/dpaa2-mc/src/{parse,restool}.rs` and `crates/dpaa2-tools/src/orchestration/population.rs` | which response fields the shim consumes today |
| `crates/dpaa2-hal/src/core/{portal,firmware,handle}.rs`, `families/` | encode sums and the only decode precedents |
| `models/board/*/corpus/*.mc` (34 files) | raw 64-byte CMD/RSP pairs tapped at the ioctl on the board |
| the board kernel's build tree, `linux/drivers/bus/fsl-mc/` (Linux 6.6.52; outside this repo) | how the kernel returns MC answers to userspace |

**Two restool trees.** The IR pins restool at tag `lf-6.6.52-2.2.0`
(`data/dpaa2/lx2160a/provenance.cue:9`, commit d9fbfc6), and the board runs that tag
(`debian-packages/packages/restool/README.md`). The sibling checkout is at 76e9a62
(`git describe`: `lf-6.18.20-2.0.0-5-g76e9a62`), 45 commits later, when this study was
written; it now sits at the tag. Every `restool/…:N` cite below is against the tag
(re-anchored under bead dpaa2-controlplane-2c1). A cite marked *post-pin* points into the
checkout 76e9a62 and names content the board's restool does not have; `@tag` marks a cite
the first pass already read with `git show lf-6.6.52-2.2.0:<file>`. The two trees agree on every rsp struct this study uses
except `dpdmux_rsp_get_attr` (§5).

**Corpus method.** A scratch parser walked all 34 captures: 99,114 CMD/RSP pairs. About
270 pairs (0.3%) did not decode to 64 bytes because the tap prints byte `0x5c` unescaped;
they are excluded. The tap always dumps the fixed 64-byte `struct mc_command` buffer. The
captures report firmware 10.39.0 on every `DPMNG_GET_VERSION` (1,764 answers) and these
object API versions: dpni 8.5, dpsw 8.13, dpdmux 6.10, dpmac 4.10, dpseci 5.4, dpbp 3.4,
dpcon 3.3, dpio 4.3, dpmcp 4.1, dprc 6.7.

**Wire frame.** A command and its answer share one 64-byte `struct mc_command`: an 8-byte
header (`src_id`, `flags_hw`, `status`, `flags_sw`, le16 `token`, le16 `cmd_id`) and seven
le64 params, 56 payload bytes (`restool/mc_v10/fsl_mc_cmd.h:39,58-75`).

## 1. Method → command map

Conventions: the root dprc token is held for the whole run (restool opens it once,
`restool/restool.c:1309`). "walk" is restool's parent resolution: a recursive
`dprc.get_obj_count` + `dprc.get_obj`×N scan from the root, opening and closing each child
dprc on the way (`restool/restool.c:355-456`). "rescan" is the sysfs bus rescan, not an MC
command. "Needed verbs" lists what the consumed fields require, not what restool happens to
issue; the last column names restool's extra traffic that no consumed field depends on.
Every restool spawn also pays `dpmng.get_version` + `dprc.open`/`dprc.close` on the root
(`data/dpaa2/invocations.cue:5-9`).

| # | Method (`restool.rs` line) | Kind | MC verbs needed by the portal | hal-encoded | restool issues on top today |
|---|---|---|---|---|---|
| 1 | `observe` (1574) | observation | root `dprc.get_obj_count`, `dprc.get_obj`×N; per dpni: `dpni.open`, `dpni.get_attr`, `dpni.get_prim_mac` (only when `!DPNI_OPT_NO_MAC_FILTER`), `dprc.get_connection`(ep1 dpni.N), `dpni.close`; per dpmac: `dpmac.open`, `dpmac.get_attr`, `dpmac.get_mac_addr`, `dpmac.close` | yes | a walk per `info`; dpni `get_api_version`, `get_link_state`, `get_max_frame_length`, `get_statistics`×(7 + per-TC pages); dpmac `get_api_version`, `get_counter`×28, `dprc.get_connection` |
| 2 | `read_inventory` (1648) | observation | root `get_obj_count`/`get_obj`×N; per dpmac: `dpmac.open`, `dpmac.get_attr`, `dprc.get_connection`(ep1 dpmac.N), `dpmac.close`; mc.global: `dprc.open(0)`, `dprc.get_pool_count`, `dprc.get_pool`×P, `dprc.get_res_count`×P, `dprc.close` | yes | walk, `get_mac_addr`, `get_api_version`, `get_counter`×28 per dpmac |
| 3 | `observe_dpmac` (1739) | observation | `dpmac.open`, `get_attr`, `get_mac_addr`, `get_counter`×28, `close` | yes | walk, `get_api_version`, `dprc.get_connection` |
| 4 | `observe_dpseci` (1775) | observation | `dpseci.open`, `get_attr`, `get_tx_queue`×num_tx, `get_api_version`, `close` — one session | yes, and decoded (the `GetAttributes`/`GetTxQueue` readbacks, `families/dpseci.rs`) | today two sessions: the `info` spawn (walk + the same verbs) and the raw portal read |
| 5 | `create_dpni` (1795) | actuation, 2 verbs | `dpni.create` (root token) → id; `dprc.set_obj_label` (root) | yes | CREATE is fixed at V7, with no version query (`restool/mc_v10/fsl_dpni_cmd.h:60`); walk before set-label. Post-pin, checkout 76e9a62 asks `dpni.get_api_version` to pick V7/V8 (`restool/dpni_commands.c:903-912`) |
| 6 | `create_dpni_in` (1812) | actuation, 3 verbs | `dprc.open(child)`, `dpni.create`, `dprc.set_obj_label`, `dprc.assign{plugged}`, `dprc.close` | yes | as #5, plus the sysfs `in_use` guard on assign |
| 7 | `connect` (1832) | actuation, 2 verbs | root `dprc.assign{plugged}`, root `dprc.connect`; rescan | yes | `in_use` guard |
| 8 | `dprc_connect` (1847) | actuation | `dprc.open(ancestor)` when not root, `dprc.connect`, `close`; rescan | yes | — |
| 9 | `dprc_get_connection` (1858) | observation | root `dprc.get_connection`(ep1 dpni.N) | yes | the whole `dpni info` composite of #1 |
| 10 | `dpni_get_link_state` (1863) | observation | `dpni.open`, `get_link_state`, `close` | yes | the whole `dpni info` composite |
| 11 | `set_mac` (1870) | actuation | `dpni.open`, `get_attr` (the `NO_MAC_FILTER` guard), `set_prim_mac`, `close`; rescan | yes | — |
| 12 | `set_label` (1884) | actuation + read | walk to the dpni's parent, `dprc.set_obj_label` on that parent; rescan | yes | — |
| 13 | `dprc_disconnect` (1901) | actuation | `dprc.open(ancestor)` when not root, `dprc.disconnect`, `close` | yes | — |
| 14 | `destroy` (1912) | actuation + read | walk to parent, `dpni.destroy` on the parent token; rescan | yes | a second walk (`find_obj`), sysfs `in_use` |
| 15 | `observe_containers` (1619) | observation | root `get_obj_count`/`get_obj`×N; per child dprc: `dprc.open(N)`, `dprc.get_attr`, `get_obj_count`, `get_obj`×M, `dprc.close` | yes | a walk per child `dprc info` |
| 16 | `observe_container` (1635) | observation | as #15 for one child | yes | as #15 |
| 17 | `dprc_create` (1917) | actuation | `dprc.open(parent)` when not root, `dprc.create_cont` → child id, `close` | yes | — |
| 18 | `dprc_destroy` (1941) | actuation + read | walk to the child's parent, `dprc.destroy_cont` | yes | sysfs `in_use` |
| 19 | `dprc_assign` (1946) | actuation | `dprc.open(container)`, `dprc.assign`, `close`; a move also scans `get_obj_count`/`get_obj` for the plugged guard | yes | sysfs `in_use` |
| 20 | `dprc_unassign` (1974) | actuation | open parent, child scan for the plugged guard, `dprc.unassign` | yes | sysfs `in_use` |
| 21 | `dprc_set_label` (1985) | actuation + read | walk to the container's parent, `dprc.set_obj_label` | yes | — |
| 22 | `dprc_set_locked` (1995) | actuation + read | walk to the child's parent, `dprc.set_locked` | **no** — `DPRC_SET_LOCKED` is allowlisted but the dprc verb list (`family_verbs!`, `families/dprc.rs`) declares no `SetLocked` | — |
| 23 | `dpbp_create` (2005) | actuation, 3 verbs | `dprc.open(c)`, `dpbp.create` → id, `dprc.assign{plugged}`, `dprc.set_obj_label`, `close` | yes | walk before set-label |
| 24 | `dpmcp_create` (2021) | actuation, 3 verbs | as #23 with `dpmcp.create` (V2) | yes | as #23 |
| 25 | `dpcon_create` (2038) | actuation, 3 verbs | as #23 with `dpcon.create` | yes | as #23 |
| 26 | `dpio_create` (2057) | actuation, 3 verbs | as #23 with `dpio.create` | yes | as #23 |
| 27 | `pool_destroy` (2074) | actuation + read | walk, `<family>.destroy` on the parent token; rescan | yes | second walk, `in_use` |
| 28 | `create_dpseci_in` (2087) | actuation, 3 verbs | as #23 with `dpseci.create` (V3) | yes | as #23 |
| 29 | `destroy_dpseci` (2100) | actuation + read | walk, `dpseci.destroy`, rescan, then `get_obj_count`/`get_obj` in the container (presence check) | yes | second walk, `in_use` |
| 30 | `observe_dpsw` (2120) | observation | `dpsw.open`, `get_attr`; per k < num_ifs: `dprc.get_connection`(ep1 dpsw.N.k), `if_get_taildrop`, `if_get_max_frame_length`, `if_get_counter`×13; `close` | yes | walk, `get_api_version` |
| 31 | `create_dpsw_in` (2130) | actuation, 2 verbs | `dpsw.create` (V3) → id, `dprc.set_obj_label` | yes | walk before set-label |
| 32 | `destroy_dpsw` (2152) | actuation + read | as #29 with `dpsw.destroy` | yes | as #29 |
| 33 | `create_dpdmux_in` (2170) | actuation, 2 verbs | `dpdmux.create` (V4) → id, `dprc.set_obj_label` | yes | CREATE is fixed at V4, with no version query (`restool/mc_v10/fsl_dpdmux_cmd.h:54`). Post-pin, checkout 76e9a62 asks `dpdmux.get_api_version` to pick V4/V5 (`restool/dpdmux_commands.c:639`) |
| 34 | `destroy_dpdmux` (2192) | actuation + read | as #29 with `dpdmux.destroy` | yes | as #29 |
| 35 | `observe_dpdmux` (2211) | observation | container `get_obj` scan (the `plugged` line), `dpdmux.open`, `get_attr` (V2); per k ≤ num_ifs: `dprc.get_connection`(ep1 dpdmux.N.k), `get_max_frame_length`, `if_get_counter`×12 (both skipped for k = 0 when the uplink is unconnected); `close` | yes | `get_api_version` |
| 36 | `connect_switch_port` (2219) | actuation | `dprc.open(ancestor)` when not root, `dprc.connect`(dpsw.N.ifx, peer), `close`; rescan | yes | — |
| 37 | `connect_demux_port` (2239) | actuation | as #36 with dpdmux.N.ifx | yes | — |
| 38 | `observe_pool` (2256) | observation | `dprc.open(c)` when not root, `get_obj_count`, `get_obj`×N, `close` | yes | — |

Tally: 11 observations, 27 actuations. Only 7 actuations are one MC verb at the portal
(#8, #13, #17, #19, #20, #36, #37, ignoring the open/close of a non-root ancestor). Nine
are creates of two or three verbs (#5, #6, #23-#26, #28, #31, #33). Nine need a read
before the write because the verb rides the token of the object's parent container and
the method signature does not name it, or the restool backend ignores the name it gets
(#12, #14, #18, #21, #22, #27, #29, #32, #34). One method's verb has no encode
(#22).

Three facts shape every row:

- `plugged` and the label never come from an object's own verbs. They are bits and strings
  of the parent container's `dprc.get_obj` row (`restool/dprc_commands.c:787-792`,
  `restool/restool.c:480-487`). An observation that reports them needs the container scope.
- `dprc.get_connection` always rides the root token, for objects in any container
  (`restool/dpni_commands.c:642-644`, `restool/dpsw_commands.c:397-401`).
- Creates ride the container's token, never an object token
  (`restool/mc_v10/dpni.c:132-145`).

## 2. Verb → response table

61 verbs. "Cat." marks membership in the 113-verb catalogue. "Consumed" cites the shim
code that reads the field today; a field with no cite does not gate the portal backend.

### 2.1 Session and module-global verbs

| Verb (word) | Cat. | Response (file:line) | Fields | Consumed today |
|---|---|---|---|---|
| `dpmng.get_version` (0x8311) | yes | `dpmng_rsp_get_version`, `fsl_dpmng_cmd.h:48` | revision@0, major@4, minor@8 (le32) | restool's own check; the hal pin assertion decodes it (`core/firmware.rs:15-18,102-106`) |
| `dprc.open` (0x8051) | yes | no params struct; the token is the response **header** (`fsl_mc_cmd.h:122-128`) | le16 token | token held by restool for the spawn |
| `dpni/dpmac/dpseci/dpsw/dpdmux.open` (0x8011, 0x80c1, 0x8091, 0x8021, 0x8061) | yes (5) | as `dprc.open` (`restool/mc_v10/dpni.c:79`) | header token | session only |
| `dprc/dpni/dpmac/dpseci/dpsw/dpdmux.close` (0x8001) | yes (6) | none | status | session only |

### 2.2 dprc reads

| Verb (word) | Cat. | Response (file:line) | Fields | Consumed today |
|---|---|---|---|---|
| `dprc.get_obj_count` (0x1591) | yes | `dprc_rsp_get_obj_count`, `fsl_dprc_cmd.h:152` | obj_count@4 | loop bound of `dprc show` |
| `dprc.get_obj` (0x15a1) | yes | `dprc_rsp_get_obj`, `fsl_dprc_cmd.h:161` (exactly 56 bytes) | id@4, vendor@8, irq_count@10, region_count@11, state@12, version_major@16, version_minor@18, flags@20, type[16]@24, label[16]@40 | type + id + label + `state & PLUGGED` → `DprcRow` (`parse.rs:111-136`); feeds #1, #2, #15, #16, #29, #32, #34, #35, #38 |
| `dprc.get_attr` (0x0041 on a dprc token) | yes | `dprc_rsp_get_attributes`, `fsl_dprc_cmd.h:116` | container_id@0, icid@4, options@8, portal_id@12 | options → four permission bits (`parse.rs:184-204`) |
| `dprc.get_connection` (0x16c1) | yes | `dprc_rsp_get_connection`, `fsl_dprc_cmd.h:266` | ep2_id@24, ep2_interface_id@28, ep2_type[16]@32, state@48 | ep2 type + id (`parse.rs:222-231`, `parse.rs:384-386`, `parse.rs:694-697`); state as dpsw/dpdmux "link state" (`restool.rs:816-817`); state −1 as "none" (`restool.rs:772-775`) |
| `dprc.get_pool_count` (0x16a1) | **no** | `dprc_rsp_get_pool_count`, `fsl_dprc_cmd.h:139` | pool_count@0 | loop bound of `--resources` |
| `dprc.get_pool` (0x1691) | **no** | `dprc_rsp_get_pool`, `fsl_dprc_cmd.h:147` | type[16]@8 | pool name key (`parse.rs:727-742`) |
| `dprc.get_res_count` (0x15b1) | yes | `dprc_rsp_get_res_count`, `fsl_dprc_cmd.h:181` | res_count@0 | pool count → `Ceiling` (`restool.rs:1718-1723`) |

### 2.3 dprc writes, creates, destroys

| Verb (word) | Cat. | Response (file:line) | Fields | Consumed today |
|---|---|---|---|---|
| `dprc.assign` (0x1571), `dprc.unassign` (0x1581), `dprc.connect` (0x1671), `dprc.disconnect` (0x1681), `dprc.destroy_cont` (0x1521), `dprc.set_locked` (0x16b1) | yes (6) | none | status | exit status only |
| `dprc.set_obj_label` (0x1611) | **no** | none | status | exit status only |
| `dprc.create_cont` (0x1512) | yes | `dprc_rsp_create_container`, `fsl_dprc_cmd.h:99` | child_container_id@8, child_portal_addr@16 | child id (`parse.rs:35-39`) |
| `dpni/dpbp/dpcon/dpmcp/dpio/dpseci/dpsw/dpdmux.create` (0x9017, 0x9041, 0x9081, 0x90b2, 0x9031, 0x9093, 0x9023, 0x9064) | yes (8) | `mc_rsp_create`, `fsl_mc_cmd.h:77`, read by `mc_cmd_read_object_id` (`fsl_mc_cmd.h:130-136`) | object_id@0 | created id (`parse.rs:26-28`, `parse.rs:64-72`) |
| `dpni/dpbp/dpcon/dpmcp/dpio/dpseci/dpsw/dpdmux.destroy` (0x9811, 0x9841, 0x9881, 0x98b1, 0x9831, 0x9891, 0x9821, 0x9861) | yes (8) | none | status | exit status; destroy-confirm re-observes (`restool.rs:2103-2112`) |

### 2.4 Object reads and writes

| Verb (word) | Cat. | Response (file:line) | Fields | Consumed today |
|---|---|---|---|---|
| `dpni.get_attr` (0x0046) | yes | `dpni_rsp_get_attr`, `fsl_dpni_cmd.h:118` | options@0, num_queues@4, num_rx_tcs@5, mac_filter_entries@6, num_tx_tcs@7, vlan_filter_entries@8, num_ceetm_ch@9, qos_entries@10, fs_entries@12, num_opr@14, qos_key_size@16, fs_key_size@17, wriop_version@18, num_cgs@20 | every field but wriop_version (`parse.rs:336-370`, `parse.rs:389-394`); restool never prints wriop_version (`restool/dpni_commands.c:927-944`), so the parser's line never matches |
| `dpni.get_link_state` (0x2152) | yes | `dpni_rsp_get_link_state`, `fsl_dpni_cmd.h:161` | flags@4 (up:1), rate@8, options@16 | up (`parse.rs:242-253`) |
| `dpni.get_prim_mac` (0x2251) | yes | `dpni_rsp_get_primary_mac_addr`, `fsl_dpni_cmd.h:144` | mac[6]@2, reversed | mac (`parse.rs:387-388`) |
| `dpni.set_prim_mac` (0x2241) | yes | none | status | exit status |
| `dpmac.get_attr` (0x0041 on a dpmac token) | yes | `dpmac_rsp_get_attributes`, `fsl_dpmac_cmd.h:96` | eth_if@0, link_type@1, id@2, max_rate@4 | eth_if, link_type, max_rate (`parse.rs:678-715`, `parse.rs:629-644`) |
| `dpmac.get_mac_addr` (0x0c51) | yes | `dpmac_rsp_get_mac_addr`, `fsl_dpmac_cmd.h:117` | mac[6]@2, reversed | mac (`parse.rs:690-691`) |
| `dpmac.get_counter` (0x0c41) | **no** | `dpmac_rsp_get_counter`, `fsl_dpmac_cmd.h:107` | counter@8 | 28 name/value rows (`parse.rs:700-713`, `restool.rs:1195-1212`) |
| `dpseci.get_attr` (0x0041 on a dpseci token) | yes | `dpseci_rsp_get_attr`, `fsl_dpseci_cmd.h:107` | id@0, num_tx_queues@8, num_rx_queues@9, options@16 | queue counts (`parse.rs:444-447`); options (the `GetAttributes` readback, `families/dpseci.rs`; `restool.rs:1779-1784`) |
| `dpseci.get_tx_queue` (0x1971) | yes | `dpseci_rsp_get_tx_queue`, `fsl_dpseci_cmd.h:121` | fqid@4, priority@8 | priority (`parse.rs:448-453`) |
| `dpseci.get_api_version` (0xa091) | yes | `dpseci_rsp_get_api_version`, `fsl_dpseci_cmd.h:127` | major@0, minor@2 | portal readout (`restool.rs:1780-1784`) |
| `dpsw.get_attr` (0x0042) | yes | `dpsw_rsp_get_attr`, `fsl_dpsw_cmd.h:142` | num_ifs@0, max_fdbs@2, num_fdbs@3, max_vlans@4, num_vlans@6, max_fdb_entries@8, fdb_aging_time@10, dpsw_id@12, mem_size@16, max_fdb_mc_groups@18, max_meters_per_if@20, component_type@21 (low nibble), repl_cfg@22 (flooding low nibble, broadcast high nibble), options@24 | all but num_vlans, num_fdbs, max_meters_per_if, id (`restool.rs:864-902`) |
| `dpsw.if_get_taildrop` (0x0a91) | **no** | `dpsw_rsp_get_taildrop`, `fsl_dpsw_cmd.h:193` | if_id@4, oal_en@8 (enable:1), units@10, threshold@12 | enabled, units, threshold (`restool.rs:818-823`) |
| `dpsw.if_get_max_frame_length` (0x0451) | **no** | `dpsw_rsp_if_get_max_frame_length`, `fsl_dpsw_cmd.h:222` | frame_length@2 | yes (`restool.rs:824-825`) |
| `dpsw.if_get_counter` (0x0342) | **no** | `dpsw_rsp_if_get_counter`, `fsl_dpsw_cmd.h:213` | counter@8 | 13 rows per interface (`restool.rs:826-833`) |
| `dpdmux.get_attr` (0x0042) | yes | `dpdmux_rsp_get_attr`, `fsl_dpdmux_cmd.h:134` (post-pin: checkout 76e9a62) (V2 layout @tag `fsl_dpdmux_cmd.h:128`) | method@0, manip@1, num_ifs@2, mem_size@4, default_if@6, id@16, options@24; checkout-only: custom_key_size@20, max_dmat_entries@32, max_mc_groups@34, max_vlan_ids@36 | all present fields (`restool.rs:1004-1041`); the V3/V4 lines never print on the board (§5) |
| `dpdmux.get_max_frame_length` (0x0a21) | **no** | `dpdmux_rsp_get_max_frame_len`, `fsl_dpdmux_cmd.h:152` | max_len@0 | yes (`restool.rs:824-825` via the shared `IfAccum`) |
| `dpdmux.if_get_counter` (0x0b21) | **no** | `dpdmux_rsp_if_get_counter`, `fsl_dpdmux_cmd.h:82` | counter@8 | 12 rows per interface (`restool.rs:1069`) |

Verbs restool issues inside these composites that no consumed field depends on, so they
do not gate the portal: `dpni.get_api_version`, `dpni.get_max_frame_length`,
`dpni.get_statistics`, `dpmac/dpsw/dpdmux.get_api_version`, and the irq reads behind
`--verbose`. `dprc.get_res_ids` is harness-only (`dprc list`).

Coverage: 52 of the 61 verbs are catalogued; 9 are consumed but absent from the catalogue
and from `invocations.cue` (`dprc.set_obj_label`, `dprc.get_pool_count`, `dprc.get_pool`,
`dpmac.get_counter`, `dpsw.if_get_taildrop`, `dpsw.if_get_max_frame_length`,
`dpsw.if_get_counter`, `dpdmux.get_max_frame_length`, `dpdmux.if_get_counter`). 60 of
61 are hal-encoded (all but `dprc.set_locked`). 16 are hal-decoded today: the version
query, the 12 open/close words through `Handle` (`core/handle.rs:100-146`), and the three
dpseci reads (now the dpseci verb readbacks, `families/dpseci.rs`).

## 3. Pattern classification

Each verb gets one primary class, chosen by the hardest thing its decode must do
(transform-laden > string-bearing > bitfield-bearing > iterative > fixed POD >
status-only). Secondary traits ride as tags.

| Class | Count | Verbs (tags) | McControl methods it gates |
|---|---|---|---|
| status-only | 28 | 6 opens (header token), 6 closes, 7 dprc writes (`assign`, `unassign`, `set_obj_label`, `set_locked`, `connect`, `disconnect`, `destroy_cont`), 8 destroys, `dpni.set_prim_mac` (encode-side MAC reversal) | all 27 actuations; every session |
| fixed-offset POD | 19 | `dpmng.get_version`, `dprc.get_obj_count`, `dprc.get_attr`, `dprc.get_pool_count`, `dprc.get_res_count`, `dprc.create_cont`, 8 creates (object_id), `dpni.get_attr`, `dpmac.get_attr` (enum bytes), `dpseci.get_attr`, `dpseci.get_api_version`, `dpdmux.get_attr` (version-gated content) | #1, #2, #3, #4, #5, #6, #15, #16, #17, #23-#26, #28, #31, #33, #35 |
| iterative (count + per-index) | 3 | `dpseci.get_tx_queue` (count = num_tx), `dpsw.if_get_max_frame_length` and `dpdmux.get_max_frame_length` (count = num_ifs) | #4, #30, #35 |
| bitfield-bearing | 3 | `dpni.get_link_state` (up:1, `fsl_dpni_cmd.h:158-159`), `dpsw.get_attr` (nibbles, `fsl_dpsw_cmd.h:84-91`), `dpsw.if_get_taildrop` (enable:1, `fsl_dpsw_cmd.h:118-119`; iterative) | #10, #30 |
| string-bearing | 2 | `dprc.get_obj` (type/label; `state` bitmask; iterative by index), `dprc.get_pool` (type; iterative) | #1, #2, #15, #16, #29, #32, #34, #35, #38, and every walk (#12, #14, #18, #21, #22, #27) |
| transform-laden | 6 | see list below | #1, #2, #3, #9, #30, #35 |

The six transform-laden verbs, with the function bodies that hold the semantics:

1. `dprc.get_connection`: `state` is a le32 read into a signed `int`, and −1 means "not
   connected" (`restool/mc_v10/dprc.c:877-882`; restool tests `state == -1` at
   `restool/dpni_commands.c:647`). The interface id prints only for dpsw/dpdmux peers; any
   other peer with `if_id != 0` prints no `endpoint:` text at all
   (`restool/dpni_commands.c:650-658`). The same `state` is what the shim reads as the
   dpsw/dpdmux interface "link state", with −1 printed as `n/a`
   (`restool/dpsw_commands.c:403-422`, `restool/dpdmux_commands.c:342-364`).
2. `dpni.get_prim_mac`: bytes reversed, `mac_addr[5 - i] = rsp->mac_addr[i]`
   (`restool/mc_v10/dpni.c:394-395`), the mirror of the hal's encode reversal
   (`families/dpni.rs:92-97`). restool issues it only when `DPNI_OPT_NO_MAC_FILTER` is clear
   (`restool/dpni_commands.c:906-919`).
3. `dpmac.get_mac_addr`: the same reversal (`restool/mc_v10/dpmac.c:416-417`).
4. `dpmac.get_counter`: the counter ids, their order, and their row names live in
   `restool/dpmac_commands.c:276-309`; at the pin the loop returns on the first refused
   counter (`restool/dpmac_commands.c:318-331`). Post-pin, checkout 76e9a62 skips a refused
   counter silently (`restool/dpmac_commands.c:351-363`). The board binary asks for exactly 28 ids in the
   order 18, 26, 20, 9, 19, 17, 16, 0-8, 10, 12, 13, 15, 27, 24, 22, 23, 25, 11, 14, 21
   (corpus: 556 sequences, all 28 long), matching the 28-entry table @tag.
5. `dpsw.if_get_counter`: ids `DPSW_CNT_ING_FRAME..DPSW_CNT_ING_NO_BUFFER_DISCARD` and names
   from `restool/dpsw_commands.c:85,461-473`; the first error aborts the rest of the
   interface walk (`restool/dpsw_commands.c:467-468`), the truncation DPSW-I7 guards.
6. `dpdmux.if_get_counter`: names from `restool/dpdmux_commands.c:301`; the return value is
   ignored and the same `count` variable is reused, so a refused counter prints the previous
   counter's value (`restool/dpdmux_commands.c:377-381`). That is a silent wrong value, not a
   gap, and the shim reads it as `Known`.

Print-side quirks the shim inverts disappear at the portal, because the portal decodes raw
values: the `DPSW_BRODCAST_PER_FDB` typo (`restool/dpsw_commands.c:618-619`, inverted at
`restool.rs:759-766`), the component-type collapse (every non-C_VLAN value prints as
S_VLAN, `restool/dpsw_commands.c:612-614`), and the `assert(false)` aborts on out-of-enum
dpmac and dpdmux values (`restool/dpmac_commands.c:222-223,268-269`,
`restool/dpdmux_commands.c:420-422,433-435`).

## 4. Protocol shapes

### 4.1 One frame per exchange, no continuation

No response spans more than one 64-byte frame, and nothing marks a continuation. The
evidence:

- The ioctl is `_IOWR('R', 0xE0, struct mc_command)`, a fixed 64-byte transfer
  (`restool/common/fsl_mc_ioctl.h:47`; `core/portal.rs:35`).
- The kernel copies back exactly `MC_CMD_NUM_OF_PARAMS` (7) params
  (`linux/drivers/bus/fsl-mc/mc-sys.c:138-145`).
- The header has no sequence or continuation field (`restool/mc_v10/fsl_mc_cmd.h:58-70`).
- The largest rsp struct, `dprc_rsp_get_obj`, is exactly 56 bytes; strings cap at 16 bytes.
- In the corpus every successful answer is 64 bytes, and per (family, word) the highest
  nonzero payload byte always falls inside its rsp struct: `dprc.get_obj` 49 (label bytes),
  `dprc.get_connection` 51 (state), `dpio.get_attr` 35 of 36, `dpni.get_statistics` 41 of
  56, `dpdmux.get_attr` 24 (options; nothing at 32+).

Multi-command data exists only at the semantic level: index iteration (`GET_OBJ`,
`GET_POOL`), cursor iteration (`GET_RES_IDS`), page selection (`dpni.get_statistics`),
and one command per counter.

### 4.2 Iteration and pagination

| Shape | Verbs | How it works | Gates a method? |
|---|---|---|---|
| count + index | `dprc.get_obj_count` → `dprc.get_obj`(i); `get_pool_count` → `get_pool`(i) | the index is a u32 in params 0 (`fsl_dprc_cmd.h:143-145,157-159`); there is no snapshot, so a mutation between the count and the reads shifts indexes | yes: #1, #2, #15, #16, #35, #38, every walk |
| attribute count + per-index | `dpseci.get_tx_queue`(q < num_tx); `dpsw.if_*`(k < num_ifs); `dpdmux` per-interface verbs (k ≤ num_ifs, the uplink is interface 0, `restool/dpdmux_commands.c:560`) | the bound comes from `get_attr` in the same session | yes: #4, #30, #35 |
| fixed id list | `dpmac.get_counter` (28), `dpsw.if_get_counter` (13 per interface), `dpdmux.if_get_counter` (12 per interface) | one command per counter, no bulk read; the corpus holds 15,567 dpmac counter commands | yes: #3, #30, #35 |
| cursor | `dprc.get_res_ids` | the command carries back the previous answer's `iter_status` (6 low bits at byte 5 bits 2-7, 1 high bit at byte 6 bit 0), `base_id`, `last_id` (`fsl_dprc_cmd.h:185-208`; `restool/mc_v10/dprc.c:611-631`; loop at `restool/dprc_commands.c:628-652`) | no: harness `dprc list` only |
| page + param | `dpni.get_statistics` pages 0-6 (`restool/dpni_commands.c:946-971`) | `param` is a u8 on the wire (`fsl_dpni_cmd.h:149-152`) while restool builds a u16 `(ch << 8) \| tc`, so the channel byte is dropped (`restool/mc_v10/dpni.c:305,319`); on the board page 5 is always refused and page 4 in 33 of 45 reads | no: unconsumed |

The composite most sensitive to these shapes is `observe_dpsw`:

```mermaid
sequenceDiagram
    participant B as portal backend
    participant MC as MC (/dev/dprc.N)
    B->>MC: dpsw.open(N)
    MC-->>B: header token T
    B->>MC: dpsw.get_attr [T]
    MC-->>B: num_ifs, options, nibbles
    loop k in 0..num_ifs
        B->>MC: dprc.get_connection(dpsw.N.k) [root token]
        MC-->>B: ep2 type/id/if_id, state (-1 = none)
        B->>MC: dpsw.if_get_taildrop(k) [T]
        B->>MC: dpsw.if_get_max_frame_length(k) [T]
        loop 13 counters
            B->>MC: dpsw.if_get_counter(k, c) [T]
        end
    end
    B->>MC: close [T]
```

### 4.3 Token lifetimes

- A token is the le16 header field of the OPEN answer, not a payload field
  (`restool/mc_v10/fsl_mc_cmd.h:122-128`). The kernel checks token presence against each
  allowlist row and refuses a mismatch with `-EACCES`
  (`linux/drivers/bus/fsl-mc/fsl-mc-uapi.c:420-425`).
- Three lifetimes nest. The root dprc token lives for the whole run. A child dprc token
  lives for one walk step or one scoped scan (`restool/restool.c:416-432`). An object
  token lives for one composite read (open → reads → close). `*_get_api_version` uses token 0
  and may sit anywhere inside a session.
- A composite read can mix tokens: `observe_dpsw` and `observe_dpdmux` interleave the
  object token with root-token `dprc.get_connection` calls.
- restool leaks on error paths: `dpni info` returns without closing when
  `get_max_frame_length` fails (`restool/dpni_commands.c:921-924`). The hal's `Handle` makes
  a leak visible instead (`core/handle.rs:151-161`).
- Destroys and `set_obj_label` ride the token of the object's parent container, which
  restool finds with a walk:

```mermaid
flowchart TD
    A[actuation names only the object] --> B[root dprc.get_obj_count / get_obj by index]
    B --> C{row is the target?}
    C -- yes --> F[parent found]
    C -- "row is a dprc" --> D[dprc.open child, recurse, dprc.close]
    D --> C
    C -- no --> B
    F --> G{parent is root?}
    G -- yes --> H[issue on root token]
    G -- no --> I[dprc.open parent, issue, dprc.close]
```

The flib documents the creator's token for destroys ("the parent container that created
the object (not the one that currently owns the object)", `restool/mc_v10/dpsw.c:178-184`),
but restool issues on the current parent (`restool/dpsw_commands.c:1273-1283`) and, in a
child container, overwrites the destroy error with the `dprc_close` result
(`restool/dpsw_commands.c:1293-1295`). That is the silent-destroy behaviour the shim's
re-observation guards.

### 4.4 Answers outside the payload

- **Refusals carry no frame.** When the MC answers with a non-OK status, the kernel returns
  an errno and never copies the answer back: `mc_read_response` stops before the params on
  a non-OK status (`linux/drivers/bus/fsl-mc/mc-sys.c:134-135`), `mc_send_command` turns the
  status into an errno (`mc-sys.c:275-285`, table at `mc-sys.c:46-66`), and the uapi skips
  `copy_to_user` (`fsl-mc-uapi.c:466-471`). The corpus shows it: 78 `dpni.get_statistics`
  answers return `ret=-6` with the user buffer's status byte still `READY` (0x1). restool
  maps errno back to a status (`restool/restool.c:298-326`).
- **The errno map collides with kernel refusals.** `-EACCES` is both an allowlist refusal
  (`fsl-mc-uapi.c:400,413,424`) and MC `AUTH_ERR`; `-EPERM` is both the `CAP_NET_ADMIN` gate
  and `NO_PRIVILEGE`; `-EBUSY` and `-ETIMEDOUT` are both kernel portal states and MC
  statuses. The hal's `TransportRefusal` reads `EACCES` as `WhitelistDenied` and
  `EBUSY` as `Busy` (`core/portal.rs:85-95`), and the MC-status split a `Handle` applies
  to an answered frame (`core/handle.rs:151-157`) cannot fire through `/dev/dprc.N`.
- **Undeclared bytes are not zero.** The portal is shared memory: the MC writes only its
  response fields, and every other byte keeps the command's value. Status-only writes
  answer with the command params verbatim (`dprc.assign`, `dprc.connect`,
  `dprc.set_obj_label` in the corpus). Creates overwrite only params word 0 with the
  object id; `dpni.create` keeps its other config bytes. Reads overwrite their declared
  region including pads. Response header byte 0 (`src_id`) is nonzero on every answer.
  Decoding by declared offsets is unaffected; byte-exact response fixtures and differential
  diffs must mask these bytes.
- restool sends uninitialised bytes after the NUL in label and type fields (the corpus
  shows environment text such as `SUDO_GID=` in `dprc.set_obj_label` commands). The MC
  normalises them: no `dprc.get_obj` label carries bytes past its NUL (corpus: 0 of 67,546).

## 5. Version dependence

| Verb | Versions in play | At the pin (10.39.0, board restool @tag) | Collapses? |
|---|---|---|---|
| `dpdmux.get_attr` | V2/V3/V4 share one checkout struct (`fsl_dpdmux_cmd.h:61-63,134` (post-pin: checkout 76e9a62)); the checkout picks V3 at API ≥ 6.9 and V4 at ≥ 6.11 (`restool/dpdmux_commands.c:372-386,423` (post-pin: checkout 76e9a62)) and prints the extra fields only when gated (`:454-461`, post-pin) | the board binary issues V2 before it asks the API version (corpus: `8061 → 0042 → a061`; `dpdmux_commands.c:537,547` @tag), and the @tag struct has `pad2` at 20 and nothing past `options` (`fsl_dpdmux_cmd.h:128` @tag). V2 answers are zero from byte 25 on, though the board dpdmux was created with 64 DMAT entries | yes, to V2. The checkout's V3 choice at the board's API 6.10 would be a new command the board never issued |
| `dpni.get_statistics` | V3 only (`fsl_dpni_cmd.h:66`); seven pages with page-specific meaning (`fsl_dpni.h:327`) | pages 4/5 refused by configuration, not version | unconsumed |
| `dpmac.get_counter` | one word; the id set grows with firmware (62 ids in the checkout, 28 @tag) | the board asks for 28, all answered | yes: 28 ids |
| `dpni.create`, `dpdmux.create` | CREATE V7/V8 at API 8.6 (`restool/dpni_commands.c:903-912` (post-pin: checkout 76e9a62)); V4/V5 at 6.11 | V7 (API 8.5) and V4 (API 6.10); the answer is `mc_rsp_create` either way | yes; encode-side only |
| GET_ATTR elsewhere | dprc V1, dpni V6, dpsw V2, dpmcp V2, dpseci V1, dpmac V1, one layout each | as in the hal sums (`families/*.rs`) | yes |

The single pin collapses all response variance to one layout per verb. One residue is real:
the layout oracle is the pinned tag, not the checkout, and the behaviour oracle is the board
capture. `dprc.get_obj` also reports each object's API version (`version_major/minor` at
16/18), so the portal can gate by version without a `GET_API_VERSION` round trip if a second
firmware ever arrives.

`dprc.get_obj` `state` carries a bit the header does not define. `fsl_dprc.h:239-241`
names only `OPEN` (0x1) and `PLUGGED` (0x2), but the corpus shows 0x4 set on dpbp, dpcon,
dpio, dpni, dpseci and dpdmux rows (values 6 and 7; never on dpmac or dpmcp). Its meaning
is unverified. One hypothesis worth a board probe: it is the driver-draw signal
pool-objects design D10 says `dprc show` lacks.

## 6. Verdict on M1

> M1: every observation decomposes into single-frame request→response exchanges; each
> response is a fixed-layout 56-byte payload fully described by its mc_v10 rsp struct at
> the pinned firmware; decode is a per-verb pure function mirroring the sealed
> `FamilyCommand` encode sums; transform-laden verbs are the only hand semantics.

**Where it holds.** At the wire, M1 is right. Every exchange the 38 methods need is one
64-byte frame with a fixed layout of at most 56 bytes and no continuation (§4.1). At the pin
each verb has one layout (§5). 55 of 61 verbs decode as plain functions of declared offsets,
and the rest are the six transform-laden verbs (§3). The existing precedents already have
this shape: the dpseci verb decodes (`families/dpseci.rs`), the version decode
(`core/firmware.rs:102-106`), the per-family `api_version` helpers
(`families/dpsw.rs:34-42`), and `Handle::open` (`core/handle.rs:100-110`).

**Where it cracks.**

1. **The error channel is not in the frame.** An MC refusal comes back as an ioctl errno
   with no frame. Decoding status means decoding errno, and the errno map collides with
   kernel-side refusals (§4.4). M1's "response" covers only success.
2. **One datum lives in the header.** The OPEN token is a header field
   (`fsl_mc_cmd.h:122-128`), outside the 56-byte payload.
3. **"Fully described" fails byte-wise and bit-wise.** Undeclared bytes echo the command
   (§4.4). `dprc.get_obj` `state` carries the undocumented 0x4 bit (§5), so a decode must
   keep unknown bits instead of rejecting them.
4. **The pinned struct must come from the pinned tree.** The checkout is 45 commits past
   the IR pin and the board binary. `dpdmux_rsp_get_attr` differs between them, and the
   counter tables and call order differ too (§0, §5). Several shim and hal cites point into
   the checkout (for example `mc.rs:714-715` cites `dpdmux_commands.c:420-422,433-435`,
   which are checkout lines).
5. **Observations are composites, and some fields are not the object's.** Every observation
   but #9 is a multi-command, multi-token sequence with count-driven loops (§1, §4.2).
   `plugged` and labels come from the parent container's `GET_OBJ`, which needs the
   container scope (§1).
6. **Actuations are not one verb.** Creates are two or three verbs. Nine actuations need a
   parent-resolution read because their signatures do not carry the container token the
   verb rides (§1, §4.3). restool's client guards (sysfs `in_use`, the plugged-move pre-read,
   the `NO_MAC_FILTER` pre-read at `restool/dpni_commands.c:2031-2041`) are hand semantics
   that live in restool bodies, not in any rsp struct.
7. **Hand semantics go beyond the transform list.** Version gating rules
   (`restool/dpdmux_commands.c:454-461` (post-pin: checkout 76e9a62)), the dpdmux uplink-skip rule
   (`restool/dpdmux_commands.c:345-347`), and the counter vocabularies are function-body
   semantics too. The typed returns also carry restool tokens (the taildrop `units` string,
   the dpdmux `manip` string, `DpdmuxDetail` doc at `mc.rs:195`), so the portal must
   synthesize those tokens or the types must change.
8. **Some typed returns lose what the frame carries.** `dprc_get_connection` returns an
   `ObjectRef` with no interface id. restool prints a switch peer as `dpsw.N.M`, which
   `parse_family_num` (`parse.rs:209-214`) rejects, so today a dpni wired to a dpsw or
   dpdmux port reads as disconnected. The portal decode has `ep2_interface_id`, but the
   contract cannot return it.

**Summary.** M1 holds for the wire format: one frame per exchange, a fixed layout per verb
at the pin, and pure per-verb decodes, with six transform-laden verbs. It does not hold as a
model of the backend. Refusals arrive as colliding errnos with no frame, the token sits in
the header, undeclared bytes echo the command, observations and most actuations are
multi-verb composites that need container resolution, and the pinned layouts must be read
from the board's restool tag, not the drifted checkout.
