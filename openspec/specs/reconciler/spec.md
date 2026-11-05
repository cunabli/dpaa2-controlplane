# reconciler Specification

## Purpose
Define the backend-neutral domain model of MC objects and the pure
`reconcile(desired, observed) -> Plan` engine that computes the transitions to
converge observed MC state toward operator intent.
## Requirements
### Requirement: Topology is modeled as an object graph with lifecycle state
The `dpaa2-api` crate SHALL model the topology as a graph of typed MC
objects, each carrying a provisioning lifecycle state (at minimum:
Absent, Created, Connected, Bound), plus connection edges and container
memberships. The desired side of the graph SHALL be the compiled plan:
every derived object with its provenance — produced by `compile` from
an `Intent` and an `Inventory`, or built programmatically through the
plan's public witness-taking constructors; `reconcile` SHALL NOT depend
on `Intent`. The model SHALL
be backend- and frontend-neutral (no ioctl, no serde) and SHALL admit
every object family the plan derives (dprc, dpni, dpmac, dpio, dpbp,
dpcon, dpmcp, dpseci, dpsw) without redefinition.

#### Scenario: Object carries lifecycle state
- **WHEN** observed state is constructed for a managed DPNI connected
  to its DPMAC but not yet bound
- **THEN** the object's lifecycle state is Connected

#### Scenario: A plan built by hand reconciles
- **WHEN** a library user builds a `DesiredTopology` through the plan
  constructors without an `Intent`
- **THEN** `reconcile` accepts it and the relationship locks still hold

#### Scenario: Desired is a compiled plan
- **WHEN** a `DesiredTopology` value exists
- **THEN** every object in it carries the rule, construct, and evidence
  anchor that derived it

### Requirement: Reconciliation is a pure function
The core SHALL expose `reconcile(desired, observed) -> Plan` as a pure function that
performs no I/O and is deterministic for a given input. The plan SHALL be an ordered
list of transitions (Create, Connect, Bind, Reconfigure, Disconnect, Unbind,
Destroy) sufficient to move observed toward desired.

#### Scenario: Absent port yields create-then-connect
- **WHEN** desired declares a port whose DPMAC has no connected DPNI in observed
- **THEN** the plan contains a Create followed by a Connect for that port

#### Scenario: Converged state yields empty plan
- **WHEN** observed already satisfies desired
- **THEN** the plan is empty (idempotence)

### Requirement: Level-triggered, hardware-authoritative matching
Reconciliation SHALL treat observed MC state as authoritative and SHALL NOT rely on
any persisted association, marker file, or in-memory memory of prior runs. Managed
DPNIs SHALL be matched to desired ports by their connection edge to the configured
DPMAC, not by index.

#### Scenario: Renumbered DPNI still matches
- **WHEN** a managed DPNI appears at a different index after reboot but is connected
  to the same configured DPMAC
- **THEN** reconcile matches it to the same desired port and plans no change

### Requirement: Ownership is limited to the configured subgraph
Reconciliation SHALL only plan changes to objects reachable from a DPMAC named in
the desired topology. It SHALL NOT enumerate all MC objects and delete those absent
from desired, EXCEPT for child DPRC containers, which this change makes prunable by
their label-anchored ownership fingerprint (review PASS4-F1): an undeclared child
container carrying a non-empty MC label plus a matching derived option mask and root
placement is a prune candidate under the double gate (`--prune` AND
`--allow disruptive`), per the ADDED "Undeclared consumer containers are pruned
under the double gate" requirement. The fence survives unchanged for every
non-container object, for containers with an empty label (bare restool creates), and
for zero fingerprint overlap: objects outside the configured subgraph (e.g.
DPL-provisioned or foreign objects) that are not label-anchored prunable containers
SHALL be left untouched.

#### Scenario: Foreign object preserved
- **WHEN** the MC contains a DPNI connected to a DPMAC not present in desired
- **THEN** the plan contains no operation affecting that object

#### Scenario: Teardown is opt-in
- **WHEN** a previously-configured port is removed from desired and prune is not
  enabled
- **THEN** the plan does not destroy the corresponding DPNI

#### Scenario: Empty-label container survives the ownership fence
- **WHEN** the root holds an unlabeled child container (bare restool create) absent from intent
- **THEN** the ownership fence holds and no plan step targets it, regardless of flags

### Requirement: The dpni cfg-drift decision is consumed by the planner
The planner SHALL judge dpni cfg drift through the typed
`drift_disposition` surface (`families::dpni`): `plan_present` SHALL
consume `ObservedDpni.cfg_observation` and plan destroy + create on any
cfg divergence, never repair (ADR-0001 §4). The unsized-create sizing
seam SHALL be resolved so a port-only dpni created without an explicit
`num_queues` does not read back as drifted: either the effective queue
count derives core-side from `Inventory.cpus` (retiring the shim
fallback and amending its recorded contract in the same commit) or
unsized cfgs are fenced out of drift comparison by construct — the
landed choice is recorded in the task. The fake backend SHALL project
`Some(DpniObservation::project(cfg))` at create so fake-vs-reconcile
tests cover cfg drift. (Review synthesis rows 1-3.)

#### Scenario: Cfg drift plans destroy-and-create in production
- **WHEN** an observed dpni's read-back projection differs from the
  desired cfg's projection on any compared field
- **THEN** `plan_present` emits the destroy + create disposition through
  `drift_disposition`, not the legacy attribute map

#### Scenario: An unsized port-only dpni does not false-drift
- **WHEN** a dpni created through the port-only path (no explicit
  `num_queues`) is re-observed
- **THEN** the plan reports convergence, not a permanent
  destroy-then-create loop

### Requirement: Assert-only intent is verified, not actuated
Fields declared assert-only (e.g. link speed, board-burned MAC) SHALL be compared
against observed reality and reported on mismatch, and SHALL never produce an
actuating transition.

#### Scenario: Asserted MAC mismatch
- **WHEN** a port's MAC is assert-mode and the live DPNI MAC differs
- **THEN** reconcile reports a mismatch and plans no MAC write

### Requirement: Plan-only objects are reported, not reconciled as drift
`reconcile(desired, observed)` SHALL execute transitions only for the
object families it has executors for, and SHALL report every other
derived object as plan-only — present in the desired plan, awaiting
the change that adds its executor — never as drift, never as an error,
and never as a reason to refuse the executable subset.

#### Scenario: A userspace-poll plan against today's executors
- **WHEN** a compiled plan holds a child DPRC, dpios, dpbps, dpmcps,
  and two dpni↔dpmac ports, and only the dpni↔dpmac executor exists
- **THEN** the plan contains transitions for the two ports and a
  plan-only report listing the remaining objects by family and count

#### Scenario: Plan-only objects do not block convergence
- **WHEN** the executable subset is converged and plan-only objects
  remain
- **THEN** `is_converged` is true and the plan-only report is still
  emitted

### Requirement: Edited intent re-associates to standing objects by the identity ladder

