// The one generic object machine (design D2; ADR-0002): the five views composed
// into guarded actions over the shared state. Family modules (tasks
// 1.2/1.3) provide PARAMS; models/main.qnt instantiates and runs it.
//
// Each transition comes in two forms sharing one set of guards: a
// parameterized `<name>At(args)` action (used by directed runs and,
// later, the ITF replayer) and a nondet wrapper for random simulation.
//
// Every transition carries its evidence status in EVIDENCE (design D2; ADR-0002):
// BoardExercised means prior work drove this transition class on the
// board; Read means it stands on source/restool/manual reading and
// awaits phase 5. A failed board step against a Read transition means
// "claim was never verified", not "model wrong".
//
// Named invariants: none here — the phase-2 encodings live in
// core/invariants.qnt and models/main.qnt under baseline ids.
// TLA+ escalation: none.
module machine {
  import types.* from "./types"
  import containment.* from "./containment"
  import connect.* from "./connect"
  import create_allocate.* from "./create_allocate"
  import lifecycle.* from "./lifecycle"
  // Flat import (not `as iop`): the Apalache verify-path flattener drops a
  // nested-qualified name (`iop::VERB_OK` → QNT404), the same class of
  // limitation that keeps ALL_PARAMS in families/params.qnt.
  import ioctl_policy.* from "./ioctl_policy"

  // Per-family parameters (design D2; ADR-0002); values come from the family
  // modules when they instantiate this machine.
  const PARAMS: Family -> FamilyParams

  // dpmacs are DPC-born in the root and stay there (DPMAC-I1): their
  // runtime lifecycle is connect/disconnect, not create/move. Must be
  // non-empty — endpoint-picking actions assume at least one endpoint
  // object exists (true of the reference environment).
  const BOOT_DPMACS: Set[int]

  var s: CoreState

  // The §2 verb keys the last action emitted through the /dev/dprc.N ioctl
  // path (empty when the action issued no MC command, or ran on the board
  // side — kernel bind, VFIO, link). A string channel, not command ids: the
  // IOCTL_OK invariant in main.qnt reads each verb's ioctl_policy.VERB_OK,
  // so Apalache never folds the whitelist. Kept as its own variable, not a
  // CoreState field, so the reconciler's ITF view of `s` is untouched.
  // The keys match dpaa2-verify `ioctlpolicy.rs::verbs_of`.
  var lastVerbs: Set[str]

  // The `<fam> create` / `<fam> destroy` verb keys per family. Quint has no
  // string concatenation, so the full keys are matched out rather than built
  // from a family token (mirrors dpaa2-verify `adapter.rs::Family::as_str`).
  pure def createVerb(f: Family): str =
    match f {
      | Dprc => "dprc create"     | Dpni => "dpni create"
      | Dpmac => "dpmac create"   | Dpbp => "dpbp create"
      | Dpio => "dpio create"     | Dpcon => "dpcon create"
      | Dpmcp => "dpmcp create"   | Dpseci => "dpseci create"
      | Dpsw => "dpsw create"     | Dpdmux => "dpdmux create"
      | Dpaiop => "dpaiop create" | Dpci => "dpci create"
      | Dpdcei => "dpdcei create" | Dpdmai => "dpdmai create"
      | Dprtc => "dprtc create"   | Dpdbg => "dpdbg create"
    }

  pure def destroyVerb(f: Family): str =
    match f {
      | Dprc => "dprc destroy"     | Dpni => "dpni destroy"
      | Dpmac => "dpmac destroy"   | Dpbp => "dpbp destroy"
      | Dpio => "dpio destroy"     | Dpcon => "dpcon destroy"
      | Dpmcp => "dpmcp destroy"   | Dpseci => "dpseci destroy"
      | Dpsw => "dpsw destroy"     | Dpdmux => "dpdmux destroy"
      | Dpaiop => "dpaiop destroy" | Dpci => "dpci destroy"
      | Dpdcei => "dpdcei destroy" | Dpdmai => "dpdmai destroy"
      | Dprtc => "dprtc destroy"   | Dpdbg => "dpdbg destroy"
    }

