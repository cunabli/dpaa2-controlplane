// The finite alphabet random simulation and Apalache draw intents from
// (openspec change `intent-layer`, design Risks): the inventory's dpmacs,
// two rate classes, tenants <= 3, cores <= 16 — built incrementally one
// construct per step, never a powerset draw (core/machine.qnt's Apalache
// lesson: powerset nondet made the checker intractable). Task 2.4 counts
// coverage over this alphabet; task 1.5 only makes it green: random
// simulation under `intentInvariants`.
//
// A finite intent is grown from the kernel-only init by seven actions, each
// guarded so its bound holds and each a nondet wrapper over the finite
// constant sets; `stutter` keeps `step` total once every bound is hit.
//
// Named invariants: intentInvariants (simulator rung: compileInvariants plus
//   planInvariants of every accepted plan plus positionIndependence
//   (INTENT_I10, task 3.3d) over every reachable intent).
// Apalache-marked subset: compileLaws — feasibleAgainstCeilings,
//   companionCountsByRegime and isolatedContainerPrivate (INTENT_I7/I8/I9) —
//   defined but simulator-only.
//   The quint→TLA translation succeeds (refuse.qnt hoists the match shapes
//   the 0.56.1 translator dies on with quint exiting 0 — a silent
//   false-green; derive.qnt bounds every sizing range by MAX_DERIVED_COUNT),
//   but Apalache's InlinePass inlines several full copies of the
//   compile/derive call tree and exhausts the heap: OOM at 4G and 24G, and a
//   40G server ran >12 min to ~50G RSS without reaching the checker.
//   Accepted 2026-08-30 for excessive cost; the 2026-09-04 quint/Apalache
//   revisit ran and found no affordable green — Apalache 0.62.2 hits the
//   flattener QNT404 on the qualified `import companions as comp` first, then
//   a silent no-verdict exit-0 (quint 0.32.0 client and 0.62.2 server do not
//   interoperate). Gap SEALED in ADR-0002 §1 (escalation note, sealed-gap
//   paragraph); compileLaws stays at the simulator rung (bead
//   dpaa2-controlplane-gqf.26). Revisit triggers: a flattener that resolves
//   qualified re-exported names, a quint/Apalache pair that interoperates with
//   a real verdict, or the restructure that binds one compile per law.
//
// Coverage (task 2.4). `pnpm model:coverage` runs the alphabet under every
// invariant with the named witnesses below; the counted run is
//   seed=20260831, --max-steps=12, --max-samples=3000, 2026-09-01,
// deterministic and reproducible. No invariant violation was found. Three
// alphabet widenings this counting drove are stated where they land (DPMACS
// 99 for Unanchored, RATES 40000 for UnknownRateClass, FLOWS 17 for
// CryptoFlowsOverDevice) — never silent. The 2.6e change (crypto is now a
// List and FLOWS gained 17, the first value past one dpseci's 16-queue-pair
// ceiling) leaves every non-crypto count byte-identical to the 2.6c run: the
// two addCrypto nondets (tenant, flows) draw in the same order and consume the
// same RNG whether crypto is a Set or a List, and widening FLOWS by one
// element changes only which flows value a draw selects — so only the two
// crypto-flows witnesses move. CryptoFlowsNotPositive falls (0 is now one of
// four flows draws, not one of three) and CryptoFlowsOverDevice takes its
// first values from the new 17 draw.
//
// Witness counts (traces of 3000 in which each witness held) are recorded
// once, in models/COVERAGE.md ("Intent alphabet coverage") — the single
// authoritative copy of this run's snapshot, single-sourced by bead
// dpaa2-controlplane-9yy.11 (ADR-0014).
//
// Recorded unknowns / alphabet-unreachable (0 traces — where each is covered):
//   wForeignAnchor — unreachable: REF_INVENTORY marks only dpni.0 Foreign, no
//     dpmac; the alphabet never invents a foreign dpmac. Covered by the
//     directed unanchoredForeignTest (intent/main.qnt, invWithForeignDpmac7).
//   wInfeasible — unreachable against REF_INVENTORY: intents of <=3 tenants,
//     <=3 ports, one link and one fabric never sum past a checkable ceiling
//     (Dpni Observed 18, Dpmcp Observed 203; Dpbp's Counted live free is
//     admission's, V-CEIL-1). The ceiling refuses, not the shape: covered by
//     the vfabric overdrawn-bracket twin (scenarios/vfabric.qnt
//     twinInfeasibleTest, Observed(5)) and the directed
//     infeasibleTest (intent/main.qnt).
//   wUnmeasuredCombination — reachable but not hit in 3000 samples: the
//     warning needs an *accepted* poll tenant terminating both seeded classes,
//     and the sole Free 25G dpmac in the alphabet is 4, so a clean cross-class
//     mix is a narrow draw. The shape precursor wMixedRates is counted;
//     the warning itself is covered by the directed mixedRateClassWarnsTest
//     (intent/main.qnt).
module intent_alphabet {
  import types.* from "../core/types"           // Family, ObjId
  import intent_types.* from "./types"           // Intent, Tenant, Dataplane, …, kernelTenant, SWITCHINGS
  import intent_inventory.* from "./inventory"   // REF_INVENTORY
  import intent_derive.* from "./derive"         // derive, Plan
  import intent_refuse.* from "./refuse"         // compile, Compiled, tenantNames
  import intent_invariants.* from "./invariants" // planInvariants, compileInvariants

