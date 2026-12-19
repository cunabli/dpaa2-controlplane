# quality-floor Specification

## Purpose
The repository's mechanized offline gate floor: which lanes a green floor
has run, what each lane refuses, and the standing claim that floor green
reproduces from a fresh clone with no machine-local state.
## Requirements

### Requirement: Embedded build inputs are git-tracked
Every file a crate embeds at compile time (an `include_str!` or
`include_bytes!` target) SHALL be tracked by git, and the floor SHALL
refuse a build whose embedded input is untracked, naming the file. A
fresh clone then compiles every test the sealed tree compiled
(mc-portal-backend review finding F-B: three regression pins compiled
only against machine-local capture files).

#### Scenario: An untracked embedded input fails the floor
- **WHEN** a test embeds a results capture that exists on the author's
  machine but is not tracked by git
- **THEN** the floor lane exits non-zero and names the untracked target,
  before any seal records a green floor

#### Scenario: A fresh clone reproduces floor green
- **WHEN** the floor is green at a commit and the commit is cloned onto a
  clean machine
- **THEN** every embedded input resolves and the same lanes pass

### Requirement: The floor executes the suite vacuity lint
The floor SHALL carry a lane that executes the board-suite vacuity lint
(mbt-harness requirement: every preflighted suite passes the vacuity
lint), so the lint's verdict gates every seal rather than running only
when a developer invokes the test by hand.

#### Scenario: A vacuous suite blocks the floor
- **WHEN** a rendered suite's preflight can no longer fail against its
  own expectations
- **THEN** the floor is red with the lint's refusal, and the seal that
  would have banked the vacuous suite does not happen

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
