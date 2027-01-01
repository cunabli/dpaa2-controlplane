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

### Requirement: An object can be created and destroyed
`dpaa2ctl object <family> create` SHALL create one object of the family
in the container `--container` names, the root by default, with the label
`--label` gives and one named option per attribute of the family's
configuration. `dpaa2ctl object <family> destroy <identity>` SHALL destroy
the named object. Both verbs SHALL exist only for a family the library can
create and destroy on the board. A create SHALL leave the object plugged
when its family has no endpoint, unless `--plug false` is given, and
unplugged when its family has an endpoint or interfaces. The plug SHALL be
an act of its own, issued after the create and the label and checked on
the board. A create of a family the board holds one object of SHALL be
refused before any act while that object exists. A create that plugs
SHALL be refused before any act when the kernel's driver for the family
takes no object created after boot, the kernel serves the container, and
that driver already holds an object of the family. `object dpdbg show` SHALL
report a debug object's container, label and plugged state as its
container lists them.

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

#### Scenario: A family the board cannot create is list only
- **WHEN** the operator runs `dpaa2ctl object dpaiop --help`
- **THEN** the verb list names `list` only, and the text states that the
  board cannot create an object of the family

#### Scenario: A family with no endpoint is created plugged
- **WHEN** the operator runs `object dprtc create --label clock0`
- **THEN** the report shows the object labelled `clock0` and plugged

#### Scenario: The plug of a create can be skipped
- **WHEN** the operator runs `object dpdcei create --engine compression
  --priority 1 --label zip0 --plug false`
- **THEN** the report shows the object labelled `zip0` and not plugged

#### Scenario: A second clock is refused before anything is sent
- **WHEN** the operator runs `object dprtc create --label clock1` while
  `dprtc.0` exists
- **THEN** the tool refuses with an error that names `dprtc.0`, exits 3,
  and sends nothing to the board

#### Scenario: A crypto interface the kernel would refuse is not plugged
- **WHEN** the operator runs `object dpseci create --num-queues 1 --label
  sec1` in the root while the kernel's driver holds `dpseci.0`
- **THEN** the tool refuses with an error that names `dpseci.0`, exits 3,
  and sends nothing to the board

#### Scenario: The same create unplugged, or in a child, is carried out
- **WHEN** the operator repeats that create with `--plug false`, or with
  `--container` naming a child container the kernel does not serve
- **THEN** the object is created and the report shows it

#### Scenario: A family with an endpoint is created unplugged
- **WHEN** the operator runs `object dpci create --num-priorities 2
  --label ipc0`
- **THEN** the report shows the object labelled `ipc0` and not plugged,
  and the command has no `--plug` option

### Requirement: Endpoints can be connected and disconnected
`dpaa2ctl object <family> connect <endpoint> <endpoint>` SHALL connect two
endpoints, the verb living under the family of the first. `dpaa2ctl object
<family> disconnect <endpoint>` SHALL break the connection the endpoint
holds. An endpoint SHALL be an object identity, or `family.N.I` for an
interface of a multi-port object. An interface endpoint SHALL be the first
endpoint: `object dpni connect` SHALL take a `dpmac` or another `dpni` as
its second endpoint and SHALL refuse any other as a usage error. `object
dpni connect` SHALL first plug each network interface of the edge that is
not plugged, in the container that holds it, unless `--plug false` is
given; `--plug false` SHALL NOT unplug. `object dpsw connect` SHALL take
a switch interface and a `dpni` or a `dpmac`, SHALL plug an unplugged
network interface the same way, and SHALL NOT plug the switch. An
interface the switch does not have SHALL be refused before any command is
sent. `object dpdmux connect` SHALL take a demux interface and a `dpmac`
for interface 0, the uplink, or a `dpni` for any other interface, SHALL
plug an unplugged network interface the same way, and SHALL NOT plug the
demux. The other kind of second endpoint SHALL be refused as a usage
error, because the firmware accepts that pairing and cannot undo it. An
interface the demux does not have SHALL be refused before any command is
sent. `object dpdmux disconnect` SHALL refuse, before any command is
sent, to break the connection of a demux interface to a `dpni`, which the
firmware cannot break. `object dpci connect` SHALL take two communication
interfaces, SHALL plug each one that is not plugged the same way, and
SHALL refuse the same interface named twice as a usage error. A connect
of two communication interfaces whose priority counts differ SHALL be
refused before any command is sent, because the firmware accepts it and
the count the connection then carries cannot be read.

#### Scenario: A network interface is connected to a port
- **WHEN** the operator runs `object dpni connect dpni.3 dpmac.7`
- **THEN** the report of `dpni.3` shows it plugged and connected to
  `dpmac.7`

#### Scenario: A connect that leaves the plugged state alone
- **WHEN** the operator runs `object dpni connect dpni.3 dpmac.7 --plug
  false` and `dpni.3` is not plugged
- **THEN** the report of `dpni.3` shows it connected to `dpmac.7` and not
  plugged

#### Scenario: An interface endpoint written second is a usage error
- **WHEN** the operator runs `object dpni connect dpni.5 dpsw.0.2`
- **THEN** the tool reports a usage error that names the form starting
  with the switch interface, exits 2, and sends nothing to the board

