# indicator-catalog Specification

## Purpose

Known firmware behavior is typed data, not prose: indicators name
characterized behavior with evidence citations, sightings record their
occurrences across firmware versions, and disposition consults the
catalog before filing findings (ADR-0028).

## Requirements

### Requirement: Known firmware behavior is a typed indicator
An indicator SHALL be a typed row on the expectation side (beside the
ADR-0026 evidence rows) carrying a stable id, the behavior it names, an
evidence citation, and a revisit trigger. The trace crate SHALL carry no
indicator knowledge.

#### Scenario: An indicator cites its evidence
- **WHEN** an indicator row is added to the catalog
- **THEN** schema validation refuses it without a stable id, an evidence
  citation, and a revisit trigger

#### Scenario: Minting is the formal output of a recorded-unknown verdict
- **WHEN** a human triages a novel finding as a recorded baseline unknown
- **THEN** the verdict lands as a new indicator row citing the finding's
  trace as evidence, and the finding closes referencing the indicator

### Requirement: Refusals match the catalog before filing findings
Disposition SHALL match a refused step against the indicator catalog
first; a match SHALL record a sighting instead of filing a finding.

#### Scenario: A known behavior records a sighting, not a finding
- **WHEN** a refused step matches an indicator
- **THEN** a sighting is recorded naming the indicator, the trace, and
  the step, and no finding is filed

#### Scenario: A sighting extends provenance across firmware versions
- **WHEN** an indicator matches under a firmware version it has not been
  sighted on
- **THEN** the sighting records that firmware witness and IR revision,
  extending the indicator's observed range
