# provisioning-cli Specification

## Purpose
Define the `dpaa2ctl` binary and the imperative shell that drives observe →
reconcile → act → wait → re-observe to convergence, exposing state and the
desired-vs-actual delta as a first-class surface.
## Requirements
### Requirement: The intent parent checks, plans, applies and reports status
`dpaa2ctl intent` SHALL provide four commands over the intent file
the global `--config` names. `check` SHALL parse and validate the file alone, reading
nothing from the board, and report the problem the file loader finds
with its public error code.
`plan` SHALL read the hardware inventory, compile the intent, reconcile,
and print the derived plan, the transitions it would execute and the
plan-only report, changing nothing; it SHALL be the exact plan `apply`
would execute. `apply` SHALL converge the board to the intent and SHALL
write no host file. `status` SHALL report, per declared item, whether the
board matches the intent. When compilation is refused, `plan` and `apply`
SHALL report every refusal with its public error code and the offending
construct, exit 3, and change nothing.

#### Scenario: Check needs no board
- **WHEN** the operator runs `intent check` on a machine without the
  Management Complex
- **THEN** a valid file exits 0, and an invalid file reports the
  loader's problem with its code and exits 3

#### Scenario: Plan applies nothing
- **WHEN** the operator runs `intent plan`
- **THEN** the derived plan, the planned transitions and the plan-only
  report are printed and no MC or kernel state changes

#### Scenario: Plan shows a refusal
- **WHEN** the intent is infeasible against the inventory
- **THEN** `intent plan` reports the refusal naming the family, the
  amount needed and the amount available, and exits 3

#### Scenario: Apply writes no host file
- **WHEN** `intent apply` converges a board whose ports need renaming
- **THEN** no `.link` file is written and no udev action is triggered

#### Scenario: Status answers by exit code
- **WHEN** the operator runs `intent status`
- **THEN** it prints each declared item's lifecycle state and its
  difference from the intent, exits 0 when the board matches and 1 when
  it does not

### Requirement: Intent commands report the kernel interface name without judging it
`intent apply` and `intent status` SHALL show each declared port's current
kernel interface name as an observation. Neither SHALL act on it, and
neither SHALL judge by it: a port whose board side matches the intent is
converged whatever the kernel names its interface. Where the kernel name
differs from the declared name, the report SHALL name the command that
renames it.

#### Scenario: A converged port under a default name is converged
- **WHEN** `intent status` runs on a board whose port matches the intent
  and whose kernel interface is still `eth1`
- **THEN** the port is reported converged with its kernel name shown, and
  the exit code is 0

### Requirement: The imperative shell converges asynchronously
The shell SHALL drive an observe → reconcile → act → wait → re-observe loop until
the system converges or a deadline is reached, accounting for the asynchronous
appearance of netdevs after connection/binding. A single invocation SHALL run to
completion.

#### Scenario: Waits for netdev after connect
- **WHEN** a connect transition is applied and the netdev has not yet appeared
- **THEN** the shell re-observes until the netdev appears or the deadline elapses,
  rather than reporting premature success

#### Scenario: Deadline reached without convergence
- **WHEN** the deadline elapses before convergence
- **THEN** the shell exits non-zero and reports which objects did not converge

### Requirement: Runs are idempotent and retry-safe
Re-running the CLI against an already-converged system SHALL make no changes and
SHALL succeed. A run interrupted after partial progress SHALL, on re-run, complete
correctly by re-observing actual state.

#### Scenario: Second run is a no-op
- **WHEN** reconcile is run twice against an unchanged system
- **THEN** the second run applies no transitions and exits zero

### Requirement: Structured, debuggable logging
The CLI SHALL emit structured logs describing observed state, planned transitions,
and applied actions, sufficient to diagnose divergence between desired and actual
state.

#### Scenario: Applied actions are logged
- **WHEN** reconcile applies transitions
- **THEN** each applied transition is logged with its target object and outcome

