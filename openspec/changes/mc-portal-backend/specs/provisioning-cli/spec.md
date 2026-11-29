# Spec Delta

## ADDED Requirements

### Requirement: Southbound selection is an invocation concern
The CLI SHALL select the southbound strategy per invocation — ledger
default when unstated, or an explicit `--southbound restool` force — and
SHALL NOT read a southbound strategy from the topology intent document:
the same intent converges identically whatever transport carries it
(ADR-0018 hexagonal seam).

#### Scenario: Default rides the ledger
- **WHEN** the CLI converges with no southbound flag
- **THEN** each family's verbs ride the backend the migration ledger
  defaults for that family

#### Scenario: Intent files carry no transport
- **WHEN** a topology document containing any transport or backend key is
  parsed
- **THEN** parsing refuses it as an unknown key, the same as any other
  non-intent content

### Requirement: The incident lever is visible in the run report
When the global force-restool lever is active, the CLI's run output and dry-run preview SHALL state it,
so an operator reading the report knows
the portal was bypassed and migrated defaults did not apply.

#### Scenario: A forced run says so
- **WHEN** a converge runs with `--southbound restool` while the ledger
  defaults some families to the portal
- **THEN** the report names the lever as active and the backends actually
  used
