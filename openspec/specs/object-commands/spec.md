# object-commands Specification

## Purpose
Define `object <family> list` and `show` for every family the board reports,
identity forms, and the read-only guarantee.
## Requirements
### Requirement: Every family the board reports can be listed
`dpaa2ctl object <family> list` SHALL exist for each of the sixteen
families in the library's vocabulary, under the firmware's own family
name, with no grouping noun and no friendly name. It SHALL list the
objects of that family in the container `--container` names, the root by
default, one row per object with its identity and label.

#### Scenario: A family lists by its firmware name
- **WHEN** the operator runs `dpaa2ctl object dpsw list`
- **THEN** each switch in the root container is one row beginning with
  its `dpsw.N` identity

#### Scenario: An empty family lists nothing and succeeds
- **WHEN** the operator lists a family with no object in the container
- **THEN** the table holds the header row only, the JSON `items` is
  empty, and the exit code is 0

### Requirement: An object with a read can be shown in depth
`dpaa2ctl object <family> show <identity>` SHALL exist for every family
the library has a read for, and SHALL render what the library observes of
that one object: attributes, relations to other objects, link state and
counters where the family has them. Interfaces of a multi-port object
SHALL appear as a sub-table and are not a command level of their own. A
family whose read the library cannot carry SHALL have no `show`.

#### Scenario: A port shows its full surface
- **WHEN** the operator runs `dpaa2ctl object dpmac show dpmac.7`
- **THEN** the report holds the arbitration state, the MAC relation, the
  link reading and every counter under its board name

#### Scenario: A switch shows its interfaces
- **WHEN** the operator runs `dpaa2ctl object dpsw show dpsw.0`
- **THEN** the report holds the attributes and one sub-table row per
  interface with its endpoint and link state

#### Scenario: An absent object is a coded failure
- **WHEN** the operator shows an identity the board does not hold
- **THEN** the tool reports the object-not-found error and exits 3

### Requirement: Object reads judge nothing and change nothing
`list` and `show` SHALL issue reads only. No value they render SHALL gate
convergence, and they SHALL consult no intent file, except that
`object dpmac show` SHALL read the configuration file, when it exists,
only to learn the MAC the intent declares for the port, and the pool
families' `show` (`dpbp`, `dpio`, `dpcon`, `dpmcp`) SHALL read the
configuration file, when it exists, only to learn the names the intent
declares. A read that fails SHALL fail the command with its coded error
and a non-zero exit. `unknown` SHALL appear only for a fact the library
does not read or itself answers as absent. A configuration file that
exists and cannot be read or is invalid SHALL fail the command; an absent
one SHALL not.

#### Scenario: A read needs no intent
- **WHEN** the operator runs an object read on a board with no intent
  file installed
- **THEN** the command completes from the board alone

#### Scenario: Reads leave no mark
- **WHEN** any object read runs with `--trace`
- **THEN** the Trace holds no mutating exchange

#### Scenario: A declared MAC reads overridden, and no file is needed
- **WHEN** the operator shows a dpmac whose dpni carries the MAC the
  configuration file declares for the port
- **THEN** the MAC relation reads `overridden`, and with no configuration
  file the same port is judged from the board alone

#### Scenario: Custody reads managed for a declared label, and unknown with no configuration file
- **WHEN** the operator shows a pool object whose label the configuration
  file declares
- **THEN** its custody reads `managed`, and with no configuration file the
  same object reads custody `unknown` and the command still succeeds

#### Scenario: A configuration file that exists and is invalid fails the read
- **WHEN** the operator shows a dpmac or a pool object while the
  configuration file exists but is invalid
- **THEN** the command fails with the loader's coded error and a non-zero
  exit, and reports no object

#### Scenario: A failed attribute read fails the command
- **WHEN** the operator shows a dpni whose link state read fails
- **THEN** the command fails with the read's coded error and a non-zero
  exit, and reports no unknown link
