// Entry point of the intent corpus (openspec change `intent-layer`): the
// directed `<what>Test` runs that pin the vocabulary, the reference
// inventory, and — from task 1.2 on — the derivation and its refusals.
//
//   pnpm exec quint test models/intent/main.qnt --main=intent_main
//
// `pnpm model:test` now covers these directed runs alongside the core corpus.
//
// Named invariants: containmentByTenant … isolatedContainerPrivate
//   (ids in intent/invariants.qnt); planInvariants /
//   compileInvariants gather them, pinned by the planInvariantsHoldTest /
//   compileInvariantsHoldTest / invariantsBiteTest runs below.
// Apalache-marked subset: feasibleAgainstCeilings, companionCountsByRegime and
//   isolatedContainerPrivate (INTENT_I7/I8/I9) — collected as
//   intent/alphabet.qnt `compileLaws`; simulator-only today (heap wall — see
//   intent/alphabet.qnt header).
module intent_main {
  import types.* from "../core/types"
  import intent_types.* from "./types"
  import intent_inventory.* from "./inventory"
  import intent_derive.* from "./derive"
  import intent_refuse.* from "./refuse"
  import intent_invariants.* from "./invariants"
  import dpdmux_lifecycle as dmx from "../families/dpdmux_lifecycle"

  // ---- shared helpers for the derivation runs (task 1.2) ----

  pure def objsOfFam(p: Plan, name: str, fam: Family): Set[PlannedObject] =
    p.objs.filter(o => o.key.tenant == name and o.key.family == fam)
  pure def countFam(p: Plan, name: str, fam: Family): int =
    objsOfFam(p, name, fam).size()
  // keyIndex (position of a key in the emission order, or -1) comes from
  // intent_invariants via the flat import above.

  // ---- shared helpers for the refusal runs (task 1.3) ----

  pure def refusedWith(c: Compiled, pred: (Refusal) => bool): bool =
    match c { | Refused(rs) => rs.exists(pred) | _ => false }
  pure def refusalSet(c: Compiled): Set[Refusal] =
    match c { | Refused(rs) => rs | _ => Set() }

  // Inventory variants: one ceiling replaced, or dpmac.7 made DPL-foreign.
  pure def invWithCeiling(fam: Family, ceil: Ceiling): Inventory =
    REF_INVENTORY.with("ceilings", REF_INVENTORY.ceilings.put(fam, ceil))
  // A static dpbp bracket below a 6-dpbp draw; rule 10 reads brackets only (V-CEIL-1).
  pure val dpbpBracket5: Ceiling = Observed({ n: 5, provenance: "model-only: a static dpbp bracket of 5" })
  pure val invWithForeignDpmac7: Inventory =
    REF_INVENTORY.with("dpmacs", REF_INVENTORY.dpmacs.put(7, REF_INVENTORY.dpmacs.get(7).with("avail", Foreign("dpl"))))
  // dpmac.4 bumped to 40G so a 40G port refuses on the unseeded rate class
  // alone, not on OverRate — the board has no 40G nic, this is a test fixture.
  pure val invWith40GMac: Inventory =
    REF_INVENTORY.with("dpmacs", REF_INVENTORY.dpmacs.put(4, REF_INVENTORY.dpmacs.get(4).with("maxRate", 40000)))
  // Seven free 25G dpmacs so a poll tenant terminating seven of them anchors
  // cleanly (bead guu.4a): dpmacs 4/5/6 are free 25G in REF_INVENTORY, 20-23
  // are added here — a test fixture, not the reference board's six usable macs.
  pure val invSeven25G: Inventory =
    REF_INVENTORY.with("dpmacs", REF_INVENTORY.dpmacs
      .put(20, { id: 20, maxRate: 25000, ethIf: CAUI, linkType: LinkPhy, avail: Free })
      .put(21, { id: 21, maxRate: 25000, ethIf: CAUI, linkType: LinkPhy, avail: Free })
      .put(22, { id: 22, maxRate: 25000, ethIf: CAUI, linkType: LinkPhy, avail: Free })
      .put(23, { id: 23, maxRate: 25000, ethIf: CAUI, linkType: LinkPhy, avail: Free }))

  // ---- shared intent fragments ----

  pure val router: Tenant = { name: "router", dataplane: UserspacePoll, maxCores: 8, isolation: Isolated, from: NotRenamed }
  pure val kernel16: Tenant = kernelTenant(16)
  pure val wan0: Port = { name: "wan0", dpmac: 7, rate: 10000, tenant: Named("router"), from: NotRenamed }
  pure val wan1: Port = { name: "wan1", dpmac: 8, rate: 10000, tenant: Named("router"), from: NotRenamed }
  pure val routerIntent: Intent =
    { tenants: [router], ports: [wan0, wan1], links: [], fabrics: [], crypto: [], extras: Set(), sharedUplinks: [] }
  // A poll-mode router terminating two 10G ports and one 25G: T = 1 + 2 + 2 +
  // 5 = 10, a cross-class mix the worker formula prices but flags unmeasured
  // (design D3; ADR-0002). max_cores raised to 16 so T = 10 fits under the budget.
  pure val wan2: Port = { name: "wan2", dpmac: 4, rate: 25000, tenant: Named("router"), from: NotRenamed }
  pure val mixedClassIntent: Intent =
    { tenants: [router.with("maxCores", 16)], ports: [wan0, wan1, wan2],
      links: [], fabrics: [], crypto: [], extras: Set(), sharedUplinks: [] }

  // The intents the derivation/refusal runs exercise, factored out so the
  // task-1.4 invariant runs can assert planInvariants/compileInvariants on the
  // same plans (the runs' own assertions are unchanged).
  // An extra dpio riding on the poll router's 2·T: T = 5 ⇒ request 10, extra
  // 4 ⇒ effective 2·T + 4 = 14 (design D5; ADR-0003, the additive channel).
  pure val extraIntent: Intent =
    { tenants: [router], ports: [wan0, wan1], links: [], fabrics: [], crypto: [],
      extras: Set({ tenant: "router", family: Dpio, count: 4 }), sharedUplinks: [] }
  pure val kernelIntent: Intent =
    { tenants: [kernel16],
      ports: [{ name: "lan0", dpmac: 9, rate: 10000, tenant: Kernel, from: NotRenamed }],
      links: [], fabrics: [], crypto: [], extras: Set(), sharedUplinks: [] }
  pure val fabricCryptoIntent: Intent =
    { tenants: [kernel16, router],
      ports: [{ name: "p7", dpmac: 7, rate: 10000, tenant: Kernel, from: NotRenamed },
              { name: "p8", dpmac: 8, rate: 10000, tenant: Kernel, from: NotRenamed }],
      links: [],
      fabrics: [{ name: "lan", switching: Hardware, forwardedBy: "kernel",
                  members: [MPort("p7"), MPort("p8"), MTenant("router")], macTableSize: None, from: NotRenamed }],
      crypto: [{ tenant: "router", flows: 4 }],
      extras: Set(), sharedUplinks: [] }
  pure val softwareFabricIntent: Intent =
    { tenants: [kernel16, { name: "vpp", dataplane: UserspacePoll, maxCores: 8, isolation: Isolated, from: NotRenamed }],
      ports: [{ name: "p7", dpmac: 7, rate: 10000, tenant: Named("vpp"), from: NotRenamed },
              { name: "p8", dpmac: 8, rate: 10000, tenant: Named("vpp"), from: NotRenamed }],
      links: [],
      fabrics: [{ name: "br", switching: Software, forwardedBy: "vpp",
                  members: [MPort("p7"), MPort("p8"), MTenant("kernel")], macTableSize: None, from: NotRenamed }],
      crypto: [],
      extras: Set(), sharedUplinks: [] }
  pure val chainIntent: Intent =
    { tenants: [kernel16, { name: "vpp", dataplane: UserspacePoll, maxCores: 8, isolation: Isolated, from: NotRenamed }],
      ports: [{ name: "p7", dpmac: 7, rate: 10000, tenant: Named("vpp"), from: NotRenamed },
              { name: "p8", dpmac: 8, rate: 10000, tenant: Kernel, from: NotRenamed },
              { name: "p9", dpmac: 9, rate: 10000, tenant: Kernel, from: NotRenamed },
              { name: "p10", dpmac: 10, rate: 10000, tenant: Named("vpp"), from: NotRenamed }],
      links: [],
      fabrics: [{ name: "hw", switching: Hardware, forwardedBy: "kernel",
                  members: [MPort("p8"), MPort("p9")], macTableSize: None, from: NotRenamed },
                { name: "sw", switching: Software, forwardedBy: "vpp",
                  members: [MPort("p7"), MFabric("hw")], macTableSize: None, from: NotRenamed }],
      crypto: [],
      extras: Set(), sharedUplinks: [] }
  pure val hwInHwIntent: Intent =
    { tenants: [kernel16],
      ports: [{ name: "p8", dpmac: 8, rate: 10000, tenant: Kernel, from: NotRenamed },
              { name: "p9", dpmac: 9, rate: 10000, tenant: Kernel, from: NotRenamed }],
      links: [],
      fabrics: [{ name: "hw1", switching: Hardware, forwardedBy: "kernel", members: [MPort("p8")], macTableSize: None, from: NotRenamed },
                { name: "hw2", switching: Hardware, forwardedBy: "kernel", members: [MFabric("hw1"), MPort("p9")], macTableSize: None, from: NotRenamed }],
      crypto: [], extras: Set(), sharedUplinks: [] }
  pure val linkIntent: Intent =
    { tenants: [{ name: "routerA", dataplane: UserspacePoll, maxCores: 8, isolation: Isolated, from: NotRenamed },
                  { name: "routerB", dataplane: UserspacePoll, maxCores: 8, isolation: Isolated, from: NotRenamed }],
      ports: [], links: [{ name: "wire", interfaceA: Named("routerA"), interfaceB: Named("routerB"), from: NotRenamed }],
      fabrics: [], crypto: [], extras: Set(), sharedUplinks: [] }
  // The refused intents the compile-side runs exercise.
  pure val coreBudgetIntent: Intent = routerIntent.with("tenants", [router.with("maxCores", 4)])
  // A poll tenant terminating seven 25G ports derives T = 1 + 7·5 = 36 per-dpni
  // transmit queues, past the dpni.qnt 1-32 envelope (bead guu.4a). max_cores 36
  // clears the core budget, so QueueEnvelopeExceeded fires alone.
  pure val queueEnvelopeIntent: Intent =
    { tenants: [router.with("maxCores", 36)],
      ports: [{ name: "wan0", dpmac: 4, rate: 25000, tenant: Named("router"), from: NotRenamed },
              { name: "wan1", dpmac: 5, rate: 25000, tenant: Named("router"), from: NotRenamed },
              { name: "wan2", dpmac: 6, rate: 25000, tenant: Named("router"), from: NotRenamed },
              { name: "p1", dpmac: 20, rate: 25000, tenant: Named("router"), from: NotRenamed },
              { name: "p2", dpmac: 21, rate: 25000, tenant: Named("router"), from: NotRenamed },
              { name: "p3", dpmac: 22, rate: 25000, tenant: Named("router"), from: NotRenamed },
              { name: "p7", dpmac: 23, rate: 25000, tenant: Named("router"), from: NotRenamed }],
      links: [], fabrics: [], crypto: [], extras: Set(), sharedUplinks: [] }
  pure val infeasibleIntent: Intent =
    { tenants: [{ name: "a", dataplane: UserspacePoll, maxCores: 2, isolation: Isolated, from: NotRenamed },
                  { name: "b", dataplane: UserspacePoll, maxCores: 2, isolation: Isolated, from: NotRenamed },
                  { name: "d", dataplane: UserspacePoll, maxCores: 2, isolation: Isolated, from: NotRenamed }],
      ports: [], links: [], fabrics: [], crypto: [], extras: Set(), sharedUplinks: [] }
  pure val allViolationsIntent: Intent =
    { tenants: [router.with("maxCores", 4), kernel16],
      ports: [wan0, wan1, { name: "mgmt", dpmac: 17, rate: 1000, tenant: Kernel, from: NotRenamed }],
      links: [], fabrics: [], crypto: [], extras: Set(), sharedUplinks: [] }

