// The total function's other half (openspec change `intent-layer`, design
// D5; ADR-0005 §2): `compile(intent, inventory)` is total — every intent is
// either a complete plan or the complete, non-empty refusal set. `refusals`
// runs every rule unconditionally and returns their union, never the first
// violation: the compiler idiom, so the operator fixes a file in one pass
// ("All violations at once", spec.md). `derive` is total in Quint (no partial
// ops), so computing feasibility on an otherwise-refused intent is safe; the
// derivation of a refused intent is defined, not wrong (derive.qnt).
//
// Extras follow the request/extra idiom (design D5; ADR-0003): a derived count is a
// request, a per-(tenant, family) extra adds its count on top (raise-only); an
// extra on a non-companion family, or one whose count is below 1, refuses.
// Ceilings follow ADR-0011's three values (design D2): feasibility refuses
// against a static Observed bracket and warns on Unknown, never inventing a
// number; a Counted live free count is admission's alone (V-CEIL-1).
//
// DEVIATION (Quint QNT101): the spec names the reserved/foreign-anchor
// refusals `Reserved` and `Foreign`, but those collide with the imported
// `Availability` constructors of the same name (intent/types.qnt), which this
// module must match on in the anchor rule. The two Refusal constructors are
// spelled `ReservedAnchor` / `ForeignAnchor` here; the Rust enum (task 3.x)
// keeps the spec names `Reserved` / `Foreign`.
//
// Named invariants: none here (intent/invariants.qnt, task 1.4).
// Apalache-marked subset: none.
module intent_refuse {
  import types.* from "../core/types"           // Family, ObjId
  import intent_types.* from "./types"           // Intent, Inventory, Availability, Dataplane, DERIVED_FAMILIES
  import intent_derive.* from "./derive"         // derive, sizeTenant, terminatedPorts, threadCount, hasPricing, …
  import dpseci.* from "../families/dpseci"      // DPSECI_MAX_QUEUE_NUM (the one-device queue-pair ceiling)
  import dpni.* from "../families/dpni"           // NUM_QUEUES_HI (the shared queue-envelope bound; bead guu.4a)

  // The site a TenantAbsent refusal refers FROM (vocabulary-v2 D3, PASS3-F13): the
  // referencing construct, identified by its own name where it has one, or by the
  // referencing tenant where it does not. This replaces the old `construct: str`
  // that smuggled the literal tokens "crypto"/"extra"/"pool" through the construct-
  // name space — a port legally named `pool` could collide with the pool-drawer
  // refusal. As a sum those tokens leave the name space entirely, and rendering
  // derives the human string from the variant. The Rust image is `dpaa2-api`
  // `Referrer` (variants Port/LinkEnd/Fabric/Crypto/Extra/Pool, namespaced under
  // the enum); the model prefixes each constructor `Ref` because Quint's flat sum
  // constructors share the value namespace and `Port`/`Fabric`/`Crypto`/`Extra`
  // are already TYPE names here (the same collision the `Member` sum resolves with
  // its `M` prefix, types.qnt). The ITF decoder maps `Ref*` ⇒ `Referrer::*`
  // (intent_itf.rs), exactly as it maps `MPort` ⇒ `Member::Port`.
  type Referrer =
    | RefPort(str)      // a port's owning tenant is absent (payload: the port name)
    | RefLinkEnd(str)   // a link end names an absent tenant (payload: the link name)
    | RefFabric(str)    // a fabric's forwarder is absent (payload: the fabric name)
    | RefCrypto(str)    // a crypto block's tenant is absent (payload: the tenant — crypto has no name)
    | RefExtra(str)     // an extra's tenant is absent (payload: the tenant — extra has no name)
    | RefPool(str)      // a Restricted drawer's pool holder is absent (payload: the drawing tenant)