The `dpaa2-api` crate SHALL re-associate compiled constructs to observed
objects through the pure, stateless matching relation of ADR-0015 decisions
9–11 — the Rust twin of `models/intent/match.qnt` — for both its consumers:
edited-intent pairing and engine row resolution, from one definition site. The
relation keeps its staged form (anchor rung, config-gated label pass, rename
pass, leftover rung with `Ambiguous` refusal and least-handle tie-break) and
SHALL additionally: admit more than one observed row per construct name; scope
the label passes to (family, container) and bind them injectively; rank an
observed wired peer as a structural anchor beside the dpmac anchor set
(decision 9 generalized); and render the fungible-assign and refuse verdicts of
the per-construct collision policy (design D5 table) through the stage-0
duplicate refusal (singleton families, refused before any config is read) and
the leftover rung's fungible-assign and config-differing `Ambiguous` arms. The
label SHALL carry the bare construct name only — one dimension of the identity
key, never an encoding of the key.

#### Scenario: Anchor binds across a rename, a dpmac move rewires

- **WHEN** a board dpni anchored on `dpmac.7` is labelled `wan0` and the
  edited intent names the `dpmac.7` port `e0`
- **THEN** the anchor rung binds them with no rename consumed; and when
  the intent instead moves the port to `dpmac.8`, nothing binds — the
  old object is removed and a fresh one created

#### Scenario: A name swap emits two relabels, not a disruptive repair

- **WHEN** the board carries two unanchored dpnis labelled `wan0` and
  `e0` and the edited intent swaps their names, each config travelling
  with its object
- **THEN** the config-gated pass defers both contested sources, the
  rename pass cross-binds them, the match plan holds exactly two
  renames with nothing created or removed, and a second match run once
  those relabels are carried consumes no rename

#### Scenario: Indistinguishable leftovers refuse by name

- **WHEN** two unanchored board objects of one family have drifted labels
  and different configs and the intent still names two constructs
- **THEN** the relation refuses `Ambiguous` for that family and binds
  nothing — no guess reaches a match plan

#### Scenario: The wired peer outranks the label

- **WHEN** a container holds two rows with one label and one is observed wired
  to the planned construct's unique peer end
- **THEN** the ladder pairs that row to that construct regardless of id order,
  and the free row remains available to the remaining claim

#### Scenario: The dry-run renders no false refusal for a lawful collision

- **WHEN** a plan preview runs over a board whose collision rows the policy
  table marks fungible
- **THEN** the preview prices the pending work and reports no rewire refusal
  for rows the ladder can pair

### Requirement: Every plan transition and match plan carries a disruption class
The `dpaa2-api` crate SHALL class every plan transition into one of three
ordered disruption classes — Hitless, Boundary, Disruptive (ADR-0015
decision 12) — and SHALL expose the plan's headline as the maximum class
over its parts. A `set-label` relabel with no name change and an
attribute assert SHALL be Hitless; a relabel that changes an
externally-held name (the netdev name a consumer holds) SHALL be
Boundary; a create, destroy, disconnect, unbind, or rewire SHALL be
Disruptive. The match plan's headline SHALL judge each rename relabel
from the object's prior label — a name reclaimed elsewhere in the plan
(a swap or name-cycle) staying Hitless because the externally-held name
set is unchanged.

#### Scenario: The headline is the maximum class
- **WHEN** a plan holds a create and an attribute assert
- **THEN** its headline is Disruptive, the create dominating the assert

#### Scenario: A drift repair is hitless, a lone rename is boundary
- **WHEN** the match plan relabels an object whose prior label was unset
  (a drift repair)
- **THEN** that pair is Hitless; and when it relabels an object away from
  a name held nowhere else in the plan, that pair is Boundary

### Requirement: Child DPRC lifecycle is typestated
The object graph SHALL carry the child-DPRC family with lifecycle typestates —
create → populate-while-unplugged → plug → lock/unlock → empty → destroy — such
that an invalid container transition is unrepresentable in the Rust types, and
the state sum is structurally isomorphic to the Quint lifecycle sum (ADR-0002
structural-isomorphism law).

#### Scenario: Plugged objects cannot be planned into a move
- **WHEN** a plan would relocate an object whose observed state is plugged
- **THEN** the planner refuses at type/plan level (unplug precedes move, DPRC-I3); no MC command is emitted for the move

#### Scenario: Population is representable only while unplugged
- **WHEN** intent places a resident into a child container
- **THEN** the plan orders assign-while-unplugged before any plug transition, and a plug-then-assign ordering is unrepresentable

### Requirement: Containment refusals are discriminated, not collapsed
Planning and drift reporting SHALL distinguish the three board-verified
option-bit refusal shapes — Configuration error (0x6, SPAWN absent), No
resources (0x8, ALLOC absent), No privilege (0x4, topology/lock faces) — and
SHALL NOT treat "No privilege" as the only shape of a permission refusal.
The 0x4 face SHALL be discriminated further by the refused verb: `attribute_mc`
SHALL take the refused verb, so a 0x4 on a create/destroy/assign verb under a
lock is attributed to the lock (`Attribution::LockGate`), not to a topology
permission gap, matching the model's per-action guards (review M7: PASS2-F2).
Attribution lives in `dpaa2-api`, including the error-to-attribution map the
shell previously carried (PASS3-F6).

#### Scenario: ALLOC-less child create failure is reported as a permission gap, not exhaustion
- **WHEN** a create inside a child fails with No resources and the child's options lack ALLOC_ALLOWED
- **THEN** the report attributes the refusal to the option mask, not to pool exhaustion

#### Scenario: Lock-strip create refusal names the lock
- **WHEN** a create inside a locked child is refused No privilege under the child DEFAULT mask
- **THEN** the report attributes the lock, not `PermissionGap{TopologyChanges}`

### Requirement: Destroy planning encodes the eviction law
Teardown plans SHALL encode ADR-0007 §3: destroying a container destroys the
residents it created and evicts assigned-in residents unplugged into the
parent; a non-empty destroy is therefore plannable and its post-state is
predicted, not discovered. Prune classification and teardown planning SHALL
consult the observed container state before emitting any step: a Locked
candidate yields a typed permission gap (`Attribution::LockGate`) and an empty
step list — a step the model refuses is never emitted (the module's own
doomed-step doctrine) — and move-out planning refuses inactive faces exactly
as its sibling planners do (review M1: PASS2-F3/F4).

#### Scenario: Non-empty scratch container teardown
- **WHEN** a plan destroys a container holding one created and one assigned-in resident
- **THEN** the predicted post-state has the created resident absent and the assigned-in resident present, unplugged, in the parent — and re-observation confirms it

#### Scenario: Locked orphan plans a gap, not a doomed destroy
- **WHEN** `--prune` classifies a foreign-labelled container whose observed state is Locked
- **THEN** the candidate carries a LockGate gap and no unplug/destroy steps; the render names the gap

### Requirement: Mutation visibility is established only by re-observation
The reconciler SHALL NOT treat a bus rescan (`sync`) as establishing visibility
of any mutation (DPRC-I6): child-container residents are root-invisible at
runtime, and convergence verdicts come from re-querying the affected container.

#### Scenario: Converged verdict after child mutation
- **WHEN** a plan step mutates a child container's membership
- **THEN** the step's success is judged by re-observing that container via MC queries, never by issuing sync

