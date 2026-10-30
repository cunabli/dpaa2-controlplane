# Design

## Context

See proposal.md — Why. The design-shaping facts from
`docs/baseline/dpdmux.md` and the dpsw-typestate D8 inheritance frame:

- The create-time `method` is a regime law: kernel `dpaa2-evb` operates
  {NONE, MAC, C_VLAN, C_VLAN_MAC}, DPDK's flow API operates {CUSTOM}
  (no `flow_destroy`, process-global single-flow), restool operates
  nothing (DPDMUX-I1/I2). No single method serves both regimes.
- The kernel driver is a **staging prototype** with real probe bugs:
  probe can return 0 after tearing itself down, a portal-exhaustion
  defer is silent, and error paths carry a double-free. "Bound" is a
  careful read, not an exit code.
- restool's dpdmux surface is 4 verbs (create/destroy/info) of a ~35
  function flib; no runtime verb — including no `set_resetable`, no
  rule writes, no `default_if` setter — is reachable from the stock
  oracle (ADR-0004 §1 keeps restool the executor and oracle).
- V-DPDMUX-2 (final): a dpni accepted on either interface is
  un-disconnectable from every end; the model's `legalPorts` stays
  ahead of the firmware (ADR-0009). Two controls were deferred to this
  change: the dpmac uplink disconnect, and the downlink accept with a
  populated uplink.
- The locked #11 → #12 → #10 order (ADR-0004 §8): this change freezes
  the dpdmux `McControl` slice; sittings bank #10 encode fixtures via
  the capture tap; witnesses on the stock reference pair are final.
- The ckx seam (bead `dpaa2-controlplane-ckx`): the wire
  disruption-class law and the link end-census judgment still live in
  the shell; this change's two edge rows are the multiplier the bead
  predicted.

## Goals / Non-Goals

**Goals:**

- The shared-uplink topology typed end to end: matrix law, edge rows,
  derivation, census, admission rows — with kernel-evb the witnessed
  convergence target.
- Every kernel-sync observable classified CAN/CANNOT **before** sittings
  are scheduled (D8); every CANNOT lands as a typed honest-unknown with
  a named trigger.
- The dpmac amendments MBT-carried: model + crate + twins + traces, so
  the mux-fed alphabet is testable, not cosmetic.

**Non-Goals:**

- No runtime demux table management (rules, custom cls, taildrop,
  errors-behavior, max-frame, `default_if` setter) — consumer-owned or
  caller-less (design-D6 dead-code law, inherited).
- No DPDK-CUSTOM witnessing, no VEPA, no S_VLAN/manip, no soft-parser,
  no `mem_size` probing, no DMAT capacity rows, no DPL/ASIC work.
- No new orchestration mechanism: #15 incorporation is rows and pass
  only.

## Decisions

- **D1 — the ckx lift opens the change.** `WirePlan` carries its
  disruption class and the link end-census judgment moves to
  `dpaa2-api` beside `plan_wire`, before any dpdmux row lands.
  Alternative — hand-spell the two new rows in the shell and lift later
  — rejected: that is the third copy the bead exists to prevent, and
  the lift is strictly smaller before the rows multiply.
