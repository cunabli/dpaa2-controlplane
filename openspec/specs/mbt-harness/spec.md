# mbt-harness Specification

## Purpose
Turn the formal models into board evidence: the `dpaa2-verify` crate
binds each model action to its restool command and each observable to
read-back state through one shared adapter, generates reviewable batch
suites with expectations inline, drives operator-launched online sessions,
replays frozen ITF traces in `cargo test`, and enforces the port safety
envelope at generation and execution — so every typestate contract is
board-confirmed, on a recovery guarantee verified first, before any
mutating suite runs.
## Requirements
### Requirement: One shared adapter binds model, restool, and observed state
The `dpaa2-verify` crate SHALL provide a single adapter mapping each
model action to its restool command and each model observable to board
state obtained by read-back. Exit status SHALL NOT be used as an
observation of resulting state.

#### Scenario: Observation is read-back, not exit status
- **WHEN** a suite step's command returns exit 0 but the read-back
  differs from the model's expected state (or returns nonzero with the
  expected state present)
- **THEN** the diff reports the read-back result as the observation and
  the exit status only as auxiliary evidence

### Requirement: Batch suites are reviewable scripts with expectations inline
The batch-suite generator SHALL consume Quint simulator traces and emit
scripts in which every restool command is visible, the model's expected
outcome sits as a comment beside each step, the pinned reference pair
(MC 10.39.0 + Linux 6.6.52) is asserted before any action, and results
are captured to files for offline diffing.

#### Scenario: A generated suite is auditable before it runs
- **WHEN** the operator reviews an emitted suite
- **THEN** every board-touching command and its expected post-state are
  readable in the file, and the script refuses to proceed on a
  reference-pair mismatch

#### Scenario: Suites execute serially and return files
- **WHEN** the operator runs the board program
- **THEN** suites run one at a time in their declared order and each
  produces a result file the harness diffs offline against the model's
  expected states

### Requirement: The port safety envelope is enforced at generation and execution
The harness SHALL encode the ADR-0003 port matrix and traffic classes
as data, refuse to emit or execute any step whose declared traffic
class exceeds what its named ports allow, and make dpmac.3,
dpmac.17, and dpni.0 unreferenceable in any scenario class.

#### Scenario: A forbidden port never reaches a script
- **WHEN** a trace or scenario names dpmac.3, dpmac.17, or dpni.0
- **THEN** generation fails with the violation named, and the execution
  wrapper independently refuses such a step if one appears in a script

#### Scenario: Class must match ports
- **WHEN** a trace declared object-lifecycle-only names dpmac.7 or
  dpmac.9, or an unflagged run declares link-signaling or
  traffic-bearing class
- **THEN** the harness refuses it

### Requirement: Mutating suites are gated on the verified recovery guarantee
The harness SHALL treat the recovery guarantee — a reboot restores the
DPL baseline — as unverified until a recovery-verification run has
passed, and SHALL refuse to emit mutating suites while it is
unverified. The recovery verification itself SHALL mutate only a
scratch-DPRC set that the reboot is expected to erase.

#### Scenario: Recovery check runs first
- **WHEN** the board program begins
- **THEN** the first suite captures pre-state, applies the scratch
  mutation set, has the operator reboot, and diffs post-boot state
  against the DPL baseline; only a clean diff marks the guarantee
  verified

#### Scenario: Root-container teardown stays gated
- **WHEN** a scenario destroys a root-container resident (dprtc.0)
- **THEN** it is emitted only after the recovery guarantee is verified
  and runs under per-step operator confirmation

### Requirement: The online driver is operator-launched and supervised
The crate SHALL provide an online-MBT driver the operator starts, with
step, pause, and abort controls, a full transcript of every action and
observation, and per-step confirmation while a family is in learning
mode; promotion to per-block execution follows a family's model
surviving a complete batch suite and is recorded in the owning change.

#### Scenario: Per-step confirmation in learning mode
- **WHEN** the driver runs a family that has not survived a full batch
  suite, or any root-container-resident scenario regardless of
  promotion
- **THEN** each action requires explicit operator confirmation before
  it executes, and the transcript records the action, the observation,
  and the model's expectation

### Requirement: The frozen-trace rung reaches every board-verified dpni refusal face
The ITF parser SHALL decode the full `RawEscape` vocabulary
(`HasReplication` included), and the frozen corpus SHALL carry: a
McClearedFlags create/read-back scenario (projection strips both cleared
escapes), a queue-envelope RefusedTrace twin for the guu.4a intent arm
(`QueueEnvelopeExceeded`), and the `UnpricedDataplane` refusal run. The
parser arm SHALL land before any trace that carries its tag is frozen.
(Review synthesis row 6.)

