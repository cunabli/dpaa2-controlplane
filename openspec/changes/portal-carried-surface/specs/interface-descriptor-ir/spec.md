# Spec Delta

## ADDED Requirements

### Requirement: The catalogue covers the dispatch-consumed surface
Every verb a production composite issues through the dispatch layer
SHALL have a catalogue row, and the coverage SHALL be checked both ways:
a consumed verb without a row fails, and the check names it.

#### Scenario: A consumed verb missing from the catalogue fails
- **WHEN** the dispatch layer issues a verb for which the catalogue
  holds no row
- **THEN** the coverage check fails naming the verb — the ledger cannot
  undercount a family's surface silently

#### Scenario: The ledger re-derives after the catalogue completes
- **WHEN** the missing consumed verbs gain catalogue rows
- **THEN** the exported ledger carries their rows with the restool
  backend and the flip precondition counts them
