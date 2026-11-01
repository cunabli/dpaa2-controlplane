# topology-config Specification

## Purpose
Parse and validate the declarative operator topology and convert it into the
backend-neutral desired-state model, keyed by stable DPMAC anchors.
## Requirements
### Requirement: Declarative topology is keyed by stable DPMAC anchors
The system SHALL read a declarative topology that opens with an
`[intent]` table whose mandatory `schema` key names the version, in
which each port is identified by
its static DPMAC anchor and never by an MC-assigned DPNI index, and in
which every other object is derived from the constructs the operator
declares: `[tenant.<name>]` (keyed by tenant name — dataplane, `max_cores`,
an optional `isolation` of `public|restricted|isolated` defaulting to
`isolated`, and an optional `pool` naming a holder),
`[port.<name>]` (keyed by interface name — dpmac, rate, tenant, MAC and MAC
mode), `[link.<name>]` (keyed by link name — two tenant ends,
`interface_a`/`interface_b`), `[fabric.<name>]` (keyed by fabric name — switching
`hardware|software`, forwarded_by, members: ports, tenants, or fabrics), and `[[crypto]]` (tenant, flows).
A `[tenant.<name>]`, `[port.<name>]`, `[link.<name>]`, or `[fabric.<name>]` table
keys identity in the TOML structure (ADR-0015 decision 1), so a duplicate name
within a family is unrepresentable — a key redefinition — never validated; only a
name shared ACROSS families (a port and a link, or a fabric) is still a validated
`DuplicateName` refusal. `[[crypto]]` remains an ordered array (genuinely
anonymous). A `[[crypto]]`
array-of-tables is ordered, so a tenant's blocks are read in declaration
order: the Nth `[[crypto]]` block for a tenant sizes that tenant's Nth
dpseci (ordinal N), each dpseci by its own block's `flows`. A block's
`flows` is `1..16` — one dpseci carries at most 16 queue pairs, so a
larger demand is refused, not clamped, and the remedy is splitting it
across blocks. The config SHALL NOT require
or accept the operator naming a DPNI index or any dpio, dpbp, dpcon,
dpmcp, queue or worker count; `[extra.<tenant>]` tables of `family =
count` pairs are the only object-level numbers, they add on top of the
derived request, and they are accepted only for the four companion
families dpio/dpbp/dpmcp/dpcon with a `count` of at least 1. A duplicate
(tenant, family) is unrepresentable — a TOML key redefinition — never
validated. A nameable construct (`[tenant.<name>]`, `[port.<name>]`,
`[link.<name>]`, `[fabric.<name>]`) MAY carry `renamed = { from = "<old>" }`
declaring the construct's prior name (ADR-0015 decision 10) — a temporary,
self-neutralizing widening of the matcher's acceptance set consumed by the
converge, not the frontend.

#### Scenario: Port defined by DPMAC
- **WHEN** a topology entry specifies `dpmac = "dpmac.7"`, a name, a
  rate, and an owning tenant
- **THEN** the config is accepted and the DPNI index is left
  unspecified

#### Scenario: DPNI index in config is rejected
- **WHEN** a topology entry attempts to pin a DPNI index (e.g. `dpni =
  "dpni.3"`)
- **THEN** the system SHALL reject the config with a validation error
  explaining that DPNI identity is derived from the DPMAC edge

#### Scenario: A count field is rejected
- **WHEN** a tenant entry attempts `dpio = 10` outside an
  `[extra.<tenant>]` table, or any entry names a worker count
- **THEN** the system SHALL reject the config with a validation error
  naming the field and stating that the count is derived

#### Scenario: A port without a tenant belongs to the kernel
- **WHEN** a `[port.<name>]` entry names no tenant
- **THEN** it is owned by the reserved `kernel` tenant in the root
  container

#### Scenario: Missing or unknown schema version
- **WHEN** the file has no `[intent]` table, no `schema` key, or names a
  version this build does not know
- **THEN** the system SHALL reject the config naming the versions it
  accepts

