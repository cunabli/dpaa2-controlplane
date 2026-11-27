// dpdmux family parameters (dpdmux.md, Tier B). Staging dpaa2-evb
// binds, or DPDK claims via VFIO. In the reset-on-bind class
// (DPDMUX-I3, breaking) — uniquely, a prior owner may store skip-reset
// policy (set_resetable) that a later reset honors: carried as mutable
// state in the dpdmux_lifecycle reset facet below, not a parameter here.
//
// The dpdmux_lifecycle module below grows the stub into the created-
// configured demux (dpdmux-typestate task 2.1 and design D2/D5/D6/D8): the
// steering-owner matrix as type law (DPDMUX-I1), create ≠ manage
// (DPDMUX-I2), the immutable cfg with default_if the sole mutable field
// (DPDMUX-I4), the ls-addmux vendor shape as a refusal (DPDMUX-I6), the
// observable-signature census with read-back-only convergence
// (DPDMUX-I7), and the resetable skip-mask as carried mutable state behind
// a conservative facet parameter (DPDMUX-I3).
//
// Named invariants (modeled; dispositions in models/COVERAGE.md):
//   DPDMUX-I1 dpdmux_lifecycle SteeringOwnerOperatesMethod + MatrixLaw;
//   DPDMUX-I2 dpdmux_lifecycle RestoolNeverOperates;
//   DPDMUX-I3 main.qnt DPDMUX_I3Test (reset core: object attributes only)
//     + dpdmux_lifecycle BindNeverKnownClean (the skip-mask facet: rule
//     table only);
//   DPDMUX-I4 dpdmux_lifecycle CfgImmutableButDefaultIf + DriftVerdictMapping;
//   DPDMUX-I5 main.qnt DPDMUX_I5Test;
//   DPDMUX-I6 dpdmux_lifecycle VendorRecipeUnrepresentable + vendorRecipeRefusedTest;
//   DPDMUX-I7 dpdmux_lifecycle BeliefFromReadBackOnly + judgeCensus;
//   DPDMUX-I8 core/connect.qnt legalPorts + main.qnt DPDMUX_I8Test/DPDMUX_I8NonZeroUplinkTest
//     /DPDMUX_I8DpniUplinkRefusedTest;
//   V-DPDMUX-2 downlink teardown core/connect.qnt edgeDestroyOnly (machine.qnt
//     disconnectEdgeAt) + main.qnt DPDMUX_V2DownlinkDisconnectRefusedTest
//     /DPDMUX_V2DownlinkDestroyTeardownTest;
//   V-DPDMUX-3 rev 1 uplink teardown core/connect.qnt edgeDemandsSeveredWitness
//     + main.qnt DPDMUX_V3UplinkDisconnectCleanTest.
// Apalache-marked subset (dpdmux-typestate task 2.4): DPDMUX-I8 edge legality
//   via core/invariants.qnt DPNI_I9 (legalPorts on every connection, main);
//   and the dpdmux_lifecycle stateInvariants conjunction (its own header).
module dpdmux {
  import types.* from "../core/types"

  pure val dpdmuxParams: FamilyParams = {
    creatable: true,
    placement: AnyContainer,
    singleton: false,
    pooled: false,
    resetOnBind: true,            // DPDMUX-I3, breaking
    hasKernelDriver: true,        // staging dpaa2-evb (§3)
    // Board-anchored 2026-08-23 (V-DPDMUX-1). The evb driver is
    // compiled into the reference kernel and gates its probe on the
    // object's API version alone — no configuration to get right,
    // unlike dpsw.
    hotBindAvailable: true,
    // dpdmux.N.M (§2): port 0 is the uplink (dpmac-only since MC 10.37,
    // enforced in core connect.legalPorts); 1 downlink at model scope.
    endpointPorts: 2,
    createTriggersRescan: false,
    draw: { dpmcp: 1, dpbp: 0, dpcon: 0 },  // §3 census
  }
}

