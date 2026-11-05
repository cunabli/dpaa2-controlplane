# mbt-harness — matcher-unification delta

## ADDED Requirements

### Requirement: Conformance twins bind engine row resolution to the matching relation

The harness SHALL hold engine row resolution equivalent to the matching
relation it claims to implement: for each engine pass that resolves observed
rows to planned constructs, a conformance test SHALL assert the pass's
row-to-construct pairing equals the matching relation's verdict restricted to
that pass's family and container scope — pairs, fungible assignments, and
refusals alike (house rule 6: the verdict is re-derived, never trusted from
structure). The twinned passes are the links pass, the switch pass, and the
demux pass. The offline corpus SHALL include the collision shapes — rows of one
construct sharing a label in one container, wired and unwired — so the bond is
exercised exactly where label-only resolution diverges from the ladder, and the
replay rung SHALL keep the Rust matching relation paired with the model's
verdicts as the relation grows the composite key.

#### Scenario: A pass pairing is re-derived against the relation

- **WHEN** the conformance test runs a pass over a fixture whose container
  holds two same-label rows, one wired to its member
- **THEN** the pass's resolved pairing equals the matching relation's verdict
  for that scope, row for row, and a deliberate first-label-match stub fails
  the test

#### Scenario: A refusal verdict is bound, not just a happy pairing

- **WHEN** the fixture carries two same-label rows the policy table marks
  non-interchangeable
- **THEN** the pass surfaces the relation's ambiguity refusal — the twin fails
  if the pass acts where the relation refuses
