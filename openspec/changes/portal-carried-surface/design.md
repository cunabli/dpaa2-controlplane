# Design

## Context

See proposal.md — Why. The inventory this change works from is banked on
bead dpaa2-controlplane-asq: the portal carries 6 of 38 `McControl`
composite methods (the S2/S3 slice — root census, `observe_dpmac`, the
dpni actuation set), and `DispatchMc` routes every composite by owning
family, so each flip exposes that family's uncarried composites to
production. The mc-portal-backend campaign (its D8 order, its D19
observe-differential signal, its livediff instrument) is in flight and
this change slots under it: carry slices here, sittings there. Archive
order follows the work order: mc-portal-backend archives first (its
campaign completes once the slices land here), so this change's
mbt-harness MODIFIED delta finds the D19 requirement already in the base
spec.

## Goals / Non-Goals

Goals:

- Every family the ledger can flip has its consumed composite surface
  carried before its sitting, enforced by a compiled precondition — so
  each family flips exactly once, after its whole ladder stands, never
  twice.
- The D19 observe differential becomes implementable and lands in the
  livediff instrument.
- The carried surface is complete enough at campaign end to found the
  DPL-generation work (boot reification).

Non-Goals:

- DPL/DPC generation itself — its own future change; this change only
  leaves the composite surface it will stand on.
- Wire-primitive encoders — those stay in mc-portal-backend (the dpmac
  create/destroy arms ride its 7.2 round).
- New capture machinery — the tap and referee are mc-portal-backend's.
- The tier-C families (dpaiop, dpci, dpdcei, dpdmai, dprtc, dpdbg) —
  per-family changes under roadmap #13, climbing the same ladder with
  this change's machinery reused.
- CLI/script workflow parity (the ls-addni/ls-listmac/ls-delete
  surface) — out of scope by ruling; the parity map is the ledger plus
  the tier-C ladders, nothing else.
- Retiring restool from the verify harness — restool remains the
  independent differential instrument; a differential needs an
  instrument that is not the thing under test.

## Decisions

**D1 — The consumed surface is the dispatch routing, re-derived.** The
flip precondition enumerates a family's consumed composites from
`DispatchMc`'s routing (the code truth), with any readability
transcription held by a drift check — the 5.2 projection idiom. A flip
of a family with an uncarried routed method refuses at compile-test
time.

**D2 — Boundary with mc-portal-backend.** This change owns composites,
the precondition, and the observe-differential implementation;
mc-portal-backend owns wire encoders, the instrument, the sittings, and
the ledger flips. A family's carry slice here is a prerequisite of its
sitting there; the sitting and the flip stay in the campaign.

**D3 — Carry slices follow the campaign order.** dpio first (unblocks
the calibration sitting), then dpmac (nothing to carry — composite
surface already complete), then dpni, dpsw, dpdmux, dpseci, the
remaining pool leaves, dprc last. One family per slice, one commit per
slice, so each sitting's prerequisite is a bisectable unit.

**D4 — Cross-family composite legs ride the dispatch, not the
backend.** A composite like a pool create spans families internally
(the create frame credits the target family; plug and label are dprc
verbs). Mid-campaign those inner legs must route per the ledger — a
portal backend hard-coding its own dprc legs would bypass the campaign
discipline. The altitude for such composites is the dispatch layer,
composed from per-family-routed primitives; backend-local composites
remain only where every inner verb belongs to the one family. This is
the bead-t4s choreography direction pulled forward for exactly the
composites that need it; the full composites-as-choreography endgame
stays on t4s. One refinement bounds the rule: a cross-family read
whose owner is dprc stays backend-local. dprc flips last (D3), so no
reachable ledger state lands such a read's leg on a refused backend —
and a pinned precondition makes the order a construct, not a
schedule: the dprc flip refuses while any other campaign family is
unflipped. The model's `splitLegs` export names the divergence this
refinement bounds; reads own no state (both backends query the same
MC), so the livediff differential measures their agreement.

**D5 — Catalogue completeness precedes the precondition.** The
precondition certifies a family complete by walking its catalogue-backed
ledger rows, so an undercounting catalogue would certify blind: the nine
missing consumed verbs (bead ogz) and the `set_locked` encode arm (bead
ykb) land before the precondition task, and the precondition's own check
asserts the catalogue covers the dispatch-consumed surface both ways.

**D6 — Backend routing is modeled, not only checked.** A Quint model
(`models/orchestration/backend_routing.qnt`) states the routing contract
for one dispatcher driving two transports mid-migration. It has two
parts. (a) Each operation's per-family step list: a row is the
structure of our typed operation, never restool's wire footprint;
restool's wider chatter is documented only in
`docs/findings/mc-response-surface.md`. The step lists are permanent and
serve as the composite spec of the bead-t4s direction. (b) The routing
rule: each step rides the backend its family's ledger row names; this
part retires when the last family flips. Steps are credited as in D4: a
create or destroy frame, with the dprc session and walk that reach it,
is a step of its target family; free-standing dprc verbs are dprc steps;
the bus rescan and the restool start-up dpmng check are no steps. The
dispatch routes the rescan on a fixed path outside the ledger — it is
a kernel bus write, not an MC frame, so no family's row governs it —
and the replay checks it as no step. The
model draws its families from the core `Family` type, less the tier-C
non-goal, and spells them as strings only in the frozen trace. Its
invariants (no step rides a backend its family's rows refuse; a
half-flipped ledger never splits a single-family operation) replay
against the dispatch implementation — the rule-6 twin pattern. The
model is not differential testing; comparing the two backends belongs
to the livediff and sitting machinery in dpaa2-verify. The compiled
precondition and drift pins remain the enforcement; the model is the
exhaustive statement the pointwise checks are instances of, and tier-C
families inherit it unchanged.

## Open Questions

- Which composites are single-family (backend-local carry) versus
  cross-family (dispatch-altitude choreography) — settled per slice at
  its grilling, with the t4s drift pin extended as slices land.
- Whether the mbt-harness "sitting is complete or it does not run"
  gate needs machinery (a check the runbook template runs) or stays a
  scheduling discipline recorded per sitting.
