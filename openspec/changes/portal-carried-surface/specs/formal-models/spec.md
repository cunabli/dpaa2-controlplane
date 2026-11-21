# Spec Delta

## ADDED Requirements

### Requirement: The backend routing contract is modeled and replayed
A formal model SHALL state the mid-campaign routing law — for each
ledger state and each composite, which backend carries each internal
leg — and its invariants SHALL be replayed against the dispatch
implementation (rule 6: the harness re-derives the verdict, never
trusting structure alone).

#### Scenario: No leg rides a refused backend
- **WHEN** the model walks a partially migrated ledger state and a
  composite's legs
- **THEN** no leg is routed to a backend its family's ledger rows
  refuse, and the replayed implementation routes identically

#### Scenario: A single-family composite never splits
- **WHEN** every internal verb of a composite belongs to one family
- **THEN** the model routes all its legs to that family's backend as one
  unit, and the replay confirms the implementation does the same
