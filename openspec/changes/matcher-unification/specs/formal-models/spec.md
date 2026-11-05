# formal-models — matcher-unification delta

## ADDED Requirements

### Requirement: The matching relation models the composite identity key

`models/intent/match.qnt` SHALL model row identity as a composite key over the
board observables — structural anchor, wired peer, container, label, config —
evaluated as the staged ladder of ADR-0015 decisions 9–11, extended so that:
observed objects and compiled constructs carry a container and an identity
distinct from the construct name, admitting N rows per name; a peer rung binds
a row to the construct whose unique wired end it is observed connected to,
ranked with the anchor rung; the label passes scope to (family, container) and
bind injectively; and the per-construct collision policy is rendered by the
stage-0 duplicate refusal (singleton families, refused before any config is
read) and the leftover rung's arms — any sound bijection over interchangeable
rows, a named `Ambiguous` refusal for rows whose configs differ — keyed per
(family, container, label). Selection, traversal,
and rejection SHALL each be witnessed by a named directed run, the perturbation
alphabet SHALL reach same-construct sibling rows, and the extended relation
SHALL hold the standing identity laws, including the converge fixpoint, under
the simulator rung of the CI ladder.

#### Scenario: The peer rung selects over the tie-break

- **WHEN** a directed run offers two same-key rows where one is wired to the
  claiming construct's unique peer end and the other has the lesser handle
- **THEN** the relation binds the wired row to the claimant and the lesser
  handle remains free for the remaining claim

#### Scenario: Injective traversal never double-binds

- **WHEN** the simulator walks intents whose constructs own several same-label
  rows in one container
- **THEN** no reachable state binds one row to two constructs or one construct
  to two rows, and the identity laws hold on every converge

#### Scenario: Non-interchangeable leftovers refuse by name

- **WHEN** a directed run leaves two same-(family, container, label) rows whose
  configs differ, with one construct wanting one row
- **THEN** the verdict is the named ambiguity refusal and the apply step
  changes nothing