### Requirement: Undeclared consumer containers are pruned under the double gate
The reconciler SHALL classify every child container observed under the root
against the declared consumer set by ownership fingerprint — non-empty MC
label plus derived default option mask plus root placement (`dpaa2ctl` always
labels the containers it creates; bare restool creates do not). A container
matching no declared consumer is a prune candidate when the fingerprint
matches fully OR partially (any matched subset that includes a non-empty
label); prune candidates are destroyed only when `--prune` AND
`--allow disruptive` are both given — the existing `--prune` flag widens to
containers, with no new flag surface. Containers with an empty label or zero
fingerprint overlap are report-only and SHALL never be touched (ADR-0001 §4).
Every candidate is rendered in dry-run with its matched and unmatched
fingerprint fields and the eviction-law predicted post-state (ADR-0007 §3),
and prune success is judged by re-observation only (DPRC-I6). Prune dispatch
SHALL record a typed outcome per candidate (`PruneOutcome::Refused{id,
attribution}` on refusal, with MC status 0x10 mapped to the typed
plugged-resident teardown refusal), SHALL NOT abort the pass on one
candidate's refusal, and SHALL always run the re-observation naming survivors
(review M1: PASS3-F4/F5).

#### Scenario: Fully fingerprinted orphan is pruned under the double gate
- **WHEN** the root holds a labeled container matching a derived fingerprint on all fields but no declared consumer, and the run passes `--prune --allow disruptive`
- **THEN** the plan destroys it via the eviction-law teardown path and the verdict comes from re-observing the root's children

#### Scenario: Prune candidate without the disruptive gate is planned but not dispatched
- **WHEN** the same orphan is observed and the run passes `--prune` without `--allow disruptive`
- **THEN** the candidate is reported with its fingerprint fields and predicted post-state, and no destroy is dispatched

#### Scenario: Partial fingerprint match is rendered with matched and unmatched fields
- **WHEN** a non-empty-label container matches the derived mask but sits outside root placement
- **THEN** dry-run renders it as a partial prune candidate naming which fingerprint fields matched and which did not, alongside the eviction-law predicted post-state

#### Scenario: Empty-label container is report-only
- **WHEN** the root holds an unlabeled container (bare restool create) absent from intent
- **THEN** it is reported as unmanaged and no plan step targets it, regardless of flags

#### Scenario: Label-voided managed container is report-only until re-labeled
- **WHEN** a container the tool created has its label emptied out-of-band (set-label accepts the empty string even under lock, V-DPRC-3 — the accepted DPRC-I12 escape)
- **THEN** it is reported as unmanaged and never pruned; re-labeling it re-enters the fingerprint buckets, and the next prune pass under the double gate handles it

#### Scenario: One refusing candidate does not hide the others
- **WHEN** candidate one destroys and candidate two is refused 0x10
- **THEN** both outcomes are reported per id, the refusal is discriminated (not a fatal error), and the re-observation names the survivor

### Requirement: Consumer convergence is container-only in this change
Converging a declared consumer SHALL produce the container itself —
existence, options, label, placement, lock state, VFIO bindability — and its
population SHALL converge through the pool passes this change adds: root pool
convergence runs before the port loop and `converge_population` runs after
container convergence (this delta's own ADDED requirements). Companion-set
sizing is therefore emitted by those pool/population passes, not forbidden;
the dpni option surface is tile #5's, delivered. The container-only fence is
retired (review PASS4-F2).

#### Scenario: Consumer declared on an empty board
- **WHEN** intent declares one consumer and the board lacks its container
- **THEN** the plan creates the child DPRC with derived options/label/placement and its companion-population steps follow via `converge_population`


### Requirement: The resident census is family-qualified
Observed residents SHALL be keyed by family-qualified object reference,
never by bare id — `dpbp.0` and `dpmcp.0` are distinct residents — so the
predicted post-state and the unplug plan count every resident (review
M1: PASS3-F14). The lifecycle typestate's `ResidentId` (the ADR-0014
model twin) is unchanged.

#### Scenario: Same-id residents of two families both survive the census
- **WHEN** a child holds `dpbp.0` plugged and `dpmcp.0` unplugged
- **THEN** the observation carries two residents and teardown plans an `UnplugResident` for the plugged one

### Requirement: The dpni create surface is typed and invalid configurations are unrepresentable
The `dpaa2-api` crate SHALL model the dpni family in
`families::dpni` with the validated create block (`dpni_cfg`) as the
immutable private create block of a DPNI behind a shared-ref
accessor: the twelve live create options
(baseline `docs/baseline/dpni.md` option inventory) SHALL carry refined
range types bounded by the restool-verified envelope, and the options
mask SHALL be a typed flag set over the named ten of the 14-flag MC 10.39
vocabulary (the four unnamed flags are a recorded gap with no constructor)
plus a provenance-carrying raw-mask constructor for values outside the named
map (`HAS_REPLICATION` and `0x80000000` PFDR_IN_PEB ride the escape, not the
vocabulary). No `dpni_cfg` field SHALL be mutable
after creation; changing one SHALL plan destroy + create, never repair
(ADR-0001 §4).

#### Scenario: Out-of-range option has no constructor
- **WHEN** code attempts to build a dpni create block with a value
  outside a live option's verified range (e.g. `num_queues` 0 or 33)
- **THEN** the value does not construct — the refusal is a type error or
  a refused fallible constructor, not a board rejection

#### Scenario: Cfg drift plans destroy-and-create
- **WHEN** an observed dpni differs from the desired one on any
  `dpni_cfg` field
- **THEN** the plan refuses repair and reports the drift with the
  destroy + create disposition

### Requirement: Dead options and num_rx_tcs are unrepresentable with parity refusals
The eleven dead restool options and the never-settable `num_rx_tcs` SHALL
have no constructor in the typed surface (create-time `--mac-addr` and
the ten v9-era `--max-*` flags), and each SHALL be named by a
programmatic refusal so the design-D11 rows stay two-sided
(vocabulary-v2 precedent).

#### Scenario: A dead option is refused by name
- **WHEN** a caller asks the programmatic surface whether a dead option
  is expressible
- **THEN** the answer is a named refusal identifying the option, not a
  silent absence

### Requirement: The runtime surface is state within the DPNI type, limited to the primary MAC
The DPNI typestate SHALL carry its runtime surface as state within the
type parameterized by the immutable create block. In this change the
runtime surface SHALL expose exactly one mutation — the primary MAC —
because it is the only setter the restool transport can drive; the
remaining `dpni_set_*` surface SHALL be a named deferral to the
mc-portal backend and SHALL slot into the same state position without
reshaping the family.

#### Scenario: Primary MAC mutation plans without touching cfg
- **WHEN** desired and observed dpnis differ only in primary MAC
- **THEN** the plan carries a MAC mutation and no destroy + create

### Requirement: dist_key_size is write-only by construct
Because `dpni_attr` omits `dist_key_size`, the reconciler SHALL treat it
as write-only: it participates in create and never in observation
comparison, so it can never produce a drift report.

#### Scenario: dist_key_size never reports drift
- **WHEN** a dpni is observed after creation with any `dist_key_size`
- **THEN** the comparison excludes the field and no drift is reported

### Requirement: Planning re-observes per candidate container
The planning surface SHALL provide an `observe_container(id)` seam
beside the enumerate verb, and per-candidate re-observation SHALL use it
instead of rescanning every root child.

