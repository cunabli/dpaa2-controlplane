# intent-compiler — dpdmux-typestate delta

## ADDED Requirements

### Requirement: The shared-uplink construct joins the accepted vocabulary

The intent vocabulary SHALL gain the shared-uplink construct (ADR-0013
amendment): one dpmac uplink feeding N consumer dpnis through a demux.
The construct SHALL expose exactly two knobs — the steering owner and
the consumer list (with the uplink port reference); every other
`dpdmux_cfg` value is derived with rule provenance. VEB (`BRIDGE_EN`)
SHALL be pinned; VEPA is out of scope with a named revisit trigger (a
consumer that drives it).

#### Scenario: A minimal shared-uplink intent compiles

- **WHEN** an intent declares a shared-uplink with a steering owner, an
  uplink port, and two consumers
- **THEN** compilation yields one dpdmux with `num_ifs` = consumer
  count, uplink at interface 0, `default_if` 0, `manip` NONE, method
  from the steering-owner matrix, `BRIDGE_EN` set, `custom_key_size`
  never sent, `max_*` left to MC defaults — each value carrying its
  provenance rule

#### Scenario: Dry-run names the provenance per derived value

- **WHEN** dry-run renders the shared-uplink derivation
- **THEN** every derived cfg value names the rule that produced it, the
  corpus-anchored sizing visible to the operator

### Requirement: An inoperable steering pairing is refused at compile

The compiler SHALL refuse a shared-uplink whose steering owner cannot
operate the derived method (DPDMUX-I1), and SHALL refuse any
explicitly-stated method outside the owner's column of the matrix. A
DPDK-steered shared-uplink SHALL compile (the matrix is full) but its
convergence face is typed unwitnessed until the consumer-rig machinery
lands (#10/#13).

#### Scenario: The restool-only owner is unrepresentable

- **WHEN** an intent names no runtime steering owner for a
  shared-uplink
- **THEN** compilation is refused with a typed error stating, in
  operator terms, which owners exist and which methods each can operate
  — a demux nobody can operate is never created (rendered text cites no
  ADR/spec ids)

### Requirement: The consumer count is bounded at the field envelope

The compiler SHALL refuse, with a typed error, a shared-uplink whose
consumer count exceeds the `num_ifs` field envelope (a 16-bit MC
field: at most 65535 interfaces) — the bound is the hardware field's,
not a picked cap. The refusal message SHALL state the envelope in
operator terms.

#### Scenario: An over-envelope fabric refuses at compile, not dispatch

- **WHEN** an intent declares more consumers than the field envelope
  admits
- **THEN** compilation yields the typed refusal naming the count and
  the envelope — the shape never reaches the shim as a dispatch error
  (the dpsw member-count review precedent)

### Requirement: Companion placement follows the family law, not the recipe

The derivation SHALL place the shared-uplink's companion dpmcp in the
dpdmux's own container. The `ls-addmux` behavior of creating the dpmcp
in the root container when targeting a child is a recorded defect
(DPDMUX-I6), never a rule.

#### Scenario: A child-container shared-uplink keeps its companion local

- **WHEN** a shared-uplink is compiled into a child container
- **THEN** the derived companion dpmcp belongs to that child container,
  not the root

### Requirement: The downlink dpni MAC rule is scoped away from inherit

A consumer dpni whose port faces a demux downlink SHALL NOT derive the
inherit-from-dpmac MAC default: inheritance is defined only on the
direct dpni↔dpmac edge (DPMAC-I2 scope, ADR-0001 C2). For a downlink
dpni, an absent intent MAC SHALL mean the MC-assigned address is
accepted as-is (observation, never drift); a declared MAC is actuated
as on any dpni.

#### Scenario: An absent downlink MAC plans no mutation

- **WHEN** a downlink dpni's intent declares no MAC and observation
  reads an MC-assigned address
- **THEN** no MAC mutation is planned and the judgment is not
  `Mismatched` — the inherit relation is simply not stated for the edge
