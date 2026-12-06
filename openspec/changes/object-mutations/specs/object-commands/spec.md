## ADDED Requirements

### Requirement: An object can be created and destroyed
`dpaa2ctl object <family> create` SHALL create one object of the family
in the container `--container` names, the root by default, with the label
`--label` gives and one named option per attribute of the family's
configuration. `dpaa2ctl object <family> destroy <identity>` SHALL destroy
the named object. Both verbs SHALL exist only for a family the library can
create and destroy.

#### Scenario: A create needs only what has no default
- **WHEN** the operator runs `object dpni create` giving only the options
  the library defines no default for
- **THEN** the object is created with the library's defaults for the rest

#### Scenario: A missing required option is a usage error
- **WHEN** the operator omits an option the library defines no default for
- **THEN** the tool reports a usage error naming the option, exits 2, and
  sends nothing to the board

#### Scenario: A family that cannot be created has no create
- **WHEN** the operator runs `dpaa2ctl object dpmac --help`
- **THEN** the verb list names neither `create` nor `destroy`

### Requirement: Endpoints can be connected and disconnected
`dpaa2ctl object <family> connect <endpoint> <endpoint>` SHALL connect two
endpoints, the verb living under the family of the first. `dpaa2ctl object
<family> disconnect <endpoint>` SHALL break the connection the endpoint
holds. An endpoint SHALL be an object identity, or `family.N.I` for an
interface of a multi-port object. A pairing the library refuses SHALL be
refused with its error code before any command is sent.

#### Scenario: A switch interface is connected to a port
- **WHEN** the operator runs `object dpsw connect dpsw.0.2 dpni.5`
- **THEN** the report of `dpsw.0` shows interface 2 connected to `dpni.5`

#### Scenario: The pairing the firmware cannot undo is refused
- **WHEN** the operator asks to connect a dpni to a demux uplink
- **THEN** the tool refuses with the pairing's error code, exits 3, and
  sends no command to the board

### Requirement: An object can be moved between containers
`dpaa2ctl object dprc assign <object> --to <dprc>` SHALL move an object of
any family into the named child container, and `dpaa2ctl object dprc
unassign <object> --from <dprc>` SHALL return it to the parent. The
direction SHALL always be named; neither verb SHALL take a second
positional identity.

#### Scenario: The destination is named
- **WHEN** the operator runs `object dprc assign dpni.3 --to dprc.2`
- **THEN** the report of `dpni.3` shows it held by `dprc.2`

#### Scenario: A missing direction is a usage error
- **WHEN** the operator runs `object dprc assign dpni.3 dprc.2`
- **THEN** the tool reports a usage error and exits 2

### Requirement: Attributes are changed with config
`dpaa2ctl object <family> config <identity>` SHALL change the attributes
its named options give, several in one call. The options a family accepts
SHALL be exactly the attributes the library can set for that family, each
named as the attribute is named in the family's report. A call with no
attribute option SHALL be a usage error.

#### Scenario: Two attributes change in one call
- **WHEN** the operator runs `object dpni config dpni.3` with both a
  `--mac` and a `--label` option
- **THEN** the report of `dpni.3` shows both values as read from the board

#### Scenario: An attribute the family cannot set is refused by the parser
- **WHEN** the operator gives `config` an option the family does not have
- **THEN** the tool reports a usage error and exits 2

### Requirement: An object can be bound to and unbound from a driver
`dpaa2ctl object dpni bind <identity>` and `unbind <identity>` SHALL hand
a network interface to the kernel driver and take it back. `dpaa2ctl
object dprc bind <identity> --driver kernel|vfio` and `unbind <identity>`
SHALL do the same for a container; `--driver` SHALL have no default.

#### Scenario: A container is handed to VFIO
- **WHEN** the operator runs `object dprc bind dprc.2 --driver vfio`
- **THEN** the report of `dprc.2` shows the driver it is bound to as read
  from the kernel

### Requirement: A mutating verb answers with what the board holds
The tool SHALL read the object back from the board after a mutating
verb's library call returns, with success or with a refusal, and SHALL
answer with that report in the shape of `show`; `destroy` SHALL answer by
reporting whether the identity is still listed. A family the library has
no read for SHALL keep every mutating verb the library carries for it and
SHALL answer each with the identity and whether the family list holds it.
The answer SHALL never be an echo of the request. When a refusal is followed by a read-back that
shows a change, the error report SHALL carry the object as it stands.

#### Scenario: A create shows the values the operator did not type
- **WHEN** a create succeeds
- **THEN** the report carries the assigned identity and every attribute
  value as read from the board, defaults included

#### Scenario: A family without a read still creates
- **WHEN** the operator creates an object of a family that has no `show`
- **THEN** the report carries the assigned identity and states that the
  family list holds it, with no attribute

#### Scenario: A refusal that changed the board says so
- **WHEN** the firmware refuses a connect and the read-back shows the
  endpoint connected
- **THEN** the error report carries the object with the connection it now
  holds, and the exit code is 4

### Requirement: Mutating verbs ask nothing and undo nothing
A mutating object verb SHALL consult no intent file, SHALL take no consent
option and SHALL never prompt. A verb made of several library calls SHALL
stop at the first failure and report what stands, and SHALL NOT undo the
part already done. The exit code SHALL be 0 when the act is done and read
back, 3 when it was refused and the board is unchanged, and 4 when it
failed and the board changed or could not be read. The help of `object`
SHALL state that these commands act on the board directly and that a later
`intent apply` may undo them or meet state it cannot converge from.

#### Scenario: A destroy runs without confirmation
- **WHEN** the operator runs `object dpni destroy dpni.3` with standard
  input closed
- **THEN** the object is destroyed and the exit code is 0

#### Scenario: A part-done bind is reported, not undone
- **WHEN** binding a container to VFIO sets the override and the bind
  then fails
- **THEN** the report shows the override as set and the container as
  unbound, and the exit code is 4

#### Scenario: The warning is in the help
- **WHEN** the operator runs `dpaa2ctl object --help`
- **THEN** the text states that the commands act directly on the board
  outside the declared intent