#### Scenario: Re-observation targets one container
- **WHEN** the reconciler re-checks a single affected container during
  an ensure
- **THEN** exactly that container is re-observed through
  `observe_container(id)`

### Requirement: The P3 counted-companion shape is one generic implementation
`dpaa2-api` SHALL implement ADR-0019 P3 for the four pool families as
one generic implementation parameterized by `FamilyParams` for the
allocator trio (dpbp/dpmcp/dpcon) plus a seat-typed dpio variant
(DPIO-I1/I2: regime-typed, never pooled). The surface SHALL expose
census and sizing types and a pure count-drift disposition; it SHALL
NOT mint per-object identity types, phase machinery, or any trait
implemented across ADR-0019 patterns. Macros are admissible only where
they carry semantic/structural sharing a generic cannot (e.g. ADR-0014
linted-enum stamping) and every shape SHALL remain structurally
isomorphic to the Quint model (ADR-0002 §3).

#### Scenario: The trio instantiates one shape
- **WHEN** dpbp, dpmcp, and dpcon are reviewed against the P3 module
- **THEN** each is an instantiation of the same generic implementation
  differing only in `FamilyParams` data, and no family carries a
  bespoke lifecycle

#### Scenario: No cross-pattern framework exists
- **WHEN** the public API of `dpaa2-api` is inspected
- **THEN** no trait or macro couples a P3 family's lifecycle to dprc
  (P1) or dpni (P2) surfaces

### Requirement: The disposition converges counts fully and prunes the undeclared
The pure disposition SHALL judge each (container, family) pair from
observed census versus intent-derived requirement (ADR-0012 counts,
consumed unchanged from the compiled plan) and emit: creates for a
deficit; destroys of free individuals only for a surplus in a child
container, selected arbitrarily; a typed refusal when the requirement
falls below the currently drawn count; and prune destroys for objects
that are undeclared in intent, not DPL-born, and free. At root scope a
surplus emits no destroy and renders as the typed reboot-required
residue disposition (ADR-0020). The count→individual boundary SHALL
sit at the dispatch edge: the disposition speaks deltas, the adapter
resolves deltas to concrete object ids. Prune destroys keep reaching
objects that are undeclared, not DPL-born, and — at root — never
plugged; an undeclared plugged root object is residue (ADR-0020
decision 4).

#### Scenario: Surplus shrinks through free individuals only
- **WHEN** a child container's census shows 3 dpbp against a derived
  requirement of 2 and one dpbp is drawn
- **THEN** the disposition emits one destroy resolvable only to a free
  dpbp and the drawn individual is never a candidate

#### Scenario: Requirement below draw refuses
- **WHEN** the derived dpcon requirement is 4 and 5 dpcons are
  currently drawn in a child container (root drawn-ness is
  unobservable, ADR-0020)
- **THEN** the disposition returns a typed refusal naming the family
  and counts, and emits no destroy

#### Scenario: Root surplus is typed residue
- **WHEN** the root census shows plugged capacity above the derived
  requirement
- **THEN** the disposition emits no destroy and reports the
  reboot-required residue naming observed vs. required and the
  reconciliation path (ADR-0020)

#### Scenario: Convergence is idempotent
- **WHEN** the disposition runs twice over an unchanged converged
  observation
- **THEN** the second run emits an empty plan

### Requirement: Child-scope pool refusals surface typed at both discovery paths
The typed below-draw refusal the pure disposition returns SHALL survive
to the operator-facing surface at child scope on both discovery paths:
the planned path (`converge_population` consuming the disposition's
`ShrinkBelowDraw`) and the probe-discovered path (a destroy dispatch
refused `-EBUSY` revealing a draw the census could not see). Neither
path SHALL collapse the refusal to an untyped configuration or backend
error string — on the restool backend the probe path is the only way a
child below-draw surfaces, so both paths type or neither does (review
synthesis L4: PASS3-F1/F2).

#### Scenario: Planned child shrink below draw reports the typed refusal
- **WHEN** a child's derived requirement falls below its drawn count and convergence runs
- **THEN** the operator-facing report carries the typed refusal naming the family and counts, not a stringly configuration error

#### Scenario: Probe-discovered draw reports the same typed face
- **WHEN** a planned child destroy is refused `-EBUSY` because the individual is drawn
- **THEN** the dispatch surfaces the same typed refusal face as the planned path, and no further destroy of that family is attempted in the pass

### Requirement: Child seat sizing converges through the seat gate and types its surplus
Child dpio convergence SHALL judge seat counts through the pure seat
gate rather than demanding exact equality around a grow-only dispatch:
a seat deficit grows toward the requirement, and a seat SURPLUS in a
bound or unbound child SHALL report the same typed grow-only residue
its root twin reports (ADR-0020), never loop to an untyped
"did not converge" backend error (review synthesis L10: PASS3-F3/F10).

#### Scenario: Child seat surplus reports residue, not divergence
- **WHEN** an unbound child holds more seats than its derived requirement and convergence runs
- **THEN** the pass completes reporting the typed grow-only residue for the seat family, and no error claims non-convergence

#### Scenario: The seat ceiling refusal has a production caller
- **WHEN** a grow would exceed the seat ceiling
- **THEN** the refusal is judged by the pure seat gate consumed by the production dispatch path, not re-derived inline

### Requirement: The dpmac arbitration surface is typestated and observation-judged

`dpaa2-api` SHALL carry `families/dpmac.rs` structurally isomorphic to
the model (ADR-0002): the phase sum `Offered | KernelOwned |
RemoteOwned` with typed transitions, judged purely from read-backs
(connection endpoint plus kernel driver-face observation). The
peer-observation alphabet SHALL represent a mux-fed port — endpoint
`dpdmux.N.0` — as its own variant, and the carrier source for a mux-fed
kernel-owned port SHALL be the evb uplink netdev, never a peer dpni's.
The family SHALL expose no constructor for board objects (P4,
DPMAC-I1): values enter only through observation.

#### Scenario: Arbitration state follows the recorded equation

- **WHEN** observation reads an unconnected dpmac with the standalone
  driver bound
- **THEN** the judged state is `Offered`; a same-container kernel peer
  yields `KernelOwned`; a cross-container peer with the standalone
  driver holding the PHY yields `RemoteOwned` (DPMAC-I6)

#### Scenario: A mux-fed port is representable and judged honestly

- **WHEN** observation reads a dpmac whose endpoint is `dpdmux.N.0`
  under a bound evb driver
- **THEN** the peer observation is the mux-fed variant — not `NoPeer`,
  not a dpni peer — and the carrier read targets the evb uplink netdev

### Requirement: The dpni–dpmac edge teardown law holds by construct

The connection surface SHALL type the sever-then-unbind law for the
dpni–dpmac edge kind: `sever` consumes `KernelOwned` and yields
`Offered` plus a severed witness, and the kernel-face unbind of a
dpni whose edge faces a dpmac SHALL require that witness. The demand
SHALL apply to no other edge kind. The planner consumes these types;
it does not own the ordering.

#### Scenario: The illegal order does not typecheck

- **WHEN** a library consumer attempts to express unbind-before-sever
  for a dpmac-connected dpni