  // The rule an intent broke, naming the offending construct. One variant per
  // rule (design D5; ADR-0003, spec.md "The compiler refuses by name"). The
  // `PoolWithoutRestricted` / `RestrictedWithoutPool` shapes are now
  // unrepresentable (vocabulary-v2 D1, PASS5-F4): `Isolation` carries the pool in
  // its Restricted payload, so a pool on a non-Restricted tenant and a Restricted
  // tenant without a pool have no constructor here. The TOML surface still names
  // both as parse errors (intent_raw.qnt raw-native refusals); compile does not.
  type Refusal =
    | TenantAbsent({ referrer: Referrer, tenant: str })     // a construct names a tenant not declared (DPDCEI-I1 generalised); referrer = the referencing site (vocabulary-v2 D3)
    | MemberUnresolved({ fabric: str, member: Member })         // a fabric member names a port/tenant/fabric not declared
    | SelfMember({ fabric: str, member: Member })               // a fabric member resolves to the fabric's own forwarder
    | CoLocatedConstruct({ construct: str, tenants: Set[str] }) // one construct's dpni rows held by two or more tenants in one container (design D4; matcher-unification)
    | Unanchored({ port: str, dpmac: int })                     // dpmac not in the inventory
    | ReservedAnchor({ port: str, dpmac: int, why: str })       // ADR-0003 §3 matrix, from Availability (spec name: Reserved)
    | ForeignAnchor({ port: str, dpmac: int, owner: str })      // the DPL owner label — ADR-0001 §4, from Availability (spec name: Foreign)
    | DoubleClaimed({ dpmac: int, constructs: Set[str] })       // two ports on one dpmac, or one port in two fabrics
    | OverRate({ port: str, rate: int, maxRate: int })          // rate > dpmac maxRate
    | FabricNotKernelForwarded({ fabric: str, forwardedBy: str })       // Hardware fabric whose forwarding tenant != KERNEL (dpsw.md)
    | PortTenantMismatch({ fabric: str, port: str, tenant: str }) // member port whose tenant != the fabric's forwarding tenant (types.qnt Port comment)
    | UnsupportedEdge({ fabric: str, member: str })             // Hardware fabric listing a Hardware fabric (object-model.md §2; derive.qnt (d))
    | MacTableOverflow({ fabric: str, numIfs: int, macTableSize: int, bound: int }) // Hardware fabric whose mac_table_size × interface count exceeds the 16-bit max_fdb_entries bound (dpsw.md; DPAA2UM T101)
    | FabricMemberOverflow({ fabric: str, numIfs: int, bound: int }) // Hardware fabric whose member count drives max_fdbs past its u8 field envelope 0..=255 (dpsw.md; dpsw-hardening design D2)
    | MacTableOnSoftwareFabric({ fabric: str })                 // a Software fabric declaring mac_table_size — hardware-switch sizing the software forwarder owns itself (dpsw.md)
    | EmptyFabric({ fabric: str })                              // a Hardware fabric deriving zero dpsw interfaces — MC num_ifs accepts 1..65535, so a 0-port switch is unrenderable (dpsw.md; DPAA2UM T101; DPSW-I1)
    | UnknownRateClass({ tenant: str, rates: List[int] })     // userspace-poll tenant terminating a rate class with no seeded worker row (design D3; ADR-0002; derive.qnt (b))
    | CoreBudgetExceeded({ tenant: str, t: int, maxCores: int }) // userspace-poll T > maxCores (design D3; ADR-0012 never rations)
    | QueueEnvelopeExceeded({ tenant: str, numQueues: int, hi: int }) // derived per-dpni queue count past the dpni.qnt numQueues 1-32 envelope (bead guu.4a; V-DPNI create surface)
    | ExtraNotCompanion({ tenant: str, family: Family })      // an extra on a family that is not one of the four companions (design D5; ADR-0003)
    | ExtraNotPositive({ tenant: str, family: Family, count: int }) // an extra whose count is below 1 (design D5; ADR-0003)
    | CryptoFlowsNotPositive({ tenant: str, ordinal: int, flows: int }) // a crypto block whose flows are below 1 (design D1; restool-baseline; dpseci.md); ordinal = the block's 1-based declaration position (task 2.6e)
    | CryptoFlowsOverDevice({ tenant: str, ordinal: int, flows: int, maxFlows: int }) // a crypto block whose flows exceed one dpseci's DPSECI_MAX_QUEUE_NUM queue pairs — one block is one device, so this cannot be realized; split into blocks (task 2.6e; dpseci.h)
    | Infeasible({ family: Family, needed: int, available: int }) // sum of derived objs of a family > an Observed bracket (ADR-0011; design D2)
    | UnpricedDataplane({ tenant: str, dataplane: Dataplane }) // a tenant whose dataplane ADR-0012 does not price (today UserspaceEvent; design D3)
    | HolderNotPublic({ tenant: str, holder: str })           // a Restricted tenant's pool holder is not Public (task 2.6c)
    | PoolChain({ tenant: str, holder: str })                 // a Restricted tenant's pool holder itself has a pool — no chains (task 2.6c)
    | PoolDataplaneMismatch({ tenant: str, drawer: Dataplane, holder: Dataplane }) // a Restricted tenant's dataplane differs from its holder's (task 2.6c; reserved kernel counts as kernel-netlink)
    | LinkSelfLoop({ link: str })                             // vocabulary-v2 D4: a link whose two ends resolve to the same tenant (parse.rs convert_link twin; the raw layer's own self-loop refusal is RawLinkSelfLoop). Design D11 config→api parity
    | RenameDoubleClaim({ construct: str, from: str })        // vocabulary-v2 D4: a rename `from` naming a construct currently declared and not itself renamed (parse.rs check_renames twin). Design D11 config→api parity
    | KernelDeclared                                          // vocabulary-v2 D4: the intent declares a tenant named `kernel` that is not the reserved kernel (parse.rs convert twin); nullary — the name is the fact
    | SteeringTenantUnresolved({ sharedUplink: str, tenant: str }) // a shared uplink's steeredBy names no declared tenant (design D5 (dpdmux-typestate))
    | UplinkUnresolved({ sharedUplink: str, port: str })      // a shared uplink's uplink names no declared port (design D5 (dpdmux-typestate))
    | ConsumerUnresolved({ sharedUplink: str, tenant: str })  // a shared uplink's consumer names no declared tenant (design D5 (dpdmux-typestate))
    | EmptySharedUplink({ sharedUplink: str })                // a shared uplink with no consumers: MC num_ifs accepts 1..65535 (baseline dpdmux.md Option inventory)
    | DuplicateConsumer({ sharedUplink: str, tenant: str })   // a shared uplink listing one consumer twice: both downlinks would wire one dpni (design D5 (dpdmux-typestate))
    | ConsumerOverflow({ sharedUplink: str, numIfs: int, bound: int }) // a shared uplink whose consumer count drives num_ifs past its 16-bit field envelope 1..65535 (design D5 (dpdmux-typestate))
    | UplinkTenantMismatch({ sharedUplink: str, port: str, tenant: str, steeredBy: str }) // an uplink port whose tenant != the steering tenant, the PortTenantMismatch law (design D5 (dpdmux-typestate))

  // A non-fatal note attached to an accepted compile (the review's
  // escape-hatch-warns rule). UnknownCeiling: the ceiling is Unknown, so
  // feasibility could not check the family — warn, never invent a number
  // (ADR-0011; design D2). UnmeasuredCombination: a userspace-poll tenant
  // terminates more than one seeded rate class, so the worker formula prices
  // its T over an unmeasured cross-class mix (design D3; ADR-0002) — flagged, never
  // silent, naming the tenant and the classes mixed.
  type Warning =
    | UnknownCeiling({ family: Family, needed: int })
    | UnmeasuredCombination({ tenant: str, rates: Set[int] })

  // The compile result: a plan with its warnings, or the complete refusal set.
  type Compiled = Ok({ plan: Plan, warnings: Set[Warning] }) | Refused(Set[Refusal])

  // ---- shared lookups ----

  pure def tenantNames(intent: Intent): Set[str] =
    intent.tenants.foldl(Set(), (acc, c) => acc.union(Set(c.name)))

  pure def tenantByName(intent: Intent, n: str): Option[Tenant] =
    intent.tenants.foldl(None, (acc, c) => if (c.name == n) Some(c) else acc)

