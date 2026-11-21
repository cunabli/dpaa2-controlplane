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
  carried before its sitting, enforced by a compiled precondition.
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
stays on t4s.

## Open Questions

- Which composites are single-family (backend-local carry) versus
  cross-family (dispatch-altitude choreography) — settled per slice at
  its grilling, with the t4s drift pin extended as slices land.
- Whether `observe_pool` (dprc-routed today) moves to per-family
  crediting when the pool families flip, or waits for the dprc slice.
- Whether the mbt-harness "sitting is complete or it does not run"
  gate needs machinery (a check the runbook template runs) or stays a
  scheduling discipline recorded per sitting.
