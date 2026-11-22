# Spec Delta

## ADDED Requirements

### Requirement: The harness forces a backend without editing suites
The board harness SHALL accept a backend selector that forces a family or
a whole run onto one backend for campaign purposes, with suites naming
only actions and never transports — a suite file is byte-identical across
backends.

#### Scenario: One suite, two backends
- **WHEN** the same frozen suite runs once forced to restool and once
  forced to the portal
- **THEN** no suite file changes between the runs

### Requirement: The offline byte-differential is the primary encode gate
The harness SHALL provide an offline differential that renders a frozen
suite's verbs through the portal encoder and compares each rendered frame,
matched by command mnemonic and operands, against the banked capture
corpus payload — per command, never per stream (restool's open/version/
close chatter is not reproduced). This gate SHALL run with no board.

#### Scenario: Per-command match ignores stream shape
- **WHEN** the banked corpus holds restool's bracketing commands around a
  verb the portal issues once on a held token
- **THEN** the gate compares only the matched verb's payload and the
  bracketing chatter causes no failure

#### Scenario: A layout drift is caught offline
- **WHEN** an encoder renders any field at a different offset, width, or
  version than the banked capture shows
- **THEN** the offline differential fails naming the family, verb, and
  first diverging byte

#### Scenario: Every frame is accounted or the gate fails
- **WHEN** the differential finishes a run over the banked corpus and the
  portal-renderable verb set
- **THEN** every corpus frame and every renderable verb lands in exactly
  one named bucket, the bucket sums equal the pinned totals, and any
  unexplained residue fails the gate even when all matched frames diff
  clean

#### Scenario: An uncovered verb is reported, never passed
- **WHEN** a portal-renderable verb has no corpus instance to diff
  against
- **THEN** the gate reports it as a named uncovered row from the pinned
  allowlist — a new uncovered verb fails until named there, and a stale
  allowlist entry for a verb that has gained coverage also fails

### Requirement: The live differential compares settled observed state
The campaign's board leg SHALL run the same plan through each backend
sequentially (run, observe, tear down, run, observe) and diff the two
observed censuses and typed refusals only after the standing settle
discipline — never raw after actuation, because kernel probe and bind are
asynchronous.

#### Scenario: Identical settled state passes the family
- **WHEN** a family's confirmation plan runs through both backends with
  settle applied before each observation
- **THEN** the observed censuses and refusal surfaces are equal and the
  family's gate evidence is recorded

#### Scenario: A timing-only divergence is not a verdict
- **WHEN** the diff differs before settle but agrees after the settle
  discipline
- **THEN** the gate records agreement, and the pre-settle delta is kept as
  a finding about the settle window, not a backend divergence

### Requirement: The observe path is confirmed live per family
A family's board confirmation SHALL include an observe differential
(design D19): the family's observation runs once via restool and once
via the portal, both under the capture tap, and the two typed
observations are compared.

#### Scenario: Both backends observe the same family state
- **WHEN** the observe differential runs a family's observation through
  both backends under the tap
- **THEN** the two typed observations are equal and the result joins the
  family's gate evidence

#### Scenario: The portal's live frames answer to the banked corpus
- **WHEN** the portal leg's tapped frames decode offline
- **THEN** each re-renders byte-identical under the byte-differential,
  and a divergence fails the family's gate

### Requirement: The capture tap referees both backends
During campaign sittings, the existing ioctl capture tap SHALL record the
kernel-boundary payloads of both backends, giving the differential a
record neither backend owns; no new capture machinery is introduced.

#### Scenario: The journal is cross-checked at the boundary
- **WHEN** a portal-carried step completes during a tapped sitting
- **THEN** the tap's recorded payload equals the journal's sent frame for
  that step

### Requirement: The campaign migrates one family at a time
The migration campaign SHALL gate exactly one family per step, in ledger
order (leaf families before dprc): the baseline leg runs the ledger
default and the candidate leg routes exactly one named family to an
explicitly named backend (design D8), so any divergence attributes to the
newest family's encoders.

#### Scenario: Divergence attributes to the family under gate
- **WHEN** a divergence appears during a campaign step
- **THEN** the candidate's projection differs from the ledger's on exactly
  the routed family and the finding names it

#### Scenario: A route to the ledger's own backend is a fixpoint
- **WHEN** the candidate routes a family to the backend the ledger already
  gives it
- **THEN** the candidate's projection equals the ledger's, and the family
  is never silently routed back to the other backend

### Requirement: The portal's named board unknowns carry rows
The suite catalog SHALL carry: the re-armed mid-run overcommit witness on
the portal transport (the ADR-0024 named trigger now reachable), and a
sustained root-portal contention row (long converge under kernel-side
portal traffic) recorded as a named unknown until witnessed.

#### Scenario: The overcommit witness is reachable again
- **WHEN** the portal backend carries a converge in the overcommit
  simulation shape on the board
- **THEN** the V-ROLLBACK mid-run overcommit witness row is runnable and
  its verdict recorded, retiring the ADR-0024 deferral

#### Scenario: Contention stays an honest unknown until sat
- **WHEN** the catalog is rendered before the contention row has a sitting
- **THEN** the row reports unknown with its trigger stated, not a pass
