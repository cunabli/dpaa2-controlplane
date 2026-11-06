# Proposal

## Why

Forward MBT can only exercise behavior the models already imagine; a real
run checked against the models detects what they do not — missing
constraints, uncharacterized firmware behavior, or code defects. The
`mc-portal-backend` journal makes real runs byte-faithful traces for free;
this change builds the reverse direction ADR-0025 pins: lift a journaled
run to the model action alphabet and verify every step is admitted.

## What Changes

- A lift from journaled portal runs (decoded verbs + observed values) to
  the model action alphabet, resolving each step's emitted verbs against
  the ioctl-policy module along the way.
- A conformance check re-running the step relation over the lifted trace:
  every step must be an enabled action whose post-state matches, with the
  verdict re-derived twin-side per process rule 6.
- The finding disposition (ADR-0025): a refused step produces a finding
  carrying the trace, for a human verdict — code fix, model fix, or
  recorded baseline unknown — never a CI failure.
- Corpus promotion: an admitted live trace freezes into the replay corpus
  and gates as a normal regression from then on.

## Capabilities

### New Capabilities

- `trace-conformance`: live-run admission against the models — the lift
  to the action alphabet, the step-relation check with twin-side verdict
  re-derivation, the refused-step finding workflow, and promotion of
  admitted traces into the gating replay corpus.

### Modified Capabilities

<!-- none: the replay corpus mechanics, harness drivers, and models gain
     no new requirements of their own; the new capability owns the lift,
     check, disposition, and promotion end to end. -->

## Impact

- Crates: `dpaa2-verify` (the lift, the check driver, the finding
  emitter, corpus promotion); `models/` (the conformance entry points the
  check drives; no change to the machines themselves unless findings
  demand it — that is the point).
- Depends on `mc-portal-backend`'s journal frame extension; sequenced
  after its first migrated family so real portal traces exist.
- Docs: ADR-0025 (drafted with this proposal); `docs/ROADMAP.md`.
