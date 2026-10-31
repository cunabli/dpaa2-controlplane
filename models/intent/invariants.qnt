// The plan relationships design D6 (ADR-0004) wants unrepresentable in Rust, first
// stated here as named predicates over the derived `Plan` (openspec change
// `intent-layer`, design D6; spec.md "Plan relationships are unrepresentable
// if wrong"). D6 (ADR-0004) locks edges, resource-container (dprc) memberships, companions, emission
// order, key identity, and provenance closure by construction; the Rust type
// surface (task 3.1) transcribes what these predicates prove, so a
// free-standing companion, a dpmac at a pseudo-wire end, a double-connected
// dpni, or an Isolated tenant's object outside its own dprc is not a value the
// plan type admits. Each `INTENT_In` cites its evidence anchor and names what
// the Rust constructor makes unrepresentable.
//
// The ids `INTENT_I*` are this change's own; the ledger rows that tie
// them to the baseline invariants live in `models/COVERAGE.md`'s
// intent-invariants section (task 5.1) and are linted by R12.
//
// Named invariants: containmentByTenant … isolatedContainerPrivate
//   (ids below); planInvariants gathers I1–I6 over any Plan,
//   compileInvariants gathers I7–I9 over (intent, inventory).
//   positionIndependence (INTENT_I10, task 3.3d) is a standalone
//   (intent, inventory) law wired into intent/alphabet.qnt `intentInvariants`.
// Apalache-marked subset: feasibleAgainstCeilings, companionCountsByRegime and
//   isolatedContainerPrivate (INTENT_I7/I8/I9) — collected as intent/alphabet.qnt `compileLaws`, defined
//   for Apalache but simulator-only today: the translation succeeds, the
//   front-end heap does not (intent/alphabet.qnt header; bead
//   dpaa2-controlplane-gqf.26, task 1.5).
module intent_invariants {
  import types.* from "../core/types"           // Family, Option, Permission, ObjId
  import companions as comp from "../core/companions" // comp::Regime, comp::companionDraw (ADR-0012)
  import intent_types.* from "./types"           // Intent, Inventory, KERNEL, DERIVED_FAMILIES
  import intent_derive.* from "./derive"         // Plan, ObjectKey, PlannedObject, AttachPoint, Edge, derive, sizeTenant, dprtcKey
  import intent_refuse.* from "./refuse"         // compile, Compiled, Warning
  import dpni.* from "../families/dpni"          // KERNEL_PROFILE, PMD_PROFILE (dpni-typestate design D3 profile law)

  // ---- helpers ----

  pure def objKeys(p: Plan): Set[ObjectKey] = p.objs.map(o => o.key)

  pure def objByKey(p: Plan, k: ObjectKey): Option[PlannedObject] =
    p.objs.fold(None, (acc, o) => if (o.key == k) Some(o) else acc)

  pure def countOf(p: Plan, tenant: str, fam: Family): int =
    p.objs.filter(o => o.key.tenant == tenant and o.key.family == fam).size()

  pure def ordinalsOf(p: Plan, tenant: str, fam: Family): Set[int] =
    p.objs.filter(o => o.key.tenant == tenant and o.key.family == fam).map(o => o.key.ordinal)

  // Position of a key in the emission order, or -1 if absent (copied from
  // main.qnt to avoid a circular import: main.qnt imports this module).
  pure def keyIndex(order: List[ObjectKey], k: ObjectKey): int =
    order.foldl({ i: 0, found: -1 }, (acc, x) =>
      { i: acc.i + 1, found: if (acc.found >= 0) acc.found else if (x == k) acc.i else -1 }).found

  pure def attachPointsOf(e: Edge): Set[AttachPoint] = Set(e.a, e.b)