// The dpdmux create-configure surface as a sum-typed state machine — the
// isomorphic twin (ADR-0002 §3, quint-is-the-spec) of the Rust typestates
// the dpdmux-typestate change grows, on the dpsw_lifecycle/dpseci_lifecycle
// idiom. The types sit here, not in `module dpdmux`, so their generic names
// do not collide with dpsw's / dpseci's in the corpus-wide params.qnt `.*`
// import.
//
// Everything below traces to docs/baseline/dpdmux.md — the create fields
// from "Option inventory: used vs available", the method/owner matrix from
// "Intent mapping" and "Kernel-side behavior" (DPDMUX-I1), the 4-verb
// restool surface from "Command surface" (DPDMUX-I2), the default_if setter
// from "Attribute mutability" (DPDMUX-I4), the ls-addmux defects from
// "Option inventory" (DPDMUX-I6), the child-destroy exit lie from
// "Silent-failure notes" (DPDMUX-I7), and the skip flags from "Attribute
// mutability" + unknown-register #2 (DPDMUX-I3).
//
// Named invariants (dispositions in models/COVERAGE.md):
//   SteeringOwnerOperatesMethod  no reachable demux has a steering owner that
//                                cannot operate its created method (DPDMUX-I1);
//   RestoolNeverOperates         every restool-executed step is create,
//                                destroy, or observe (DPDMUX-I2);
//   CfgImmutableButDefaultIf     reading back a demux against its own create
//                                cfg never judges immutable drift (DPDMUX-I4);
//   VendorRecipeUnrepresentable  no reachable demux sent custom_key_size or
//                                has a misplaced companion dpmcp (DPDMUX-I6);
//   BeliefFromReadBackOnly       what the model believes about the object
//                                comes from read-back, never an exit (DPDMUX-I7);
//   BindNeverKnownClean          under the conservative skip-mask scope a
//                                bound demux's rule state is honest-unknown
//                                (DPDMUX-I3 facet).
// Plan-level refusal twin: MuxRefusal mirrors the Rust plan refusal sum
//   (crates/dpaa2-api plan/dpdmux.rs) here, not in core/connect.qnt, because
//   its Drift face wraps this module's Refusal; judgeUplinkHeld + uplinkHeldTest.
// Apalache-marked subset (dpdmux-typestate task 2.4, checked via
//   stateInvariants at --max-steps=1): the six named state invariants above
//   plus the constant pure laws MatrixLaw (DPDMUX-I1/I2), ClassifyRefusalMapping
//   (DPDMUX-I1/I6), DriftVerdictMapping (DPDMUX-I4), and CensusJudgePoisons
//   (DPDMUX-I7 census judge) — all state-expressible over world or constants.
//
// Twin-sufficiency (dpseci-hardening convention): the pure operators
// (operates, operable, isVendorRecipeShape, classify, rulesAfterBind,
// observableSigOf, liveCfg, classifyDrift, sigCount, sigCensus, censusDelta,
// censusConverged, observedSigsOf, judgeCensus) are hand-twin-sufficient. The
// world-mutating directed runs are trace-frozen (package.json
// model:freeze-dpdmux); the pure check(...) census runs are not frozen.
module dpdmux_lifecycle {
  import dpdmux.*
  import types.* from "../core/types"

  // ---- DPDMUX-I1: the steering-owner/method matrix (baseline "Intent
  //      mapping"; dpdmux-typestate design D2) ----

  // The five methods restool parses (baseline "Option inventory" --method).
  // S_VLAN is out: neither parseable nor printable by restool, and a
  // dpdmux-typestate non-goal.
  type Method = MethodNone | MethodMac | MethodCVlan | MethodCVlanMac | MethodCustom

  // Who steers the demux at runtime. Restool is a create-only executor, so
  // as a steering owner it operates nothing (DPDMUX-I2).
  type SteeringOwner = KernelEvb | DpdkFlow | Restool

  // DPDMUX-I1 — the fixed operability matrix. kernel evb is method-gated
  // (FDB ndo's need MAC/C_VLAN_MAC, VLAN ndo's need C_VLAN; CUSTOM is not in
  // the kernel's enum); DPDK's flow API needs CUSTOM; restool operates none.
  // The kernel-evb row is the witnessed path, the DPDK row is typed but
  // unwitnessed (#10/#13 consumer rig, dpdmux-typestate design D2).
  pure def operates(owner: SteeringOwner): Set[Method] =
    match owner {
      | KernelEvb => Set(MethodNone, MethodMac, MethodCVlan, MethodCVlanMac)
      | DpdkFlow => Set(MethodCustom)
      | Restool => Set()
    }

  pure def operable(owner: SteeringOwner, method: Method): bool =
    operates(owner).contains(method)

  // ---- the create block (baseline "Option inventory"; dpdmux-typestate design D5) ----

  // VEB (BRIDGE_EN) is pinned and mem_size/max_vlan_ids ride MC defaults,
  // so the block carries only what the laws read. sendsCustomKeySize is
  // presence on the wire: restool sets the option on presence, not value,
  // and the V5 gate fires on presence (DPDMUX-I6). Every field but
  // defaultIf is create-time-immutable (DPDMUX-I4).
  type CreateCfg = {
    method: Method,            // --method (immutable)
    numIfs: int,               // --num-ifs, downlink count (immutable)
    defaultIf: int,            // --default-if 0..num_ifs (the sole runtime-mutable field)
    maxDmatEntries: int,       // --max-dmat-entries (immutable)
    maxMcGroups: int,          // --max-mc-groups (immutable)
    sendsCustomKeySize: bool,  // --custom-key-size presence (our derivation: never)
  }

  // Where the demux and its companion dpmcp land. ls-addmux creates the
  // companion in the root container even when -c targets a child
  // (ls-main:345 vs :361), the sole outlier among the ls recipes.
  type Scope = RootScope | ChildScope
  type CreateRequest = { owner: SteeringOwner, scope: Scope, companion: Scope, cfg: CreateCfg }

  // DPDMUX-I6 — the ls-addmux shape: custom_key_size always sent, companion
  // in the root container for a child-targeted demux.
  pure def isVendorRecipeShape(req: CreateRequest): bool = and {
    req.cfg.sendsCustomKeySize,
    req.scope == ChildScope,
    req.companion == RootScope,
  }

  // ---- outcomes (dpsw_lifecycle Refusal/Outcome idiom) ----

  type Refusal =
    | CustomKeySizeGate   // DPDMUX-I6: -EOPNOTSUPP below create V5 (MC 10.40); pinned 10.39
    | CompanionMisplaced  // DPDMUX-I6: companion dpmcp outside the demux's container
    | InoperableMethod    // DPDMUX-I1: the steering owner cannot operate the method
    | ImmutableDrift      // DPDMUX-I4: an immutable field differs — refused, never repaired

  type Outcome = Accepted | Refused(Refusal)

