# cli-error-codes Specification

## Purpose
Define how `dpaa2ctl` reports failure: the public error catalogue, the
rendering of a failure in both forms, `--explain`, and the exit codes.
## Requirements
### Requirement: Every failure carries a public code and name
Every failure the binary reports SHALL carry a code of the form `E` plus
four digits and a kebab-case name, both defined in one published
catalogue under `api/`. A code SHALL never be reused or renumbered. A
catalogue entry SHALL hold the code, the name, a one-line summary and a
longer explanation of why the failure is flagged and what its impact is,
prescribing no solution, and SHALL refer to no internal artifact. One code
SHALL stand for one distinct reason; inside a class codes SHALL run in
order without gaps. Every error and refusal the library can return SHALL
map to a code; a library error without a code SHALL fail the build or a
test.

#### Scenario: A new library refusal cannot ship uncoded
- **WHEN** the library gains a refusal variant with no mapping
- **THEN** the CLI crate fails to build or its mapping test fails

#### Scenario: A shipped code cannot be withdrawn silently
- **WHEN** a catalogue entry is removed or its number changed
- **THEN** the catalogue test fails against the committed code list

### Requirement: A failure renders in both forms
In the table form a failure SHALL be written to stderr as
`error[<code>]: <name>: <message>`, one block per reason, followed by an
indented `object:` line where it applies, and stdout SHALL stay empty. In
the JSON form a failure SHALL be one document on stdout of kind `error`
carrying an `errors` list with one entry per reason, also for a single
reason; each entry SHALL carry `code`, `name`, `message`, `object` and
`firmware_status`, the last being the raw firmware status when the
firmware refused and `null` otherwise. A
failure while acting SHALL also list what the run undid and what remains.

#### Scenario: A script reads a refusal without parsing prose
- **WHEN** a command is refused under `--format json`
- **THEN** stdout is one document of kind `error` whose `errors` entries
  each carry the `code` of one reason

#### Scenario: A firmware refusal keeps the raw status
- **WHEN** the firmware refuses a command
- **THEN** the error report carries the firmware's status value

### Requirement: A code can be explained offline
`dpaa2ctl --explain <CODE>` SHALL print the catalogue entry for the code
and exit 0 without opening a board. An unknown code SHALL be a usage
error.

#### Scenario: Explain works without a board
- **WHEN** the operator runs `dpaa2ctl --explain` with a catalogued code
  on a machine without the Management Complex
- **THEN** the summary and explanation are printed and the exit code is 0

### Requirement: The exit code separates five outcomes
The binary SHALL exit 0 when the command is done or its answer is yes; 1
when the answer is no and nothing went wrong; 2 on a usage error; 3 when
the command was refused before acting and the board is unchanged; 4 when
it failed while acting.

#### Scenario: A negative answer is not a failure
- **WHEN** `intent status` finds the board differs from the intent
- **THEN** the exit code is 1 and no error report is written

#### Scenario: A refusal changes nothing
- **WHEN** `intent apply` is refused for lack of consent
- **THEN** the exit code is 3 and no command reached the board

#### Scenario: A mid-run failure is distinguishable
- **WHEN** a run fails after acting and rolls back
- **THEN** the exit code is 4 and the report lists the unwound actions

#### Scenario: A mid-run failure names its step
- **WHEN** `intent apply` fails partway through a run
- **THEN** the error names the step the run was in, in plain words, and
  the JSON report carries the step's key, which is permanent once shipped

### Requirement: A board the command cannot read fails the command
Every command that needs the board SHALL fail before any act with the
`board-not-accessible` code and exit 3 when the root container's device
cannot be opened, under either backend. No command SHALL turn a failed
board read into `unknown` or a warning: a failed read SHALL fail the
command with the library's code. `unknown` SHALL appear only for a fact
the library does not read or itself answers as absent.

#### Scenario: A device that cannot be opened refuses every board command
- **WHEN** any command that needs the board runs with `--backend auto` or
  `--backend restool` and the root container's device cannot be opened
- **THEN** the exit code is 3, the error carries `board-not-accessible`
  and names the device, and nothing else ran

#### Scenario: An unreadable pending rebind fails intent status
- **WHEN** `intent status` cannot read the pending rebinds
- **THEN** the command fails with the library's code and exit 3, and no
  status report is written
