# mc-commands Specification

## Purpose
Define the `mc` parent: the board-wide read commands, the per-invocation
backend choice, and the readiness wait.
## Requirements
### Requirement: The mc parent shows board-wide facts
`dpaa2ctl mc` SHALL offer four read-only commands, each showing one fact
that belongs to no single object: `version` (the firmware version on the
board and the version the tool is built for), `objects` (every object
listed by the container that holds it), `capacity` (per family: the
ceiling, the number that exist, the number free, and unknown where the
board gives no measurement) and
`backend` (per family: how its commands reach the firmware in this
invocation).

#### Scenario: The objects are listed by container
- **WHEN** the operator runs `dpaa2ctl mc objects` on a board with a child
  container
- **THEN** the child container's objects are listed in its block and the
  root's objects in the root's block

#### Scenario: An unmeasured ceiling is unknown
- **WHEN** the board gives no measurement for a family's ceiling
- **THEN** `mc capacity` renders that family's ceiling and free count as
  unknown, never as zero

### Requirement: The backend is chosen per invocation and visible
`--backend auto|restool` SHALL select how commands reach the firmware:
`auto` (the default) routes each family as the library's migration record
states, and `restool` forces every family through restool. `mc backend`
SHALL state the route each family takes under the chosen value.

#### Scenario: The forced route is reported
- **WHEN** the operator runs `dpaa2ctl mc backend --backend restool`
- **THEN** every family row reads restool

### Requirement: Readiness can be waited for
`dpaa2ctl mc wait-ready --timeout <seconds>` SHALL block until the
firmware answers a command, exiting 0, or until the timeout elapses,
exiting 1. It SHALL read no intent file.

#### Scenario: A silent firmware times out as a negative answer
- **WHEN** the firmware does not answer within the timeout
- **THEN** the exit code is 1 and no error report is written
