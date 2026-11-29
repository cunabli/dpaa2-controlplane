# Proposal

## Why

The repo records what happens on the wire in several vocabularies at
once: the `dpaa2-trace` leaf's `Capture`, the byte-differential's private
shapes (its own `Outcome`/`Report`, zero references to the leaf), the
board harness's records, and ad-hoc expected-trace fixtures. Every
judgment pays its own adapter tax, and the two legs of any conformance
check — observed and expected — are written in different currencies, so
judges can diverge silently. Meanwhile the reverse-MBT oracle ADR-0025
pins still needs building, and without consolidation its lift would mint
yet another shape. One pass renormalizes the witness vocabulary into a
single trace IR, builds the oracle on it, and turns the disposition of
known firmware behavior from prose into a typed indicator catalog.

The scope was settled at the 2026-11-29 consolidation grilling; the
banked calls, baseline measurements, and mid-run self-evaluation
predictions live on ledger bead `dpaa2-controlplane-wbh9`.

## What Changes

- **The trace IR** (renormalization — a pivot, not new facts): one
  witness vocabulary with first-class provenance (`observed-live`,
  `observed-fake`, `decoded-corpus`, `synthetic`); builders so observed
  and synthetic traces are generated the same way; exporter trait seams;
  the byte-differential and the wire-shaped harness records re-plumbed
  onto the shared shapes; ADR-0027 revised (four roles, standard lexicon,
  class diagram) and the glossary born as `CONTEXT.md`.
- **The conformance oracle** (ADR-0025, unchanged intent): the lift from
  journaled portal runs to the model action alphabet, the step-relation
  check with twin-side verdict re-derivation, the refused-step finding
  workflow, and promotion of admitted traces into the gating replay
  corpus — now consuming the trace IR instead of defining its own
  adapter shapes.
- **The indicator catalog** (ADR-0028, new): known firmware behavior as
  typed, evidence-cited indicators on the expectation side; refusals
  match the catalog before filing findings (a match is a sighting);
  minting an indicator becomes the formal output of the recorded-unknown
  verdict.

## Capabilities

### New Capabilities

- `trace-ir`: the single witness vocabulary — provenance, builders,
  exporter seams, and the judges' adoption of the shared shapes.
- `trace-conformance`: live-run admission against the models — the lift
  to the action alphabet, the step-relation check with twin-side verdict
  re-derivation, the refused-step finding workflow, and promotion of
  admitted traces into the gating replay corpus.
- `indicator-catalog`: known firmware behavior as typed indicators with
  sightings, matched during disposition, minted from finding verdicts.

### Modified Capabilities

<!-- none: the replay corpus mechanics, harness drivers, and models gain
     no new requirements of their own; the three new capabilities own the
     vocabulary, the oracle, and the disposition end to end. -->

## Impact

- Crates: `dpaa2-trace` (provenance, builders, exporter trait);
  `dpaa2-verify` (differ re-plumb, the lift, the check driver, the
  finding emitter, catalog matching, corpus promotion); `dpaa2-api`,
  `dpaa2-mc`, `dpaa2-tools` (shape adoption where they touch witnesses);
  `models/` (conformance entry points only — no machine changes unless
  findings demand them; that is the point).
- Data: the indicator catalog joins the ADR-0026 typed-data side beside
  the evidence rows.
- Docs: ADR-0027 revised in place; ADR-0025 disposition amended;
  ADR-0028 new; `CONTEXT.md` born; `docs/ROADMAP.md` row 18.
- Deferred by the grilling, each on its own bead: the corpus→model lift
  (`dpaa2-controlplane-5c2i`), the live triad commutation
  (`dpaa2-controlplane-h1tf`). Bead `dpaa2-controlplane-5u1` (emitter
  spectrum) is absorbed by this spec and closes at archive; bead
  `dpaa2-controlplane-9zr` stays open as the otel exporter trigger.
