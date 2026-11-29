# Spec Delta

## ADDED Requirements

### Requirement: Every preflighted suite passes the vacuity lint

The vacuity lint SHALL read every rendered suite that carries a preflight,
not a named subset, and SHALL fail in both mutation directions: a preflight
that can no longer fail against the suite's own expectations is refused as
vacuous, and a suite expectation with no preflight witnessing it is refused
as unwitnessed (mc-portal-backend review finding F-E: the lint read one
suite while the board README claimed every suite). The set of suites the
lint read SHALL be observable, so a suite silently dropping out of the
lint's reach is itself a refusal.

#### Scenario: A newly rendered preflighted suite is linted without wiring

- **WHEN** suite generation renders a new batch suite that carries a
  preflight
- **THEN** the next lint run reads it with no per-suite registration, and
  the lint's recorded reach includes the new suite by name

#### Scenario: A vacuous preflight is refused

- **WHEN** an amendment leaves a suite's preflight unable to fail against
  that suite's expectations
- **THEN** the lint names the suite and the vacuous check, and exits
  non-zero

### Requirement: Banked verdicts cite durable raw evidence

Every verdict bank entry SHALL carry an archive stamp that resolves to a
durable raw record — a committed transcript or an archived capture — and
a banked verdict SHALL be re-derivable offline from the record its stamp
names (self-application rule 6: the harness re-derives the verdict it
replays). Prose documents SHALL cite banks by stable id, never by
machine-local results paths (mc-portal-backend review finding F-D: every
campaign-era bank carried `"archive": null` and two ADRs cited uncommitted
`results/` paths).

#### Scenario: An unstamped bank is refused at bank time

- **WHEN** a sitting's verdicts are banked without an archive stamp
  resolving to a durable record
- **THEN** the banking check refuses the entry, naming the bank id

#### Scenario: A banked verdict re-derives from its stamped record

- **WHEN** the stamped record of a banked verdict is replayed offline
- **THEN** the re-derived verdict equals the banked verdict, with no board
  attached