  pure val dprc0: ObjId = { fam: Dprc, num: 0 }
  pure val dprc1: ObjId = { fam: Dprc, num: 1 }
  pure val dprtc0: ObjId = { fam: Dprtc, num: 0 }

  // Boot-born objects are on the bus already; hwId reuses the object
  // number (unique within a family — the only uniqueness the second id
  // space promises, §6.4). Runtime creates draw from nextHw = 100 up.
  pure def bootObj(parent: Option[ObjId], hw: int): ObjState = {
    parent: parent, owner: parent,
    plugged: true, busVisible: true, bind: Unbound,
    enabled: false, pristine: true, linkUp: false, allocatedBy: None,
    hwId: hw,
  }

  pure val bootIds: Set[ObjId] =
    Set(dprc0, dprc1, dprtc0)
      .union(BOOT_DPMACS.map(n => { fam: Dpmac, num: n }))

  pure def startNum(f: Family): int =
    if (f == Dprc) 2 else if (f == Dprtc) 1 else 0

  pure val rootPerms: Set[Permission] =
    Set(Spawn, Alloc, ObjCreate, IrqCfg, TopologyChanges)

  // Reference-environment init (dprc.md [verified]): dprc.0 (mc.global)
  // → dprc.1 (the root container Linux sees) holding the DPC-born
  // dpmacs and the DPL-born dprtc.0. The root has the default mask plus
  // TOPOLOGY_CHANGES (DPRC-I4).
  pure val initialState: CoreState = {
    objs: bootIds.mapBy(o =>
      if (o == dprc0) bootObj(None, o.num)
      else if (o == dprc1) bootObj(Some(dprc0), o.num)
      else bootObj(Some(dprc1), o.num)),
    dprcs: Map(
      dprc0 -> { icid: 0, perms: rootPerms, locked: false },
      dprc1 -> { icid: 1, perms: rootPerms, locked: false }
    ),
    conns: Set(),
    nextNum: FAMILIES.mapBy(f => startNum(f)),
    nextHw: 100,
  }

  action init = all {
    s' = initialState,
    lastVerbs' = Set(),
  }

  // The reference environment as a link scenario meets it
  // (docs/baseline/reference-environment.md): the same boot population as
  // `initialState`, plus the consumer child container dprc.2 and the boot
  // edge `dpni` ↔ `mac` a scenario must sever before it can use the port
  // itself. Additive — `init` and every module built on it are untouched.
  pure def wiredState(dpni: ObjId, mac: ObjId): CoreState = {
    // dprc.2 is listed *unplugged* in the parent's own listing
    // (reference-environment.md, "child, labeled, unplugged in the
    // parent's listing"), which is how the VPP container presents itself
    // to the root — plugged state here is the parent's view, not the
    // container's liveness.
    val dprc2 = { fam: Dprc, num: 2 }
    initialState
      .with("objs", initialState.objs
        .put(dprc2, bootObj(Some(dprc1), 2).with("plugged", false))
        // The consumer's own dpni. Its VFIO/VPP bind is deliberately not
        // modeled: no scenario probes it, and the container is never
        // entered — only the root-side edge it holds is.
        .put(dpni, bootObj(Some(dprc2), dpni.num)))
      .with("dprcs", initialState.dprcs
        // "options as root minus TOPOLOGY_CHANGES_ALLOWED" — which is why
        // topology commands for objects inside it run on the root.
        .put(dprc2, { icid: 2, perms: rootPerms.exclude(Set(TopologyChanges)),
                      locked: false }))
      .with("conns", Set(({ obj: dpni, port: 0 }, { obj: mac, port: 0 })))
      // Both id spaces already have boot occupants here: dprc.2 is the
      // child container, and the dpni space is taken up to dpni.1 —
      // dpni.0 is the total-deny management NIC and dpni.1 is this boot
      // object. A runtime create must not mint either number again.
      .with("nextNum", initialState.nextNum.set(Dprc, 3).set(Dpni, 2))
  }