  // ---- rule 1: a construct names an undeclared tenant (design D5; ADR-0003) ----
  // Generalises DPDCEI-I1's tenant-absence rule to every construct that
  // names a tenant: port tenant (`p.tenant`), link ends, fabric forwarder
  // (`f.forwardedBy`), crypto tenant, extra tenant. The `referrer` sum names the
  // site (vocabulary-v2 D3): a port/link/fabric by its own name, and crypto/extra
  // — which carry no name of their own — by the referencing tenant. No literal
  // "crypto"/"extra" token rides the construct-name space any longer.
  // No site can ever name the reserved kernel as absent, by two mechanisms. A
  // port's tenant and each link end is a `TenantRef` (vocabulary-v2 D2) whose
  // Kernel case carries no name — so TenantAbsent fires there only on the Named
  // case with an undeclared name. The fabric forwarder, crypto tenant, and extra
  // tenant are names: the guard exempts KERNEL, which resolves without being
  // declared, exactly as the parse boundary's resolution (rawResolves, intent_raw;
  // design D1; restool-baseline). Whether the kernel object then materialises for such a reference
  // is the business of the derivation (derive.qnt), not of resolution.
  pure def tenantAbsentRefusals(intent: Intent, inv: Inventory): Set[Refusal] =
    val names = tenantNames(intent)
    val fromPorts = intent.ports.foldl(Set(), (acc, p) =>
      match p.tenant {
        | Kernel => acc
        | Named(n) => if (names.contains(n)) acc else acc.union(Set(TenantAbsent({ referrer: RefPort(p.name), tenant: n })))
      })
    val fromLinks = intent.links.foldl(fromPorts, (acc, l) =>
      val a1 = match l.interfaceA {
        | Kernel => acc
        | Named(n) => if (names.contains(n)) acc else acc.union(Set(TenantAbsent({ referrer: RefLinkEnd(l.name), tenant: n })))
      }
      match l.interfaceB {
        | Kernel => a1
        | Named(n) => if (names.contains(n)) a1 else a1.union(Set(TenantAbsent({ referrer: RefLinkEnd(l.name), tenant: n })))
      })
    val fromFabrics = intent.fabrics.foldl(fromLinks, (acc, f) =>
      if (f.forwardedBy == KERNEL or names.contains(f.forwardedBy)) acc
      else acc.union(Set(TenantAbsent({ referrer: RefFabric(f.name), tenant: f.forwardedBy }))))
    val fromCrypto = intent.crypto.foldl(fromFabrics, (acc, k) =>
      if (k.tenant == KERNEL or names.contains(k.tenant)) acc
      else acc.union(Set(TenantAbsent({ referrer: RefCrypto(k.tenant), tenant: k.tenant }))))
    intent.extras.fold(fromCrypto, (acc, e) =>
      if (e.tenant == KERNEL or names.contains(e.tenant)) acc
      else acc.union(Set(TenantAbsent({ referrer: RefExtra(e.tenant), tenant: e.tenant }))))

  // ---- rule 2: a fabric member names something not declared ----
  pure def memberUnresolvedRefusals(intent: Intent, inv: Inventory): Set[Refusal] =
    val names = tenantNames(intent)
    intent.fabrics.foldl(Set(), (acc, f) =>
      f.members.foldl(acc, (a2, m) =>
        match m {
          | MPort(p) => if (portByName(intent, p) == None) a2.union(Set(MemberUnresolved({ fabric: f.name, member: m }))) else a2
          | MTenant(c) => if (not(names.contains(c))) a2.union(Set(MemberUnresolved({ fabric: f.name, member: m }))) else a2
          | MFabric(h) => if (fabricByName(intent, h) == None) a2.union(Set(MemberUnresolved({ fabric: f.name, member: m }))) else a2
        }))

  // ---- rule 3: a fabric member resolves to the fabric's own forwarder ----
  // A hardware fabric may list its own forwarder (the kernel's dpni on its own
  // dpsw, figure 5); a software fabric wiring itself is a refusal.
  // A software fabric listing a same-forwarder software fabric wires the forwarder
  // to itself through the chain. Hoisted out of the match arm: the
  // quint→Apalache translator (0.56.1) dies without a message on a match
  // nested inside a match arm next to a constructor-wildcard arm.
  pure def selfViaChain(intent: Intent, f: Fabric, h: str): bool =
    match fabricByName(intent, h) {
      | Some(g) => f.switching == Software and g.switching == Software and g.forwardedBy == f.forwardedBy
      | None => false
    }

  pure def selfMemberRefusals(intent: Intent, inv: Inventory): Set[Refusal] =
    intent.fabrics.foldl(Set(), (acc, f) =>
      f.members.foldl(acc, (a2, m) =>
        match m {
          | MTenant(c) =>
              if (f.switching == Software and c == f.forwardedBy)
                a2.union(Set(SelfMember({ fabric: f.name, member: m })))
              else a2
          | MFabric(h) =>
              if (h == f.name or selfViaChain(intent, f, h))
                a2.union(Set(SelfMember({ fabric: f.name, member: m })))
              else a2
          | _ => a2
        }))

  // ---- rule 3b: one construct's dpni rows for two tenants in one container (design D4; matcher-unification) ----
  // Every non-port dpni row (link end, attach, either wire end, downlink) is
  // labelled with its construct name and sits in its tenant's container. Two
  // tenants holding one construct's rows in one container leave the board
  // unable to tell whose row is whose, so the shape refuses. One tenant's own
  // rows (the forwarder's per-member wire rows) never collide.
  pure def coLocatedRefusals(intent: Intent, inv: Inventory): Set[Refusal] =
    val held = effectiveTenants(intent, inv).foldl(Set(), (acc, c) =>
      dpniConstructs(intent, c.name).exclude(terminatedPortNames(intent, c.name))
        .fold(acc, (a2, k) => a2.union(Set({ construct: k, container: containerOf(c), tenant: c.name }))))
    held.fold(Set(), (acc, h) =>
      val ts = held.filter(x => x.construct == h.construct and x.container == h.container).map(x => x.tenant)
      if (ts.size() > 1) acc.union(Set(CoLocatedConstruct({ construct: h.construct, tenants: ts }))) else acc)