  // The four companion families D6/ADR-0012 derive; their rule name is the
  // lowercase family name the derivation keys their provenance node by.
  pure val COMPANION_FAMS: Set[Family] = Set(Dpio, Dpbp, Dpmcp, Dpcon)
  pure def companionRule(f: Family): str =
    if (f == Dpio) "dpio" else if (f == Dpbp) "dpbp" else if (f == Dpmcp) "dpmcp" else "dpcon"

  // AttachPoint shape predicates (object-model.md §2 edge table).
  pure def isMac(en: AttachPoint): bool = match en { | MacAttach(_) => true | _ => false }
  pure def isFam(en: AttachPoint, f: Family): bool = match en { | ObjectAttach(x) => x.key.family == f | _ => false }
  // An edge matches an unordered pair of end predicates (§2 edges are ↔).
  pure def edgeMatches(e: Edge, pa: (AttachPoint) => bool, pb: (AttachPoint) => bool): bool =
    (pa(e.a) and pb(e.b)) or (pa(e.b) and pb(e.a))

  // The multiset of every edge endpoint, and how often a given end occurs.
  pure def allAttachPoints(p: Plan): List[AttachPoint] =
    p.edges.fold([], (acc, e) => acc.append(e.a).append(e.b))
  pure def attachPointCount(p: Plan, en: AttachPoint): int =
    allAttachPoints(p).foldl(0, (acc, x) => if (x == en) acc + 1 else acc)
  pure def attachPointsSet(p: Plan): Set[AttachPoint] =
    p.edges.fold(Set(), (acc, e) => acc.union(attachPointsOf(e)))

  // An ObjectAttach is well-formed: its key exists and its family/port surface is
  // a dpni (port 0), a dpsw interface (port within the switch's num_ifs), or a
  // dpdmux interface (port 0 the uplink, 1..num_ifs the downlinks; DPDMUX-I8).
  pure def attachPointWellFormed(p: Plan, en: AttachPoint): bool =
    match en {
      | MacAttach(_) => true
      | ObjectAttach(x) => and {
          objKeys(p).contains(x.key),
          match x.key.family {
            | Dpni => x.port == 0
            | Dpsw => match objByKey(p, x.key) {
                | Some(o) => match o.attributes { | DpswAttrs(a) => x.port >= 0 and x.port < a.numIfs | _ => false }
                | None => false
              }
            | Dpdmux => match objByKey(p, x.key) {
                | Some(o) => match o.attributes { | DpdmuxAttrs(a) => x.port >= 0 and x.port <= a.cfg.numIfs | _ => false }
                | None => false
              }
            | _ => false
          },
        }
    }

  // ---- containmentByTenant (INTENT_I1): every object sits in a real container ----
  // object-model.md §1 (the DPRC tree); dprc.md (child DPRC per tenant);
  // ADR-0001 §4 (dprc.1 is the kernel's, never a named tenant). Task 2.6c
  // widened this from "every non-kernel object in its OWN child dprc" to "in
  // SOME child dprc that exists": a Restricted tenant draws inside its holder's
  // dprc, so its objects carry the holder's container while keeping their own
  // key. What every object still obeys, plan-only: the kernel's own objects are
  // in Root, a child dprc marker is in Root at ordinal 1, no non-kernel object
  // floats free in Root, and no dpmac or dpdbg is ever a derived object. The
  // per-tenant correspondence (which container is whose) is the intent-aware
  // INTENT_I8; the preserved sole-tenancy of an Isolated container is
  // INTENT_I9. ponytail: a Restricted kernel-netlink drawer pooling the
  // reserved kernel would place objects in Root and is out of this plan-only
  // predicate's reach — INTENT_I8 asserts its placement intent-aware, and no
  // exercised intent (alphabet tenants are never kernel-netlink) derives one.
  pure def containmentByTenant(p: Plan): bool =
    val ks = objKeys(p)
    p.objs.forall(o => and {
      (o.key.tenant != KERNEL and o.key.family != Dprc) implies
        match o.container {
          | Child(x) => ks.contains({ tenant: x, family: Dprc, ordinal: 1 })
          | Root => false
        },
      (o.key.tenant == KERNEL) implies o.container == Root,
      (o.key.family == Dprc) implies (o.container == Root and o.key.ordinal == 1),
      o.key.family != Dpmac,
      o.key.family != Dpdbg,
    })