- **D2 — full matrix typed, kernel-evb witnessed.** Both steering
  owners are representable (the matrix is the law, DPDMUX-I1); only the
  kernel-evb path is a witnessed convergence target. Alternative —
  model dpdmux as DPDK-steered only (the D8 sketch's mirror image) —
  rejected: the sharing topology needs only dpni consumers per regime,
  the DPDK flow path cannot witness teardown (no `flow_destroy`), and
  evb is in the pinned kernel config. The DPDK-CUSTOM face stays typed
  with an unwitnessed anchor riding #10/#13.
- **D3 — edge rows conservative-first.** The downlink row is
  destroy-only by type (V-DPDMUX-2 final). The uplink row *starts*
  destroy-only and is upgraded to the severed-witness class in-change
  only on a clean disconnect verdict from discovery. Alternative —
  assume the dpni↔dpmac severed-witness law transfers — rejected: the
  one board fact we have for this family is that its edges do not come
  apart; conservative is the only defensible default (ADR-0009).
- **D4 — the dpmac amendments are MBT-carried.** The mux-fed peer
  variant and the inheritance scoping land in `dpmac.qnt` AND
  `families/dpmac.rs`, twin-bound, standing corpus replaying green.
  Alternative — handle the mux-fed port at the display face only —
  rejected by directive: a typestate the model cannot represent is
  exactly the class of gap MBT exists to catch, and the arbitration
  judgment would silently misread a mux-fed port as `NoPeer`.
- **D5 — two knobs, VEB pinned.** Steering owner + consumer list;
  everything else derivation with provenance. VEPA has no in-corpus
  driver; exposing it would be an unwitnessable knob (design-D6 law).
  `custom_key_size` is never sent — the V5 gate is the recipe's grave,
  not ours (DPDMUX-I6). The consumer count is bounded at the `num_ifs`
  16-bit field envelope with a typed compile refusal (the dpsw review's
  member-count lesson: an operator-reachable over-envelope shape must
  never die at dispatch as an internal error).
- **D6 — census discipline inherited.** Convergence is a multiset
  census on the observable cfg signature; version-gated `info` fields
  parse as typed absence and never enter the census; exit-code truth
  gaps converge by read-back (DPDMUX-I7). Same class as dpseci/dpsw.
- **D7 — capture tap verbatim.** Both sittings record the
  restool-emitted MC command bytes (ADR-0004 §8), banking #10's dpdmux
  encode fixtures at zero operator cost. Unchanged from dpsw.
- **D8 — the kernel-sync witnessability register.** Stated per knob,
  BEFORE the sittings are scheduled (process rule, bd memory
  `kernel-sync-witnessability-in-design`):

  | Observable | Verdict | How / why not |
  |---|---|---|
  | create/destroy outcome | CAN | restool + read-back (`info`, `dprc show`); destroy exit untrusted in children (DPDMUX-I7) |
  | V4-CREATE pad acceptance (unknown 1) | CAN | the first restool create on 10.39 *is* the experiment; refusal is itself the answer |
  | evb bind success | CAN, netdev-judged | `evb%d` + `evb%dp%d` netdev presence; NEVER the probe exit (probe returns 0 after self-teardown; defer is silent) |
  | uplink carrier | CAN | `evb%d` netdev carrier via the hal primitive (D6-class sysfs route) |
  | downlink link-state steady-state | CAN, read-only | port netdev operstate vs dpmac carrier compared at rest |
  | downlink link-state sync transition | CANNOT | inducing a dpmac.7 flap is beyond reachability-class traffic (ADR-0003); causality/latency unobservable — typed honest-unknown, display never gates |
  | dpmcp draw at bind | CAN | pool count delta (DPDMUX-I5 pattern, already verified once) |
  | MC-global ledger delta | CAN | `dprc show mc.global --resources` before/after (V-DPCON-2 pattern) |
  | uplink disconnect verdict (deferred control 1) | CAN | `dprc disconnect` + read-back from both ends |
  | downlink accept with populated uplink (deferred control 2) | CAN | `dprc connect` + dual read-back |
  | evb reset vs stored skip flags (unknown 2) | **CANNOT** | no available owner can WRITE the resetable mask or pre-bind rules: restool has no `set_resetable`/rule verb and the DPDK claim path is the #10/#13 consumer rig. Nothing exists to observe surviving the reset. DPDMUX-I3's composition stays the conservative model parameter with the ioctl-portal trigger (the ADR-0024 deferral precedent) |
  | post-bind rule state | CANNOT | same cause: no reader (`dump_table` unreachable) and no writer on this transport |

- **D9 — the board program: two sittings, scoped.** Discovery (scratch
  child where containable; kernel-bind probes root-visible on own
  objects): the two deferred controls — the downlink-accept control run
  **cross-container** (child dpni against the demux), because no settled
  verdict proves the cross-dprc dpdmux↔dpni connect the witness topology
  depends on (the check-settled-board-laws rule; V-DPDMUX-2 ran
  same-scope) — unknown 1, the global-ledger delta. Both sittings pass
  the standing pre-sitting gates: the R1 offline pre-check (suite
  intents converged end to end against the fake backend; a typed
  refusal kills the sitting) and the board-facts pin on the new evb
  kernel-facing literals, before the pre-run record commit. Witness: structural shared-uplink convergence — create,
  dpmac.7 flagged uplink (dpmac.3 total-deny, never wired), one kernel
  dpni + one VFIO-child dpni downlink via phase-9 machinery, evb bind
  netdev-judged, idempotence, typed teardown. No traffic leg — the
  dpsw deferral and trigger stand. Banked verdicts (V-DPDMUX-1,
  V-DPDMUX-2) are cited, never re-run.
- **D10 — #15 incorporation is rows and pass only.** Dispatch row
  `Unimplemented → Execute`, the dpmcp/zero admission rows, the
  measured global-ledger verdict. Any need to touch an orchestration
  mechanism is a stop-and-ask, not a task.

**Witness classes** (ROADMAP standing rule 7, declared per knob): the
steering owner, `num_ifs`, and companion placement are witnessed by
create + bind + read-back; the matrix refusals and edge-legality
refusals are compile laws witnessed offline by twins; the uplink
teardown class is witnessed by deferred control 1; the skip-mask
composition and post-bind rule state are NOT witnessable this change
(D8) and ship as typed honest-unknowns with the ioctl-portal trigger.

## Risks / Trade-offs

- [The uplink disconnect verdict arrives late or the sitting is cut] →
  the conservative destroy-only policy is already the shipped default
  (D3); the upgrade is additive, never blocking.
- [evb staging bugs make "bound" flaky on the board] → bind is
  netdev-judged with the defer face typed (D8); a divergence feeds the
  standing triage order (implementation first, board state second,
  characterization last).
- [The V4-CREATE pad question fails — 10.39 refuses restool's create] →
  the family is unbuildable on the pinned pair; that is an ADR-worthy
  structural finding handled by amend-in-place, and the witness sitting
  is descoped rather than respun.
- [Edge-row growth tempts runtime-table scope creep] → the Non-Goals
  fence plus DPDMUX-I2 in the model: no restool action reaches the
  runtime surface, so the creep does not typecheck.
- [The dpmac alphabet amendment regresses the standing corpus] → the
  twins demand the existing frozen traces replay green before the new
  mux-fed trace freezes (mbt-harness delta).

## Migration Plan

Additive throughout: new family module, new rows on existing seams, the
ckx lift replaces in-shell duplicates with the api seam in one change.
No persisted state, no config migration; rollback is reverting the
change commits.

## Open Questions

None that change specs, approach, or tasks: every board unknown either
has a sitting probe (D9) or a typed deferral with a named trigger (D8).