  // ---- rule 4: the port's dpmac anchor (design D2; ADR-0003 §3; ADR-0001 §4) ----
  pure def anchorRefusals(intent: Intent, inv: Inventory): Set[Refusal] =
    intent.ports.foldl(Set(), (acc, p) =>
      if (not(inv.dpmacs.keys().contains(p.dpmac)))
        acc.union(Set(Unanchored({ port: p.name, dpmac: p.dpmac })))
      else match availabilityOf(inv, { fam: Dpmac, num: p.dpmac }) {
        | Reserved(why) => acc.union(Set(ReservedAnchor({ port: p.name, dpmac: p.dpmac, why: why })))
        | Foreign(o) => acc.union(Set(ForeignAnchor({ port: p.name, dpmac: p.dpmac, owner: o })))
        | Free => if (p.rate > inv.dpmacs.get(p.dpmac).maxRate)
                    acc.union(Set(OverRate({ port: p.name, rate: p.rate, maxRate: inv.dpmacs.get(p.dpmac).maxRate })))
                  else acc
      })

  // ---- rule 5: a dpmac or a port claimed twice (design D5; ADR-0003) ----
  pure def portsOnDpmac(intent: Intent, d: int): Set[str] =
    intent.ports.foldl(Set(), (acc, p) => if (p.dpmac == d) acc.union(Set(p.name)) else acc)

  pure def claimedDpmacs(intent: Intent): Set[int] =
    intent.ports.foldl(Set(), (acc, p) => acc.union(Set(p.dpmac)))

  pure def fabricsNamingPort(intent: Intent, pn: str): Set[str] =
    intent.fabrics.foldl(Set(), (acc, f) =>
      if (f.members.select(m => memberIsPort(m, pn)).length() > 0) acc.union(Set(f.name)) else acc)

  // A shared uplink's uplink claims its port's dpmac as dpdmux.if0, the same
  // single-claimant edge a fabric member port is (design D5 (dpdmux-typestate)).
  pure def uplinksNamingPort(intent: Intent, pn: str): Set[str] =
    intent.sharedUplinks.foldl(Set(), (acc, u) => if (u.uplink == pn) acc.union(Set(u.name)) else acc)

  pure def portClaimants(intent: Intent, pn: str): Set[str] =
    fabricsNamingPort(intent, pn).union(uplinksNamingPort(intent, pn))

  pure def memberPortNames(intent: Intent): Set[str] =
    intent.fabrics.foldl(Set(), (acc, f) =>
      f.members.foldl(acc, (a2, m) => match m { | MPort(p) => a2.union(Set(p)) | _ => a2 }))
      .union(intent.sharedUplinks.foldl(Set(), (acc, u) => acc.union(Set(u.uplink))))

  pure def dpmacOfPortName(intent: Intent, pn: str): int =
    match portByName(intent, pn) { | Some(p) => p.dpmac | None => 0 }

  pure def doubleClaimedRefusals(intent: Intent, inv: Inventory): Set[Refusal] =
    val byDpmac = claimedDpmacs(intent)
      .filter(d => portsOnDpmac(intent, d).size() >= 2)
      .map(d => DoubleClaimed({ dpmac: d, constructs: portsOnDpmac(intent, d) }))
    val byFabric = memberPortNames(intent)
      .filter(pn => portClaimants(intent, pn).size() >= 2)
      .map(pn => DoubleClaimed({ dpmac: dpmacOfPortName(intent, pn), constructs: portClaimants(intent, pn) }))
    byDpmac.union(byFabric)

  // ---- rule 6: fabric forwarding, port tenancy, and unsupported edges (design D4/D5; ADR-0003) ----
  // The two member checks hoisted out of their match arms (same
  // translator limit as selfViaChain above).
  pure def portOwnerMismatchOf(intent: Intent, f: Fabric, pn: str): Set[Refusal] =
    match portByName(intent, pn) {
      // The port's owner is a `TenantRef` (vocabulary-v2 D2); resolve it to the
      // name the fabric forwarder is spelled as before comparing.
      | Some(port) => if (tenantRefName(port.tenant) != f.forwardedBy)
                        Set(PortTenantMismatch({ fabric: f.name, port: pn, tenant: tenantRefName(port.tenant) }))
                      else Set()
      | None => Set()
    }

  pure def memberIsHwFabric(intent: Intent, h: str): bool =
    match fabricByName(intent, h) {
      | Some(g) => g.switching == Hardware
      | None => false
    }

  pure def fabricRulesRefusals(intent: Intent, inv: Inventory): Set[Refusal] =
    intent.fabrics.foldl(Set(), (acc, f) =>
      val notKernel = if (f.switching == Hardware and f.forwardedBy != KERNEL)
                        Set(FabricNotKernelForwarded({ fabric: f.name, forwardedBy: f.forwardedBy }))
                      else Set()
      val mismatches = f.members.foldl(Set(), (a2, m) =>
        match m {
          | MPort(p) => a2.union(portOwnerMismatchOf(intent, f, p))
          | _ => a2
        })
      val unsupported = if (f.switching == Hardware)
        f.members.foldl(Set(), (a2, m) =>
          match m {
            | MFabric(h) => if (memberIsHwFabric(intent, h))
                              a2.union(Set(UnsupportedEdge({ fabric: f.name, member: h })))
                            else a2
            | _ => a2
          })
        else Set()
      acc.union(notKernel).union(mismatches).union(unsupported))

  // ---- rule 6b: switched-domain MAC-table sizing (dpsw-typestate task 2.1) ----
  // A Hardware fabric's max_fdb_entries is mac_table_size × its interface count
  // (derive.qnt dpswObjs); the product must fit the 16-bit field or the switch is
  // unbuildable — refused with the operator's own numbers. A Software fabric owns
  // its own forwarding table, so a mac_table_size on one is a hardware-switch knob
  // misapplied — refused naming the field. None declared is neither.
  pure def macTableRefusals(intent: Intent, inv: Inventory): Set[Refusal] =
    intent.fabrics.foldl(Set(), (acc, f) =>
      match f.macTableSize {
        | None => acc
        | Some(b) =>
            match f.switching {
              | Software => acc.union(Set(MacTableOnSoftwareFabric({ fabric: f.name })))
              | Hardware =>
                  val ni = hwFabricAttachPoints(intent, f).length()
                  if (b * ni > MAX_FDB_ENTRIES)
                    acc.union(Set(MacTableOverflow({ fabric: f.name, numIfs: ni, macTableSize: b, bound: MAX_FDB_ENTRIES })))
                  else acc
            }
      })