### Requirement: Config parses into a backend-neutral desired-state model
The `dpaa2-config` crate SHALL deserialize the on-disk format (TOML)
into its own types and convert them into the backend-neutral `Intent`
defined by `dpaa2-api`. The neutral model SHALL NOT carry serialization
derives, so that an alternative frontend (e.g. a YANG data tree over
gNMI) can produce the same `Intent`. `ConfigSource::load` SHALL return
`Intent`; compilation to the desired object plan is not the frontend's.

#### Scenario: TOML converts to neutral intent
- **WHEN** a valid `topology.toml` is loaded
- **THEN** it yields an `Intent` value with no TOML/serde-specific
  types leaking into `dpaa2-api`

#### Scenario: The frontend does not compile
- **WHEN** `ConfigSource::load` returns
- **THEN** no derived object exists yet; `compile` in `dpaa2-api`
  produces the plan from the returned `Intent` and an `Inventory`

### Requirement: Per-port MAC mode is actuate or assert
Each port SHALL declare whether its MAC is **actuated** (the reconciler sets the
DPNI primary MAC) or **asserted** (the MAC is board-provided and only verified).
The default SHALL be assert.

#### Scenario: Assert mode default
- **WHEN** a port entry provides a MAC without a mode
- **THEN** the port is treated as assert-mode (verify, warn on mismatch)