#### Scenario: A regenerated cleared-escape trace decodes
- **WHEN** `model:freeze-dpni` emits a trace whose option mask carries
  `HasReplication`
- **THEN** the replay decodes it and asserts the projection strips the
  MC-cleared bits, rather than failing at decode

#### Scenario: The intent-side envelope fence is replayed
- **WHEN** the frozen intent corpus is replayed
- **THEN** at least one trace drives the `QueueEnvelopeExceeded` decoder
  arm end-to-end

### Requirement: Online discovery sessions target containment semantics
The online driver SHALL run this change's discovery sessions — the roadmap's
first online-MBT discovery target — against containment/pool semantics on
scratch containers: the DPRC-I1 pool boundary, teardown liveness (DPRC-I9)
under reconciler-generated plans, and the restool-reachable remainder of the
lock face (DPRC-I11). Sessions run under the existing operator-supervised
safety envelope; a model/board divergence amends the model and
`docs/baseline/dprc.md` in the same change.

#### Scenario: Pool boundary session
- **WHEN** a session allocates from a container whose local pool is exhausted while a sibling has surplus
- **THEN** the observed refusal is local (-ENXIO shape) and the trace confirms allocation never crossed the container boundary (DPRC-I1)

#### Scenario: Divergence feeds back
- **WHEN** an observed outcome contradicts the model's predicted transition
- **THEN** the session halts that face, the model and baseline are amended, and the corrected prediction is re-verified before the invariant's disposition advances

#### Scenario: Deferred faces are recorded, not probed
- **WHEN** a session plan would require the child's own portal (I11 unlock face, OBJ_CREATE gate) or the unreachable DPRC-I8 batch-scan ordering
- **THEN** the portal faces are emitted as deferral rows pointing at tile #10 and DPRC-I8 rides bead dpaa2-controlplane-5y7 / tile #10 (`mc-portal-backend`), the `pool-objects` (#6) DPL-child window having closed NOT FIRED (bead dpaa2-controlplane-960.13) — and no probe is attempted


### Requirement: Suite generation renders the dpni option walks from the model
The `dpaa2-verify` batch-suite generator SHALL render dpni suites from
the model's create actions: option-profile creation walks (PMD and
kernel profiles created and read back), sizing-field walks for the
unknown-register probes (`num_cgs`, `num_opr`, `dist_key_size`), the
`HAS_REPLICATION` (0x4000) accept/reject probe, and the unread-flag
probes (`TX_FRM_RELEASE`, `HAS_POLICING`, `SHARED_CONGESTION`), each
with expectations inline and read-back as the only observation.
Suites SHALL be scratch-first and self-cleaning inside the safety
envelope, asserting the reference pair before running.

#### Scenario: A probe refusal is an answer
- **WHEN** the MC refuses a probe step (e.g. rejects 0x4000)
- **THEN** the suite records the refusal as the observed verdict and
  continues cleanup; the run is not marked failed by the refusal itself

### Requirement: dpni enters per-step learning mode for one online session
The online driver SHALL run dpni in per-step learning mode for one
operator-supervised session targeting the restool-reachable
unknown-register items, under the existing envelope; frozen ITF traces
from the session SHALL replay in `cargo test` as the family's
conformance twins.

#### Scenario: Learning-mode divergence feeds the model
- **WHEN** an online step observes behavior diverging from the model
- **THEN** the divergence is recorded against the model and the baseline
  amendment queue, not patched in the harness