#### Scenario: A switch interface is connected to a port
- **WHEN** the operator runs `object dpsw connect dpsw.0.2 dpni.5`
- **THEN** the report of `dpsw.0` shows interface 2 connected to `dpni.5`

#### Scenario: An interface the switch does not have is refused
- **WHEN** the operator runs `object dpsw connect dpsw.0.4 dpni.5` and
  `dpsw.0` has four interfaces
- **THEN** the tool refuses with the interface's error code, exits 3, and
  sends no command to the board

#### Scenario: The pairing the firmware cannot undo is refused
- **WHEN** the operator runs `object dpdmux connect dpdmux.0.0 dpni.5`
- **THEN** the tool reports a usage error that states which interface
  takes which kind of object, exits 2, and sends nothing to the board

#### Scenario: An interface the demux does not have is refused
- **WHEN** the operator runs `object dpdmux connect dpdmux.0.3 dpni.5`
  and `dpdmux.0` has two downlinks
- **THEN** the tool refuses with the interface's error code, exits 3, and
  sends no command to the board

#### Scenario: A downlink cannot be disconnected
- **WHEN** the operator runs `object dpdmux disconnect dpdmux.0.1` and
  that interface is connected to a `dpni`
- **THEN** the tool refuses with the connection's error code, exits 3,
  and sends no command to the board

#### Scenario: Two communication interfaces are connected
- **WHEN** the operator runs `object dpci connect dpci.0 dpci.1` and
  neither is plugged
- **THEN** the report of `dpci.0` shows it plugged and connected to
  `dpci.1`

#### Scenario: Ends with different priority counts are refused
- **WHEN** the operator runs `object dpci connect dpci.0 dpci.1` and
  `dpci.0` has one priority level and `dpci.1` has two
- **THEN** the tool refuses with an error that names both interfaces and
  their counts, exits 3, and sends no command to the board

#### Scenario: A communication interface cannot face itself
- **WHEN** the operator runs `object dpci connect dpci.0 dpci.0`
- **THEN** the tool exits 2 with a usage error and sends no command to
  the board

### Requirement: An object can be moved between containers
`dpaa2ctl object dprc assign <object>` SHALL move an object of any family
into the child container `--to` names, SHALL set its plugged state to the
value `--plugged` gives, or both, as one act of the library; at least one
of the two options SHALL be given. `dpaa2ctl object dprc unassign <object>
--from <dprc>` SHALL return the object to the parent. A container SHALL
always be named by its option; neither verb SHALL take a second positional
identity. An assign that plugs SHALL be refused before any act under the
rule that refuses a create that plugs: the kernel's driver for the family
takes no object created after boot, the kernel serves the container the
object ends in, and that driver already holds another object of the
family.

#### Scenario: The destination is named
- **WHEN** the operator runs `object dprc assign dpni.3 --to dprc.2`
- **THEN** the report of `dpni.3` shows it held by `dprc.2`

#### Scenario: A missing direction is a usage error
- **WHEN** the operator runs `object dprc assign dpni.3 dprc.2`
- **THEN** the tool reports a usage error and exits 2

#### Scenario: An object is plugged where it stands
- **WHEN** the operator runs `object dprc assign dpni.3 --plugged true`
- **THEN** the report of `dpni.3` shows it plugged, in the container that
  held it

#### Scenario: A plug the kernel would refuse is not issued
- **WHEN** the operator runs `object dprc assign dpseci.1 --plugged true`
  for a `dpseci.1` held unplugged by the root while the kernel's driver
  holds `dpseci.0`
- **THEN** the tool refuses with an error that names `dpseci.0`, exits 3,
  and sends nothing to the board

#### Scenario: An assign that names nothing to do is a usage error
- **WHEN** the operator runs `object dprc assign dpni.3` with neither
  `--to` nor `--plugged`
- **THEN** the tool reports a usage error, exits 2, and sends nothing to
  the board

### Requirement: Attributes are changed with config
`dpaa2ctl object <family> config <identity>` SHALL change the attributes
its named options give, several in one call. The options a family accepts
SHALL be exactly the attributes the library can set for that family, each
named as the attribute is named in the family's report. Every family
SHALL accept `--label`. A call with no attribute option SHALL be a usage
error.

#### Scenario: Two attributes change in one call
- **WHEN** the operator runs `object dpni config dpni.3` with both a
  `--mac` and a `--label` option
- **THEN** the report of `dpni.3` shows both values as read from the board

#### Scenario: A label is set on a family that has no other attribute to set
- **WHEN** the operator runs `object dpbp config dpbp.4 --label spare`
- **THEN** the report of `dpbp.4` shows the label `spare` as read from the
  board

#### Scenario: An attribute the family cannot set is refused by the parser
- **WHEN** the operator gives `config` an option the family does not have
- **THEN** the tool reports a usage error and exits 2