  action initWiredAt(dpni: ObjId, mac: ObjId): bool = all {
    s' = wiredState(dpni, mac),
    lastVerbs' = Set(),
  }

  // Highest endpointPorts across the family modules (dpsw/dpdmux at
  // model scope). Apalache demands constant integer ranges, so the port
  // range is constant-then-filtered rather than sized per family.
  pure val MAX_ENDPOINT_PORTS = 2

  // Connect endpoints existing right now, one per port (§2 type.id.port).
  def candidateEndpoints: Set[Endpoint] =
    s.objs.keys().map(o =>
      0.to(MAX_ENDPOINT_PORTS - 1)
        .filter(p => p < PARAMS.get(o.fam).endpointPorts)
        .map(p => { obj: o, port: p })
    ).flatten()

  // --- forward order (§5) ---

  // Child containers are created under SPAWN (§1); identity (id, icid,
  // portal) is pool-assigned — restool cannot pin them, only a DPL can.
  action createContainerAt(parent: ObjId): bool = all {
    s.dprcs.keys().contains(parent),
    s.dprcs.get(parent).perms.contains(Spawn),
    not(lockedAnywhere(s, parent)),
    s' = createT(s, PARAMS, Dprc, parent),
    lastVerbs' = Set("dprc create"),
  }

  action createContainer = {
    nondet parent = s.dprcs.keys().oneOf()
    createContainerAt(parent)
  }

  action createObjectAt(fam: Family, c: ObjId): bool = all {
    fam != Dprc,
    canCreate(s, PARAMS, fam, c),
    s' = createT(s, PARAMS, fam, c),
    lastVerbs' = Set(createVerb(fam)),
  }

  action createObject = {
    nondet fam = FAMILIES.exclude(Set(Dprc)).oneOf()
    nondet c = s.dprcs.keys().oneOf()
    createObjectAt(fam, c)
  }

  // §5 step 3, the pre-plug mutation window (restool-expressible: dpni
  // update --mac-addr). Futile against a reset-on-bind consumer —
  // kernelBind restores pristine, exhibiting DPNI-I2.
  action preplugMutateAt(o: ObjId): bool = all {
    s.objs.keys().contains(o),
    o.fam != Dprc,
    not(s.objs.get(o).plugged),
    s' = setObj(s, o, s.objs.get(o).with("pristine", false)),
    // Only a dpni has a restool-expressible pre-plug mutation (`dpni
    // update --mac-addr`); other families emit no MC command here.
    lastVerbs' = if (o.fam == Dpni) Set("dpni update") else Set(),
  }

  action preplugMutate = {
    nondet o = s.objs.keys().oneOf()
    preplugMutateAt(o)
  }

  action assignChildAt(o: ObjId, dst: ObjId): bool = all {
    canMove(s, PARAMS, o, dst),
    s' = assignT(s, o, dst),
    // The single assign primitive renders as `dprc assign` (push down) or
    // `dprc unassign` (pull up) depending on the pre-state tree
    // (adapter.rs::drive_with); the verb catalogue offers both, and both
    // are whitelisted, so lastVerbs carries both keys — matching
    // ioctlpolicy.rs::verbs_of, which likewise cannot pick a direction.
    lastVerbs' = Set("dprc assign", "dprc unassign"),
  }

  action assignChild = {
    nondet o = s.objs.keys().oneOf()
    nondet dst = s.dprcs.keys().oneOf()
    assignChildAt(o, dst)
  }

  // plug is an assign-class operation, so the lock strip gates it too.
  action plugAt(o: ObjId): bool = all {
    s.objs.keys().contains(o),
    not(s.objs.get(o).plugged),
    match s.objs.get(o).parent {
      | Some(p) => not(lockedAnywhere(s, p))
      | None => false
    },
    s' = plugT(s, o),
    lastVerbs' = Set("dprc assign"),
  }

  action plug = {
    nondet o = s.objs.keys().oneOf()
    plugAt(o)
  }