  // ---- rule 6c: a Hardware fabric with no interfaces (dpsw-typestate task 2.2) ----
  // A Hardware fabric deriving zero dpsw interfaces (hwFabricAttachPoints empty,
  // derive.qnt) is a 0-port switch: the MC's num_ifs accepts 1..65535 (dpsw.md;
  // DPAA2UM T101), so it is unrenderable — refused. This closes the only path
  // emitting max_fdb_entries = 0 (a declared mac_table_size × 0 interfaces). A
  // Software fabric owns its own forwarder, so it is exempt.
  pure def emptyFabricRefusals(intent: Intent, inv: Inventory): Set[Refusal] =
    intent.fabrics.foldl(Set(), (acc, f) =>
      if (f.switching == Hardware and hwFabricAttachPoints(intent, f).length() == 0)
        acc.union(Set(EmptyFabric({ fabric: f.name })))
      else acc)

  // ---- rule 6d: the member-count bound (dpsw-hardening design D2; M2) ----
  // A Hardware fabric derives one FDB per interface (maxFdbs == numIfs,
  // derive.qnt dpswObjs); max_fdbs is a u8-shaped field (0..=255, dpsw.md), so a
  // member count past MAX_FDBS drives it out of the field and the switch is
  // unbuildable — refused at compile with the operator's own count, never reaching
  // dispatch as a construction error. Mirrors macTableRefusals' Hardware arm.
  pure def memberCountRefusals(intent: Intent, inv: Inventory): Set[Refusal] =
    intent.fabrics.foldl(Set(), (acc, f) =>
      if (f.switching == Hardware)
        val ni = hwFabricAttachPoints(intent, f).length()
        if (ni > MAX_FDBS)
          acc.union(Set(FabricMemberOverflow({ fabric: f.name, numIfs: ni, bound: MAX_FDBS })))
        else acc
      else acc)

  // ---- rule 7: userspace-poll thread-count sizing (design D3; ADR-0012) ----
  // Under the online-CPU reading of open question 2 (KERNEL_BUDGET_IS_DPIO_COUNT =
  // false), maxCores is not a bound on the kernel dataplane, so no
  // CoreBudgetExceeded fires for a kernel tenant. The queue-envelope fence (bead
  // guu.4a) is two-sided: the derived per-dpni numQueues (poll = T, kernel = cpus,
  // derive.qnt sizeTenant) must land in the dpni.qnt 1-32 envelope (V-DPNI create
  // surface), or the plan is unrepresentable on the wire — refused, not degraded
  // to the MC default. Poll's budget and envelope checks are independent (both
  // may fire, sets union).
  pure def sizingRefusals(intent: Intent, inv: Inventory): Set[Refusal] =
    intent.tenants.foldl(Set(), (acc, c) =>
      if (c.dataplane == UserspacePoll)
        val ports = terminatedPorts(intent, c.name)
        match threadCount(ports) {
          | None => acc.union(Set(UnknownRateClass({ tenant: c.name, rates: ports.foldl([], (a, p) => a.append(p.rate)) })))
          | Some(t) =>
              val budget = if (t > c.maxCores) Set(CoreBudgetExceeded({ tenant: c.name, t: t, maxCores: c.maxCores })) else Set()
              val envelope = if (t > NUM_QUEUES_HI) Set(QueueEnvelopeExceeded({ tenant: c.name, numQueues: t, hi: NUM_QUEUES_HI })) else Set()
              acc.union(budget).union(envelope)
        }
      else if (c.dataplane == KernelNetlink)
        val cpus = kernelCores(inv, c)
        if (cpus > NUM_QUEUES_HI) acc.union(Set(QueueEnvelopeExceeded({ tenant: c.name, numQueues: cpus, hi: NUM_QUEUES_HI }))) else acc
      else acc)

  // ---- rule 8: additive extras (design D5; ADR-0003) ----
  // An extra on a non-companion family is never silently ignored; an extra
  // whose count is below 1 (a no-op or a lowering) refuses. Both checks are
  // independent — an extra can trip both. Extras are additive, matched by
  // (tenant, family), so there is no request comparison. An absent tenant is
  // skipped — TenantAbsent fires for it in rule 1.
  pure def extraRefusals(intent: Intent, inv: Inventory): Set[Refusal] =
    intent.extras.fold(Set(), (acc, e) =>
      val notCompanion = if (not(Set(Dpio, Dpbp, Dpmcp, Dpcon).contains(e.family)))
                           Set(ExtraNotCompanion({ tenant: e.tenant, family: e.family }))
                         else Set()
      val notPositive = if (e.count < 1)
                          Set(ExtraNotPositive({ tenant: e.tenant, family: e.family, count: e.count }))
                        else Set()
      acc.union(notCompanion).union(notPositive))

  // ---- rule 9: a crypto block's flows out of the one-device range (design D1; restool-baseline; dpseci.md) ----
  // A [[crypto]] block sizes ONE dpseci to its flows, so its flows must land in
  // the device's realizable range 1..DPSECI_MAX_QUEUE_NUM: flows < 1 would size
  // a zero-queue accelerator (CryptoFlowsNotPositive); flows above the ceiling
  // demands more queue pairs than one dpseci carries (CryptoFlowsOverDevice) —
  // not clamped, refused, since one block is one device (task 2.6e), and the
  // operator's remedy is splitting the demand into blocks, which per-block
  // sizing now makes expressible. maxFlows rides the payload so the message is
  // self-standing. An absent tenant is skipped — TenantAbsent fires for it in
  // rule 1. Both refusals name the block's 1-based declaration ordinal (task
  // 2.6e): two bad blocks of one tenant that share a flows value would
  // otherwise collapse in the Set to a single refusal, hiding one — the ordinal
  // keeps each block's refusal distinct (spec.md "all violations at once").
  pure def cryptoRefusals(intent: Intent, inv: Inventory): Set[Refusal] =
    intent.crypto.foldl({ i: 0, set: Set() }, (acc, k) =>
      { i: acc.i + 1,
        set: if (k.flows < 1)
               acc.set.union(Set(CryptoFlowsNotPositive({ tenant: k.tenant, ordinal: acc.i + 1, flows: k.flows })))
             else if (k.flows > DPSECI_MAX_QUEUE_NUM)
               acc.set.union(Set(CryptoFlowsOverDevice({ tenant: k.tenant, ordinal: acc.i + 1, flows: k.flows, maxFlows: DPSECI_MAX_QUEUE_NUM })))
             else acc.set }).set

