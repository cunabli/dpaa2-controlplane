## MODIFIED Requirements

### Requirement: Every actuation is journaled as observed

A transparent recording layer over the backend control traits SHALL
forward every verb unchanged and append each actuation's observed
result (assigned name/id, home container, bind state) to a run-scoped,
in-memory journal, one row per verb. The layer SHALL NOT alter, reorder,
or refuse a verb. The journal SHALL die with the run: nothing persists
and nothing is reserved (ADR-0008 unchanged). Recording SHALL sit
inside retry, so the journal holds the actuation that finally
succeeded. A verb whose acts all landed SHALL leave the row it leaves
today. A verb that failed after one of its acts landed SHALL leave a row
that carries the acts that landed and the object as the board numbers
it, so rollback addresses what the board received.

#### Scenario: The journal records observations, not intent

- **WHEN** a create verb succeeds and the MC assigns an object id
  other than the intended one
- **THEN** the journal row carries the observed id, and a later
  rollback addresses the object that exists, not the one intended

#### Scenario: A verb whose first act fails leaves no journal row

- **WHEN** the first act of a verb refuses or errors
- **THEN** the journal gains no row for it, and rollback unwinds only
  what the board actually received

#### Scenario: A verb that fails after an act landed leaves a partial row

- **WHEN** a create's first act lands and its label or plug act refuses
  or errors
- **THEN** the journal holds one row for that verb naming the created
  object and the acts that landed, and rollback destroys that object
  under the same reversal class a completed create has

#### Scenario: The run ends and the journal is gone

- **WHEN** a run completes, rolls back, or aborts
- **THEN** no journal state survives into the next run, which begins
  from re-observation alone
