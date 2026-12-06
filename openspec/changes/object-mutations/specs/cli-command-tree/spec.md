## MODIFIED Requirements

### Requirement: Object verbs come from one closed vocabulary
The verbs under `object <family>` SHALL be drawn from one closed
vocabulary in which the same word names the same act for every family:
`list`, `show`, `create`, `destroy`, `connect`, `disconnect`, `assign`,
`unassign`, `config`, `bind`, `unbind`. No synonym or abbreviation SHALL be
accepted. Every verb of the vocabulary SHALL be exposed for each family
the library carries it for.

#### Scenario: A synonym is refused
- **WHEN** the operator runs `dpaa2ctl object dpni ls`
- **THEN** the tool reports a usage error and exits 2

#### Scenario: A deletion synonym is refused
- **WHEN** the operator runs `dpaa2ctl object dpni delete dpni.3`
- **THEN** the tool reports a usage error, exits 2, and sends nothing to
  the board