### Requirement: Dry-run reports the disruption headline and converge gates on `--allow`
`intent plan` SHALL print each planned transition with its disruption
class and the plan's headline — the maximum class over its transitions
(ADR-0015 decision 12). `intent apply` SHALL accept `--allow=<hitless|boundary
|disruptive>`, defaulting to `hitless`, and SHALL proceed only when the
plan's headline is within the allowed class; a plan whose headline
exceeds it SHALL be refused with a message naming the headline and the
`--allow` value needed, exit 3, and change nothing. Disruptive SHALL
never be implied: it is actuated only under an explicit
`--allow=disruptive`.

#### Scenario: Dry-run shows per-transition classes and the headline
- **WHEN** the operator plans a change that would create and connect
  ports
- **THEN** each transition line carries its class and the block names
  the headline `disruptive`

#### Scenario: Converge refuses a plan above the allowed class
- **WHEN** `intent apply` runs with the default allowance against a board
  that needs a disruptive plan to provision
- **THEN** it refuses, names the `disruptive` headline and the
  `--allow=disruptive` needed to proceed, changes nothing, and exits 3

### Requirement: The CLI exposes a read-only port-detail view

`dpaa2ctl object dpmac show` SHALL render a read-only per-port detail
view over the observed dpmac surface: arbitration state (Offered /
KernelOwned / RemoteOwned), the MAC relation judgment (Inherited /
Overridden / Pending / Mismatched), the link carrier reading (up / down /
NoObservable), and the vocabulary counters. The view SHALL be
display-only: no field in it gates convergence, plans actions, or
participates in drift (link readings lag PHY reality per V-LINK-2;
counters are traffic-dependent). `NoObservable` carrier SHALL render as
the driverless-port diagnosis, not as down.

#### Scenario: A converged port renders its full surface

- **WHEN** the operator shows the dpmac of a converged kernel-regime port
- **THEN** the view shows `KernelOwned`, the MAC relation `Inherited`,
  the carrier reading, and the 28 vocabulary counters, each sourced
  from read-backs, and a repeated `intent status` run plans zero actions
  regardless of any value shown

### Requirement: Counter rows render under their verbatim board names
The port-detail view SHALL label each counter value with the verbatim
restool row name carried in the readout. Positional pairing of board
values against the model's representative name slice is forbidden — it
showed the operator wrong labels on real values (review synthesis
MERGED-2: "IngressByteCount" against the rx-all-frames row).

#### Scenario: A non-uniform readout renders truthfully
- **WHEN** the scripted readout carries distinct values on the pause and byte rows
- **THEN** the rendered row for each name shows that row's value, asserted by test at the pause position

### Requirement: Port-detail inference is a pure family judgment
The port-detail view's derivations SHALL live as pure judgments in the
dpmac family module — the root-peer observation alphabet and the
handling of an absent MAC — consumed by the frontend, so no display
consumer re-derives them and no frontend or shell code manufactures an
observation (the `MacAddr::ZERO` coercion) on the surface whose law is
absence ≠ zero (review synthesis MERGED-5; display-only discipline of
dpmac-typestate D7 unchanged).

#### Scenario: The shell holds no judgment
- **WHEN** the port-detail path builds port details from root-scoped
  observation
- **THEN** the peer-observation draw and absent-MAC handling are calls
  into `families/dpmac.rs`, and no alphabet constructor or zero-MAC
  sentinel appears in the tools crate or the cli crate

### Requirement: Object dpseci show renders the crypto surface read-only

`dpaa2ctl object dpseci show` SHALL render the dpseci surface: queue
count, per-queue tx priorities, observed options (`Known` names plus
raw-hex escapes), API version, and binding state. When the read through
the container's device is unavailable the command SHALL fail with the
board-not-accessible error and a non-zero exit, and SHALL print no partial
report. The view is display-only: no field in it gates convergence.

