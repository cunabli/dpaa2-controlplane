# dpdmux-typestate — the shared uplink becomes a typed, steering-owned construct

## Why

The dpdmux is the L2 demultiplexer that lets one dpmac feed a kernel dpni
and a VPP dpni at once — the kernel/VPP port-sharing topology ROADMAP #12
exists for — yet the family today is only a baseline document: no model,
no typestates, no intent construct. The baseline shows why typing it is
the pitch made concrete: the create-time `method` is a regime law (each
runtime steering owner can operate only some methods, and restool can
operate none), the vendor recipe (`ls-addmux`) cannot succeed on the
pinned MC at all (the custom-key-size V5 gate, DPDMUX-I6), and the one
edge the firmware accepts beyond the documented topology is
un-disconnectable (V-DPDMUX-2, ADR-0009). #12 is the second tile of the
locked #11 → #12 → #10 order (ADR-0004 §8): it freezes the dpdmux slice
of the `McControl` surface before the portal implements it, its witnesses
on the stock reference pair are final, and its sittings bank #10 encode
fixtures through the capture tap.

## What Changes

- **Opener — the ckx lift** (bead `dpaa2-controlplane-ckx`, reparented
  under this epic): the wire disruption-class law moves onto the api plan
  surface (`WirePlan` carries its class; `render.rs` stops hardcoding
  `Class` per arm) and the link end-census judgment lifts out of
  `engine.rs` into `dpaa2-api`, so this change's two new edge rows land
  table-driven, never as a third hand-spelled copy.
- `models/families/dpdmux.qnt` + structurally isomorphic
  `crates/dpaa2-api/src/families/dpdmux.rs` (ADR-0002) carry the family:
  the **full steering-owner/method matrix as type law** (DPDMUX-I1:
  kernel-evb ∈ {NONE, MAC, C_VLAN, C_VLAN_MAC}, DPDK-flow ∈ {CUSTOM},
  restool ∈ ∅ — a topology whose steering owner cannot operate the
  created method is refused at compile); create ≠ manage (DPDMUX-I2);
  bind-resets-object with the resetable skip-mask as carried mutable
  state (DPDMUX-I3); `default_if` the sole mutable attribute, all other
  cfg drift refused, never repaired (DPDMUX-I4); the vendor recipe is not
  an oracle (DPDMUX-I6); exit-code truth gaps converge by read-back only
  (DPDMUX-I7). **Kernel-evb is the only witnessed convergence target**;
  DPDK-CUSTOM steering is typed but unwitnessed, a named unknown riding
  the #10/#13 consumer-rig machinery (no `flow_destroy`, single-flow —
  witnessing it would be dead code, dpsw design-D6 law).
- The ADR-0022 edge-kind table fills its two dpdmux rows:
  `dpdmux.N.0 ↔ dpmac` (uplink — reification policy set by this change's
  board verdict: severed-witness vs destroy-only) and
  `dpni ↔ dpdmux.N.M` (downlink — **destroy-only**, the V-DPDMUX-2
  un-disconnectable verdict, ADR-0009). Typed law: the uplink accepts
  dpmac only, downlinks accept dpni only — refused at compile even where
  the pinned 10.39 would accept, because what it accepts there it cannot
  undo.
- **dpmac typestate amendments, MBT-carried** (model + crate + twins +
  re-frozen traces, never display-face only): the peer alphabet grows a
  mux-fed variant — `peer_observation_from_root`'s `Option<&ObservedDpni>`
  cannot represent a `dpdmux.N.0` peer, and `CarrierSource` gains the
  evb-uplink-netdev carrier route (DPMAC-I6 amendment); MAC inheritance
  (DPMAC-I2, ADR-0001 C2) is scoped to the direct dpni↔dpmac edge —
  downlink dpnis do not inherit, and their intent MAC derivation gets its
  own rule.