  var intent: Intent

  // ---- the finite alphabet (design Risks) ----

  // The two non-kernel tenant names; the kernel is seeded by init. A third
  // tenant is refused, keeping tenants <= 3.
  pure val TENANT_NAMES: List[str] = ["c1", "c2"]
  pure val PORT_NAMES: List[str] = ["p1", "p2", "p3"]
  pure val LINK_NAMES: List[str] = ["l1"]
  pure val FABRIC_NAMES: List[str] = ["f1"]
  // The pool a Restricted tenant may name as its payload (task 2.6c;
  // vocabulary-v2 D1): the reserved kernel (a PoolDataplaneMismatch for a
  // userspace-poll drawer), and the two declared tenant names (a Public holder is
  // the accepted co-residency; an Isolated one a HolderNotPublic; a Restricted one
  // a PoolChain). The old "" draw is gone — a Restricted tenant now carries a pool
  // by construction, so RestrictedWithoutPool is unrepresentable, not witnessed.
  pure val POOL_NAMES: Set[str] = Set("kernel", "c1", "c2")

  // The isolation a tenant may take: Public, Isolated, or Restricted(pool) over
  // every POOL_NAMES holder — the private-VLAN shape draws (vocabulary-v2 D1).
  pure val ISOLATION_DRAWS: Set[Isolation] =
    POOL_NAMES.map(p => Restricted(p)).union(Set(Public, Isolated))

  // A slice of REF_INVENTORY's dpmacs: one reserved 25G (3), one free 25G
  // (4), three free 10G (7, 8, 9), the reserved 1G management nic (17) — so
  // the anchor rules (Free / Reserved / OverRate) all have a witness. 99 is
  // absent from REF_INVENTORY: the Unanchored witness (task 2.4 widening —
  // the alphabet reached no unanchored port until a dpmac with no offer was
  // drawable).
  pure val DPMACS: Set[int] = Set(3, 4, 7, 8, 9, 17, 99)
  // The two seeded rate classes, plus 40000 — the unseeded class, no worker
  // row (task 2.4 widening for the UnknownRateClass witness). It usually
  // co-fires with OverRate (no 40G dpmac exists in the alphabet), but the
  // complete-refusal-list semantics still witness UnknownRateClass in the set.
  pure val RATES: Set[int] = Set(10000, 25000, 40000)
  pure val CORES: Set[int] = Set(1, 4, 5, 8, 16)
  // The crypto construct's flows demand: 0 witnesses CryptoFlowsNotPositive, 1
  // and 4 are in-range demands, 17 is the first value past one dpseci's ceiling
  // (DPSECI_MAX_QUEUE_NUM = 16) — the CryptoFlowsOverDevice witness (task 2.6e).
  // 17 is the minimal over-ceiling draw, discriminating over-device from
  // in-range without inventing a larger number.
  pure val FLOWS: Set[int] = Set(0, 1, 4, 17)
  // The userspace dataplanes a non-kernel tenant may run: UserspacePoll is
  // priced (ADR-0012), UserspaceEvent is not — the latter is a legal
  // draw whose compile is refused UnpricedDataplane (a refusal is a legal
  // outcome, so the rung stays green).
  pure val USERSPACE_DATAPLANES: Set[Dataplane] = Set(UserspacePoll, UserspaceEvent)
  // The extra count draw: 0 witnesses ExtraNotPositive (a no-op raise), the
  // positives witness the additive raise. The family draw includes Dpni, a
  // non-companion, to witness ExtraNotCompanion.
  pure val EXTRA_COUNTS: Set[int] = Set(0, 1, 2, 4)
  pure val EXTRA_FAMILIES: Set[Family] = Set(Dpio, Dpbp, Dpmcp, Dpcon, Dpni)