  // ---- edgesTypedAndSingle (INTENT_I2): typed connect ends, no double connect ----
  // object-model.md §2 (edge table + "cardinality one"); DPNI-I9 (the
  // pseudo-wire). The Rust edge constructor takes the deriving construct as a
  // witness, so a dpmac↔dpmac edge, a dpmac at a link/wire end, or a second
  // peer on an already-connected end cannot be built.
  pure def edgesTypedAndSingle(p: Plan): bool = and {
    attachPointsSet(p).forall(en => attachPointCount(p, en) <= 1),
    p.edges.forall(e => and {
      not(isMac(e.a) and isMac(e.b)),
      attachPointWellFormed(p, e.a),
      attachPointWellFormed(p, e.b),
      (e.provenance.rule == "link-edge" or e.provenance.rule == "fabric-wire")
        implies (isFam(e.a, Dpni) and isFam(e.b, Dpni)),
      (e.provenance.rule == "port-edge")
        implies edgeMatches(e, en => isFam(en, Dpni), en => isMac(en)),
      (e.provenance.rule == "fabric-edge")
        implies edgeMatches(e, en => isFam(en, Dpsw), en => (isMac(en) or isFam(en, Dpni))),
      (e.provenance.rule == "dpdmux-uplink")
        implies edgeMatches(e, en => isFam(en, Dpdmux), en => isMac(en)),
      (e.provenance.rule == "dpdmux-downlink")
        implies edgeMatches(e, en => isFam(en, Dpdmux), en => isFam(en, Dpni)),
    }),
  }

  // ---- companionsOnlyDerived (INTENT_I3): companions only as a tenant's derivation ----
  // ADR-0012; design D6. A dpio/dpbp/dpmcp/dpcon exists only as its
  // tenant's count node, never free-standing; the Rust `Tenant`
  // constructor is the only producer of a companion, and its ordinal run is
  // exactly the node's value.
  pure def companionsOnlyDerived(p: Plan): bool =
    p.objs.forall(o =>
      COMPANION_FAMS.contains(o.key.family) implies
        val pk = { tenant: o.key.tenant, rule: companionRule(o.key.family), construct: "" }
        and {
          o.provenance == pk,
          p.provenance.keys().contains(pk),
          countOf(p, o.key.tenant, o.key.family) == p.provenance.get(pk).value,
          ordinalsOf(p, o.key.tenant, o.key.family) == 1.to(p.provenance.get(pk).value),
        })

  // ---- emissionOrderLawful (INTENT_I4): emission order ----
  // object-model.md §5 step 1 (pool companions before tenant objects);
  // ADR-0012 (a kernel dpio draws a dpmcp, so dpio precedes dpmcp). Order is
  // a property of the Rust constructors, not a post-hoc sort.
  pure def emissionOrderLawful(p: Plan): bool =
    val ks = objKeys(p)
    and {
      p.order.length() == p.objs.size(),
      p.order.foldl(Set(), (acc, k) => acc.union(Set(k))) == ks,
      p.order.nth(0) == dprtcKey,
      // the child DPRC precedes every other key of its tenant
      ks.forall(k1 => ks.forall(k2 =>
        (k1.family == Dprc and k2.tenant == k1.tenant and k2 != k1)
          implies keyIndex(p.order, k1) < keyIndex(p.order, k2))),
      // every pool companion precedes the tenant objects that draw it
      ks.forall(k1 => ks.forall(k2 =>
        (COMPANION_FAMS.contains(k1.family) and Set(Dpni, Dpseci, Dpsw, Dpdmux).contains(k2.family)
         and k2.tenant == k1.tenant)
          implies keyIndex(p.order, k1) < keyIndex(p.order, k2))),
      // in the kernel, every dpio precedes every dpmcp (its forgotten draw)
      ks.forall(k1 => ks.forall(k2 =>
        (k1.tenant == KERNEL and k1.family == Dpio and k2.tenant == KERNEL and k2.family == Dpmcp)
          implies keyIndex(p.order, k1) < keyIndex(p.order, k2))),
    }

