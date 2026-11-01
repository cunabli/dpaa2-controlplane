# topology-config — dpdmux-typestate delta

## ADDED Requirements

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
