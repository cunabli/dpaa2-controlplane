# cli-command-tree Specification

## Purpose
Define the shape of the `dpaa2ctl` command tree: the four parents, the closed verb
vocabulary, the argument grammar, the option set, non-interactivity, and the
single family-by-verb table that defines the tree.
## Requirements
### Requirement: Every command lives under one of four parents
`dpaa2ctl` SHALL expose exactly four first-level commands — `intent`,
`object`, `mc` and `systemd` — and no other command at the first level
(ADR-0029). `intent` holds the commands that act through the declared
intent. `object` holds the commands that act on one Management Complex
object directly. `mc` holds board-wide facts. `systemd` holds the host
integration composed over `intent`. No alias SHALL exist for a removed
flat command.

#### Scenario: The first level lists the four parents
- **WHEN** the operator runs `dpaa2ctl --help`
- **THEN** the command list names `intent`, `object`, `mc` and `systemd`
  and nothing else

#### Scenario: A removed flat command is a usage error
- **WHEN** the operator runs `dpaa2ctl ensure`
- **THEN** the tool reports a usage error, exits 2, and reads nothing from
  the board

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

### Requirement: Positional arguments are identities and everything else is named
A positional argument SHALL be an object identity only, with the acted-on
object first. An identity SHALL be written `family.N`, or `family.N.I` for
an interface of a multi-port object; a bare number or a label SHALL be
refused. Every other input SHALL be a named long option in kebab-case that
accepts both `--name value` and `--name=value`. The only short options
SHALL be `-v` and `-q`.

#### Scenario: A bare number is refused
- **WHEN** the operator runs `dpaa2ctl object dpni show 3`
- **THEN** the tool reports a usage error naming the `family.N` form and
  exits 2

#### Scenario: An identity of another family is refused
- **WHEN** the operator runs `dpaa2ctl object dpni show dpmac.3`
- **THEN** the tool reports a usage error and exits 2

### Requirement: The option set is fixed and each option has one meaning
The global options SHALL be `--config`, `--format`, `--color`,
`-v`/`--verbose`, `-q`/`--quiet`, `--trace`, `--backend`, `--root` and
`--explain`, accepted before or after the subcommand; no subcommand SHALL
remove or replace a global option. `--config <CONFIG>` SHALL name the one
configuration file, defaulting to `/etc/dpaa2/topology.toml`; the `intent`
commands and `systemd service` read the intent from it.
`--container <dprc>` SHALL exist on `object` verbs only and name the
container an object is listed from, defaulting to the root. `--root <dprc>` SHALL name the root container the tool operates
through, defaulting to `dprc.1`. An option name SHALL have one meaning and
take one kind of value, with one value name, arity, set of values and
default, on every command that carries it; a name MAY be local to some
commands, but a file and an object SHALL never share one. No command SHALL
define an option carrying a global option's name.

#### Scenario: The configuration file option is accepted on every command
- **WHEN** the operator runs `dpaa2ctl intent check --config /tmp/x.toml`
  or `dpaa2ctl --config /tmp/x.toml intent check`
- **THEN** both read the intent from `/tmp/x.toml`
- **AND** `dpaa2ctl mc version --config /tmp/x.toml` is accepted

#### Scenario: An option name reused for another kind of value is refused
- **WHEN** a command defines `--to <FILE>` while another defines
  `--to <OBJECT>`
- **THEN** the command-tree test fails, naming both commands

#### Scenario: A global option is accepted after the subcommand
- **WHEN** the operator runs `dpaa2ctl mc version --format json`
- **THEN** the result is the same as `dpaa2ctl --format json mc version`

### Requirement: A default comes from the library and is shown in help
An option SHALL be omissible only when the library defines its default;
the CLI SHALL define no default value of its own for a board attribute.
Help SHALL print each default beside its option, taken from the same
library value. No environment variable or per-user file SHALL supply a
default for a command's input.

#### Scenario: Help shows the library default
- **WHEN** the operator reads the help of an option that has a library
  default
- **THEN** the help line ends with that default value

### Requirement: The tool is never interactive
No command SHALL prompt or read an answer from a terminal. Where a
question would be put to a user, the command SHALL fail, or SHALL accept
an option that states the answer in advance. The `intent` and `systemd`
commands SHALL be safe by default, with consent expressed as options that
override the default. The `object` commands SHALL assume a privileged
operator and SHALL ask for no confirmation.

#### Scenario: A command never waits on input
- **WHEN** any command runs with standard input closed
- **THEN** it completes with the same result as with a terminal attached

### Requirement: The binary is a frontend crate over the engine library
The `dpaa2ctl` binary SHALL be built from the `dpaa2-cli` crate, which
depends on the engine library and never the reverse (ADR-0018). The engine
library SHALL carry no argument parser. The binary's entry point SHALL
delegate to one run function that takes the arguments, a board provider
and the two output streams and returns the exit code; the same function
SHALL be the one the tests call. No option, environment variable or build
feature of the shipped binary SHALL select a fake board.

#### Scenario: A board-free command opens no board
- **WHEN** the operator runs `dpaa2ctl intent check` on a machine without
  the Management Complex
- **THEN** the command completes without attempting to open a backend

#### Scenario: Tests run the product's own path
- **WHEN** a test runs a command on the fake board
- **THEN** it does so by calling the run function with a fake provider,
  and the argument parsing, dispatch and rendering are the shipped code

### Requirement: The frontend crate is modular by outcome
The module tree of the frontend crate SHALL mirror the command tree: each
command SHALL live in the module at its command path, holding that
command's argument type, report type and run function and nothing of
another command. A parent module SHALL declare its commands and hold no
behavior. A command module SHALL NOT depend on another command's module,
except that `systemd service` depends on `intent`. Each object family
SHALL live in one module of its own. Behavior shared by commands SHALL be
written once: the subcommand set and its dispatch, the family-by-verb
table, a report's field names in their JSON and table forms, and the
mapping from library errors to codes SHALL each be generated from one
declarative table, and no dispatch over commands or families SHALL be
written by hand.

#### Scenario: A command is found where its name says
- **WHEN** the layout test walks the command tree
- **THEN** every command has a module at the path its command path names,
  and the test fails naming a command that has none

#### Scenario: Commands do not reach into each other
- **WHEN** a command module imports another command's module outside the
  one allowed edge
- **THEN** the dependency test fails naming both modules

#### Scenario: A new command is one row and one module
- **WHEN** a command is added under a parent
- **THEN** the change consists of its module and one row in that parent's
  command table, and the parser and the dispatch follow from the row

#### Scenario: An attribute name is written once
- **WHEN** a report field is declared
- **THEN** its JSON key and its table label derive from that one
  declaration

#### Scenario: The single-file frontend is gone
- **WHEN** the flat commands are removed at cutover
- **THEN** no module holds the rendering or the dispatch of more than one
  command

### Requirement: The binary reads its environment at one point and ships no test switch
The binary SHALL read environment variables only in its entry point,
which passes their values inward. A switch that exists only for a board
test SHALL be compiled only under a non-default build feature; the
default build SHALL neither read its variable nor carry its code. Such a
switch SHALL refuse a malformed value through the catalogue and SHALL
print through the tool's own diagnostics.

#### Scenario: The default build has no test hold
- **WHEN** the binary is built without the board-witness feature and the
  hold variable is set
- **THEN** the variable is ignored and no hold happens

#### Scenario: The witness build refuses a malformed hold
- **WHEN** the board-witness build runs with a hold value that is not a
  whole number of seconds in range
- **THEN** the command is refused before it sends anything to the board