#### Scenario: The detail row reads through both transports

- **WHEN** an operator runs `object dpseci show` with access to
  `/dev/dprc.N`
- **THEN** the report shows queues and priorities from the restool
  parse and options plus API version from the GET_ATTR read

#### Scenario: A refused read fails the command

- **WHEN** `object dpseci show` runs without access to the container's
  device
- **THEN** the tool reports the board-not-accessible error with the
  reason the read did not happen, prints no report, and exits 3

### Requirement: The detail row shows an attributed raw bit by value

The `object dpseci show` report SHALL render an attributed raw-escape bit
by its value beside the named options (never a bare `options=[unknown]`
when the bit's identity is known), closing the asymmetry between the
desired and observed option renders. An options read the board refuses
fails the command, as "Status detail shows the crypto surface read-only"
states.

#### Scenario: An escaped bit renders beside the named options

- **WHEN** the portal read decodes a named option plus a raw escape
- **THEN** the report shows the named option and the escaped bit's
  value, and a repeated `intent status` run still plans zero actions

### Requirement: The plan states derivations in plain words
`intent plan` SHALL state, for each derived object and each link connect
or disconnect transition, the declared construct it derives from and the
declared values that sized it, with its disruption class. It SHALL print
no rule identifier and no evidence anchor (ADR-0029). A value the plan
used without a board measurement SHALL be marked as unmeasured. The
rendered transition SHALL be the exact one `apply` would execute.

#### Scenario: A derived object names its source
- **WHEN** `intent plan` prints the I/O portals of a userspace-poll tenant
- **THEN** each entry names the tenant and the ports whose rates sized
  it, marks an unmeasured rate as unmeasured, and cites no record

#### Scenario: A link connect shows class and source
- **WHEN** the operator plans a change that connects a dpni to a dpni
- **THEN** the connect line carries its disruption class and the declared
  link it derives from, and matches what `apply` would execute

### Requirement: The Disruptive rebind cycle is consented, never silent
The `DeferredVisibility` discharge SHALL be classed `Disruptive` — the
unbind → bind → re-observe rebind cycle — and actuated only under an
explicit `--allow=disruptive` (ADR-0015 consent machinery, design
D5/D10). A declined consent SHALL report the typed standing residue and
change nothing; the rebind SHALL never fire silently.

#### Scenario: The rebind is refused without the disruptive allowance
- **WHEN** `intent apply` runs with the default allowance against a plan
  whose only discharge is the rebind cycle
- **THEN** it refuses, names the `disruptive` headline and the
  `--allow=disruptive` needed, reports the standing `DeferredVisibility`
  residue, changes nothing, and exits 3

#### Scenario: Consented rebind discharges the obligation
- **WHEN** `intent apply` runs with `--allow=disruptive` against the same
  plan
- **THEN** the rebind cycle is applied and re-observation after the scan
  reports the object visible, with the applied transitions logged

### Requirement: Object dpni show renders its link and intent status its obligations
`dpaa2ctl object dpni show` SHALL render the dpni's link — its peer
endpoint and connection state judged via `dprc_get_connection` from the
issuing ancestor — and `dpaa2ctl intent status` SHALL render a row per
standing `DeferredVisibility` obligation. Both SHALL be display-only: no
field in them gates convergence, plans an action, or participates in
drift. Where the connection read of `object dpni show` fails, the command
SHALL fail with the read's coded error and a non-zero exit. Where the
obligation observation fails, `intent status` SHALL fail with the read's
coded error and a non-zero exit, and SHALL render no obligation rows.

#### Scenario: A converged link renders from dprc_get_connection
- **WHEN** the operator runs `object dpni show` on an end of a converged
  link
- **THEN** the report shows the peer endpoint and connection state
  sourced from `dprc_get_connection`, and a repeated `intent status` run
  plans zero actions regardless of any value shown

#### Scenario: An unreadable connection fails the show
- **WHEN** the connection read for a link is unavailable
- **THEN** `object dpni show` fails with the read's coded error and a
  non-zero exit, and renders no connection state

#### Scenario: A standing obligation shows as a row
- **WHEN** a `DeferredVisibility` obligation stands undischarged
- **THEN** `intent status` renders it as an obligation row, display-only,
  that gates no convergence verdict

### Requirement: The CLI exposes a read-only switch detail view

`dpaa2ctl object dpsw show` SHALL render the dpsw surface: attributes,
decoded options (raw escapes rendered by value), and the
per-interface table — endpoint, link state, taildrop, counters — with
every honest-unknown face rendered as unknown, never blank or zero.
Link and counters are display-only and SHALL never gate convergence.

#### Scenario: The detail row renders a live switch

- **WHEN** `object dpsw show` runs against a container holding a dpsw
- **THEN** the report shows the created cfg and the per-port table, and
  an `Unobservable` port face prints as unknown

### Requirement: Dry-run previews the switch pass
`dpaa2ctl intent plan` SHALL render a read-only preview of the
switch pass — the same verdict loop the apply pass judges, composed
without dispatch (the plan_links idiom) — so a switched intent never
previews as hitless while apply would do Disruptive work. Preview
composition only: the census stays the sole convergence judgment and
no preview field gates it.

#### Scenario: A switched intent previews its disruption
- **WHEN** `intent plan` runs over an intent declaring a switched domain
  that does not yet exist (or exists with cfg drift)
- **THEN** the output renders the switch section with its Disruptive
  headline and the planned moves, and dispatch count stays zero

### Requirement: Dry-run renders admission verdicts beside the plan

`intent plan` SHALL render the admission judgment for each budget the
intent draws on — budget, derived draw, observed headroom, verdict — in
the established data-only voice, and `intent apply` SHALL refuse an
over-budget intent with the same vocabulary before any verb is
dispatched. `intent apply` SHALL refuse an intent naming an
`Unimplemented` family at dispatch, naming the family as not yet
supported; `intent plan` renders the admission face only.

#### Scenario: Dry-run names the draw against headroom

- **WHEN** `intent plan` compiles an intent drawing on a container pool
- **THEN** the output names the pool, the draw, the headroom, and the
  admit-or-refuse verdict alongside the plan

#### Scenario: Ensure refuses before dispatch

- **WHEN** `intent apply` is invoked with an intent whose gross draw
  exceeds any observed budget
- **THEN** the run exits 3 with the budget, draw, and headroom named, and
  no verb reaches the board

### Requirement: The execution surface carries the mid-run failure policy

The CLI's execution entry points SHALL accept a per-run mid-run failure
policy at planning time, on `intent apply` and `systemd service apply` —
`rollback` (default) and `abort` — rendered as one flag, `--on-failure`,
whose value set grows with the policy enum. The plan output SHALL state
the run's selected policy so the operator previews the failure
disposition with the plan.

#### Scenario: The operator opts out of rollback

- **WHEN** the operator invokes execution with the abort policy
- **THEN** a mid-run failure stops the run and the executed prefix is
  reported, not unwound

#### Scenario: Dry-run previews the disposition

- **WHEN** the operator previews a plan
- **THEN** the output names the failure policy the run would execute
  under

### Requirement: Rollback outcomes are rendered in operator data terms

A rolled-back run's report SHALL name the failure class (overcommit
distinct from headroom refusal), the actuations unwound (observed
names/ids), and each typed residue with its reboot-named remedy — in
the operator's data vocabulary, never internal type names.