  action unplugAt(o: ObjId): bool = all {
    s.objs.keys().contains(o),
    s.objs.get(o).plugged,
    // The board refuses `dprc assign --plugged=0` while a driver holds
    // the object: exit 240 (the 8-bit rendering of -EBUSY), the object
    // still plugged and the driver still bound (V-LINK-5 step 14, on a
    // bound/enabled/link-up netdev; the same refusal met earlier on a
    // driver-bound dpmcp in V-LIFE-DPIO-1's rev-1 teardown). That
    // answers dprc.md unknown 9 in the first of its three directions:
    // unplug is refused under a bound driver, not raced against it. The
    // model refuses only what restool refuses, so the bind must be
    // released first — unbind, then unplug.
    s.objs.get(o).bind == Unbound,
    // Unplugging a drawn pool object out from under its consumer is
    // not in the corpus — refused until a family doc settles it.
    s.objs.get(o).allocatedBy == None,
    match s.objs.get(o).parent {
      | Some(p) => not(lockedAnywhere(s, p))
      | None => false
    },
    s' = unplugT(s, o),
    lastVerbs' = Set("dprc assign"),
  }

  action unplug = {
    nondet o = s.objs.keys().oneOf()
    unplugAt(o)
  }

  // Kernel probe: bind + census draw from the consumer's own container
  // (DPRC-I1). An unsatisfiable draw leaves this action disabled — the
  // silent -EPROBE_DEFER loop (DPNI-I5) as refusal. Pooled families are
  // held by the allocator, not consumer drivers.
  action kernelBindAt(o: ObjId, mcps: Set[ObjId], bps: Set[ObjId],
                      cons: Set[ObjId]): bool = all {
    s.objs.keys().contains(o),
    s.objs.get(o).plugged,
    s.objs.get(o).busVisible,
    s.objs.get(o).bind == Unbound,
    PARAMS.get(o.fam).hasKernelDriver,
    not(PARAMS.get(o.fam).pooled),
    match s.objs.get(o).parent {
      | Some(c) => and {
          mcps.subseteq(freePool(s, PARAMS, c, Dpmcp)),
          bps.subseteq(freePool(s, PARAMS, c, Dpbp)),
          cons.subseteq(freePool(s, PARAMS, c, Dpcon)),
        }
      | None => false
    },
    mcps.size() == PARAMS.get(o.fam).draw.dpmcp,
    bps.size() == PARAMS.get(o.fam).draw.dpbp,
    cons.size() == PARAMS.get(o.fam).draw.dpcon,
    // The probe runs either way — the guards above are what the driver
    // needs to *attempt* it. Where the reference pair cannot hot-bind
    // this family (ADR-0008) the attempt fails inside the kernel and
    // the driver releases everything it took: no bind, no draw, no
    // trace of it in MC state.
    s' = if (PARAMS.get(o.fam).hotBindAvailable)
           kernelBindT(s, PARAMS, o, mcps.union(bps).union(cons))
         else s,
    // The kernel probes on its own — no restool/MC command crosses the
    // ioctl path here (nor for the other board-driven transitions below).
    lastVerbs' = Set(),
  }

  // Draw sets are built from single picks, not powersets: every family
  // census draws at most 1 per pool family (FamilyParams.draw), and
  // powerset nondet is what made Apalache intractable. Extend to
  // multi-picks only when a family module actually draws more.
  action kernelBind = {
    nondet o = s.objs.keys().oneOf()
    nondet mcp = s.objs.keys().oneOf()
    nondet bp = s.objs.keys().oneOf()
    nondet con = s.objs.keys().oneOf()
    kernelBindAt(o,
      if (PARAMS.get(o.fam).draw.dpmcp == 0) Set() else Set(mcp),
      if (PARAMS.get(o.fam).draw.dpbp == 0) Set() else Set(bp),
      if (PARAMS.get(o.fam).draw.dpcon == 0) Set() else Set(con))
  }

  // VFIO claim: any family in the container, pooled ones included —
  // the DPDK regime draws zero from kernel pools (§3).
  action vfioBindAt(o: ObjId): bool = all {
    s.objs.keys().contains(o),
    o.fam != Dprc,
    s.objs.get(o).plugged,
    s.objs.get(o).busVisible,
    s.objs.get(o).bind == Unbound,
    s.objs.get(o).allocatedBy == None,
    s' = vfioBindT(s, o),
    lastVerbs' = Set(),
  }

