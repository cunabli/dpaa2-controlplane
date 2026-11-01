# intent-compiler — matcher-unification delta

## ADDED Requirements

### Requirement: Co-located same-construct carriers are refused at compile

Compilation SHALL refuse, by name, any intent that places dpni rows of one
construct for two or more tenants in a single container — restricted tenants
sharing a holder, or root-pooled tenants, carrying the same fabric membership,
attach, downlink, or link construct. The grouping counts a software fabric's
forwarder-owned wire rows, so a member co-located with its own forwarder
refuses, and a link whose two ends resolve to one container refuses: the
board cannot carry which co-located tenant owns which row (container, label,
and peer all coincide), so the shape is unrepresentable rather than matched
by guess. The refusal SHALL name the construct and the co-located tenants.
A single tenant whose construct lawfully owns several rows in its own
container — a software-fabric forwarder's per-member wire rows — is not a
collision and SHALL compile; the collision policy for those rows belongs to
the resolution ladder (design D5), not the compiler.

#### Scenario: Two restricted tenants attaching one fabric from one container refuse

- **WHEN** two tenants resolve to one container and both declare membership of
  the same hardware fabric
- **THEN** compilation refuses with a typed error naming the fabric and both
  tenants, before any plan exists

#### Scenario: A link between a holder and its restricted drawer refuses

- **WHEN** a link's two ends are a public holder and a tenant restricted into
  that holder's container
- **THEN** compilation refuses with a typed error naming the link and both
  tenants (the single-tenant self-link is already refused as `LinkSelfLoop`,
  so no lawful both-ends-one-container link exists)

#### Scenario: A member co-located with its own forwarder refuses

- **WHEN** a software-fabric member is restricted into the forwarder's
  container, so the forwarder's wire-owner row and the member's row share one
  container under one label
- **THEN** compilation refuses with a typed error naming the fabric and both
  tenants

#### Scenario: The forwarder's own multiplicity still compiles

- **WHEN** a software fabric gives its forwarder one wire-owner row per member
  in the forwarder's container
- **THEN** compilation succeeds and the rows carry the bare construct name as
  label, unmodified