#### Scenario: An overcommit report is actionable

- **WHEN** a run rolls back on overcommit
- **THEN** the report names the drained budget in census terms, lists
  the unwound actuations, and states that re-apply refuses until
  headroom returns

#### Scenario: Residue names its remedy

- **WHEN** an unwind crosses an irreversible actuation
- **THEN** the report names the residue and that a reboot reclaims it,
  never a silent omission

### Requirement: The admission table renders the MC-global budget rows

The admission table SHALL render the MC-global pool budget rows beside
the per-container census rows in the same draw/headroom/verdict shape,
carried in a distinguishable family-row voice the suite can grep
(ADR-0011; ADR-0023 Consequences). When an MC-global row refuses a
pending create, the `intent apply` refusal SHALL name the global budget
and carry an error code distinct from the census refusal's, so the
operator tells a global-ledger refusal from a census one at planning
time.

#### Scenario: Global and census rows read side by side

- **WHEN** the operator previews a plan whose capacity face carries the
  MC-global bp row
- **THEN** the table renders the global bp row beside the census rows in
  the same shape, in a distinguishable voice the suite can grep

#### Scenario: The refusal names the global budget

- **WHEN** a pending create refuses because the MC-global row of its
  family is exhausted though the census row shows headroom
- **THEN** the refusal names the global budget, never collapsing
  it into a census headroom refusal

