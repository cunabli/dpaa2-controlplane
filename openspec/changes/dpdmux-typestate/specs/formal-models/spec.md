# formal-models — dpdmux-typestate delta

## ADDED Requirements

### Requirement: The dpdmux family model carries the steering-owner matrix as type law

`models/families/dpdmux.qnt` SHALL model the created-configured demux
whose create block carries the full steering-owner/method matrix as type
law (DPDMUX-I1): kernel-evb operates {NONE, MAC, C_VLAN, C_VLAN_MAC},
DPDK-flow operates {CUSTOM}, restool operates none — a topology whose
declared steering owner cannot operate the created method is
unrepresentable, never repaired. All `dpdmux_cfg` fields except
`default_if` SHALL be create-time immutable (DPDMUX-I4): cfg drift is
refused, never repaired. The vendor recipe SHALL NOT be an oracle
(DPDMUX-I6): `ls-addmux` cannot succeed on the pinned MC (the
custom-key-size V5 gate) and places its companion dpmcp in the wrong
container.

#### Scenario: The ladder is green on the grown model

- **WHEN** the model CI ladder runs on `families/dpdmux.qnt` and its
  instantiations
- **THEN** typecheck and simulate pass, and every invariant marked for
  Apalache (the DPDMUX-I1 matrix encoding and the immutability law)
  checks within the ladder's bounds

#### Scenario: The inoperable demux does not exist in the state space

- **WHEN** Apalache checks the steering-owner invariant
- **THEN** no reachable state holds a dpdmux whose declared steering
  owner cannot operate its created method

### Requirement: Create capability does not imply manageability in the model

The model SHALL keep creation and runtime operation as distinct
capabilities (DPDMUX-I2): restool creates every method but operates no
runtime verb, so no model action SHALL converge demux runtime state
(rules, link, per-interface config) through the restool executor.
Convergence SHALL be a multiset census on the observable cfg signature
(the dpseci-typestate design D9 class); exit-code truth gaps converge by
read-back only (DPDMUX-I7).

#### Scenario: No restool action reaches the runtime surface

- **WHEN** the model's action alphabet is enumerated
- **THEN** every restool-executed action is create, destroy, or observe
  — no action writes rules, link state, or per-interface config

### Requirement: The resetable skip-mask is carried mutable state

The model SHALL carry bind-resets-object for the family (DPDMUX-I3)
composed with the stored resetable skip-mask: what a reset preserves is
itself mutable state a prior owner may have written, so the model SHALL
NOT assume a bind yields a known-clean object; the post-bind rule state
is a typed honest-unknown. The composition (baseline unknown 2) is not
witnessable on the restool transport — no available owner writes the
mask — so the conservative facet carries a named ioctl-portal revisit
trigger, never a sitting probe (design D8).

#### Scenario: The conservative assumption is a parameter, not a blank

- **WHEN** the reset facet is instantiated for dpdmux
- **THEN** the skip-mask scope is an explicit model parameter marked
  conservative with its ioctl-portal trigger, and no invariant depends
  on the unproven composition

### Requirement: The two dpdmux edge kinds fill their waiting table rows

`core/connect.qnt` SHALL carry the two dpdmux edge rows with their
typed laws: `dpdmux.N.0 ↔ dpmac` (the uplink — dpmac only, port 0 only,
the standing ADR-0009 `legalPorts` guard) and `dpni ↔ dpdmux.N.M` (the
downlink — dpni only, destroy-only teardown per the final V-DPDMUX-2
verdict: the pairing is un-disconnectable from every end). The uplink
row's teardown policy SHALL start destroy-only (conservative) and be
upgraded to a severed-witness law in-change only if the discovery
sitting proves the dpmac uplink disconnect clean.

#### Scenario: The illegal endpoint does not exist in the state space

- **WHEN** Apalache checks the edge-legality invariant
- **THEN** no reachable state holds a dpdmux uplink peered to anything
  but a dpmac, or a downlink peered to anything but a dpni — even where
  the pinned firmware would accept the connect

#### Scenario: The downlink edge has no disconnect action

