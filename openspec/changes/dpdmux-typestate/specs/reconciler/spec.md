# reconciler — dpdmux-typestate delta

## ADDED Requirements

### Requirement: The dpdmux typestates are structurally isomorphic to the model

`dpaa2-api` SHALL carry `families/dpdmux.rs` structurally isomorphic to
`families/dpdmux.qnt` (ADR-0002): the steering-owner/method matrix as a
compile-time law (a config whose owner cannot operate its method is
unconstructible, DPDMUX-I1), every cfg field except `default_if`
immutable after create (DPDMUX-I4 — drift refuses, never repairs), and
the census judgment on the observable cfg signature. The family SHALL
expose no runtime-operation surface through the restool executor
(DPDMUX-I2).

#### Scenario: The wrong pairing does not typecheck

- **WHEN** a library consumer attempts to construct a kernel-steered
  demux config with method CUSTOM
- **THEN** the program is rejected at compile time — the matrix law is
  carried by types, not a runtime check

#### Scenario: Immutable drift refuses

- **WHEN** observation reads a dpdmux whose immutable cfg differs from
  intent
- **THEN** the plan is a typed refusal naming destroy-and-recreate as
  the only repair — no in-place mutation is planned

### Requirement: The dpdmux edge rows carry their reification policy

The connection surface SHALL fill the two ADR-0022 dpdmux rows:
`dpdmux.N.0 ↔ dpmac` (uplink — dpmac only, port 0 only) and
`dpni ↔ dpdmux.N.M` (downlink — dpni only). The downlink SHALL be
destroy-only by type: no disconnect exists for the edge kind
(V-DPDMUX-2 final; ADR-0009 `legalPorts` stays ahead of the firmware).
The uplink SHALL start destroy-only (conservative); if the discovery
sitting proves the dpmac disconnect clean, the row is upgraded
in-change to the severed-witness class and the dpni↔dpmac-only scoping
of the witness demand is amended accordingly.

#### Scenario: The illegal connect is refused before the firmware sees it

- **WHEN** a plan would wire a dpni to a dpdmux uplink, or any
  non-dpmac object to interface 0
- **THEN** the plan is a typed refusal — the un-undoable pairing the
  firmware would accept is never issued

#### Scenario: Downlink teardown is the endpoint's destruction

- **WHEN** intent removes a consumer from a shared-uplink
- **THEN** the plan destroys the consumer-facing object, never issues a
  disconnect on the downlink edge, and names the disruption class

### Requirement: The shared-uplink plan surface converges the construct

The plan surface SHALL converge a shared-uplink intent level-triggered:
create the demux (with companion dpmcp in its own container), wire the
dpmac uplink, wire each consumer downlink through the lifted end-census
seam, and read back typed. The engine's ensure pass and the dry-run
render SHALL both consume this typed plan — the recipe order is stated
once, on the plan surface, never re-spelled shell-side (the dpsw-review
M1 class). Exit-code truth gaps SHALL converge by read-back only
(DPDMUX-I7): a destroy that exits 0 in a child container is believed
only when the object is gone.

#### Scenario: Idempotent re-run plans nothing

- **WHEN** ensure runs twice over a converged shared-uplink
- **THEN** the second run plans no action — the census judges the
  observed cfg signature equal to intent

### Requirement: The wire disruption class and end-census live on the api plan surface

The wire plan SHALL carry its own disruption class — `WirePlan` exposes
the class the dry-run renders and the gate enforces — and the link
end-census judgment (the same-container two-rows multiset law, the
root-deficit-creates policy) SHALL live in `dpaa2-api` beside
`plan_wire`, consumed by both the engine and the render paths. No shell
component SHALL re-derive either judgment inline (bead
`dpaa2-controlplane-ckx`; the dpdmux rows land table-driven on this
seam).

#### Scenario: Dry-run and gate agree by construction

- **WHEN** dry-run renders a wire action's class and the engine gates
  the same plan
- **THEN** both read the one class the plan value carries — no
  hardcoded class per render arm exists to drift

## MODIFIED Requirements

### Requirement: The dpmac arbitration surface is typestated and observation-judged

`dpaa2-api` SHALL carry `families/dpmac.rs` structurally isomorphic to
the model (ADR-0002): the phase sum `Offered | KernelOwned |
RemoteOwned` with typed transitions, judged purely from read-backs
(connection endpoint plus kernel driver-face observation). The
peer-observation alphabet SHALL represent a mux-fed port — endpoint
`dpdmux.N.0` — as its own variant, and the carrier source for a mux-fed
kernel-owned port SHALL be the evb uplink netdev, never a peer dpni's.
The family SHALL expose no constructor for board objects (P4,
DPMAC-I1): values enter only through observation.

#### Scenario: Arbitration state follows the recorded equation

- **WHEN** observation reads an unconnected dpmac with the standalone
  driver bound
- **THEN** the judged state is `Offered`; a same-container kernel peer
  yields `KernelOwned`; a cross-container peer with the standalone
  driver holding the PHY yields `RemoteOwned` (DPMAC-I6)

#### Scenario: A mux-fed port is representable and judged honestly

- **WHEN** observation reads a dpmac whose endpoint is `dpdmux.N.0`
  under a bound evb driver
- **THEN** the peer observation is the mux-fed variant — not `NoPeer`,
  not a dpni peer — and the carrier read targets the evb uplink netdev

### Requirement: The port MAC relation is a typed judgment

Observation SHALL classify the relation between a dpmac-connected
dpni's primary MAC and the port as `Inherited` (equals the dpmac's
burned-in address), `Overridden` (equals an intent-declared value),
`Pending` (all-zeros, consumer not yet bound), or `Mismatched`.
`Pending` SHALL NOT classify as drift. `Mismatched` SHALL plan a
mutation only when intent declares a MAC; otherwise it surfaces as an
observation. Intent gains no new field: an absent MAC on a
dpmac-connected port means inherit, and the reconciler's write path is
unchanged from dpni-typestate. The judgment SHALL be scoped to the
direct dpni↔dpmac edge: a mux-fed dpmac has no connected dpni and
renders no MAC relation, and a downlink dpni is never judged against
the upstream dpmac's burned-in address.

#### Scenario: Bind-timing zeros do not churn

- **WHEN** a dpni is connected to a dpmac but its consumer has not yet
  bound and the primary MAC reads all-zeros
- **THEN** the judgment is `Pending`, no drift action is planned, and a
  later re-observation after bind judges `Inherited` (DPNI-I3 value
  semantics)

#### Scenario: A downlink dpni is outside the inheritance scope

- **WHEN** observation reads a dpni whose endpoint is `dpdmux.N.M` with
  an MC-assigned MAC and no intent-declared value
- **THEN** no `Inherited`/`Mismatched` judgment against any dpmac is
  rendered and no mutation is planned
