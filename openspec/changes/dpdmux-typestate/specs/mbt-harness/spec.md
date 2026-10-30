# mbt-harness — dpdmux-typestate delta

## ADDED Requirements

### Requirement: Conformance twins bind the dpdmux typestates to the model

`dpaa2-verify` SHALL carry MBT twins binding `families/dpdmux.rs` to
`families/dpdmux.qnt`: the steering-owner matrix refusals, the
immutability drift refusal, the edge-row laws (downlink destroy-only,
uplink legality), and the census judgment replay against frozen traces.
The amended dpmac alphabet (the mux-fed peer variant, the scoped MAC
relation) SHALL be twin-covered too: its traces re-frozen and the
existing dpmac corpus replaying green, so the amendment is MBT-carried,
never display-face only.

#### Scenario: The dpdmux twins replay the frozen corpus

- **WHEN** the twin suite runs offline
- **THEN** every frozen dpdmux trace replays green through the Rust
  surface, and the matrix/edge refusal faces are each reached by at
  least one trace

#### Scenario: The witness-demand assertions cover the new edge kinds

- **WHEN** the connection-surface twin tests run
- **THEN** both dpdmux edge kinds carry an explicit assertion of their
  settled witness policy — the negative stated, never implied (the
  dpsw-review M15 class)

#### Scenario: The dpmac amendment does not regress the standing corpus

- **WHEN** the pre-existing dpmac frozen traces replay after the
  alphabet amendment
- **THEN** they pass unchanged, and at least one new trace exercises
  the mux-fed peer variant end to end

### Requirement: The board program settles the dpdmux unknowns inside the envelope

The board program SHALL render two sittings inside the safety envelope
(ADR-0003), both carrying the standing capture tap (ADR-0004 §8). The
discovery sitting settles: the two V-DPDMUX-2 deferred controls (the
dpmac uplink disconnect — whose verdict sets the uplink row's teardown
policy — and the downlink accept with a populated uplink, run
**cross-container** (a child-container dpni against the demux) so the
witness topology's one unproven mechanism, the cross-dprc dpdmux↔dpni
connect at the root ancestor, is settled before the witness sitting
depends on it), baseline unknown 1 (V4-CREATE pad acceptance on the
pinned 10.39), and the MC-global ledger delta across a create. Baseline unknown 2 (evb
probe-reset vs stored skip flags) is NOT a sitting probe: it is
unwitnessable on the restool transport (no owner writes the mask) and
ships as the typed conservative facet with its named ioctl-portal
trigger (design D8). Scratch children are used where
containable; kernel-bind probes run root-visible on objects the sitting
creates, never on standing topology.

Both suites SHALL pass the standing pre-sitting gates: the offline
pre-check (render the suite and converge its intents end to end against
the fake backend — any typed refusal kills the sitting, rule R1) and
the board-facts pin for every kernel-facing literal the suites
introduce (the evb netdev basenames and the driver's runtime name
checked against the pinned board-facts record, the V-ROLLBACK-1
two-sitting lesson).

#### Scenario: The discovery suite is reviewable and envelope-checked

- **WHEN** the discovery suite renders
- **THEN** it is a reviewable script with inline expectations, every
  step inside the envelope (dpmac.3 total-deny untouched), and each
  probe names the unknown or deferred control it settles

#### Scenario: The evb literals are pinned before any sitting

- **WHEN** the pre-sitting checks run
- **THEN** the offline pre-check converges the suites' intents against
  the fake backend refusal-free, and every evb netdev/driver literal
  matches the board-facts record — a mismatch kills the sitting before
  it is scheduled

#### Scenario: The uplink verdict routes to the edge-row policy

- **WHEN** the discovery sitting's uplink-disconnect probe lands a
  verdict
- **THEN** the verdict is banked under its V-suite id and the uplink
  row's teardown policy (severed-witness vs destroy-only) is set from
  it in-change — the conservative default stands if the sitting is not
  reached

### Requirement: The witness suite converges the shared-uplink structurally

The witness sitting SHALL converge one shared-uplink intent end to end:
create, dpmac.7 uplink (flagged, reachability class per the ADR-0003
matrix), one kernel dpni and one VFIO-child dpni as downlinks via the
cross-dprc machinery, evb bind observed honestly (the staging driver's
probe can return 0 after self-teardown and defers silently — "bound" is
judged from the registered netdevs, never the probe exit), idempotence,
and typed teardown. No traffic leg: the reachability deferral and its
named trigger are the dpsw-typestate ones.

#### Scenario: The witness run is structural and idempotent

- **WHEN** the witness suite runs to completion
- **THEN** the converged topology reads back typed (demux cfg,
  uplink/downlink endpoints, evb netdevs present), a second ensure
  plans nothing, and teardown leaves no residue the recovery check can
  see
