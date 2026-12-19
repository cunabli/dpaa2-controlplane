# cli-output-contract Specification

## Purpose
Define what `dpaa2ctl` prints: the table and JSON forms, the per-verb table
shapes, the JSON schema contract, the stream discipline, color, the trace
file, the one-voice catalogue, and the ban on process references.
## Requirements
### Requirement: A result has a table form and a JSON form
Every command SHALL build a typed report and render it in the form
`--format` selects: `table` (the default) or `json`. The default SHALL NOT
depend on whether the output is a terminal. Both forms SHALL be
projections of the same report and SHALL state the same facts.

#### Scenario: The default is the table in a pipe
- **WHEN** a command runs with stdout connected to a pipe and no
  `--format`
- **THEN** the output is the table form

#### Scenario: Both forms carry the same facts
- **WHEN** a command runs once with each format against the same board
- **THEN** every value in the table appears in the JSON document under the
  same attribute name

### Requirement: stdout carries the result only
stdout SHALL carry the report and nothing else. Diagnostics SHALL go to
stderr at the level the verbosity options select: warnings and errors by
default, `-v` informational, `-vv` debug, `-vvv` wire-level, `-q` errors
only. Diagnostics are the tool's account of its own working and SHALL
never be needed to read a result.

#### Scenario: Verbose output does not disturb the result
- **WHEN** a command runs with `-vvv --format json`
- **THEN** stdout parses as one JSON document and the diagnostics are on
  stderr

### Requirement: Table shape follows the verb
A `list` SHALL render one header row and one flat row per object with a
fixed column set per family, a nested collection reduced to a count or a
short summary. A `show` SHALL render indented `key: value` lines, two
spaces per nesting level, a list of records as a sub-table under its key.
Containment SHALL be shown only by `mc objects`, as one block per
container whose lines follow a stated grammar; no table form draws a
tree. The table form SHALL offer no column selection.

#### Scenario: A list never wraps a nested collection
- **WHEN** the operator lists a family whose objects hold interfaces
- **THEN** each object is one row and the interfaces appear as a count

#### Scenario: A show nests by indentation
- **WHEN** the operator shows an object that holds interfaces
- **THEN** the interfaces render as a sub-table indented under their key

### Requirement: The JSON form is a schema-defined contract
The JSON form SHALL be exactly one document per invocation, carrying
`kind` and `schema_version`. Keys SHALL be snake_case. Values SHALL be
raw: numbers as numbers, identities as `family.N` strings, no unit folded
into a string. A fact the library does not read, or itself answers as
absent, SHALL be `null`, and `unknown` in the table, never zero or empty;
a read that fails is a failure of the command, not an unknown. A CUE schema under `api/`
SHALL define every document kind with closed definitions. The table
layout is not a contract.

#### Scenario: An unknown reading is not a zero
- **WHEN** the board's counter rows do not match the firmware's expected
  list
- **THEN** the JSON value is `null` and the table cell reads `unknown`

#### Scenario: An undeclared field fails the schema
- **WHEN** a report gains a field the schema does not define
- **THEN** the schema vet over the snapshots fails

### Requirement: An attribute has one name everywhere
An attribute SHALL carry the same words as an option name, a JSON key and
a table label: `--num-queues`, `num_queues`, `NUM_QUEUES`. A test SHALL
fail when an option of an object verb has no equally named key in that
family's report.

#### Scenario: Option and key agree
- **WHEN** a family's verb accepts an option naming an attribute
- **THEN** that family's `show` document carries the key of the same words

### Requirement: Output is printable ASCII with conservative color
Without color, every byte a command writes SHALL be printable ASCII or a
newline. `--color auto|always|never` SHALL default to `auto`. In `auto`,
color SHALL be emitted only to a terminal that declares color support
through `COLORTERM` or a color-capable `TERM`; `NO_COLOR` SHALL disable it
and `CLICOLOR_FORCE` SHALL enable it. The JSON form SHALL never be
colored. When color is on, the tool SHALL emit only color and bold
sequences from the eight basic colors, and SHALL emit no cursor movement,
line rewriting, progress display or hyperlink. Color SHALL never be the
only carrier of a meaning.

#### Scenario: A plain serial terminal gets no escape sequence
- **WHEN** a command runs on a terminal whose `TERM` is `vt220` with no
  `COLORTERM`
- **THEN** the output holds no escape sequence

#### Scenario: NO_COLOR wins over a color terminal
- **WHEN** a command runs on a color terminal with `NO_COLOR` set
- **THEN** the output holds no escape sequence

#### Scenario: Forced color in a pipe
- **WHEN** a command runs with `--color always` into a pipe
- **THEN** the table carries color sequences and only those

### Requirement: The Trace of an invocation can be written to a file
`--trace <FILE>` SHALL write the Trace of the invocation — the recorded
exchanges with the board, in the glossary sense — to the named file, for
every command that reaches the board, on success and on failure. The
option SHALL change no result and no exit code. Verbosity options SHALL
never be named or described as tracing.

#### Scenario: A failed command still leaves its Trace
- **WHEN** a command run with `--trace` fails while acting
- **THEN** the file holds the exchanges recorded up to the failure

### Requirement: No output refers to the development process
The binary SHALL emit nothing — in help, table, JSON, error report, or
diagnostic at any verbosity — that contains a decision record number, a design
decision or task number, a tracker id, a change name, a board suite id or
a register row id. A reason that such a reference used to carry SHALL be
stated in plain words. A test SHALL render the help of every command in
the tree and fail on a match.

#### Scenario: Help is free of process references
- **WHEN** the help of every command and subcommand is rendered
- **THEN** no page matches the process-reference pattern

#### Scenario: A reserved port is explained in plain words
- **WHEN** a report explains why a port is reserved
- **THEN** it says the port carries management traffic and cites no record

### Requirement: Every sentence a person reads comes from the catalogue in one voice
Every help text and every error sentence the binary prints SHALL come
from the catalogue under `api/`, and no help text SHALL be written in the
Rust source. One style rule, written once beside the catalogue, SHALL
govern them: what a thing is for, in active voice and plain words, with
no internal label and no markup. A command's or an option's `-h` line
SHALL be one line of at most 60 characters; `--help` MAY add paragraphs.
A library error SHALL print its catalogue sentence, never the library's
own text; a firmware status SHALL travel only in the JSON report.

#### Scenario: Help and catalogue match both ways
- **WHEN** a test walks the command tree
- **THEN** every command, option and positional has a catalogue entry,
  and every entry names one that exists

#### Scenario: A short help line stays short and plain
- **WHEN** any `-h` line is longer than 60 characters or carries markup
- **THEN** the help test fails naming the entry

#### Scenario: A library error speaks in the catalogue's words
- **WHEN** any library error is reported
- **THEN** its sentence is the catalogue's, and no error number or
  firmware status appears in it