### Requirement: Configuration is validated before use
The system SHALL validate the topology for structural correctness
before any compilation or reconciliation, including well-formed DPMAC
references, construct names unique across families (an intra-family
duplicate being a TOML key redefinition the format refuses), well-formed MAC
addresses, tenant references that resolve — the reserved `kernel`
resolving at a `[link.<name>]` end without being declared — the reserved
`kernel` name not declared as a `[tenant.kernel]` table, link ends that name two
distinct tenants, and fabric members that exist. A `restricted` tenant
SHALL name a `pool`, and a `pool` SHALL be named only on a `restricted`
tenant. A declared construct name SHALL be a valid Linux interface name —
at most 15 characters, carrying no `/` and no whitespace, and neither `.`
nor `..` — and SHALL NOT match the reserved `family.N` pattern (any MC
family token dotted with digits, e.g. `dpni.4`), so a name serves losslessly
as its own restool label and can never be mistaken for a runtime handle
(ADR-0015 decision 13). A `renamed = { from = "<old>" }` clause's `from` value
SHALL satisfy that same interface-name rule, and a `from` naming a
currently-declared construct that is not itself renamed away SHALL be refused —
so no object is claimed twice (ADR-0015 decision 10), while a swap (each end
renamed to the other) and a chain (each link's target renamed onward) are
admitted. Validation failures SHALL be reported with actionable
messages and SHALL prevent compilation.

#### Scenario: Duplicate interface name
- **WHEN** two ports request the same interface name
- **THEN** validation fails and no compilation is attempted

#### Scenario: Malformed MAC
- **WHEN** a port declares a syntactically invalid MAC address
- **THEN** validation fails with a message identifying the offending
  port

#### Scenario: Unknown tenant reference
- **WHEN** a port names `tenant = "router"` and no `[tenant.router]`
  table exists
- **THEN** validation fails naming the port and the missing tenant

#### Scenario: Reserved name declared
- **WHEN** a `[tenant.kernel]` table is declared
- **THEN** validation fails stating the name is reserved for the root
  dataplane

#### Scenario: Name is not a valid interface name
- **WHEN** a declared construct name exceeds 15 characters, contains `/`
  or whitespace, is `.` or `..`, or matches the reserved `family.N`
  pattern (e.g. `dpni.4`)
- **THEN** validation fails naming the construct and the violated rule,
  and no compilation is attempted

#### Scenario: Rename from a currently-declared construct is rejected
- **WHEN** a construct declares `renamed = { from = "<old>" }` and `<old>`
  is itself currently declared and carries no `renamed` clause of its own
- **THEN** validation fails, naming the `from`-target and stating a
  construct cannot be claimed twice (ADR-0015 decision 10)

#### Scenario: A rename swap is accepted
- **WHEN** two constructs in one edit each declare `renamed` naming the
  other (`wan0` from `eth0` and `eth0` from `wan0`)
- **THEN** the config is accepted, since every `from`-target is itself
  renamed away and no object is claimed twice

### Requirement: The config surface carries the dpcon priority knob
The `dpaa2-config` schema SHALL surface one additive intent knob
(design D9): a dpcon priority knob (DPCON-I3). It SHALL be optional and
additive — a config that omits it SHALL parse to the same `Intent` as
before this change (defaults preserve current derivation) — and SHALL
convert into the backend-neutral `Intent` without leaking TOML/serde
types into `dpaa2-api`. A malformed or out-of-range value SHALL be
refused with an actionable message consistent with the existing refusal
idiom, before any compilation. There is no `single_sender` knob:
`DPNI_OPT_SINGLE_SENDER` is consumer-typed (already in `Profile::Pmd`,
dpni-typestate design D3) and settled board-side by the V-TRAF-1 wire
variant (cross-dprc-links design D9), never an intent field.

#### Scenario: The knob parses and converts to neutral intent
- **WHEN** a config declares the dpcon priority knob
- **THEN** it yields an `Intent` carrying the knob with no
  TOML/serde-specific types reaching `dpaa2-api`

#### Scenario: A malformed knob is refused at parse
- **WHEN** the knob carries an out-of-range or malformed value
- **THEN** validation fails with an actionable message naming the knob,
  and no compilation is attempted

#### Scenario: An omitted knob preserves the current meaning
- **WHEN** a config omits the knob
- **THEN** it parses to the identical `Intent` it produced before this
  change

### Requirement: Link tables carry no attributes
A `[link.<name>]` table SHALL admit only its two tenant ends
(`interface_a`/`interface_b`); it SHALL carry no rate and no other
attribute (design non-goal: no NXP script ever used link rates, so rates
stay unexpressed by refusal-by-omission at the schema). An unknown key on
a link table SHALL be refused by the parser, consistent with the
existing validation idiom.

#### Scenario: A rate on a link is refused by omission
- **WHEN** a `[link.<name>]` table declares a `rate` or any attribute
  beyond its two ends
- **THEN** validation fails naming the link and the unexpected key, and
  no compilation is attempted


### Requirement: The northbound schema parses the switched-domain construct

The declarative topology schema SHALL parse the switched-domain
construct into the backend-neutral model: a name-keyed construct
(ADR-0015) declaring its steering tenant, its ports (dpmac uplinks and
member dpnis by name), and the optional `mac_table_size` sizing input
(learnable MACs per switched domain). Field
enumerations SHALL be linted against the model vocabulary (ADR-0014).
The schema SHALL NOT expose `flooding_cfg`, `broadcast_cfg`, or the
control-interface flag — those are derivation outputs of the
bindability law, not intent.

#### Scenario: A switched-domain round-trips

- **WHEN** a topology file declaring a switched-domain is parsed and
  re-rendered
- **THEN** the backend-neutral construct carries the declared name,
  tenant, ports, and sizing, unchanged

#### Scenario: A forced field in the file is refused

- **WHEN** a topology file sets a bindability-law field (for example a
  flooding mode) on a switched-domain
- **THEN** parsing refuses with a typed unknown-field error naming the
  construct

### Requirement: The northbound schema parses the shared-uplink construct

The declarative config surface SHALL parse the shared-uplink construct
into the backend-neutral model: the steering owner, the uplink port
reference, and the consumer list, each consumer naming its tenant and
regime. Parse SHALL enforce the vocabulary rules (ADR-0014 linted
enumerations) and refuse unknown steering owners or methods at the
schema boundary, before compilation.

#### Scenario: A shared-uplink stanza round-trips

- **WHEN** a config file declares a shared-uplink with a steering
  owner, an uplink, and consumers across two tenants
- **THEN** parsing yields the backend-neutral construct with the same
  identities, and re-rendering loses nothing

#### Scenario: An unknown steering owner is refused at parse

- **WHEN** a config file declares a steering owner outside the
  enumerated vocabulary
- **THEN** parse refuses with a typed error naming the field and the
  accepted values — the error never reaches the compiler