- The intent vocabulary gains the **shared-uplink construct** (ADR-0013
  amendment): two knobs only — the steering owner and the consumer list
  (+ uplink ref). VEB pinned (`BRIDGE_EN`); VEPA out of scope with a
  named trigger. Derivation with rule provenance: `num_ifs` = consumer
  count, uplink = interface 0, `default_if` = 0, `manip` NONE, method
  from the matrix, `custom_key_size` never sent (the V5 gate), `max_*`
  left to MC defaults; companion 1 dpmcp in the dpdmux's own container
  (ls-addmux's root-container dpmcp is a defect, not an oracle).
- `crates/dpaa2-mc` drives create / destroy / info with honest-unknown
  parsing; it never drives what SIGABRTs restool (S_VLAN method, unknown
  manip); the child-container destroy exit-0 gap converges by read-back.
- `dpaa2ctl status --detail` gains the read-only demux row: per-interface
  endpoint, link, counters — display-only, never gating convergence.
- **#15 incorporation (the standing DoD)**: the dispatch row flips
  `Unimplemented → Execute`; admission rows land — kernel-bound dpdmux
  draws 1 dpmcp (DPDMUX-I5), DPDK-claimed draws zero; the discovery
  sitting reads the `mc.global --resources` delta across the create
  (V-DPCON-2 pattern) — a proven row joins the global budget, a zero
  delta is banked as the verdict.
- **Board program: two sittings, capture tap verbatim on both**
  (ADR-0004 §8). Discovery settles the two V-DPDMUX-2 deferred controls
  (dpmac uplink disconnect — sets the uplink row's policy; downlink
  accept with populated uplink), unknown 1 (V4-CREATE pad acceptance on
  10.39), unknown 2 (evb probe-reset vs stored skip flags — DPDMUX-I3's
  composition), and the global-ledger delta. The witness sitting
  converges the shared-uplink topology structurally: create, dpmac.7
  uplink (flagged, ADR-0003 matrix; dpmac.3 total-deny), one kernel dpni
  + one VFIO-child dpni downlink via the phase-9 cross-dprc machinery,
  evb bind, idempotence, typed teardown. **No traffic leg** — the same
  deferral and named trigger as dpsw (finding-49 kernel refresh; the #15
  occupancy guard).
  [superseded: discovery carried no unknown-2 probe — unknown 2 is
  CANNOT on this transport; the conservative DPDMUX-I3 facet stands with
  the ioctl-portal trigger, design D8 (dpdmux-typestate)]
- **The design carries a mandatory kernel-sync witnessability register**
  (process rule from the dpsw review cycle, bd memory
  `kernel-sync-witnessability-in-design`): per knob, what the pinned rig
  CAN and CANNOT observe through the staging `dpaa2-evb` driver — probe
  can return 0 after self-teardown and a portal-exhaustion defer is
  silent, so "bound" itself is a careful read; the uplink netdev carrier
  is observable; downlink link-state sync is classified testable-or-not
  BEFORE any sitting is scheduled. Every unobservable lands as a typed
  honest-unknown in the model, never an assumed verdict.
- **Out of scope, re-anchored loud**: runtime demux tables (L2 rules,
  custom classification — consumer-owned, ADR-0004 §8), taildrop /
  errors-behavior / max-frame updates and the `default_if` setter (no
  in-corpus caller — the design-D6 dead-code law), VEPA, S_VLAN method
  and non-NONE manip (SIGABRT hazards, unknown MC behavior), soft-parser
  profiles (unknown 5), `mem_size` semantics (unknown 4), DMAT capacity
  rows (unknown 7), DPDK-CUSTOM witnessing (rides #10/#13), any DPL/ASIC
  work. Baseline unknowns 3–5 and 7 stay parked unless a sitting answers
  one for free.

## Capabilities

### New Capabilities

None — the dpdmux surface lands inside the existing capability surfaces.

### Modified Capabilities

- `formal-models`: the dpdmux family module carries the steering-owner
  matrix, the resetable-mask state, and the immutability law as
  invariants; the two dpdmux edge rows join `core/connect.qnt`; the
  dpmac peer alphabet and MAC-inheritance scope amendments land in
  `families/dpmac.qnt`; traces frozen/re-frozen.
- `intent-compiler`: the shared-uplink construct joins the accepted
  vocabulary (ADR-0013 amendment) with its derivation and refusal rules
  (wrong steering-owner/method pairings unrepresentable; downlink MAC
  rule scoped away from inherit).
- `topology-config`: the northbound schema parses the shared-uplink
  construct into the backend-neutral model.
- `reconciler`: dpdmux typestates, the shared-uplink plan surface, the
  two edge rows with their reification policy (downlink destroy-only),
  companion placement, the census judgment, and the lifted wire-class /
  end-census seam (the ckx opener) join the plan.
- `mc-backend`: the restool shim drives and parses the three dpdmux
  verbs with typed honest-unknown observation faces and the SIGABRT
  avoidance law.
- `provisioning-cli`: the read-only demux detail row.
- `mbt-harness`: MBT conformance twins for the dpdmux typestates, the
  edge laws, and the amended dpmac alphabet; discovery + witness suite
  generation inside the safety envelope; the capture tap in the suite
  preamble.
- `system-integration`: the end-to-end witness — one shared-uplink
  intent converges to an evb-bound demux with companions, a dpmac
  uplink, and kernel + VFIO-child dpni downlinks, read back typed.
- `orchestration-model`: the dpdmux dispatch row flips
  `Unimplemented → Execute`; the family joins the convergence pass
  (the #15 standing DoD).
- `capacity-census`: the dpdmux admission rows — 1 dpmcp on kernel
  bind, zero on DPDK claim — and the global-ledger delta verdict
  (proven row or banked zero).

## Impact

- Crates: `dpaa2-api` (family module, plan surface, census, the ckx
  lift, dpmac alphabet amendments), `dpaa2-config` (construct parse),
  `dpaa2-mc` (verb drive + parse), `dpaa2-tools` (detail row; render
  stops hardcoding wire class), `dpaa2-verify` (twins, suites, capture
  tap).
- Models: `families/dpdmux.qnt` (new), `families/dpmac.qnt` (peer
  alphabet, inheritance scope), `core/connect.qnt` edge rows,
  orchestration model rows, frozen traces, COVERAGE rows (DPDMUX-I1…I8
  dispositions).
- Docs: `docs/baseline/dpdmux.md` amendments from the sittings
  (unknowns #1/#2 answers, the two deferred controls), ADR-0013
  vocabulary amendment, ADR-0022 table rows, ADR-0001 C2 scoping,
  ROADMAP row #12.
- Beads: `dpaa2-controlplane-ckx` reparented under this epic as task 1.
- No new dependencies; no persisted state; restool remains the executor
  and oracle (ADR-0004 §1); no kernel change (ADR-0004 §8).
