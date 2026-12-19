# Invariant coverage ledger

One row per invariant candidate from the baseline family documents
(`docs/baseline/*.md`). The ledger is the honesty mechanism (design D9 (ADR-0006)
of `openspec/changes/verify-foundation`): a candidate absent from the
model corpus is a decision on record here, never an omission.

Dispositions:

- **modeled** — encoded under its baseline id; the row names the model
  file and the highest CI rung it runs at (`typecheck` / `simulate` /
  `itf-replay` / `apalache`). `typecheck` marks structural encodings:
  the state shape itself carries the law (e.g. a field the model
  deliberately does not have), so the type checker is the rung that
  guards it.
- **deferred** — not encoded in this change; the row names the roadmap
  change that owns it. "ph.4 adapter/generator/driver" rows are owned
  by this change's own `dpaa2-verify` phase (tasks 4.1–4.4): they are
  observation-layer laws (LAW 2 read-back, LAW 6 version carrying,
  recipe distrust) that live in harness code, not in Quint state.
  Scenarios the phase-5 board program did not run are re-anchored to
  the roadmap change that owns the family (`verify-foundation` task 5.6); raw-command
  probes go to `mc-portal-backend` (#10), the change that gives the
  harness a raw command path, and `generate-dpl` audits to
  `dpl-tape-out` (#14). The Board status cell keeps the scenario id, so
  a re-anchored scenario is never a dropped one.
- **board-settled** — a candidate only the board could settle, settled
  by its suite; the row names the suite and the date.
- **board-pending** — only the board can settle it and no suite has
  yet. None remain after the phase-5 ledger pass (`verify-foundation` task 5.6): every such
  row is now board-settled or re-anchored to a named change. A Board
  status of `open:` on any row names the scenario still to run and the
  change that owns it.

Two caveats every Board status cell carries, so no cell repeats them:

- **Observations are the MC as restool renders it.** Every read-back
  in this ledger went through `restool … info` / `dprc show`, so a
  "verified" cell settles what restool reports, not what the MC command
  returned; a rendering gap (a counter restool hides, a field it
  reformats) is invisible here until `mc-portal-backend` (#10) gives the
  harness a raw command path.
- **The evidence is one board on one stamped reference pair** (MC
  firmware + kernel of `docs/baseline/reference-environment.md`). A
  cell is a fact about that pair; a different firmware or kernel is a
  re-run, not an inference.

The ledger is lint-checked (`crates/dpaa2-verify/tests/ledger_lint.rs`,
`verify-foundation` task 6.1): candidate ids match the baseline tables both ways, the tally
line matches the recount, every cited suite has a `models/board/<id>/`
directory and a suite-ledger row, every `→ change (#N)` names roadmap
row N, every `open:` cell names an owning change, and each baseline
status cell agrees with its row here (a baseline `board-pending`
against a verified or board-settled row, or the reverse, is a red
test). Since `verify-foundation` task 6.2 it also resolves evidence: every dated
`verified YYYY-MM-DD (V-… rev N …)` cell must match a passing entry of
that suite, revision and date in `models/board/VERDICTS.json`, and
every suite-ledger row that says passed must have one — a verdict
written past its evidence is a red test, not a reading exercise. Task
6.4 adds the refusal side: every row of the MC status register
(`docs/baseline/mc-status.md`) that cites a suite resolves to its
verdict, and every status a verdict scored has a register row. The `verify-foundation` task 6.5 pass adds
the transport side: every restool verb the model driver, the harness
and the adapter render must resolve inside the kernel's `/dev/dprc.N`
command whitelist (`docs/baseline/mc-ioctl-policy.md`), and the two raw
probes must resolve outside it.

Tally: 81 modeled, 23 deferred, 7 board-settled, 0 board-pending — 111 candidates.

| Candidate | Disposition | Location / owning change / settling scenario | CI rung | Board status |
|-----------|-------------|----------------------------------------------|---------|--------------|
| DPRC-I1 | modeled | `core/invariants.qnt` `DPRC_I1` + `families/dprc_lifecycle.qnt` `dprc_lifecycle` `DPRC_I1Test` (eviction boundary: a created resident is released with the container, never crossing into the parent) (also DPMCP-I4's placement face) | apalache | verified 2026-09-14 (V-DPRC-10 rev 2, 17/17, dprc-encapsulation task 5.4): with root's dpcon and dpbp pools both locally dry (16 dpcons and dpbp.0 all plugged/held — the reference boot's natural state, the move contingencies were no-ops) and the sibling child holding two free dpcons and two free dpbps, the scratch root dpni's dpaa2-eth probe was refused by dprc.1's own allocator (`No more resources of type dpcon left`, the -ENXIO shape) and all four sibling objects read back resident and unplugged — the draw refused locally rather than crossing the container boundary, with genuine surplus one hop away. Rev 1 (15/15 mechanical) had witnessed the refusal only vacuously: its surplus was dpbp-only while the probe ran dry at dpcon — a plan staging error, model and board both behaved |
| DPRC-I2 | modeled | `core/invariants.qnt` `DPRC_I2` (`unplugAt` now requires an unbound object) | apalache | verified (V-LINK-5: unplug of a bound netdev-backed dpni refused −EBUSY, not raced) |
| DPRC-I3 | modeled | `main.qnt` `DPRC_I3Test` + `families/dprc_lifecycle.qnt` `dprc_lifecycle` `acceptedUnplugAndMoveOutTest` (the accepted resident-unplug and move-out arms, frozen for ITF-replay so the plugged-move inference is witnessed on both faces — dprc-hardening PASS2-F7) | simulate | verified 2026-08-29 (V-DPRC-6 rev 1, 4/4 + hook 3/3): the one-hop move of a *plugged* dpbp was refused by restool's own client guard (`cannot be moved because it is currently in plugged state` / `unplug it first`) before any MC command, and the dpbp stayed in its container — the move precondition holds; the refusal is the restool layer, and the MC-layer face stays unreachable through restool (as with the −EBUSY unplug) |
| DPRC-I4 | modeled | `core/invariants.qnt` `DPRC_I4` (child default mask; the OBJ_CREATE bit modeled in `dprc_lifecycle` `Options` for completeness) | apalache | verified (prior work); the OBJ_CREATE_ALLOWED gate bites only on creates issued through a child's own portal, which restool never opens (dprc.md unknown-register #3), so that refusal face is a deferral row to `mc-portal-backend` (#10) |
| DPRC-I5 | modeled | `core/connect.qnt` `canConnect` + `main.qnt` `DPNI_I9Test` + `families/dprc_lifecycle.qnt` `dprc_lifecycle` `connectWithTopologyTest`/`connectNoTopologyRefused0x4Test` (the restool-reachable TOPOLOGY_CHANGES gate face; the common-ancestor/unconnected face is a root-portal concern out of container scope, design D5; ADR-0003) + `families/link_lifecycle.qnt` `LINK_I3` state face (cardinality-one / disconnect-before-reconnect) — promoted from candidate to a named invariant by `cross-dprc-links` (#9), Apalache-marked in `stateInvariants`, with guard witnesses `connectAlreadyConnectedRefusedTest`/`reconnectAfterDisconnectTest` | apalache | — |
| DPRC-I6 | modeled | `main.qnt` `DPRC_I6Test`, `DPRC_I6RescanRefusedTest` | simulate | verified 2026-08-29 (V-DPRC-5 rev 1, 3/3 + hook 4/4): a child-container dpci is absent from `/sys/bus/fsl-mc/devices` before and after `dprc sync` while `dprc show` lists it in the child — bus visibility reaches root residents only; the root-only bind half was already board-exercised (V-LIFE-DPNI-1 binds in dprc.1; V-DPNI-1's child-container dpni never bound); settled for runtime children 2026-08-29 (V-POOL-1 rev 2): restool refuses to plug a dprc, so a runtime-created child is never kernel-driven |
| DPRC-I7 | modeled | `main.qnt` `DPRC_I7Test` + `families/dprc_lifecycle.qnt` `dprc_lifecycle` `DPRC_I7Test` (a Linux bus event over the no-op `busRemoveEvent` leaves the plugged, VFIO-bound container and its residents intact — removal is Linux-side only) | simulate | unbind half anchored 2026-09-13 (V-DPRC-8 rev 1, dprc-encapsulation task 5.2): censuses unmoved across the scratch child's vfio bind and unbind; the device_del face is unprobed |
| DPRC-I8 | deferred | bead dpaa2-controlplane-5y7 → `mc-portal-backend` (#10): V-POOL-1 — batch plug→probe ordering; the machine models no scan batching | — | open, no runtime observable through restool (V-POOL-1 rev 2, 2026-08-29): a restool-created child is unplugged and the tool refuses `--plugged` on a dprc, so its residents are never probed; needs a DPL-defined child or the raw command path (#10). The #6 DPL-child window closed with bead dpaa2-controlplane-960.13 NOT FIRED 2026-09-27; the probe rides bead dpaa2-controlplane-5y7 with the raw command path (#10) |
| DPRC-I9 | board-settled | V-DPRC-1 (`canonicalLifecycleTest` is the model-side witness) + `families/dprc_lifecycle.qnt` `dprc_lifecycle` `teardownReachableTest` (empty-first then destroy from a populated, mixed-kind container) | simulate | verified 2026-08-23 (V-DPRC-1 rev 3, 13/13): the scratch container was emptied through both move directions and destroyed, absent in read-back; ADR-0007 §3's release/evict law means a non-empty destroy never blocks teardown either; the under-reconciler-plans face settled 2026-09-14 (V-DPRC-9 rev 1: empty container pruned through the reconciler's own plan; V-DPRC-11 rev 1, dprc-encapsulation task 5.4: a POPULATED container holding a foreign CreatedIn dpbp classified `PruneCandidateFull`, predicted post-state "parent gains 0 residents" borne out — the resident released, not evicted — and destroyed in one cascade, census clean) |
| DPRC-I10 | modeled | `main.qnt` `DPRC_I10Test` + `families/dprc_lifecycle.qnt` `dprc_lifecycle` `DPRC_I10` (identity is pool-assigned once and never rewritten; the option mask never drifts off the create menu — Apalache-marked in `stateInvariants`) | apalache | — |
| DPRC-I11 | modeled | `main.qnt` `DPRC_I11Test` + `DPRC_I11SpawnTest`/`DPRC_I11UnlockTest` + `families/dprc_lifecycle.qnt` `dprc_lifecycle` `lockStripsCreateTest`/`lockRefusesPlugTest`/`unlockRestoresTest` (the restool-reachable lock-strip remainder as lifecycle guards) and `labelUnderLockTest` + `lockStripSweepTest` (frozen for ITF-replay: the six `Container<Locked>` refusals spawn/assign/move-out/unplug/connect/destroy, untraced until dprc-hardening PASS2-F7; connect added at bead dpaa2-controlplane-t799.8.3) | simulate | board-settled for the restool-reachable surface 2026-09-14 (V-DPRC-12 rev 1, 17/17, dprc-encapsulation task 5.4): under `set-locked 1` from the root a dpbp create into the child is refused No privilege (0x4) — the create-strip status the register had no row for; the baseline row landed at dprc-encapsulation task 6.1 (`docs/baseline/dprc.md` register #4) — and `assign --plugged=1` is refused No privilege (0x4) as `lockStripsCreateTest`/`lockRefusesPlugTest` predict; the locked fingerprint reads back through the shipped `dpaa2ctl dry-run --prune` (label + real options mask, 0b07112) and `set-locked 0` restores both classes (`unlockRestoresTest`). Earlier: rev 1 (V-DPRC-3, 2026-08-29, 2/2 + hook 6/7) observed the lock refusing assign, reads working, lifted by the root; its one hook FAIL was a wrong prediction — `set-label` is *not* stripped — corrected at V-DPRC-3 rev 2 (antecedent named per dprc-hardening PASS4-F9), and label-under-lock resolved to repairable, encoded in `dprc_lifecycle` `setLabelAt`/`labelUnderLockTest`. The child-portal unlock face stays unreachable through restool (it always opens the parent portal) → `mc-portal-backend` (#10) |
| DPRC-I12 | modeled | `families/dprc_lifecycle.qnt` `dprc_lifecycle` `DPRC_I12` (Apalache-marked in `stateInvariants`) + `DPRC_I12Test`/`labelVoidEscapeTest`/`labelVoidUnderLockEscapeTest` (prune-traceability: everything dpaa2ctl creates stays findable, never report-only; the three runs frozen states-only for ITF-replay at dprc-hardening PASS2-F9 — the ghosts stay `world_view`-invisible so the fingerprint is untouched) | apalache | the voiding-verb enumeration found exactly one stranding sequence — set-label to empty (accepted even under lock, V-DPRC-3) — recorded as the accepted escape (decision 2026-09-14: record, not widen — the report-only fence stands, remedies are re-label + re-run or DPL rebuild; folded into the dprc-encapsulation design D8 note and reconciler spec delta) |
| OI-3 (PASS3-F13) | board-settled | V-DPRC-13 (`models/board/V-DPRC-13/V-DPRC-13.sh`) — the prune observation-seam dpmcp-budget question (review synthesis M12/OI-3); a settled review open question recorded here for locality beside the V-DPRC rows, not one of the baseline invariant candidates the tally above counts | — | verified 2026-09-15 (V-DPRC-13 rev 1, dprc-hardening task 2.1): the MC-global `mcp` free count read 203 flat across a baseline, three trivial read-only `restool dprc show` spawns, and a post-settle census — a *serial* restool spawn draws no portal from the never-returned per-boot dpmcp budget (it returns its portal on exit), so the observe-seam's 1+2N spawns per `ensure` (PASS3-F13) are latency, not a leak; `docs/baseline/dprc.md`'s opener-draw fact is scoped to *concurrent* openers, and this is DPMCP-I6's complement (the destroyed-portal leak stands; the serial-opener portal returns) |
| DPNI-I1 | modeled | structural — LAW 1: no cfg block in state, no action mutates one | typecheck | — |
| DPNI-I2 | modeled | `main.qnt` `DPNI_I2Test` | simulate | falsified for the primary MAC 2026-08-29 (V-DPNI-3 rev 1): a second MAC set through restool while unbound was carried by both the firmware and the new netdev after the rebind — the probe did not reset it, because the driver keeps a non-zero firmware MAC and randomizes only a zero one (DPNI-I3). The law holds for other pre-bind state but not the primary MAC — the primary MAC landed at #5 as a `RuntimeState` slot, round-tripped by V-DPNI-10 (delivered 2026-09-19) |
| DPNI-I3 | modeled | `retro/reconciler.qnt` association runs, replayed by `dpaa2-verify` against the reconciler; MAC value semantics shipped in `families/dpmac.rs` `MacRelation` + V-DPMAC-3 rev 1 (inheritance face). Erratum: this row forward-routed MAC value semantics to the dpmac-typestate epic and was never synced when the capability landed — re-anchored at dpmac-typestate 6.1 | itf-replay | verified (ADR-0001 C2) |
| DPNI-I4 | modeled | `machine.qnt` kernelBind census guard + `main.qnt` `DPNI_I4Test` | simulate | verified (ADR-0001 C1) |
| DPNI-I5 | modeled | family-model half landed at #5 (delivered 2026-09-19); the queue/channel draw half landed with `pool-objects` (#6) as the companion-draw census (ADR-0012), counts abstracted to draw=1 at core scope | — | — |
| DPNI-I6 | deferred | this change ph.4 adapter — LAW 2: observation = read-back, never exit status | — | the class law is board-anchored on the dpni family itself 2026-08-29 (V-DPNI-2/probes-rev1, 12/12: `dpni create --max-senders=8` created the object and printed its id, then exited 234 on the dead option — exit status is no side-effect oracle, convergence rests on read-back), and twice before (ADR-0007 §2: restool exited 0 on an MC No privilege, the read-back caught it; V-LIFE-DPIO-1 rev 1: a refused teardown unplug went unseen while its stderr was discarded) |
| DPNI-I7 | board-settled | V-READBACK-1 (`dpni info` of a bare create, from the suite hook) | — | verified 2026-08-29 (V-READBACK-1 rev 2, steps 6/6, hook 10/10): the corrected hook oracle confirms the rev-1 read-back — the MC defaults are 1 queue, 1 TC, 1 CG, 64 FS entries, VLAN filtering off, 16 MAC entries and 0 QoS entries; the 80/64 the baseline table first carried were restool's maxima, and the clean-boot reference's DPL-born dpni reads the same 16/0 |
| DPNI-I8 | modeled | `main.qnt` `DPNI_I8Test` (unbind grants no reset — the no-guarantee form) | simulate | falsified for the primary MAC 2026-08-29 (V-DPNI-3 rev 1): a MAC set from the netdev survived the kernel unbind — the remove-path reset did not clear it — so the clean-unbind reset is not even best-effort on the primary MAC. Max frame length read 1536 while unbound. The primary MAC landed at #5 as a `RuntimeState` slot, V-DPNI-10 round-trip (delivered 2026-09-19) |
| DPNI-I9 | modeled | `core/invariants.qnt` `DPNI_I9` + `main.qnt` `DPNI_I9Test` | apalache | verified (kdpni pairs in production) |
| DPNI-I10 | deferred | tx-ring/thread coupling below core-model scope; the ADR-0013 §5 queue-envelope fence landed at #5 (delivered 2026-09-19) | — | verified (ADR-0012) |
| DPNI-I11 | modeled | `main.qnt` `IOCTL_OK` / `DPNI_I11Test` + `core/ioctl_policy.qnt` | apalache | open: V-DPNI-4 — its raw command `DPNI_SET_TX_CONFIRMATION_MODE` is outside the kernel's `/dev/dprc.N` whitelist (`docs/baseline/mc-ioctl-policy.md` §3, refused EACCES), so it needs a kernel patch or the VFIO transport → `mc-portal-backend` (#10) |
| DPNI-I12 | modeled | structural — `families/dpni_lifecycle.qnt` `dpni_lifecycle` observation omits `dist_key_size` (write-only, dpni-typestate design D4); the ph.4 adapter carries the read-back half | typecheck | — |
| DPNI setters (35) | deferred | `mc-portal-backend` (#10): the 35 non-primary-MAC `dpni_set_*` runtime setters (baseline `dpni.md` `:171`), one restool mutation (primary MAC) shipped at #5; a named dpni-typestate WC3 deferral, not one of the baseline invariant candidates the tally above counts | — | — |
| DPNI num_rx_tcs | deferred | `dpl-tape-out` (#14): a `num_rx_tcs ≠ min(num_tcs, 8)` is reachable only through the DPL boot path, never restool (baseline `dpni.md` `:556-562`); recorded here for locality, not a tally-counted invariant candidate | — | verified 2026-09-19 (V-DPNI-5, V-DPNI-6): `num_rx_tcs` reads `min(num_tcs, 8)` and is unsettable through restool |
| DPNI single_sender knob (baseline unknown #7) | consumer-typed | `DPNI_OPT_SINGLE_SENDER` ("ignore num_queues for tx") is already expressed, consumer-typed, in `families/dpni.rs` `Profile::Pmd` (dpni-typestate design D3 — the operator never writes an option), so no operator intent knob is minted (the dpseci-priorities precedent: an unverified bit gets no knob); the V-TRAF-1 wire-variant face settles unknown #7 board-side without intent — suites render restool argv from model traces (baseline `dpni.md` `:531-533`, `:537`); the post-sitting amendment path, if the board shows wire ends differ from port ends, is a `derive_profile` profile split keyed on `InterfaceConstruct`; recorded here, not a tally-counted invariant candidate | — | verified 2026-10-05 (V-TRAF-1 rev 4, 35/35): the wire-variant face settled unknown #7 board-side — the frame witness read EXACT +8 on all four counters (rev 2-4) and the 3×1000 saturation smoke ran clean, so the wire ends behave as the port ends and no `derive_profile` profile split is minted |
| DPNI table/traffic registers (baseline unknowns #4/#11) | deferred | `mc-portal-backend` (#10): register #4's QoS/FS-table half (baseline `dpni.md` `:517-518`) re-anchors there, fenced by no QoS/FS-table read-back through restool; register #11's `>8-TC dpni_set_tx_priorities` half (`:552-555`) re-anchors there, fenced by no multi-priority observation through restool (`cross-dprc-links` design D9); both table- or traffic-dependent, recorded here, not a tally-counted invariant candidate | — | — |
| LINK-I1 | board-settled | `families/link_lifecycle.qnt` `LINK_I1` state face (no edge outlives its endpoints, finding 34 generalized) + accepted-destroy law test `destroyConnectedEndRemovesEdgeTest` (the retired `destroyConnectedEndRefusedTest` refusal witness replaced); sits in the `stateInvariants` conjunction `model:verify` checks (cross-dprc-links design D7); recorded here, not a tally-counted invariant candidate | apalache | hardware-anchored and settled 2026-10-05 (V-LINK-6 rev 1, PASS 9/9): the MC ACCEPTS `dpni destroy` of a still-connected dpni↔dpni root end, the edge auto-removed atomically with the endpoint — the survivor reads `endpoint: No object associated`, `endpoint state: -1`, link down, zero residue and clean dmesg — so finding 34's disconnect-before-destroy refusal does not generalize here. The old guard claim (the MC refuses such a destroy) is the only thing falsified; the `LINK_I1` STATE invariant itself stays hardware-anchored, since `destroyEndAt` now drops the edge atomically with the end, so no edge outlives its endpoints. The refusal guard witness is retired, replaced by `destroyConnectedEndRemovesEdgeTest`; the engine keeps disconnect-before-destroy as conservative typestate POLICY, stricter than hardware. Parser datum: `endpoint state: -1` = no-endpoint, distinct from `0` = down-but-connected |
| LINK-I2 | modeled | `families/link_lifecycle.qnt` `LINK_I2` state face (no post-bind create without an attached DeferredVisibility obligation or planned discharge) + guard witness `postBindCreateObligatedTest`; sits in the `stateInvariants` conjunction, Apalache-marked (design D7); recorded here, not a tally-counted invariant candidate | apalache | verified 2026-10-05 (V-TRAF-1 rev 4, 35/35): face 4's create-side heal (`cross-dprc-links` design D5) settled on the board — the post-bind create's `KernelBind` reaches resident bounded-eventually through the `bind_settle` kick (`drivers_probe` for the admin-unbound device, `dprc sync` for a deferred probe), the obligation healing to a resident netdev (rev 3/4) |
| LINK-I3 | modeled | `families/link_lifecycle.qnt` `LINK_I3` state face (cardinality-one / disconnect-before-reconnect; DPRC-I5 promoted from candidate) + guard witnesses `connectAlreadyConnectedRefusedTest`/`reconnectAfterDisconnectTest`; sits in the `stateInvariants` conjunction, Apalache-marked (design D7); recorded here, not a tally-counted invariant candidate | apalache | board route unresolvable, banked 2026-10-05 (V-TRAF-1 rev 1-2): `face6DoubleConnectRefusedTest` could not witness the DPRC-I5 double-connect — MC object-id recycling reused the dpni id and invalidated the second connect (rev 1 fixtures unasserted, rev 2 SKIPped soundly) — so the double-connect refusal has no board witness on this transport; DPRC-I5 (cardinality-one) stays an unfalsified model invariant promoted by `cross-dprc-links` (#9), its board probe route banked as unresolvable |
| LINK-I4 | modeled | `families/link_lifecycle.qnt` LINK_I4 — MC-refused patterns surface as typed refusals; an action-guard property with no World predicate, so no `stateInvariants` conjunct and honestly not Apalache-checkable — the terminal `.fail()` directed run `connectAlreadyConnectedRefusedTest` (cross-dprc-links design D7); recorded here, not a tally-counted invariant candidate | simulate | part-settled 2026-10-05 (V-TRAF-1 rev 1-2): the child-issued connect refusal surfaced as a typed refusal on cue — the banked V-DPCI-1 witness replayed `No privilege` 0x4 — but the disconnect-before-destroy face is no MC refusal at all (LINK-I1 guard falsified and settled 2026-10-05 at V-LINK-6 rev 1: the MC accepts the still-connected destroy with the edge auto-removed; the model weakening landed at `cross-dprc-links` task 7.5, retiring the `destroyConnectedEndRefusedTest` refusal run), and the `face6DoubleConnectRefusedTest` board route is banked unresolvable (MC id recycling); the model keeps LINK_I4's remaining refusal run as a directed `.fail()` property |
| LINK-BLOCKERS_EXACT | modeled | `families/link_lifecycle.qnt` `BLOCKERS_EXACT` named connect blockers tied to the guard (for every pair of ends, `canConnect` holds exactly when `connectBlockers` names no blocker) + `announceConnect` (the refused run announces its connect and blockers, and the announce fires only when the claim equals `connectBlockers`): `connectAlreadyConnectedRefusedTest`; sits in the `stateInvariants` conjunction, Apalache-marked; recorded here, not a tally-counted invariant candidate | apalache + itf-replay (`link_replay` re-derives each claimed blocker) | no board face; bead dpaa2-controlplane-t799.8.1 (the frozen trace names why the connect is refused); ruling R-QLM-56 (the coded claim replaces the hand-written check step) |
| DPMAC-I1 | modeled | `core/invariants.qnt` `DPMAC_I1` (no-additions + root-pin; destroy is off-nominal) | apalache | verified (ADR-0001 §3); phantom-create face verified 2026-10-02 (V-DPMAC-2 rev 1: a DPC-absent mac-id is refused by the MC with Invalid state, status 0xc — create is DPC-gated, dpmac.md unknown 1) |
| DPMAC-I2 | modeled | `families/dpmac_lifecycle.qnt` `dpmac_lifecycle` `DPMAC_I2` (MAC immutable, anchored to BOOT_MAC — no setter exists, so no action writes it) + `macAddressImmutableTest` (directed run) | apalache | verified (ADR-0001 C2); inheritance positive face board-witnessed 2026-10-02 (V-DPMAC-3 rev 1: dpni primary MAC equals the dpmac burned-in MAC after bind, constant across the cycle) |
| DPMAC-I3 | modeled | `families/dpmac_lifecycle.qnt` `dpmac_lifecycle` `DPMAC_I3` (stable-attribute constancy anchored to BOOT_ATTRS; the eth_if/IPG runtime exceptions quantified away, so drift is never claimable on them) + `attributeConstancyTest` (directed run) | apalache | observe face verified 2026-10-02 (V-DPMAC-3 rev 1: max rate and link type constant across the full bind/sever/unbind/destroy cycle); the eth_if/IPG mutation exceptions unexercised — restool exposes neither setter, differential gate rides `mc-portal-backend` (#10) |
| DPMAC-I4 | modeled | structural — `families/dpmac_lifecycle.qnt` `dpmac_lifecycle` reachable half: `LinkStateUp` readable (`observeLinkStateUpAt`/`linkStateUpReadableTest`) vs `RequestsDownChannel` (one payload-free constructor `Unreadable`, unread by construct); core carries a single linkUp (DPMAC-I5) | typecheck | open: the reachable half is modeled structurally, the unreachable reads are restool-absent → `mc-portal-backend` (#10). V-LINK-4 rev 2 (2026-08-29) stands: dpmac.7 is a PHY-typed port and the ethernet driver routes `ethtool -A`/`-a` through phylink — the read is phylink's configuration, the write never reaches `dpni_set_link_cfg`; rev 1's reading was wrong. (1) the requests-down read (`dpmac_get_link_cfg` + `DPMAC_SET_LINK_STATE`) is whitelist-refused on `/dev/dprc.N`, so forgoing it costs the peer-request channel; (2) the MC-view dpni link read (`dpni_get_link_state`, the consumer-visible truth) is deferred by `dpmac-typestate` design D6 — the sysfs-only carrier shows the PHY/kernel-local view and forgoes diagnosing a stalled link push (the V-MVP-1 finding-49 path), additive later as one `McControl` method; revisit when #10 gives the harness a raw command path |
| DPMAC-I5 | modeled | `main.qnt` `DPMAC_I5Test` (connection ⊥ link state) | simulate | verified (V-LINK-2 rev 3: never read as link state — but on a bound, enabled pair the connection-state text co-varies with the flap, so the two are not independent) |
| DPMAC-I6 | modeled | `families/dpmac_lifecycle.qnt` `dpmac_lifecycle` `DPMAC_I6` (standalone-driver arbitration ⟺ peer evidence; the judged phase agrees with the endpoint query) + `arbitrationLawTest` (directed run); the DPMAC-I6.sever teardown law (ADR-0008 §8) is `DPMAC_SeverOrder` (kernel-face released only after the edge is severed) over `core/connect.qnt` `edgeDemandsSeveredWitness` (the dpni–dpmac edge facet, ADR-0019) + `severThenUnbindTest`/`hazardUnbindBeforeSeverRefusedTest`/`severOrderLawTest` (directed runs) | apalache | verified (production use); suite-witnessed 2026-10-02 (V-DPMAC-3 rev 1: standalone evicted on bind, severed-witness teardown re-attached it with no driverless read-back; cross-container dpmac.5 standalone-bound throughout) |
| DPMAC-I7 | modeled | `families/dpmac_lifecycle.qnt` `dpmac_lifecycle` `DPMAC_I7` (firmware-indexed counter vocabulary; a read outside it is NotInVocabulary, a distinct constructor from Known(0) — absence ≠ zero) + `counterVocabularyFirmwareIndexedTest`/`firmwareExtensionReadableAt1040Test` (directed runs) + `readoutKeepsRows` (a deviating row set keeps every rendered row marked by membership, then each expected row that did not come as NotRead, a third constructor readCounter never yields) with `counterReadoutMatchTest`/`counterReadoutOverTest`/`counterReadoutShortTest`/`counterReadoutReorderedAndUnknownTest` (check runs; Rust twin `CounterRow` and `classify_dpmac_counters`) | apalache | verified 2026-08-29 (V-DPMAC-1 rev 1, 5/5): restool asks for 62 counters and MC 10.39.0 answers 28, identical on every port — the 34 unknown ones are refused and skipped silently, so the row count is the only observable; the typestate reads the vocabulary from the firmware version (`Known` vs `NotInVocabulary`). Bulk `dpmac_get_statistics` is not whitelisted and never called by restool 2.4 — unexercisable on every current transport, so its differential gate lives at `mc-portal-backend` (#10); the 10.40 vocabulary rows (`COUNTERS_1040_EXT`) are named in the model's representative counter slice (the adapter carries the full 28-row board vocabulary with its verbatim names, dpmac-typestate design D4) so the day a transport can read them the type change is additive; revisit at #10 |
| DPMAC-I8 | modeled | `main.qnt` `DPSECI_I8Test` (class witness: model refuses only what restool refuses) + ph.4 adapter law | simulate | — |
| DPMAC-I9 | deferred | this change ph.4 adapter: emitted fields carried per action | — | kernel path verified (V-LINK-2 rev 3: `up` takes effect with `state_valid=0`, with propagation lag); raw probe V-LINK-3 (`DPMAC_SET_LINK_STATE`, outside the `/dev/dprc.N` whitelist per `docs/baseline/mc-ioctl-policy.md` §3 — kernel patch or VFIO transport) → `mc-portal-backend` (#10) |
| DPBP-I1 | modeled | `main.qnt` `DPBP_I5Test` (zero cfg; identity is the hwId) | simulate | — |
| DPBP-I2 | modeled | `core/invariants.qnt` `DPBP_I2` + `main.qnt` `DPBP_I2Test`/`DPBP_I2PlugTest` | apalache | verified 2026-09-22 (V-POOL-7 rev 1): the root-kernel pool-entry half held — dpni.1's dpaa2-eth bind drew dpbp.1 through `fsl_mc_allocator` at ROOT scope, the sysfs unbind returned it and the re-bind re-drew it — allocatable ⟺ plugged ∧ allocator-bound witnessed on the root dpni (the settled #6 pool-entry outcome); the plugged-child half still needs a plugged, bound child restool cannot make — the DPL-child window closed with bead dpaa2-controlplane-960.13 NOT FIRED 2026-09-27, so it rides bead dpaa2-controlplane-5y7 with the raw command path (#10). The child half is board-anchored 2026-08-29 (V-POOL-1 rev 1: every plugged resident is MC-listed in the scratch child yet absent from the bus, an unplugged child having no bus node), as is the plugged-vs-allocator half (V-LIFE-DPNI-1: the census drew plugged companions; V-LIFE-DPIO-1 rev 1: after `dprc sync` the allocator claimed a free plugged dpmcp) |
| DPBP-I3 | modeled | `main.qnt` `DPBP_I3Test` + `families/dpbp_lifecycle.qnt` `dpbp_lifecycle` `dirtyReturnTest` (inherited from `pool_lifecycle`; dirty return on free — a custody return restores pool membership without a reset) | simulate | verified 2026-09-22 (V-POOL-7 rev 1): the draw→return→redraw cycle held at ROOT scope — dpni.1's bind drew dpbp.1, the sysfs unbind returned it to the pool and the re-bind re-drew the freed unit — the free/reallocate path driven for the first time (the settled #6 outcome). The dirty-return observable itself (a re-allocated dpbp's buffer count before its consumer resets it) stays Linux-side, not restool-observable in any container, so the breaking prohibition stands unobserved — no successor suite reaches it. V-POOL-2 rev 1 (2026-08-29) could show only the dpbp plugged and MC-listed, the unplugged child never binding |
| DPBP-I4 | modeled | `main.qnt` `DPBP_I4Test`/`DPBP_I4TopUpTest` | simulate | verified (C1 class, ADR-0001); the kernel-side exhaustion→top-up face (V-POOL-1) needs a plugged, bound child, which restool cannot make (rev 2, 2026-08-29: the tool refuses `--plugged` on a dprc) — the DPL-child window closed with bead dpaa2-controlplane-960.13 NOT FIRED 2026-09-27, so the top-up face rides bead dpaa2-controlplane-5y7 with the raw command path (#10) |
| DPBP-I5 | modeled | `core/invariants.qnt` `LAW4_twoIdSpaces` + `main.qnt` `DPBP_I5Test` | apalache | board-read as equal 2026-09-22 (V-POOL-5 rev 2): `bpid` equals the object id (dpbp id=1, buffer pool id 1), so divergence stays unobserved on this board and the two-id-spaces law is kept as a prohibition, nothing relies on equality (dpbp.md unknown 2) — no successor work; a board where the two diverge is a re-run on different silicon, not a roadmap change. V-READBACK-1 (2026-08-25) first read the same; V-POOL-5 rev 1 (2026-09-22) re-read the face but the run was void (a `field` helper arity bug parsed empty ids, `bpid-equals-id=yes` empty-vs-empty and spurious; the helper is fixed and the raw `ceiling-dpbp-info.txt` capture survived, rev 2 re-read it for real) |
| DPBP-I6 | deferred | landed with `pool-objects` (#6): per-consumer dpbp count below core scope (the two-dpbp rule, ADR-0012) | — | verified (ADR-0012) |
| DPBP-I7 | board-settled | V-CEIL-1 (the dpbp pool floor of `dprc show mc.global --resources`) + `families/dpbp_lifecycle.qnt` `dpbp_lifecycle` `POOL_CENSUS`/`censusRefusesAtCeilingTest` (inherited from `pool_lifecycle`; the census-floor refusal modeled as a disabled create) in `pool-objects` (#6) | — | board-settled at the pool floor, V-CEIL-1 rev 1 (2026-08-29): a dpbp create is refused with No resources exactly when the buffer-pool free count reaches zero (63 created, the 64th refused, the count read zero at the ceiling), and every destroy returned its unit — the census predicts the refusal to the object (the suite's overall FAIL was the unrelated dpmcp-portal ambivalence, ADR-0011). Re-confirmed at ROOT scope 2026-09-22 (V-POOL-5 rev 1): the census predicted refusal after 62 root dpbp creates, the refusal landed at 62 with No resources, and every unit returned (`bp` free 62→62 after the spaced destroys); re-held at V-POOL-5 rev 2 (2026-09-22), the ceiling landing at 62 again |
| VFIO rebind-drift (bead dpaa2-controlplane-w01) | delivered | `cross-dprc-links` (#9); ADR-0017: healing a bound child's config drift needs an unbind/rebind cycle only a live dataplane can schedule, carried from `pool-objects` design D11 (dprc-hardening PASS3-F1/F2 typed the child refusal, not the heal); a locality rider recorded here beside the pool/population rows, not one of the baseline invariant candidates the tally above counts | — | delivered with `cross-dprc-links` (#9) and board-witnessed 2026-10-05 (V-TRAF-1 rev 3/4 face 4, 35/35): the consented `Disruptive` rebind cycle heals the bound child's config drift, the discharge route the ADR-0022 healing row carries |
| DPIO-I1 | modeled | `core/invariants.qnt` `DPIO_I1` + `main.qnt` `DPMCP_I1Test` (the dpio→dpmcp arrow) | apalache | — |
| DPIO-I2 | modeled | `families/dpio_lifecycle.qnt` `dpio_lifecycle` `DPIO_I2_seatBound` + `seatBoundRefusedTest` (regime-typed seat ceilings: ≤1 dpio/CPU kernel with the -ERANGE refusal, 2/thread DPDK; frozen for ITF-replay as a conformance twin in `crates/dpaa2-verify/tests/dpio_replay.rs`, pool-objects task 4.1) | apalache + itf-replay | verified (ADR-0012; board 16 + 10) |
| DPIO-I3 | modeled | `families/dpio_lifecycle.qnt` `dpio_lifecycle` `DPIO_I3_modeDead` + `noChannelReportsPrioritiesTest` (capability from reported `num_priorities` alone, `channel_mode` mode-independent; frozen for ITF-replay as a conformance twin in `crates/dpaa2-verify/tests/dpio_replay.rs`, pool-objects task 4.1) | apalache + itf-replay | verified 2026-09-22 (V-DPIO-1 rev 1): the reported half held — boot dpio.0/dpio.15 read DPIO_LOCAL_CHANNEL at 0x8 priorities and the scratch runtime dpio.16 reads DPIO_NO_CHANNEL at 8 priorities mode-independently (V-READBACK-1, 2026-08-25, first read a NO_CHANNEL dpio at 8 priorities, `dpio info` reporting `0x8` with the mode not folding them away). The kernel half (what the driver does with a NO_CHANNEL dpio's priorities) is NAMED unreachable at root — a runtime dpio takes no `fsl_mc_dpio` seat (boot seats full, ADR-0008), a container-independent seat saturation the DPL-child escape cannot lift — so bead dpaa2-controlplane-960.13's DPL-child gate closed NOT FIRED 2026-09-27; the face rides bead dpaa2-controlplane-5y7 with the raw command path (#10) |
| DPIO-I4 | modeled | structural — the state carries no dpio↔CPU pairing to key on | typecheck | — |
| DPIO-I5 | deferred | this change ph.4 adapter: probe success ≠ full function; per-target read-back | — | — |
| DPCON-I1 | deferred | landed with `pool-objects` (#6): min(CPUs, queues) coupling abstracted to draw=1 at core scope | — | verified (C1 + shortage path) |
| DPCON-I2 | modeled | `core/invariants.qnt` `LAW4_twoIdSpaces` + `main.qnt` `DPCON_I2Test` | apalache | — |
| DPCON-I3 | modeled | landed with `pool-objects` (#6): priority capacity not in core state; the dpcon priority knob rides this change's intent surface (`cross-dprc-links` tasks 3.5/5.4, design D9) as an additive schema field with derivation pass-through — no new construct. The `cross-dprc-links` design D10 suite is scoped to reachability, so the knob is NOT exercised by the V-TRAF-1 ping face — it never reaches an MC operand: the dpcon create operand stays the fixed default and the WQ priority binds only at consumer registration, its lone artifact one provenance node (rule `dpcon-priority`). Pinned offline by `crates/dpaa2-verify/tests/vdpcon1_intents.rs` (2026-10-07, `cross-dprc-links` task 7.6) | — | open: a consumer driving priority > 0 stays the breaking case, its concrete trigger now the dpaa2-verify userspace consumer rig (QBMan portal primitives in dpaa2-hal; config verbs via the `mc-portal-backend` (#10) transport; the rig doubles as #10's differential-testing witness, riding its transport) → `mc-portal-backend` (#10) |
| DPCON-I4 | modeled | `families/dpcon.qnt` `NotificationEdge` type (the mutable dpcon→dpio edge shape: `qbman_ch_id` distinct from the object id, target dpio option with −1=disable); the runtime retarget dynamics (runtime `set_notification`) re-anchor to `mc-portal-backend` (#10), fenced by no restool verb for runtime `set_notification` so the retarget face needs the raw command path (`cross-dprc-links` design D9) | typecheck | — |
| DPCON-I5 | modeled | `main.qnt` `DPCON_I5Test` (shared with DPBP-I3) | simulate | verified 2026-09-22 (V-POOL-7 rev 1): the free-then-reallocate cycle held at ROOT scope — the root dpni bind drew dpcon.16 through `fsl_mc_allocator`, the sysfs unbind released it and the re-bind re-drew the freed dpcon — the drain cycle driven for the first time (the settled #6 outcome). The dirty-state observable (a re-allocated dpcon's state before its consumer resets it, shared with DPBP-I3) stays Linux-side, not restool-observable in any container — the breaking prohibition stands unobserved. V-POOL-2 rev 1 (2026-08-29) could show only the plugged/MC-listed side, the unplugged child never binding |
| DPMCP-I1 | modeled | `main.qnt` `DPMCP_I1Test` (dependency bottom; dpio's probe draws a dpmcp) | simulate | — |
| DPMCP-I2 | modeled | `main.qnt` `DPMCP_I2Test`/`DPMCP_I2ReturnTest` | simulate | falsified as stated 2026-08-29 (V-POOL-3 rev 1, V-CONC-1 rev 1): the uapi admits one opener at a time — the second opener of `/dev/dprc.1` fails `open()` with `EINVAL` while the first is held, not `ENXIO` at exhaustion, with over a hundred portals free; the uapi records the root dprc as the consumer of its own child dpmcp, a device-link cycle the kernel refuses (ADR-0006 amendment). The N-openers-need-N−1-portals law does not hold; the model's `DPMCP_I2Test` is superseded, the falsification recorded (ADR-0006 amendment) in `pool-objects` (#6); rev 2 counted it (one held, 119 refused) |
| DPMCP-I3 | modeled | `main.qnt` `DPMCP_I3Test` (no reset anywhere in the lifecycle) | simulate | open: restool exposes no portal state, so the statefulness-across-owners half has no observable here — V-POOL-2 rev 1 and rev 2 (2026-08-29) could show only the dpbp side of the cycle; reading portal state needs the raw command path → `mc-portal-backend` (#10) |
| DPMCP-I4 | modeled | `core/invariants.qnt` `DPRC_I1` (placement face) | apalache | verified (ls-addmux violation demonstrates) |
| DPMCP-I5 | deferred | this change ph.4 online driver: per-step timeout; no fairness assumption | — | — |
| DPMCP-I6 | board-settled | V-CEIL-1 rev 2 + the rev 2 snapshots (`mcp` in `mc.global --resources`) | — | board-settled 2026-08-29: a destroyed dpmcp's MC portal never returns within a boot — 200 → 138 after 64 creates, 138 after 64 destroys, 138 after the scratch child's destroy, 203 after the reboot; a firmware leak, not a container quota (ADR-0011 §3); the reconciler creates portals once and never recycles one through destroy |
| DPMCP-I7 | board-settled | V-POOL-4 (`mcp` across per-create and per-destroy readings of `mc.global --resources`) | — | board-settled 2026-08-30 (V-POOL-4 rev 2): three dpios drew one `swp` and one `swpch.8wq` each, three dpnis drew 4 fq, 2 cg, 2 qd, 4 kp.wr0.ctlui, 3 plcye.wr0.ctlui, 3 qpr, 1 ifp.wr0, 1 prp.wr0.ctlue, 1 prp.wr0.ctlui and 1 plcy.wr0.ctlui each, `mcp` never moved and every unit returned on destroy; the dpmcp count is the consumer's — one per probing consumer in the kernel, one per process on the DPDK bus (`core/companions.qnt`, ADR-0012) |
| DPSECI-I1 | modeled | `families/dpseci_lifecycle.qnt` `dpseci_lifecycle` `CfgImmutable` + `cfgImmutableTest` (create-time queue counts, priorities and options persist in every reachable state — no mutating verb exists on the family surface, so immutability holds by construction) | simulate | — |
| DPSECI-I2 | modeled | `families/dpseci_lifecycle.qnt` `dpseci_lifecycle` `classify` + the refusal directed runs (`priorityZeroRefusedTest`/`priorityAboveEightRefusedTest`/`priorityCountMismatchRefusedTest`/`queueCountOutOfRangeRefusedTest`): the restool-layer envelope replays banked V-DPSECI-1 rev 1 — priority 0, a priority above 8, and a count ≠ num-queues each refused before any MC command; the MC-layer validation stays unreachable through restool → `mc-portal-backend` (#10) | simulate | open: V-DPSECI-1 (MC layer) → `mc-portal-backend` (#10) — CREATE is excluded from this change's ioctl read slice by construction (the read primitive encodes no CREATE command id); the restool layer is board-anchored 2026-08-29 (V-DPSECI-1 rev 1, 8/8: priority 0, a priority above 8, and a count ≠ num-queues each refused at restool's own parser, exit 234, before any MC command) |
| DPSECI-I3 | modeled | implemented at the adapter (dpseci-typestate design D5): dpseci convergence reads the options mask over raw GET_ATTR, never restool `info` — the dpseci `info` parse type carries no options field at all, so reading HAS_CG from `info` does not typecheck (the wrong observable is unrepresentable) | — | verified 2026-10-03 (V-DPSECI-3 rev 2, read-back hook 2/2): the dual-transport read-back witnessed V-DPSECI-2 rev 1 — restool `dpseci info` queues/priorities AND raw GET_ATTR `options=[HasCg] version=5.4` over the root portal, the observable restool discards at print |
| DPSECI-I4 | modeled | `families/dpseci_lifecycle.qnt` `dpseci_lifecycle` `CongestionBirthCapability` + `congestionBirthWithCgTest`/`congestionBirthWithoutCgTest` (the congestion backstop exists iff HAS_CG was set at create — fixed for life, witnessed on the with/without-HAS_CG directed pair) | simulate | — |
| DPSECI-I5 | modeled | `main.qnt` `DPSECI_I5Test` (unbind grants no cleanliness) | simulate | open: the post-unbind dirt face (`get_rx_queue`/`get_congestion` read back after unbind) → `mc-portal-backend` (#10) — those reads are on no userspace `/dev/dprc.N` whitelist (`docs/baseline/mc-ioctl-policy.md`), refused −EACCES: the kernel's fence, not a scheduling choice; firmware 10.39 pins dpseci API 5.4, so the reset path should be live — board-check is baseline unknown #2, witnessed by this change's sitting (`dpseci-typestate` (#8), task 5.2); the model's `DPSECI_I5Test` carries the no-cleanliness guarantee |
| DPSECI-I6 | deferred | consumer-side stress, out of this series' suites (traffic-inventory §4) | — | verified (ADR-0005, vpp-dpaa2-support) |
| DPSECI-I7 | modeled | structural — LAW 5: single-owner fields are ADR-0006's assumption, not an MC claim | typecheck | — |
| DPSECI-I8 | modeled | `main.qnt` `DPSECI_I8Test` (model refuses only what restool refuses) | simulate | — |
| DPSECI-I9 | modeled | structural — `module dpseci` `SEC_COUNTERS_BLOCK_GLOBAL` (`families/dpseci.qnt`) + `secCountersBlockGlobalTest`: SEC counters are block-global (`dpseci_get_sec_counters` returns seven u64s global to the SEC block, not per-dpseci) and unreadable by every userspace transport, so the model offers no per-object counter observable at all — per-object counter attribution is structurally impossible and never built | typecheck | — |
| DPSW-I1 | modeled | `families/dpsw_lifecycle.qnt` `dpsw_lifecycle` `BindableByConstruction` (the DPSW-I1 bindability predicate as type law: ctrl-if on ∧ flooding/broadcast `PER_FDB` ∧ `max_fdbs ≥ num_ifs`, so a kernel-steered switch the driver would refuse at probe is unrepresentable) + `ClassifyRefusalMapping` (the create verdict as a constant pure law) + `createBindableAcceptedTest`/`ctrlIfDisabledRefusedTest`/`fewFdbsRefusedTest` (ITF-frozen, `model:freeze-dpsw`) | apalache | positive face verified 2026-08-23 (V-DPSW-1); refusal face verified 2026-08-29 (V-DPSW-4 rev 1): a switch built with restool's silent defaults (flooding PER_VLAN, broadcast PER_OBJECT) was created and connected by the MC without complaint and then refused by the kernel `fsl_dpaa2_switch` at probe (`Flooding domain is not per FDB, cannot probe`, −95 EOPNOTSUPP), driver link empty — the create-time bindability predicate now lands as the type law (`BindableByConstruction`, this change) |
| DPSW-I2 | modeled | `families/dpsw_lifecycle.qnt` `dpsw_lifecycle` `VendorShapeUnrepresentable` (no reachable created switch carries the `ls-addsw` default shape) + `ClassifyRefusalMapping` + `vendorRecipeRefusedTest` (ITF-frozen, `model:freeze-dpsw`) | apalache | refusal face verified 2026-08-29 (V-DPSW-4 rev 1): the default-built (PER_VLAN/PER_OBJECT) switch the vendor recipe emits was created and connected by the MC but refused by the kernel at probe, so the recipe is no oracle — the shape ls-addsw builds can never carry kernel traffic |
| DPSW-I3 | modeled | `main.qnt` `DPSW_I3Test` (census draw 1 dpmcp + 1 dpbp + 0 dpcon) + `families/dpsw_lifecycle.qnt` `dpsw_lifecycle` `DeferredIsSilentFace`/`probeBindAt` (the defer face now modeled, grounded by DPSW-I9) | simulate | verified 2026-08-23 (V-DPSW-1): the probe drew exactly the created dpmcp and dpbp, no dpcon in the container; the defer face settled 2026-10-18 (V-DPSW-2 rev 2, dpsw-typestate task 7.1): a create with no dpbp defers silently (three dmesg "No more resources of type dpbp", the MC object fully usable) and completion needs an explicit `drivers_probe` kick — the automatic probe retry raced and failed −12 first, so the bind is defer-not-fail, kick-required |
| DPSW-I4 | modeled | `main.qnt` `DPSW_I4Test` (bind-resets, strong form) + `families/dpsw_lifecycle.qnt` `dpsw_lifecycle` `RESET_FACET_SCOPE = ResetTotal` (the reset facet parameter, conservative — refined by the discovery sitting, not a blank) + `BoundImpliesResetFacet` + `resetFacetTotalTest` (ITF-frozen, `model:freeze-dpsw`) | apalache | verified 2026-10-18 (V-DPSW-2 rev 2, dpsw-typestate task 7.1): ResetTotal confirmed with a bound — the create-visible attribute surface read back byte-identical before and after bind (the bind resets nothing restool can observe), while the VLAN/FDB tables stay unreachable through restool on this transport, so the table face stays unobserved |
| DPSW-I5 | modeled | `core/invariants.qnt` `LAW4_twoIdSpaces` (`DPBP_I5Test` is the witness) | apalache | verified 2026-10-18 (V-DPSW-2 rev 2, dpsw-typestate task 7.1): the switch's dpbp.1 read back bpid 2 — bpid ≠ object id, the coincidence refuted, bounding V-READBACK-1's bpid==id observation (and dpbp.md DPBP-I5) to non-law |
| DPSW-I6 | deferred | enforced at compile — regime refusal in the intent-compiler delta (`dpsw-typestate` (#11) task 2.2): dpsw is kernel-ownable only, non-kernel steering refused at compile; named now per the model-gate requirement | compile law (`FabricNotKernelForwarded`) | — |
| DPSW-I7 | modeled | `families/dpsw_lifecycle.qnt` `dpsw_lifecycle` `judgeCensus` (census-only convergence, the dpseci-typestate design D9 class) + `CensusJudgePoisons` (ADR-0018; the judge poisons on any unobservable member) + the census directed runs (`censusAbsentCreatesTest`/`censusSignatureMismatchTest`/`censusMatchEmptyDeltaTest`/`classifyObservableMismatchTest`/`censusUnobservableMemberJudgesNothingTest`); the pure census operators hand-twin-sufficient (dpsw-typestate task 6.1 mirrors them) | apalache | — |
| DPSW-I8 | deferred | consumer-owned — the switchdev runtime surface (VLANs, FDBs, ACLs, LAG) is the kernel consumer's (ADR-0004 §8); restool reaches 4 of ~17 runtime groups, the rest out of scope and anchored loudly | — | — |
| DPSW-I9 | modeled | `families/dpsw_lifecycle.qnt` `dpsw_lifecycle` `DeferredIsSilentFace` (the deferred probe is a silent face, never read as a bound switch) + `probeBindAt` (the kernel bind as a 1 dpmcp + 1 dpbp pool consumer) + `censusCompetitorDefersTest` (ITF-frozen, `model:freeze-dpsw`): the probe-is-a-pool-consumer, defer-not-fail-on-starvation law — the V-TRAF-1 rev 1 RCA class (a bus-visible consumer the model did not represent stole the census) made unrepeatable for this family; a baseline invariant candidate (`docs/baseline/dpsw.md`) | apalache | verified 2026-10-18 (V-DPSW-2 rev 2, dpsw-typestate task 7.1): the defer face — a create with no dpbp defers silently (the MC object usable) and an explicit probe kick lands it, the automatic retry having raced and failed −12 first (defer-not-fail, kick-required, the −12 auto-rebind race) |
| DPSW-I10 | modeled | `core/connect.qnt` `dpswPortBound` + `main.qnt` `DPSW_I10_portBound` (switch-port membership bounded by the immutable `num_ifs`; marked in `stateInvariants`) + `DPSW_I10DpniMemberTest`/`DPSW_UplinkMacTest`/`DPSW_I10OutOfBoundsRefusedTest` (directed runs); per-instance `num_ifs` refinement seam noted (family-scope `endpointPorts` at model scope); a baseline invariant candidate (`docs/baseline/dpsw.md`) | apalache | — |
| DPDMUX-I1 | modeled | `families/dpdmux_lifecycle.qnt` `dpdmux_lifecycle` `SteeringOwnerOperatesMethod` (no reachable demux has a steering owner that cannot operate its created method — classify is the single writer, owner and method never change after create) + `MatrixLaw` (the operability matrix as a constant pure law: kernel-evb operates NONE/MAC/C_VLAN/C_VLAN_MAC, DPDK-flow operates CUSTOM, restool none) + `ClassifyRefusalMapping` + `createKernelAcceptedTest`/`createDpdkAcceptedTest`/`inoperableMethodRefusedTest` (ITF-frozen, `model:freeze-dpdmux`); the DPDK-CUSTOM steering face is typed but unwitnessed — no available owner claims it on the restool transport, its witness rides the ADR-0004 §8 VFIO consumer-rig route (dossier bead dpaa2-controlplane-94k; `dpdmux-typestate` design D2) | apalache | — |
| DPDMUX-I2 | modeled | `families/dpdmux_lifecycle.qnt` `dpdmux_lifecycle` `RestoolNeverOperates` (every restool-executed step is create, destroy, or observe; bind, default_if and skip-mask writes belong to a steering owner) + `MatrixLaw` (no runtime kind in the restool alphabet) + `bindIsOwnerStepTest` (ITF-frozen, `model:freeze-dpdmux`); the read-back half rides the adapter (`dpdmux-typestate` (#12) task 5.2) | apalache | — |
| DPDMUX-I3 | modeled | conservative facet: `main.qnt` `DPDMUX_I3Test` (reset core — the object's attribute reset only, `pristine` after `kernelBindAt`; CoreState carries no rule table) + `families/dpdmux_lifecycle.qnt` `dpdmux_lifecycle` `SKIP_MASK_SCOPE = SkipMaskUnproven` (the skip-mask facet parameter, conservative — rule-table state only) + `BindNeverKnownClean` (a bound demux's rule state is honest-unknown, never known-clean) + `bindNeverKnownCleanTest` (ITF-frozen, `model:freeze-dpdmux`); the two claims split by scope and do not contradict — attributes reset, rules stay honest-unknown (`dpdmux-typestate` design D8) | simulate (facet `BindNeverKnownClean` apalache) | open: V-DPDMUX-3 (unknown 2, the skip-mask composition) deferred with a named trigger → `mc-portal-backend` (#10): not witnessable on the restool transport, no available owner writes the resetable mask or pre-bind rules; the ioctl portal makes set_resetable/get_resetable/dump_table reachable and only that witness refines the facet to SkipMaskHonored (the ADR-0024 deferral precedent) |
| DPDMUX-I4 | modeled | `families/dpdmux_lifecycle.qnt` `dpdmux_lifecycle` `CfgImmutableButDefaultIf` (a demux's own read-back never judges immutable drift — only default_if moves) + `DriftVerdictMapping` (the drift table as a constant pure law: immutable drift refused, never repaired; a moved default_if tolerated) + `immutableDriftRefusedTest` (ITF-frozen, `model:freeze-dpdmux`) | apalache | — |
| DPDMUX-I5 | modeled | `main.qnt` `DPDMUX_I5Test` (census draw 1 dpmcp) | simulate | verified 2026-08-23 (V-DPDMUX-1 rev 2): `dpaa2_evb` bound with a single created dpmcp as the only companion; global-ledger face settled: a dpdmux create draws zero mcp and one MC-global `bp` unit 63→62, returned on destroy (V-DPDMUX-3 rev 1; the 2-mcp portal burn is the ADR-0011 decision-3 class, excluded from the capacity face); the bind face draws match the admission row `draw{dpmcp:1}` — mcp 203→183→183 across the V-DPDMUX-4 rev 1 run |
| DPDMUX-I6 | modeled | `families/dpdmux_lifecycle.qnt` `dpdmux_lifecycle` `VendorRecipeUnrepresentable` (no reachable demux sent custom_key_size or has its companion dpmcp outside its own container) + `ClassifyRefusalMapping` (the ls-addmux recipe refused at the V5 gate, and with the gate removed still refused for the misplaced companion) + `vendorRecipeRefusedTest` (ITF-frozen, `model:freeze-dpdmux`); ls-addmux is never an oracle | apalache | — |
| DPDMUX-I7 | modeled | `families/dpdmux_lifecycle.qnt` `dpdmux_lifecycle` `BeliefFromReadBackOnly` (belief is set by read-back alone and cleared by every mutation, so the child destroy's exit-0 lie never reads as absent) + `judgeCensus` (census-only convergence on the observable cfg signature, the dpseci-typestate design D9 class) + `CensusJudgePoisons` (ADR-0018; any unobservable member poisons the whole census) + `childDestroyExitLiesTest`/`destroyReadBackAbsentTest` (ITF-frozen, `model:freeze-dpdmux`) and the census check runs `censusTest`/`censusUnobservableMemberJudgesNothingTest` + `GatedAbsenceHonest` (the observed face `ObservedSig` types the V3+-gated table sizes as `Option`, and `observedConverged` compares only present fields, so the pinned API-6.10 read-back converges and a present mismatch still refuses; check run `gatedAbsenceCensusTest`, unfrozen; Rust twin `ObservedSig`/`census_converged`); the pure operators (operates, classify, classifyDrift, observableSigOf, censusDelta, judgeCensus and kin) hand-twin-sufficient per the dpseci-hardening convention (`dpdmux-typestate` (#12) task 4.1 mirrors them) | apalache | — |
| DPDMUX-I8 | modeled | already final (uplink = interface 0, V-DPDMUX-2): `core/connect.qnt` `legalPorts` (marked via `core/invariants.qnt` `DPNI_I9` in `main.qnt` `stateInvariants` — every connection satisfies legalPorts, so no reachable state peers the uplink to anything but a dpmac or a downlink to anything but a dpni) + `core/connect.qnt` `edgeDestroyOnly` (the downlink dpni↔dpdmux destroy-only per V-DPDMUX-2, consumed by the `core/machine.qnt` `disconnectEdgeAt` guard — no disconnect action exists for it) + `core/connect.qnt` `edgeDemandsSeveredWitness` (the uplink dpdmux↔dpmac severed-witness per V-DPDMUX-3 rev 1, dpdmux-typestate design D3's upgrade condition — `disconnectEdgeAt` issues its disconnect) + `families/dpdmux_lifecycle.qnt` `dpdmux_lifecycle` `judgeUplinkHeld` (the plan-level `MuxRefusal` twin: a read-back uplink facing another peer refuses `UplinkHeld`, since the plan never disconnects a foreign peer off the uplink and the dpmac is board-fixed; check run `uplinkHeldTest`, unfrozen) + `main.qnt` `DPDMUX_I8Test`/`DPDMUX_V2DownlinkDisconnectRefusedTest`/`DPDMUX_V2DownlinkDestroyTeardownTest`/`DPDMUX_V3UplinkDisconnectCleanTest` + `families/dpdmux_scenario.qnt` `DPDMUX_I8NonZeroUplinkTest`/`DPDMUX_I8DpniUplinkRefusedTest`/`DPDMUX_UplinkHeldRefusedTest` (directed runs; the edge law is Apalache-marked, and the three refused-connect runs of `families/dpdmux_scenario.qnt` announce the connect they try and its blockers, checked by `BLOCKERS_EXACT` in the announce guard, bead dpaa2-controlplane-t799.8.8, and are frozen under `traces/families/dpdmux/edges/` so the `IllegalEdge`/`UplinkHeld` plan refusals replay, dpdmux-typestate task 8.1) | apalache | uplink→dpmac face verified 2026-08-23 (V-DPDMUX-1: clean connect on `.0`); the uplink→dpni refusal is model-forbidden, so the illegal pairing lives in a suite hook — and on the pinned firmware it diverged, final at rev 5 (V-DPDMUX-2 rev 1–5, 2026-08-29): MC 10.39 *accepts* a dpni on the uplink (rev 2) and on the downlink (rev 5, from a fresh boot, with the state agreeing) and cannot disconnect it from any end (Configuration error 0x6, or No resources 0x8 at the bare-name uplink), so both interfaces are accept-then-un-disconnectable and the model keeps its `legalPorts` guard ahead of the firmware (ADR-0009); the two deferred controls answered 2026-10-31 (V-DPDMUX-3 rev 1): the dpmac uplink disconnects cleanly, both ends reading back free (the uplink row upgraded to severed-witness), and a downlink accepts a cross-container dpni with the uplink populated, issued at the root ancestor |
| DPAIOP-I1 | modeled | `families/dpaiop.qnt` creatable=false + `main.qnt` `DPAIOP_I1Test` | simulate | verified 2026-08-29 (V-DPAIOP-1/probes-rev1, 6/6): `dpaiop create` on this AIOP-less board is refused Configuration error (0x6), nothing created — the status the 10.18.0 gate never named is now on record |
| DPAIOP-I2 | modeled | `main.qnt` `DPAIOP_I1Test` (OBJ_CREATE present, refused anyway) | simulate | verified 2026-08-29 (V-DPAIOP-1/probes-rev1): the refusal fires in the MC's dpaiop create handler even though the root container permits OBJ_CREATE — `dprc create --options=…AIOP` was accepted the same sitting — so container create-permission does not imply create-permission |
| DPAIOP-I3 | deferred | this change ph.4 generator: generate-dpl is not a round-trip | — | re-anchored 2026-08-29: no dpaiop can exist on this silicon (V-DPAIOP-1), so the dpaiop node can never be emitted here; the not-a-round-trip law itself is verified on the families that do exist (V-GENDPL-1, see DPDCEI-I2/DPDMAI-I4) → `dpl-tape-out` (#14) |
| DPAIOP-I4 | deferred | trigger-anchored: reopens when AIOP-bearing silicon joins the reference pair; unfalsifiable on this platform | — | the pair's second half refuses 0x6 on both backends (V-TIERC-S2-1 rev 1), so the load/run lifecycle cannot be falsified here |
| DPCI-I1 | modeled | `core/connect.qnt` `legalPair` + `main.qnt` `DPCI_I1Test`/`DPCI_I1CrossFamilyTest`; the priority asymmetry is moot by construction — a `DpciPair` holds one priorities value for both ends, so an asymmetric pair has no representation (`crates/dpaa2-api/src/families/dpci.rs`) | simulate | one-peer half verified 2026-11-30 (V-TIERC-S1-1 rev4): re-read on the portal leg, dpci.0 peered at dpci.1 with link down |
| DPCI-I2 | modeled | structural — the model carries no dpci options state | typecheck | moot by construction (V-DPCI-2's remaining target): the typed create is options-less — `CreateShape::Dpci` carries the priority count alone (`crates/dpaa2-api/src/families/dpci.rs`), so no create can state the flag |
| DPCI-I3 | modeled | `main.qnt` `DPCI_I3Test` + `families/dpci.qnt` createTriggersRescan=false | simulate | verified 2026-08-29 (V-DPRC-5 rev 1): the create command triggers no rescan, but the BSP's `autorescan=1` makes the dprc driver rescan on the MC's object-added interrupt, so a root-created dpci was bus-visible before the hook's explicit `dprc sync`; the MC law holds and the sysfs lag is a kernel setting to read, not assume |
| DPCI-I4 | board-settled | V-DPCI-1 | — | verified 2026-08-23 (V-DPCI-1 rev 2, 7/7): a bare GPP↔GPP pair created in a scratch container connected (issued against the root ancestor) and read back peered at 1 priority each — no platform gate |
| DPCI-I5 | modeled | `main.qnt` `DPCI_I5Test` (connect sets no link state) | simulate | verified (V-LINK-1: pair reads link-down after connect; consumer enable required) |
| DPDCEI-I1 | modeled | `intent/refuse.qnt` `TenantAbsent` (`intent-layer` task 1.3; alphabet coverage 235 traces, intent section below) | simulate | verified 2026-11-30 (V-TIERC-S1-1 rev4): the create probe answered `0x0` on both backends, so the hardware question stays closed (tier-c-families task 8.1 disposed the V-DPDCEI-1 unknown); the create face landed (V-LIFE-DPDCEI-1) and the API-version half is read: dpdcei reports 2.3, the module is linked into this firmware (V-READBACK-1, 2026-08-25) |
| DPDCEI-I2 | deferred | this change ph.4 generator | — | verified 2026-08-29 (V-GENDPL-1 rev 1, 4/4 + hook 1/1): the emitted dpdcei node carries `engine` only — the create-time priority is write-only, absent from `dpdcei info` and the DPL alike → `dpl-tape-out` (#14) |
| DPDCEI-I3 | deferred | this change ph.4 adapter (LAW 2; `DPSECI_I8Test` is the class witness) | — | — |
| DPDCEI-I4 | deferred | moot by construction: `DpdceiCfg` states engine and priority at create only, and the port carries no dpdcei setter, so no sequence the tool issues can mutate a dpdcei | — | — |
| DPDMAI-I1 | deferred | moot by construction: `DpdmaiCfg` states priorities and queue count at create only, and the port carries no dpdmai setter, so the only repair the tool can express is destroy+recreate; the consumer-unbind cost waits on DPDMAI-I3's trigger | — | — |
| DPDMAI-I2 | deferred | this change ph.4 adapter (LAW 6) | — | — |
| DPDMAI-I3 | deferred | trigger-anchored: reopens when a qdma-capable kernel joins the reference pair; V-DPDMAI-1 — the reference kernel registers no qdma driver (ADR-0008), so the consumer-shape coupling is unfalsifiable on this pair | — | unfalsifiable on the reference pair (V-LIFE-DPDMAI-1 rev 2: a bare dpdmai stays unbound with nothing to claim it); re-witnessed 2026-11-30 (V-TIERC-S1-1 rev4: the portal-created dpdmai.0 read back unbound) |
| DPDMAI-I4 | deferred | this change ph.4 generator | — | verified 2026-08-29 (V-GENDPL-1 rev 1): a dpdmai created `--priorities=2,4` is emitted as `priorities = <0x2>` — the priority *count* where the DPL grammar expects the list — so a re-applied DPL builds a different object; the dpci in the same container round-trips → `dpl-tape-out` (#14) |
| DPDMAI-I5 | board-settled | V-READBACK-1 (`dpdmai info` of a bare create, from the suite hook) | — | verified 2026-08-29 (V-READBACK-1 rev 2, steps 6/6, hook 10/10): the corrected hook confirms a bare dpdmai is 1 queue and 2 priorities on MC 10.39.0 (API 3.4); the model keeps the count unspecified, the number is on record |
| DPRTC-I1 | modeled | `families/dprtc.qnt` singleton + `main.qnt` `DPRTC_I1Test` | simulate | verified 2026-08-24 (V-DPRTC-1): refused No resources (0x8), `dprc show` byte-identical before/after |
| DPRTC-I2 | modeled | structural — LAW 5: both-stacks-configured is unrepresentable (single bind field) | typecheck | — |
| DPRTC-I3 | deferred | this change ph.4 adapter: no clock state readable via restool | — | — |
| DPRTC-I4 | deferred | settled by source: timestamping path outside object lifecycle — lifecycle-foreign to a port-surface change (`dpmac-typestate` design Non-Goals) | — | verified (reference DPC + 10.36 changelog) |
| DPRTC-I5 | modeled | structural — no create-config state carried (dpbp class) | typecheck | — |
| DPDBG-I1 | modeled | `families/dpdbg.qnt` RootOnly+singleton + `main.qnt` `DPDBG_I1Test`/`DPDBG_I1SingletonTest` | simulate | singleton half verified 2026-08-24 (V-DPDBG-1): No resources (0x8); non-root half restool-unreachable (create hardcodes the root) → raw-command probe under `mc-portal-backend` (#10) |
| DPDBG-I2 | modeled | structural — no debug-state observable exists in the model (formal-models spec scenario) | typecheck | — |
| DPDBG-I3 | deferred | this change ph.4 adapter (LAW 2: dump verified by artifact, never exit) | — | anchored 2026-08-24 (V-DPDBG-1): both dumps exit 0 with the artifact only in the MC log |
| DPDBG-I4 | modeled | `main.qnt` `DPDBG_I4Test` (bus-visible, driver-less, never kernel-bindable) | simulate | verified — `dprc show` face 2026-08-24 (V-DPDBG-1 trace 4/4); sysfs face 2026-09-14 (V-DPDBG-2 rev 1, 8/8, dprc-encapsulation task 6.1): bus node present at create via root autorescan, driver-less both unplugged and plugged, absent after destroy |

## Pool convergence laws (pool-objects task 1.3)

The `pool-objects` change's count-convergence and prune laws for anonymous P3
capacity (object-model.md §4; pool-objects design D3; formal-models req 2). They
live in the const-parameterized `families/pool_lifecycle.qnt` substrate and are
checked through the trio instantiations (representative: `dpbp_lifecycle`,
`families/dpbp.qnt`); `POOL_*` names are not baseline invariant candidates, so
they carry their own section here rather than a row in the 111-candidate table
above (the same convention the Intent/Raw/Identity law sections follow). The
five laws ride the `stateInvariants` conjunction (Apalache-marked); the
accept/refuse shapes are directed runs in the same module. The fifteen runs are
frozen for ITF-replay (`pnpm model:freeze-pool`) and replayed as conformance
twins against the `dpaa2-api` P3 count surface in
`crates/dpaa2-verify/tests/pool_replay.rs` (pool-objects task 4.1), so a Rust
predicate that drifts from the model census fails CI.

Task 3.9 (pool-objects design D10) splits the two custody facets the census had
collapsed — plugged (allocatable, DPBP-I2) distinct from drawn — so the
unplug-probe reclaim law runs at child scope (ADR-0020 decision 3): an unplug of
a drawn individual is refused, the refusal is the drawn signal; a plugged-free
individual unplugs then destroys, and the twins carry plugged explicitly. Root
capacity is grow-only (ADR-0020 decision 1); a departing port's surplus is never
reclaimed at runtime but rendered as typed reboot-required residue (ADR-0020
decision 2), one instance of the dpio grow-only residue (`families/dpio_lifecycle.qnt`
`seatDisposition`; `seatResidueReportedTest`), never a silent carve-out. The
shipped residue operand counts labeled-plugged capacity (`PoolFamilyDrift`
engine-side), where the model's `poolDisposition` reads the `managedCount` ghost
set — a recorded twin difference (ADR-0020 decision 2), not drift.

The module carries an environment adversary (pool-objects task 3.8): every
P-family model gains an environment section — here a non-reconciler `EXTERNAL`
consumer draws (the undeclared-cohabitant create stands in for another
construct's companion) — so the board-caught census divergences (the DPL-born
drawn folding and the other-construct companion folding, V-POOL-5/V-POOL-6) fail
offline first rather than on the board.

| Law | Name | CI rung | Anchors / ties |
|-----|------|---------|----------------|
| Census floor | POOL_CENSUS + `censusRefusesAtCeilingTest` | simulate + apalache + itf-replay | object-model.md §4; ADR-0011 census-first; DPBP-I7; the model stays static-bracket — the live-free `Counted` ceiling (dpbp's `bp` row is headroom, never a population bracket; plan-rollback capacity-census delta) deliberately has no model twin, and the `pool_lifecycle` unit tests plus V-CEIL-1 cover it; the dpcon `swpch.2wq` global row is Rust-face-only, its model twin deferred (V-DPCON-2; bead dpaa2-controlplane-qry) |
| Custody edge | POOL_CUSTODY | simulate + apalache + itf-replay | object-model.md §3; DPBP-I2 pool-entry precondition |
| DPL-born survive | POOL_DPL_SURVIVES + `prunePreservesDplBornTest` | simulate + apalache + itf-replay | pool-objects design D3; roadmap #14 (boot objects foreign); formal-models req 2 |
| Managed honesty | POOL_MANAGED_LIVE | simulate + apalache + itf-replay | pool-objects design D2 (count↔individual boundary) |
| Idempotent converge | POOL_IDEMPOTENT + `idempotentReconvergeTest` | simulate + apalache + itf-replay | pool-objects design D3; formal-models req 2 (level-triggered) |
| Free-only shrink | `freeOnlyShrinkTest` / `drawnNeverShrunkTest` | simulate + itf-replay | pool-objects design D3/D10; formal-models req 2 (surplus destroys free only, via the unplug probe) |
| Unplug-probe reclaim | `managedSurplusReclaimsTest` / `drawnNeverShrunkTest` | simulate + itf-replay | pool-objects design D10; DPBP-I2 (allocatable ⟺ plugged; probe-succeeds-on-plugged-free, probe-refused-on-drawn) |
| Root surplus is residue | `rootSurplusResidueTest` | simulate + itf-replay | ADR-0020 (root grow-only ⇒ root surplus refuses destroy, destroy=0, typed residue); pool-objects design D10 amendment; DPBP-I2 |
| Teardown ordering | `teardownWalkTest` | simulate + itf-replay | pool-objects design D10; formal-models req (consumers release before pool shrink) |
| dpio residue | `families/dpio_lifecycle.qnt` `seatDisposition` + `seatResidueReportedTest` | simulate | pool-objects design D4/D10; ADR-0008 §4 (grow-only seats; typed reboot-required residue) |
| ShrinkBelowDraw | `shrinkBelowDrawRefusedTest` | simulate + itf-replay | pool-objects design D3; formal-models req 2 (refusal, not a teardown) |
| Grow to count | `convergenceGrowTest` | simulate + itf-replay | pool-objects design D3 (deficit → create to the derived count) |
| Born-drawn netting | envBornDrawnNetsTest | simulate + itf-replay | pool-objects design D3; V-POOL-6 (the DPL-born nets out of the draw guard) |
| Foreign-drawn split | envForeignDrawnFoldsTest | simulate + itf-replay | pool-objects design D2; bead dpaa2-controlplane-960.21 (census `foreign_drawn` facet, replayed; count-level fold retired, `managed()==managedCount` exactly) |
| Foreign-drawn grow | envForeignDrawnGrowsTest | simulate + itf-replay | bead dpaa2-controlplane-960.21 (grow fires atop a drawn foreign; the count surface sees the true deficit) |
| Cohabitant reclaim | envCohabitantPrunedTest | simulate + itf-replay | pool-objects design D9 (single provider; convergence under interference) |

Not every guard arm rides a frozen trace. The root-scope suppression of
`shrinkBelowDrawAt` (root leaves residue rather than refuse — unit
`root_never_refuses_below_draw`), the probe-skipped `shrinkDestroyAt` refusal,
and `probeDpioAt`'s unplugged/already-probed refusal arms are simulate/unit
twins only (pool-objects PASS2-F7); the pool-objects design D12 same-run-rebuild
refusal (`dpni_rebuild`, `families/dpni_rebuild.qnt`) is simulate-only — its Rust side
rides `crates/dpaa2-tools/tests/convergence.rs` and V-MVP-1, with no ITF leg.

The dpseci census operators (`families/dpseci_lifecycle.qnt` `judgeCensus`, `censusDelta`,
`sigCensus` and the `census*` directed runs) are pure functions whose runs never
move `world` — an ITF freeze of them carries only the untouched `world` and no
census state, a ceremony trace pinning nothing (dpseci-hardening design D5,
synthesis S15). They are pinned instead by the model's directed census runs plus
the structurally isomorphic Rust twins and unit tests in
`crates/dpaa2-api/src/plan/dpseci.rs` (ADR-0002 §3). The world-mutating destroy
surface, by contrast, does move `world` (Absent → Created → Absent), so it is
trace-frozen as `destroySoleResizePathTest` and replayed by the
`crates/dpaa2-verify/tests/dpseci_replay.rs` arm.

## Intent invariants (intent-layer task 5.1)

These are the `intent-layer` change's own plan invariants
(`models/intent/invariants.qnt`, ids INTENT_I1–I10), the laws design D6 (ADR-0004) — and,
for INTENT_I10, ADR-0015 decision 5 — make unrepresentable/checkable in Rust.
Each row ties an invariant to the baseline and ADR anchors it derives from, the
same honesty mechanism the candidate ledger above applies to the family
invariants. The section is linted (R12) against `invariants.qnt` and ADR-0013 §6
both ways, so a drift fails in CI, not review. (INTENT_I10 lands here and in
`invariants.qnt` with task 3.3d, bead gqf.46; its ADR-0013 §6 mirror is carried
by the crate parcels that restore the cargo side.)

| Invariant | Name | CI rung | Anchors / baseline ties |
|-----------|------|---------|-------------------------|
| INTENT_I1 | containmentByTenant | simulate | object-model.md §1; dprc.md; ADR-0001 §4 |
| INTENT_I2 | edgesTypedAndSingle | simulate | object-model.md §2; DPNI-I9 |
| INTENT_I3 | companionsOnlyDerived | simulate | ADR-0012; design D6 |
| INTENT_I4 | emissionOrderLawful | simulate | object-model.md §5; ADR-0012 |
| INTENT_I5 | keysAreIdentities | simulate | ADR-0010 §4 |
| INTENT_I6 | provenanceClosed | simulate | design D6 (ADR-0004) |
| INTENT_I7 | feasibleAgainstCeilings | simulate (apalache-marked, front-end heap wall — bead gqf.26) | ADR-0011; design D2 |
| INTENT_I8 | companionCountsByRegime | simulate (apalache-marked, front-end heap wall — bead gqf.26) | ADR-0012 via companionDraw |
| INTENT_I9 | isolatedContainerPrivate | simulate (apalache-marked, front-end heap wall — bead gqf.26) | design D6a; task 2.6c |
| INTENT_I10 | positionIndependence | simulate | ADR-0015 decision 5; task 3.3d (bead gqf.46) |

## Intent alphabet coverage (intent-layer task 2.4)

The `intent-layer` random simulation counts how much of the refusal/warning
alphabet it reaches, the same honesty mechanism the ledger applies to the
board: a variant the alphabet cannot reach is a decision on record here, not
an omission. `pnpm model:coverage` runs `models/intent/alphabet.qnt` under
every invariant with one witness per outcome and structure dimension; the
counted run is seed 20260831, 12 steps, 3000 samples, dated 2026-09-01,
deterministic and reproducible — re-confirmed 2026-09-19 (dpni-typestate
task 6.1, bead dpaa2-controlplane-guu.9) with the `wQueueEnvelopeExceeded`
witness (bead guu.4a) in the command: every count below unchanged; recounted
2026-12-05 on quint 0.35.0 (bead dpaa2-controlplane-qhb), the counts below being
that run's. This section is the single authoritative copy
of the counts — `models/intent/alphabet.qnt` carries a pointer here, not a
second copy (ADR-0014, single-sourced by bead dpaa2-controlplane-9yy.11); the
check is re-running the seeded command. No invariant violated (the deep hunt
found no counterexample). Three widenings this counting drove are stated in the model:
`DPMACS` gained id 99 (absent from the inventory) so an Unanchored port is
drawable, `RATES` gained 40000 (no worker row) so UnknownRateClass fires, and
`FLOWS` gained 17 (past one dpseci's 16-queue-pair ceiling) so
CryptoFlowsOverDevice fires (task 2.6e).

- **Reached by the random alphabet** (traces of 3000, seed 20260831, re-run
  for the vocabulary-v2 25-variant refusal set — task 5.1): every anchor
  refusal (Unanchored 800, ReservedAnchor 1423, OverRate 1642), every fabric
  refusal (MemberUnresolved 1547, SelfMember 664, FabricNotKernelForwarded 335,
  PortTenantMismatch 571, UnsupportedEdge 157), DoubleClaimed 1151, the sizing
  refusals (UnknownRateClass 221, CoreBudgetExceeded 182), the extra refusals
  (ExtraNotCompanion 931, ExtraNotPositive 1053), both crypto-flows refusals
  (CryptoFlowsOverDevice 1059, CryptoFlowsNotPositive 1115), UnpricedDataplane
  1972, the three remaining pool/isolation refusals (PoolDataplaneMismatch 1199,
  PoolChain 1203, HolderNotPublic 1347 — the two illegal pool shapes
  `PoolWithoutRestricted`/`RestrictedWithoutPool` left the compile vocabulary in
  D1; restool-baseline, unrepresentable in `Isolation::Restricted { pool }`), TenantAbsent 580 (a
  Restricted tenant may name a pool holder never declared — referrer
  `Pool(drawer)`, D3; ADR-0002, reachable through `addTenant`), the parity refusal
  LinkSelfLoop 929 (equal `addLink` ends, D4; ADR-0003), and the UnknownCeiling warning
  3000; Accepted 3000, Refused 3000.
- **Structure dimensions reached** (traces of 3000): `wPublicTenant` 3000,
  `wCryptoPresent` 2799, `wExtraPresent` 2763, `wFabricPresent` 2698,
  `wThreeTenants` 2112, `wRestrictedTenant` 2243, `wLinkPresent` 2109,
  `wEventDrawn` 1972, `wMixedRates` 259.
- **Alphabet-unreachable, covered elsewhere** (0 traces): `ForeignAnchor` —
  the inventory marks no dpmac Foreign, covered by `unanchoredForeignTest`
  (`intent/main.qnt`, `invWithForeignDpmac7`); `Infeasible` — intents this
  small never sum past a REF_INVENTORY ceiling, covered by the vfabric
  overdrawn-pool twin (`scenarios/vfabric.qnt` `twinInfeasibleTest`,
  `Counted(5)`) and `infeasibleTest`; the two D4 (ADR-0003) parity twins `RenameDoubleClaim`
  and `KernelDeclared` — the alphabet draws no `renamed = { from }` clause and
  seeds only the reserved kernel (whose exact value is exempt), so neither
  fires here; covered by the directed `renameDoubleClaimTest` and
  `kernelDeclaredTest` (`intent/main.qnt`); `QueueEnvelopeExceeded` — the
  alphabet's derived per-dpni queue count never passes 32 (max T = 1 + 3·5 = 16
  over three ports, cpus fixed at 16), covered by the directed
  `queueEnvelopeExceededTest` (`intent/main.qnt`, bead guu.4a). The
  `UnmeasuredCombination` warning
  is reachable but unhit in 3000 samples (a clean accepted cross-class mix is a
  narrow draw — the sole Free 25G dpmac is 4); its shape precursor is counted
  (`wMixedRates` 259) and the warning is covered by `mixedRateClassWarnsTest`.
- **MAC-table sizing refusals** (`dpsw-typestate` task 2.1): the `MAC_TABLE_SIZES`
  draw (None, Some(2), Some(70000)) makes `MacTableOverflow` (a declared size whose
  product with the interface count passes the 16-bit `max_fdb_entries` bound) and
  `MacTableOnSoftwareFabric` (a size on a software-switched fabric) reachable;
  directed coverage lives in `intent/refuse.qnt` `macTableRefusals` and the Rust
  `compile_tests` twin; the seeded sweep reaches `wMacTableOverflow` 371 and
  `wMacTableOnSoftwareFabric` 900.
- **Empty-fabric refusal** (`dpsw-typestate` task 2.2): a Hardware fabric deriving
  zero dpsw interfaces is refused `EmptyFabric` — `MEMBER_LISTS`' empty list reaches
  the 0-port switch, so `wEmptyFabric` holds in 467 of 3000 traces; directed coverage
  lives in `intent/main.qnt` `emptyFabricTest` and the law `dpswDerivationLawful`
  (`intent/invariants.qnt`), which closes the only path to `max_fdb_entries = 0`.
- **Member-count bound** (`dpsw-hardening` M2, design D2): a Hardware fabric whose
  member count drives `max_fdbs` past its u8 field envelope (0..=255) is refused
  `FabricMemberOverflow` — the alphabet's `MEMBER_LISTS` never reach 256, so
  `wFabricMemberOverflow` is unhit in the random sweep; directed coverage lives in the
  Rust `compile_tests` twin and the law `dpswDerivationLawful` (`intent/invariants.qnt`),
  which fences the field envelope (`max_fdbs <= MAX_FDBS`).
- **Shared-uplink name resolution** (`dpdmux-typestate` task 3.1, design D5): the
  `addSharedUplink` draws reach `SteeringTenantUnresolved`, `UplinkUnresolved`,
  `ConsumerUnresolved`, `EmptySharedUplink` and `DuplicateConsumer`, plus the
  structure witnesses `wSharedUplinkPresent` and `wDpdmuxAccepted`; directed
  coverage lives in `intent/main.qnt` `sharedUplinkRefusalsTest`; the seeded sweep
  reaches `wSteeringTenantUnresolved` 1255, `wUplinkUnresolved` 2081,
  `wConsumerUnresolved` 1285, `wEmptySharedUplink` 427, `wDuplicateConsumer` 454,
  `wSharedUplinkPresent` 2715 and `wDpdmuxAccepted` 3. The frozen `sharedUplinkAcceptedTrace`
  (Ok) and `sharedUplinkRefusedTrace` (`EmptySharedUplink`) replay a non-empty
  `sharedUplinks` through the Rust `compile` (`intent/replay.qnt`,
  `crates/dpaa2-verify/tests/intent_replay.rs`; bead dpaa2-controlplane-dla.4).
- **Shared-uplink tenancy and envelope** (`dpdmux-typestate` task 3.2, design D5): the
  `addSharedUplink` draws reach `UplinkTenantMismatch` (1259 traces); `ConsumerOverflow` (472) is reached
  through the alphabet's bounded instantiation (`ALPHABET_NUM_IFS_ENVELOPE` = 2, the
  three-consumer draw) since no draw lists 65536 consumers; directed coverage lives in
  `intent/main.qnt` `sharedUplinkRulesRefusalsTest` and the Rust
  `refuse_shared_uplink_consumer_overflow` at the real 65535.
- **Co-located same-construct rows** (`matcher-unification` task 3.1, design D4): two
  tenants holding one construct's dpni rows in one container refuse
  `CoLocatedConstruct`; the alphabet's restricted tenants with links and fabrics
  reach it (`wCoLocatedConstruct`, 646 of 3000 traces at the seeded command);
  directed coverage lives in `intent/main.qnt` `coLocatedConstructTest` and the Rust
  `compile_tests` twins.

## Raw surface laws (task 3.3e)

The `intent-layer` change's config-surface laws (`models/intent/intent_raw.qnt`,
bead gqf.48). Before this module the model's state space began after the lossy
parse, so the gqf.39/gqf.40 bug class — a duplicated block, a dangling
reference, the reserved `kernel` declared — was unrepresentable and unstatable.
`RawIntent` mirrors the post-3.3b/3.3c/3.3d TOML surface — task 3.3d keyed ports
and links too (`[port.<name>]` / `[link.<name>]`, ADR-0015 decision 1), so a
duplicated port/link block is now a TOML key redefinition, unrepresentable, and
only a cross-family name collision still reaches DuplicateName — and `parse`
mirrors `crates/dpaa2-config/src/parse.rs`; these three named laws are checked over the
dirty raw alphabet (`models/intent/raw_alphabet.qnt`, `rawInvariants`), which
deliberately generates the near-misses today's guards hide. Not linted by R12
(these are surface laws, not the `INTENT_I*` plan invariants); the three law
names are linted by R16 against `intent_raw.qnt`'s named-invariants header both
ways, the same mechanism R15 applies to the identity laws (the `raw_conformance`
row names the Rust harness, outside the leg). The Rust
MBT-conformance rung serializes each frozen raw state to a TOML document on the
real `dpaa2-config` surface, feeds it through `parse_str`, and asserts the Rust
verdict (and, on the accepted arm, the resulting `Intent`) agrees with the
model's frozen `parse` — so a clause the model has and `parse.rs` forgot, or the
reverse, fails the harness (`models/intent/raw_replay.qnt` freezes the corpus,
`pnpm model:freeze-raw`; `crates/dpaa2-verify/tests/raw_conformance.rs` replays it).

| Law | Name | CI rung | Anchors / ties |
|-----|------|---------|----------------|
| Surface-refusal | parseOkWellFormed | simulate | ADR-0013 §2 (the constructs), §5 (the refusal vocabulary); parse.rs convert |
| No-surprise | acceptedSurvives | simulate | ADR-0013 §2 (extras additive, unordered — no collapse); design D5 |
| Near-miss-by-name | nearMissRefusedByName | simulate | ADR-0013 §5; parse.rs (reserved kernel, duplicate name, self-loop link, unresolved member, unknown family, dangling tenant) |
| MBT-conformance | raw_conformance | itf-replay | ADR-0013 §2/§5; parse.rs (verdict + accepted-`Intent` agreement, per-variant error matcher; the DEVIATION reconciled by any-match over the model set) |

Every near-miss the dirty alphabet reaches (seed 20260905, 10 steps, 2000
samples, re-run for the vocabulary-v2 raw-layer changes — task 5.1; recounted
2026-12-05 on quint 0.35.0, bead dpaa2-controlplane-qhb):
`wReservedKernel` 1551, `wRawLinkSelfLoop` 472 (the raw `RawLinkSelfLoop`,
Raw-prefixed since compile now owns a `LinkSelfLoop`, D4; ADR-0003), `wRawMemberUnresolved`
1155, `wUnknownExtraFamily` 781, `wTenantAbsent` 1973, `wPoolWithoutRestricted`
751, `wRestrictedWithoutPool` 436, `wNonPositiveExtra` 1064, `wNonPositiveRate`
1322, `wRenamedFromDeclared` 70; `wRawAccepted`/`wRawRefused` both 2000. No law
was violated.

- **`wDuplicateName` 0 (recorded unknown, covered elsewhere)**: once ports and
  links are keyed (task 3.3d), an intra-family duplicate is unrepresentable, and
  the only DuplicateName path left is a name shared across families. The dirty
  alphabet's port/link/fabric name pools are disjoint, so that cross-family
  collision is unreachable in the random sweep; it is covered by the directed
  `rawDuplicateNameTest` (a port and a fabric of one name, `intent_raw.qnt`) and
  its frozen `rawDuplicateNameTrace` — never a silent gap, the same honesty
  mechanism `wForeignAnchor` uses on the intent side.

- **Shared-uplink stanza (directed, frozen)**: `rawSharedUplinkAcceptedTrace`
  (accepted), `rawSteeringTenantUnresolvedTrace` (`SteeringTenantUnresolved`) and
  `rawUplinkAndConsumerUnresolvedTrace` (`UplinkUnresolved` and
  `ConsumerUnresolved`) carry a non-empty `[shared_uplink.<name>]` through the raw
  mirror; `raw_conformance` requires the three kinds in the corpus (bead
  dpaa2-controlplane-dla.4). The seeded sweep reaches them too:
  `wRawSharedUplinkPresent` 1563, `wRawSharedUplinkAccepted` 2,
  `wRawSteeringTenantUnresolved` 947, `wRawUplinkUnresolved` 1411,
  `wRawConsumerUnresolved` 1345.

- **`wKernelDeclared` 1551, `wRawPortPresent` 1601, `wRawLinkPresent` 1568,
  `wRawFabricPresent` 1581, `wRawExtraPresent` 1613 (structure-dimension
  witnesses)**: record whether structure facets are present in the sweep,
  orthogonal to refusal coverage; counts from the pinned seed-20260905 run.

## Identity-across-time laws (intent-layer task 6.4)

The `intent-layer` change's identity-across-time laws (`models/intent/match.qnt`'s
two-pass, anchor-first/label-second matcher, ADR-0015 decisions 8-12 and 15). They pin
what the ladder owes as an operator edits a live intent: a rename relabels rather
than destroys, a rewire is never mistaken for a rename, the board is a fixpoint,
and no object outside an edit's cone is disturbed above hitless. Each law is
checked three ways: the directed tests in `match.qnt`, the random edit-alphabet
sweep (`models/intent/edits.qnt`, invariant `identityLaws`), and the Rust twins —
the matcher's directed law twins (`crates/dpaa2-api/src/matcher.rs`), the property
tests over generated real construct names
(`crates/dpaa2-verify/tests/intent_identity_props.rs`), and the frozen-trace MBT
replay (`crates/dpaa2-verify/tests/intent_edit_replay.rs`, replaying the three
committed `editsSweep` traces frozen by `pnpm model:freeze-edits`), plus the
composite-key replay (`crates/dpaa2-verify/tests/intent_key_replay.rs`, replaying
the committed `editsKeySweep1`-`3` and `editsDupSweep1` traces of the extended
edit alphabet; design D3, matcher-unification). The table is
linted by R15 against `match.qnt`'s named law defs both ways — a law the model
names and the table forgets, or a table name the model does not name, fails in CI
— the same mechanism R12 applies to the plan invariants.

| Law | Name | CI rung | Anchors / ties |
|-----|------|---------|----------------|
| Frame | frameLaw | simulate + property + itf-replay | ADR-0015 decision 12 (disruption class); decision 8 (ordinal-free frame) |
| Rename-inert | renameSelfNeutralizes | simulate + property + itf-replay | ADR-0015 decision 10 (rename is told, a single commit) |
| Fixpoint | convergeIdempotent | simulate + property + itf-replay | ADR-0015 decisions 9-11 (the ladder's fixpoint) |
| Swap | swapCorrect | simulate (swap action's reachable shape + directed `swapCorrectTest`) + property + itf-replay | ADR-0015 decision 10 (the rename-swap counterexample) |
| Injective | matchInjective | simulate (directed `injectiveTraversalTest`) + property + itf-replay (`intent_key_replay`) | ADR-0015 decision 15 (the label passes claim injectively); design D3 (matcher-unification) |

Counted sweep (`pnpm model:coverage` third leg: `models/intent/edits.qnt`, seed
20260905, 16 steps, 2000 samples; run 2026-12-05 on quint 0.35.0, bead
dpaa2-controlplane-qhb). No law was violated. Every
interesting shape is reached (traces of 2000): `wSynced` 2000, `wIntentTwo` 1297,
`wIntentThree` 469, `wBoardTwo` 1713, `wAnchoredPresent` 865, `wUnanchoredPresent`
1954, `wRenamePresent` 1400, `wSwapPresent` 382, `wDriftPresent` 1199,
`wPendingCreate` 865, `wPendingRemove` 1747. The six witnesses of the extended
edit alphabet (design D3; matcher-unification) are reached too: `wMultiValuedPresent`
210, `wMultiValuedWired` 18, `wColocatedPresent` 16, `wMultiValuedOnBoard` 1166,
`wPeerDrift` 13, `wBoardDuplicate` 995.

- **Ambiguity refusal directed-only (decision 11, a recorded unknown)**: the
  ambiguity refusal needs two unanchored same-family objects drifted with differing
  configs before one converge, but strict perturb/converge alternation drifts at
  most one object per converge (a lone drift is always a single candidate, repaired
  hitless), so it is unreachable in the sweep and is covered by `ambiguityRefusesTest`
  (`match.qnt`) — a recorded unknown, the same honesty mechanism `wForeignAnchor`
  uses on the intent side.
- **Label-collision refusal directed-only (design D3; matcher-unification, a
  recorded unknown)**: siblings of one construct carry equal configs by
  construction, so their label collisions always take the fungible arm in the
  sweep; the config-differing refusal is covered by `collisionRefusesTest`
  (`match.qnt`).
- **`labelConfigRung` narrowing directed-only (design D3; matcher-unification, a
  recorded unknown)**: the narrowing arm binds each claimant to the colliding row
  of its own config, which needs rows of differing config under one label; the
  sweep's equal-config siblings never present that shape, so it is covered by
  `collisionConfigKeyTest` (`match.qnt`).

## Matcher rung → witness ledger (bead dpaa2-controlplane-a9a)

Every stage of `match.qnt`'s `matchRelation` and its arms, mapped to what witnesses
it: a directed `run` in `match.qnt`, a Rust `twin` test in
`crates/dpaa2-api/src/plan/matcher.rs`, a frozen `trace` under
`models/traces/intent/`, a `sweep` witness of `edits.qnt`, or a `honesty` entry in
`edits.qnt`'s DELIBERATELY DIRECTED-ONLY block. Linted by R17: a stage with no row,
a row naming no stage, or a witness that does not exist fails in CI. The replay's
verdict arms (plan, renamed plan, refusal, synced re-match plan and refusal) are
reach-asserted over the frozen traces by `key_traces_reach_every_verdict_arm`
and per trace by `each_key_trace_keeps_its_reach` (`intent_key_replay.rs`); every converge refusal there is a stage-0 duplicate
(`editsDupSweep1`), the label and ambiguity refusals being directed-only.

| Rung | Arm | Witnesses |
|------|-----|-----------|
| duplicateRefusals | stage 0: a singleton-family duplicate refuses before any rung binds | `run:duplicateSingletonRefusesTest` `twin:duplicate_singleton_refuses` `sweep:wBoardDuplicate` `trace:editsDupSweep1` |
| exclusionSet | pass-1 contested rename source, deferred to pass 2 | `run:swapCorrectTest` `twin:swap_correct` `sweep:wSwapPresent` |
| anchorRung | the anchor binds whatever the name | `run:anchorRenameFreeTest` `twin:anchored_rename_free` `sweep:wAnchoredPresent` |
| anchorRung | a moved anchor falls to create + remove | `run:rewireIsDisruptiveTest` `twin:rewire_is_disruptive` |
| peerRung | the wire beats the min-handle tie-break | `run:peerSelectsTest` `twin:peer_selects` `sweep:wPeerDrift` |
| peerRung | each claimant takes its own wire, injectively | `run:injectiveTraversalTest` `twin:injective_traversal` `sweep:wMultiValuedWired` |
| labelPass1 | one-config candidates bind by min handle | `run:collisionFungibleTest` `twin:collision_fungible` `sweep:wMultiValuedOnBoard` |
| labelPass1 | mixed-config candidates defer | `run:collisionConfigKeyTest` `twin:collision_config_key` |
| labelPass2 | the rename widening binds and records `renamed` | `run:plainRenameBoundaryTest` `twin:plain_rename_boundary` `sweep:wRenamePresent` |
| labelPass2 | bounded: the least handle of a duplicated source | `run:renameBoundTest` `twin:rename_pass_binds_least_handle` |
| labelConfigRung | a colliding row of the claimant's own config binds | `run:collisionConfigKeyTest` `twin:collision_config_key` `honesty:labelConfigRung` |
| labelRefusals | colliding rows still differing in config refuse | `run:collisionRefusesTest` `twin:collision_refuses` `honesty:collisionRefusesTest` |
| labelFungibleRung | colliding rows left of one config bind by min handle | `run:labelFungibleRungTest` `twin:label_fungible_rung_binds_min_handle` |
| ambiguityRefusals | a label-blind scope of mixed configs refuses | `run:ambiguityRefusesTest` `twin:ambiguity_refuses` `honesty:ambiguityRefusesTest` |
| leftoverRung | an interchangeable label-blind remainder binds | `run:indiscernibleArbitraryTest` `twin:indiscernible_arbitrary` |
| leftoverRung | a lone drifted label repairs | `run:driftRepairTest` `twin:drift_repair_hitless` `sweep:wDriftPresent` |

## dpni create-surface invariants (dpni-typestate task 1.1)

The `dpni-typestate` change's create-option surface laws
(`models/families/dpni_lifecycle.qnt`'s `dpni_lifecycle` module, bead
dpaa2-controlplane-guu.1). They pin the family's create envelope as the Rust
typestates grow: the twelve live options stay in their restool ranges, the two
board-verified consumer profiles are total over the intent vocabulary, the
eleven dead options and `num_rx_tcs` are unrepresentable, and `dist_key_size` is
write-only. Each is a named invariant in the module header and checked on the
model ladder; the six are the `stateInvariants` conjunction, Apalache-marked
under `pnpm model:verify` per the DoD model gate (dpni-typestate design D8).
The two observation laws entered at the task-5.2 sitting (bead
dpaa2-controlplane-guu.8): the MC silently clears two option bits and couples
the sizing fields to their gating flags, so `observe` predicts the board
read-back, not the request.
Anchored to the baseline the module traces (`docs/baseline/dpni.md`) and the
ADR-0002 structural-isomorphism law — the same honesty mechanism the candidate
ledger applies to the family invariants. The write-only law is DPNI-I12's model
face; its candidate row above now reads `modeled`.

| Invariant | Name | CI rung | Anchors / baseline ties |
|-----------|------|---------|-------------------------|
| Create-range refusal | CreateRangeRefusal | apalache | dpni.md "Option inventory" ranges; dpni-typestate design D2 |
| Profile totality | ProfileTotality | apalache | dpni.md "Intent mapping"; ADR-0012; dpni-typestate design D3 |
| Dead-option parity | DeadOptionParity | apalache | dpni.md "Dead options"/"Never settable"; dpni-typestate design D2 |
| Write-only field law | WriteOnlyDistKeySize | apalache | dpni.md "Attribute mutability" (DPNI-I12); dpni-typestate design D4; verified (V-DPNI-8, 2026-09-19) |
| Cleared-bits observation | McClearedFlags | apalache | dpni.md "Option inventory" + register #6/#8 (answered and folded in at bead dpaa2-controlplane-guu.9); verified (V-DPNI-7/V-DPNI-9, 2026-09-19) |
| Sizing-coupling observation | SizingCoupledToFlags | apalache | dpni.md "Option inventory" + register #3 (answered and folded in at bead dpaa2-controlplane-guu.9); verified (V-DPNI-5/V-DPNI-8, 2026-09-19) |

## Orchestration invariants (resource-aware-orchestration task 1.2)

The resource-aware-orchestration change's own ensure-pipeline obligations
(`models/orchestration/pipeline.qnt` `orchestration`, ADR-0023). They are not
baseline family-document candidates, so they carry their own section here rather
than a row in the candidate table above (the convention the Pool/Intent/Raw law
sections follow). ORCH-I1/I2/I3/I5/I7 ride the `stateInvariants` conjunction
(Apalache-marked, `pnpm model:verify` at `--max-steps=1`, 32.6 s wall for this model under quint 0.35.0 and Apalache 0.62.4 —
no bound trim needed at the 5→9 family growth) and the simulate rung
(`pnpm model:simulate`, 20 steps × 200 samples). ORCH-I4 is liveness — stated in
the model header as the bounded-convergence claim under eventual-environment-
quiescence fairness (ADR-0023 design D7) and witnessed by `convergeTest`, not a
`--max-steps=1` safety conjunct. ORCH-I6 (confluence) rides the simulator rung
only as `ORCH_I6_pairwise` (`pnpm model:confluence`, in `model:validation` after
`model:retro-orch`), deliberately NOT in `stateInvariants` — the full treatment
stays behind the ADR-0023 revisit trigger (resource-aware-orchestration task 7.1).
Sixteen directed runs are frozen for ITF replay (`pnpm model:freeze-orch`,
in `models/traces/orchestration/`); the dpaa2-verify registry
twin replays them against the engine's pass schedule at
resource-aware-orchestration task 3.2, and on every verdict transition it
re-derives the verdict through the Rust `admit` from the prior census
(orchestration-hardening design D2) — structural row agreement alone is not
conformance, so a re-frozen trace that smuggles a budget-law change fails the
replay. `fdbRefusesTest` closes the envEatFdb directed-run gap — the environment
eats the dpsw FDB bracket and the next admission refuses the lone dpsw create,
the lane that stands the re-derivation trip wire. `teardownPruneTest` closes the
prune-lane gap (orchestration-hardening design D3) — the `envOrphan` environment
action withdraws an intent's claim on a converged construct, so the prune fires
and the container dprc drains only once its resident is gone (ORCH-I7's teardown
half, no longer vacuous). A pool object placed at root is plugged and
allocator-claimed, so `pruneEnabledOn` does not reach its orphan: it stands as residue
(ADR-0020 decision 4, the engine's `RootScope` prune), witnessed by
`rootPoolOrphanStandsTest`. The model also carries the mid-run failure dispositions
(plan-rollback design D6/D8): `doRollback` (the default policy) unwinds the
run-journal projection — the current loop's executed actuations (creates and the
switch-port wire), `applyCreate`/`applyWire` appending and `observe` resetting — in
fixed reverse order. The reversal follows placement, as the engine's `reverse` does
(ADR-0020 decisions 1-3; bead dpaa2-controlplane-t799.7): the plan places each
construct (`parent`, seeded from `CHILD_PLACED`; `setParent` moves a missing family of
`PLAN_PLACED` — dpni, the four pool families and dpdmux; the dprc and the dpsw stay at
root — before admission, and each `JCreate` records the placement).
`rootDpniWithoutContainerTest` places dpbp and dpni at root, where both converge while
the dprc is still Missing. A pool create placed in
the root is typed `residue` (the object, its drawn plan and its budgets stand); every
other create is destroyed and its draw returned (a dpio returns no pool draw). The wire
clears only when the same journal holds the dpsw create; on an earlier dpsw the edge
stays wired, as the engine reports it unreversed. `doAbort` stops and leaves the
executed prefix (the wire stays wired). Both fire only on an
`anyOvercommit` state (every create guard but the budget draw) under their policy.
`overcommitRollbackTest` (child dpio and dprc unwind, no residue)/`overcommitAbortTest`
witness the two lanes end-to-end, `rootPoolResidueRollbackTest` the root-placed dpbp
kept as residue, and `earlierSwitchWireRollbackTest` the wire on a loop-1 dpsw kept;
`refusedUndoStrandsContainerTest` a refused undo leaving a child dpbp, its draw and
its dprc standing, and `prunedCreateNotRefundedTest` a create pruned in its run refunded once
(bead dpaa2-controlplane-t799.8.2); all six are frozen in `models/traces/orchestration/`
(plan-rollback design D8/D10) and the dpaa2-verify twin replays it through
`check_pair`, re-deriving both the admitted verdict and the next-admission refusal
through the Rust `admit` and the rollback step through the engine's `reverse` (`orchestration_replay.rs`), so the replay's exact-dir pin
now stands at the sixteen below. The abort lane's further offline
evidence is the fake-MC drain simulation (`crates/dpaa2-verify/tests/rollback_overcommit.rs`,
which drives both dispositions). The occupancy environment actions (envOccMac,
envOccFree, envOccSwitch) and envDrift carry no directed run of their own
(envOrphan's lane is teardownPruneTest); their recorded cost is the simulate rung
above (20 steps times 200 samples) and the handoverSafeTest/envInterferenceTest
lanes that exercise them in passing.

The model is the census-schema projection (ADR-0023 design D11): per-construct
status, the switch-port edge, dpmac driver occupancy, the two board-proven
budgets (container pools, dpsw FDB) and the pending plan multisets, parametric
over the family table shared with `core/types.qnt`. The table carries the full
derived vocabulary (`core/types.qnt` `DERIVED_FAMILIES`: dprc, dpni, dpbp, dpio,
dpcon, dpmcp, dpseci, dpsw, dpdmux) plus the DPC-born dpmac, so no family the intent can
derive surprises the resource-aware-orchestration task 3.2 twin (which keys the
Rust dispatch table by exactly that vocabulary, dpmac the twin's only exemption);
`init` derives every family-keyed map from `TABLE_FAMS`, and the init pool budget
is 4, one over the three reclaimable pool companions' gross draw of 3 (dpbp, dpcon
and dpmcp — dpio is exempt as spent headroom that never refuses, ADR-0003 §7), so
an eaten-pool squeeze consumes the slack before admission refuses. Guards carry the
census-read/live-read discipline (ADR-0023 design D9): exactly one guard is
live-read — the dpmac occupancy gating the switch-port wire — read from the live
`occ`, never the `censusOcc` snapshot; all budget counts are census-read with the
firmware backstop. `setPolicy` rides the frozen `overcommitAbortTest` and `setParent`
the frozen `rootPoolResidueRollbackTest`, `rootPoolOrphanStandsTest` and
`rootDpniWithoutContainerTest`; the simulator and the Rust
`FailurePolicy`/CLI tests cover them too.

| Invariant | Name | CI rung | Anchors / ties |
|-----------|------|---------|----------------|
| ORCH-I1 | `ORCH_I1` completeness / no dead family + `unimplementedRefusesTest` | simulate + apalache | ADR-0023 design D3/D10; the dpsw-typestate gap class (bead dpaa2-controlplane-dbf.19); masking retro-oracle at resource-aware-orchestration task 2.1 |
| ORCH-I2 | `ORCH_I2` order as guards (live-read handover) + `handoverSafeTest` | simulate + apalache | ADR-0023 design D4/D9; docs/upstream/phylink-dpni-churn-crash.md; the reachable-without-live-read half at resource-aware-orchestration task 2.2 |
| ORCH-I3 | `ORCH_I3` admission soundness, restated under rollback (budget never negative AND `reverted implies verdict == Unjudged`, so a rolled-back run cannot re-dispatch before re-admission — no apply/rollback oscillation) + `admissionRefusesTest`/`stableRefusalTest`/`fdbRefusesTest` (the FDB-side refusal lane) + `overcommitRollbackTest`/`overcommitAbortTest` (the two mid-run dispositions end-to-end, next admission refuses at planning time) + `rootPoolResidueRollbackTest`/`earlierSwitchWireRollbackTest` (net identity up to the root pool residue and an edge on an earlier dpsw) + the Rust `admit` verdict re-derivation on every frozen transition (orchestration-hardening design D2) | simulate + apalache + itf-replay | ADR-0023 design D5/D8 (gross draw, stable refusal); plan-rollback design D8 (rollback action, ORCH-I3 restated); ADR-0011 budgets; the MC-global bp row (`globalPoolFree`) is drawn by dpbp and dpdmux creates alike (`GLOBAL_ROWS = Set(Dpbp, Dpdmux)`, 1 per dpdmux create per V-DPDMUX-3 rev 1; the Rust `admission.rs` `GLOBAL_ROW_OF` twin keys the refusal by the row); V-DPSW-2 (the FDB bracket is dpsw-object-granular — a switch-port wire draws no unit); ADR-0003 §7 (dpio spent headroom, exempt from the pool fold); ADR-0020 decisions 1-2 (a root pool object is the irreversible rollback residue) and decision 3 (a child one is destroyed); the offline rollback suites `crates/dpaa2-verify/tests/rollback_overcommit.rs` (the fake-MC drain simulation, both the rollback and the abort disposition), `crates/dpaa2-cli/tests/intent/apply/failures.rs` (the operator-report pins) and `crates/dpaa2-verify/tests/rollback_preflight.rs` (the V-ROLLBACK-1 operand and staging pin); the board suite V-ROLLBACK-1 — its machinery board-proven (rev 3), its live mid-run witness deferred to a second portal transport (ADR-0024), with the `models/board/README.md` ledger row the authority; the adjacent aged-board ceiling conflation (bead dpaa2-controlplane-b4c) resolved by the plan-rollback capacity-census delta (task 12.2) |
| ORCH-I4 | bounded convergence (liveness) + `convergeTest` | simulate (directed) | ADR-0023 design D7 (eventual-environment-quiescence fairness); stated in the model header, not a `--max-steps=1` conjunct |
| ORCH-I5 | `ORCH_I5` quiescence / no churn | simulate + apalache | ADR-0023 "Quiescence"; ADR-0008 level-triggered idempotence |
| ORCH-I6 | `ORCH_I6_pairwise` confluence (bounded pairwise diamond over the engine-pass alphabet) | simulate (`pnpm model:confluence`, 20 steps × 200 samples; 37-pass alphabet → 666 distinct pass-pairs judged per state, the PPrune pairs now non-vacuous since `envOrphan` makes Orphan reachable; the pass alphabet is unchanged — the orphaning action joins the env set, not the alphabet) | ADR-0023 design "ORCH-I6"; orchestration-hardening design D3; resource-aware-orchestration task 7.1; simulator-only (not `stateInvariants`); full treatment stays behind the ADR-0023 revisit trigger |
| ORCH-I7 | `ORCH_I7` containment order (a construct the plan places in the child dprc, `parent`, is converged-or-drifted only while its container dprc is converged; `CHILD_PLACED` dpni/dpbp/dpio/dpcon/dpmcp is the default placement) + `convergeTest`/`handoverSafeTest` (create order: dprc before its residents) + `teardownPruneTest` (the teardown half: an orphaned construct pruned, the dprc draining only once its resident is gone — no longer vacuous) + `rootDpniWithoutContainerTest` (root-placed dpbp and dpni converge without the dprc) + `rootPoolOrphanStandsTest` (a root pool orphan stands, ADR-0020 decision 4) | simulate + apalache + itf-replay | ADR-0023 design D4 (companions ≺ object ≺ edges; reverse on teardown); orchestration-hardening design D3 (Orphan reachable via `envOrphan`); ADR-0004 containment (child-placed constructs home inside the child dprc); ADR-0020 decisions 1-3 (placement) |
| BLOCKERS_EXACT | `BLOCKERS_EXACT` named blockers tied to the guards (for every pass, `passEnabled` holds exactly when `blockersOn` names no blocker; for every family, `overcommitAt` holds exactly when `BudgetShort` is the create's only blocker) + `announcePass` (a run's refused or judging step announces its pass and blockers, and the announce fires only when the claim equals `blockersOn`): `admissionRefusesTest`/`unimplementedRefusesTest`/`earlyConsumerRefusedTest` and every rollback/abort run | simulate + apalache + itf-replay (`orchestration_replay` re-derives each claimed blocker) | bead dpaa2-controlplane-t799.8.2 (the frozen trace names why a step is refused); ruling R-QLM-55 (admissionRefusesTest tightened to the admission refusal alone) |
| Mask-a-family retro-oracle | `orchestration/retro_oracle.qnt` `ORCH_I1_maskNone` (unmasked baseline, green) + `ORCH_I1_maskDprc/Dpni/Dpbp/Dpio/Dpcon/Dpmcp/Dpsw/Dpmac/Dpseci/Dpdmux` (each masked table row red — the full derived vocabulary plus dpmac) driven by `models/helpers/orch-retro-oracle.py` (`pnpm model:retro-orch`) | simulate (expect-red) | ADR-0023 design D3/D10; the dpsw-typestate/dpseci gap class (bead dpaa2-controlplane-dbf.19); resource-aware-orchestration task 2.1 |
| Handover live-read pair | `orchestration/retro_oracle.qnt` `handoverSafe` over the shipped `step` (switch-wire-over-MacHeld unreachable, green) vs `stepCensus` (live-read replaced by the `censusOcc` snapshot, reachable, red) via `pnpm model:retro-orch` | simulate (expect-red) | ADR-0023 design D9; docs/upstream/phylink-dpni-churn-crash.md; resource-aware-orchestration task 2.2 |
| Rollback re-apply pair | `orchestration/retro_oracle.qnt` `ORCH_I3` over the shipped `step` (a rollback resets the verdict to Unjudged, re-dispatch waits on re-admission, green) vs `stepReapply` (`doRollbackReapply` leaves the verdict Admitted — re-applying the drained plan without re-admission, reachable, red) via `pnpm model:retro-orch` | simulate (expect-red) | plan-rollback design D8 (ORCH-I3 restated, no apply/rollback oscillation) |
| Masked-global-row pair | `orchestration/retro_oracle.qnt` `ORCH_I3` over the shipped `step` (re-admission after a rollback reads the MC-global row and refuses, the verdict stays Unjudged, green) vs `stepGlobalBlind` (`doRollbackGlobalBlind` re-admits on the census rows alone, so a hardware-side drain re-dispatches and rolls back again — the rev-3 thrash, reachable, red) via `pnpm model:retro-orch` | simulate (expect-red) | plan-rollback design D9 (the global ledger in the model; the rev-3 blindness witness) |

Deliberately unmodeled in this projection, each a decision on record (ADR-0023):
family internals (trusted atomic status transitions under assume-guarantee
layering — their own models and twins carry them, ADR-0019); concurrent portal
scheduling (dispatch stays serialized, an ADR-0023 revisit trigger owned by
`mc-portal-backend` (#10)); net admission counting planned frees (gross draw only
per ADR-0023 design D8, a named revisit trigger); budgets beyond the two
board-proven ones (bpid space, qbman seats, portal counts join with the change
that proves each, ADR-0023 Consequences); the engine's edge passes outside the
pass alphabet (`converge_links`, the dpni↔dpni cross-dprc wire — and #12
dpdmux's edge passes once they land — consume edges, not plan-entry families,
and draw no budget, so the ORCH-I6 pairwise diamond over the pass alphabet
deliberately excludes them); and ORCH-I6's full confluence treatment (behind the
ADR-0023 revisit trigger, bounded pairwise only here).

## Backend routing contract (portal-carried-surface task 1.3)

The routing contract for one dispatcher driving two transports mid-migration
(`models/orchestration/backend_routing.qnt` `backend_routing`,
portal-carried-surface design D6). Each operation's row is its typed
per-family step list, never restool's
wire footprint; the routing rule (each step rides its family's ledger backend) retires
with the campaign. It is a pure law over the 1024 ledger states of the ten campaign
families (core `FAMILIES` less tier C) and 41 operation rows (the 38 `McControl`
methods, `pool_destroy` once per pool family), so it carries no simulate or Apalache
rung. A step is refused only when it rides the portal while its family's rows name
restool. The walk (portal-carried-surface design D3) is frozen for replay
(`pnpm model:freeze-routing`, in `models/traces/backend_routing/`); the
`crates/dpaa2-mc/src/dispatch.rs` replay
(in `pnpm model:replay`) re-derives each method's owner by single-family flips,
each state's verdicts from its routes, and each split from the dispatch's own
carriers, and pins the cross-family composites still backend-local as an exact
`PENDING` list that each dispatch-altitude slice shrinks
(portal-carried-surface design D4).

| Invariant | Witness | Lane | Anchor |
|---|---|---|---|
| noRefusedLeg | `noRefusedLeg` + `campaignTest` (every walk state) + `exhaustiveLawTest` (all ledger states) | quint test + itf-replay | portal-carried-surface design D4/D6; the formal-models spec delta |
| singleNeverSplits | `singleNeverSplits` + `campaignTest` + `exhaustiveLawTest`; `wholeSplitsTest` (whole routing splits `dpio_create` ahead of dprc, never a single-family row) | quint test + itf-replay | portal-carried-surface design D4/D6; the formal-models spec delta |

## Journal conformance oracle (trace-consolidation task 6.1)

A driven run journals its own wire actuations: drive `--journal <path>` weaves
the `Recording` layer over the walked backend through the wire-primitive port
(`impl WireControl for Recording<B>`, ruling R-5.2-6), whose wire mapping is
1:1 with the `McControl` mapping so journaling keeps one residence (ADR-0027).
Failed or refused primitives journal nothing, and kernel binds ride below the
seam, so a witness lawfully carries no bind rows. The offline `Conformance`
subcommand in dpaa2-verify triages that witness against a frozen trace init
view (ADR-0025): it lifts the journal through both machines' alphabets
(lifecycle and orchestration) with verbs resolved in-pass, files every
unliftable step as a first-class finding, and twin-replays the lifted trace
with rule-6 verdict re-derivation now twinned offline on both machines (the
lifecycle check joins the orchestration `check_pair`). The checks are
three-valued: the journal is a selective witness (plug/visibility and
verdict/budget state are never journaled), so they refuse only what the fold
refutes and name every unknown typed.

A refusal is first disposed against the ADR-0028 indicator catalog
(`data/dpaa2/lx2160a/indicators.cue`) over the refusing entry's capture and
attempt witnesses before any finding is filed. The triage has three exits and
never fails a build: an admitted trace promotes into the gating corpus
`data/dpaa2/lx2160a/conformance/`, a sighting emits a merge-ready CUE row, and
a novel refusal emits a finding payload. Promoted entries conform to the
`#PromotedTrace` CUE schema (`data/dpaa2/schema.cue`), which shares its refusal
fixtures with the serde DTOs, and
`crates/dpaa2-verify/tests/conformance_corpus.rs` replays every entry
row-by-row as a standing gate. The first live entry is
`vlifeDpni1-journal-rev1` (suite V-LIFE-DPNI-1-journal rev 1, pass 9/9,
observed-live).