  action vfioBind = {
    nondet o = s.objs.keys().oneOf()
    vfioBindAt(o)
  }

  action unbindAt(o: ObjId): bool = all {
    s.objs.keys().contains(o),
    s.objs.get(o).bind != Unbound,
    s' = unbindT(s, o),
    lastVerbs' = Set(),
  }

  action unbind = {
    nondet o = s.objs.keys().oneOf()
    unbindAt(o)
  }

  action connectEdgeAt(a: Endpoint, b: Endpoint): bool = all {
    canConnect(s, PARAMS, a, b),
    s' = connectT(s, a, b),
    lastVerbs' = Set("dprc connect"),
  }

  action connectEdge = {
    nondet a = candidateEndpoints.oneOf()
    nondet b = candidateEndpoints.oneOf()
    connectEdgeAt(a, b)
  }

  action disconnectEdgeAt(e: Endpoint): bool = all {
    connected(s, e),
    not(edgeOfDestroyOnly(s, e)),  // dpdmux downlink: destroy is the only teardown
    s' = disconnectT(s, e),
    lastVerbs' = Set("dprc disconnect"),
  }

  action disconnectEdge = {
    nondet e = candidateEndpoints.oneOf()
    disconnectEdgeAt(e)
  }

  // Bus rescan reaches root containers only and discards errors
  // (DPRC-I6, breaking): sync is not visibility.
  action rescanAt(c: ObjId): bool = all {
    isLinuxRoot(s, c),
    s' = rescanContainerT(s, c),
    // `dprc sync` writes the sysfs rescan node — no MC command (empty set).
    lastVerbs' = Set("dprc sync"),
  }

  action rescan = {
    nondet c = s.dprcs.keys().oneOf()
    rescanAt(c)
  }

  // Child containers refresh only via their own IRQ path when
  // autorescan is on (dprc.md unknown #12) — modeled as available; the
  // unknown is ledgered in phase 2.
  action childIrqRefreshAt(c: ObjId): bool = all {
    s.dprcs.keys().contains(c),
    not(isLinuxRoot(s, c)),
    not(isMcGlobal(s, c)),
    s' = rescanContainerT(s, c),
    lastVerbs' = Set(),
  }

  action childIrqRefresh = {
    nondet c = s.dprcs.keys().oneOf()
    childIrqRefreshAt(c)
  }

  // Post-probe pool draws (§3 census, last row): e.g. concurrent
  // /dev/dprc.N openers each hold a dpmcp, returned on close.
  action allocateAt(consumer: ObjId, p: ObjId): bool = all {
    s.objs.keys().contains(consumer),
    s.objs.get(consumer).bind == BoundKernel,
    match s.objs.get(consumer).parent {
      | Some(c) => freePool(s, PARAMS, c, p.fam).contains(p)
      | None => false
    },
    s' = markAllocated(s, consumer, Set(p)),
    lastVerbs' = Set(),
  }

  action allocate = {
    nondet consumer = s.objs.keys().oneOf()
    nondet p = s.objs.keys().oneOf()
    allocateAt(consumer, p)
  }

  action freeAt(p: ObjId): bool = all {
    s.objs.keys().contains(p),
    s.objs.get(p).allocatedBy != None,
    // No MC reset on free — the object returns to the pool dirty
    // (DPBP-I3, DPMCP-I3): pristine keeps whatever it was.
    s' = setObj(s, p, s.objs.get(p).with("allocatedBy", None)),
    lastVerbs' = Set(),
  }

  action free = {
    nondet p = s.objs.keys().oneOf()
    freeAt(p)
  }

