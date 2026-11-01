# ADR-0023: Orchestration is a guarded-action convergence model with observed capacity

Status: accepted

## Context

The reconciler is layered: pure per-family plans (ADR-0018) under
per-family formal models (ADR-0002, ADR-0019), executed by an imperative
shell that sequences idempotent passes under level-triggered
re-observation (ADR-0008). The layer that sequences the passes has no
formal account of itself: pass coverage over the compiled construct
vocabulary is unchecked (a family the compiler emits and no pass consumes
is dropped silently), ordering constraints live in comment prose, and the
board's finite budgets (per-container object pools, the dpsw FDB table,
dpio seats, portal counts) are counted ad hoc with no admission judgment,
so an unsatisfiable intent surfaces as a mid-convergence errno rather
than a typed refusal. The gap class is proven by occurrence: the
dpsw-typestate change delivered a complete plan surface whose executor
did not exist, and no gate could notice
(openspec change `dpsw-typestate`; bead `dpaa2-controlplane-dbf.19`).

Candidate formalisms for the layer: Petri nets (places/tokens/
transitions), a dedicated Petri-net toolchain, lattice/monotone
fixed-point semantics, hierarchical state machines, and guarded-action
systems (the UNITY/TLA tradition Quint natively expresses). The decisive
observations: the engine's gates are mostly *persistent predicates* over
the observed census (a converged companion is not consumed by the pass
that reads it), which bends token semantics into read-arc workarounds;
the genuinely token-like facts are the finite budgets, which hardware
re-reports on every observation; destroy is not monotone, which bends the
lattice framing; and the execution is serialized by design, which leaves
true concurrency semantics unexercised.

Prior art for the shape: Kubernetes (per-kind reconcilers; scheduling as
requests-vs-allocatable admission), Linux DRM atomic modeset (check
admits the whole desired state against finite hardware before commit)
and `-EPROBE_DEFER` (level-triggered retry on missing dependencies), and
real-time admission tests (schedulability refused before runtime). None
carries a checked formal model into its implementation, and all persist
scheduler state; this system refuses persisted state and already owns a
model-to-twin pipeline. The precedents also bound what they can teach.
Kubernetes is open-world — resource kinds register at runtime, so a
resource whose controller is absent sits silently unreconciled, and the
ecosystem detects it late by convention (readiness conditions, GitOps
health timeouts); this control plane is closed-world, with the family
vocabulary a compile-time sum type, so the silent-drop class is
preventable rather than detectable. On capacity, the Kubernetes
scheduler judges gross draw (a pod needing capacity a terminating pod
will free waits Pending until the free is observed); net admission
exists only as priority preemption, a deliberately scoped late
addition; and the kubelet re-validates admission at bind, catching
stale scheduler views at the point of use.

## Decision

The orchestration layer is modeled as a **guarded-action convergence
system in Quint**: actions are the engine's passes, state is the observed
census plus the compiled plan, guards are the facts a pass needs, and
convergence is the fixed point of nondeterministic fair scheduling.
Quint is the sole carrier; Petri-net vocabulary ("gates", "no dead
transition") is retained as explanatory reading only, and dedicated
Petri-net tooling is rejected.

Guards have exactly two kinds:

1. **Convergence predicates** — persistent facts read from observation,
   drawn from two sources: the MC identity census (existence, signature,
   wiring) and the fsl-mc **bus read-back** of driver occupancy — which
   driver, if any, holds an object.
2. **Capacity counts** — finite budgets read from a typed **capacity
   face** of the census, re-derived from observation on every loop and
   never ledgered between loops (ADR-0008's no-persisted-state law is
   unchanged; the board is the only database).

Driver occupancy is a third predicate *source*, not a third guard kind:
it reports whether a dpmac reads back driver-free, held by the
standalone `fsl_dpaa2_mac` driver, or taken by `fsl_dpaa2_switch`. Its
motivating hazard is the dpmac **handover window**: wiring a switch port
over a dpmac still held by the standalone mac driver can fire a
vendor-kernel use-after-free (docs/upstream/phylink-dpni-churn-crash.md),
so a switch port is wired only while its target dpmac reads back
driver-free, or after an explicit unbind settles.

Guards additionally carry an **evaluation discipline, derived from
authority alignment** rather than listed per hazard. A guard is
**census-read** — answered from the loop's census snapshot — when its
observing authority is also the verb's executing authority: the
executor re-validates the fact atomically at dispatch (the MC refuses a
verb against a vanished object or a drained pool), so a stale guard
costs one refused verb, repaired by the next loop. A guard is
**live-read** — re-sampled immediately before the dependent verb fires
— when its observing authority differs from the executing authority,
because no atomic backstop then exists and the time-of-check-to-time-
of-use (TOCTOU) window is unrecoverable damage rather than a wasted
verb. Bus-sourced predicates gating MC-executed verbs are
cross-authority and hence live-read; driver occupancy is the one such
guard. All capacity counts are census-read — the firmware enforces the
real budget at dispatch.

**Admission is check-without-reservation and judges the gross draw.**
No reservation exists between admission and dispatch: MC verbs are
individually atomic with no multi-verb transaction, and the concurrent
writers that matter (kernel drivers, firmware) are beyond any userspace
exclusion, so scratch reservation state in any host is rejected as a
ledger with a scope problem. The correctness claim is conditional — an
admitted plan converges while the environment holds still; otherwise
the next loop re-judges — and the model carries an **environment
action** that perturbs census and budgets between passes so the claim
is checked against interference. The draw basis is the **pending
creates** — the create verbs the run would dispatch, as the family
passes' own convergence reads judge them (the model's `pending`
multiset): an already-converged object draws nothing, so admission
admits the fixpoint its own convergence produced and a partially
converged plan re-prices only its remainder. The draw stays gross over
frees: frees the plan itself would produce do not count, so a rebuild
against an exhausted budget refuses and resolves as two converge runs.
Net admission is a revisit trigger (the Kubernetes precedent: gross
scheduling, net only as scoped preemption).