### Requirement: Status detail carries the read-only demux row

`dpaa2ctl object dpdmux show` SHALL render a read-only demux report per
dpdmux: method, options, num_ifs, default_if, and the per-interface
block (endpoint, link, counters). The report is display-only and SHALL
never gate convergence; counter and link values the board leaves
unread, absent or outside the decoded vocabulary render as typed
unknowns, never zeros (the restool counter-discard gap is not
inherited), and a read that fails fails the command.

#### Scenario: The demux detail renders from observation only

- **WHEN** `object dpdmux show` runs against a converged shared-uplink
- **THEN** the report shows the created cfg and per-interface
  endpoints read back from the board, and removing the report's inputs
  changes no convergence outcome

### Requirement: Dry-run previews the shared-uplink pass

`dpaa2ctl intent plan` SHALL render a read-only preview of the
shared-uplink pass — the planned creates, wires, and refusals with
their disruption classes read from the carried plan (the lifted seam)
— telling the same story apply would execute. No apply pass SHALL lack
a plan preview (the dpsw-review M4 class).

#### Scenario: Dry-run and ensure agree on the demux story

- **WHEN** `intent plan` runs over an unconverged shared-uplink intent
- **THEN** the preview lists the demux pass's planned actions with
  classes identical to what `intent apply` executes, and a converged
  intent previews as no planned action

#### Scenario: A mux-fed dpmac port renders honestly

- **WHEN** `object dpmac show` renders a dpmac whose endpoint is
  `dpdmux.N.0`
- **THEN** the report names the demux as the peer and renders no MAC
  relation against a dpni — the inheritance judgment is out of scope
  for the edge, not `Mismatched`, not blank-as-pending forever

### Requirement: Southbound selection is an invocation concern
The CLI SHALL select the southbound strategy per invocation — `--backend
auto` when unstated, routing each family by the migration ledger, or an
explicit `--backend restool` force — and SHALL NOT read a southbound
strategy from the topology intent document: the same intent converges
identically whatever transport carries it (ADR-0018 hexagonal seam).

#### Scenario: Default rides the ledger
- **WHEN** the CLI converges with no backend option
- **THEN** each family's verbs ride the backend the migration ledger
  defaults for that family

#### Scenario: Intent files carry no transport
- **WHEN** a topology document containing any transport or backend key is
  parsed
- **THEN** parsing refuses it as an unknown key, the same as any other
  non-intent content

### Requirement: The incident lever is visible in the run report
The CLI's apply report and plan preview SHALL state when `--backend
restool` is active, so an operator reading the report knows
the portal was bypassed and migrated defaults did not apply.

#### Scenario: A forced run says so
- **WHEN** a converge runs with `--backend restool` while the ledger
  defaults some families to the portal
- **THEN** the report names the forced backend as active and the backends
  actually used
