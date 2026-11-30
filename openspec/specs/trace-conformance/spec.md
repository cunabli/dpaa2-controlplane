# trace-conformance Specification

## Purpose

Checks that real runs stay within the models: journaled portal traces are
lifted to the model action alphabet and verified step by step, with
refusals dispositioned (sighting or finding, never a build failure) and
admitted traces promoted into the gating replay corpus (ADR-0025).

## Requirements

### Requirement: A journaled run lifts to the model action alphabet
The system SHALL lift a journaled portal run — trace-IR witnesses with
their decoded verbs, operands, and observed values — into a trace over
the model action alphabet, and
SHALL resolve each lifted step's emitted verbs against the ioctl-policy
module during the lift (the verb-level check rides along, ADR-0025 §1).

#### Scenario: A converge run becomes a model trace
- **WHEN** a recorded portal run of a frozen suite is lifted
- **THEN** every journal entry maps to a model action with its operands,
  and the step's verbs resolve to accepted policy rows

#### Scenario: An unliftable step is itself a finding
- **WHEN** a journal entry has no corresponding model action
- **THEN** the lift stops at that step and emits a finding naming the
  verb and operands the alphabet cannot express

### Requirement: Conformance re-runs the step relation over the lifted trace
The system SHALL check a lifted trace by re-running the model step
relation: every step must be an enabled action whose post-state matches
the trace's observed values, with the verdict re-derived rather than
trusted from trace structure (process rule 6).

#### Scenario: An admitted run reports admission per step
- **WHEN** a lifted trace of a converged run is checked
- **THEN** each step reports enabled-and-matching and the whole-trace
  verdict is admitted

#### Scenario: The verdict is re-derived, not replayed structurally
- **WHEN** a frozen conformance trace replays in the test suite
- **THEN** the harness re-derives each step's admission verdict through
  the same judgment and fails on a seeded verdict flip

### Requirement: A refused step is dispositioned, never a CI gate
A refused step that matches no indicator SHALL produce a finding carrying
the lifted trace, the refusing step, and the model's refusal reason,
routed for a human verdict (code fix, model fix, or minting an indicator
— ADR-0025 §3, ADR-0028). The conformance run SHALL NOT fail a build on
first refusal of a new live trace.

#### Scenario: A novel divergence lands as a finding
- **WHEN** the model refuses a step of a lifted live trace and the
  indicator catalog has no match
- **THEN** a finding is filed carrying the trace and refusal reason, and
  the conformance run exits reporting the finding, not a build failure

### Requirement: Admitted traces promote into the gating replay corpus
A live trace the model admits SHALL be promotable into the frozen replay
corpus; a frozen conformance trace that later fails replay SHALL gate as
a normal regression (ADR-0025 §4 — a refusal of a once-admitted trace is
unambiguous).

#### Scenario: Promotion freezes the trace
- **WHEN** an admitted live trace is promoted
- **THEN** it joins the frozen corpus with its admission verdict recorded
  and replays green in `cargo test`

#### Scenario: A regression on a frozen trace fails the build
- **WHEN** a model or code change makes a frozen conformance trace refuse
- **THEN** the replay test fails, naming the trace and refusing step