  // The shared-uplink plan refusal, sum-for-sum with the Rust MuxRefusal
  // (ADR-0002): an edge the connect table forbids (core/connect.qnt
  // legalPair/legalPorts), an uplink held by another peer, or create drift.
  type MuxRefusal =
    | IllegalEdge({ ifx: int, peer: ObjId })
    | UplinkHeld(ObjId)
    | Drift(Refusal)

  // The uplink judgment on a read-back: interface 0 observed facing a peer
  // other than the intended dpmac refuses, naming the observed peer. An
  // absent demux or a free uplink reads as None and plans a connect instead.
  // Refused, not repaired: one peer per endpoint, and the plan never
  // disconnects a foreign peer off the uplink — the uplink edge is
  // severed-witness (V-DPDMUX-3 rev 1, dpdmux-typestate design D3), not a
  // plan step here — and a dpmac is board-fixed, never destroyed to free the
  // port (DPMAC-I1).
  pure def judgeUplinkHeld(intended: ObjId, observedUplink: Option[ObjId]): Option[MuxRefusal] =
    match observedUplink {
      | Some(have) => if (have != intended) Some(UplinkHeld(have)) else None
      | None => None
    }

  // The create verdict, in the order the request fails on the board: the V5
  // gate refuses before any MC create, then the companion placement, then
  // the matrix. Create is the single writer, so an accepted demux holds the
  // matrix and the vendor-shape laws by construction.
  pure def classify(req: CreateRequest): Outcome =
    if (req.cfg.sendsCustomKeySize) Refused(CustomKeySizeGate)
    else if (req.companion != req.scope) Refused(CompanionMisplaced)
    else if (not(operable(req.owner, req.cfg.method))) Refused(InoperableMethod)
    else Accepted

  // ---- the reset facet, parameterized CONSERVATIVE (DPDMUX-I3;
  //      dpdmux-typestate design D8 unknown 2) ----

  // The resetable skip flags (baseline "Attribute mutability"); the stored
  // mask decides what a later dpdmux_reset preserves.
  type SkipFlag =
    | SkipModifyDefaultIf   // 0x01
    | SkipUnicastRules      // 0x02
    | SkipMulticastRules    // 0x04
    | SkipResetDefaultIf    // 0x08, MC 10.37+

  // The rule table state the model can claim. RulesAtCreate is the fresh
  // object's table; RulesHonestUnknown is a typed unknown — no reader
  // (dump_table) and no writer exist on the restool transport (dpdmux-typestate design D8).
  type RuleState = RulesAtCreate | RulesHonestUnknown

  // DPDMUX-I3 skip-mask scope. CONSERVATIVE default: how evb's probe-time
  // dpdmux_reset composes with a mask a prior owner stored is unproven, so a
  // bind yields honest-unknown rule state. Not witnessable on this transport
  // (dpdmux-typestate design D8): no available owner writes the mask or pre-bind rules —
  // restool has no set_resetable/rule verb and the DPDK claim path is the
  // #10/#13 rig. Revisit trigger: the ioctl portal (#10) makes
  // set_resetable/get_resetable/dump_table reachable; refine to
  // SkipMaskHonored only on that witness (ADR-0024 deferral precedent).
  type SkipMaskScope = SkipMaskUnproven | SkipMaskHonored
  pure val SKIP_MASK_SCOPE: SkipMaskScope = SkipMaskUnproven

  // Rule state after a bind-time reset. Under the conservative scope it is
  // honest-unknown whatever the mask; the honored refinement keeps rules the
  // mask spares and resets the rest.
  pure def rulesAfterBind(before: RuleState, mask: Set[SkipFlag]): RuleState =
    match SKIP_MASK_SCOPE {
      | SkipMaskUnproven => RulesHonestUnknown
      | SkipMaskHonored =>
          if (mask.contains(SkipUnicastRules) or mask.contains(SkipMulticastRules)) before
          else RulesAtCreate
    }

  // ---- the step alphabet (DPDMUX-I2) ----

  // Each step names its executor and kind. The restool verbs are create,
  // destroy, and info (baseline "Command surface": no runtime verb); every
  // runtime write belongs to a steering owner.
  type StepKind = KInit | KCreate | KDestroy | KObserve | KBind | KSetDefaultIf | KWriteSkipMask
  type Executor = ExecNone | ExecRestool | ExecSteering(SteeringOwner)
  type Step = { executor: Executor, kind: StepKind }

  pure val RESTOOL_KINDS: Set[StepKind] = Set(KCreate, KDestroy, KObserve)

  // ---- state ----

  type DemuxPhase = PhaseCreated | PhaseBound

  // A created demux: the request it was born from (immutable), the live
  // default_if, the carried skip mask, and the claimable rule state. The
  // mask's create-time value is the model's truth; no restool verb reads it.
  type DemuxData = {
    owner: SteeringOwner,
    scope: Scope,
    companion: Scope,
    cfg: CreateCfg,
    defaultIf: int,
    skipMask: Set[SkipFlag],
    rules: RuleState,
    phase: DemuxPhase,
  }

  type DemuxState = Absent | Demux(DemuxData)

  // The observable cfg signature (dpdmux-typestate design D6): the immutable fields `info`
  // prints. default_if is owner-mutable and custom_key_size is version-gated
  // (≥ V4 and CUSTOM only), so neither enters the census.
  type ObservableSig = { method: Method, numIfs: int, maxDmatEntries: int, maxMcGroups: int }

  pure def observableSigOf(cfg: CreateCfg): ObservableSig =
    { method: cfg.method, numIfs: cfg.numIfs,
      maxDmatEntries: cfg.maxDmatEntries, maxMcGroups: cfg.maxMcGroups }

