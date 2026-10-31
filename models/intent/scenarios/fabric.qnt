// Scenario (1) of the intent gate (openspec change `intent-layer`, design
// D8; restool-baseline; task 2.1): a hardware-switched fabric over dpmac.7/8 at 10G,
// kernel-forwarded, with a userspace-poll router joined as a tenant member and
// terminating dpmac.9/10 at 2×10G — the seeded rate class (design D3; ADR-0002), so
// the router's T = 5 derives from the table and `max_cores` = 8 admits it.
// fabric.toml beside this file is what the operator types for the same
// intent; the pairing is enforced by dpaa2-verify's `tests/intent_pairing.rs` (task 3.4).
//
// The twin: the same intent with `max_cores` = 4 sits below the derived
// T = 5 and is refused as CoreBudgetExceeded naming the tenant, T, and
// the budget. The kernel tenant's budget never binds under the online-CPU
// reading of open question 2, so the poll-mode member is what makes the
// refusal reachable (design D8; restool-baseline) — pinned by kernelBudgetNeverBindsTest.
//
// Anchors: dpsw.md kernel-bindability predicate (bind V-DPSW-1, flooding/broadcast refusal V-DPSW-4 rev 1, ctrl_if/max_fdbs kernel-source-read);
// ADR-0012 companion draws; DPAA2 User Manual §2.2.2 fig. 6c.
//
// Named invariants: none new — the runs assert planInvariants /
//   compileInvariants over the scenario and its twin.
// Apalache-marked subset: none (directed runs; the alphabet rung carries
//   the marked laws).
module fabric {
  import types.* from "../../core/types"           // Family
  import intent_types.* from "../types"            // Intent, KERNEL, kernelTenant, …
  import intent_inventory.* from "../inventory"    // REF_INVENTORY
  import intent_derive.* from "../derive"          // Plan, PlannedObject, AttachPoint, DpswAttrs, …
  import intent_refuse.* from "../refuse"          // compile, CoreBudgetExceeded
  import intent_invariants.* from "../invariants"  // planInvariants, compileInvariants

  pure def objsOfFam(p: Plan, name: str, fam: Family): Set[PlannedObject] =
    p.objs.filter(o => o.key.tenant == name and o.key.family == fam)
  pure def countFam(p: Plan, name: str, fam: Family): int =
    objsOfFam(p, name, fam).size()

  // The intent fabric.toml states, parameterized on the router's budget so
  // the accepted scenario and its twin differ in `max_cores` alone.
  pure def fabricIntent(m: int): Intent = {
    tenants: [kernelTenant(16),
                { name: "router", dataplane: UserspacePoll, maxCores: m, isolation: Isolated, from: NotRenamed }],
    ports: [{ name: "lan0", dpmac: 7, rate: 10000, tenant: Kernel, from: NotRenamed },
            { name: "lan1", dpmac: 8, rate: 10000, tenant: Kernel, from: NotRenamed },
            { name: "wan0", dpmac: 9, rate: 10000, tenant: Named("router"), from: NotRenamed },
            { name: "wan1", dpmac: 10, rate: 10000, tenant: Named("router"), from: NotRenamed }],
    links: [],
    fabrics: [{ name: "lan", switching: Hardware, forwardedBy: KERNEL,
                members: [MPort("lan0"), MPort("lan1"), MTenant("router")], macTableSize: None, from: NotRenamed }],
    crypto: [],
    extras: Set(),
    sharedUplinks: [],
  }

  pure val accepted: Intent = fabricIntent(8)  // fabric.toml's max_cores
  pure val twin: Intent = fabricIntent(4)      // below the derived T = 5