**Mid-run overcommit disposition is a planning-time choice; the default
is rollback.** An admitted plan can still **overcommit** a budget
mid-run: lockless admission (check-without-reservation) and the
concurrent writers that matter (kernel drivers, firmware) jointly exceed
a budget between admission and a verb, discovered at dispatch. The
admission-time concept stays **headroom refusal**; overcommit is its
mid-run counterpart, and other mid-run verb failures (MC error, bind
failure) leave the same partial board. The engine never knowingly leaves
the board partial and defers to operator hand-cleanup. The run records
every successful actuation's **observed** result (assigned name,
container, bind state) in a run-scoped journal — in-memory, dying with
the run, recorded through a decorator on the backend traits; it reserves
nothing and outlives nothing, so ADR-0008's rejection of persisted
ledgers and of reservation state is unchanged. On a mid-run failure the
run compensates by default: the journal is unwalked in reverse order
through a compile-checked total reversal table over the actuation
vocabulary (the total-dispatch idiom), honoring the same ordering guards
in reverse (unbind precedes destroy). Rows are reversible or
irreversible; an irreversible actuation (grow-only root population,
ADR-0020; dpio seats, ADR-0003 §7) reports a typed reboot-named residue
rather than pretending reversal.

The disposition is a `#[non_exhaustive]` mid-run failure-policy enum at
the `dpaa2-api` execution seam — `Rollback` (the default) or `Abort`
(stop, keep the executed prefix, the next loop re-judges); `Continue`
(skip the failed verb and its guard-dependents, converge the rest
through the loop) is the named deferred variant. The policy is uniform
over the mid-run verb failure classes: no per-class branching, no in-run
retry. The borrowed word carries a caveat (stated wherever rollback is
documented): rollback unwinds **this run's observed actuations**, never a
prior configuration generation — the JunOS `rollback <n>` reading does
not apply. Scope: mid-run compensation only — the same-run rebuild
refusal (pool-objects design D12) is unaffected. The implementing change
carries the journal seam, the reversal table, the unwalk executor, the
model's compensation action, the re-proof of stable refusal under
compensation side effects, and the board suite for compensation under
kernel probing (change `plan-rollback`, bead `dpaa2-controlplane-axq`).
That suite's machinery is board-proven; its live mid-run overcommit
witness is deferred to a second portal transport (ADR-0024).

**The model's state is the census schema** (interface projection):
per-construct status, edge status, dpmac driver occupancy, budget
counts, and pending plan multisets, parametric over the family table —
a new family is a table row, never model rework. Family internals are
trusted as atomic verdicts carried by their own models and twins
(assume-guarantee layering); composition is validated by the MBT twins
replaying frozen traces against the one Rust implementation. A guard
may only need what the census shows: growing the model means growing
the census first.

The modeled obligations are:

- **Completeness (no dead family):** every construct family the compiler
  can emit has an enabled-or-converged executor transition from every
  reachable state, or a typed refusal. The Rust twin is a
  compile-checked **total dispatch** over the construct families (a
  visitor-shaped trait without default implementations or an exhaustive
  match; a runtime map is refused because a missing insertion
  compiles). A family's row is `Execute` — the pass that consumes it —
  or `Unimplemented` — a whole-intent typed refusal, dispatched before
  any verb, that names its retirement trigger (the change that ships
  the pass). Completeness forbids silence, never unimplementedness;
  dpseci is the first `Unimplemented` row.
- **Order as guards:** every true dependency is a guard (companions
  precede their object, an object precedes its edges, teardown exactly
  reverses, sever precedes rewire, unbind precedes unplug, and a switch
  port is wired only over a driver-free dpmac). The shell's pass
  sequence is a scheduler choice, never a correctness carrier. The Quint
  guarded-action model SHALL carry the driver-occupancy guard, and this
  obligation SHALL check the dpmac handover example: sever and wire are
  ordered so the port never passes through a standalone-mac-held state
  into the `fsl_dpaa2_switch` take-over (the hazard of
  docs/upstream/phylink-dpni-churn-crash.md and the dpsw-typestate
  system-integration deferred reachability clause).
- **Bounded convergence:** from any reachable board state, under
  eventual environment quiescence, the loop reaches its fixed point
  within the ladder's bounded-eventually discipline, and refusals are
  stable across iterations.
- **Quiescence (no churn):** at the fixed point no pass is enabled, and
  an enabled pass implies observable drift — no verb fires whose effect
  leaves the final census unchanged.
- **Admission:** an intent whose derived gross draw exceeds observed
  headroom is refused at planning time, named in operator data terms;
  admission never substitutes for re-observation as the dispatch truth.

Confluence — the final census is independent of scheduler order wherever
guards do not force one — is stated in the model; its check is bounded
and pairwise, with full treatment deferred behind a revisit trigger.

**A read-only preview completes on any board; converge asserts the
interlock** (bead `dpaa2-controlplane-eim`). A planned demux or switch
edge consumes a peer — the consumer's container or root dpni — that an
earlier pass of the same invocation creates. Each such edge moves through
three states: UNRESOLVED (the peer is absent from the board), RESOLVABLE
(an earlier pass created and observed the peer), and CONVERGED (the edge
is connected; a re-run plans nothing).

```mermaid
stateDiagram-v2
    [*] --> UNRESOLVED: peer absent
    [*] --> RESOLVABLE: peer observed
    [*] --> CONVERGED: edge observed connected
    UNRESOLVED --> RESOLVABLE: creator pass creates and observes the peer
    RESOLVABLE --> CONVERGED: consuming pass connects the edge
    note right of UNRESOLVED
        preview: no transition fires, the row renders as a pending verdict
        converge: unreachable at the consuming pass, else the interlock error
    end note
```