- **THEN** the program is rejected at compile time — the sequence that
  strands a driverless port (ADR-0008 §8) is unrepresentable

#### Scenario: Non-dpmac edges are unaffected

- **WHEN** plans tear down dpdmux-, dpci-, or dpni-peered objects
- **THEN** no severed witness is demanded and existing plan behavior is
  unchanged

### Requirement: The port MAC relation is a typed judgment

Observation SHALL classify the relation between a dpmac-connected
dpni's primary MAC and the port as `Inherited` (equals the dpmac's
burned-in address), `Overridden` (equals an intent-declared value),
`Pending` (all-zeros, consumer not yet bound), or `Mismatched`.
`Pending` SHALL NOT classify as drift. `Mismatched` SHALL plan a
mutation only when intent declares a MAC; otherwise it surfaces as an
observation. Intent gains no new field: an absent MAC on a
dpmac-connected port means inherit, and the reconciler's write path is
unchanged from dpni-typestate. The judgment SHALL be scoped to the
direct dpni↔dpmac edge: a mux-fed dpmac has no connected dpni and
renders no MAC relation, and a downlink dpni is never judged against
the upstream dpmac's burned-in address.

#### Scenario: Bind-timing zeros do not churn

- **WHEN** a dpni is connected to a dpmac but its consumer has not yet
  bound and the primary MAC reads all-zeros
- **THEN** the judgment is `Pending`, no drift action is planned, and a
  later re-observation after bind judges `Inherited` (DPNI-I3 value
  semantics)

#### Scenario: A downlink dpni is outside the inheritance scope

- **WHEN** observation reads a dpni whose endpoint is `dpdmux.N.M` with
  an MC-assigned MAC and no intent-declared value
- **THEN** no `Inherited`/`Mismatched` judgment against any dpmac is
  rendered and no mutation is planned

### Requirement: Counter reads are vocabulary-typed and never reconcile

Counter observation SHALL return `Known(value)` only for counters in
the firmware version's vocabulary and a typed `NotInVocabulary`
otherwise — a missing counter is unrepresentable as zero (DPMAC-I7).
Counters SHALL NOT participate in reconcile, drift, or convergence
judgments.

#### Scenario: Absence is not zero

- **WHEN** a counter outside the 10.39 vocabulary is requested
- **THEN** the result is `NotInVocabulary`, distinguishable by type
  from a zero reading, and no plan consumes it

### Requirement: The severed witness is bound to the edge it severs
The proof `sever` yields SHALL identify the dpni whose edge it severed and
SHALL NOT be duplicable or forgeable by consumers: it carries its `DpniId`
privately, implements neither `Clone` nor `Copy`, and cannot be extracted
from the plan surface and re-used. `unbind` SHALL derive its target from
the proof it consumes, so a proof minted for one edge cannot release
another edge's kernel face. This makes the Rust side match the model's
consume-and-yield law (`severAt` consumes KernelOwned ∧ KernelFaceBound
and yields Offered plus the witness, ADR-0002/ADR-0008 §8) instead of
demanding only that some sever ran (review synthesis MERGED-1).

#### Scenario: A proof cannot cross edges
- **WHEN** a consumer holds the proof minted by severing dpni A and attempts to unbind dpni B's kernel face with it
- **THEN** the program does not typecheck (pinned compile-fail face), and the runtime replay rejects any trace attempting the inverted or crossed order

#### Scenario: A proof cannot be reused
- **WHEN** a consumer attempts to copy a severed proof or unbind twice from one sever
- **THEN** the program does not typecheck — the proof is consumed by the unbind that spends it

### Requirement: A zero MAC read-back is a bind-window transient, not drift
The reconciler's MAC comparison SHALL treat an observed all-zeros MAC as
unobserved (the bind-window transient the kernel reports before the dpni
binds), using the same pure family predicate the display path's Pending
judgment uses. An Assert intent SHALL NOT report a mismatch against a zero
read-back, and an Actuate intent SHALL NOT plan a MAC write targeting the
transient (review synthesis MERGED-4; D5's Pending-never-drift extended
structurally to the plan path).

#### Scenario: Assert does not flag the transient
- **WHEN** the observed dpni MAC parses to all zeros while an Assert intent names a MAC
- **THEN** no assert mismatch is reported and the status exit code is unaffected

#### Scenario: Actuate does not write against the transient
- **WHEN** the observed dpni MAC parses to all zeros while an Actuate intent names a MAC
- **THEN** the plan takes the decided posture (skip or defer, decided model-side in the bead) and never emits a SetMac justified solely by the zero read-back

### Requirement: The dpseci family surface is typed and isomorphic

`dpaa2-api` SHALL carry `families/dpseci.rs` structurally isomorphic to
the model (ADR-0002): refined newtypes for the queue count (`1..=16`)
and the priorities vector (length-coupled to the count, entries
`1..=8`, full range so the kernel profile's all-1 observes as `Known`),
the closed options vocabulary with provenance-carrying raw escape
(the `OptionMask` idiom), and the cfg immutable by privacy — a
`compile_fail` doctest SHALL witness that no field of a built cfg can
be mutated. The congestion capability SHALL be a type-level consequence
of `HAS_CG` at construction (DPSECI-I4).

#### Scenario: A malformed cfg is a type error, not a board rejection

- **WHEN** code attempts a cfg with 2 queues and one priority, or a
  priority of 0 or 9
- **THEN** the fallible constructor refuses before any plan exists,
  with the refusal naming the violated bound

### Requirement: Options drift is judged from the observed mask, and cfg repair is destroy+create

The reconciler SHALL judge `HAS_CG` drift only from the raw GET_ATTR
observation (DPSECI-I3); when that read is unavailable the outcome is a
typed unobservable-this-run result that convergence treats as absence
of evidence, never as drift. Because no setter exists (DPSECI-I1), any
queue-shape, priorities, or options mismatch on an existing object
SHALL plan as immutable-cfg repair — the destroy+create disruption
class — never as a live mutation.

#### Scenario: Unobservable options never fabricate drift

- **WHEN** convergence runs without access to the ioctl read path
- **THEN** the dpseci options judgment is the typed unobservable
  outcome and the plan contains no options-driven repair

#### Scenario: A cfg mismatch plans a replacement

- **WHEN** an observed dpseci's queue count differs from the compiled
  intent
- **THEN** the plan carries destroy+create with the disruption class
  stated, and no step mutates the live object's cfg

### Requirement: The connection surface is an edge-kind table with per-kind reification
The `dpaa2-api::plan` surface SHALL carry an edge-kind table mirroring
`models/core/connect.qnt` — the legal-pair inventory (`legalPair`) plus a
per-kind **reification policy** keyed on the edge's two families (the
ADR-0019 edge facet). The dpni↔dpmac (port) kind's reification SHALL be
the delivered machinery — the existing transitions, executor, and
`SeveredProof` minting with its severed-witness teardown — *claimed*
where it lives and keyed as it is, not retyped or rewritten (design D3).
The dpni↔dpni kind's reification SHALL be ancestor-issued connect with a
disconnect-only teardown: no driver handback exists for it by
construction, so `edgeDemandsSeveredWitness` stays false and no severed
witness is demanded. MC fixes edge arity at two (multi-port endpoints are
address syntax, `<object>.<id>.<port>`), so the table's shape is fixed at
two families per kind.

