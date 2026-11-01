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

### Requirement: An inoperable steering pairing is unrepresentable

An inoperable steering pairing SHALL have no spelling. The steering
owner is a tenant whose dataplane picks the matrix row, so the derived
method SHALL always lie in the owner's column (DPDMUX-I1), held by
directed tests on both twins; no vocabulary shape SHALL state a method
(a `method` key is refused by name at the schema boundary,
topology-config delta), and restool SHALL have no spelling as a
steering owner (DPDMUX-I2). A DPDK-steered shared-uplink SHALL compile
(the matrix is full) but its convergence face is typed unwitnessed
until the consumer-rig machinery lands (#10/#13).

#### Scenario: The restool-only owner is unrepresentable

- **WHEN** a config names a steering owner that is neither a declared
  tenant nor the reserved kernel
- **THEN** parse refuses before compilation with a typed error naming
  the field and the accepted values in operator terms (rendered text
  cites no ADR/spec ids), and an intent built in code with an
  unresolved owner is refused at compile — a demux nobody can operate
  is never created

#### Scenario: Every derivable pairing is operable

- **WHEN** a shared-uplink is compiled for any representable steering
  owner
- **THEN** the derived method lies in that owner's matrix column
  (DPDMUX-I1), proven by directed tests on both twins — the matrix
  refusal needs no runtime face because its negative is unspellable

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
accepted as-is (observation, never drift). The vocabulary SHALL carry
no MAC slot for a downlink dpni — the inherit relation cannot be
mis-stated because nothing can state it; a downlink MAC override is
out of vocabulary until a consumer drives it (the design D6
unwitnessable-knob law, the VEPA precedent's revisit trigger).

#### Scenario: An absent downlink MAC plans no mutation

- **WHEN** a downlink dpni's intent declares no MAC and observation
  reads an MC-assigned address
- **THEN** no MAC mutation is planned and the judgment is not
  `Mismatched` — the inherit relation is simply not stated for the edge

#### Scenario: A downlink MAC override has no spelling

- **WHEN** a config attempts to state a MAC for a downlink dpni
- **THEN** no schema position accepts it: consumer entries are tenant
  names, and an unknown key on the shared-uplink stanza is refused by
  name at the schema boundary (topology-config delta)