### Requirement: Suite generation renders the pool walks from the model
The `dpaa2-verify` batch-suite generator SHALL render pool suites from
the model's actions: census/ceiling walks (create to the floor, the
refusal at zero free, every destroy returning its unit — the DPBP-I7
shape), free/drain observation walks (DPBP-I3/DPCON-I5's Linux-side
free path, observed through the kernel face rather than driven),
convergence walks (deficit grow, surplus shrink through free
individuals, prune of undeclared objects, idempotence re-run), and the
dpio seat/priority probes (DPIO-I3's kernel half). Suites SHALL be
scratch-first and self-cleaning inside the ADR-0003 envelope, asserting
the reference pair before running, and frozen ITF traces SHALL replay
in `cargo test` as the families' conformance twins.

#### Scenario: The ceiling walk predicts the refusal to the object
- **WHEN** the suite creates a pool family toward its census-predicted
  floor
- **THEN** the first refused create is exactly the one the census
  predicted, and cleanup returns every created unit

#### Scenario: A refusal is an answer
- **WHEN** the MC or kernel refuses a probe step
- **THEN** the suite records the refusal as the observed verdict and
  continues cleanup; the run is not failed by the refusal itself

### Requirement: Kernel-face coverage runs at root scope with a gated DPL-child escape
Suites needing a kernel consumer SHALL use the proven root-container
dpaa2-eth bind. The DPL-defined-child mechanism (a boot-configuration
edit touching the ADR-0003 recovery baseline) SHALL NOT run unless a
COVERAGE row routed to this change is demonstrated unreachable at root
scope; taking it is a separately gated task naming the invariant (bead
dpaa2-controlplane-5y7), operator-approved before the first boot-config
write.

#### Scenario: Root scope exhausts before the escape fires
- **WHEN** a routed invariant's suite can express its faces through
  root-bind walks
- **THEN** the suite lands at root scope and the DPL-child task stays
  untaken

#### Scenario: The escape is loud, not silent
- **WHEN** a routed invariant proves unreachable at root scope
- **THEN** the change records the blocked invariant by name and the
  DPL-child task is proposed for operator approval rather than
  narrowing coverage silently

### Requirement: Conformance twins bind the dpmac typestates to the model

`dpaa2-verify` SHALL carry MBT twins for the dpmac surface: frozen-
trace replay of the arbitration transitions and the dpni–dpmac edge
teardown law against the Rust types, and property twins for the
vocabulary and MAC-relation judgments. The twins SHALL quantify over
the shared model/Rust shape (ADR-0002 isomorphism), not over rendered
strings.

#### Scenario: The edge-law trace replays through the Rust surface

- **WHEN** the frozen sever-then-unbind trace replays against
  `dpaa2-api`
- **THEN** every step conforms, and the mutated trace with the order
  inverted is rejected by construction (it cannot be expressed against
  the typed surface, which the twin asserts as its negative face)

### Requirement: The board program renders Suite A and Suite B inside the envelope

Suite generation SHALL render two suites under the ADR-0003 safety
envelope and the fixed cabling roles. **Suite A** (end-to-end,
dpaa2ctl-driven in the V-DPRC-9/V-MVP-1 shape): intent anchored on
dpmac.7 converges the kernel regime; hooks read arbitration state, MAC
immutability and the inheritance positive face (dpni primary equals
dpmac burned-in after bind), attribute constancy across the cycle
(DPMAC-I3), the 28-row counter read, and the carrier; teardown runs the
typed sever-then-unbind path; a RemoteOwned leg reads the child/VFIO
arrangement. **Suite B** (V-DPMAC-2): the phantom create
(`--mac-id` with no DPC port entry) contained in a scratch child so the
object is never bus-visible (DPRC-I6) and no kernel driver can reach
it; both outcomes are recorded findings; the suite runs late in the
sitting with its own teardown and census; the root-container face is
recorded as deliberately untaken. Banked verdicts (V-LINK-2, V-LINK-4,
V-DPMAC-1) SHALL be cited, never re-run.

#### Scenario: Suite B contains the phantom

- **WHEN** Suite B issues the phantom create
- **THEN** the create targets the scratch child only, a refusal is
  recorded as the DPC-gated answer to baseline unknown #1, an
  acceptance is followed by attribute read-back and in-child destroy,
  and the closing census reads zero deltas

#### Scenario: Suite A witnesses the typed teardown

- **WHEN** Suite A tears down the converged kernel-regime port
- **THEN** the disconnect is issued while the dpni is bound, the unbind
  follows, the dpmac reads back with the standalone driver re-attached
  (no driverless interval in the read-backs), and the post-suite
  census is clean

### Requirement: Conformance twins bind the dpseci surface to the model

`dpaa2-verify` SHALL carry MBT conformance twins for the dpseci cfg and
refusal surface: frozen-trace replay of the model's create/refuse
transitions through the Rust constructors, and property twins for the
length-coupling and range judgments (every model-refused cfg is
constructor-refused, every model-accepted cfg constructs). ITF replay
SHALL be green against the Rust core.

#### Scenario: Refusals match class-for-class

- **WHEN** the frozen refusal traces replay
- **THEN** each model refusal lands on the same Rust refusal class,
  with no Rust-only or model-only refusal in the cfg surface

### Requirement: Suite A is generated inside the safety envelope

The harness SHALL generate one operator suite for the sitting: converge
a `[[crypto]]` intent on a scratch tenant, assert the child dprc and
dpseci read-backs (`info`: queues and all-2 priorities; raw GET_ATTR:
`HAS_CG` — V-DPSECI-2 rev 1), take the VFIO RemoteOwned leg, and tear
down typed with a clean census (V-DPSECI-3 rev 2). Read-only
boot-object hooks ride the same script: GET_API_VERSION (baseline
unknown #2), GET_ATTR on the kernel dpseci (unknown #3), and the boot
dpseci driver-link read. The suite SHALL be self-contained per the
operator-script standing rules, never touch the production VPP child
container, and never unbind the boot dpseci; banked verdicts
(V-LIFE-DPSECI-1 rev 2, V-DPSECI-1 rev 1) are cited, never re-run.

#### Scenario: The sitting mutates only what it created

- **WHEN** Suite A runs end to end
- **THEN** every created object lives under the scratch tenant and is
  destroyed by the suite's own spaced teardown, the boot and
  production dpsecis are only read, and the closing census is clean

### Requirement: Conformance twins bind the dpsw typestates to the model

`dpaa2-verify` SHALL carry MBT twins for the dpsw lifecycle and the two
edge kinds: property twins over the pure operators (bindability
predicate, census judgment, port-bound connects) and frozen-trace
replay of the committed ITF traces through the Rust core. Each of the
three dpsw shim verbs SHALL resolve to an accepted ioctl-policy whitelist
row — the conformance gate that keeps the kernel from refusing a command
the shim drives (`crates/dpaa2-verify/tests/ioctl_policy.rs`
`dpsw_verbs_resolve_through_the_whitelist`).

#### Scenario: Frozen traces replay green

- **WHEN** the ITF replayer runs the dpsw traces against the Rust core
- **THEN** every step's state and verb set match the model's

### Requirement: The board program settles the dpsw unknowns inside the envelope

The suite generator SHALL render the dpsw program (continuing the
V-DPSW series): a discovery sitting probing what `dpsw_reset` preserves
(DPSW-I4), the bpid-vs-object-id law with the live switch consumer
(DPSW-I5, extending DPBP-I5), and the FDB-budget question
(driver convention vs MC-enforced; `docs/baseline/dpsw.md` unknowns);
and a witness sitting for the end-to-end typed lifecycle. Suites SHALL
declare traffic class per ADR-0003, assert the reference pair before
running, and leave the banked V-DPSW-1 / V-DPSW-4 verdicts standing.

#### Scenario: A divergence feeds the model, not the harness

- **WHEN** a discovery step's read-back diverges from the model's
  prediction
- **THEN** the run records the divergence as a finding against the
  model or baseline, and no harness-side tolerance hides it

### Requirement: Board sittings carry the passive ioctl-payload capture tap

Every suite this change renders SHALL include the capture tap
(ADR-0004 §8): the restool-emitted MC command and response bytes are
recorded per step, observation-only, and committed as the
`mc-portal-backend` (#10) encode-fixture corpus beside the suite
results. The tap SHALL NOT alter the driven steps: a suite rendered
with the tap drives the identical verb sequence as one rendered
without it, and a tap failure fails loudly rather than silently
yielding an empty corpus.

#### Scenario: The tap banks fixtures without touching the run

- **WHEN** a dpsw suite executes with the capture tap
- **THEN** the step outcomes equal an untapped render's, and the
  committed corpus holds one payload record per MC-command-bearing step

#### Scenario: A dead tap is loud

- **WHEN** the tap cannot record (missing tooling or permission)
- **THEN** the suite preamble fails the sitting setup with a named
  error before any mutating step runs

### Requirement: The capture preamble names its failing link
The capture-tap preamble SHALL keep refusing loudly before any
mutating step, and its refusal SHALL name the actual failing link in
the chain — a restool spawn failure, an unreadable capture file, or a
genuinely dead tap — never fold distinct causes into one "dead tap"
message. Deliberate timing heuristics in the tap (the flush sleep)
carry a `ponytail:` marker naming the ceiling and upgrade path.

#### Scenario: A missing restool is not a dead tap
- **WHEN** the preamble's read-only self-query cannot spawn restool
- **THEN** the sitting refuses before any step with a message naming
  the spawn failure, distinct from the dead-tap refusal

### Requirement: The fake-MC budget simulation drives the overcommit path offline

The offline harness SHALL simulate a mid-run budget drain against the
fake MC: admission passes, the fake backend's budget is drained before
a create verb, and the run's policy outcome (rollback unwind or abort
refusal) is asserted against the journal's contents — observed ids,
reverse order, residue typing — with no board required.

#### Scenario: A simulated drain triggers a full unwind

- **WHEN** the fake MC drains a budget between admission and a create
  under the rollback policy
- **THEN** the harness asserts every journaled actuation is undone in
  reverse order and the fake board state equals the pre-run snapshot
  up to typed residue

#### Scenario: The abort policy is asserted side-effect-free of undo

- **WHEN** the same drain fires under the abort policy
- **THEN** the harness asserts no undo verb reached the fake MC and
  the refusal names the executed prefix

### Requirement: The fake backend carries the MC-global counter beside the census

The fake MC SHALL carry a second counter — the MC-global pool budget —
beside the census counter, create-refusal driven by the global counter
and the census counter independent (ADR-0011). The offline sim SHALL
stage the rev-3 blindness and assert it CLOSED once the global row
joins the face. The existing single-counter sim SHALL remain as the
census-visible lane.

#### Scenario: The rev-3 blindness is staged and asserted closed

- **WHEN** the fake MC drains the global bp counter while the census
  counter still shows headroom and the global row is in the face
- **THEN** the sim asserts admission refuses on the global row — the
  hardware-side drain is no longer invisible, the rev-3 blindness closed

#### Scenario: The census-visible lane is unchanged

- **WHEN** the single-counter sim drains the census counter
- **THEN** admission refuses on the census row exactly as before — the
  second counter adds a lane, it does not alter the census one

### Requirement: The board program carries the rollback row under kernel probing

The board program SHALL carry a rollback row inside the safety
envelope that drives a run toward mid-run overcommit while the kernel
probes (the DPSW-I9 race class). The rev-4 row SHALL gate on the
MC-global bp row and grep the refusal in the global-budget voice, and
SHALL follow the suite conventions (reviewable script, expectations
inline, envelope-gated). The live mid-run witness is deferred per
ADR-0024: the restool transport cannot place a drain inside the run
window.

#### Scenario: Rollback converges under a live kernel race (deferred, ADR-0024)

- **WHEN** the board row drains a budget mid-run while kernel probing
  holds the race window open
- **THEN** the unwind completes without wedging an object mid-reversal
  and the final observed census matches the pre-run census up to the
  row's declared residue
- **AND** this scenario binds only at an ADR-0024 revisit trigger; on
  the restool transport the row's machinery (precondition gate, drain
  writer, convergence under drain, teardown cascade) is board-proven
  at rev 3 and the mid-run landing is not reachable

#### Scenario: The refusal is the board's own verdict

- **WHEN** the rollback row completes
- **THEN** the recorded verdict re-derives from observed board state,
  not from the driver's expectations alone

#### Scenario: The re-run refuses in the global-budget voice (deferred, ADR-0024)

- **WHEN** the rollback row re-runs admission while the drained
  MC-global bp pool still holds (the step-1 gate having read the global
  bp row with counts derived at runtime from the dry-run global row,
  never hardcoded)
- **THEN** the run refuses at planning time in the global-budget voice
  and dispatches nothing — the step-4 grep lands on the global row, not
  the census one
- **AND** this scenario binds only at an ADR-0024 revisit trigger; the
  step-1 gate and the step-4 grep ship staged, and the planning-time
  global-row refusal is proven offline

### Requirement: Conformance twins bind the dpdmux typestates to the model

`dpaa2-verify` SHALL carry MBT twins binding `families/dpdmux.rs` to
`families/dpdmux.qnt`: the steering-owner matrix refusals, the
immutability drift refusal, the edge-row laws (downlink destroy-only,
uplink legality), and the census judgment replay against frozen traces.
The amended dpmac alphabet (the mux-fed peer variant, the scoped MAC
relation) SHALL be twin-covered too: its traces re-frozen and the
existing dpmac corpus replaying green, so the amendment is MBT-carried,
never display-face only.

#### Scenario: The dpdmux twins replay the frozen corpus

- **WHEN** the twin suite runs offline
- **THEN** every frozen dpdmux trace replays green through the Rust
  surface, and the matrix/edge refusal faces are each reached by at
  least one trace

#### Scenario: The witness-demand assertions cover the new edge kinds

- **WHEN** the connection-surface twin tests run
- **THEN** both dpdmux edge kinds carry an explicit assertion of their
  settled witness policy — the negative stated, never implied (the
  dpsw-review M15 class)

#### Scenario: The dpmac amendment does not regress the standing corpus

- **WHEN** the pre-existing dpmac frozen traces replay after the
  alphabet amendment
- **THEN** they pass unchanged, and at least one new trace exercises
  the mux-fed peer variant end to end

### Requirement: The board program settles the dpdmux unknowns inside the envelope

The board program SHALL render two sittings inside the safety envelope
(ADR-0003), both carrying the standing capture tap (ADR-0004 §8). The
discovery sitting settles: the two V-DPDMUX-2 deferred controls (the
dpmac uplink disconnect — whose verdict sets the uplink row's teardown
policy — and the downlink accept with a populated uplink, run
**cross-container** (a child-container dpni against the demux) so the
witness topology's one unproven mechanism, the cross-dprc dpdmux↔dpni
connect at the root ancestor, is settled before the witness sitting
depends on it), baseline unknown 1 (V4-CREATE pad acceptance on the
pinned 10.39), and the MC-global ledger delta across a create. Baseline unknown 2 (evb
probe-reset vs stored skip flags) is NOT a sitting probe: it is
unwitnessable on the restool transport (no owner writes the mask) and
ships as the typed conservative facet with its named ioctl-portal
trigger (design D8). Scratch children are used where
containable; kernel-bind probes run root-visible on objects the sitting
creates, never on standing topology.

Both suites SHALL pass the standing pre-sitting gates: the offline
pre-check (render the suite and converge its intents end to end against
the fake backend — any typed refusal kills the sitting, rule R1) and
the board-facts pin for every kernel-facing literal the suites
introduce (the evb netdev basenames and the driver's runtime name
checked against the pinned board-facts record, the V-ROLLBACK-1
two-sitting lesson).

#### Scenario: The discovery suite is reviewable and envelope-checked

- **WHEN** the discovery suite renders
- **THEN** it is a reviewable script with inline expectations, every
  step inside the envelope (dpmac.3 total-deny untouched), and each
  probe names the unknown or deferred control it settles

#### Scenario: The evb literals are pinned before any sitting

- **WHEN** the pre-sitting checks run
- **THEN** the offline pre-check converges the suites' intents against
  the fake backend refusal-free, and every evb netdev/driver literal
  matches the board-facts record — a mismatch kills the sitting before
  it is scheduled

#### Scenario: The uplink verdict routes to the edge-row policy

- **WHEN** the discovery sitting's uplink-disconnect probe lands a
  verdict
- **THEN** the verdict is banked under its V-suite id and the uplink
  row's teardown policy (severed-witness vs destroy-only) is set from
  it in-change — the conservative default stands if the sitting is not
  reached

### Requirement: The witness suite converges the shared-uplink structurally

The witness sitting SHALL converge one shared-uplink intent end to end:
create, dpmac.7 uplink (flagged, reachability class per the ADR-0003
matrix), one kernel dpni and one VFIO-child dpni as downlinks via the
cross-dprc machinery, evb bind observed honestly (the staging driver's
probe can return 0 after self-teardown and defers silently — "bound" is
judged from the registered netdevs, never the probe exit), idempotence,
and typed teardown. No traffic leg: the reachability deferral and its
named trigger are the dpsw-typestate ones.

#### Scenario: The witness run is structural and idempotent

- **WHEN** the witness suite runs to completion
- **THEN** the converged topology reads back typed (demux cfg,
  uplink/downlink endpoints, evb netdevs present), a second ensure
  plans nothing, and teardown leaves no residue the recovery check can
  see

### Requirement: Conformance twins bind engine row resolution to the matching relation

The harness SHALL hold engine row resolution equivalent to the matching
relation it claims to implement: for each engine pass that resolves observed
rows to planned constructs, a conformance test SHALL assert the pass's
row-to-construct pairing equals the matching relation's verdict restricted to
that pass's family and container scope — pairs, fungible assignments, and
refusals alike (house rule 6: the verdict is re-derived, never trusted from
structure). The twinned passes are the links pass, the switch pass, and the
demux pass. The offline corpus SHALL include the collision shapes — rows of one
construct sharing a label in one container, wired and unwired — so the bond is
exercised exactly where label-only resolution diverges from the ladder, and the
replay rung SHALL keep the Rust matching relation paired with the model's
verdicts as the relation grows the composite key.

#### Scenario: A pass pairing is re-derived against the relation

- **WHEN** the conformance test runs a pass over a fixture whose container
  holds two same-label rows, one wired to its member
- **THEN** the pass's resolved pairing equals the matching relation's verdict
  for that scope, row for row, and a deliberate first-label-match stub fails
  the test

#### Scenario: A refusal verdict is bound, not just a happy pairing

- **WHEN** the fixture carries two same-label rows the policy table marks
  non-interchangeable
- **THEN** the pass surfaces the relation's ambiguity refusal — the twin fails
  if the pass acts where the relation refuses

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
(mc-portal-backend design D19): the observes that family's carry slice
landed run once via restool and once via the portal, both under the
capture tap, and the two typed observations are compared. Every sitting
additionally runs the root-census observation through both backends as
the standing instrument check. A family whose production path consumes
no observation records that absence in its gate evidence.

#### Scenario: Both backends observe the same family state
- **WHEN** the observe differential runs a family's carried observations
  through both backends under the tap
- **THEN** the two typed observations are equal and the result joins the
  family's gate evidence

#### Scenario: The root census is the standing instrument check
- **WHEN** any family's sitting runs the observe differential
- **THEN** the root-census observation passes through both backends and
  compares equal over the shared carried projection — the fields both
  backends observe today — with the excluded fields named in the gate
  evidence as gaps until their carry slices land, independent of the
  family under gate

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

### Requirement: A sitting is complete or it does not run
A campaign sitting for a family SHALL be scheduled only when every
offline prerequisite for all five gate signals exists — the family's
carry slice included — so one sitting yields the flip evidence whole.

#### Scenario: A missing carry slice defers the sitting
- **WHEN** a family's sitting is proposed and its carry slice has not
  landed
- **THEN** the sitting is deferred, never run partially — the gate
  template refuses a sitting that cannot produce all five signals

### Requirement: Every preflighted suite passes the vacuity lint
The vacuity lint SHALL read every rendered suite that carries a preflight,
not a named subset, and SHALL fail in both mutation directions: a preflight
that can no longer fail against the suite's own expectations is refused as
vacuous, and a suite expectation with no preflight witnessing it is refused
as unwitnessed (mc-portal-backend review finding F-E: the lint read one
suite while the board README claimed every suite). The set of suites the
lint read SHALL be observable, so a suite silently dropping out of the
lint's reach is itself a refusal.

#### Scenario: A newly rendered preflighted suite is linted without wiring
- **WHEN** suite generation renders a new batch suite that carries a
  preflight
- **THEN** the next lint run reads it with no per-suite registration, and
  the lint's recorded reach includes the new suite by name

#### Scenario: A vacuous preflight is refused
- **WHEN** an amendment leaves a suite's preflight unable to fail against
  that suite's expectations
- **THEN** the lint names the suite and the vacuous check, and exits
  non-zero

### Requirement: Banked verdicts cite durable raw evidence
Every verdict bank entry SHALL carry an archive stamp that resolves to a
durable raw record — a committed transcript or an archived capture — and
a banked verdict SHALL be re-derivable offline from the record its stamp
names (self-application rule 6: the harness re-derives the verdict it
replays). Prose documents SHALL cite banks by stable id, never by
machine-local results paths (mc-portal-backend review finding F-D: every
campaign-era bank carried `"archive": null` and two ADRs cited uncommitted
`results/` paths).

#### Scenario: An unstamped bank is refused at bank time
- **WHEN** a sitting's verdicts are banked without an archive stamp
  resolving to a durable record
- **THEN** the banking check refuses the entry, naming the bank id

#### Scenario: A banked verdict re-derives from its stamped record
- **WHEN** the stamped record of a banked verdict is replayed offline
- **THEN** the re-derived verdict equals the banked verdict, with no board
  attached

### Requirement: The tier-C board program is two sittings split by verdict class
The tier-C unknowns SHALL run as two sittings split by class, not size:
S1 carries the lifecycle faces (low novelty, no reboot, census-clean
close), S2 carries the refusal and destructive faces. S2 SHALL run only
after S1's captures are banked and the refusal-verdict logic is
re-proven offline against them — the unwitnessed status-mapping class
is isolated in one sitting with its calibration already in hand, so a
kill in S1 never costs the destructive dprtc act.

#### Scenario: S1 carries the lifecycle faces
- **WHEN** the S1 suite is rendered
- **THEN** it holds the dpci pair create with the root-ancestor connect
  and link/peer reads, the dpdcei create/read/destroy with the
  V-DPDCEI-1 probes riding, the dpdmai explicit-shape lifecycle, and
  the dpdbg create, second-create refusal, and destroy — and no reboot

#### Scenario: S2 is gated on banked S1 evidence
- **WHEN** S2 is scheduled before S1's captures are banked and the
  verdict logic is re-proven offline against them
- **THEN** the gate refuses the sitting

#### Scenario: S2 carries the refusal and destructive faces
- **WHEN** the S2 suite is rendered
- **THEN** it holds the dpaiop refusal set (create, open and
  destroy-of-nonexistent, and the token-0 get_api_version probe —
  module-linked unknown, observable either way) and the dprtc reads,
  create-refusal, and destroy

#### Scenario: The dprtc destroy is the final act before the closing reboot
- **WHEN** the S2 schedule is rendered
- **THEN** the dprtc destroy (kernel PTP unbound first) is the last
  scheduled act, the read-back confirms absence, and the closing reboot
  restores the DPL-born dprtc.0 by the verified recovery direction

#### Scenario: The dpdbg refusal face needs a clean census
- **WHEN** the S1 preflight finds a pre-existing dpdbg object in the
  census
- **THEN** the sitting refuses to run the dpdbg face — a stray object
  would alias the second-create refusal

### Requirement: Refusal-differential verdicts are refereed at the tap
A tier-C refusal-differential verdict SHALL compare at the capture-tap
level, where the raw response frame carries the true MC status below
the errno-flattening ioctl surface; the engine's inferred status is
checked against the tap, never trusted. The dpdbg second-create
refusal in S1 SHALL calibrate the inferred-status verdict logic before
S2 consumes it.

#### Scenario: The tap contradicts the inferred status
- **WHEN** a refusal's tap-witnessed MC status disagrees with the
  status the engine inferred from the errno
- **THEN** the verdict reports the mismatch as a failure of the
  inference, not a pass on the errno alone

#### Scenario: The unwitnessed status mapping banks as a finding
- **WHEN** the dpaiop create refusal is tapped
- **THEN** the observed status-to-errno mapping for MC status 0x6 is
  banked as a finding with its raw frames — the 0x8-to-ENAVAIL mapping
  is already precedented by the dead-open probe

### Requirement: Tier-C vacuity rulings precede the sittings
Each tier-C family SHALL carry a one-sentence vacuity ruling, recorded
before any sitting, naming its non-vacuous observable — so the vacuity
lint judges the suite against the ruled observable instead of killing a
correct sitting. The rulings: for dpaiop the tap-witnessed refusal IS
the family's non-vacuous observable; for dprtc and dpdbg the degenerate
singleton attribute or census read-back counts; for dpci, dpdcei, and
dpdmai the lifecycle read-backs are ordinary observables.

#### Scenario: A refusal-only family passes the lint
- **WHEN** the vacuity lint reads the S2 dpaiop suite whose only
  observables are tap-witnessed refusals
- **THEN** the lint accepts the suite under the recorded ruling instead
  of refusing it as vacuous

#### Scenario: A ruling missing before the sitting is a refusal
- **WHEN** a tier-C suite reaches preflight and its family has no
  recorded vacuity ruling
- **THEN** the sitting does not run

### Requirement: The tier-C register sweep disposes every baseline unknown
At acceptance, every tier-C baseline unknown SHALL land in exactly one
disposition: answered-by-sitting, moot-by-construction (the typed shape
makes the probe unnecessary), or trigger-anchored by a stated condition
— never by a roadmap number, since conditions outlive numbers.

#### Scenario: A shape-mooted unknown needs no probe
- **WHEN** the sweep reaches the dpci options face
- **THEN** it is disposed moot-by-construction — the options word is
  unrepresentable in the typed shape, so no sitting probes it

#### Scenario: A deferred unknown is anchored to a condition
- **WHEN** the sweep reaches an unknown no sitting in this change can
  answer, such as the dpdmai consumer-side half
- **THEN** its row states the enabling condition ("a qdma-capable
  kernel joins the reference pair", "a dpci consumer exists", "the
  debug facility is born") and cites no roadmap number
