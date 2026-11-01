# intent-compiler — matcher-unification delta

## ADDED Requirements

### Requirement: Co-located same-construct carriers are refused at compile

Compilation SHALL refuse, by name, any intent that places dpni rows of one
construct for two or more tenants in a single container — restricted tenants
sharing a holder, or root-pooled tenants, carrying the same fabric membership,
attach, downlink, or link construct. The refusal SHALL name the construct and
the co-located tenants. A single tenant whose construct lawfully owns several
rows in its own container — a software-fabric forwarder's per-member wire
rows, a same-container link — is not a collision and SHALL compile; the
collision policy for those rows belongs to the resolution ladder (design D5),
not the compiler.

#### Scenario: Two restricted tenants attaching one fabric from one container refuse

- **WHEN** two tenants resolve to one container and both declare membership of
  the same hardware fabric
- **THEN** compilation refuses with a typed error naming the fabric and both
  tenants, before any plan exists

#### Scenario: The forwarder's own multiplicity still compiles

- **WHEN** a software fabric gives its forwarder one wire-owner row per member
  in the forwarder's container
- **THEN** compilation succeeds and the rows carry the bare construct name as
  label, unmodified