  // ---- rule 10: cross-plan feasibility against the ceilings (ADR-0011; design D2) ----
  // available = the ceiling's n; whether foreign/DPL objects already on the
  // board should be subtracted is the fit check's question (task 2.5). Unknown
  // ceilings produce a warning (below), never a refusal.
  pure def feasibilityRefusals(intent: Intent, inv: Inventory): Set[Refusal] =
    val plan = derive(intent, inv)
    DERIVED_FAMILIES.fold(Set(), (acc, fam) =>
      val needed = plan.objs.filter(o => o.key.family == fam).size()
      match inv.ceilings.get(fam) {
        // Live free, not a bracket: plan total vs free breaks the fixpoint (V-CEIL-1).
        | Counted(_) => acc
        | Observed(o) => if (needed > o.n) acc.union(Set(Infeasible({ family: fam, needed: needed, available: o.n }))) else acc
        | Unknown => acc
      })

  // ---- rule 11: a tenant whose dataplane has no companion pricing (design D3; ADR-0012) ----
  // UserspaceEvent has no ADR-0012 draw, so the derivation cannot size it
  // (intent/derive.qnt hasPricing skips it); the refusal is the answer.
  pure def unpricedDataplaneRefusals(intent: Intent, inv: Inventory): Set[Refusal] =
    intent.tenants.foldl(Set(), (acc, c) =>
      if (hasPricing(c)) acc
      else acc.union(Set(UnpricedDataplane({ tenant: c.name, dataplane: c.dataplane }))))

  // ---- rule 12: tenant isolation and pooling (task 2.6c; vocabulary-v2 D1) ----
  // The private-VLAN shape the MC container tree enforces, stated as the
  // pool-holder contradictions a type cannot carry — they need cross-tenant
  // lookups. Restrictedness is read off the `Restricted(pool)` payload, not a
  // sentinel: the two contradiction shapes (a pool on a non-Restricted tenant, a
  // Restricted tenant with no pool) are now unrepresentable, so only the
  // holder-relationship refusals remain. A named holder must exist (TenantAbsent,
  // referrer Pool(drawer)), must be Public, and must not itself carry a pool (no
  // chains); and the drawer's dataplane must equal the holder's — the reserved
  // kernel counting as kernel-netlink, so a kernel-netlink drawer must pool the
  // kernel and a userspace-poll drawer pooling the kernel is a mismatch.
  // UnpricedDataplane (rule 11) is untouched.
  // Whether the holder itself carries a pool (a chain): read off the Restricted
  // payload, never a "" sentinel. The pool NAME is not needed here — PoolChain names
  // the drawer and its holder — so this answers the yes/no question actually asked.
  // The Rust twin reads the same off `Isolation::Restricted { .. }` (refuse.rs
  // pool_refusals), no sentinel.
  pure def holderHasPool(h: Tenant): bool =
    match h.isolation { | Restricted(_) => true | _ => false }

  pure def poolRefusals(intent: Intent, inv: Inventory): Set[Refusal] =
    intent.tenants.foldl(Set(), (acc, c) =>
      match c.isolation {
        | Restricted(pool) =>
            if (pool == KERNEL)
              if (c.dataplane != KernelNetlink)
                acc.union(Set(PoolDataplaneMismatch({ tenant: c.name, drawer: c.dataplane, holder: KernelNetlink })))
              else acc
            else match tenantByName(intent, pool) {
              | None => acc.union(Set(TenantAbsent({ referrer: RefPool(c.name), tenant: pool })))
              | Some(h) =>
                  (if (h.isolation != Public) Set(HolderNotPublic({ tenant: c.name, holder: pool })) else Set())
                    .union(if (holderHasPool(h)) Set(PoolChain({ tenant: c.name, holder: pool })) else Set())
                    .union(if (c.dataplane != h.dataplane) Set(PoolDataplaneMismatch({ tenant: c.name, drawer: c.dataplane, holder: h.dataplane })) else Set())
                    .union(acc)
            }
        | _ => acc
      })

  // ---- rules 13-15: the three parity refusals (vocabulary-v2 D4) ----
  // Each mirrors a parse-side check verbatim (same predicate, refusal instead of
  // Err), closing the design-D11 (restool-baseline) one-sided rows for a programmatic Intent.

  // parse.rs convert_link twin: a link whose two ends resolve to the same tenant
  // (with TenantRef, two Kernel ends are the same tenant too — `==` on the sum).
  pure def linkSelfLoopRefusals(intent: Intent, inv: Inventory): Set[Refusal] =
    intent.links.foldl(Set(), (acc, l) =>
      if (l.interfaceA == l.interfaceB) acc.union(Set(LinkSelfLoop({ link: l.name }))) else acc)

  // parse.rs convert twin: the intent declares a tenant named `kernel` that is NOT
  // the reserved kernel. The reserved kernel (`kernelTenant(cpus)`, KernelNetlink +
  // Public) is legitimately materialised into the tenant list by the frontend and
  // derive (intent/derive.qnt effectiveTenants) and must compile, so only a
  // kernel-named tenant of a NON-reserved shape is the programmatic declaration the
  // parse boundary refuses at the TOML surface.
  pure def kernelDeclaredRefusals(intent: Intent, inv: Inventory): Set[Refusal] =
    if (intent.tenants.foldl(false, (a, c) => a or (c.name == KERNEL and c != kernelTenant(c.maxCores))))
      Set(KernelDeclared) else Set()