#### Scenario: The port-edge kind claims the delivered dpmac machinery
- **WHEN** the edge-kind table resolves the reification policy for a
  dpni↔dpmac edge
- **THEN** it yields the delivered sever-then-unbind machinery unchanged,
  and the dpmac family's frozen ITF traces replay green with no diff

#### Scenario: The dpni-dpni kind demands no severed witness
- **WHEN** a dpni↔dpni edge is torn down
- **THEN** the reification policy is disconnect-only, no `SeveredProof`
  is minted or required, and `edgeDemandsSeveredWitness` is false for the
  kind

### Requirement: dpni↔dpni links are representable in every container arrangement
The connection surface SHALL make a dpni↔dpni link representable
container-agnostically — root↔root, root↔child, and child↔child all
representable — with the connect issued at a common ancestor of both
endpoints (the root constant today, `CONNECT_ANCESTOR`; design D2). The
surface SHALL NOT pre-forbid any container arrangement in the Rust types
except the loopback intent already refuses (`LinkSelfLoop`,
programmatic-parity); a pattern the MC refuses SHALL surface as a typed
refusal, never a silent drop or an untyped backend error (ADR-0013
§link).

#### Scenario: A cross-container link plans connect at the ancestor
- **WHEN** desired declares a link whose two dpni endpoints sit in
  different containers
- **THEN** the plan carries a Connect issued at their common ancestor,
  and the same arrangement with both endpoints in the root is equally
  representable

#### Scenario: An MC-refused pattern surfaces as a typed refusal
- **WHEN** a representable link resolves to a pattern the MC refuses
- **THEN** the refusal is surfaced as a typed value naming the refused
  pattern, not swallowed and not collapsed to a backend string

### Requirement: The container connection face follows the populate→connect→bind partial order
On the child-container typestate the connect face SHALL live on the
unplugged container beside create/assign, so a fresh convergence orders
**populate → connect → bind** (ADR-0017 decision 3 extended to the
connection face, design D4). Connect and disconnect of endpoints already
visible after bind SHALL additionally be legal — a post-bind connect
manufactures no bus device — and the plan SHALL represent it, recording
the kernel-end `ENDPOINT_CHANGED` → `-EPERM`-discarded dmesg law as the
board face's expectation.

#### Scenario: Fresh convergence orders populate before connect before bind
- **WHEN** intent places two child-resident dpnis and links them
- **THEN** the plan populates and connects the endpoints while the
  container is unplugged, then binds, and a bind-then-populate ordering
  is unrepresentable

#### Scenario: Post-bind connect of visible endpoints is legal
- **WHEN** two endpoints are already visible in a bound container and a
  link between them is declared
- **THEN** the plan carries a legal post-bind Connect for them and no
  create precedes it

### Requirement: Post-bind create carries an eager DeferredVisibility obligation and post-bind destroy leaves lazy residue
A create into an already-bound container SHALL be representable **only**
with an eager `DeferredVisibility` obligation attached (the object is
MC-accepted but kernel-invisible, so convergence is judged by
re-observation after a scan, never by the create's acceptance alone;
ADR-0017 healing policy, design D5). The destroy side SHALL be the lazy
mirror: a post-bind destroy may leave a stale node that blocks nothing
and may stand indefinitely as typed residue. The stale-node residue
SHALL be minted only on proof of bus visibility — the destroy face
demands the same visible-endpoint witness its sibling faces demand, so
destroying a populated-but-invisible end mints no residue, matching the
model.

#### Scenario: Post-bind create without the obligation does not construct
- **WHEN** a library consumer attempts to express a create into a bound
  container without attaching the `DeferredVisibility` obligation
- **THEN** the construction is unrepresentable — no post-bind create
  exists on the surface absent its eager obligation

#### Scenario: Post-bind destroy leaves a stale node as residue
- **WHEN** a plan destroys an object in a bound container
- **THEN** the predicted post-state carries the stale node as typed
  residue that blocks no convergence verdict and demands no discharge

#### Scenario: An invisible end's destroy mints no residue
- **WHEN** a destroy is expressed for an end without the bus-visibility
  witness
- **THEN** the stale-mint face is not reachable — the surface demands
  the visible-endpoint witness before the residue can be minted

### Requirement: The DeferredVisibility obligation discharges only through a consented Disruptive rebind cycle
A standing `DeferredVisibility` obligation SHALL discharge only through a
**consented rebind cycle** (unbind → bind → re-observe), represented as a
first-class `Disruptive`-class plan transition riding the ADR-0015
consent machinery (design D5). A declined consent SHALL
report a typed standing residue (the pool-objects honest-residue idiom)
and rebind SHALL never fire silently. No reboot SHALL exist on this
surface — reboot residue stays exclusive to ADR-0020 pool shrink. The
no-silent-rebind law SHALL be type law on every twin: the obligation
bundle exposes no public constructor or field through which a rebind
cycle can be minted outside the consent gate, and the unforgeability is
proven by a compile-time witness, not a runtime test.

#### Scenario: Consent discharges the obligation through a rebind
- **WHEN** a standing `DeferredVisibility` obligation is discharged under
  explicit `Disruptive` consent
- **THEN** the plan carries the unbind → bind → re-observe cycle and
  re-observation after the scan judges the object visible

#### Scenario: Declined consent reports typed residue, never a silent rebind
- **WHEN** the rebind cycle's consent is declined
- **THEN** the obligation is reported as typed standing residue, no
  unbind/bind step is emitted, and nothing rebinds silently

#### Scenario: A forged discharge fails to compile
- **WHEN** a library consumer attempts to construct the rebind cycle
  directly from the obligation bundle's parts, bypassing the consent
  gate
- **THEN** the construction fails to compile — the compile-fail witness
  in the crate's doctests pins the law

### Requirement: Link teardown obeys disconnect-before-destroy and disconnect-before-reconnect
The planner SHALL encode two link plan laws (DPRC-I5 promoted from
candidate, design D5/D7): destroy of a linked endpoint is reachable only
from a disconnected endpoint (disconnect-before-destroy, finding 34
generalized), and an endpoint has at most one peer so a reconnect
requires a prior disconnect (cardinality-one / disconnect-before-
reconnect). The planner consumes these as types/plan laws; it does not
re-derive the ordering inline.

#### Scenario: Destroy of a connected endpoint is unrepresentable
- **WHEN** a plan would destroy a dpni whose link edge is still connected
- **THEN** the planner refuses at type/plan level — the destroy is
  reachable only after a Disconnect — and no MC destroy is emitted

#### Scenario: Reconnect without disconnect is refused
- **WHEN** a plan would connect an already-connected endpoint to a new
  peer
- **THEN** the planner refuses (DPRC-I5), requiring a Disconnect before
  the new Connect

### Requirement: The wire plan judges both observed ends
The wire planner SHALL consume the observed connection state of **both**
endpoints, not only the a-side, and the engine's held pre-pass SHALL read
both ends before planning. An endpoint held by a foreign peer — on either
side — SHALL yield the typed held refusal; a Connect SHALL never be
planned over an end whose observed peer is not the declared one.