  // §5 step 7: enable is always consumer-side — restool enables nothing
  // in any family; a restool-only object is created-but-never-enabled.
  action enableAt(o: ObjId): bool = all {
    s.objs.keys().contains(o),
    s.objs.get(o).bind != Unbound,
    not(s.objs.get(o).enabled),
    s' = setObj(s, o, s.objs.get(o).with("enabled", true)
                                   .with("pristine", false)),
    lastVerbs' = Set(),
  }

  action enable = {
    nondet o = s.objs.keys().oneOf()
    enableAt(o)
  }

  action disableAt(o: ObjId): bool = all {
    s.objs.keys().contains(o),
    s.objs.get(o).enabled,
    s' = setObj(s, o, s.objs.get(o).with("enabled", false)),
    lastVerbs' = Set(),
  }

  action disable = {
    nondet o = s.objs.keys().oneOf()
    disableAt(o)
  }

  // set-locked strips ops from the subtree below; toggling c itself is
  // done from above, so only ancestors strictly above c gate it
  // (DPRC-I11, board-pending).
  action setLockedAt(c: ObjId, v: bool): bool = all {
    s.dprcs.keys().contains(c),
    not(isMcGlobal(s, c)),
    match s.objs.get(c).parent {
      | Some(p) => not(lockedAnywhere(s, p))
      | None => false
    },
    s' = s.with("dprcs", s.dprcs.set(c, s.dprcs.get(c).with("locked", v))),
    lastVerbs' = Set("dprc set-locked"),
  }

  action setLocked = {
    nondet c = s.dprcs.keys().oneOf()
    nondet v = Set(true, false).oneOf()
    setLockedAt(c, v)
  }

  // Environment: PHY reality flows up, peer requests flow down — link
  // state is a different variable from connection state (DPMAC-I4/I5).
  action linkChangeAt(o: ObjId): bool = all {
    s.objs.keys().contains(o),
    PARAMS.get(o.fam).endpointPorts > 0,
    s' = setObj(s, o, s.objs.get(o).with("linkUp",
                        not(s.objs.get(o).linkUp))),
    lastVerbs' = Set(),
  }

  action linkChange = {
    nondet o = s.objs.keys().oneOf()
    linkChangeAt(o)
  }

  // Teardown destroy (§5). restool refuses driver-bound objects, but
  // the in_use check reads root-container sysfs only — child-container
  // and VFIO-bound objects pass it (dpdmux.md); MC-side destroy under a
  // bound driver is the unguarded race dpni.md records. The model
  // refuses only what restool actually refuses. Connected endpoints are
  // not checked (dpci.md unknown #2): edges vanish with the object.
  action destroyAt(o: ObjId): bool = all {
    s.objs.keys().contains(o),
    not(isMcGlobal(s, o)),
    match s.objs.get(o).parent {
      | Some(p) => and {
          not(lockedAnywhere(s, p)),
          not(isLinuxRoot(s, p) and or {
            s.objs.get(o).bind == BoundKernel,
            s.objs.get(o).allocatedBy != None,
          }),
        }
      | None => false
    },
    // Destroy authority is creator-bound (ADR-0007 §2): the manual's
    // *_DESTROY sections demand the token of the container that created
    // the object, and the board refused `dpni destroy` on an object
    // moved away from its (already destroyed) creator — with restool
    // exiting 0 over the MC "No privilege" error, so only read-back saw
    // it (DPMAC-I8). Repatriating restores authority.
    s.objs.get(o).owner == s.objs.get(o).parent,
    // A container destroy handles residents by ownership (V-DPRC-1 both
    // sittings): residents the container created are released with it;
    // foreign residents are evicted one hop up, not destroyed. Every
    // resident must be unbound, undrawn and not itself a dprc. The plugged
    // fence splits by ownership: an OWNED resident MAY be plugged — the
    // board cascade-destroyed a scratch container holding a plugged owned
    // dpbp with no refusal from MC or restool (V-DPRC-7 rev 1 anchor,
    // 2026-09-13) — while a FOREIGN (assigned-in) resident stays
    // unplugged-only, since the wider evict shape is still unobserved and
    // NXP's own teardown tooling empties containers first (ADR-0007).
    if (o.fam == Dprc)
      residents(s, o).forall(r => and {
        r.fam != Dprc,
        s.objs.get(r).bind == Unbound,
        s.objs.get(r).allocatedBy == None,
        // owned => plugged allowed; foreign => must be unplugged
        s.objs.get(r).owner == Some(o) or not(s.objs.get(r).plugged),
      })
    else true,
    s' = destroyT(s, o),
    lastVerbs' = Set(destroyVerb(o.fam)),
  }

  action destroy = {
    nondet o = s.objs.keys().oneOf()
    destroyAt(o)
  }

  // The boot dpmac recreate (V-FLIP-DPMAC-1 probe rev1; bead
  // dpaa2-controlplane-lah.26): the MC re-creates a destroyed boot dpmac
  // inside the DPC with `dpmac create --mac-id=n`, answering id n, so the
  // object returns with its own number and hwId (createT would mint
  // nextHw). It lands unplugged, unlike the boot-born object. A mac id
  // outside the boot set is refused (DPMAC-I1); generic dpmac create
  // stays refused (creatable false).
  action recreateBootDpmacAt(n: int): bool = all {
    BOOT_DPMACS.contains(n),
    not(s.objs.keys().contains({ fam: Dpmac, num: n })),
    // The root must still exist: destroying dprc1 cascades its dpmacs away.
    s.dprcs.keys().contains(dprc1),
    not(lockedAnywhere(s, dprc1)),
    s' = setObj(s, { fam: Dpmac, num: n },
      bootObj(Some(dprc1), n).with("plugged", false).with("busVisible", false)),
    lastVerbs' = Set("dpmac create"),
  }

  action recreateBootDpmac = {
    nondet n = BOOT_DPMACS.oneOf()
    recreateBootDpmacAt(n)
  }

  action step = any {
    createContainer, createObject, preplugMutate, assignChild, plug,
    unplug, kernelBind, vfioBind, unbind, connectEdge, disconnectEdge,
    rescan, childIrqRefresh, allocate, free, enable, disable, setLocked,
    linkChange, destroy, recreateBootDpmac,
  }

  // Per-transition evidence (design D2; ADR-0002). Anchors are the object-model.md
  // claims each transition renders; [verified] means board-exercised by
  // prior work.
  pure val EVIDENCE: str -> Evidence = Map(
    "createContainer" -> BoardExercised, // dprc.2 provisioning (dprc.md [verified])
    "createObject" -> BoardExercised,    // dpni case C1 [verified]
    "preplugMutate" -> Read,             // update --mac-addr futility (DPNI-I2 [read])
    "assignChild" -> BoardExercised,     // parent↔child moves in C1 (DPRC-I3)
    "plug" -> BoardExercised,            // bind trigger (DPRC-I2 [verified])
    "unplug" -> BoardExercised,          // C1 teardown [verified]
    "kernelBind" -> BoardExercised,      // fsl_dpaa2_eth probe (C1 [verified])
    "vfioBind" -> BoardExercised,        // VPP child container [verified]
    "unbind" -> Read,                    // unbind-side resets best-effort/version-gated
    "connectEdge" -> BoardExercised,     // dpni↔dpmac, cross-container dpni↔dpni (DPNI-I3/I9)
    "disconnectEdge" -> BoardExercised,  // dpmac runtime lifecycle (DPMAC-I1)
    "rescan" -> BoardExercised,          // root-only reach (DPRC-I6)
    "childIrqRefresh" -> Read,           // autorescan IRQ path (dprc.md unknown #12)
    "allocate" -> Read,                  // pool claim paths from kernel source
    "free" -> Read,                      // dirty return (DPBP-I3, DPMCP-I3)
    "enable" -> BoardExercised,          // consumer enable via kernel/VPP [verified]
    "disable" -> Read,
    "setLocked" -> Read,                 // DPRC-I11 board-pending
    "linkChange" -> BoardExercised,      // link work on flagged ports (DPMAC-I4/I5)
    "destroy" -> BoardExercised,         // C1 teardown [verified]
    "recreateBootDpmac" -> BoardExercised // V-FLIP-DPMAC-1 probe rev1 (lah.26)
  )
}
