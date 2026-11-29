# provisioning-cli Specification

## Purpose
Define the `dpaa2ctl` binary and the imperative shell that drives observe →
reconcile → act → wait → re-observe to convergence, exposing state and the
desired-vs-actual delta as a first-class surface.
## Requirements
### Requirement: CLI exposes scan, ensure, status, and dry-run
The `dpaa2-tools` binary (`dpaa2ctl`) SHALL provide subcommands to
observe the system (`scan`), reconcile it toward the desired topology
(`ensure`), report status (`status`), and preview actions without
applying them (`dry-run`). It SHALL also expose the MC-readiness probe
(`wait-ready`) the boot unit gates on. `ensure` and `dry-run` SHALL
read the hardware inventory, compile the intent, and then reconcile;
`dry-run` SHALL print the derived plan with per-object provenance
trees — rule, inputs, source construct, evidence anchor, and
request/extra values — before
the transitions it would execute and the plan-only report, and SHALL be
the exact plan that `ensure` would execute. When compilation is
refused, both SHALL print every refusal with its named rule and the
offending construct, exit non-zero, and change nothing.

#### Scenario: Dry-run applies nothing
- **WHEN** the operator runs the dry-run subcommand
- **THEN** the derived plan, its provenance, the planned transitions,
  and the plan-only report are printed and no MC or kernel state
  changes

#### Scenario: Dry-run shows a refusal
- **WHEN** the intent is infeasible against the inventory
- **THEN** dry-run prints the refusal naming the rule, the family, the
  amount needed and the amount available, and exits non-zero

#### Scenario: Provenance names the unmeasured row
- **WHEN** dry-run prints a userspace-poll tenant's dpios
- **THEN** each entry's tree names the rule, the tenant, ADR-0012,
  and the rate-table row marked `unmeasured` that produced T, down to
  the ports whose rates fed the row

#### Scenario: Status exposes observed state and delta
- **WHEN** the operator runs the status subcommand
- **THEN** it prints each managed object's lifecycle state and the
  delta from desired, and exits non-zero if the system has diverged
  from desired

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
`dry-run` SHALL print each planned transition with its disruption class
and the plan's headline — the maximum class over its transitions
(ADR-0015 decision 12). `ensure` SHALL accept `--allow=<hitless|boundary
|disruptive>`, defaulting to `hitless`, and SHALL proceed only when the
plan's headline is within the allowed class; a plan whose headline
exceeds it SHALL be refused with a message naming the headline and the
`--allow` value needed, exit non-zero, and change nothing — no
transition and no `.link` file. Disruptive SHALL never be implied: it is
actuated only under an explicit `--allow=disruptive`.

#### Scenario: Dry-run shows per-transition classes and the headline
- **WHEN** the operator dry-runs a plan that would create and connect
  ports
- **THEN** each transition line carries its class and the block names
  the headline `disruptive`

#### Scenario: Converge refuses a plan above the allowed class
- **WHEN** `ensure` runs with the default allowance against a board that
  needs a disruptive plan to provision
- **THEN** it refuses, names the `disruptive` headline and the
  `--allow=disruptive` needed to proceed, changes nothing, and exits
  non-zero

### Requirement: The CLI exposes a read-only port-detail view

`dpaa2ctl` SHALL render a read-only per-port detail view over the
observed dpmac surface: arbitration state (Offered / KernelOwned /
RemoteOwned), the MAC relation judgment (Inherited / Overridden /
Pending / Mismatched), the link carrier reading (up / down /
NoObservable), and the vocabulary counters. The view SHALL be
display-only: no field in it gates convergence, plans actions, or
participates in drift (link readings lag PHY reality per V-LINK-2;
counters are traffic-dependent). `NoObservable` carrier SHALL render as
the driverless-port diagnosis, not as down.

#### Scenario: A converged port renders its full surface

- **WHEN** the operator requests port detail on a converged
  kernel-regime port
- **THEN** the view shows `KernelOwned`, the MAC relation `Inherited`,
  the carrier reading, and the 28 vocabulary counters, each sourced
  from read-backs, and a repeated `status` run plans zero actions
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
handling of an absent MAC — consumed by the shell, so no display consumer
re-derives them and no shell code manufactures an observation (the
`MacAddr::ZERO` coercion) on the surface whose law is absence ≠ zero
(review synthesis MERGED-5; display-only discipline of dpmac-typestate D7
unchanged).

#### Scenario: The shell holds no judgment
- **WHEN** the status path builds port details from root-scoped observation
- **THEN** the peer-observation draw and absent-MAC handling are calls into `families/dpmac.rs`, and no alphabet constructor or zero-MAC sentinel appears in the tools crate

### Requirement: Status detail shows the crypto surface read-only