  // ---- task 2.6c fixtures: isolation, pooling, the kernel link end ----

  // A declared kernel-netlink namespace terminating one 10G port: its own
  // child dprc, a cpus-queue dpni, and the child-resident kernel draw — dpio 0
  // (the per-CPU dpio service is kernel-global), dpbp/dpmcp one per dpni, dpcon
  // one per online CPU per dpni.
  pure val ns1: Tenant = { name: "ns1", dataplane: KernelNetlink, maxCores: 8, isolation: Isolated, from: NotRenamed }
  pure val nsIntent: Intent =
    { tenants: [ns1], ports: [{ name: "e0", dpmac: 9, rate: 10000, tenant: Named("ns1"), from: NotRenamed }],
      links: [], fabrics: [], crypto: [], extras: Set(), sharedUplinks: [] }
  // A DPDK secondary process (Restricted) pooling a public poll-mode primary:
  // the secondary's objects land in the primary's dprc and it derives no dprc
  // of its own.
  pure val primary: Tenant = { name: "primary", dataplane: UserspacePoll, maxCores: 8, isolation: Public, from: NotRenamed }
  pure val secondary: Tenant = { name: "secondary", dataplane: UserspacePoll, maxCores: 8, isolation: Restricted("primary"), from: NotRenamed }
  pure val pooledIntent: Intent =
    { tenants: [primary, secondary], ports: [], links: [], fabrics: [], crypto: [], extras: Set(), sharedUplinks: [] }
  // A pseudo-wire whose far end is the reserved kernel, never declared: the
  // kernel's link-end dpni is materialised in Root under the kernel draw rules.
  pure val kernelLinkIntent: Intent =
    { tenants: [{ name: "routerX", dataplane: UserspacePoll, maxCores: 8, isolation: Isolated, from: NotRenamed }],
      ports: [], links: [{ name: "wire", interfaceA: Named("routerX"), interfaceB: Kernel, from: NotRenamed }],
      fabrics: [], crypto: [], extras: Set(), sharedUplinks: [] }

  // bead dpaa2-controlplane-gbj: the quint-0.33 Rust sampler's minimal INTENT_I3/I8
  // trip. A kernel tenant terminates three 10G ports with a declared Dpcon extra of
  // 2; the kernel dpcon request is dpnis·cpus + np·numQueues = 3·16 + 3·16 = 96 and
  // the request/extra idiom (design D5; ADR-0003) folds it to value 98 — production
  // dpaa2-api parity: req 96, extra Some(2), val 98, 98 emitted. The Software fabric
  // (kernel-forwarded, one own-port member) adds no dpni. Before the MAX_DERIVED_COUNT
  // fix the emission fold truncated at 96 while the dpcon node reported 98, tripping
  // companionsOnlyDerived (INTENT_I3) and companionCountsByRegime (INTENT_I8).
  pure val gbjReproIntent: Intent =
    { tenants: [kernel16],
      ports: [{ name: "p1", dpmac: 9, rate: 10000, tenant: Kernel, from: NotRenamed },
              { name: "p2", dpmac: 4, rate: 10000, tenant: Kernel, from: NotRenamed },
              { name: "p3", dpmac: 8, rate: 10000, tenant: Kernel, from: NotRenamed }],
      links: [],
      fabrics: [{ name: "br", switching: Software, forwardedBy: "kernel",
                  members: [MPort("p1")], macTableSize: None, from: NotRenamed }],
      crypto: [],
      extras: Set({ tenant: "kernel", family: Dpcon, count: 2 }), sharedUplinks: [] }

  // The reference inventory reads as the spec's "Reserved and foreign
  // anchors are inventory facts" scenario says: dpmac.3 and dpmac.17
  // Reserved, dpni.0 Foreign, dpbp Counted, dpni Observed, dpcon Unknown.
  run refInventoryTest = all {
    match availabilityOf(REF_INVENTORY, { fam: Dpmac, num: 3 }) {
      | Reserved(_) => true
      | _ => false
    },
    match availabilityOf(REF_INVENTORY, { fam: Dpmac, num: 17 }) {
      | Reserved(_) => true
      | _ => false
    },
    availabilityOf(REF_INVENTORY, { fam: Dpmac, num: 7 }) == Free,
    availabilityOf(REF_INVENTORY, { fam: Dpni, num: 0 }) == Foreign("dpl"),
    availabilityOf(REF_INVENTORY, { fam: Dpni, num: 5 }) == Free,
    REF_INVENTORY.ceilings.get(Dpbp) == Counted(63),
    match REF_INVENTORY.ceilings.get(Dpni) {
      | Observed(o) => o.n == 18
      | _ => false
    },
    REF_INVENTORY.ceilings.get(Dpcon) == Unknown,
    REF_INVENTORY.ceilings.keys() == DERIVED_FAMILIES,
    // the DPC-born dpmacs of the reference environment, 3–10 and 17
    REF_INVENTORY.dpmacs.keys() == Set(3, 4, 5, 6, 7, 8, 9, 10, 17),
    REF_INVENTORY.dpmacs.get(7).maxRate == 10000,
    REF_INVENTORY.dpmacs.get(3).maxRate == 25000,
    kernelTenant(16).dataplane == KernelNetlink,
  }

  // A poll-mode router over two 10G ports: the child DPRC, two dpnis at
  // T = 5 transmit queues, the 2·T dpio / dpbp 2 / dpmcp 1 / dpcon 10
  // companion draws, the dpni↔dpmac edges, and the emission order.
  run pollModeRouterDeriveTest =
    val p = derive(routerIntent, REF_INVENTORY)
    all {
      p.objs.filter(o => o.key.family == Dprc) ==
        Set({ key: { tenant: "router", family: Dprc, ordinal: 1 }, container: Root,
              attributes: DprcAttrs({ options: DPRC_DEFAULT_OPTIONS }), provenance: { tenant: "router", rule: "dprc", construct: "" } }),
      countFam(p, "router", Dpni) == 2,
      objsOfFam(p, "router", Dpni).forall(o =>
        o.container == Child("router") and match o.attributes { | DpniAttrs(a) => a.cfg.numQueues == 5 | _ => false }),
      countFam(p, "router", Dpio) == 10,
      countFam(p, "router", Dpbp) == 2,
      countFam(p, "router", Dpmcp) == 1,
      countFam(p, "router", Dpcon) == 10,
      p.objs.filter(o => o.key.tenant == "router" and o.key.family != Dprc).forall(o => o.container == Child("router")),
      objsOfFam(p, "router", Dpio).map(o => o.key.ordinal) == 1.to(10),
      p.provenance.get({ tenant: "router", rule: "dpio", construct: "" }).value == 10,
      p.provenance.get({ tenant: "router", rule: "dpio", construct: "" }).request == 10,
      p.provenance.get({ tenant: "router", rule: "dpio", construct: "" }).extra == None,
      p.provenance.get({ tenant: "router", rule: "dpio", construct: "" }).inputs == Set({ tenant: "router", rule: "T", construct: "" }),
      p.provenance.get({ tenant: "router", rule: "T", construct: "" }).value == 5,
      p.provenance.get({ tenant: "router", rule: "T", construct: "" }).mark == Unmeasured,
      p.provenance.get({ tenant: "router", rule: "T", construct: "" }).constructs == Set("wan0", "wan1"),
      p.edges == Set(
        { a: ObjectAttach({ key: { tenant: "router", family: Dpni, ordinal: 1 }, port: 0 }), b: MacAttach(7),
          provenance: { tenant: "router", rule: "port-edge", construct: "wan0" } },
        { a: ObjectAttach({ key: { tenant: "router", family: Dpni, ordinal: 2 }, port: 0 }), b: MacAttach(8),
          provenance: { tenant: "router", rule: "port-edge", construct: "wan1" } }),
      keyIndex(p.order, { tenant: "router", family: Dprc, ordinal: 1 }) <
        keyIndex(p.order, { tenant: "router", family: Dpio, ordinal: 1 }),
      keyIndex(p.order, { tenant: "router", family: Dpio, ordinal: 10 }) <
        keyIndex(p.order, { tenant: "router", family: Dpmcp, ordinal: 1 }),
      keyIndex(p.order, { tenant: "router", family: Dpmcp, ordinal: 1 }) <
        keyIndex(p.order, { tenant: "router", family: Dpni, ordinal: 1 }),
      p.order.nth(0) == { tenant: KERNEL, family: Dprtc, ordinal: 1 },
    }

