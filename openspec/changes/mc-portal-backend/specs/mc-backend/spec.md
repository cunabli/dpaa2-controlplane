# Spec Delta

## ADDED Requirements

### Requirement: A portal-backed McControl stands beside the restool shim
`dpaa2-mc` SHALL provide a second `McControl` implementation carried by
the MC-portal transport, behind the unchanged trait (ADR-0004 §3 — the
trait does not change shape for the migration). The restool shim remains
the reference oracle; neither implementation is compiled out.

#### Scenario: Both backends satisfy the same contract
- **WHEN** the shared `McControl` contract tests run against the restool
  shim and the portal backend
- **THEN** both pass the same suite with no per-backend test forks

### Requirement: Dispatch is keyed by the verb's owning family
Mixed-backend dispatch SHALL key on the command mnemonic's family prefix
(the verb owner), never on the target object: a connect of a dpni to a
dpmac is a DPRC verb and rides the dprc family's backend.

#### Scenario: A cross-family wire rides the verb owner's backend
- **WHEN** dpni is migrated to the portal, dprc is not, and a plan wires a
  dpni to a dpmac
- **THEN** the dpni-prefixed verbs ride the portal and the connect (a
  DPRC verb) rides restool

### Requirement: The migration ledger is an IR resident, checked, and drives the default
The family×verb×backend migration ledger SHALL live as an IR resident
under `data/` (ADR-0026), keyed `family.verb` with one row per catalogued
adapter and harness verb — read and observation verbs included — carrying
each row's pinned command version, authored backend, and gate-evidence
ids, and compile into the per-family dispatch default. A `cargo test`
SHALL fail when a row flips to portal without its gates, re-deriving rows
from the compiled sums rather than trusting the data file — a migrated
family with an unencoded read verb is a red row.

#### Scenario: A premature flip fails the build
- **WHEN** a ledger row is flipped to portal without linked gate evidence
- **THEN** the ledger check fails `cargo test`

#### Scenario: Observation verbs cannot be undercounted
- **WHEN** a family migrates while one of its read verbs used by the
  census or status face has no portal encoder
- **THEN** the generated ledger shows that verb as a red row and the check
  fails

### Requirement: One global incident lever forces restool
The backend selection SHALL accept exactly one runtime override: a global
force-restool switch that moves every family back to the restool shim in
one invocation, overriding the ledger default. No per-family runtime
override SHALL exist.

#### Scenario: The lever wins over the ledger
- **WHEN** the force-restool override is set while the ledger defaults
  several families to the portal
- **THEN** every verb of every family is carried by restool for that run

### Requirement: Retry and tolerance policy carries to the portal path
The busy-portal bounded retry and the shim's tolerance policy SHALL apply
to the portal backend equivalently: a transient `EBUSY` on the shared root
portal is retried within the same bounds, and exhaustion surfaces the same
typed refusal the restool path surfaces.

#### Scenario: A busy root portal does not abort the run
- **WHEN** the kernel holds the root portal and the ioctl returns `EBUSY`
  within the retry budget
- **THEN** the command is retried and the run proceeds once the portal
  frees, matching the restool path's observed behavior

### Requirement: Portal refusals render the same typed errors as restool
For every frozen error trace of a migrated family, the typed refusal
produced through the portal's status mapping SHALL equal the one produced
through the restool shim's parse — the "equivalent error surfaces" half of
the differential gate (ADR-0004 §3/§6).

#### Scenario: Frozen error traces agree across backends
- **WHEN** a family's frozen refusal traces replay through both backends'
  error mapping
- **THEN** the resulting typed refusals are equal case by case

### Requirement: The actuation journal records the portal frames
The Recording journal SHALL extend each portal-carried actuation with the
ordered captures of its whole session — each the raw command frame, the
raw response frame, the family/verb names, and a run-scoped sequence
number — the introspection seam and the trace source for live-run
conformance.

#### Scenario: A journaled actuation carries its frames
- **WHEN** a plan actuates through the portal backend with recording on
- **THEN** each journal entry holds its session's captures in wire order,
  each with the sent frame, the received frame, the family/verb names,
  and a sequence number, beside the observed-values record
