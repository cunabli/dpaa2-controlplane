# Spec Delta

## ADDED Requirements

### Requirement: The portal carries the tier-C verb surface
The portal `McControl` SHALL carry the catalogued verbs of the six
tier-C families — dpaiop, dpci, dpdcei, dpdmai, dprtc, dpdbg — plus
`dpmng.get_version`, each verb pinned to its catalogued command version
inside the kernel-ioctl allowlist (ADR-0004 §8 — all 36 tier-C verbs
are allowlist-accepted, so no VFIO consumer rig joins this scope). All
8 dpaiop verbs SHALL stay encoded in the typed sums even where the
ledger rules them unreachable.

#### Scenario: A flipped tier-C verb rides the portal
- **WHEN** a tier-C family's ledger rows read portal and the engine
  dispatches one of that family's verbs
- **THEN** the portal encodes the catalogued command at its pinned
  version and no restool process is spawned

#### Scenario: dpaiop reads are encoded but unroutable
- **WHEN** the ledger check re-derives rows from the compiled sums
- **THEN** all 8 dpaiop verbs have encoders — the undercounted-verbs
  check passes — while the four token-bearing reads carry the
  `unreachable` disposition instead of a portal flip

#### Scenario: The dpmng row flips on banked startup evidence
- **WHEN** the `dpmng.get_version` ledger row flips to portal
- **THEN** its gate evidence cites the banked startup
  firmware-assertion captures already carried by the portal transport,
  and no sitting is scheduled for it

### Requirement: Tier-C create shapes are typestate-correct, not bug-for-bug
Typed tier-C shapes SHALL exclude untestable or discarded knobs rather
than reproduce restool's client surface: the dpci create shape carries
no options word (DPCI-I2), the dpdmai create shape demands explicit
`num_queues` (DPDMAI-I5), dprtc and dpdbg are type-level singletons,
and an asymmetric dpci pair is refused at the type (V-DPCI-2
unknown 5). Wire bytes coincide with restool's as a corollary of the
typed vocabulary, never as a goal.

#### Scenario: The options-less dpci create matches restool's bytes
- **WHEN** the offline byte-differential replays a dpci create with
  explicit operands on both backends
- **THEN** the frames are byte-equal with no divergence exception —
  the typed shape zero-fills what restool's client left uninitialized

#### Scenario: An asymmetric dpci pair cannot be expressed
- **WHEN** a caller attempts to construct a dpci pair whose two ends
  disagree on priorities
- **THEN** the construction is refused at the type, before any wire
  activity

#### Scenario: A dpdmai create never rides the firmware default
- **WHEN** a dpdmai create shape is constructed
- **THEN** `num_queues` is an explicit operand of the shape — no
  construction path leaves it to the MC's undocumented default

### Requirement: The bus rescan is a kernel bus write
The bus rescan SHALL actuate through the kernel control port's fsl-mc
sysfs bus-write primitive, replacing the restool-routed fixed rescan
path (ruling R-3.7-2, bead dpaa2-controlplane-teb.14). No production
path SHALL spawn restool to rescan the bus.

#### Scenario: A converge rescans with restool absent
- **WHEN** a converge needs a bus rescan on a system with no restool
  binary installed
- **THEN** the rescan actuates through the sysfs bus write and the
  converge proceeds

## MODIFIED Requirements

### Requirement: The migration ledger is an IR resident, checked, and drives the default
The family×verb×backend migration ledger SHALL live as an IR resident
under `data/` (ADR-0026), keyed `family.verb` with one row per catalogued
adapter and harness verb — read and observation verbs included — carrying
each row's pinned command version, authored backend, and gate-evidence
ids, and compile into the per-family dispatch default. The backend field
SHALL mean "which transport carries it, or proof none can": beside
`restool` and `portal` it admits the terminal value `unreachable`,
ruled only in the lx2160a silicon export — never the platform-neutral
verb catalogue — for a verb whose required token is unmintable on this
silicon, with structural-proof evidence ids (an invariant plus a
witnessed refusal), never fabricated captures. A `cargo test`
SHALL fail when a row flips to portal without its gates, re-deriving rows
from the compiled sums rather than trusting the data file — a migrated
family with an unencoded read verb is a red row — and SHALL fail equally
when an `unreachable` row lacks its structural evidence ids.

#### Scenario: A premature flip fails the build
- **WHEN** a ledger row is flipped to portal without linked gate evidence
- **THEN** the ledger check fails `cargo test`

#### Scenario: Observation verbs cannot be undercounted
- **WHEN** a family migrates while one of its read verbs used by the
  census or status face has no portal encoder
- **THEN** the generated ledger shows that verb as a red row and the check
  fails

#### Scenario: An unreachable ruling needs structural proof
- **WHEN** a ledger row is set to `unreachable` without evidence ids
  naming the invariant and the witnessed refusal that prove the token
  unmintable
- **THEN** the ledger check fails `cargo test`

#### Scenario: The ruling stays in the silicon export
- **WHEN** the platform-neutral verb catalogue is read
- **THEN** no catalogue row carries `unreachable` — the disposition
  lives only in the lx2160a export, where the silicon proof holds

### Requirement: The not-carried surface at campaign end is exactly the ruled classes
The portal SHALL carry the complete consumed `McControl` surface once the
migration ledger shows no restool default remaining, and the production
engine SHALL converge, observe, and tear down the board with restool
absent from the filesystem — restool remains the verify-side oracle
only. A not-carried refusal from the portal SHALL remain producible only
from the named ruled surfaces: (1) the bare `PortalMc` intent-port
methods, until their composites move into core choreography (bead
dpaa2-controlplane-t4s); and (2) the operand-override refusals design
D16 keeps deliberately — restool `create_args` flag strings and the
non-default dpio create shape — built only when a campaign suite needs
portal-side overrides (bead dpaa2-controlplane-lah.22.3, closed
wont-do). The typed not-carried variant outlives the campaign.

#### Scenario: The final flip leaves only the ruled refusal surfaces
- **WHEN** the last family's rows flip and the full-portal suite runs
- **THEN** every remaining not-carried producer in the portal is one of
  the named ruled surfaces and nothing else

#### Scenario: The engine runs with no restool binary
- **WHEN** the ledger shows no restool default and a converge, observe,
  and teardown cycle runs on a system with no restool binary installed
- **THEN** the cycle completes without spawning restool