  // A per-(tenant, family) extra adds to the request (design D5; ADR-0003): request 10 +
  // extra 4 = 14 dpios (2·T + 4), provenance prints both request 10 and extra 4.
  run extraRaisesRequestTest =
    val p = derive(extraIntent, REF_INVENTORY)
    all {
      countFam(p, "router", Dpio) == 14,
      p.provenance.get({ tenant: "router", rule: "dpio", construct: "" }).request == 10,
      p.provenance.get({ tenant: "router", rule: "dpio", construct: "" }).extra == Some(4),
      p.provenance.get({ tenant: "router", rule: "dpio", construct: "" }).value == 14,
    }

  // The kernel dataplane on the reference inventory (16 cpus), terminating one
  // port: no child DPRC, dpio per online CPU (16, unchanged), the pinned dprtc,
  // dpio ≺ dpmcp. The pool-objects design D9 per-port probe fold lands on top of
  // the ADR-0012 companion draw: dpmcp 17 + 1 port = 18, dpbp 1 + 1 = 2, dpcon
  // dpnis·cpus + np·numQueues = 16 + 16 = 32; dpio stays 16 (per-CPU seats). The
  // dpmcp node reports request 18 and carries the "ports" input.
  run kernelDeriveTest =
    val p = derive(kernelIntent, REF_INVENTORY)
    all {
      p.objs.filter(o => o.key.family == Dprc) == Set(),
      countFam(p, "kernel", Dpio) == 16,
      countFam(p, "kernel", Dpmcp) == 18,
      countFam(p, "kernel", Dpbp) == 2,
      countFam(p, "kernel", Dpcon) == 32,
      countFam(p, "kernel", Dpni) == 1,
      p.provenance.get({ tenant: "kernel", rule: "dpmcp", construct: "" }).request == 18,
      p.provenance.get({ tenant: "kernel", rule: "dpmcp", construct: "" }).inputs
        .contains({ tenant: "kernel", rule: "ports", construct: "" }),
      objsOfFam(p, "kernel", Dpni).forall(o =>
        o.container == Root and match o.attributes { | DpniAttrs(a) => a.cfg.numQueues == 16 | _ => false }),
      p.objs.filter(o => o.key.family == Dprtc) ==
        Set({ key: { tenant: KERNEL, family: Dprtc, ordinal: 1 }, container: Root, attributes: Unsized,
              provenance: { tenant: KERNEL, rule: "dprtc", construct: "" } }),
      keyIndex(p.order, { tenant: "kernel", family: Dpio, ordinal: 16 }) <
        keyIndex(p.order, { tenant: "kernel", family: Dpmcp, ordinal: 1 }),
    }

  // A hardware-switched fabric (kernel-forwarded) plus a crypto accelerator:
  // one dpsw with num_ifs = ports + tenants, the fabric-member ports
  // switched (no dpni, no port-edge) and attached to the dpsw interfaces,
  // the member tenant joined through one fabric-membership dpni, and one
  // dpseci sized to the crypto construct's flows.
  run fabricAndCryptoTest =
    val p = derive(fabricCryptoIntent, REF_INVENTORY)
    all {
      p.objs.filter(o => o.key.family == Dpsw) ==
        Set({ key: { tenant: "kernel", family: Dpsw, ordinal: 1 }, container: Root,
              attributes: DpswAttrs({ numIfs: 3, maxFdbs: 3, maxFdbEntries: 1024, perFdbFlooding: true, perFdbBroadcast: true, ctrlIf: true }),
              provenance: { tenant: "kernel", rule: "dpsw", construct: "lan" } }),
      countFam(p, "router", Dpni) == 1,
      objsOfFam(p, "router", Dpni).forall(o => match o.attributes { | DpniAttrs(a) => a.cfg.numQueues == 1 | _ => false }),
      countFam(p, "router", Dpio) == 2,
      countFam(p, "router", Dpcon) == 1,
      countFam(p, "kernel", Dpni) == 0,
      countFam(p, "kernel", Dpmcp) == 17,
      countFam(p, "kernel", Dpbp) == 1,
      countFam(p, "kernel", Dpcon) == 0,
      p.objs.filter(o => o.key.family == Dpseci) ==
        Set({ key: { tenant: "router", family: Dpseci, ordinal: 1 }, container: Child("router"),
              attributes: DpseciAttrs({ cfg: dpseciCfg(4) }), provenance: { tenant: "router", rule: "dpseci", construct: "" } }),
      p.edges.contains({ a: ObjectAttach({ key: { tenant: "kernel", family: Dpsw, ordinal: 1 }, port: 0 }),
                         b: MacAttach(7), provenance: { tenant: "kernel", rule: "fabric-edge", construct: "lan" } }),
      p.edges.contains({ a: ObjectAttach({ key: { tenant: "kernel", family: Dpsw, ordinal: 1 }, port: 1 }),
                         b: MacAttach(8), provenance: { tenant: "kernel", rule: "fabric-edge", construct: "lan" } }),
      p.edges.contains({ a: ObjectAttach({ key: { tenant: "kernel", family: Dpsw, ordinal: 1 }, port: 2 }),
                         b: ObjectAttach({ key: { tenant: "router", family: Dpni, ordinal: 1 }, port: 0 }),
                         provenance: { tenant: "kernel", rule: "fabric-edge", construct: "lan" } }),
      p.edges.filter(e => e.provenance.rule == "port-edge") == Set(),
    }

  // A software fabric (figure 6b): vpp bridges its own two 10G ports and a
  // pseudo-wire to the kernel. No dpsw exists — the MC never sees a software
  // switch. vpp takes three dpnis (two ports, one wire end); the kernel
  // takes its wire end. (1.3 refuses this exact intent for other reasons;
  // the shape assertions still hold. Two ports keep T seeded: 2×10G ⇒ 5.)
  run softwareFabricTest =
    val p = derive(softwareFabricIntent, REF_INVENTORY)
    all {
      p.objs.filter(o => o.key.family == Dpsw) == Set(),
      countFam(p, "vpp", Dpni) == 3,
      objsOfFam(p, "vpp", Dpni).forall(o => match o.attributes { | DpniAttrs(a) => a.cfg.numQueues == 5 | _ => false }),
      countFam(p, "vpp", Dpio) == 10,
      countFam(p, "kernel", Dpni) == 1,
      p.edges.contains({ a: ObjectAttach({ key: { tenant: "vpp", family: Dpni, ordinal: 1 }, port: 0 }),
                         b: MacAttach(7), provenance: { tenant: "vpp", rule: "port-edge", construct: "p7" } }),
      p.edges.contains({ a: ObjectAttach({ key: { tenant: "vpp", family: Dpni, ordinal: 2 }, port: 0 }),
                         b: MacAttach(8), provenance: { tenant: "vpp", rule: "port-edge", construct: "p8" } }),
      p.edges.contains({ a: ObjectAttach({ key: { tenant: "vpp", family: Dpni, ordinal: 3 }, port: 0 }),
                         b: ObjectAttach({ key: { tenant: "kernel", family: Dpni, ordinal: 1 }, port: 0 }),
                         provenance: { tenant: "vpp", rule: "fabric-wire", construct: "br" } }),
    }

