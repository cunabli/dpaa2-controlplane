# Proposal

## Why

A migration-ledger flip changes production routing for two surfaces of a
family — its wire primitives and its `McControl` composites — but the
mc-portal-backend campaign gate evidences only the first. The portal
carries 6 of 38 composite methods today, so flipping almost any family
would strand `dpaa2ctl` convergence on typed not-carried refusals at
runtime (full inventory and per-flip impact on bead
dpaa2-controlplane-asq). The carried surface is also the foundation the
later DPL-generation work stands on: a minimal-DPL boot that reifies
intents through the portal needs every composite the engine consumes.

## What Changes

- Catalogue completeness lands first: the nine production-consumed verbs
  missing from the IR catalogue (bead ogz) gain rows and the ledger
  re-derives, and `set_locked` gains its encode arm (bead ykb) — the
  flip precondition certifies only over a complete catalogue.
- The mid-campaign composite choreography gets a Quint model: ledger
  state × composite → per-leg backend routing, its invariants replayed
  against the dispatch implementation (rule 6), reused by every carry
  slice and later by the tier-C families.
- Per-family carry slices land the portal `McControl` composites each
  family's production path consumes: dpio/dpcon/dpmcp/dpbp
  (`<fam>_create`, `pool_destroy`), dpni (`dpni_get_link_state`),
  dpsw/dpdmux/dpseci (their `observe_*`/`create_*_in`/`destroy_*`
  trios), dprc (census walk, assign/connect/label surface — last, per
  the campaign order).
- A compiled flip precondition: a ledger row flips only when the
  family's full consumed surface — wire primitives and routed
  composites — is carried; refusal happens at compile-test time, not at
  runtime.
- The observe differential (mc-portal-backend design D19) gets its
  implementation: each sitting runs the observes the family's carry
  slice landed, plus the root census as the standing instrument check.
- Sequencing contract with the mc-portal-backend campaign: a family's
  sitting is scheduled only after its carry slice lands here, so one
  sitting completes all five signals including the flip.

## Capabilities

### New Capabilities

_None — the behavior belongs to existing capabilities._

### Modified Capabilities

- `mc-backend`: the carried-surface contract — composite carry per
  family, the flip precondition re-derived from the dispatch routing,
  and the not-carried surface shrinking to zero by campaign end.
- `mbt-harness`: the observe differential becomes implementable per
  family — the requirement gains the carry-slice coupling and the
  root-census instrument check.
- `interface-descriptor-ir`: the catalogue is complete over the
  dispatch-consumed surface — every verb a production composite issues
  has a catalogue row, so the ledger cannot undercount.
- `formal-models`: the composite choreography model — per-leg backend
  routing under a partially migrated ledger, replayed against the
  implementation.
