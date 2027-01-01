## MODIFIED Requirements

### Requirement: McControl actuates dpni↔dpni connect, disconnect, and observe, ancestor-explicit
`McControl` SHALL actuate the dpni↔dpni edge — connect, disconnect, and
observe — with the issuing container named explicitly: the connect and
disconnect SHALL be issued at a common ancestor of both endpoints (the
root container of the run), rendering the cross-container
form `connect_in(ancestor, dpni, peer)` (design D2/D6). A child-issued
connect the MC refuses `No privilege (0x4)` without
`TOPOLOGY_CHANGES_ALLOWED` (V-DPCI-1) SHALL surface as a typed refusal,
not an untyped backend error.

#### Scenario: A cross-container connect names the ancestor
- **WHEN** the executor connects two dpnis resident in different child
  containers
- **THEN** it issues one `McControl` connect scoped to their common
  ancestor, not to either child

#### Scenario: Child-issued connect without the gate is a typed refusal
- **WHEN** a connect is attempted from a child container lacking
  `TOPOLOGY_CHANGES_ALLOWED`
- **THEN** the shim returns the typed `No privilege (0x4)` refusal,
  distinguishable from a backend error and from an MC pair-legality
  refusal