  // ---- keysAreIdentities (INTENT_I5): keys are identities, the label a name ----
  // ADR-0010 §4 as refined by ADR-0015 decision 13: the key is the identity, and the
  // label is the owning construct's name — bounded to the 15-char cap and lossless, not
  // a lossy projection. No two objects share a key, and every ordinal is 1-based; the
  // Rust `ObjectKey` is the map key, the label the re-association seam.
  pure def keysAreIdentities(p: Plan): bool = and {
    p.objs.size() == objKeys(p).size(),
    p.objs.forall(o => o.key.ordinal >= 1),
  }

  // ---- provenanceClosed (INTENT_I6): provenance is closed ----
  // design D6 (ADR-0004) (the tree reaches the construct and the anchor). Every provenance
  // reference resolves, every node carries an anchor, and the only rule that
  // may be Unmeasured today is "T"; a second unmeasured rule must be declared
  // in this predicate before it can appear in a plan. The Rust provenance
  // type is a closed DAG, not a dangling triple.
  pure def provenanceClosed(p: Plan): bool =
    val pk = p.provenance.keys()
    and {
      p.objs.forall(o => pk.contains(o.provenance)),
      p.edges.forall(e => pk.contains(e.provenance)),
      pk.forall(k => p.provenance.get(k).inputs.forall(i => pk.contains(i))),
      pk.forall(k => p.provenance.get(k).anchor != ""),
      pk.forall(k => (p.provenance.get(k).mark == Unmeasured) implies (p.provenance.get(k).rule == "T")),
    }

  // ---- feasibleAgainstCeilings (INTENT_I7): feasibility ----
  // ADR-0011 (the three-valued ceiling); design D2. A compile is either a
  // plan within every checkable ceiling (Counted/Observed) with an
  // UnknownCeiling warning for every non-zero Unknown family, or a non-empty
  // refusal set — never an empty refusal. The Rust `compile` returns a total
  // Result whose error branch is never empty.
  pure def feasibleAgainstCeilings(intent: Intent, inv: Inventory): bool =
    match compile(intent, inv) {
      | Ok(r) => DERIVED_FAMILIES.forall(fam =>
          val count = r.plan.objs.filter(o => o.key.family == fam).size()
          match inv.ceilings.get(fam) {
            | Counted(n) => count <= n
            | Observed(o) => count <= o.n
            | Unknown => (count > 0) implies r.warnings.contains(UnknownCeiling({ family: fam, needed: count }))
          })
      | Refused(rs) => rs.size() > 0
    }

