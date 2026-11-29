# Tasks

## 1. Trace IR renormalization (D1–D4)

- [x] 1.1 Add the `Provenance` enum and trace builders to `dpaa2-trace`
      (the drain trait `CaptureSource` keeps its name); stamp
      `observed-live`/`observed-fake` at the existing weave points;
      verify with leaf unit tests and the zero-dependency check green.
- [x] 1.2 Add the exporter trait seam in the leaf (emission role only —
      no concrete exporter, no new feature flag); verify the default
      build carries no exporter dependency and a verify-side test
      implements the trait.
- [x] 1.3 Re-plumb the byte-differential: corpus decode output becomes
      captures with `decoded-corpus` provenance and the private
      `Outcome`/`Report` input shapes merge into the shared IR; verify
      the pinned corpus totals replay green unchanged (prediction P3).
- [ ] 1.4 Adopt the shared shapes in the wire-shaped harness records and
      the expected-trace fixtures (`synthetic` provenance via the same
      builders); verify the existing frozen-trace suites green; append
      the group-1 self-evaluation comment to bead
      `dpaa2-controlplane-wbh9` (P1: pivot-area SLOC delta).

## 2. Lift (D5, D7)

- [ ] 2.1 Define the journal→action lift for the first machine's
      alphabet over the trace IR, resolving each step's verbs against
      the ioctl-policy module in the same pass; verify with unit tests
      lifting a recorded fake-MC run.
- [ ] 2.2 Make unliftable entries first-class findings (verb/operand
      named, lift stops at the step); verify with a seeded
      out-of-alphabet journal entry.
- [ ] 2.3 Add the lift round-trip fixture: the frozen forward traces'
      expected journals lift back to their own actions; verify the
      round-trip suite green in `cargo test`.

## 3. Check (D6)

- [ ] 3.1 Adapt lifted traces to the twin-replay harness input and re-run
      the step relation with per-step verdict re-derivation (rule 6);
      verify an admitted fake run reports per-step admission and a seeded
      verdict flip fails.
- [ ] 3.2 Cover the second machine's alphabet with the same lift and
      check; verify its fake-run suite green; append the group-2/3
      self-evaluation comment to bead `dpaa2-controlplane-wbh9`.

## 4. Indicator catalog and disposition (D8, D9)

- [ ] 4.1 Land the typed indicator schema on the ADR-0026 data side
      (stable id, behavior description, evidence citation, revisit
      trigger) with sighting rows; mint the first entries from the
      existing specimens (bracketing chatter, `SUDO_GID` label-tail,
      `get_res_ids` owed row); verify schema refusal fixtures and the
      exported rows consumed by `dpaa2-verify`.
- [ ] 4.2 Implement disposition: a refusal matches the catalog first — a
      match records a sighting with its firmware/IR provenance; a novel
      refusal emits a finding carrying the lifted trace, refusing step,
      and model reason; the conformance run exits reporting, never
      failing the build; verify with a seeded known-behavior refusal
      (sighting, no finding) and a seeded novel divergence (finding).

## 5. Promotion and the first real journal (D8)

- [ ] 5.1 Implement explicit trace promotion into the frozen replay
      corpus with the admission verdict recorded, and the regression
      gate on frozen conformance traces; verify a promoted trace replays
      green and a seeded post-promotion refusal fails `cargo test`
      naming trace and step.
- [ ] 5.2 Run the conformance check over a real portal-run journal and
      triage its result (admit-and-promote, sighting, or finding);
      verify the corpus, the catalog, or the finding bead records the
      outcome.

## 6. Close-out

- [ ] 6.1 Sync `docs/ROADMAP.md` and the COVERAGE rows; annotate the new
      surfaces to ADR-0025/0027/0028; close bead `dpaa2-controlplane-5u1`
      citing this change; append the final self-evaluation to ledger bead
      `dpaa2-controlplane-wbh9` (P1–P3 verdicts + learnings); verify
      `scripts/checks/quality-floor.sh` passes workspace-wide.

## Workflow follow-up

- Ordering is strict across groups (renormalization first: every later
  group consumes the IR); within a group, tasks are sequential.
- The 2026-11-29 grilling settled this design's former open questions;
  the banked calls live on ledger bead `dpaa2-controlplane-wbh9`.
  Deferred work rides beads `dpaa2-controlplane-5c2i` (corpus lift) and
  `dpaa2-controlplane-h1tf` (live triad commutation).
- Archive via /opsx:archive after review.