  // The operator's chain of switches: a hardware fabric (kernel dpsw over two
  // ports) is a member of a software fabric vpp bridges alongside its own
  // port. vpp attaches to the dpsw via a dpni; kernel terminates nothing
  // itself. vpp owns two terminated 10G ports (p7, p10) to keep T seeded ⇒
  // three dpnis, the attach dpni last. No pseudo-wire (both software members
  // resolve to no peer tenant).
  run chainTest =
    val p = derive(chainIntent, REF_INVENTORY)
    all {
      p.objs.filter(o => o.key.family == Dpsw) ==
        Set({ key: { tenant: "kernel", family: Dpsw, ordinal: 1 }, container: Root,
              attributes: DpswAttrs({ numIfs: 3, maxFdbs: 3, maxFdbEntries: 1024, perFdbFlooding: true, perFdbBroadcast: true, ctrlIf: true }),
              provenance: { tenant: "kernel", rule: "dpsw", construct: "hw" } }),
      countFam(p, "vpp", Dpni) == 3,
      countFam(p, "kernel", Dpni) == 0,
      countFam(p, "kernel", Dpmcp) == 17,
      countFam(p, "kernel", Dpbp) == 1,
      p.edges.contains({ a: ObjectAttach({ key: { tenant: "kernel", family: Dpsw, ordinal: 1 }, port: 0 }),
                         b: MacAttach(8), provenance: { tenant: "kernel", rule: "fabric-edge", construct: "hw" } }),
      p.edges.contains({ a: ObjectAttach({ key: { tenant: "kernel", family: Dpsw, ordinal: 1 }, port: 1 }),
                         b: MacAttach(9), provenance: { tenant: "kernel", rule: "fabric-edge", construct: "hw" } }),
      p.edges.contains({ a: ObjectAttach({ key: { tenant: "kernel", family: Dpsw, ordinal: 1 }, port: 2 }),
                         b: ObjectAttach({ key: { tenant: "vpp", family: Dpni, ordinal: 3 }, port: 0 }),
                         provenance: { tenant: "kernel", rule: "fabric-edge", construct: "hw" } }),
      // vpp's terminated ports are p7 and p10; name order puts p10 first, so p7
      // is dpni ordinal 2 (task 3.3d: the ordinal follows the name, not the
      // p7-before-p10 declaration order).
      p.edges.contains({ a: ObjectAttach({ key: { tenant: "vpp", family: Dpni, ordinal: 2 }, port: 0 }),
                         b: MacAttach(7), provenance: { tenant: "vpp", rule: "port-edge", construct: "p7" } }),
      p.edges.contains({ a: ObjectAttach({ key: { tenant: "vpp", family: Dpni, ordinal: 1 }, port: 0 }),
                         b: MacAttach(10), provenance: { tenant: "vpp", rule: "port-edge", construct: "p10" } }),
      p.edges.filter(e => e.provenance.rule == "fabric-wire") == Set(),
    }

  // Hardware-in-Hardware derives nothing (open item (d)): hw2 lists hw1 as a
  // member, but a dpsw interface cannot be another dpsw's interface — hw2's
  // dpsw counts only its own port. Both fabrics still emit their dpsw.
  run hwInHwDerivesNothingTest =
    val p = derive(hwInHwIntent, REF_INVENTORY)
    all {
      countFam(p, "kernel", Dpsw) == 2,
      objsOfFam(p, "kernel", Dpsw).forall(o => match o.attributes { | DpswAttrs(a) => a.numIfs == 1 | _ => false }),
      // hw2's dpsw (ordinal 2) connects only to its own port, never to hw1's dpsw
      p.edges.filter(e => match e.a { | ObjectAttach(x) => x.key == { tenant: "kernel", family: Dpsw, ordinal: 2 } | _ => false }) ==
        Set({ a: ObjectAttach({ key: { tenant: "kernel", family: Dpsw, ordinal: 2 }, port: 0 }),
              b: MacAttach(9), provenance: { tenant: "kernel", rule: "fabric-edge", construct: "hw2" } }),
    }

  // A virtual fabric: a link between two userspace-poll tenants, no dpmac —
  // each takes one dpni and the pair is the single edge; two child DPRCs.
  run linkTest =
    val p = derive(linkIntent, REF_INVENTORY)
    all {
      countFam(p, "routerA", Dpni) == 1,
      countFam(p, "routerB", Dpni) == 1,
      objsOfFam(p, "routerA", Dpni).forall(o => match o.attributes { | DpniAttrs(a) => a.cfg.numQueues == 1 | _ => false }),
      objsOfFam(p, "routerB", Dpni).forall(o => match o.attributes { | DpniAttrs(a) => a.cfg.numQueues == 1 | _ => false }),
      p.edges.contains({ a: ObjectAttach({ key: { tenant: "routerA", family: Dpni, ordinal: 1 }, port: 0 }),
                         b: ObjectAttach({ key: { tenant: "routerB", family: Dpni, ordinal: 1 }, port: 0 }),
                         provenance: { tenant: "routerA", rule: "link-edge", construct: "wire" } }),
      p.objs.filter(o => o.key.family == Dprc).size() == 2,
    }

  // The worker formula prices the seeded classes (25G ⇒ 1 + 5 = 6), refuses
  // an unseeded one with None, and gives a portless tenant the main-only
  // thread count.
  run unknownRateClassTest = all {
    threadCount([{ name: "x", dpmac: 99, rate: 40000, tenant: Named("c"), from: NotRenamed }]) == None,
    threadCount([{ name: "y", dpmac: 4, rate: 25000, tenant: Named("c"), from: NotRenamed }]) == Some(6),
    threadCount([]) == Some(1),
  }

  // The derivation is a pure function of its two inputs (design D5; ADR-0003).
  run deterministicTest = all {
    derive(routerIntent, REF_INVENTORY) == derive(routerIntent, REF_INVENTORY),
  }

  // ---- refusals: the total function's other half (task 1.3) ----

  // A clean intent compiles: the plan is the derivation, and every derived
  // family whose ceiling is Unknown with a non-zero count warns (Dprc 1,
  // Dpio 10, Dpcon 10; Dpseci/Dpsw are zero). No refusal.
  run compileOkTest =
    match compile(routerIntent, REF_INVENTORY) {
      | Ok(res) => all {
          res.plan == derive(routerIntent, REF_INVENTORY),
          res.warnings == Set(
            UnknownCeiling({ family: Dprc, needed: 1 }),
            UnknownCeiling({ family: Dpio, needed: 10 }),
            UnknownCeiling({ family: Dpcon, needed: 10 })),
        }
      | Refused(_) => false
    }

  // T = 5 above max_cores = 4 refuses by name and nothing else (design D3; ADR-0002).
  run coreBudgetExceededTest =
    refusalSet(compile(coreBudgetIntent, REF_INVENTORY)) ==
      Set(CoreBudgetExceeded({ tenant: "router", t: 5, maxCores: 4 }))

  // T = 36 poll transmit queues past the numQueues envelope refuses by name and
  // nothing else — max_cores 36 clears the budget (bead guu.4a; V-DPNI surface).
  run queueEnvelopeExceededTest =
    refusalSet(compile(queueEnvelopeIntent, invSeven25G)) ==
      Set(QueueEnvelopeExceeded({ tenant: "router", numQueues: 36, hi: 32 }))

  // Two independent violations reported at once (spec.md "All violations at
  // once"): a reserved anchor and an exceeded core budget, and only those.
  run allViolationsAtOnceTest =
    val why17 = match REF_INVENTORY.dpmacs.get(17).avail { | Reserved(w) => w | _ => "" }
    val c = compile(allViolationsIntent, REF_INVENTORY)
    all {
      refusedWith(c, r => r == ReservedAnchor({ port: "mgmt", dpmac: 17, why: why17 })),
      refusedWith(c, r => r == CoreBudgetExceeded({ tenant: "router", t: 5, maxCores: 4 })),
      refusalSet(c).size() == 2,
    }

  // Three portless poll-mode tenants draw 6 dpbps against a static bracket of
  // 5: cross-plan infeasibility named to the family and the headroom (ADR-0011).
  run infeasibleTest =
    refusalSet(compile(infeasibleIntent, invWithCeiling(Dpbp, dpbpBracket5))) ==
      Set(Infeasible({ family: Dpbp, needed: 6, available: 5 }))

  // A dpmac claimed by two ports, and a port switched into two fabrics.
  run doubleClaimedTest =
    val twoPorts = { tenants: [router],
      ports: [wan0, { name: "wan1", dpmac: 7, rate: 10000, tenant: Named("router"), from: NotRenamed }],
      links: [], fabrics: [], crypto: [], extras: Set(), sharedUplinks: [] }
    val twoFabrics = { tenants: [kernel16],
      ports: [{ name: "p8", dpmac: 8, rate: 10000, tenant: Kernel, from: NotRenamed }],
      links: [],
      fabrics: [{ name: "f1", switching: Hardware, forwardedBy: "kernel", members: [MPort("p8")], macTableSize: None, from: NotRenamed },
                { name: "f2", switching: Hardware, forwardedBy: "kernel", members: [MPort("p8")], macTableSize: None, from: NotRenamed }],
      crypto: [], extras: Set(), sharedUplinks: [] }
    all {
      refusedWith(compile(twoPorts, REF_INVENTORY),
        r => r == DoubleClaimed({ dpmac: 7, constructs: Set("wan0", "wan1") })),
      refusedWith(compile(twoFabrics, REF_INVENTORY),
        r => r == DoubleClaimed({ dpmac: 8, constructs: Set("f1", "f2") })),
    }

  // A hardware fabric a userspace-poll tenant forwards, and a kernel fabric
  // that lists a router-terminated port (design D4/D5; ADR-0003).
  run fabricNotKernelForwardedTest =
    val tenantForwarded = { tenants: [router],
      ports: [wan0],
      links: [],
      fabrics: [{ name: "rsw", switching: Hardware, forwardedBy: "router", members: [MPort("wan0")], macTableSize: None, from: NotRenamed }],
      crypto: [], extras: Set(), sharedUplinks: [] }
    val mismatch = { tenants: [kernel16, router],
      ports: [{ name: "px", dpmac: 8, rate: 10000, tenant: Named("router"), from: NotRenamed }],
      links: [],
      fabrics: [{ name: "ksw", switching: Hardware, forwardedBy: "kernel", members: [MPort("px")], macTableSize: None, from: NotRenamed }],
      crypto: [], extras: Set(), sharedUplinks: [] }
    all {
      refusedWith(compile(tenantForwarded, REF_INVENTORY),
        r => r == FabricNotKernelForwarded({ fabric: "rsw", forwardedBy: "router" })),
      refusedWith(compile(mismatch, REF_INVENTORY),
        r => r == PortTenantMismatch({ fabric: "ksw", port: "px", tenant: "router" })),
    }

