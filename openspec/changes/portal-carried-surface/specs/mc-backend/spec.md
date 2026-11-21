# Spec Delta

## ADDED Requirements

### Requirement: The portal carries each family's consumed composite surface
For every family the migration ledger can flip, the portal `McControl`
SHALL carry each composite method the dispatch layer routes to that
family, so a flipped family's production path never meets a not-carried
refusal. The consumed surface is the dispatch routing itself, never a
hand-maintained list.

#### Scenario: A carried composite behaves as restool's does
- **WHEN** a family's carry slice lands and the shared contract suite
  runs against the portal backend
- **THEN** the family's composite methods pass the same suite as the
  restool shim with no per-backend forks

#### Scenario: A family with an uncarried composite cannot flip
- **WHEN** the ledger authors a portal row for a family and the dispatch
  layer routes a composite method to that family which the portal does
  not carry
- **THEN** a compiled check refuses the flip and names the uncarried
  method — the refusal happens offline, never as a runtime error

### Requirement: The flip precondition re-derives from the routing
The flip precondition SHALL re-derive each family's consumed surface
from the compiled dispatch routing (rule 6 — the check never trusts a
transcribed list alone); a transcription, where one exists for
readability, is held to the routing by a drift check.

#### Scenario: A routing change re-arms the precondition
- **WHEN** a new composite method is added to the dispatch layer routed
  to an already-flipped family
- **THEN** the drift check fails until the portal carries the method or
  the routing decision is revisited — silent regression of a flipped
  family is impossible

### Requirement: The not-carried surface is empty at campaign end
When the migration ledger shows no restool default remaining, the portal
SHALL carry the complete `McControl` surface; the campaign-scoped
not-carried refusal retires with the last flip.

#### Scenario: The final flip retires the refusal class
- **WHEN** the last family's rows flip and the full-portal suite runs
- **THEN** no code path can produce a not-carried refusal and the typed
  variant's remaining uses are gone