#### Scenario: A foreign-held b end refuses, offline and in the faces
- **WHEN** the declared link's b endpoint is observed connected to a
  foreign peer
- **THEN** the plan carries the typed held refusal (rewire-refused/held),
  no Connect is emitted, and the same refusal surfaces through the
  engine's link faces

#### Scenario: The a-side hold keeps refusing
- **WHEN** the declared link's a endpoint is observed held by a foreign
  peer
- **THEN** the typed held refusal is planned exactly as before the
  widening

### Requirement: The contract fake obeys the board's symmetric-edge law
The contract fake SHALL reproduce the V-LINK-6 rev 1 board transcript
verbatim: disconnect SHALL drop the connection mirror of **both** ends,
and destroy of a still-connected end SHALL remove the edge atomically
with the endpoint — the survivor's connection read answers none (the
board's "endpoint: No object associated", state −1) — and SHALL remove
the destroyed object from pool observation. A fake that is merely
symmetric but disagrees with the transcript is wrong.

#### Scenario: The survivor of a destroy reads no connection
- **WHEN** a connected dpni↔dpni pair exists in the fake and one end is
  destroyed without a prior disconnect
- **THEN** the peer's connection read returns none and the destroyed id
  is absent from the dpni pool observation

#### Scenario: Disconnect severs both mirrors
- **WHEN** a connected pair is disconnected through either end
- **THEN** both ends' subsequent connection reads return none

### Requirement: The dpsw lifecycle is typestated and its plan is ordered

`dpaa2-api` SHALL carry `families/dpsw.rs` structurally isomorphic to
the model (ADR-0002): the create block is constructible only through
the bindability predicate (DPSW-I1), so an unbindable kernel-steered
switch is unrepresentable in Rust as in Quint. The plan SHALL order the
working recipe from `docs/baseline/dpsw.md` "Lifecycle ordering":
companions (1 dpmcp + 1 dpbp, own container) → create → port connects →
plug; destroy is the only repair for cfg drift and is disruption-classed
accordingly (ADR-0015 matcher).

#### Scenario: A cfg drift plans destroy-and-recreate

- **WHEN** an observed dpsw matches an intent by anchor but differs in
  any create-time field
- **THEN** the plan is a disruption-classed destroy-and-recreate, never
  an in-place update

#### Scenario: Companion starvation is planned away

- **WHEN** a switched-domain converges on a container missing the dpbp
  or dpmcp
- **THEN** the compiled pool derivation and the grow-pass ordering
  guarantee the companions present co-resident in the dpsw's own
  container before the dpsw create — not this plan emitting the creates
  — so the probe-defer starvation face (`ls-addsw`'s inverted dpbp
  condition, `docs/baseline/dpsw.md` "Option inventory") cannot arise

### Requirement: dpsw convergence judges read-back, never exit codes

Convergence for the dpsw family SHALL be judged only on the observed
census (DPSW-I7): restool's dpsw verbs carry exit-code truth gaps
(destroy-in-child exits 0 on failure; update exits 0 on open failure),
so a verb's success SHALL be established by re-observation. The
observation surface SHALL type the honest-unknown faces: a missing
`connection:` line is `Unobservable`, never "free" (the `has_endpoint`
misread), and an unknown option bit rides the decode as an attributed
raw escape, display-only, with the census projection conservative (the
dpseci-hardening design D1/D2 precedent).

#### Scenario: A silent destroy failure does not converge

- **WHEN** a destroy verb exits 0 but the object survives read-back
- **THEN** the census still counts the object and convergence reports
  the typed residue, not success

#### Scenario: A blanked connection line is not freedom

- **WHEN** `info` yields a port with no `connection:` line
- **THEN** the observation types that port `Unobservable` and no plan
  treats it as unconnected

### Requirement: The dpsw edge kinds carry their reification policy rows

`dpaa2-api::plan` SHALL carry the two dpsw edge-kind rows mirroring the
model table (ADR-0022): switch-port membership (`dpni ↔ dpsw.N.M`) and
switch uplink (`dpsw.N.M ↔ dpmac`), each with its reification policy,
actuated at the connect surface with port indices bounded by the
created `num_ifs`.

#### Scenario: A connect beyond the port count is refused in planning

- **WHEN** an intent wires more ports than the domain's created
  `num_ifs`
- **THEN** planning refuses typed before any verb is dispatched

### Requirement: Interposition sequences the sever before the switch wiring

Converging a switched-domain over an already-faced port SHALL plan the
dpni–dpmac sever (the baseline sharing topology: dpni↔dpmac becomes
dpni↔dpsw↔dpmac) through the typed severed-witness path
first, then the two switch-edge connects — the dpmac-typestate edge law
holds across the rewire, so no plan ordering can strand the port
driverless.

#### Scenario: The flat-to-switched transition types its ordering

- **WHEN** an intent moves a wired port from a flat topology into a
  switched-domain
- **THEN** the plan carries sever (witness-yielding) → connect uplink →
  connect member, and a plan that unbinds before severing does not
  construct

### Requirement: The ensure switch pass executes the api-stated plan
The engine's switch dispatch SHALL consume `plan_switched_domain`'s
typed steps for the create → port-connects → plug ordering and SHALL
match every `InterposeStep` arm of the interposition plan with the
severed proof bound — the ordering law and the DPSW-I10 port-overflow
refusal live in `dpaa2-api` and guard the production path, never
re-stated shell-side. Disruption classing SHALL read
`DriftRepair::class()`, not a shell-side literal.

#### Scenario: An overflowing edge refuses typed before any dispatch
- **WHEN** a compiled switched domain carries a port edge whose
  interface index exceeds the created switch's `num_ifs`
- **THEN** the pass yields the typed port-overflow refusal and no verb
  is dispatched for that domain

#### Scenario: The witnessed recipe is unchanged
- **WHEN** a declared switched domain converges over the fake backend
- **THEN** the step order remains sever-first interposition, then
  create, port connects, and plug last — the V-DPSW-5 rev 6 witnessed
  behavior, now carried by the typed plan

### Requirement: Family dispatch is compile-checked total

Every plan-entry family SHALL flow through one total dispatch over the
construct-family vocabulary (design D10): a visitor-shaped trait
without default implementations or an exhaustive match, such that a
family without a row does not compile; a runtime registry map is
refused. A family's row is `Execute` — the pass that consumes its plan
entries — or `Unimplemented` — a typed whole-intent refusal dispatched
before any verb, naming the retirement trigger that ships the pass.
The interim reify guard (dpsw-typestate task 6.4) is absorbed into this
dispatch, not duplicated. A unit test SHALL iterate the family
vocabulary and assert every `Unimplemented` row names its retirement
trigger.

#### Scenario: dpseci is the first Unimplemented row

- **WHEN** an intent names a crypto block (a compiled dpseci construct)
- **THEN** the whole intent is refused typed before any verb, and the
  refusal row names the change that retires it

#### Scenario: A new family without a pass does not compile

- **WHEN** the compiled construct vocabulary gains a family with no
  dispatch row
- **THEN** the workspace fails to build — the gap class is a compile
  error, never a silent drop

### Requirement: Ordering constraints are guards, the sequence is a scheduler choice

