## MODIFIED Requirements

### Requirement: dpni↔dpni links are representable in every container arrangement
The connection surface SHALL make a dpni↔dpni link representable
container-agnostically — root↔root, root↔child, and child↔child all
representable — with the connect issued at a common ancestor of both
endpoints (the root container of the run; design D2). The
surface SHALL NOT pre-forbid any container arrangement in the Rust types
except the loopback intent already refuses (`LinkSelfLoop`,
programmatic-parity); a pattern the MC refuses SHALL surface as a typed
refusal, never a silent drop or an untyped backend error (ADR-0013
§link).

#### Scenario: A cross-container link plans connect at the ancestor
- **WHEN** desired declares a link whose two dpni endpoints sit in
  different containers
- **THEN** the plan carries a Connect issued at their common ancestor,
  and the same arrangement with both endpoints in the root is equally
  representable

#### Scenario: An MC-refused pattern surfaces as a typed refusal
- **WHEN** a representable link resolves to a pattern the MC refuses
- **THEN** the refusal is surfaced as a typed value naming the refused
  pattern, not swallowed and not collapsed to a backend string