  // parse.rs check_renames twin: a rename `from` naming a construct currently
  // declared and not itself renamed away claims it twice. Tenants resolve against
  // declared tenants; ports/links/fabrics against their shared namespace (the same
  // two-namespace split parse.rs makes).
  // "Declared and not itself renamed away": the target is present AND its own `from`
  // is NotRenamed — the sum's nullary arm, no "" sentinel (Rust twin: `renamed.is_none()`).
  pure def tenantDeclaredUnrenamed(intent: Intent, n: str): bool =
    intent.tenants.foldl(false, (a, t) => a or (t.name == n and t.from == NotRenamed))
  pure def constructDeclaredUnrenamed(intent: Intent, n: str): bool = or {
    intent.ports.foldl(false, (a, p) => a or (p.name == n and p.from == NotRenamed)),
    intent.links.foldl(false, (a, l) => a or (l.name == n and l.from == NotRenamed)),
    intent.fabrics.foldl(false, (a, f) => a or (f.name == n and f.from == NotRenamed)),
    intent.sharedUplinks.foldl(false, (a, u) => a or (u.name == n and u.from == NotRenamed)),
  }
  pure def renameDoubleClaimRefusals(intent: Intent, inv: Inventory): Set[Refusal] =
    val fromTenants = intent.tenants.foldl(Set(), (acc, t) =>
      match t.from {
        | RenamedFrom(f) => if (tenantDeclaredUnrenamed(intent, f))
            acc.union(Set(RenameDoubleClaim({ construct: t.name, from: f }))) else acc
        | NotRenamed => acc
      })
    val fromPorts = intent.ports.foldl(fromTenants, (acc, p) =>
      match p.from {
        | RenamedFrom(f) => if (constructDeclaredUnrenamed(intent, f))
            acc.union(Set(RenameDoubleClaim({ construct: p.name, from: f }))) else acc
        | NotRenamed => acc
      })
    val fromLinks = intent.links.foldl(fromPorts, (acc, l) =>
      match l.from {
        | RenamedFrom(f) => if (constructDeclaredUnrenamed(intent, f))
            acc.union(Set(RenameDoubleClaim({ construct: l.name, from: f }))) else acc
        | NotRenamed => acc
      })
    val fromFabrics = intent.fabrics.foldl(fromLinks, (acc, f) =>
      match f.from {
        | RenamedFrom(fr) => if (constructDeclaredUnrenamed(intent, fr))
            acc.union(Set(RenameDoubleClaim({ construct: f.name, from: fr }))) else acc
        | NotRenamed => acc
      })
    intent.sharedUplinks.foldl(fromFabrics, (acc, u) =>
      match u.from {
        | RenamedFrom(fr) => if (constructDeclaredUnrenamed(intent, fr))
            acc.union(Set(RenameDoubleClaim({ construct: u.name, from: fr }))) else acc
        | NotRenamed => acc
      })

  // ---- rule 16: shared-uplink name resolution (design D5 (dpdmux-typestate)) ----
  // Structural totality only, so the derivation is never partial: the steering
  // tenant, every consumer, and the uplink port must be declared, and at least
  // one consumer must exist, each listed once. Unlike a fabric forwarder, steeredBy does not exempt
  // the reserved kernel: an undeclared kernel derives no dpdmux to wire (the
  // MemberUnresolved rule for MTenant). The tenancy and num_ifs envelope
  // refusals are not structural and live in rule 16b.
  pure def sharedUplinkRefusals(intent: Intent, inv: Inventory): Set[Refusal] =
    val names = tenantNames(intent)
    intent.sharedUplinks.foldl(Set(), (acc, u) =>
      val steer = if (names.contains(u.steeredBy)) Set()
                  else Set(SteeringTenantUnresolved({ sharedUplink: u.name, tenant: u.steeredBy }))
      val uplink = if (portByName(intent, u.uplink) == None) Set(UplinkUnresolved({ sharedUplink: u.name, port: u.uplink }))
                   else Set()
      val consumers = u.consumers.foldl(Set(), (a2, c) =>
        if (names.contains(c)) a2 else a2.union(Set(ConsumerUnresolved({ sharedUplink: u.name, tenant: c }))))
      val empty = if (u.consumers.length() == 0) Set(EmptySharedUplink({ sharedUplink: u.name })) else Set()
      val dups = u.consumers.foldl(Set(), (a2, c) =>
        if (u.consumers.select(x => x == c).length() > 1) a2.union(Set(DuplicateConsumer({ sharedUplink: u.name, tenant: c }))) else a2)
      acc.union(steer).union(uplink).union(consumers).union(empty).union(dups))

  // ---- rule 16b: shared-uplink tenancy and the num_ifs envelope (design D5 (dpdmux-typestate)) ----
  // The uplink port belongs to the steering tenant, as a fabric member port belongs to
  // the forwarder (rule 6). num_ifs is the consumer count, a 16-bit MC field, so a count
  // past the envelope refuses at compile, never at dispatch (the FabricMemberOverflow
  // shape). No matrix refusal exists: steeredBy fixes the method through the steering
  // tenant's dataplane, so a restool-only owner has no spelling (DPDMUX-I2).
  pure val MUX_NUM_IFS_ENVELOPE: int = 65535
  pure def sharedUplinkRulesRefusals(intent: Intent, numIfsEnvelope: int): Set[Refusal] =
    intent.sharedUplinks.foldl(Set(), (acc, u) =>
      val mismatch = match portByName(intent, u.uplink) {
        | Some(port) => if (tenantRefName(port.tenant) != u.steeredBy)
                          Set(UplinkTenantMismatch({ sharedUplink: u.name, port: u.uplink,
                                                     tenant: tenantRefName(port.tenant), steeredBy: u.steeredBy }))
                        else Set()
        | None => Set()
      }
      val n = u.consumers.length()
      val overflow = if (n > numIfsEnvelope)
                       Set(ConsumerOverflow({ sharedUplink: u.name, numIfs: n, bound: numIfsEnvelope }))
                     else Set()
      acc.union(mismatch).union(overflow))

  // Every rule runs unconditionally; the refusal set is their union.
  pure def refusals(intent: Intent, inv: Inventory, numIfsEnvelope: int): Set[Refusal] =
    tenantAbsentRefusals(intent, inv)
      .union(memberUnresolvedRefusals(intent, inv))
      .union(selfMemberRefusals(intent, inv))
      .union(coLocatedRefusals(intent, inv))
      .union(anchorRefusals(intent, inv))
      .union(doubleClaimedRefusals(intent, inv))
      .union(fabricRulesRefusals(intent, inv))
      .union(macTableRefusals(intent, inv))
      .union(emptyFabricRefusals(intent, inv))
      .union(memberCountRefusals(intent, inv))
      .union(sizingRefusals(intent, inv))
      .union(extraRefusals(intent, inv))
      .union(cryptoRefusals(intent, inv))
      .union(feasibilityRefusals(intent, inv))
      .union(unpricedDataplaneRefusals(intent, inv))
      .union(poolRefusals(intent, inv))
      .union(linkSelfLoopRefusals(intent, inv))
      .union(kernelDeclaredRefusals(intent, inv))
      .union(renameDoubleClaimRefusals(intent, inv))
      .union(sharedUplinkRefusals(intent, inv))
      .union(sharedUplinkRulesRefusals(intent, numIfsEnvelope))