Every true dependency between passes SHALL be a guard over the observed
census (design D4/D9): companions precede their object, the object
precedes its edges, teardown exactly reverses, sever precedes rewire,
and unbind precedes unplug. The model additionally carries the
switch-port live-read guard — a port wires only over a dpmac whose
occupancy is re-sampled driver-free at fire time (design D9; ORCH-I2) —
and its engine landing is named, not yet shipped: ROADMAP #11 plus the
kernel refresh (the dpsw-typestate deferred reachability clause, bead
`dpaa2-controlplane-dbf.19` / witness V-DPSW-5). The `main.rs` pass
order remains a scheduler optimization; removing it may cost loops,
never correctness.

#### Scenario: The model's live-read never wires the handover window

- **WHEN** the census snapshot reads a dpmac driver-free but the kernel
  has since bound it
- **THEN** the model's live-read ahead of the wire verb refuses the
  pass this loop and the next observation re-judges — checked in the
  Quint model (ORCH-I2); the engine implementation lands with ROADMAP
  #11 and the kernel refresh

### Requirement: The dpdmux typestates are structurally isomorphic to the model

`dpaa2-api` SHALL carry `families/dpdmux.rs` structurally isomorphic to
`families/dpdmux.qnt` (ADR-0002): the steering-owner/method matrix as a
compile-time law (a config whose owner cannot operate its method is
unconstructible, DPDMUX-I1), every cfg field except `default_if`
immutable after create (DPDMUX-I4 — drift refuses, never repairs), and
the census judgment on the observable cfg signature. The family SHALL
expose no runtime-operation surface through the restool executor
(DPDMUX-I2).

#### Scenario: The wrong pairing does not typecheck

- **WHEN** a library consumer attempts to construct a kernel-steered
  demux config with method CUSTOM
- **THEN** the program is rejected at compile time — the matrix law is
  carried by types, not a runtime check

#### Scenario: Immutable drift refuses

- **WHEN** observation reads a dpdmux whose immutable cfg differs from
  intent
- **THEN** the plan is a typed refusal naming destroy-and-recreate as
  the only repair — no in-place mutation is planned

### Requirement: The dpdmux edge rows carry their reification policy

The connection surface SHALL fill the two ADR-0022 dpdmux rows:
`dpdmux.N.0 ↔ dpmac` (uplink — dpmac only, port 0 only) and
`dpni ↔ dpdmux.N.M` (downlink — dpni only). The downlink SHALL be
destroy-only by type: no disconnect exists for the edge kind
(V-DPDMUX-2 final; ADR-0009 `legalPorts` stays ahead of the firmware).
The uplink SHALL be severed-witness: its dpmac disconnect is clean
(V-DPDMUX-3 rev 1).

#### Scenario: The illegal connect is refused before the firmware sees it

- **WHEN** a plan would wire a dpni to a dpdmux uplink, or any
  non-dpmac object to interface 0
- **THEN** the plan is a typed refusal — the un-undoable pairing the
  firmware would accept is never issued

#### Scenario: Downlink teardown is the endpoint's destruction

- **WHEN** intent removes a consumer from a shared-uplink
- **THEN** the plan destroys the consumer-facing object, never issues a
  disconnect on the downlink edge, and names the disruption class

### Requirement: The shared-uplink plan surface converges the construct

The plan surface SHALL converge a shared-uplink intent level-triggered:
create the demux (with companion dpmcp in its own container), wire the
dpmac uplink, wire each consumer downlink through the lifted end-census
seam, and read back typed. The engine's ensure pass and the dry-run
render SHALL both consume this typed plan — the recipe order is stated
once, on the plan surface, never re-spelled shell-side (the dpsw-review
M1 class). Exit-code truth gaps SHALL converge by read-back only
(DPDMUX-I7): a destroy that exits 0 in a child container is believed
only when the object is gone.

#### Scenario: Idempotent re-run plans nothing

- **WHEN** ensure runs twice over a converged shared-uplink
- **THEN** the second run plans no action — the census judges the
  observed cfg signature equal to intent

### Requirement: The wire disruption class and end-census live on the api plan surface

The wire plan SHALL carry its own disruption class — `WirePlan` exposes
the class the dry-run renders and the gate enforces — and the link
end-census judgment (the same-container two-rows multiset law, the
root-deficit-creates policy) SHALL live in `dpaa2-api` beside
`plan_wire`, consumed by both the engine and the render paths. No shell
component SHALL re-derive either judgment inline (bead
`dpaa2-controlplane-ckx`; the dpdmux rows land table-driven on this
seam).

#### Scenario: Dry-run and gate agree by construction

- **WHEN** dry-run renders a wire action's class and the engine gates
  the same plan
- **THEN** both read the one class the plan value carries — no
  hardcoded class per render arm exists to drift

### Requirement: Row resolution goes through one composite-key ladder

Every engine pass that re-associates an observed board row with a planned
construct — link ends, population peers, switch and demux peers, root fabric
dpnis, tenant containers — SHALL resolve through the single ADR-0015 ladder
surface, never through a pass-local label lookup. The ladder SHALL evaluate the
composite identity key in precedence order — structural anchor or wired peer,
then container, then label, then config read-back — and SHALL claim rows
injectively within a run: no two planned constructs resolve to one observed
row, and no observed row satisfies two claims.

#### Scenario: Two same-label wire-owner rows pair to their own edges

- **WHEN** a software fabric gives its forwarder two wire-owner dpnis in one
  container, both carrying the fabric name as label, and a prior run wired
  each to its own member
- **THEN** re-resolution pairs each row to the edge whose member end it is
  observed wired to, every pass re-runs clean, and the second run plans nothing

#### Scenario: Unwired collision rows assign injectively

- **WHEN** the same two wire-owner rows exist unwired on a fresh board
- **THEN** resolution assigns the rows to the two edges one-to-one by the
  deterministic tie-break, both members connect, and the chosen pairing is the
  pairing every later run re-derives from the observed wires

### Requirement: Indistinguishable rows are a published fungibility contract

When the full identity key collides — rows of one construct, one container,
equal config, no wire — the reconciler SHALL treat the rows as interchangeable
and any injective assignment as correct (ADR-0010: ordinals are not identities;
a downstream consumer keyed on the ordinal of a not-yet-wired object is outside
the contract). The first connect SHALL promote the chosen pairing into the
observable anchor that every later run resolves by.

#### Scenario: A swap of unwired equals is not drift

- **WHEN** two unwired, config-equal rows of one construct would be assigned in
  either order
- **THEN** both assignments converge to boards that differ in no observable
  judged by any pass, and neither ordering produces a plan on re-run

### Requirement: Ambiguity the board cannot resolve is refused, not picked

Where the identity key still collides and the rows are not interchangeable —
duplicate-label tenant containers, duplicate-label dpsw or dpdmux rows, or
collision rows whose config read-back differs — resolution SHALL return a typed
ambiguity refusal naming the colliding rows, and the pass SHALL act on nothing
it could misattribute. Silent first-match and order-dependent picks SHALL NOT
exist in any resolution site.

#### Scenario: A duplicate-label container refuses coherently

- **WHEN** the board carries two child containers with one tenant label
- **THEN** every pass that resolves that tenant returns the same ambiguity
  refusal naming both container ids, and no pass places, links, or prunes
  through either candidate
