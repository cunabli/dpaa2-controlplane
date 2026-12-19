## ADDED Requirements

### Requirement: The floor refuses process references in operator output
The floor SHALL carry two lanes that hold the ban on process references
in what the binary emits (cli-output-contract requirement: no output
refers to the development process): one scans every committed CLI
snapshot, and one scans the string literals of non-test source in every
crate, for decision record numbers, design-decision and task numbers,
tracker ids, change names, board suite ids and register row ids. Each
lane SHALL run in report-only mode until the tree is clean and SHALL be
enforcing from then on; an exemption SHALL be an allowlist row that
carries its reason.

#### Scenario: A reference in a snapshot blocks the floor
- **WHEN** a committed CLI snapshot contains a decision record number
- **THEN** the enforcing floor is red and names the file and the line

#### Scenario: A reference in an error string blocks the floor
- **WHEN** a non-test string literal in any crate contains a board suite
  id
- **THEN** the enforcing floor is red and names the file and the line

### Requirement: The floor vets the CLI's JSON against its schema
The floor SHALL run the schema vet over every committed JSON snapshot the
CLI tests produce, against the CUE schema under `api/`, in concrete mode,
together with the schema's accept and refusal fixtures and the drift
check of the exported error and help catalogues. A command in the tree
with no JSON snapshot SHALL fail a test, so the vet covers every document
kind.

#### Scenario: A report that drifts from the schema blocks the floor
- **WHEN** a JSON snapshot carries a field or a value the schema does not
  admit
- **THEN** the floor is red with the vet's refusal naming the snapshot

#### Scenario: An unvetted command is caught
- **WHEN** a command is added to the tree without a JSON snapshot
- **THEN** the coverage test fails naming the command

### Requirement: The floor refuses environment reads outside the entry point
The floor SHALL fail when the non-test source of any crate the binary
links reads an environment variable outside the binary's entry point,
and SHALL build, lint and test the board-witness feature, so code that
only the witness build compiles is still checked. The check SHALL prove
itself on each run against a planted read.

#### Scenario: A stray environment read blocks the floor
- **WHEN** library source reads an environment variable
- **THEN** the floor is red and names the file and the line