  // A warning per derived family whose ceiling is Unknown and whose count is
  // non-zero (ADR-0011: the cap ended, or the family was never measured).
  pure def warnings(intent: Intent, inv: Inventory): Set[Warning] =
    val plan = derive(intent, inv)
    val ceilingWarnings = DERIVED_FAMILIES.fold(Set(), (acc, fam) =>
      val needed = plan.objs.filter(o => o.key.family == fam).size()
      match inv.ceilings.get(fam) {
        | Unknown => if (needed > 0) acc.union(Set(UnknownCeiling({ family: fam, needed: needed }))) else acc
        | _ => acc
      })
    // one UnmeasuredCombination per userspace-poll tenant whose terminated
    // ports span more than one seeded rate class (design D3; ADR-0002): the formula
    // prices the mix, but cross-class pricing is unmeasured — flag it, never
    // pass silently.
    intent.tenants.foldl(ceilingWarnings, (acc, c) =>
      if (c.dataplane == UserspacePoll and seededRateClasses(intent, c.name).size() > 1)
        acc.union(Set(UnmeasuredCombination({ tenant: c.name, rates: seededRateClasses(intent, c.name) })))
      else acc)

  // The total function: an empty refusal set yields the plan and its warnings,
  // else the complete refusal set.
  pure def compile(intent: Intent, inv: Inventory): Compiled =
    compileWithin(intent, inv, MUX_NUM_IFS_ENVELOPE)

  // compile with the num_ifs envelope as a parameter: production is always
  // MUX_NUM_IFS_ENVELOPE; the alphabet lowers it to reach ConsumerOverflow.
  pure def compileWithin(intent: Intent, inv: Inventory, numIfsEnvelope: int): Compiled =
    val rs = refusals(intent, inv, numIfsEnvelope)
    if (rs == Set()) Ok({ plan: derive(intent, inv), warnings: warnings(intent, inv) })
    else Refused(rs)

  // A value use for every sum-type constructor inside the module: the
  // verify-path flattener drops a constructor whose only value use sits in
  // another module (QNT404; see intent/types.qnt ETH_IFS block).
  // A value use for every Referrer constructor (QNT404; the flattener needs each
  // constructor used in this module — the TenantAbsent below uses only one).
  pure val REFERRERS_USE: Set[Referrer] =
    Set(RefPort("p"), RefLinkEnd("l"), RefFabric("f"), RefCrypto("c"), RefExtra("e"), RefPool("d"))
  pure val REFUSALS_USE: Set[Refusal] = Set(
    TenantAbsent({ referrer: RefPort("c"), tenant: "x" }),
    MemberUnresolved({ fabric: "f", member: MPort("p") }),
    SelfMember({ fabric: "f", member: MTenant("c") }),
    CoLocatedConstruct({ construct: "k", tenants: Set() }),
    Unanchored({ port: "p", dpmac: 0 }),
    ReservedAnchor({ port: "p", dpmac: 0, why: "w" }),
    ForeignAnchor({ port: "p", dpmac: 0, owner: "o" }),
    DoubleClaimed({ dpmac: 0, constructs: Set() }),
    OverRate({ port: "p", rate: 0, maxRate: 0 }),
    FabricNotKernelForwarded({ fabric: "f", forwardedBy: "o" }),
    PortTenantMismatch({ fabric: "f", port: "p", tenant: "o" }),
    UnsupportedEdge({ fabric: "f", member: "m" }),
    MacTableOverflow({ fabric: "f", numIfs: 0, macTableSize: 0, bound: 0 }),
    FabricMemberOverflow({ fabric: "f", numIfs: 0, bound: 0 }),
    MacTableOnSoftwareFabric({ fabric: "f" }),
    EmptyFabric({ fabric: "f" }),
    UnknownRateClass({ tenant: "c", rates: [] }),
    CoreBudgetExceeded({ tenant: "c", t: 0, maxCores: 0 }),
    QueueEnvelopeExceeded({ tenant: "c", numQueues: 0, hi: 0 }),
    ExtraNotCompanion({ tenant: "c", family: Dpni }),
    ExtraNotPositive({ tenant: "c", family: Dpio, count: 0 }),
    CryptoFlowsNotPositive({ tenant: "c", ordinal: 0, flows: 0 }),
    CryptoFlowsOverDevice({ tenant: "c", ordinal: 0, flows: 0, maxFlows: 0 }),
    Infeasible({ family: Dpbp, needed: 0, available: 0 }),
    UnpricedDataplane({ tenant: "c", dataplane: UserspaceEvent }),
    HolderNotPublic({ tenant: "c", holder: "h" }),
    PoolChain({ tenant: "c", holder: "h" }),
    PoolDataplaneMismatch({ tenant: "c", drawer: UserspacePoll, holder: KernelNetlink }),
    LinkSelfLoop({ link: "l" }),
    RenameDoubleClaim({ construct: "c", from: "old" }),
    KernelDeclared,
    SteeringTenantUnresolved({ sharedUplink: "u", tenant: "x" }),
    UplinkUnresolved({ sharedUplink: "u", port: "p" }),
    ConsumerUnresolved({ sharedUplink: "u", tenant: "x" }),
    EmptySharedUplink({ sharedUplink: "u" }),
    DuplicateConsumer({ sharedUplink: "u", tenant: "x" }),
    ConsumerOverflow({ sharedUplink: "u", numIfs: 0, bound: 0 }),
    UplinkTenantMismatch({ sharedUplink: "u", port: "p", tenant: "o", steeredBy: "s" }))
  pure val WARNINGS_USE: Set[Warning] = Set(
    UnknownCeiling({ family: Dpio, needed: 0 }),
    UnmeasuredCombination({ tenant: "c", rates: Set() }))
  pure val COMPILED_USE: Set[Compiled] = Set(
    Ok({ plan: { objs: Set(), edges: Set(), order: [], provenance: Map() }, warnings: Set() }),
    Refused(Set()))
}
