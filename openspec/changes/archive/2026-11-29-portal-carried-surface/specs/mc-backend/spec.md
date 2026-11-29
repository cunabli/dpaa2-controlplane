# Spec Delta

## ADDED Requirements

### Requirement: The portal carries each family's consumed composite surface
The portal `McControl` SHALL carry, for every family the migration ledger
can flip, each composite method the dispatch layer routes to that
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

### Requirement: The not-carried surface at campaign end is exactly the ruled classes
The portal SHALL carry the complete consumed `McControl` surface once the
migration ledger shows no restool default remaining, and a not-carried
refusal from the portal SHALL remain producible only from the named ruled
surfaces: (1) the bare `PortalMc` intent-port methods, until their
composites move into core choreography (bead dpaa2-controlplane-t4s);
(2) the fixed-path bus rescan, restool-routed (ruling R-3.7-2); (3) the
families outside the campaign tier, until roadmap #13; and (4) the
operand-override refusals design D16 keeps deliberately — restool
`create_args` flag strings and the non-default dpio create shape — built
only when a campaign suite needs portal-side overrides (bead
dpaa2-controlplane-lah.22.3, closed wont-do). The typed not-carried
variant outlives the campaign.

#### Scenario: The final flip leaves only the ruled refusal surfaces
- **WHEN** the last family's rows flip and the full-portal suite runs
- **THEN** every remaining not-carried producer in the portal is one of
  the named ruled surfaces and nothing else