  // What the model believes about the object. Only a read-back sets it; every
  // mutating step clears it, because no exit status is trusted (DPDMUX-I7).
  type Belief = BeliefUnknown | BelievedAbsent | BelievedPresent(ObservableSig)

  type Exit = ExitOk | ExitErr

  type World = {
    demux: DemuxState,
    belief: Belief,
    lastExit: Exit,
    lastOutcome: Outcome,
    lastStep: Step,
  }

  var world: World

  action init = world' = {
    demux: Absent,
    belief: BeliefUnknown,
    lastExit: ExitOk,
    lastOutcome: Accepted,
    lastStep: { executor: ExecNone, kind: KInit },
  }

  // The cfg a read-back of this demux reports: the create block with the live
  // default_if.
  pure def liveCfg(d: DemuxData): CreateCfg = d.cfg.with("defaultIf", d.defaultIf)

  // ---- DPDMUX-I4: drift verdict ----

  type DriftVerdict = NoDrift | DefaultIfMoved | ImmutableDriftSeen

  // Observed-vs-intent drift: any immutable field differing is immutable
  // drift (refused, never repaired in place — only destroy+create moves it);
  // a default_if difference alone is the owner's runtime attribute.
  pure def classifyDrift(intent: CreateCfg, observed: CreateCfg): DriftVerdict =
    if (observableSigOf(intent) != observableSigOf(observed)) ImmutableDriftSeen
    else if (intent.defaultIf != observed.defaultIf) DefaultIfMoved
    else NoDrift

  // ---- transitions ----

  // The create face (restool create): accepted only for a request classify
  // accepts, else refused by name with nothing created.
  action createAt(req: CreateRequest): bool = all {
    world.demux == Absent,
    val step = { executor: ExecRestool, kind: KCreate }
    match classify(req) {
      | Accepted =>
          world' = {
            demux: Demux({ owner: req.owner, scope: req.scope, companion: req.companion,
                           cfg: req.cfg, defaultIf: req.cfg.defaultIf, skipMask: Set(),
                           rules: RulesAtCreate, phase: PhaseCreated }),
            belief: BeliefUnknown,
            lastExit: ExitOk,
            lastOutcome: Accepted,
            lastStep: step,
          }
      | Refused(r) =>
          world' = world
            .with("lastExit", ExitErr)
            .with("lastOutcome", Refused(r))
            .with("lastStep", step)
    },
  }

  // restool destroy (DPDMUX-I7): in a child container a failed destroy prints
  // an MC error but exits 0 while the object survives (the dprc_close result
  // overwrites the destroy error). `silentFail` picks that face; in the root
  // container it has no effect. Either way the exit is ExitOk and the belief
  // is cleared — only a read-back settles the outcome.
  action destroyAt(silentFail: bool): bool =
    all { world.demux != Absent, match world.demux {
      | Absent => world' = world
      | Demux(d) =>
          world' = world
            .with("demux", if (d.scope == ChildScope and silentFail) world.demux else Absent)
            .with("belief", BeliefUnknown)
            .with("lastExit", ExitOk)
            .with("lastOutcome", Accepted)
            .with("lastStep", { executor: ExecRestool, kind: KDestroy })
    } }

  // restool info / dprc show (DPDMUX-I7): the only step that sets belief.
  action readBack: bool = world' = world
    .with("belief", match world.demux {
      | Absent => BelievedAbsent
      | Demux(d) => BelievedPresent(observableSigOf(d.cfg))
    })
    .with("lastStep", { executor: ExecRestool, kind: KObserve })

  // The in-place drift judgment against an intent (DPDMUX-I4): immutable
  // drift is a typed refusal and the world is untouched — no repair exists;
  // a moved default_if is tolerated (the steering owner's attribute; our
  // tool issues no default_if setter, design non-goal).
  action judgeDriftAt(intent: CreateCfg): bool =
    all { world.demux != Absent, match world.demux {
      | Absent => world' = world
      | Demux(d) =>
          world' = world
            .with("lastOutcome",
                  if (classifyDrift(intent, liveCfg(d)) == ImmutableDriftSeen) Refused(ImmutableDrift)
                  else Accepted)
            .with("lastStep", { executor: ExecRestool, kind: KObserve })
    } }

  // The kernel evb bind (DPDMUX-I3): probe issues dpdmux_reset, composed
  // with the stored mask through the conservative facet. Only a kernel-evb
  // steered demux is bound by us (dpdmux-typestate design D2). Executed by the owner, never
  // restool.
  action evbBindAt: bool =
    all { world.demux != Absent, match world.demux {
      | Absent => world' = world
      | Demux(d) => all {
          d.owner == KernelEvb,
          d.phase == PhaseCreated,
          world' = world
            .with("demux", Demux(d.with("phase", PhaseBound)
                                  .with("rules", rulesAfterBind(d.rules, d.skipMask))))
            .with("belief", BeliefUnknown)
            .with("lastStep", { executor: ExecSteering(KernelEvb), kind: KBind }),
        }
    } }

  // A prior DPDK owner stores a skip mask (set_resetable at its probe) before
  // our bind — the cross-regime case of unknown #2. Typed but unwitnessed:
  // not reachable on the restool transport (dpdmux-typestate design D8).
  action priorOwnerWritesSkipMask(mask: Set[SkipFlag]): bool =
    all { world.demux != Absent, match world.demux {
      | Absent => world' = world
      | Demux(d) => all {
          d.phase == PhaseCreated,
          world' = world
            .with("demux", Demux(d.with("skipMask", mask)))
            .with("lastStep", { executor: ExecSteering(DpdkFlow), kind: KWriteSkipMask }),
        }
    } }

  // The steering owner moves default_if (dpdmux_if_set_default — the sole
  // runtime setter, unreachable from restool; DPDMUX-I4).
  action ownerSetsDefaultIf(i: int): bool =
    all { world.demux != Absent, match world.demux {
      | Absent => world' = world
      | Demux(d) => all {
          i >= 0, i <= d.cfg.numIfs,
          world' = world
            .with("demux", Demux(d.with("defaultIf", i)))
            .with("belief", BeliefUnknown)
            .with("lastStep", { executor: ExecSteering(d.owner), kind: KSetDefaultIf }),
        }
    } }

  action stutter: bool = world' = world

  // ---- sample requests (baseline "Option inventory" + dpdmux-typestate design D5) ----

  // Our kernel-evb derivation: method MAC (FDB-steered), 1 downlink (the
  // stub's endpointPorts = uplink + 1), MC-default table sizes, no
  // custom_key_size, companion colocated in a child container.
  pure val KERNEL_CFG: CreateCfg = {
    method: MethodMac,
    numIfs: dpdmuxParams.endpointPorts - 1,
    defaultIf: 0,
    maxDmatEntries: 64, maxMcGroups: 32,
    sendsCustomKeySize: false,
  }

  pure val KERNEL_REQ: CreateRequest =
    { owner: KernelEvb, scope: ChildScope, companion: ChildScope, cfg: KERNEL_CFG }

  // The two-consumer sharing shape (kernel + VPP dpni): the census's second
  // signature.
  pure val SHARED2_CFG: CreateCfg = KERNEL_CFG.with("numIfs", 2)

  // The DPDK-flow face (typed, unwitnessed): CUSTOM, root container.
  pure val DPDK_REQ: CreateRequest =
    { owner: DpdkFlow, scope: RootScope, companion: RootScope,
      cfg: KERNEL_CFG.with("method", MethodCustom) }

  // DPDMUX-I1 refusals: kernel evb over CUSTOM, DPDK over MAC, restool steered.
  pure val EVB_CUSTOM_REQ: CreateRequest = DPDK_REQ.with("owner", KernelEvb)
  pure val DPDK_MAC_REQ: CreateRequest = KERNEL_REQ.with("owner", DpdkFlow)
  pure val RESTOOL_REQ: CreateRequest = KERNEL_REQ.with("owner", Restool)

  // DPDMUX-I6: the ls-addmux recipe (MAC, custom_key_size=0 sent, child
  // target, root companion), and the same recipe with the gate removed — the
  // companion defect still refuses it.
  pure val VENDOR_RECIPE_REQ: CreateRequest =
    KERNEL_REQ.with("companion", RootScope).with("cfg", KERNEL_CFG.with("sendsCustomKeySize", true))
  pure val VENDOR_NO_CKS_REQ: CreateRequest = KERNEL_REQ.with("companion", RootScope)

  pure val REQ_DRAWS: Set[CreateRequest] = Set(
    KERNEL_REQ, KERNEL_REQ.with("cfg", SHARED2_CFG), KERNEL_REQ.with("scope", RootScope)
      .with("companion", RootScope),
    DPDK_REQ, EVB_CUSTOM_REQ, DPDK_MAC_REQ, RESTOOL_REQ, VENDOR_RECIPE_REQ, VENDOR_NO_CKS_REQ,
  )

  pure val MASK_DRAWS: Set[Set[SkipFlag]] =
    Set(Set(), Set(SkipUnicastRules, SkipMulticastRules), Set(SkipResetDefaultIf))

  // ---- nondet wrappers ----

  action doCreate = { nondet req = REQ_DRAWS.oneOf() createAt(req) }
  action doDestroy = { nondet f = Set(true, false).oneOf() destroyAt(f) }
  action doJudgeDrift = { nondet c = Set(KERNEL_CFG, SHARED2_CFG).oneOf() judgeDriftAt(c) }
  action doWriteSkipMask = { nondet m = MASK_DRAWS.oneOf() priorOwnerWritesSkipMask(m) }
  action doSetDefaultIf = { nondet i = 0.to(2).oneOf() ownerSetsDefaultIf(i) }

  action step = any {
    doCreate,
    doDestroy,
    readBack,
    doJudgeDrift,
    evbBindAt,
    doWriteSkipMask,
    doSetDefaultIf,
    stutter,
  }

  // ---- named state invariants (dispositions in models/COVERAGE.md) ----

  // SteeringOwnerOperatesMethod (DPDMUX-I1) — the inoperable demux does not
  // exist: create is the single writer and classify refuses it, and the
  // owner and method never change after create.
  val SteeringOwnerOperatesMethod: bool =
    match world.demux {
      | Demux(d) => operable(d.owner, d.cfg.method)
      | Absent => true
    }

  // RestoolNeverOperates (DPDMUX-I2) — create ≠ manage: every restool step is
  // create, destroy, or observe; no restool step writes rules, link, or
  // per-interface config.
  val RestoolNeverOperates: bool =
    world.lastStep.executor == ExecRestool implies RESTOOL_KINDS.contains(world.lastStep.kind)

  // CfgImmutableButDefaultIf (DPDMUX-I4) — the drift judgment applied to a
  // demux's own read-back never yields immutable drift: only default_if moves.
  val CfgImmutableButDefaultIf: bool =
    match world.demux {
      | Demux(d) => classifyDrift(d.cfg, liveCfg(d)) != ImmutableDriftSeen
      | Absent => true
    }

  // VendorRecipeUnrepresentable (DPDMUX-I6) — no reachable demux sent
  // custom_key_size or has its companion outside its own container.
  val VendorRecipeUnrepresentable: bool =
    match world.demux {
      | Demux(d) => not(d.cfg.sendsCustomKeySize) and d.companion == d.scope
      | Absent => true
    }

  // BeliefFromReadBackOnly (DPDMUX-I7) — any belief the model holds matches
  // the object: belief is set by read-back alone and cleared by every
  // mutation, so the child destroy's exit-0 lie never becomes "absent".
  val BeliefFromReadBackOnly: bool =
    match world.belief {
      | BeliefUnknown => true
      | BelievedAbsent => world.demux == Absent
      | BelievedPresent(sig) =>
          match world.demux { | Demux(d) => observableSigOf(d.cfg) == sig | Absent => false }
    }

  // BindNeverKnownClean (DPDMUX-I3 facet) — under the conservative scope a
  // bound demux never claims a known-clean rule table. Reads only the facet
  // parameter, never the unproven composition.
  val BindNeverKnownClean: bool =
    match world.demux {
      | Demux(d) =>
          (d.phase == PhaseBound and SKIP_MASK_SCOPE == SkipMaskUnproven)
            implies d.rules == RulesHonestUnknown
      | Absent => true
    }

  // MatrixLaw (DPDMUX-I1) — the operability table as a constant pure law: the
  // two operator rows are disjoint and cover the five methods; restool
  // operates none. World-independent.
  pure val MatrixLaw: bool = and {
    operates(KernelEvb).intersect(operates(DpdkFlow)) == Set(),
    operates(KernelEvb).union(operates(DpdkFlow))
      == Set(MethodNone, MethodMac, MethodCVlan, MethodCVlanMac, MethodCustom),
    operates(Restool) == Set(),
    not(RESTOOL_KINDS.contains(KBind)),
    not(RESTOOL_KINDS.contains(KSetDefaultIf)),
    not(RESTOOL_KINDS.contains(KWriteSkipMask)),
  }

  // ClassifyRefusalMapping (DPDMUX-I1/I6) — the create verdict table as a
  // constant pure law.
  pure val ClassifyRefusalMapping: bool = and {
    classify(KERNEL_REQ) == Accepted,
    classify(DPDK_REQ) == Accepted,
    classify(EVB_CUSTOM_REQ) == Refused(InoperableMethod),
    classify(DPDK_MAC_REQ) == Refused(InoperableMethod),
    classify(RESTOOL_REQ) == Refused(InoperableMethod),
    classify(VENDOR_RECIPE_REQ) == Refused(CustomKeySizeGate),
    classify(VENDOR_NO_CKS_REQ) == Refused(CompanionMisplaced),
  }

  // DriftVerdictMapping (DPDMUX-I4) — the drift table as a constant pure law.
  pure val DriftVerdictMapping: bool = and {
    classifyDrift(KERNEL_CFG, KERNEL_CFG) == NoDrift,
    classifyDrift(KERNEL_CFG, KERNEL_CFG.with("defaultIf", 1)) == DefaultIfMoved,
    classifyDrift(KERNEL_CFG, SHARED2_CFG) == ImmutableDriftSeen,
    classifyDrift(KERNEL_CFG, KERNEL_CFG.with("method", MethodCVlan)) == ImmutableDriftSeen,
  }

  // CensusJudgePoisons (DPDMUX-I7; ADR-0018) — a face with an unobservable
  // member judges nothing; an all-observed face yields the delta.
  pure val CensusJudgePoisons: bool = and {
    judgeCensus([sigShared2, sigKernel], [SigObserved(sigKernel), SigUnobservable]) == JudgesNothing,
    match judgeCensus([sigShared2, sigKernel], [SigObserved(sigKernel)]) {
      | JudgesNothing => false
      | Judges(d) => sigCount(d.creates, sigShared2) == 1 and d.destroys.keys().size() == 0
    },
  }

  // The simulator target (pnpm model:simulate, --invariant=stateInvariants).
  val stateInvariants: bool = and {
    SteeringOwnerOperatesMethod,  // DPDMUX-I1
    RestoolNeverOperates,         // DPDMUX-I2
    CfgImmutableButDefaultIf,     // DPDMUX-I4
    VendorRecipeUnrepresentable,  // DPDMUX-I6
    BeliefFromReadBackOnly,       // DPDMUX-I7
    BindNeverKnownClean,          // DPDMUX-I3 facet
    MatrixLaw,                    // DPDMUX-I1/I2 (pure law)
    ClassifyRefusalMapping,       // DPDMUX-I1/I6 create verdict (pure law)
    DriftVerdictMapping,          // DPDMUX-I4 (pure law)
    CensusJudgePoisons,           // DPDMUX-I7 census poisoning (pure law)
    GatedAbsenceHonest,           // DPDMUX-I7 version-gated face (pure law)
  }

  // A stutter-check step for directed runs.
  action check(p: bool): bool = all { p, world' = world }

  // ---- directed runs (rung 2a) ----

  // DPDMUX-I1: the kernel-evb MAC demux is created, unbound, rules at create.
  run createKernelAcceptedTest =
    init
      .then(createAt(KERNEL_REQ))
      .expect(and {
        world.lastOutcome == Accepted,
        match world.demux {
          | Demux(d) => d.phase == PhaseCreated and operable(d.owner, d.cfg.method)
          | Absent => false
        },
      })

  // DPDMUX-I1: the DPDK-flow CUSTOM face is representable (typed, unwitnessed).
  run createDpdkAcceptedTest =
    init.then(createAt(DPDK_REQ)).expect(world.lastOutcome == Accepted and world.demux != Absent)

  // DPDMUX-I1: each inoperable owner/method pair is refused, nothing created —
  // including the restool-steered demux.
  run inoperableMethodRefusedTest =
    init
      .then(createAt(EVB_CUSTOM_REQ))
      .then(check(world.lastOutcome == Refused(InoperableMethod) and world.demux == Absent))
      .then(createAt(DPDK_MAC_REQ))
      .then(check(world.lastOutcome == Refused(InoperableMethod) and world.demux == Absent))
      .then(createAt(RESTOOL_REQ))
      .expect(world.lastOutcome == Refused(InoperableMethod) and world.demux == Absent)

  // DPDMUX-I6: the ls-addmux recipe dies at the V5 gate on the pinned MC;
  // without the gate its root companion still refuses it.
  run vendorRecipeRefusedTest =
    init
      .then(createAt(VENDOR_RECIPE_REQ))
      .then(check(world.lastOutcome == Refused(CustomKeySizeGate) and world.lastExit == ExitErr))
      .then(createAt(VENDOR_NO_CKS_REQ))
      .expect(world.lastOutcome == Refused(CompanionMisplaced) and world.demux == Absent)

  // DPDMUX-I4: a moved default_if is tolerated; an immutable field drift is
  // refused and nothing changes (no repair).
  run immutableDriftRefusedTest =
    init
      .then(createAt(KERNEL_REQ))
      .then(ownerSetsDefaultIf(1))
      .then(judgeDriftAt(KERNEL_CFG))
      .then(check(world.lastOutcome == Accepted))
      .then(judgeDriftAt(SHARED2_CFG))
      .expect(and {
        world.lastOutcome == Refused(ImmutableDrift),
        match world.demux { | Demux(d) => d.cfg == KERNEL_CFG and d.defaultIf == 1 | Absent => false },
      })

  // DPDMUX-I7: a child destroy that silently fails exits 0, the object
  // survives, and only the read-back reveals it.
  run childDestroyExitLiesTest =
    init
      .then(createAt(KERNEL_REQ))
      .then(destroyAt(true))
      .then(check(world.lastExit == ExitOk and world.belief == BeliefUnknown and world.demux != Absent))
      .then(readBack)
      .expect(world.belief == BelievedPresent(sigKernel))

  // DPDMUX-I7: a truthful destroy is believed only after the read-back.
  run destroyReadBackAbsentTest =
    init
      .then(createAt(KERNEL_REQ))
      .then(destroyAt(false))
      .then(check(world.belief == BeliefUnknown))
      .then(readBack)
      .expect(world.belief == BelievedAbsent and world.demux == Absent)

  // DPDMUX-I3: whatever mask a prior owner stored, the bound demux's rule
  // state is honest-unknown under the conservative scope.
  run bindNeverKnownCleanTest =
    init
      .then(createAt(KERNEL_REQ))
      .then(priorOwnerWritesSkipMask(Set()))
      .then(evbBindAt)
      .then(check(match world.demux { | Demux(d) => d.rules == RulesHonestUnknown | Absent => false }))
      .then(destroyAt(false))
      .then(createAt(KERNEL_REQ))
      .then(priorOwnerWritesSkipMask(Set(SkipUnicastRules, SkipMulticastRules)))
      .then(evbBindAt)
      .expect(match world.demux { | Demux(d) => d.rules == RulesHonestUnknown | Absent => false })

  // DPDMUX-I2, dpdmux-typestate design D2: evb never binds a DPDK-steered demux, and the bind is an
  // owner step, not a restool one.
  run bindIsOwnerStepTest =
    init
      .then(createAt(KERNEL_REQ))
      .then(evbBindAt)
      .expect(world.lastStep == { executor: ExecSteering(KernelEvb), kind: KBind })

  // ---- the observable-signature census (dpdmux-typestate design D6; dpseci-typestate D9) ----

  // One object's read-back face: the observed signature, or typed
  // unobservable — absence of evidence, never drift.
  type ObservedFace =
    | SigObserved(ObservableSig)
    | SigUnobservable

  // Quint carries no multiset type, so a census is a count map built from a
  // signature list. sigCount reads a missing signature as zero.
  pure def sigCount(census: ObservableSig -> int, sig: ObservableSig): int =
    if (census.keys().contains(sig)) census.get(sig) else 0

  pure def sigCensus(sigs: List[ObservableSig]): ObservableSig -> int =
    sigs.foldl(Map(), (acc, sig) => acc.put(sig, sigCount(acc, sig) + 1))

  // The multiset delta: a planned surplus is a create count, an observed
  // surplus a destroy count — a signature mismatch is one of each.
  type CensusDelta = { creates: ObservableSig -> int, destroys: ObservableSig -> int }

  pure def censusDelta(planned: ObservableSig -> int, observed: ObservableSig -> int): CensusDelta =
    val sigs = planned.keys().union(observed.keys())
    {
      creates: sigs.filter(sig => sigCount(planned, sig) > sigCount(observed, sig))
                 .mapBy(sig => sigCount(planned, sig) - sigCount(observed, sig)),
      destroys: sigs.filter(sig => sigCount(observed, sig) > sigCount(planned, sig))
                 .mapBy(sig => sigCount(observed, sig) - sigCount(planned, sig)),
    }

  pure def censusConverged(planned: ObservableSig -> int, observed: ObservableSig -> int): bool =
    val d = censusDelta(planned, observed)
    d.creates.keys().size() == 0 and d.destroys.keys().size() == 0

  type FamilyJudgment =
    | JudgesNothing
    | Judges(CensusDelta)

  pure def observedSigsOf(faces: List[ObservedFace]): List[ObservableSig] =
    faces.foldl([], (acc, face) =>
      match face {
        | SigObserved(sig) => acc.append(sig)
        | SigUnobservable => acc
      })

  // DPDMUX-I7 census judge — the whole-census-poisoning law (ADR-0018): any
  // unobservable member makes the whole face judge nothing; only an
  // all-observed census yields a delta.
  pure def judgeCensus(planned: List[ObservableSig], faces: List[ObservedFace]): FamilyJudgment =
    val anyUnobservable = faces.foldl(false, (acc, face) =>
      acc or match face { | SigUnobservable => true | SigObserved(_) => false })
    if (anyUnobservable) JudgesNothing
    else Judges(censusDelta(sigCensus(planned), sigCensus(observedSigsOf(faces))))

  pure val sigKernel: ObservableSig = observableSigOf(KERNEL_CFG)
  pure val sigShared2: ObservableSig = observableSigOf(SHARED2_CFG)

  // The signature as `info` reports it: restool prints the table sizes only at
  // command version V3 or above, so below it each is typed absence, never a value.
  // docs/baseline/dpdmux.md "Command surface"
  // Rust twin: dpaa2-api families/dpdmux.rs ObservedSig
  type ObservedSig = { method: Method, numIfs: int,
                       maxDmatEntries: Option[int], maxMcGroups: Option[int] }

  // The full-info face, as a V3+ `info` prints it.
  pure def observedSigOf(sig: ObservableSig): ObservedSig =
    { method: sig.method, numIfs: sig.numIfs,
      maxDmatEntries: Some(sig.maxDmatEntries), maxMcGroups: Some(sig.maxMcGroups) }

  // A gated field compares only when present; absence joins no judgment.
  pure def presentEq(seen: Option[int], want: int): bool =
    match seen { | Some(v) => v == want | None => true }

  // The per-object census judgment (DPDMUX-I7): method and numIfs always compare.
  pure def observedConverged(intent: CreateCfg, observed: ObservedSig): bool = and {
    observed.method == intent.method,
    observed.numIfs == intent.numIfs,
    presentEq(observed.maxDmatEntries, intent.maxDmatEntries),
    presentEq(observed.maxMcGroups, intent.maxMcGroups),
  }

  // The pinned board's face (API 6.10): both table sizes absent.
  pure def gatedOf(sig: ObservableSig): ObservedSig =
    observedSigOf(sig).with("maxDmatEntries", None).with("maxMcGroups", None)

  // GatedAbsenceHonest (DPDMUX-I7) — intent's own face converges (the fixpoint),
  // the gated face converges on matching method+numIfs, and absence never masks
  // a drift in a present field.
  pure val GatedAbsenceHonest: bool = and {
    observedConverged(KERNEL_CFG, observedSigOf(sigKernel)),
    observedConverged(KERNEL_CFG, gatedOf(sigKernel)),
    not(observedConverged(KERNEL_CFG, gatedOf(sigShared2))),
    not(observedConverged(KERNEL_CFG, gatedOf(sigKernel).with("method", MethodCVlan))),
    not(observedConverged(KERNEL_CFG, gatedOf(sigKernel).with("maxMcGroups", Some(1)))),
  }

  // A signature mismatch is one create of the planned AND one destroy of the
  // observed; a reordered match converges; a moved default_if is no census
  // drift (it is not in the signature).
  run censusTest =
    init.then(check(and {
      val d = censusDelta(sigCensus([sigKernel]), sigCensus([sigShared2]))
      sigCount(d.creates, sigKernel) == 1 and sigCount(d.destroys, sigShared2) == 1,
      censusConverged(sigCensus([sigShared2, sigKernel]), sigCensus([sigKernel, sigShared2])),
      observableSigOf(KERNEL_CFG.with("defaultIf", 1)) == sigKernel,
    }))

  // DPDMUX-I7: a poisoned census judges nothing; the unpoisoned control
  // judges one create of the missing signature.
  run censusUnobservableMemberJudgesNothingTest = init.then(check(CensusJudgePoisons))

  // DPDMUX-I7: the gated face converges on the pinned board; a present
  // mismatch still refuses.
  run gatedAbsenceCensusTest = init.then(check(GatedAbsenceHonest))

  // The uplink-held refusal: another dpmac on interface 0 refuses by name;
  // the intended dpmac and an absent uplink do not.
  run uplinkHeldTest =
    val mac7 = { fam: Dpmac, num: 7 }
    val mac3 = { fam: Dpmac, num: 3 }
    init.then(check(and {
      judgeUplinkHeld(mac7, Some(mac3)) == Some(UplinkHeld(mac3)),
      judgeUplinkHeld(mac7, Some(mac7)) == None,
      judgeUplinkHeld(mac7, None) == None,
    }))
}