  // A Hardware fabric with no members derives zero dpsw interfaces; MC num_ifs is
  // 1..65535, so the 0-port switch is refused EmptyFabric (dpsw-typestate task 2.2;
  // dpsw.md), the only path that would emit max_fdb_entries = 0.
  run emptyFabricTest =
    val empty = { tenants: [kernel16],
      ports: [],
      links: [],
      fabrics: [{ name: "esw", switching: Hardware, forwardedBy: "kernel", members: [], macTableSize: None, from: NotRenamed }],
      crypto: [], extras: Set(), sharedUplinks: [] }
    refusalSet(compile(empty, REF_INVENTORY)) == Set(EmptyFabric({ fabric: "esw" }))

  // An extra on a non-companion family is never silently ignored, and an extra
  // whose count is below 1 is refused (design D5; ADR-0003): a Dpni extra trips
  // ExtraNotCompanion, a count-0 Dpio extra trips ExtraNotPositive.
  run extraRefusalsTest =
    val notCompanion = routerIntent.with("extras", Set({ tenant: "router", family: Dpni, count: 2 }))
    val notPositive = routerIntent.with("extras", Set({ tenant: "router", family: Dpio, count: 0 }))
    all {
      refusedWith(compile(notCompanion, REF_INVENTORY),
        r => r == ExtraNotCompanion({ tenant: "router", family: Dpni })),
      refusedWith(compile(notPositive, REF_INVENTORY),
        r => r == ExtraNotPositive({ tenant: "router", family: Dpio, count: 0 })),
    }

  // A crypto block with no flows would size a zero-queue dpseci: refused by
  // name (design D1; restool-baseline; dpseci.md), never a silent empty accelerator.
  run cryptoFlowsNotPositiveTest =
    val noFlows = routerIntent.with("crypto", [{ tenant: "router", flows: 0 }])
    refusedWith(compile(noFlows, REF_INVENTORY),
      r => r == CryptoFlowsNotPositive({ tenant: "router", ordinal: 1, flows: 0 }))

  // Two crypto blocks for one tenant, distinct flows (task 2.6e): each block
  // sizes its OWN dpseci — the retired max-fold no longer collapses them to a
  // single ceiling. Declaration order numbers the dpseci ordinals, so block 1
  // (flows 3) is dpseci ordinal 1 and block 2 (flows 7) is ordinal 2; the block
  // a dpseci came from is named by that ordinal. Provenance is the tenant's
  // single dpseci node (Quint keys a ProvenanceKey by (tenant, rule, construct) and
  // has no int→string, so a nameless block cannot key a distinct node); its
  // value is the accelerator count and it names the crypto-owning tenant.
  run twoCryptoBlocksTest =
    val twoBlocks = routerIntent.with("crypto",
      [{ tenant: "router", flows: 3 }, { tenant: "router", flows: 7 }])
    val p = derive(twoBlocks, REF_INVENTORY)
    all {
      countFam(p, "router", Dpseci) == 2,
      objsOfFam(p, "router", Dpseci) == Set(
        { key: { tenant: "router", family: Dpseci, ordinal: 1 }, container: Child("router"),
          attributes: DpseciAttrs({ cfg: dpseciCfg(3) }),
          provenance: { tenant: "router", rule: "dpseci", construct: "" } },
        { key: { tenant: "router", family: Dpseci, ordinal: 2 }, container: Child("router"),
          attributes: DpseciAttrs({ cfg: dpseciCfg(7) }),
          provenance: { tenant: "router", rule: "dpseci", construct: "" } }),
      p.provenance.get({ tenant: "router", rule: "dpseci", construct: "" }).value == 2,
      p.provenance.get({ tenant: "router", rule: "dpseci", construct: "" }).constructs == Set("router"),
    }

  // One dpseci carries at most 16 queue pairs (DPSECI_MAX_QUEUE_NUM, dpseci.h):
  // a block at the ceiling is accepted, a block one past it is refused — one
  // block is one device, so the demand cannot be clamped; the remedy is
  // splitting into blocks (task 2.6e). maxFlows rides the refusal so it stands
  // alone.
  run cryptoFlowsBoundaryTest =
    val atCeiling = routerIntent.with("crypto", [{ tenant: "router", flows: 16 }])
    val overCeiling = routerIntent.with("crypto", [{ tenant: "router", flows: 17 }])
    all {
      match compile(atCeiling, REF_INVENTORY) { | Ok(_) => true | Refused(_) => false },
      refusalSet(compile(overCeiling, REF_INVENTORY)) ==
        Set(CryptoFlowsOverDevice({ tenant: "router", ordinal: 1, flows: 17, maxFlows: 16 })),
    }

  // A 40G port is a rate class the seeded worker table does not know: refused
  // rather than extrapolated (design D3; ADR-0002; derive.qnt open item (b)). The anchor
  // is a 40G-capable dpmac so OverRate does not fire — UnknownRateClass is the
  // one refusal.
  run unknownRateClassRefusedTest =
    val intent = { tenants: [router],
      ports: [{ name: "w", dpmac: 4, rate: 40000, tenant: Named("router"), from: NotRenamed }],
      links: [], fabrics: [], crypto: [], extras: Set(), sharedUplinks: [] }
    refusalSet(compile(intent, invWith40GMac)) ==
      Set(UnknownRateClass({ tenant: "router", rates: [40000] }))

  // Two seeded rate classes on one poll-mode tenant compile: T sums the
  // per-port workers to 1 + 2 + 2 + 5 = 10 (dpio = 2·T = 20), and the accepted
  // compile carries an unmeasured-combination warning naming the tenant and
  // the classes mixed (design D3; ADR-0002) — the review's escape-hatch-warns rule.
  run mixedRateClassWarnsTest =
    match compile(mixedClassIntent, REF_INVENTORY) {
      | Ok(res) => all {
          res.plan.provenance.get({ tenant: "router", rule: "T", construct: "" }).value == 10,
          res.plan.provenance.get({ tenant: "router", rule: "T", construct: "" }).mark == Unmeasured,
          countFam(res.plan, "router", Dpio) == 20,
          res.warnings.contains(UnmeasuredCombination({ tenant: "router", rates: Set(10000, 25000) })),
        }
      | Refused(_) => false
    }

  // A single seeded class stays T = 5 and carries no mix warning — the flag
  // fires only on a genuine cross-class combination (design D3; ADR-0002).
  run singleClassNoMixWarnTest =
    match compile(routerIntent, REF_INVENTORY) {
      | Ok(res) => all {
          res.plan.provenance.get({ tenant: "router", rule: "T", construct: "" }).value == 5,
          not(res.warnings.exists(w => match w { | UnmeasuredCombination(_) => true | _ => false })),
        }
      | Refused(_) => false
    }

  // An unanchored dpmac, a DPL-foreign anchor, and a rate above the anchor's
  // maximum (design D2; ADR-0002); each asserted by containment (refusedWith), since a
  // rejected port may also perturb sizing.
  run unanchoredForeignTest =
    val unanchored = { tenants: [router],
      ports: [{ name: "w", dpmac: 99, rate: 10000, tenant: Named("router"), from: NotRenamed }],
      links: [], fabrics: [], crypto: [], extras: Set(), sharedUplinks: [] }
    val overRate = { tenants: [router],
      ports: [{ name: "wan0", dpmac: 7, rate: 25000, tenant: Named("router"), from: NotRenamed }],
      links: [], fabrics: [], crypto: [], extras: Set(), sharedUplinks: [] }
    all {
      refusedWith(compile(unanchored, REF_INVENTORY),
        r => r == Unanchored({ port: "w", dpmac: 99 })),
      refusedWith(compile(routerIntent, invWithForeignDpmac7),
        r => r == ForeignAnchor({ port: "wan0", dpmac: 7, owner: "dpl" })),
      refusedWith(compile(overRate, REF_INVENTORY),
        r => r == OverRate({ port: "wan0", rate: 25000, maxRate: 10000 })),
    }

  // A hardware fabric inside a hardware fabric is refused (object-model.md §2;
  // derive.qnt open item (d)): the same intent hwInHwDerivesNothingTest derives.
  run unsupportedEdgeTest =
    val intent = { tenants: [kernel16],
      ports: [{ name: "p8", dpmac: 8, rate: 10000, tenant: Kernel, from: NotRenamed },
              { name: "p9", dpmac: 9, rate: 10000, tenant: Kernel, from: NotRenamed }],
      links: [],
      fabrics: [{ name: "hw1", switching: Hardware, forwardedBy: "kernel", members: [MPort("p8")], macTableSize: None, from: NotRenamed },
                { name: "hw2", switching: Hardware, forwardedBy: "kernel", members: [MFabric("hw1"), MPort("p9")], macTableSize: None, from: NotRenamed }],
      crypto: [], extras: Set(), sharedUplinks: [] }
    refusedWith(compile(intent, REF_INVENTORY),
      r => r == UnsupportedEdge({ fabric: "hw2", member: "hw1" }))