The two modes differ only in which transitions fire. The preview (the
read-only dry run) fires none, so UNRESOLVED is a legitimate preview
state: the preview completes on any board, a fresh one included, and
surfaces each unresolved edge as a per-row pending verdict
(`engine::Pending { waits_on, interlock }`, carried by
`engine::DemuxVerdict::Pending(Pending)`), never as an error. Converge
fires every transition in pass order — creation precedes consumption
within one invocation — so UNRESOLVED at a consuming pass names a creator
defect, never a wait, and converge raises the row's interlock error
loudly before any verb of that pass. The interlock is that edge's
order-as-guards guard; pass order is what makes it hold, and the error is
what keeps a creator defect unmaskable. The orchestration model pins both
faces on the switch-port edge (ADR-0002): `previewPendingTest` (the
preview projection waits on the dpsw peer and fires nothing),
`convergeConsumesResolvedTest` (the consuming wire is enabled only after
its peer converges), and `earlyConsumerRefusedTest` (a consumer ahead of
its creator is refused by the guard, the model's form of the interlock).

The two edge families satisfy the same law at different sites. The demux
planner resolves peers at plan time, so its preview carries the pending
rows. The switch planner defers peer resolution to dispatch
(`resolve_switch_peer -> Result<Result<ObjectRef, Pending>, Error>`, the
single origin of the shared pending shape), so its preview completes
already and its interlock error lives at converge dispatch. The demux edge
is family-internal under the assume-guarantee layering, so the model does
not carry it; its two faces are pinned by the Rust tests
`a_fresh_board_prices_the_pending_demux_on_the_bp_row` and
`converging_demuxes_without_the_creator_passes_errs_loud`.

The normative preview row forms are:

- an unresolved edge: `[hitless] <family> <name> waits on <family> <name>`
  (for example `waits on dpni up0`, `waits on dprc edge`);
- a root-fabric dpni the links pass would create for a consumer:
  `[disruptive] dpni <name> pending create (root fabric consumer)`, one
  row per pending creation
  (`dpaa2_api::plan::connect::LinkDryRunAction::CreateRootFabricDpni`),
  in the Connect class the links headline already carries.

Pending rows never change admission: a pending demux is priced on its
budget rows exactly as a judged one (V-DPDMUX-3 rev 1).

## Consequences

- Adding a family to the control plane requires adding its model rows
  and its executor pass; omission is a compile failure and a red
  invariant, not a latent board finding.
- Budget vocabulary grows monotonically: a budget joins the capacity
  face only with the change that proves its observation on the board;
  initial rows are the per-container pools and the dpsw FDB budget.
- The existing pool grow/shrink passes are not re-derived onto the
  capacity face by this decision; any such migration is its own change.
- An `Execute` row with a budgeted `DrawKind` obliges a pending source
  in `plan_admission`, and a draw-bearing trace is frozen with it — so a
  budget family whose pending count the engine never inserts cannot draw
  zero and admit silently.
- Dispatch stays serialized. Revisit triggers: concurrent MC-portal
  scheduling becoming real (mc-portal backend work and beyond)
  re-evaluates true concurrency semantics, including whether the
  Petri-net reading earns tooling; confluence checking cost forcing a
  weaker claim re-opens the obligation's scope.
- A mid-run overcommit after admission is compensated from the run
  journal by default; what cannot be compensated is reported as
  reboot-named residue, never discovered later. The journal seam,
  reversal table, unwalk executor, and the `#[non_exhaustive]` mid-run
  failure-policy enum land in change `plan-rollback` (bead
  `dpaa2-controlplane-axq`); absent that change, a mid-run overcommit
  surfaces as the pass's typed refusal and the next loop re-judges the
  remainder.
- The overcommit bound is census-scoped: admission re-judges a drain
  only where the capacity face can see it, and the face's pool rows read
  the per-container object census, not the MC-global hardware pools
  (`dprc show mc.global --resources`: bp, channels, portals) that create
  verbs draw against. A drain of the hardware ledger alone — concurrent
  creates in another container (suite V-ROLLBACK-1; the V-TRAF-1
  unrepresented-consumer class) — is invisible to re-admission, so the
  one-rollback-per-drain consequence of the restated ORCH-I3 is
  unenforced for that vector and re-apply can oscillate. The resolution
  lands in change `plan-rollback` (bead `dpaa2-controlplane-0rg` records
  the finding): the MC-global pools join the capacity face as their own
  budget rows under the monotonic-growth rule above — bp first, proven
  by ADR-0011's observation that a dpbp create refuses exactly at the bp
  free count and bp moves symmetrically to the object; dpcon joins under
  the same rule as the `swpch.2wq` row, one unit per create at the fixed
  two-priority operand (V-DPCON-2) — with pending
  creates judged against the global rows while the census rows keep
  judging draws.
- The dpsw-typestate reachability-traffic witness is deferred to the
  driver-occupancy ordering guard plus the kernel refresh from the
  porting effort; its revisit trigger is both landing (the deferred
  reachability clause in the dpsw-typestate system-integration delta;
  bead `dpaa2-controlplane-dbf.19`).

## References

- openspec change `resource-aware-orchestration` (proposal, design)
- openspec change `dpsw-typestate` (the occurrence that proved the gap
  class; bead `dpaa2-controlplane-dbf.19`)
- bead `dpaa2-controlplane-eim` (the preview/converge dual-mode law)
- ADR-0002 (Quint first), ADR-0008 (level-triggered, no persisted
  state), ADR-0018 (sans-io shell/plan split), ADR-0019 (family model
  patterns), ADR-0003 §7 (grow-only dpio seats), ADR-0024 (the mid-run
  overcommit witness deferred to a second portal transport)
- docs/upstream/phylink-dpni-churn-crash.md (the dpmac handover-window
  use-after-free the driver-occupancy guard refuses)