  // ---- companionCountsByRegime (INTENT_I8): companion counts by dataplane ----
  // ADR-0012 via companionDraw. On a successful compile every tenant's
  // companion counts are the sizing's effective values, each effective value
  // is exactly the request plus the declared extra (0 when none), the dpio
  // request is exactly companionDraw's field (drawn with drawCpus, which is 0
  // for a child-resident kernel-netlink namespace and the online CPUs for the
  // root kernel), and every dpni carries at least T (poll-mode) or exactly cpus
  // (kernel) transmit queues. Task 2.6c adds container placement: every object
  // of a tenant (its child dprc marker aside, which always sits in Root) lives
  // in that tenant's container — a Restricted tenant's in its holder's, every
  // other's in its own. The Rust `Tenant` constructor draws these numbers and
  // places these objects, never the operator.
  pure def companionCountsByRegime(intent: Intent, inv: Inventory): bool =
    match compile(intent, inv) {
      | Ok(r) => intent.tenants.foldl(true, (acc, c) =>
          val s = sizeTenant(intent, inv, c)
          val reqDraw = if (c.dataplane == KernelNetlink) comp::companionDraw(comp::Kernel, s.drawCpus, 0, 1, s.dpnis)
                        else comp::companionDraw(comp::PollMode, 0, s.t, 1, s.dpnis)
          acc and and {
            countOf(r.plan, c.name, Dpio) == s.effectiveDpio.value,
            countOf(r.plan, c.name, Dpbp) == s.effectiveDpbp.value,
            countOf(r.plan, c.name, Dpmcp) == s.effectiveDpmcp.value,
            countOf(r.plan, c.name, Dpcon) == s.effectiveDpcon.value,
            s.effectiveDpio.value == s.effectiveDpio.request + extraOf(intent, c.name, Dpio),
            s.effectiveDpbp.value == s.effectiveDpbp.request + extraOf(intent, c.name, Dpbp),
            s.effectiveDpmcp.value == s.effectiveDpmcp.request + extraOf(intent, c.name, Dpmcp),
            s.effectiveDpcon.value == s.effectiveDpcon.request + extraOf(intent, c.name, Dpcon),
            s.effectiveDpio.request == reqDraw.dpio,
            r.plan.objs.forall(o => (o.key.tenant == c.name and o.key.family == Dpni) implies
              match o.attributes {
                | DpniAttrs(a) => and {
                    // bead guu.4a: an accepted intent's every dpni numQueues lands in
                    // the dpni.qnt 1-NUM_QUEUES_HI envelope (dpni_lifecycle inRange
                    // inlined; that module is not imported here, but the shared bound
                    // NUM_QUEUES_HI is) — the two-sided closure of rule 7's
                    // QueueEnvelopeExceeded fences.
                    a.cfg.numQueues == 0 or (a.cfg.numQueues >= 1 and a.cfg.numQueues <= NUM_QUEUES_HI),
                    if (c.dataplane == KernelNetlink) a.cfg.numQueues == s.cpus else a.cfg.numQueues >= s.t,
                    // the profile follows the binding consumer (dpni-typestate design D3;
                    // spec scenario "Profile follows the binding consumer")
                    if (c.dataplane == KernelNetlink) a.cfg.options == KERNEL_PROFILE else a.cfg.options == PMD_PROFILE,
                  }
                | _ => false
              }),
            r.plan.objs.forall(o => (o.key.tenant == c.name and o.key.family != Dprc) implies
              o.container == containerOf(c)),
          })
      | Refused(_) => true
    }

  // ---- isolatedContainerPrivate (INTENT_I9): an Isolated container is sole-tenant ----
  // The preserved old guarantee (task 2.6c): before pooling existed, every
  // tenant owned its child dprc alone. That still holds for the default —
  // an Isolated tenant's objects live only in its own container, and no other
  // tenant's objects appear there. Pooling relaxes this for a Public holder's
  // container (a Restricted drawer co-resides), never for an Isolated one:
  // a holder must be Public, so an Isolated container is never a pool target.
  // The Rust `Tenant` constructor keeps an Isolated child dprc private by
  // construction.
  pure def isolatedContainerPrivate(intent: Intent, inv: Inventory): bool =
    match compile(intent, inv) {
      | Ok(r) => intent.tenants.foldl(true, (acc, c) =>
          acc and ((c.isolation == Isolated) implies and {
            r.plan.objs.forall(o => (o.key.tenant == c.name and o.key.family != Dprc)
              implies o.container == Child(c.name)),
            r.plan.objs.forall(o => (o.container == Child(c.name)) implies o.key.tenant == c.name),
          }))
      | Refused(_) => true
    }

