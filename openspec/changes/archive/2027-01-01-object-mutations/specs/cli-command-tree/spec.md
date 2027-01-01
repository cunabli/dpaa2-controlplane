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

### Requirement: One table defines which family has which verb
The `object` subtree SHALL be generated from one family-by-verb table. A
family SHALL offer a verb only when the library can carry it; a verb the
library cannot carry SHALL be absent from the tree, never present and
failing at run time. A test SHALL compare the table to the library and
fail on a difference.

#### Scenario: A family the board cannot create or read has only list
- **WHEN** the operator runs `dpaa2ctl object dpaiop --help`
- **THEN** the verb list names `list` and no other verb

#### Scenario: The table cannot drift from the library
- **WHEN** a family row lists a verb the library does not carry, or omits
  one it carries
- **THEN** the table test fails naming the family and the verb