  // A construct naming a tenant that was never declared (design D5; ADR-0003).
  run tenantAbsentTest =
    val intent = { tenants: [router],
      ports: [{ name: "wan0", dpmac: 7, rate: 10000, tenant: Named("ghost"), from: NotRenamed }],
      links: [], fabrics: [], crypto: [], extras: Set(), sharedUplinks: [] }
    refusedWith(compile(intent, REF_INVENTORY),
      r => r == TenantAbsent({ referrer: RefPort("wan0"), tenant: "ghost" }))

  // ---- vocabulary-v2 D4: the three compile-side parity refusals ----

  // A link whose two ends resolve to the same tenant is refused LinkSelfLoop —
  // the compile twin of parse.rs convert_link (task 4.1).
  run linkSelfLoopTest =
    val intent = { tenants: [router],
      ports: [], links: [{ name: "wire", interfaceA: Named("router"), interfaceB: Named("router"), from: NotRenamed }],
      fabrics: [], crypto: [], extras: Set(), sharedUplinks: [] }
    refusedWith(compile(intent, REF_INVENTORY), r => r == LinkSelfLoop({ link: "wire" }))

  // An intent declaring a tenant named `kernel` of a NON-reserved shape is refused
  // KernelDeclared — the compile twin of parse.rs convert (task 4.1). The reserved
  // kernelTenant is exempt (it is materialised, not declared).
  run kernelDeclaredTest =
    val intent = { tenants: [{ name: "kernel", dataplane: UserspacePoll, maxCores: 8, isolation: Isolated, from: NotRenamed }],
      ports: [], links: [], fabrics: [], crypto: [], extras: Set(), sharedUplinks: [] }
    refusedWith(compile(intent, REF_INVENTORY), r => r == KernelDeclared)

  // A rename `from` naming a currently-declared, not-itself-renamed construct is
  // refused RenameDoubleClaim — the compile twin of parse.rs check_renames (task 4.1).
  run renameDoubleClaimTest =
    val intent = { tenants: [router],
      ports: [{ name: "e0", dpmac: 7, rate: 10000, tenant: Named("router"), from: RenamedFrom("wan0") },
              { name: "wan0", dpmac: 8, rate: 10000, tenant: Named("router"), from: NotRenamed }],
      links: [], fabrics: [], crypto: [], extras: Set(), sharedUplinks: [] }
    refusedWith(compile(intent, REF_INVENTORY),
      r => r == RenameDoubleClaim({ construct: "e0", from: "wan0" }))

  // One construct's dpni rows held by two tenants in one container refuse,
  // naming the construct and both tenants; a forwarder's own per-member wire
  // rows stay lawful (design D4; matcher-unification).
  run coLocatedConstructTest =
    val drawer = { name: "a", dataplane: UserspacePoll, maxCores: 8, isolation: Restricted("primary"), from: NotRenamed }
    val hairpin = pooledIntent.with("tenants", [primary, drawer])
      .with("links", [{ name: "wire", interfaceA: Named("primary"), interfaceB: Named("a"), from: NotRenamed }])
    val sw = { name: "br", switching: Software, forwardedBy: "primary", members: [MTenant("a")], macTableSize: None, from: NotRenamed }
    val memberWithForwarder = pooledIntent.with("tenants", [primary, drawer]).with("fabrics", [sw])
    val multiplicity = pooledIntent.with("tenants", [primary, ns1, router])
      .with("fabrics", [sw.with("members", [MTenant("ns1"), MTenant("router")])])
    all {
      refusalSet(compile(hairpin, REF_INVENTORY)) == Set(CoLocatedConstruct({ construct: "wire", tenants: Set("primary", "a") })),
      refusalSet(compile(memberWithForwarder, REF_INVENTORY)) == Set(CoLocatedConstruct({ construct: "br", tenants: Set("primary", "a") })),
      match compile(multiplicity, REF_INVENTORY) { | Ok(_) => true | Refused(_) => false },
    }

  // ---- task 2.6c: isolation, pooling, the kernel link end ----

  // A declared kernel-netlink namespace terminating one port derives a child
  // dprc and the child-resident kernel draw: dpio 0, a cpus-queue dpni, dpbp/
  // dpmcp one per dpni (dpio-service.c l.54; fsl-mc-allocator.c l.106). dpaa2-eth
  // probes wherever it binds, so the pool-objects design D9 fold folds the port's
  // probe draw in too: dpbp 1 + 1 port = 2, dpmcp 1 + 1 = 2, dpcon dpnis·cpus +
  // np·numQueues = 16 + 16 = 32.
  run declaredKernelNetlinkTest =
    val p = derive(nsIntent, REF_INVENTORY)
    all {
      p.objs.filter(o => o.key.family == Dprc) ==
        Set({ key: { tenant: "ns1", family: Dprc, ordinal: 1 }, container: Root,
              attributes: DprcAttrs({ options: DPRC_DEFAULT_OPTIONS }), provenance: { tenant: "ns1", rule: "dprc", construct: "" } }),
      countFam(p, "ns1", Dpio) == 0,
      countFam(p, "ns1", Dpbp) == 2,
      countFam(p, "ns1", Dpmcp) == 2,
      countFam(p, "ns1", Dpni) == 1,
      countFam(p, "ns1", Dpcon) == 32,
      objsOfFam(p, "ns1", Dpni).forall(o =>
        o.container == Child("ns1") and match o.attributes { | DpniAttrs(a) => a.cfg.numQueues == 16 | _ => false }),
      p.objs.filter(o => o.key.tenant == "ns1" and o.key.family != Dprc).forall(o => o.container == Child("ns1")),
    }

  // A Restricted secondary pooling a Public primary: its objects sit in the
  // primary's container and it derives no dprc; the primary keeps its own.
  run restrictedPoolTest =
    val p = derive(pooledIntent, REF_INVENTORY)
    all {
      p.objs.filter(o => o.key.tenant == "secondary" and o.key.family == Dprc) == Set(),
      p.objs.filter(o => o.key.tenant == "secondary").forall(o => o.container == Child("primary")),
      p.objs.filter(o => o.key.tenant == "primary" and o.key.family == Dprc) ==
        Set({ key: { tenant: "primary", family: Dprc, ordinal: 1 }, container: Root,
              attributes: DprcAttrs({ options: DPRC_DEFAULT_OPTIONS }), provenance: { tenant: "primary", rule: "dprc", construct: "" } }),
      countFam(p, "secondary", Dpio) == 2,
      countFam(p, "secondary", Dpmcp) == 1,
      countFam(p, "secondary", Dpbp) == 2,
    }

  // Each surviving pool-legality refusal fires on its triggering intent (design
  // 2.6c; vocabulary-v2 D1). The two contradiction shapes (a pool on a
  // non-Restricted tenant, a Restricted tenant with no pool) are now
  // unrepresentable, so they are gone from this test — the parse surface still
  // names them (intent_raw.qnt). PoolChain never fires alone: a holder carrying a
  // pool is itself Restricted, hence not Public, so HolderNotPublic co-fires.
  run poolRefusalsFireTest =
    val holderIso = { tenants: [{ name: "h", dataplane: UserspacePoll, maxCores: 8, isolation: Isolated, from: NotRenamed },
                                { name: "x", dataplane: UserspacePoll, maxCores: 8, isolation: Restricted("h"), from: NotRenamed }],
      ports: [], links: [], fabrics: [], crypto: [], extras: Set(), sharedUplinks: [] }
    val poolKernelMismatch = { tenants: [{ name: "x", dataplane: UserspacePoll, maxCores: 8, isolation: Restricted("kernel"), from: NotRenamed }],
      ports: [], links: [], fabrics: [], crypto: [], extras: Set(), sharedUplinks: [] }
    val chain = { tenants: [{ name: "g", dataplane: UserspacePoll, maxCores: 8, isolation: Public, from: NotRenamed },
                            { name: "h", dataplane: UserspacePoll, maxCores: 8, isolation: Restricted("g"), from: NotRenamed },
                            { name: "x", dataplane: UserspacePoll, maxCores: 8, isolation: Restricted("h"), from: NotRenamed }],
      ports: [], links: [], fabrics: [], crypto: [], extras: Set(), sharedUplinks: [] }
    all {
      refusalSet(compile(holderIso, REF_INVENTORY)) == Set(HolderNotPublic({ tenant: "x", holder: "h" })),
      refusalSet(compile(poolKernelMismatch, REF_INVENTORY)) ==
        Set(PoolDataplaneMismatch({ tenant: "x", drawer: UserspacePoll, holder: KernelNetlink })),
      refusalSet(compile(chain, REF_INVENTORY)) ==
        Set(HolderNotPublic({ tenant: "x", holder: "h" }), PoolChain({ tenant: "x", holder: "h" })),
    }

  // A link end naming the reserved kernel, never declared: the kernel's dpni is
  // materialised in Root at cpus transmit queues and the pseudo-wire joins it.
  run kernelLinkEndTest =
    match compile(kernelLinkIntent, REF_INVENTORY) {
      | Ok(res) =>
          val p = res.plan
          all {
            countFam(p, "kernel", Dpni) == 1,
            objsOfFam(p, "kernel", Dpni).forall(o =>
              o.container == Root and match o.attributes { | DpniAttrs(a) => a.cfg.numQueues == 16 | _ => false }),
            countFam(p, "routerX", Dpni) == 1,
            p.edges.contains({ a: ObjectAttach({ key: { tenant: "routerX", family: Dpni, ordinal: 1 }, port: 0 }),
                               b: ObjectAttach({ key: { tenant: "kernel", family: Dpni, ordinal: 1 }, port: 0 }),
                               provenance: { tenant: "routerX", rule: "link-edge", construct: "wire" } }),
          }
      | Refused(_) => false
    }