  // The expected plan shape (design D4/D6; ADR-0003, ADR-0004): one kernel dpsw with num_ifs =
  // 3 (two member dpmacs, the router's attach dpni) under the
  // kernel-bindable predicate; the switched member ports yield no kernel
  // dpni and no port-edge; the router takes three dpnis (wan0, wan1, the
  // attach) at T = 5 queues with the ADR-0012 poll-mode draws, T visibly
  // unmeasured (design D3; ADR-0002).
  run fabricPlanShapeTest =
    match compile(accepted, REF_INVENTORY) {
      | Ok(res) =>
          val p = res.plan
          all {
            p.objs.filter(o => o.key.family == Dpsw) ==
              Set({ key: { tenant: KERNEL, family: Dpsw, ordinal: 1 }, container: Root,
                    attributes: DpswAttrs({ numIfs: 3, maxFdbs: 3, maxFdbEntries: 1024, perFdbFlooding: true,
                                       perFdbBroadcast: true, ctrlIf: true }),
                    provenance: { tenant: KERNEL, rule: "dpsw", construct: "lan" } }),
            countFam(p, KERNEL, Dpni) == 0,
            countFam(p, "router", Dpni) == 3,
            objsOfFam(p, "router", Dpni).forall(o =>
              o.container == Child("router") and
              match o.attributes { | DpniAttrs(a) => a.cfg.numQueues == 5 | _ => false }),
            countFam(p, "router", Dpio) == 10,   // 2·T (ADR-0012)
            countFam(p, "router", Dpbp) == 2,
            countFam(p, "router", Dpmcp) == 1,
            countFam(p, "router", Dpcon) == 15,  // dpnis · T (DPCON-I1)
            // dpsw interfaces in member order (fig. 6c)
            p.edges.contains({ a: ObjectAttach({ key: { tenant: KERNEL, family: Dpsw, ordinal: 1 }, port: 0 }),
                               b: MacAttach(7), provenance: { tenant: KERNEL, rule: "fabric-edge", construct: "lan" } }),
            p.edges.contains({ a: ObjectAttach({ key: { tenant: KERNEL, family: Dpsw, ordinal: 1 }, port: 1 }),
                               b: MacAttach(8), provenance: { tenant: KERNEL, rule: "fabric-edge", construct: "lan" } }),
            p.edges.contains({ a: ObjectAttach({ key: { tenant: KERNEL, family: Dpsw, ordinal: 1 }, port: 2 }),
                               b: ObjectAttach({ key: { tenant: "router", family: Dpni, ordinal: 3 }, port: 0 }),
                               provenance: { tenant: KERNEL, rule: "fabric-edge", construct: "lan" } }),
            // the router's terminated ports (fig. 6a)
            p.edges.contains({ a: ObjectAttach({ key: { tenant: "router", family: Dpni, ordinal: 1 }, port: 0 }),
                               b: MacAttach(9), provenance: { tenant: "router", rule: "port-edge", construct: "wan0" } }),
            p.edges.contains({ a: ObjectAttach({ key: { tenant: "router", family: Dpni, ordinal: 2 }, port: 0 }),
                               b: MacAttach(10), provenance: { tenant: "router", rule: "port-edge", construct: "wan1" } }),
            p.edges.filter(e => e.provenance.rule == "port-edge").size() == 2,
            p.provenance.get({ tenant: "router", rule: "T", construct: "" }).value == 5,
            p.provenance.get({ tenant: "router", rule: "T", construct: "" }).mark == Unmeasured,
          }
      | Refused(_) => false
    }

  // The invariant run: INTENT_I7/I8/I9 over both intents, INTENT_I1..I6 over
  // the accepted plan.
  run fabricInvariantsTest = all {
    compileInvariants(accepted, REF_INVENTORY),
    compileInvariants(twin, REF_INVENTORY),
    match compile(accepted, REF_INVENTORY) {
      | Ok(res) => planInvariants(res.plan)
      | Refused(_) => false
    },
  }

  // The twin: max_cores = 4 below T = 5 is refused as CoreBudgetExceeded
  // and nothing else — the file's one error, named (design D3/D8; ADR-0002, restool-baseline).
  run twinCoreBudgetTest =
    match compile(twin, REF_INVENTORY) {
      | Refused(rs) => rs == Set(CoreBudgetExceeded({ tenant: "router", t: 5, maxCores: 4 }))
      | Ok(_) => false
    }

  // Why the twin needs the poll-mode member: under the online-CPU reading
  // (open question 2, KERNEL_BUDGET_IS_DPIO_COUNT = false) the kernel
  // tenant's budget never binds — the same fabric with a starved kernel
  // budget still compiles (design D8; restool-baseline).
  run kernelBudgetNeverBindsTest =
    val lowKernel = accepted.with("tenants",
      [kernelTenant(1),
       { name: "router", dataplane: UserspacePoll, maxCores: 8, isolation: Isolated, from: NotRenamed }])
    match compile(lowKernel, REF_INVENTORY) {
      | Ok(_) => true
      | Refused(_) => false
    }
}