- **WHEN** the model's actions on a wired `dpni ↔ dpdmux.N.M` edge are
  enumerated
- **THEN** the only teardown is the destruction of an endpoint — no
  disconnect action exists for the edge kind

### Requirement: The dpdmux coverage rows move from candidate to disposed

The change SHALL dispose every baseline candidate by name: **modeled
with Apalache encodings** — DPDMUX-I1 (matrix), DPDMUX-I2 (create ≠
manage), DPDMUX-I4 (immutability), DPDMUX-I6 (recipe refusal shape),
DPDMUX-I7 (census-only convergence); **modeled as the conservative
facet** — DPDMUX-I3 (skip-mask composition, refined by the discovery
verdict); **board-settled** — DPDMUX-I5's global-ledger face, the two
V-DPDMUX-2 deferred controls, unknown 1; **deferred with a named
trigger** — unknown 2 (the skip-mask composition): not witnessable on
the restool transport, since no available owner can write the resetable
mask or pre-bind rules — the conservative DPDMUX-I3 facet stands with
the ioctl-portal trigger (the ADR-0024 deferral precedent); **already
final** — DPDMUX-I8 (uplink = interface 0, V-DPDMUX-2). The DPDK-CUSTOM steering
face SHALL be recorded typed-but-unwitnessed, anchored to the #10/#13
consumer-rig machinery. Pure operators follow the dpseci-hardening
convention: hand-twin-sufficient recorded in COVERAGE; world-mutating
surfaces trace-frozen and replayed.

#### Scenario: Every candidate row has a named disposition

- **WHEN** the model gate closes (before Rust lands)
- **THEN** each of DPDMUX-I1…I8 appears in COVERAGE with its rung —
  encoding, facet parameter, suite id, compile law, or anchor — and no
  row is implicit

## MODIFIED Requirements

### Requirement: The dpmac family model carries the P4 offer reference shape

`models/families/dpmac.qnt` SHALL model the boot-born offer (ADR-0019
P4) as the reference implementation: the driver-arbitration phase sum
`Offered | KernelOwned | RemoteOwned` (DPMAC-I6) with typed transitions
judged from observation (endpoint + driver-face read-backs), never
commanded; the two directional MC link channels as distinct named types
(DPMAC-I4) with the requests-down channel typed `Unreadable` on the
restool transport; a firmware-version-indexed counter vocabulary
(DPMAC-I7: a representative counter slice readable at MC 10.39, the 10.40
extension named but unread — the full 28-row board vocabulary and its
verbatim names live in the adapter, not the model); and the MAC address
as an immutable value (DPMAC-I2). The peer-observation alphabet SHALL
represent a mux-fed port — a dpmac whose endpoint is `dpdmux.N.0` — as
its own variant, distinct from a dpni peer and from no peer, and the
arbitration judgment SHALL consume it (a mux-fed port owned by the
kernel evb driver is not judged through a peer dpni). MAC inheritance
(DPMAC-I2's inheritance face) SHALL be scoped to the direct dpni↔dpmac
edge: no inheritance relation is stated for dpnis downstream of a demux.
The model SHALL NOT add a create action for the family
(`creatable: false`, DPMAC-I1) and the core machine SHALL be unchanged.

#### Scenario: The ladder is green on the grown model

- **WHEN** the model CI ladder runs on `families/dpmac.qnt` and its
  instantiations
- **THEN** typecheck and simulate pass, and every invariant marked for
  Apalache (DPMAC-I2, I3, I6, I7 encodings) checks within the ladder's
  bounds

#### Scenario: The two link channels cannot be conflated

- **WHEN** any action writes or reads link information in the model
- **THEN** it names exactly one of the two channel types, and no
  expression exists that reads the requests-down channel's value on the
  current transport

#### Scenario: The mux-fed peer is not read as a dpni

- **WHEN** observation reads a dpmac whose endpoint is `dpdmux.N.0`
- **THEN** the judged peer is the mux-fed variant — no expression
  judges arbitration or MAC inheritance through a peer dpni for that
  port