  // The macTableSize draw (dpsw-typestate task 2.1): None (family default 1024),
  // a sane declared size, and one past the 16-bit max_fdb_entries bound so the
  // overflow refusal is reachable with any member count >= 1. A Some on a Software
  // fabric reaches the MacTableOnSoftwareFabric refusal.
  pure val MAC_TABLE_SIZES: Set[Option[int]] = Set(None, Some(2), Some(70000))

  // A hand-enumerated slice of the member-list space: ports, tenants, a
  // self-member fabric (MFabric("f1"), the only fabric), a member resolving
  // to the kernel, and the empty list — small, so a step never draws a huge
  // fabric, but wide enough to reach every fabric refusal and origin.
  pure val MEMBER_LISTS: Set[List[Member]] = Set(
    [MPort("p1")],
    [MPort("p1"), MPort("p2")],
    [MPort("p1"), MTenant("c1")],
    [MTenant("c1"), MTenant("c2")],
    [MPort("p2"), MFabric("f1")],
    [MTenant("kernel")],
    [MPort("p3"), MTenant("kernel")],
    [])

  // The shared-uplink draws (design D5 (dpdmux-typestate)): the steering tenant and
  // the consumers range over the kernel and both alphabet names, so an undeclared
  // c2 reaches the two unresolved-tenant refusals; the empty list reaches
  // EmptySharedUplink; the repeated c1 reaches DuplicateConsumer. The uplink draws the PORT_NAMES, so an undeclared port
  // reaches UplinkUnresolved, a fabric's member port reaches DoubleClaimed, and a port
  // owned by another tenant than the steering one reaches UplinkTenantMismatch.
  pure val STEERING_NAMES: Set[str] = Set("kernel", "c1", "c2")
  pure val CONSUMER_LISTS: Set[List[str]] = Set([], ["kernel"], ["kernel", "c1"], ["c1", "c2"], ["c1", "c1"], ["kernel", "c1", "c2"])
  // The num_ifs envelope, instantiated small: no draw reaches 65536 consumers, so the
  // refusal witnesses compile at 2 and the three-consumer list reaches ConsumerOverflow.
  pure val ALPHABET_NUM_IFS_ENVELOPE: int = 2

  // ---- init: the kernel tenant alone (design D1; restool-baseline) ----