  // ---- positionIndependence (INTENT_I10): names, not positions, are identity ----
  // ADR-0015 decision 5 (task 3.3d, bead gqf.46): the enforceable guarantee is
  // not that the MC handle N is stable but that no plan key or emission ordinal is
  // ever derived from a construct's position in the document — reordering cosmetic
  // `[tenant.<name>]` / `[port.<name>]` / `[link.<name>]` / `[fabric.<name>]` tables never rewires hardware,
  // renumbers a dpni, or reorders emission. Reversal is the witness permutation: for
  // a list of >=2 any position-derived key moves under it, so compiling the reversed
  // intent must yield the IDENTICAL Compiled — the same plan (keys, wiring, emission
  // order, provenance) on the accepted arm, the same refusal set on the refused arm.
  // Every name-keyed document-ordered list is permuted (tenants and fabrics too, so a
  // tenant reorder cannot leak through the emission order); crypto is exempt (ADR-0015
  // decision 4 / task 2.6e: declaration order IS the dpseci ordinal), so it is not
  // permuted. The Rust pairing/conformance test (task 3.4) is the conformance twin;
  // here it is a checkable law over every alphabet intent.
  pure def positionIndependence(intent: Intent, inv: Inventory): bool =
    val reversed = intent
      .with("tenants", intent.tenants.foldl([], (acc, t) => [t].concat(acc)))
      .with("ports", intent.ports.foldl([], (acc, p) => [p].concat(acc)))
      .with("links", intent.links.foldl([], (acc, l) => [l].concat(acc)))
      .with("fabrics", intent.fabrics.foldl([], (acc, f) => [f].concat(acc)))
      .with("sharedUplinks", intent.sharedUplinks.foldl([], (acc, u) => [u].concat(acc)))
    compile(intent, inv) == compile(reversed, inv)

  // ---- dpswDerivationLawful (dpsw-typestate task 2.2): every derived dpsw is bindable and sized ----
  // On an accepted compile, every Dpsw plan object carries the DPSW-I1 kernel-
  // bindability triplet (ctrlIf, perFdbFlooding, perFdbBroadcast all true,
  // models/families/dpsw.qnt), one FDB per interface (maxFdbs == numIfs), at least
  // one interface (numIfs >= 1 — the EmptyFabric refusal fences the 0-port switch),
  // a member count within the max_fdbs u8 field envelope (maxFdbs <= MAX_FDBS — the
  // FabricMemberOverflow refusal fences the 256th member, dpsw-hardening design D2),
  // and a max_fdb_entries in 1..MAX_FDB_ENTRIES (derive.qnt) — never the forbidden 0.
  // The companion per-forwarder count law is companionCountsByRegime (INTENT_I8), not
  // duplicated here. A refused intent has no plan to check.
  pure def dpswDerivationLawful(intent: Intent, inv: Inventory): bool =
    match compile(intent, inv) {
      | Ok(r) => r.plan.objs.forall(o =>
          (o.key.family == Dpsw) implies
            match o.attributes {
              | DpswAttrs(a) => and {
                  a.ctrlIf, a.perFdbFlooding, a.perFdbBroadcast,
                  a.maxFdbs == a.numIfs,
                  a.numIfs >= 1,
                  a.maxFdbs <= MAX_FDBS,
                  a.maxFdbEntries >= 1 and a.maxFdbEntries <= MAX_FDB_ENTRIES,
                }
              | _ => false
            })
      | Refused(_) => true
    }

  // ---- the two rungs ----

  pure def planInvariants(p: Plan): bool = and {
    containmentByTenant(p), edgesTypedAndSingle(p), companionsOnlyDerived(p), emissionOrderLawful(p), keysAreIdentities(p), provenanceClosed(p),
  }
  pure def compileInvariants(intent: Intent, inv: Inventory): bool = and {
    feasibleAgainstCeilings(intent, inv), companionCountsByRegime(intent, inv), isolatedContainerPrivate(intent, inv),
  }
}