`dpaa2ctl status --detail` SHALL render a dpseci row: queue count,
per-queue tx priorities, observed options (`Known` names plus raw-hex
escapes), API version, and binding state. When the ioctl read path is
unavailable the options and version render as explicitly unknown, never
as empty or zero. The view is display-only: no field in it gates
convergence.

#### Scenario: The detail row reads through both transports

- **WHEN** an operator runs `status --detail` with access to
  `/dev/dprc.N`
- **THEN** the dpseci row shows queues and priorities from the restool
  parse and options plus API version from the GET_ATTR read

#### Scenario: Unprivileged status stays honest

- **WHEN** `status --detail` runs without ioctl access
- **THEN** the options and API-version cells state that the read was
  unavailable, and the command exits successfully

### Requirement: The detail row shows an attributed raw bit by value

The status-detail dpseci row SHALL render an attributed raw-escape bit by
its value beside the named options (never a bare `options=[unknown]` when
the bit's identity is known), closing the asymmetry between the desired
and observed option renders. A genuinely unobservable options face stays
the honest-unknown row this surface already guarantees.

#### Scenario: An escaped bit renders beside the named options

- **WHEN** the portal read decodes a named option plus a raw escape
- **THEN** the detail row shows the named option and the escaped bit's
  value, and a repeated `status` run still plans zero actions

### Requirement: Dry-run renders link transitions with rule provenance
`dry-run` SHALL render each link connect and disconnect transition with
its disruption class and its rule provenance — the rule, source
construct, and evidence anchor — exactly as it renders every other
transition (design D10). The rendered link transition SHALL be the exact
one `ensure` would execute.

#### Scenario: Dry-run shows a link connect with provenance
- **WHEN** the operator dry-runs a plan that connects a dpni↔dpni link
- **THEN** the connect transition line carries its disruption class and a
  provenance tree naming the deriving rule, construct, and anchor, and it
  matches what `ensure` would execute

### Requirement: The Disruptive rebind cycle is consented, never silent
The `DeferredVisibility` discharge SHALL be classed `Disruptive` — the
unbind → bind → re-observe rebind cycle — and actuated only under an
explicit `--allow=disruptive` (ADR-0015 consent machinery, design
D5/D10). A declined consent SHALL report the typed standing residue and
change nothing; the rebind SHALL never fire silently.

#### Scenario: The rebind is refused without the disruptive allowance
- **WHEN** `ensure` runs with the default allowance against a plan whose
  only discharge is the rebind cycle
- **THEN** it refuses, names the `disruptive` headline and the
  `--allow=disruptive` needed, reports the standing `DeferredVisibility`
  residue, changes nothing, and exits non-zero

#### Scenario: Consented rebind discharges the obligation
- **WHEN** `ensure` runs with `--allow=disruptive` against the same plan
- **THEN** the rebind cycle is applied and re-observation after the scan
  reports the object visible, with the applied transitions logged

### Requirement: Status detail shows link and obligation rows
`dpaa2ctl status --detail` SHALL render a row per dpni↔dpni link — its
endpoints and connection state judged via `dprc_get_connection` from the
issuing ancestor — and a row per standing `DeferredVisibility`
obligation. The rows SHALL be display-only: no field in them gates
convergence, plans an action, or participates in drift. Where the
connection or obligation observation is unavailable, the cell SHALL
render as explicitly unknown (the honest-unknown idiom), never as empty,
down, or zero.

#### Scenario: A converged link renders from dprc_get_connection
- **WHEN** the operator runs `status --detail` over a converged link
- **THEN** the link row shows its endpoints and connection state sourced
  from `dprc_get_connection`, and a repeated `status` run plans zero
  actions regardless of any value shown

#### Scenario: An unobservable link state stays honest
- **WHEN** the connection read for a link is unavailable
- **THEN** the link row renders the state as explicitly unknown and the
  command exits successfully

#### Scenario: A standing obligation shows as a row
- **WHEN** a `DeferredVisibility` obligation stands undischarged
- **THEN** `status --detail` renders it as an obligation row, display-only,
  that gates no convergence verdict


### Requirement: The CLI exposes a read-only switch detail view

`dpaa2ctl status --detail` SHALL render the dpsw row: attributes,
decoded options (raw escapes rendered by value), and the
per-interface table — endpoint, link state, taildrop, counters — with
every honest-unknown face rendered as unknown, never blank or zero.
Link and counters are display-only and SHALL never gate convergence.

#### Scenario: The detail row renders a live switch

- **WHEN** `status --detail` runs against a container holding a dpsw
- **THEN** the row shows the created cfg and the per-port table, and an
  `Unobservable` port face prints as unknown

### Requirement: Dry-run previews the switch pass
`dpaa2ctl ensure --dry-run` SHALL render a read-only preview of the
switch pass — the same verdict loop the ensure pass judges, composed
without dispatch (the plan_links idiom) — so a switched intent never
previews as hitless while ensure would do Disruptive work. Preview
composition only: the census stays the sole convergence judgment and
no preview field gates it.

#### Scenario: A switched intent previews its disruption
- **WHEN** dry-run runs over a config declaring a switched domain that
  does not yet exist (or exists with cfg drift)
- **THEN** the output renders the switch section with its Disruptive
  headline and the planned moves, and dispatch count stays zero

### Requirement: Dry-run renders admission verdicts beside the plan

`dry-run` SHALL render the admission judgment for each budget the
intent draws on — budget, derived draw, observed headroom, verdict — in
the established data-only voice, and `ensure` SHALL refuse an
over-budget intent with the same vocabulary before any verb is
dispatched. `ensure` SHALL refuse an intent naming an `Unimplemented`
family at dispatch, naming its retirement pointer; `dry-run` renders the
admission face only.

#### Scenario: Dry-run names the draw against headroom

- **WHEN** `dry-run` compiles an intent drawing on a container pool
- **THEN** the output names the pool, the draw, the headroom, and the
  admit-or-refuse verdict alongside the plan

#### Scenario: Ensure refuses before dispatch

- **WHEN** `ensure` is invoked with an intent whose gross draw exceeds
  any observed budget
- **THEN** the run exits refused with the budget, draw, and headroom
  named, and no verb reaches the board

### Requirement: The execution surface carries the mid-run failure policy

The CLI's execution entry point SHALL accept a per-run mid-run failure
policy at planning time — `rollback` (default) and `abort` — rendered
as one flag whose value set grows with the policy enum. The dry-run
output SHALL state the run's selected policy so the operator previews
the failure disposition with the plan.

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
pending create, the ensure refusal voice SHALL name the global budget,
so the operator tells a global-ledger refusal from a census one at
planning time.

#### Scenario: Global and census rows read side by side

- **WHEN** the operator previews a plan whose capacity face carries the
  MC-global bp row
- **THEN** the table renders the global bp row beside the census rows in
  the same shape, in a distinguishable voice the suite can grep

#### Scenario: The refusal names the global budget

- **WHEN** a pending create refuses because the MC-global row of its
  family is exhausted though the census row shows headroom
- **THEN** the refusal voice names the global budget, never collapsing
  it into a census headroom refusal

### Requirement: Status detail carries the read-only demux row

`dpaa2ctl status --detail` SHALL render a read-only demux row per
dpdmux: method, options, num_ifs, default_if, and the per-interface
block (endpoint, link, counters). The row is display-only and SHALL
never gate convergence; counter and link reads that fail or fall
outside the decoded vocabulary render as typed unknowns, never zeros
(the restool counter-discard gap is not inherited).

#### Scenario: The demux detail renders from observation only

- **WHEN** `status --detail` runs against a converged shared-uplink
- **THEN** the demux row shows the created cfg and per-interface
  endpoints read back from the board, and removing the row's inputs
  changes no convergence outcome

### Requirement: Dry-run previews the shared-uplink pass

`dpaa2ctl dry-run` SHALL render a read-only preview of the
shared-uplink pass — the planned creates, wires, and refusals with
their disruption classes read from the carried plan (the lifted seam)
— telling the same story ensure would execute. No ensure pass this
change adds SHALL lack a dry-run preview (the dpsw-review M4 class).

#### Scenario: Dry-run and ensure agree on the demux story

- **WHEN** dry-run runs over an unconverged shared-uplink intent
- **THEN** the preview lists the demux pass's planned actions with
  classes identical to what ensure executes, and a converged intent
  previews as no planned action

#### Scenario: A mux-fed dpmac port renders honestly

- **WHEN** the port detail renders a dpmac whose endpoint is
  `dpdmux.N.0`
- **THEN** the row names the demux as the peer and renders no MAC
  relation against a dpni — the inheritance judgment is out of scope
  for the edge, not `Mismatched`, not blank-as-pending forever

### Requirement: Southbound selection is an invocation concern
The CLI SHALL select the southbound strategy per invocation — ledger
default when unstated, or an explicit `--southbound restool` force — and
SHALL NOT read a southbound strategy from the topology intent document:
the same intent converges identically whatever transport carries it
(ADR-0018 hexagonal seam).

#### Scenario: Default rides the ledger
- **WHEN** the CLI converges with no southbound flag
- **THEN** each family's verbs ride the backend the migration ledger
  defaults for that family

#### Scenario: Intent files carry no transport
- **WHEN** a topology document containing any transport or backend key is
  parsed
- **THEN** parsing refuses it as an unknown key, the same as any other
  non-intent content

### Requirement: The incident lever is visible in the run report
When the global force-restool lever is active, the CLI's run output and dry-run preview SHALL state it,
so an operator reading the report knows
the portal was bypassed and migrated defaults did not apply.

#### Scenario: A forced run says so
- **WHEN** a converge runs with `--southbound restool` while the ledger
  defaults some families to the portal
- **THEN** the report names the lever as active and the backends actually
  used
