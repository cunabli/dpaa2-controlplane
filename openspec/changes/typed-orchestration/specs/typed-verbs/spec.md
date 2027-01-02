## ADDED Requirements

### Requirement: An act changes the board at most once
A backend method of the contract SHALL issue at most one command that
changes the board. It MAY issue any reads it needs to find where that
change goes and to confirm that it landed. The restool backend's bus
rescan after a change is the one exception and SHALL be named in the
detector's allowlist with its reason. A detector in the quality floor
SHALL fail on any other backend method that changes the board twice.

#### Scenario: A backend holds no create sequence
- **WHEN** the detector scans the backend crate
- **THEN** it finds no method that issues a create and then a label or a
  plug, and the composite create helpers do not exist

#### Scenario: A destroy with a confirming read is one act
- **WHEN** a backend destroys a dpsw and reads again to confirm it is
  gone
- **THEN** the detector counts one board change and passes

#### Scenario: A second change in one method is refused
- **WHEN** a backend method issues two board-changing commands and is
  not the allowlisted rescan
- **THEN** the quality floor fails and names the method

### Requirement: A family action's order is stated once, as a typed verb
Every sequence of two or more board changes the library issues SHALL be
one row of the verb table in the core crate: for one family and one
action, the typed order of its acts. A verb SHALL perform no IO, read
nothing and judge nothing; it SHALL yield its acts one at a time in the
only order its type allows, enforced by stage types whose only
transition leads to the next act. A conditional act SHALL be an operand
the caller passes. The reconciler and the object mutations SHALL issue
the same row for the same family action.

#### Scenario: A wrong order does not compile
- **WHEN** code asks a create verb for its plug act before its label act
  has landed
- **THEN** the code fails to compile, held by a `compile_fail` witness

#### Scenario: The intent path and the plumbing path create alike
- **WHEN** `intent apply` grows a pool by one dpbp and the operator runs
  `object dpbp create` with the same label and the plug asked
- **THEN** both issue the same acts in the same order and leave the same
  object

#### Scenario: A new family is one row
- **WHEN** a family action of two or more acts is added
- **THEN** it is added as one row of the verb table and no backend gains
  a method for it

### Requirement: A verb forbids only what the board or the next read cannot bear
A verb's type SHALL refuse only an order the Management Complex or the
kernel refuses, by a recorded board fact, and an order that would leave
a state the next read could not recognise. Any other restriction SHALL
live in the mutation or the pass that wants it.

#### Scenario: The plumbing composes verbs freely
- **WHEN** the operator creates an object without plugging it, labels it
  with `config`, and plugs it with `assign`
- **THEN** each command is accepted, in any order the Management Complex
  accepts

#### Scenario: A plug before the label is not a verb
- **WHEN** a create would plug its object before labelling it
- **THEN** no row of the verb table expresses it

### Requirement: The run is the only caller of a verb
One run value SHALL be built where the frontend assembles the backends,
from the backends and the root container, with private fields and one
constructor. Only the run SHALL ask a backend for a verb and write the
journal. The backend SHALL carry the verb's row on its own route, so a
route keeps its session and its trailing rescan. No layer SHALL ask a backend for the root, and no
function SHALL take a bare root container beside a run. A detector in
the quality floor SHALL fail on a create, label, plug or connect issued
by a pass or a mutation that is not a verb asked for through the run.

#### Scenario: A board whose root is not dprc.1
- **WHEN** a run is opened on a fake board whose root is dprc.5 and a
  full apply and each mutation class run on it
- **THEN** every act names dprc.5 where it means the root, and no code
  path reads the root from a backend

#### Scenario: A pass cannot act outside the run
- **WHEN** a pass calls a backend's board-changing method directly
- **THEN** the quality floor fails and names the call

### Requirement: A failed verb names its act and the object it left
The error of a verb SHALL name the verb, the act that failed and, when
an earlier act of the same verb landed, the object as the board numbers
it, in the words the `object` commands use.
Operator-visible output, error codes and exit codes SHALL NOT change.

#### Scenario: The label fails after the create landed
- **WHEN** an apply creates a dpbp and its set-label act is refused
- **THEN** the failure names the create verb, the label act and the
  numbered dpbp that now exists

### Requirement: Every state a stopped create leaves is resumed by the next pass
The reconciler's creates SHALL label their object before they plug it.
An object that carries a declared label and is unplugged SHALL be read
as the tool's own and half-made: `intent plan` and `intent status` SHALL
show it, a converged verdict SHALL NOT hold while a needed object is
unplugged, and the next apply SHALL plug it. Nothing SHALL be written
anywhere but the Management Complex and the kernel. No actor SHALL
repair or destroy an object another actor owns.

#### Scenario: An apply is killed between label and plug
- **WHEN** an apply stops after labelling a pool object and before
  plugging it, and `intent status` then runs
- **THEN** the status shows the object as the tool's own and not
  converged

#### Scenario: The next apply plugs it
- **WHEN** the next apply runs on that board
- **THEN** it plugs the labelled object, creates no replacement, and a
  further apply issues no act

#### Scenario: An aged board
- **WHEN** the census is taken on a board whose free count is not its
  ceiling minus its population
- **THEN** the half-made object is still counted as the tool's own and
  the repair is still planned