  // ---- plan relationships as named invariants (task 1.4) ----

  // planInvariants (INTENT_I1..I6) hold on every plan the derivation runs
  // build: the relationships D6 (ADR-0004) locks by construction are true of each.
  run planInvariantsHoldTest = all {
    planInvariants(derive(routerIntent, REF_INVENTORY)),
    planInvariants(derive(extraIntent, REF_INVENTORY)),
    planInvariants(derive(kernelIntent, REF_INVENTORY)),
    planInvariants(derive(fabricCryptoIntent, REF_INVENTORY)),
    planInvariants(derive(softwareFabricIntent, REF_INVENTORY)),
    planInvariants(derive(chainIntent, REF_INVENTORY)),
    planInvariants(derive(hwInHwIntent, REF_INVENTORY)),
    planInvariants(derive(linkIntent, REF_INVENTORY)),
    planInvariants(derive(nsIntent, REF_INVENTORY)),
    planInvariants(derive(pooledIntent, REF_INVENTORY)),
    planInvariants(derive(kernelLinkIntent, REF_INVENTORY)),
  }

  // compileInvariants (INTENT_I7 feasibility, INTENT_I8 companion counts,
  // INTENT_I9 isolated-container privacy) hold
  // over the same intents and over the refused ones — a refusal set is never
  // empty, and Ok plans keep every count within its ceiling and dataplane draw.
  run compileInvariantsHoldTest = all {
    compileInvariants(routerIntent, REF_INVENTORY),
    compileInvariants(extraIntent, REF_INVENTORY),
    compileInvariants(kernelIntent, REF_INVENTORY),
    compileInvariants(fabricCryptoIntent, REF_INVENTORY),
    compileInvariants(softwareFabricIntent, REF_INVENTORY),
    compileInvariants(chainIntent, REF_INVENTORY),
    compileInvariants(hwInHwIntent, REF_INVENTORY),
    compileInvariants(linkIntent, REF_INVENTORY),
    compileInvariants(coreBudgetIntent, REF_INVENTORY),
    compileInvariants(infeasibleIntent, invWithCeiling(Dpbp, dpbpBracket5)),
    compileInvariants(allViolationsIntent, REF_INVENTORY),
    compileInvariants(nsIntent, REF_INVENTORY),
    compileInvariants(pooledIntent, REF_INVENTORY),
    compileInvariants(kernelLinkIntent, REF_INVENTORY),
  }

  // bead dpaa2-controlplane-gbj: the kernel-tenant Dpcon-extra repro compiles, folds
  // the extra into the dpcon node (req 96, extra Some(2), value 98) and emits 98
  // objects, so companionsOnlyDerived (INTENT_I3, via planInvariants) and
  // companionCountsByRegime (INTENT_I8, via compileInvariants) both hold.
  run gbjKernelDpconExtraFoldsTest =
    val p = derive(gbjReproIntent, REF_INVENTORY)
    all {
      match compile(gbjReproIntent, REF_INVENTORY) { | Ok(_) => true | Refused(_) => false },
      countFam(p, "kernel", Dpcon) == 98,
      p.provenance.get({ tenant: "kernel", rule: "dpcon", construct: "" }).request == 96,
      p.provenance.get({ tenant: "kernel", rule: "dpcon", construct: "" }).extra == Some(2),
      p.provenance.get({ tenant: "kernel", rule: "dpcon", construct: "" }).value == 98,
      planInvariants(p),
      compileInvariants(gbjReproIntent, REF_INVENTORY),
    }

  // The invariants bite: four hand-built bad plans, each a mutation of the
  // router plan, each rejected by the invariant whose relationship it breaks —
  // a dpmac↔dpmac edge (I2), a companion in Root (I1), a reversed emission
  // order (I4), and a companion count past its node value (I3).
  run invariantsBiteTest =
    val base = derive(routerIntent, REF_INVENTORY)
    val badEdge = base.with("edges", base.edges.union(Set(
      { a: MacAttach(7), b: MacAttach(8), provenance: { tenant: "router", rule: "mac-mac", construct: "bogus" } })))
    val badContainer = base.with("objs", base.objs.map(o =>
      if (o.key.family == Dpio and o.key.ordinal == 1) o.with("container", Root) else o))
    val badOrder = base.with("order", base.order.foldl([], (acc, k) => [k].concat(acc)))
    val badCompanion = base.with("objs", base.objs.union(Set(
      { key: { tenant: "router", family: Dpio, ordinal: 11 },
        container: Child("router"), attributes: Unsized,
        provenance: { tenant: "router", rule: "dpio", construct: "" } })))
    all {
      not(edgesTypedAndSingle(badEdge)),
      not(containmentByTenant(badContainer)),
      not(emissionOrderLawful(badOrder)),
      not(companionsOnlyDerived(badCompanion)),
    }

  // Position-independence (INTENT_I10, task 3.3d; ADR-0015 decision 5):
  // reversing an intent's ports and links compiles to the identical result.
  // chainIntent (ports p7, p10 — declaration order is NOT name order) is the
  // meaningful witness: were the ordinal position-derived, the reversal would
  // re-key its dpnis; because it is name-derived, the plan is invariant.
  run positionIndependenceTest = all {
    positionIndependence(chainIntent, REF_INVENTORY),
    positionIndependence(mixedClassIntent, REF_INVENTORY),
    positionIndependence(routerIntent, REF_INVENTORY),
  }

  // The derivation invariants hold (dpsw-typestate task 2.2): every dpsw the
  // hardware-fabric hand intents derive is DPSW-I1 bindable and sized within
  // 1..MAX_FDB_ENTRIES; hwInHwIntent is refused, so its arm is vacuous.
  run dpswDerivationLawfulTest = all {
    dpswDerivationLawful(fabricCryptoIntent, REF_INVENTORY),
    dpswDerivationLawful(chainIntent, REF_INVENTORY),
    dpswDerivationLawful(hwInHwIntent, REF_INVENTORY),
  }

  // ---- the shared-uplink construct (dpdmux-typestate task 3.1) ----

  // One kernel-terminated uplink port on dpmac.7 and one poll-mode consumer;
  // the kernel + VPP sharing shape of families/dpdmux.qnt SHARED2_CFG.
  pure val vpp: Tenant = { name: "vpp", dataplane: UserspacePoll, maxCores: 8, isolation: Isolated, from: NotRenamed }
  pure val upPort: Port = { name: "p7", dpmac: 7, rate: 10000, tenant: Kernel, from: NotRenamed }
  pure def sharedUplinkIntent(tenants: List[Tenant], port: Port, steeredBy: str, consumers: List[str]): Intent =
    { tenants: tenants, ports: [port], links: [], fabrics: [], crypto: [], extras: Set(),
      sharedUplinks: [{ name: "up0", steeredBy: steeredBy, uplink: port.name, consumers: consumers, from: NotRenamed }] }
  pure val kernelSteeredIntent: Intent = sharedUplinkIntent([kernel16, vpp], upPort, "kernel", ["kernel", "vpp"])
  pure val dpdkSteeredIntent: Intent =
    sharedUplinkIntent([kernel16, vpp], upPort.with("tenant", Named("vpp")), "vpp", ["kernel", "vpp"])
  // A kernel-netlink namespace steering from its own child container.
  pure val childSteeredIntent: Intent =
    sharedUplinkIntent([ns1, vpp], upPort.with("tenant", Named("ns1")), "ns1", ["ns1", "vpp"])

  pure def muxObjs(p: Plan): Set[PlannedObject] = p.objs.filter(o => o.key.family == Dpdmux)
  pure def muxCfgOf(o: PlannedObject): dmx::CreateCfg =
    match o.attributes { | DpdmuxAttrs(a) => a.cfg | _ => dmx::KERNEL_CFG.with("numIfs", -1) }
  pure def muxRules(p: Plan, u: str): Set[str] =
    p.provenance.keys().filter(k => k.construct == u).map(k => k.rule)