### Requirement: An object can be bound to and unbound from a driver
`dpaa2ctl object dpni bind <identity>` and `unbind <identity>` SHALL hand
a network interface to the kernel driver and take it back. `dpaa2ctl
object dprc bind <identity> --driver kernel|vfio` and `unbind <identity>`
SHALL do the same for a container; `--driver` SHALL have no default.
`dpaa2ctl object dpsw unbind <identity>`, `dpaa2ctl object dpdmux unbind
<identity>` and `dpaa2ctl object dprtc unbind <identity>` SHALL release
whatever driver holds the switch, the demux or the clock.

#### Scenario: A switch is taken from its driver
- **WHEN** the operator runs `object dpsw unbind dpsw.0`
- **THEN** the report of `dpsw.0` shows no driver, as read from the kernel

#### Scenario: A container is handed to VFIO
- **WHEN** the operator runs `object dprc bind dprc.2 --driver vfio`
- **THEN** the report of `dprc.2` shows the driver it is bound to as read
  from the kernel

### Requirement: A mutating verb answers with what the board holds
The tool SHALL read the object from the board before a mutating verb's
library call and again after it returns, with success or with a refusal,
and SHALL answer with the second report in the shape of `show`; `create`
and `destroy` SHALL read the family list, and `destroy` SHALL answer by
reporting whether the identity is still listed. A family the library has
no read for SHALL keep every mutating verb the library carries for it and
SHALL answer each with the identity and whether the family list holds it.
The tool SHALL judge a refusal by comparing the two reads, the same way
for every verb and family. When the read before the call finds no such
object, the tool SHALL refuse and SHALL send no act.
After each act the backend accepts, the tool SHALL read back what the act
asked for and SHALL treat an act the board does not show as failed, with
its own error code; `create` and `destroy` are judged by the family list,
and an attribute no backend reads back is reported as unknown.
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

#### Scenario: An absent object is refused before any act
- **WHEN** the operator runs `object dpni config dpni.9 --label x` and no
  container holds `dpni.9`
- **THEN** the tool refuses with the not-found error code, exits 3, and
  sends no act to the board

#### Scenario: A refusal that left the board as it was says so
- **WHEN** the firmware refuses a connect and the read after it equals
  the read before it
- **THEN** the tool reports the refusal with the object as it stands, and
  the exit code is 3

#### Scenario: An accepted act the board does not show is a failure
- **WHEN** the board accepts `object dpni config dpni.3 --mac` and
  `dpni.3` still reads its old MAC
- **THEN** the tool reports that the MAC was not set, with the object as
  it stands, and the exit code is 3

#### Scenario: A later act waits for the earlier one to show
- **WHEN** binding a container to VFIO sets the override and the
  container does not read the override afterwards
- **THEN** the tool reports that the override was not set and sends no
  bind

#### Scenario: A refusal that changed the board says so
- **WHEN** the firmware refuses a connect and the read-back shows the
  endpoint connected
- **THEN** the error report carries the object with the connection it now
  holds, and the exit code is 4

### Requirement: Mutating verbs ask nothing and undo nothing
A mutating object verb SHALL consult no intent file and SHALL take no
consent option. A verb made of several library calls SHALL
stop at the first failure and report what stands, and SHALL NOT undo the
part already done. The exit code SHALL be 0 when the act is done and read
back, 3 when it was refused, or accepted and not shown by the board, and
the read after the call equals the read before it, and 4 when it failed and the two reads differ, the board
could not be read afterwards, or a destroy the library accepted still
shows the identity listed. The help of `object`
SHALL state that these commands act on the board directly and that a later
`intent apply` may undo them or meet state it cannot converge from.

#### Scenario: A destroy runs without confirmation
- **WHEN** the operator runs `object dpni destroy dpni.3` with standard
  input closed
- **THEN** the object is destroyed and the exit code is 0

#### Scenario: A destroy that leaves the object listed is a failure
- **WHEN** the library accepts a destroy and the read after it still
  lists the identity
- **THEN** the report states that the identity is still listed, and the
  exit code is 4

#### Scenario: A part-done bind is reported, not undone
- **WHEN** binding a container to VFIO sets the override and the bind
  then fails
- **THEN** the report shows the override as set and the container as
  unbound, and the exit code is 4

#### Scenario: The warning is in the help
- **WHEN** the operator runs `dpaa2ctl object --help`
- **THEN** the text states that the commands act directly on the board
  outside the declared intent

### Requirement: A verb is one act of the library
Each mutating object verb SHALL issue the act the library carries for it,
in the library's own shape, and SHALL NOT split, join or replace library
calls to fit the backend in use. An act the backend in use does not carry
SHALL be refused by that backend and reported with its error code. The
acts of both library seams, the management port and the wire-primitive
port, SHALL be reachable.

#### Scenario: A backend that cannot carry the act refuses it
- **WHEN** the operator runs `object dprc assign dpni.3 --to dprc.2
  --plugged true` on a backend that does not carry a move and a plug as
  one act
- **THEN** the tool reports that backend's refusal with its error code and
  issues no other act in its place

#### Scenario: A family carried only by the wire-primitive port is created
- **WHEN** the operator runs `object dpdbg create --label debug0`
- **THEN** the report carries the assigned identity, the label `debug0`
  and that the object is plugged
