# Tasks

## 1. Lift (D1, D4)

- [ ] 1.1 Define the lifted-trace shape and the journal→action lift for
      the first machine's alphabet, resolving each step's verbs against
      the ioctl-policy module in the same pass; verify with unit tests
      lifting a recorded fake-MC run.
- [ ] 1.2 Make unliftable entries first-class findings (verb/operand
      named, lift stops at the step); verify with a seeded
      out-of-alphabet journal entry.
- [ ] 1.3 Add the lift round-trip fixture: the frozen forward traces'
      expected journals lift back to their own actions; verify the
      round-trip suite green in `cargo test`.

## 2. Check (D2)

- [ ] 2.1 Adapt lifted traces to the twin-replay harness input and re-run
      the step relation with per-step verdict re-derivation (rule 6);
      verify an admitted fake run reports per-step admission and a seeded
      verdict flip fails.
- [ ] 2.2 Cover the second machine's alphabet with the same lift and
      check; verify its fake-run suite green.

## 3. Disposition and promotion (D3)

- [ ] 3.1 Implement the refusal finding emitter: finding carries the
      lifted trace, refusing step, and model reason; the conformance run
      exits reporting findings, not failing the build; verify with a
      seeded divergence against the fake MC.
- [ ] 3.2 Implement explicit trace promotion into the frozen replay corpus
      with the admission verdict recorded, and the regression gate on
      frozen conformance traces; verify a promoted trace replays green
      and a seeded post-promotion refusal fails `cargo test` naming trace
      and step.
- [ ] 3.3 Run the conformance check over the first real portal-run journal
      from the migrated family and triage its result (admit-and-promote,
      or file the finding); verify the corpus or the finding bead records
      the outcome.

## 4. Close-out

- [ ] 4.1 Sync `docs/ROADMAP.md` and the COVERAGE rows; annotate the new
      surfaces to ADR-0025; verify `scripts/checks/quality-floor.sh`
      passes workspace-wide.

## Workflow follow-up

- Sequenced after `mc-portal-backend`'s first migrated family (task 3.3
  needs a real journal); tasks 1–2 can start against fake-MC journals as
  soon as the journal frame extension lands.
- The design's open questions (triad commutation, native-model execution
  vs D2, the banked `.mc` corpora as a lift source) are settled in a
  grilling session at /opsx:apply before task 1.1 pins the lifted-trace
  shape.
- Archive via /opsx:archive after review.