  // The spec scenario "A minimal shared-uplink intent compiles": one dpdmux with
  // num_ifs = 2, the uplink dpmac at interface 0, the two consumer dpnis at 1 and
  // 2 in consumer order, default_if 0, MAC, MC-default max_*, no custom_key_size —
  // and "Dry-run names the provenance per derived value": a node per cfg value.
  run sharedUplinkMinimalDeriveTest =
    val p = derive(kernelSteeredIntent, REF_INVENTORY)
    val muxKey = { tenant: "kernel", family: Dpdmux, ordinal: 1 }
    all {
      match compile(kernelSteeredIntent, REF_INVENTORY) { | Ok(_) => true | Refused(_) => false },
      muxObjs(p) == Set({ key: muxKey, container: Root,
        attributes: DpdmuxAttrs({ cfg: { method: dmx::MethodMac, numIfs: 2, defaultIf: 0,
                                         maxDmatEntries: 64, maxMcGroups: 32, sendsCustomKeySize: false } }),
        provenance: { tenant: "kernel", rule: "dpdmux", construct: "up0" } }),
      p.edges.filter(e => e.a == ObjectAttach({ key: muxKey, port: 0 })) ==
        Set({ a: ObjectAttach({ key: muxKey, port: 0 }), b: MacAttach(7),
              provenance: { tenant: "kernel", rule: "dpdmux-uplink", construct: "up0" } }),
      p.edges.contains({ a: ObjectAttach({ key: muxKey, port: 1 }),
                         b: ObjectAttach({ key: { tenant: "kernel", family: Dpni, ordinal: 1 }, port: 0 }),
                         provenance: { tenant: "kernel", rule: "dpdmux-downlink", construct: "up0" } }),
      p.edges.contains({ a: ObjectAttach({ key: muxKey, port: 2 }),
                         b: ObjectAttach({ key: { tenant: "vpp", family: Dpni, ordinal: 1 }, port: 0 }),
                         provenance: { tenant: "kernel", rule: "dpdmux-downlink", construct: "up0" } }),
      // the uplink port derives no dpni and no port-edge of its own
      p.edges.filter(e => e.b == MacAttach(7) or e.a == MacAttach(7)).size() == 1,
      countFam(p, "kernel", Dpni) == 1,
      muxRules(p, "up0") == Set("dpdmux", "dpdmux-num-ifs", "dpdmux-method", "dpdmux-default-if",
        "dpdmux-manip", "dpdmux-bridge", "dpdmux-custom-key-size", "dpdmux-max-dmat-entries",
        "dpdmux-max-mc-groups", "dpdmux-uplink", "dpdmux-downlink", "dpdmux-dpmcp"),
      p.provenance.get({ tenant: "kernel", rule: "dpdmux-num-ifs", construct: "up0" }).value == 2,
      p.provenance.get({ tenant: "kernel", rule: "dpdmux-default-if", construct: "up0" }).value == 0,
      p.provenance.get({ tenant: "kernel", rule: "dpdmux-max-dmat-entries", construct: "up0" }).value == 64,
      p.provenance.get({ tenant: "kernel", rule: "dpdmux-max-mc-groups", construct: "up0" }).value == 32,
      planInvariants(p),
      compileInvariants(kernelSteeredIntent, REF_INVENTORY),
      positionIndependence(kernelSteeredIntent, REF_INVENTORY),
    }

  // A kernel-steered demux derives MAC, an owner the DPDMUX-I1 matrix lets operate it.
  run kernelSteeredMethodMacTest =
    val cfgs = muxObjs(derive(kernelSteeredIntent, REF_INVENTORY)).map(o => muxCfgOf(o))
    all {
      cfgs.map(c => c.method) == Set(dmx::MethodMac),
      steeringOwnerOf(KernelNetlink) == dmx::KernelEvb,
      dmx::operable(dmx::KernelEvb, dmx::MethodMac),
    }

  // A userspace-steered demux derives CUSTOM, the DPDK-flow row's only method,
  // sits in the steering tenant's container, and draws no companion dpmcp
  // (a DPDK claim draws none, design D10 (dpdmux-typestate)).
  run dpdkSteeredMethodCustomTest =
    val p = derive(dpdkSteeredIntent, REF_INVENTORY)
    all {
      match compile(dpdkSteeredIntent, REF_INVENTORY) { | Ok(_) => true | Refused(_) => false },
      muxObjs(p).map(o => muxCfgOf(o).method) == Set(dmx::MethodCustom),
      muxObjs(p).map(o => o.container) == Set(Child("vpp")),
      steeringOwnerOf(UserspacePoll) == dmx::DpdkFlow,
      dmx::operable(dmx::DpdkFlow, dmx::MethodCustom),
      not(muxRules(p, "up0").contains("dpdmux-dpmcp")),
      countFam(p, "vpp", Dpmcp) == countFam(derive(kernelSteeredIntent, REF_INVENTORY), "vpp", Dpmcp),
      planInvariants(p),
      compileInvariants(dpdkSteeredIntent, REF_INVENTORY),
    }

  // The spec scenario "A child-container shared-uplink keeps its companion local":
  // the demux and its companion dpmcp both land in ns1's child container, never
  // the root the ls-addmux recipe uses (DPDMUX-I6). Moving the steering to vpp
  // removes exactly that one dpmcp from ns1.
  run companionInSteeringContainerTest =
    val p = derive(childSteeredIntent, REF_INVENTORY)
    val unsteered = derive(childSteeredIntent.with("sharedUplinks",
      childSteeredIntent.sharedUplinks.foldl([], (acc, u) => acc.append(u.with("steeredBy", "vpp")))), REF_INVENTORY)
    val dpmcpKey = { tenant: "ns1", rule: "dpmcp", construct: "" }
    all {
      match compile(childSteeredIntent, REF_INVENTORY) { | Ok(_) => true | Refused(_) => false },
      muxObjs(p).map(o => o.container) == Set(Child("ns1")),
      objsOfFam(p, "ns1", Dpmcp).forall(o => o.container == Child("ns1")),
      countFam(p, "ns1", Dpmcp) == countFam(unsteered, "ns1", Dpmcp) + 1,
      p.provenance.get({ tenant: "ns1", rule: "dpdmux-dpmcp", construct: "up0" }).value == 1,
      p.provenance.get(dpmcpKey).inputs.contains({ tenant: "ns1", rule: "dpdmux-dpmcp", construct: "up0" }),
      planInvariants(p),
      compileInvariants(childSteeredIntent, REF_INVENTORY),
    }

  // custom_key_size is never sent (DPDMUX-I6): no derived dpdmux carries it, and
  // every derived create request the family classifies is Accepted.
  run customKeySizeNeverSentTest =
    val intents = Set(kernelSteeredIntent, dpdkSteeredIntent, childSteeredIntent)
    intents.forall(i =>
      val p = derive(i, REF_INVENTORY)
      muxObjs(p).forall(o =>
        val cfg = muxCfgOf(o)
        val scope = if (o.container == Root) dmx::RootScope else dmx::ChildScope
        val dp = i.tenants.foldl(KernelNetlink, (acc, t) => if (t.name == o.key.tenant) t.dataplane else acc)
        and {
          not(cfg.sendsCustomKeySize),
          dmx::classify({ owner: steeringOwnerOf(dp), scope: scope, companion: scope, cfg: cfg }) == dmx::Accepted,
        }))

  // The structural refusals: an undeclared steering tenant, uplink port, or
  // consumer, an empty consumer list, a consumer listed twice, and an uplink port also claimed by a
  // fabric (design D5 (dpdmux-typestate)).
  run sharedUplinkRefusalsTest =
    val ghostSteer = sharedUplinkIntent([kernel16, vpp], upPort, "ghost", ["vpp"])
    val ghostConsumer = sharedUplinkIntent([kernel16, vpp], upPort, "kernel", ["vpp", "ghost"])
    val ghostUplink = kernelSteeredIntent.with("ports", [])
    val empty = sharedUplinkIntent([kernel16, vpp], upPort, "kernel", [])
    val dup = sharedUplinkIntent([kernel16, vpp], upPort, "kernel", ["vpp", "kernel", "vpp"])
    val doubled = kernelSteeredIntent.with("fabrics",
      [{ name: "lan", switching: Hardware, forwardedBy: "kernel", members: [MPort("p7")], macTableSize: None, from: NotRenamed }])
    all {
      // the kernel-owned uplink also mismatches the ghost steering tenant, as a fabric
      // member port co-fires PortTenantMismatch with an absent forwarder
      refusalSet(compile(ghostSteer, REF_INVENTORY)) == Set(SteeringTenantUnresolved({ sharedUplink: "up0", tenant: "ghost" }),
        UplinkTenantMismatch({ sharedUplink: "up0", port: "p7", tenant: "kernel", steeredBy: "ghost" })),
      refusalSet(compile(ghostConsumer, REF_INVENTORY)) == Set(ConsumerUnresolved({ sharedUplink: "up0", tenant: "ghost" })),
      refusalSet(compile(ghostUplink, REF_INVENTORY)) == Set(UplinkUnresolved({ sharedUplink: "up0", port: "p7" })),
      refusalSet(compile(empty, REF_INVENTORY)) == Set(EmptySharedUplink({ sharedUplink: "up0" })),
      refusalSet(compile(dup, REF_INVENTORY)) == Set(DuplicateConsumer({ sharedUplink: "up0", tenant: "vpp" })),
      refusedWith(compile(doubled, REF_INVENTORY), r => r == DoubleClaimed({ dpmac: 7, constructs: Set("lan", "up0") })),
    }

  // The uplink port belongs to the steering tenant, the fabric PortTenantMismatch
  // law (design D5 (dpdmux-typestate)); the consumer count is bounded by the num_ifs
  // envelope, shown at a lowered bound since 65535 consumers are beyond a test.
  run sharedUplinkRulesRefusalsTest =
    val foreignUplink = sharedUplinkIntent([kernel16, vpp], upPort, "vpp", ["kernel", "vpp"])
    all {
      refusalSet(compile(foreignUplink, REF_INVENTORY)) ==
        Set(UplinkTenantMismatch({ sharedUplink: "up0", port: "p7", tenant: "kernel", steeredBy: "vpp" })),
      MUX_NUM_IFS_ENVELOPE == 65535,
      sharedUplinkRulesRefusals(kernelSteeredIntent, MUX_NUM_IFS_ENVELOPE) == Set(),
      refusalSet(compileWithin(kernelSteeredIntent, REF_INVENTORY, 1)) ==
        Set(ConsumerOverflow({ sharedUplink: "up0", numIfs: 2, bound: 1 })),
      match compileWithin(kernelSteeredIntent, REF_INVENTORY, 2) { | Ok(_) => true | Refused(_) => false },
    }

  // Every steering owner the vocabulary can derive operates the method it derives
  // (DPDMUX-I1), and none is restool (DPDMUX-I2): there is no matrix refusal to write.
  run derivedMethodOperableTest =
    DATAPLANES.forall(dp => and {
      dmx::operable(steeringOwnerOf(dp), muxMethodOf(steeringOwnerOf(dp))),
      steeringOwnerOf(dp) != dmx::Restool,
    })
}