  action init = intent' = {
    tenants: [kernelTenant(16)], ports: [], links: [], fabrics: [],
    crypto: [], extras: Set(), sharedUplinks: [],
  }

  // ---- one construct per step (never a powerset draw) ----

  // A userspace tenant named by position among the non-kernel names, its
  // dataplane and isolation drawn from the alphabet — so the private-VLAN shape
  // (Public holder / Restricted drawer / Isolated default) and every pool refusal
  // that survives vocabulary-v2 D1 have a witness (task 2.6c). The pool holder
  // rides in the Restricted payload; there is no separate pool field.
  action addTenant = {
    nondet maxCores = CORES.oneOf()
    nondet dataplane = USERSPACE_DATAPLANES.oneOf()
    nondet isolation = ISOLATION_DRAWS.oneOf()
    all {
      intent.tenants.length() < 3,
      intent' = intent.with("tenants", intent.tenants.append({
        name: TENANT_NAMES.nth(intent.tenants.length() - 1),
        dataplane: dataplane, maxCores: maxCores, isolation: isolation, from: NotRenamed })),
    }
  }

  // A port anchored on an alphabet dpmac at an alphabet rate, owned by a
  // declared tenant (an undeclared tenant is unreachable here).
  action addPort = {
    nondet dpmac = DPMACS.oneOf()
    nondet rate = RATES.oneOf()
    nondet tenant = tenantNames(intent).oneOf()
    all {
      intent.ports.length() < 3,
      // The drawn name lowers into the `TenantRef` sum (vocabulary-v2 D2): the
      // kernel name reaches the Kernel case, any declared name the Named case —
      // the same normalisation the parser applies.
      intent' = intent.with("ports", intent.ports.append({
        name: PORT_NAMES.nth(intent.ports.length()),
        dpmac: dpmac, rate: rate, tenant: tenantRefOf(tenant), from: NotRenamed })),
    }
  }

  // The single link, between two tenant names (may be equal — a self-link); each
  // end lowers into the `TenantRef` sum (vocabulary-v2 D2).
  action addLink = {
    nondet a = tenantNames(intent).oneOf()
    nondet b = tenantNames(intent).oneOf()
    all {
      intent.links.length() == 0,
      intent.tenants.length() >= 2,
      intent' = intent.with("links", intent.links.append({ name: "l1", interfaceA: tenantRefOf(a), interfaceB: tenantRefOf(b), from: NotRenamed })),
    }
  }

  // The single fabric, over a member list from the alphabet.
  action addFabric = {
    nondet switching = SWITCHINGS.oneOf()
    nondet forwardedBy = tenantNames(intent).oneOf()
    nondet members = MEMBER_LISTS.oneOf()
    nondet macTableSize = MAC_TABLE_SIZES.oneOf()
    all {
      intent.fabrics.length() == 0,
      intent' = intent.with("fabrics", intent.fabrics.append({
        name: "f1", switching: switching, forwardedBy: forwardedBy, members: members, macTableSize: macTableSize, from: NotRenamed })),
    }
  }

  // One accelerator per tenant at most: a tenant already in crypto is a
  // no-op pick (the guard disables the action, stutter keeps step total). The
  // flows demand is drawn here (design D1; restool-baseline: crypto owns its flows). crypto is a
  // List now (task 2.6e), so a block is appended; the alphabet never draws two
  // blocks for one tenant (the directed twoCryptoBlocksTest covers that shape).
  action addCrypto = {
    nondet tenant = tenantNames(intent).oneOf()
    nondet flows = FLOWS.oneOf()
    all {
      intent.crypto.select(k => k.tenant == tenant).length() == 0,
      intent' = intent.with("crypto", intent.crypto.append({ tenant: tenant, flows: flows })),
    }
  }

  // A per-(tenant, family) additive extra, at most two.
  action addExtra = {
    nondet tenant = tenantNames(intent).oneOf()
    nondet family = EXTRA_FAMILIES.oneOf()
    nondet count = EXTRA_COUNTS.oneOf()
    all {
      intent.extras.size() < 2,
      intent' = intent.with("extras",
        intent.extras.union(Set({ tenant: tenant, family: family, count: count }))),
    }
  }

  // The single shared uplink, steered by and feeding alphabet tenant names.
  action addSharedUplink = {
    nondet steeredBy = STEERING_NAMES.oneOf()
    nondet uplink = Set("p1", "p2", "p3").oneOf()
    nondet consumers = CONSUMER_LISTS.oneOf()
    all {
      intent.sharedUplinks.length() == 0,
      intent' = intent.with("sharedUplinks", intent.sharedUplinks.append({
        name: "up0", steeredBy: steeredBy, uplink: uplink, consumers: consumers, from: NotRenamed })),
    }
  }

  action stutter = intent' = intent

  action step = any {
    addTenant, addPort, addLink, addFabric, addCrypto, addExtra, addSharedUplink, stutter,
  }

  // ---- the two rungs (design Risks; intent/invariants.qnt) ----

  // The Apalache-marked subset: feasibleAgainstCeilings, companionCountsByRegime
  // and isolatedContainerPrivate (INTENT_I7/I8/I9) over (intent, REF_INVENTORY).
  val compileLaws = compileInvariants(intent, REF_INVENTORY)

  // The plan relationships (containmentByTenant … provenanceClosed,
  // INTENT_I1..I6) of every accepted plan; a refused
  // intent has no plan to check.
  val acceptedPlanLaws =
    match compile(intent, REF_INVENTORY) {
      | Ok(r) => planInvariants(r.plan)
      | Refused(_) => true
    }

  // The position-independence law (INTENT_I10, task 3.3d; ADR-0015 decision 5):
  // reversing the reachable intent's ports and links yields the identical
  // Compiled — no plan key rides a construct's document position.
  val positionLaw = positionIndependence(intent, REF_INVENTORY)

  // The derivation-invariant law (dpsw-typestate task 2.2): every accepted plan's
  // dpsw objects are DPSW-I1 bindable and sized, never the forbidden 0 entries.
  val dpswLaw = dpswDerivationLawful(intent, REF_INVENTORY)

  // The simulator rung: all four, over the alphabet's reachable intents.
  val intentInvariants = and { compileLaws, acceptedPlanLaws, positionLaw, dpswLaw }

  // ---- coverage witnesses (task 2.4) ----
  // One named predicate per coverage dimension, counted by `pnpm
  // model:coverage` (--witnesses): the seeded run reports for how many traces
  // each held. The outcome witnesses read `compile(intent, REF_INVENTORY)` by
  // Refusal/Warning variant (design D5; ADR-0003 refusals, design D2; ADR-0002 warnings); the
  // structure witnesses read the alphabet's shape. A witness at 0 traces is a
  // recorded unknown, never a silent gap (module header, task 2.4).

  // Does some refusal / warning of the compiled intent match the predicate.
  def hasRefusal(pred: (Refusal) => bool): bool =
    match compileWithin(intent, REF_INVENTORY, ALPHABET_NUM_IFS_ENVELOPE) {
      | Refused(rs) => rs.exists(pred)
      | Ok(_) => false
    }
  def hasWarning(pred: (Warning) => bool): bool =
    match compile(intent, REF_INVENTORY) {
      | Ok(r) => r.warnings.exists(pred)
      | Refused(_) => false
    }

  // Outcome (design D5; ADR-0003): accepted, refused, and one per Refusal variant.
  val wAccepted = match compile(intent, REF_INVENTORY) { | Ok(_) => true | Refused(_) => false }
  val wRefused = hasRefusal(_ => true)
  val wTenantAbsent = hasRefusal(r => match r { | TenantAbsent(_) => true | _ => false })
  val wMemberUnresolved = hasRefusal(r => match r { | MemberUnresolved(_) => true | _ => false })
  val wSelfMember = hasRefusal(r => match r { | SelfMember(_) => true | _ => false })
  val wCoLocatedConstruct = hasRefusal(r => match r { | CoLocatedConstruct(_) => true | _ => false })
  val wUnanchored = hasRefusal(r => match r { | Unanchored(_) => true | _ => false })
  val wReservedAnchor = hasRefusal(r => match r { | ReservedAnchor(_) => true | _ => false })
  val wForeignAnchor = hasRefusal(r => match r { | ForeignAnchor(_) => true | _ => false })
  val wDoubleClaimed = hasRefusal(r => match r { | DoubleClaimed(_) => true | _ => false })
  val wOverRate = hasRefusal(r => match r { | OverRate(_) => true | _ => false })
  val wFabricNotKernelForwarded = hasRefusal(r => match r { | FabricNotKernelForwarded(_) => true | _ => false })
  val wPortTenantMismatch = hasRefusal(r => match r { | PortTenantMismatch(_) => true | _ => false })
  val wUnsupportedEdge = hasRefusal(r => match r { | UnsupportedEdge(_) => true | _ => false })
  val wMacTableOverflow = hasRefusal(r => match r { | MacTableOverflow(_) => true | _ => false })
  val wFabricMemberOverflow = hasRefusal(r => match r { | FabricMemberOverflow(_) => true | _ => false })
  val wMacTableOnSoftwareFabric = hasRefusal(r => match r { | MacTableOnSoftwareFabric(_) => true | _ => false })
  val wEmptyFabric = hasRefusal(r => match r { | EmptyFabric(_) => true | _ => false })
  val wUnknownRateClass = hasRefusal(r => match r { | UnknownRateClass(_) => true | _ => false })
  val wCoreBudgetExceeded = hasRefusal(r => match r { | CoreBudgetExceeded(_) => true | _ => false })
  val wQueueEnvelopeExceeded = hasRefusal(r => match r { | QueueEnvelopeExceeded(_) => true | _ => false })
  val wExtraNotCompanion = hasRefusal(r => match r { | ExtraNotCompanion(_) => true | _ => false })
  val wExtraNotPositive = hasRefusal(r => match r { | ExtraNotPositive(_) => true | _ => false })
  val wCryptoFlowsNotPositive = hasRefusal(r => match r { | CryptoFlowsNotPositive(_) => true | _ => false })
  val wCryptoFlowsOverDevice = hasRefusal(r => match r { | CryptoFlowsOverDevice(_) => true | _ => false })
  val wInfeasible = hasRefusal(r => match r { | Infeasible(_) => true | _ => false })
  val wUnpricedDataplane = hasRefusal(r => match r { | UnpricedDataplane(_) => true | _ => false })
  val wHolderNotPublic = hasRefusal(r => match r { | HolderNotPublic(_) => true | _ => false })
  val wPoolChain = hasRefusal(r => match r { | PoolChain(_) => true | _ => false })
  val wPoolDataplaneMismatch = hasRefusal(r => match r { | PoolDataplaneMismatch(_) => true | _ => false })
  // The three vocabulary-v2 D4 parity refusals. LinkSelfLoop is reachable in this
  // sweep (addLink may draw equal ends); KernelDeclared and RenameDoubleClaim are
  // recorded-unknowns here — the alphabet seeds only the reserved kernel and sets no
  // `from` clause — pinned by the directed tests in intent/main.qnt. Task 5.1 owns
  // the sweep counts and the witness-list wiring.
  val wLinkSelfLoop = hasRefusal(r => match r { | LinkSelfLoop(_) => true | _ => false })
  val wRenameDoubleClaim = hasRefusal(r => match r { | RenameDoubleClaim(_) => true | _ => false })
  val wKernelDeclared = hasRefusal(r => match r { | KernelDeclared => true | _ => false })
  // The shared-uplink name-resolution refusals (design D5 (dpdmux-typestate)).
  val wSteeringTenantUnresolved = hasRefusal(r => match r { | SteeringTenantUnresolved(_) => true | _ => false })
  val wUplinkUnresolved = hasRefusal(r => match r { | UplinkUnresolved(_) => true | _ => false })
  val wConsumerUnresolved = hasRefusal(r => match r { | ConsumerUnresolved(_) => true | _ => false })
  val wEmptySharedUplink = hasRefusal(r => match r { | EmptySharedUplink(_) => true | _ => false })
  val wDuplicateConsumer = hasRefusal(r => match r { | DuplicateConsumer(_) => true | _ => false })
  val wConsumerOverflow = hasRefusal(r => match r { | ConsumerOverflow(_) => true | _ => false })
  val wUplinkTenantMismatch = hasRefusal(r => match r { | UplinkTenantMismatch(_) => true | _ => false })

  // Warnings (design D2; ADR-0002 ceilings; design D3; ADR-0002 cross-class mix).
  val wUnknownCeiling = hasWarning(w => match w { | UnknownCeiling(_) => true | _ => false })
  val wUnmeasuredCombination = hasWarning(w => match w { | UnmeasuredCombination(_) => true | _ => false })

  // Alphabet structure: the shapes a trace must reach to exercise the rules.
  val wThreeTenants = intent.tenants.length() == 3
  val wLinkPresent = intent.links.length() > 0
  val wFabricPresent = intent.fabrics.length() > 0
  val wSharedUplinkPresent = intent.sharedUplinks.length() > 0
  // An accepted plan derives a dpdmux, so the plan laws check one.
  val wDpdmuxAccepted = match compile(intent, REF_INVENTORY) {
    | Ok(r) => r.plan.objs.exists(o => o.key.family == Dpdmux)
    | Refused(_) => false
  }
  val wCryptoPresent = intent.crypto.length() > 0
  val wExtraPresent = intent.extras.size() > 0
  val wEventDrawn = intent.tenants.select(c => c.dataplane == UserspaceEvent).length() > 0
  val wRestrictedTenant = intent.tenants.select(c => match c.isolation { | Restricted(_) => true | _ => false }).length() > 0
  val wPublicTenant = intent.tenants.select(c => c.isolation == Public).length() > 0
  // A tenant terminating both seeded rate classes (10G and 25G): the
  // cross-class mix the worker table prices but flags unmeasured (design D3; ADR-0002).
  val wMixedRates = intent.tenants.select(c => seededRateClasses(intent, c.name).size() > 1).length() > 0
}
