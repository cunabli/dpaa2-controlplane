// The pure derivation `derive(intent, inventory): Plan` (openspec change
// `intent-layer`, design D3/D4/D6; ADR-0005 §2): intent plus the observed
// hardware offer become the complete object plan — every object keyed by
// (tenant, family, ordinal), every derived count carrying its rule, its
// source construct, and its evidence anchor as a provenance DAG. The
// numbers live in the ADRs, the family modules, and companions.qnt; they
// are read here by reference, never restated.
//
// The topology the fabric rules transcribe is DPAA2 User Manual §2.2.2,
// figure 6 (a)–(c): (a) a dpni↔dpmac port, (b) a dpni↔dpni pseudo-wire,
// (c) a dpsw with dpmac and dpni endpoints. A fabric carries a switching
// qualifier: Hardware is a dpsw (6c); Software is the forwarder bridging its
// own dpnis, seen only as 6b wires and 6a ports.
//
// This module assumes an intent the refusals of task 1.3 have not rejected
// (the total function's other half lands in intent/refuse.qnt): a claimed
// dpmac is anchored and single-claimant, an extra is a companion family with a
// positive count, a hardware fabric is kernel-forwarded, a rate class is
// seeded. The
// derivation of a refused intent is undefined, not wrong.
//
// Open items left for 1.3 (refusals) and 3.1 (Rust label rendering):
//   (a) the label is the owning construct's name, bounded to restool's 15-char
//       set-label cap by the decision-13 name rule (ADR-0015), so it is
//       lossless — never the overflowing `<tenant>/<family>/<ordinal>`
//       rendering. The ObjectKey remains the identity; the name is the
//       re-association seam (ADR-0010 §4 as refined by ADR-0015).
//   (b) a tenant terminating an unseeded rate class has no thread count —
//       threadCount returns None; 1.3 refuses it UnknownRateClass. 1.2 reads
//       None as 0 and never reaches that intent. A mix of *seeded* classes
//       does have a thread count (the per-port worker sum) and compiles with
//       an unmeasured-combination warning (design D3; ADR-0002).
//   (c) a portless poll-mode tenant takes T = 1 by the main-only rule
//       below (main + workers, no port ⇒ no worker); 1.3 may narrow it.
//   (d) Hardware-in-Hardware membership (a dpsw interface as another
//       dpsw's interface) derives nothing; 1.3 refuses it.
//   (e) a member port whose tenant differs from its fabric's forwarding
//       tenant is refused at 1.3.
//
// Named invariants: none here (intent/invariants.qnt, task 1.4).
// Apalache-marked subset: none.
module intent_derive {
  import types.* from "../core/types"           // Family, Option, Permission, ObjId
  import companions as comp from "../core/companions" // comp::Regime, comp::companionDraw (ADR-0012)
  import dpsw.* from "../families/dpsw"          // dpswParams.draw (kernel census row)
  import dpseci.* from "../families/dpseci"      // dpseciParams.draw (kernel census row)
  import dpseci_lifecycle as dsl from "../families/dpseci_lifecycle" // dsl::CreateCfg + create surface (names collide with dpni's under .*, so qualified — dpseci-typestate design D3/D4)
  import dpni.* from "../families/dpni"          // CreateCfg, deriveProfile, profileCfg, profile masks (dpni-typestate design D3)
  import dpdmux.* from "../families/dpdmux"      // dpdmuxParams.draw (kernel census row)
  import dpdmux_lifecycle as dmx from "../families/dpdmux_lifecycle" // dmx::Method, dmx::SteeringOwner, dmx::CreateCfg (dpdmux-typestate design D2/D5)
  import intent_types.* from "./types"           // Intent, Tenant, Port, …, KERNEL

  // ---- the plan's shape (design D6; ADR-0004) ----

  // A derived object's identity is its key: the label the MC carries is a
  // projection of it (ADR-0010 §4). Ordinals are 1-based positions.
  type ObjectKey = { tenant: str, family: Family, ordinal: int }

  // Where an object lives: Root is dprc.1 (the kernel's own container,
  // never a tenant); Child(tenant) is that tenant's child DPRC,
  // itself the key (tenant, Dprc, 1).
  type Container = Root | Child(str)

  // Per-family create-config the plan carries. Unsized families expose no
  // sizing knob here: dpio, dpbp, dpmcp, dpcon (priorities opaque,
  // DPCON-I3) and dprtc (DPRTC-I5).
  type Attributes =
    | Unsized
    | DpniAttrs({ cfg: CreateCfg })
    | DpseciAttrs({ cfg: dsl::CreateCfg })
    | DpswAttrs({ numIfs: int, maxFdbs: int, maxFdbEntries: int, perFdbFlooding: bool, perFdbBroadcast: bool, ctrlIf: bool })
    | DpdmuxAttrs({ cfg: dmx::CreateCfg })
    | DprcAttrs({ options: Set[Permission] })

  // A provenance node's address: (tenant, rule, construct). Tenant-level
  // count rules use construct "" (one node per tenant); per-construct
  // rules carry the construct name — the fabric for dpsw/fabric-edge/
  // fabric-wire, the port for port-edge, the link for link-edge — so two
  // fabrics of one forwarder no longer collide on a single node.
  type ProvenanceKey = { tenant: str, rule: str, construct: str }

  // Whether the value stands on measured evidence or on the declared,
  // visibly unmeasured rate-class table (design D3; ADR-0002).
  type Measurement = Measured | Unmeasured

  // A node of the provenance DAG (design D6; ADR-0004): `inputs` are the ProvKeys it
  // consumed, `constructs` the declared construct names it bottoms out in,
  // `anchor` the ADR/baseline section the rule cites. The request/extra
  // idiom (design D5; ADR-0003): `value = request + extra` when an extra exists else
  // `request`; for a non-count node request = value and extra = None.
  type ProvenanceNode = {
    rule: str, anchor: str, mark: Measurement,
    request: int, extra: Option[int], value: int,
    inputs: Set[ProvenanceKey], constructs: Set[str],
  }

  // A planned object: its key, its container, its create-config, and the
  // node that emitted it.
  type PlannedObject = { key: ObjectKey, container: Container, attributes: Attributes, provenance: ProvenanceKey }

  // A connect endpoint: an object's port surface, or a bare dpmac.
  type AttachPoint = ObjectAttach({ key: ObjectKey, port: int }) | MacAttach(int)

  type Edge = { a: AttachPoint, b: AttachPoint, provenance: ProvenanceKey }

  type Plan = {
    objs: Set[PlannedObject],
    edges: Set[Edge],
    order: List[ObjectKey],           // emission order (object-model.md §5 step 1)
    provenance: ProvenanceKey -> ProvenanceNode,  // the provenance DAG
  }

  // ---- knobs the gate resolves (design open questions) ----

  // Open question 2 (design.md): whether the kernel's dpio budget is the
  // online-CPU count (ADR-0012) or `max_cores`. Both readings carried as a
  // parameter until the gate picks one; false = online CPUs.
  pure val KERNEL_BUDGET_IS_DPIO_COUNT: bool = false

  // The child-DPRC option mask restool creates by default, verified on the
  // reference child (dprc.md ~line 58).
  pure val DPRC_DEFAULT_OPTIONS: Set[Permission] = Set(Spawn, Alloc, ObjCreate, IrqCfg)

  // ---- the worker table (design D3; ADR-0002) ----

  // The per-rate-class worker count, seeded from the reference board and
  // visibly unmeasured on every T it prices (the T provenance node carries
  // Measurement = Unmeasured). 10G (10000) ⇒ 2 workers: the seed, decomposed from
  // the verified configuration — two 10G ports in poll-mode ran
  // T = 5 = 1 main + 2·2 workers, the configuration ADR-0012's companion
  // numbers were verified against. 25G (25000) ⇒ 5 workers: declared,
  // linear-in-rate from the 10G row, unmeasured, signed off at gate close
  // (ADR-0013 §8). A rate class absent here has no worker count, so its
  // tenant's T is undefined (threadCount None) and intent/refuse.qnt refuses
  // it UnknownRateClass.
  pure val WORKER_TABLE: int -> int = Map(10000 -> 2, 25000 -> 5)

  // Workers a single port of the given rate class draws (design D3; ADR-0002), or None
  // for an unseeded class (e.g. a 40G port).
  pure def workersPerPort(rate: int): Option[int] =
    if (WORKER_TABLE.keys().contains(rate)) Some(WORKER_TABLE.get(rate)) else None

  // T = 1 main + Σ workers(rate) over the ports the tenant terminates (design
  // D3; ADR-0002, the explicit formula). A portless tenant is main-only ⇒ Some(1) (no
  // port ⇒ no worker); a port whose rate class has no worker row makes the
  // whole sum undefined ⇒ None, and refuse.qnt turns that into
  // UnknownRateClass. Every derived T is visibly unmeasured.
  pure def threadCount(ports: List[Port]): Option[int] =
    ports.foldl(Some(1), (acc, p) =>
      match acc {
        | None => None
        | Some(t) => match workersPerPort(p.rate) { | Some(w) => Some(t + w) | None => None }
      })

  pure def imin(a: int, b: int): int = if (a < b) a else b

  // ---- fabric member helpers (design D6; ADR-0004; DPAA2 UM §2.2.2 fig. 6) ----

  pure def fabricByName(intent: Intent, n: str): Option[Fabric] =
    intent.fabrics.foldl(None, (acc, f) => if (f.name == n) Some(f) else acc)

  pure def portByName(intent: Intent, pn: str): Option[Port] =
    intent.ports.foldl(None, (acc, p) => if (p.name == pn) Some(p) else acc)

  pure def memberIsPort(m: Member, pn: str): bool =
    match m { | MPort(p) => p == pn | _ => false }
  pure def memberIsFabric(m: Member, fn: str): bool =
    match m { | MFabric(h) => h == fn | _ => false }

  // The tenant a member resolves to: a tenant member, or a software
  // fabric member's forwarder (its bridging). Ports and hardware fabrics resolve
  // to no tenant.
  pure def memberTenant(intent: Intent, m: Member): Option[str] =
    match m {
      | MTenant(c) => Some(c)
      | MFabric(h) => match fabricByName(intent, h) {
          | Some(f) => match f.switching { | Software => Some(f.forwardedBy) | Hardware => None }
          | None => None
        }
      | MPort(_) => None
    }

  // A port is hardware-switched (yields no dpni and no port-edge; its dpmac
  // is a dpsw interface instead) iff some Hardware fabric names it. A port
  // in a Software fabric is still terminated by the normal port rule (6a).
  pure def isHwSwitchedPort(intent: Intent, portName: str): bool =
    intent.fabrics.select(f =>
      f.switching == Hardware and
      f.members.select(m => memberIsPort(m, portName)).length() > 0).length() > 0

  // A port is a demux uplink (no dpni, no port-edge; its dpmac is dpdmux.if0
  // instead) iff some shared uplink names it (design D5 (dpdmux-typestate)).
  pure def isMuxUplinkPort(intent: Intent, portName: str): bool =
    intent.sharedUplinks.select(u => u.uplink == portName).length() > 0

  // The tenant's terminated ports (owned and not switched into a hardware
  // fabric), in NAME order (ADR-0015 decision 5, task 3.3d): the port ordinal
  // is minted by name, never by `[port.<name>]` table order. Every other consumer of
  // this list (threadCount, seededRateClasses, port edges, the port-edge
  // provenance keyed by port name) is order-free, so the one visible effect is
  // that portOrigins — and thus the dpni ordinal — follows the name order.
  pure def terminatedPorts(intent: Intent, name: str): List[Port] =
    sortByRank(intent.ports.select(p => tenantRefName(p.tenant) == name and not(isHwSwitchedPort(intent, p.name))
                                        and not(isMuxUplinkPort(intent, p.name))),
               p => nameRank(p.name))

  // The distinct seeded rate classes a tenant's terminated ports span. A set
  // larger than one is a cross-class mix: the formula prices it (each port by
  // its own worker row) but it carries an unmeasured-combination warning
  // (design D3; ADR-0002; the warning is raised in intent/refuse.qnt). An unseeded class
  // is excluded here — it has no row and is refused UnknownRateClass instead.
  pure def seededRateClasses(intent: Intent, name: str): Set[int] =
    terminatedPorts(intent, name).foldl(Set(), (acc, p) =>
      if (WORKER_TABLE.keys().contains(p.rate)) acc.union(Set(p.rate)) else acc)

  // Whether X is attached to Hardware fabric f through f's own members: a
  // tenant member X, or a software-fabric member owned by X.
  pure def ownerAttachedViaMembers(intent: Intent, f: Fabric, x: str): bool =
    f.members.select(m => match m {
      | MTenant(c) => c == x
      | MFabric(h) => match fabricByName(intent, h) {
          | Some(g) => g.switching == Software and g.forwardedBy == x
          | None => false
        }
      | MPort(_) => false
    }).length() > 0

  // X attaches to Hardware fabric f iff a member of f resolves to X, or a
  // Software fabric X owns lists f as a member (a chain of switches).
  pure def attachesToHwFabric(intent: Intent, x: str, f: Fabric): bool =
    val viaMembers = ownerAttachedViaMembers(intent, f, x)
    val viaSoftwareChain =
      intent.fabrics.select(g =>
        g.switching == Software and g.forwardedBy == x and
        g.members.select(m => memberIsFabric(m, f.name)).length() > 0).length() > 0
    viaMembers or viaSoftwareChain

  // ---- dpni origins (design D6; ADR-0004; object-model.md §2; UM §2.2.2 fig. 6) ----

  // Each dpni a tenant terminates, in the concatenation order that fixes
  // its ordinal: an owned terminated port (6a), a link end (6b, a self-link
  // yields two), an attachment to a Hardware fabric (a dpsw interface, 6c),
  // the forwarder's end of a Software fabric's pseudo-wire (6b), a member's
  // end of a Software fabric it does not own (6b), or a consumer's downlink on
  // a shared uplink's dpdmux (design D5 (dpdmux-typestate)).
  type Origin =
      OPort(Port)
    | OLink({ link: Link, side: int })
    | OAttach(str)
    | OWireOwner({ fabric: str, peer: str })
    | OWireMember(str)
    | ODownlink(str)

  pure def isPort(o: Origin, pn: str): bool =
    match o { | OPort(p) => p.name == pn | _ => false }
  pure def isLinkSide(o: Origin, ln: str, sd: int): bool =
    match o { | OLink(x) => x.link.name == ln and x.side == sd | _ => false }
  pure def isAttach(o: Origin, fn: str): bool =
    match o { | OAttach(n) => n == fn | _ => false }
  pure def isWireOwnerOf(o: Origin, g: str, peer: str): bool =
    match o { | OWireOwner(x) => x.fabric == g and x.peer == peer | _ => false }
  pure def isWireMemberOf(o: Origin, g: str): bool =
    match o { | OWireMember(n) => n == g | _ => false }
  pure def isDownlinkOf(o: Origin, u: str): bool =
    match o { | ODownlink(n) => n == u | _ => false }

  pure def portOrigins(intent: Intent, name: str): List[Origin] =
    terminatedPorts(intent, name).foldl([], (acc, p) => acc.append(OPort(p)))

  // Link ends in link-NAME order (ADR-0015 decision 5, task 3.3d); a self-link
  // keeps side 0 before side 1 (structural, per link).
  pure def linkOrigins(intent: Intent, name: str): List[Origin] =
    sortByRank(intent.links, l => nameRank(l.name)).foldl([], (acc, l) =>
      val a1 = if (tenantRefName(l.interfaceA) == name) acc.append(OLink({ link: l, side: 0 })) else acc
      if (tenantRefName(l.interfaceB) == name) a1.append(OLink({ link: l, side: 1 })) else a1)

  // One OAttach per Hardware fabric the tenant attaches to, once per
  // (X, f) however many ways the attachment is implied — in fabric-NAME order
  // (ADR-0015 decision 5, task 3.3d).
  pure def attachOrigins(intent: Intent, name: str): List[Origin] =
    sortByRank(intent.fabrics, f => nameRank(f.name)).foldl([], (acc, f) =>
      if (f.switching == Hardware and attachesToHwFabric(intent, name, f))
        acc.append(OAttach(f.name))
      else acc)

  // One OWireOwner per member of a Software fabric X owns that resolves to a
  // tenant C ≠ X — X's end of the 6b pseudo-wire — in (fabric name, peer name)
  // order (ADR-0015 decision 5, task 3.3d): fabrics sorted by name, and within
  // a fabric the peers sorted by name.
  pure def wireOwnerOrigins(intent: Intent, name: str): List[Origin] =
    sortByRank(intent.fabrics, f => nameRank(f.name)).foldl([], (acc, g) =>
      if (g.switching == Software and g.forwardedBy == name)
        val peers = sortByRank(
          g.members.foldl([], (a2, m) =>
            match memberTenant(intent, m) {
              | Some(c) => if (c != name) a2.append(c) else a2
              | None => a2
            }),
          c => nameRank(c))
        peers.foldl(acc, (a3, c) => a3.append(OWireOwner({ fabric: g.name, peer: c })))
      else acc)

  // One OWireMember per Software fabric X does not own but resolves into —
  // X's end of the wire — in fabric-NAME order (ADR-0015 decision 5, task 3.3d).
  pure def wireMemberOrigins(intent: Intent, name: str): List[Origin] =
    sortByRank(intent.fabrics, f => nameRank(f.name)).foldl([], (acc, g) =>
      if (g.switching == Software and g.forwardedBy != name and
          g.members.select(m => memberTenant(intent, m) == Some(name)).length() > 0)
        acc.append(OWireMember(g.name))
      else acc)

  // One ODownlink per shared uplink the tenant consumes, in shared-uplink-NAME
  // order (ADR-0015 decision 5): the construct name, never its block position,
  // numbers the downlink dpni.
  pure def downlinkOrigins(intent: Intent, name: str): List[Origin] =
    sortByRank(intent.sharedUplinks, u => nameRank(u.name)).foldl([], (acc, u) =>
      if (u.consumers.select(c => c == name).length() > 0) acc.append(ODownlink(u.name))
      else acc)

  // The ordered dpni sources of a tenant: terminated ports, link ends,
  // hardware-fabric attachments, software-fabric wire ends (forwarder then
  // member), then shared-uplink downlinks. The class concatenation order is structural (kept); WITHIN each
  // class the origins are in name order (each sub-list is name-sorted, task
  // 3.3d), so position + 1 — the dpni ordinal — is a function of names, never of
  // document position (ADR-0015 decision 5).
  pure def originList(intent: Intent, name: str): List[Origin] =
    portOrigins(intent, name)
      .concat(linkOrigins(intent, name))
      .concat(attachOrigins(intent, name))
      .concat(wireOwnerOrigins(intent, name))
      .concat(wireMemberOrigins(intent, name))
      .concat(downlinkOrigins(intent, name))

  // 1-based ordinal of the first origin the predicate accepts (0 if none).
  pure def ordinalWhere(list: List[Origin], pred: (Origin) => bool): int =
    list.foldl({ i: 0, found: -1 }, (acc, o) =>
      { i: acc.i + 1,
        found: if (acc.found >= 0) acc.found else if (pred(o)) acc.i else -1 }).found + 1

  pure def terminatedPortNames(intent: Intent, name: str): Set[str] =
    terminatedPorts(intent, name).foldl(Set(), (acc, p) => acc.union(Set(p.name)))

  // The construct names of a tenant's dpnis: a port name, a link name, or
  // — for a hardware-fabric attachment or either wire end — the fabric name.
  pure def dpniConstructs(intent: Intent, name: str): Set[str] =
    originList(intent, name).foldl(Set(), (acc, o) =>
      match o {
        | OPort(p) => acc.union(Set(p.name))
        | OLink(x) => acc.union(Set(x.link.name))
        | OAttach(fn) => acc.union(Set(fn))
        | OWireOwner(x) => acc.union(Set(x.fabric))
        | OWireMember(fn) => acc.union(Set(fn))
        | ODownlink(un) => acc.union(Set(un))
      })

  // ---- hardware-fabric interfaces (dpsw.if numbering, 0-based) ----

  // A dpni endpoint by tenant + attaching fabric: that tenant's OAttach
  // dpni on the fabric's dpsw.
  pure def attachPoint(intent: Intent, tenant: str, fabricName: str): AttachPoint =
    ObjectAttach({ key: { tenant: tenant, family: Dpni,
                    ordinal: ordinalWhere(originList(intent, tenant), o => isAttach(o, fabricName)) }, port: 0 })

  // The ordered endpoints of a Hardware fabric's dpsw interfaces: f.members
  // in list order — a member port's dpmac (MacAttach), a member tenant's or
  // member software-fabric-forwarder's attach dpni (ObjectAttach), Hardware-in-
  // Hardware skipped (open item (d), refused at 1.3); then one interface per
  // Software fabric listing f (a chain of switches) whose forwarder is not
  // already attached through f's own members.
  pure def hwFabricAttachPoints(intent: Intent, f: Fabric): List[AttachPoint] =
    val fromMembers = f.members.foldl([], (acc, m) =>
      match m {
        | MPort(p) => match portByName(intent, p) {
            | Some(port) => acc.append(MacAttach(port.dpmac))
            | None => acc
          }
        | MTenant(c) => acc.append(attachPoint(intent, c, f.name))
        | MFabric(h) => match fabricByName(intent, h) {
            | Some(g) => if (g.switching == Software) acc.append(attachPoint(intent, g.forwardedBy, f.name)) else acc
            | None => acc
          }
      })
    // the chained software fabrics that list f, in fabric-NAME order (ADR-0015
    // decision 5, task 3.3d): this fold produces ordered dpsw interfaces, so a
    // fabric reorder must not renumber them (the member-order interfaces above
    // stay structural).
    val chained = sortByRank(
      intent.fabrics.select(g =>
        g.switching == Software and
        g.members.select(m => memberIsFabric(m, f.name)).length() > 0 and
        not(ownerAttachedViaMembers(intent, f, g.forwardedBy))),
      g => nameRank(g.name))
    chained.foldl(fromMembers, (acc, g) => acc.append(attachPoint(intent, g.forwardedBy, f.name)))

  // ---- per-tenant sizing (design D3/D4/D5; ADR-0002, ADR-0003) ----

  type EffectiveDemand = { request: int, extra: Option[int], value: int }

  // The extra count declared for (tenant, family), 0 when none (design D5; ADR-0003).
  // Extras are matched by (tenant, family) and additive, so several extras on
  // one pair sum; a valid extra carries count >= 1 (1.3 refuses count < 1).
  pure def extraOf(intent: Intent, name: str, fam: Family): int =
    intent.extras.filter(e => e.tenant == name and e.family == fam).fold(0, (acc, e) => acc + e.count)

  // The request/extra idiom (design D5; ADR-0003): a matching per-(tenant, family) Extra
  // adds its count to the request; else the request stands. Applies to the
  // four companion count families only.
  pure def effective(intent: Intent, name: str, fam: Family, request: int): EffectiveDemand =
    val ev = extraOf(intent, name, fam)
    if (ev == 0) { request: request, extra: None, value: request }
    else { request: request, extra: Some(ev), value: request + ev }

  // Only Hardware fabrics emit a dpsw; the software forwarder bridges its own
  // dpnis (open item), so "owned fabrics" for dpsw purposes are the Hardware
  // fabrics owned by X, in fabric-NAME order (ADR-0015 decision 5, task 3.3d):
  // the dpsw ordinal is minted by name, so both dpswObjs and dpswOrdinalOf
  // (which fold this list positionally) number a dpsw by its fabric's name, not
  // its `[fabric.<name>]` position.
  pure def hwOwnedFabrics(intent: Intent, name: str): List[Fabric] =
    sortByRank(intent.fabrics.select(f => f.switching == Hardware and f.forwardedBy == name),
               f => nameRank(f.name))

  // The shared uplinks X steers, in shared-uplink-NAME order (ADR-0015 decision
  // 5): one dpdmux each, numbered by name like hwOwnedFabrics numbers a dpsw.
  pure def steeredUplinks(intent: Intent, name: str): List[SharedUplink] =
    sortByRank(intent.sharedUplinks.select(u => u.steeredBy == name), u => nameRank(u.name))

  // A tenant's crypto blocks in declaration order — the list positions that
  // number its dpseci ordinals (task 2.6e). Each block sizes its own dpseci by
  // its own `flows`; the retired max-fold ceiling is gone.
  pure def cryptoBlocksOf(intent: Intent, name: str): List[Crypto] =
    intent.crypto.select(k => k.tenant == name)

  pure def cryptoCount(intent: Intent, name: str): int =
    cryptoBlocksOf(intent, name).length()

  // Where a tenant's objects live (task 2.6c). The reserved kernel is Root; a
  // Restricted tenant draws inside its pool holder's container — the holder's
  // child dprc, or Root when the holder is the reserved kernel (fsl-mc-
  // allocator.c l.106: a consumer draws companions from its PARENT container's
  // pool, so a co-resident's objects sit in the holder's dprc); every other
  // tenant (Isolated or a Public holder) keeps its own child dprc.
  pure def containerOf(c: Tenant): Container =
    if (c.name == KERNEL) Root
    else match c.isolation {
      | Restricted(pool) => if (pool == KERNEL) Root else Child(pool)
      | _ => Child(c.name)
    }

  // ADR-0012 prices only the KernelNetlink and UserspacePoll dataplanes; a
  // UserspaceEvent tenant has no companion draw, so the derivation never
  // sizes it — compile refuses it (intent/refuse.qnt UnpricedDataplane).
  pure def hasPricing(c: Tenant): bool =
    match c.dataplane { | UserspaceEvent => false | _ => true }

  // The kernel's dpio budget: online CPUs (ADR-0012) or max_cores — the
  // gate picks one (open question 2).
  pure def kernelCores(inv: Inventory, c: Tenant): int =
    if (KERNEL_BUDGET_IS_DPIO_COUNT) c.maxCores else inv.cpus

  pure def tOf(intent: Intent, c: Tenant): int =
    match threadCount(terminatedPorts(intent, c.name)) { | Some(t) => t | None => 0 }

  type Sizing = {
    name: str, isKernel: bool, isRootKernel: bool, isRestricted: bool, container: Container,
    dpnis: int, t: int, cpus: int, drawCpus: int, numQueues: int,
    effectiveDpio: EffectiveDemand, effectiveDpbp: EffectiveDemand, effectiveDpmcp: EffectiveDemand, effectiveDpcon: EffectiveDemand,
    numDpseci: int, numDpsw: int, numDpdmux: int,
  }

  // Companion draws by reference to companionDraw (ADR-0012). Poll-mode:
  // dpio 2·T, dpbp 2, dpmcp one per process (the primary; a secondary is a
  // dpmcp extra); dpni transmit queues ≥ T. KernelNetlink: dpio one per online
  // CPU, dpbp/dpmcp one per consuming object plus one per dpio, and each
  // dpsw/dpseci adds its own family census row (families/dpsw.qnt,
  // families/dpseci.qnt draw). dpcon is one per polled queue (dpcon.md,
  // DPCON-I1): poll-mode dpnis·T, kernel imin(cpus, numQueues) per dpni.
  //
  // A declared kernel-netlink tenant (a network namespace, name != KERNEL) is
  // child-resident: it draws ZERO extra dpio, because dpio services are one
  // kernel-global per-CPU list every container shares (drivers/soc/fsl/dpio/
  // dpio-service.c l.54). So its companion draw calls companionDraw(Kernel, …)
  // with drawCpus = 0 — yielding {dpio 0, dpbp dpnis, dpmcp dpnis} — while its
  // dpnis still run cpus transmit queues and price cpus dpcons each (the online
  // CPUs are still there to poll). The implicit root kernel keeps drawCpus =
  // online CPUs, its full per-CPU dpio draw unchanged.
  //
  // The kernel arm additionally folds each terminated port's kernel-probe draw
  // (pool-objects design D9): dpaa2-eth draws +1 dpbp, +1 dpmcp, and +numQueues
  // dpcon per port from the container pool at probe (the per-port provisioning
  // chain retired at pool-objects task 3.6 — the pool is the sole provider).
  // dpio is untouched (per-CPU seats, pool-objects design D4).
  pure def sizeTenant(intent: Intent, inv: Inventory, c: Tenant): Sizing =
    val nm = c.name
    val isK = c.dataplane == KernelNetlink
    val isRoot = c.name == KERNEL
    val isRestr = match c.isolation { | Restricted(_) => true | _ => false }
    val dpnis = originList(intent, nm).length()
    val np = terminatedPorts(intent, nm).length()
    val t = tOf(intent, c)
    val cpus = kernelCores(inv, c)
    val drawCpus = if (isRoot) cpus else 0
    val numQ = if (isK) cpus else t
    val nDpsw = hwOwnedFabrics(intent, nm).length()
    val nDpseci = cryptoCount(intent, nm)
    val nDpdmux = steeredUplinks(intent, nm).length()
    val base = if (isK) comp::companionDraw(comp::Kernel, drawCpus, 0, 1, dpnis)
               else comp::companionDraw(comp::PollMode, 0, t, 1, dpnis)
    val reqDpio = base.dpio
    val reqDpbp = if (isK) base.dpbp + np + nDpsw * dpswParams.draw.dpbp + nDpseci * dpseciParams.draw.dpbp
                  else base.dpbp
    // the companion dpmcp of each kernel-steered dpdmux lands here, in the
    // demux's own container — never the ls-addmux root container (DPDMUX-I6);
    // a DPDK claim draws none (design D10 (dpdmux-typestate)).
    val reqDpmcp = if (isK) base.dpmcp + np + nDpsw * dpswParams.draw.dpmcp + nDpseci * dpseciParams.draw.dpmcp
                            + nDpdmux * dpdmuxParams.draw.dpmcp
                   else base.dpmcp
    val reqDpcon = if (isK) dpnis * imin(cpus, numQ) + np * numQ else dpnis * t
    { name: nm, isKernel: isK, isRootKernel: isRoot, isRestricted: isRestr, container: containerOf(c),
      dpnis: dpnis, t: t, cpus: cpus, drawCpus: drawCpus, numQueues: numQ,
      effectiveDpio: effective(intent, nm, Dpio, reqDpio),
      effectiveDpbp: effective(intent, nm, Dpbp, reqDpbp),
      effectiveDpmcp: effective(intent, nm, Dpmcp, reqDpmcp),
      effectiveDpcon: effective(intent, nm, Dpcon, reqDpcon),
      numDpseci: nDpseci, numDpsw: nDpsw, numDpdmux: nDpdmux }

  // ---- objects ----

  // Apalache rejects a symbolic range bound ("Expected a constant integer
  // expression"), so every sizing fold runs over a constant range filtered to
  // n — the core model's machine.qnt MAX_ENDPOINT_PORTS pattern. The bound is
  // the largest count the sizing can EMIT, which is the largest derived request
  // plus the largest declared extra: the fold runs over `.value`, and the
  // request/extra idiom (design D5; ADR-0003) makes value = request + extra.
  // The kernel dpcon draw 16·(dpnis + np) is the largest request. Over the
  // simulation alphabet (intent/alphabet.qnt: ports <= 3, one link, one fabric,
  // tenants <= 3) the kernel's dpni origins top out at dpnis = 5 — three
  // terminated ports, one link end, and one hardware-fabric self-attach (a
  // kernel-forwarded Hardware fabric listing MTenant("kernel"), the figure-5
  // shape) — with np = 3, so 16·(5 + 3) = 128; poll-mode dpnis·T stays below it
  // (T <= 16 = cpus, design D3; ADR-0002 worker table). The alphabet draws at
  // most two extras (intent/alphabet.qnt EXTRA_COUNTS/addExtra), counts in
  // {1,2,4}, both on one (tenant, family) summing to 6, so value tops out at
  // 128 + 6 = 134. A count past this bound truncates the fold, which
  // companionsOnlyDerived and keysAreIdentities trip loudly — never a silent
  // pass; bead dpaa2-controlplane-gbj caught 96 cutting a folded dpcon value
  // (the earlier bound omitted the fabric-attach/link origins and the extra).
  // An accepted shared uplink stays under it: its downlink dpni adds one origin
  // but its uplink port leaves the terminated set, so 16·(5 + 2) = 112.
  pure val MAX_DERIVED_COUNT: int = 134
  pure def countRange(n: int): List[int] =
    range(1, MAX_DERIVED_COUNT + 1).select(i => i <= n)
  pure def countSet(n: int): Set[int] =
    1.to(MAX_DERIVED_COUNT).filter(i => i <= n)

  // A set comprehension, not a list fold: Apalache encodes filter/map over
  // a constant set symbolically, while an unrolled foldl over the
  // MAX_DERIVED_COUNT-element list multiplies the term at every inline site
  // (the front-end, not Z3, exhausts the heap).
  pure def sizedObjs(name: str, fam: Family, container: Container, n: int, attributes: Attributes, rule: str): Set[PlannedObject] =
    countSet(n).map(i =>
      { key: { tenant: name, family: fam, ordinal: i },
        container: container, attributes: attributes,
        provenance: { tenant: name, rule: rule, construct: "" } })

  // A child DPRC in Root (dprc.md ~line 281) for every tenant that owns one:
  // an Isolated tenant (userspace-poll or a declared kernel-netlink namespace,
  // which is kernel-bound but still its own container) or a Public holder. The
  // reserved root kernel lives in Root itself, and a Restricted tenant draws
  // inside its holder's dprc, so neither derives one of its own.
  pure def dprcObjs(s: Sizing): Set[PlannedObject] =
    if (s.isRootKernel or s.isRestricted) Set()
    else Set({ key: { tenant: s.name, family: Dprc, ordinal: 1 },
               container: Root, attributes: DprcAttrs({ options: DPRC_DEFAULT_OPTIONS }),
               provenance: { tenant: s.name, rule: "dprc", construct: "" } })

  // The 16-bit max_fdb_entries ceiling (dpsw.md --max-fdb-entries 0..65535): the
  // derived mac_table_size × num_ifs product must fit it or the switch is
  // unbuildable (intent/refuse.qnt macTableRefusals).
  pure val MAX_FDB_ENTRIES: int = 65535

  // The max_fdbs field envelope (dpsw.md --max-fdbs: a u8-shaped field, 0..=255):
  // one FDB per interface (maxFdbs == numIfs), so a member count past 255 drives
  // max_fdbs out of its field and the switch is unbuildable — refused at compile
  // (intent/refuse.qnt memberCountRefusals; dpsw-hardening design D2).
  pure val MAX_FDBS: int = 255

  // The max_fdb_entries a Hardware fabric derives: the declared mac_table_size
  // times num_ifs — the kernel splits the total evenly into one FDB per port, so
  // the per-domain size is multiplied back up (dpsw.md) — or the family default
  // 1024 when undeclared (DPAA2UM T101 p.505). The 0 let-MC-decide sentinel is
  // never emitted (DPAA2UM self-contradicts: 64 p.487 vs 1024 T101).
  pure def maxFdbEntriesOf(declared: Option[int], numIfs: int): int =
    match declared { | Some(b) => b * numIfs | None => 1024 }

  // "mac-table" when mac_table_size is declared, "mac-table-default" when not —
  // the sizing provenance rule name (also the node's ProvenanceKey rule).
  pure def macTableRule(f: Fabric): str =
    match f.macTableSize { | Some(_) => "mac-table" | None => "mac-table-default" }

  // One dpsw per owned Hardware fabric, ordinal by fabric NAME among the
  // forwarder's Hardware fabrics (hwOwnedFabrics is name-sorted, task 3.3d); the
  // kernel-bindable predicate (dpsw.md; bind V-DPSW-1, flooding/broadcast refusal V-DPSW-4 rev 1, ctrl_if/max_fdbs kernel-source-read):
  // num_ifs = the fabric's interface count, max_fdbs =
  // num_ifs, max_fdb_entries = mac_table_size × num_ifs (default 1024), PER_FDB
  // flooding and broadcast, control interface enabled. The dpsw node is keyed by
  // the fabric name (construct), so two fabrics of one forwarder do not collide.
  pure def dpswObjs(intent: Intent, s: Sizing): Set[PlannedObject] =
    hwOwnedFabrics(intent, s.name).foldl({ i: 0, set: Set() }, (acc, f) =>
      val ni = hwFabricAttachPoints(intent, f).length()
      { i: acc.i + 1,
        set: acc.set.union(Set({
          key: { tenant: s.name, family: Dpsw, ordinal: acc.i + 1 },
          container: s.container,
          attributes: DpswAttrs({ numIfs: ni, maxFdbs: ni,
                             maxFdbEntries: maxFdbEntriesOf(f.macTableSize, ni),
                             perFdbFlooding: true, perFdbBroadcast: true, ctrlIf: true }),
          provenance: { tenant: s.name, rule: "dpsw", construct: f.name } })) }).set

  // One dpseci per crypto block the tenant declares, ordinal by the block's
  // list position (task 2.6e); num_queues is that block's own `flows`, so two
  // blocks of distinct flows yield two differently-sized dpsecis — the retired
  // max-fold no longer collapses them. The DPSECI_OPT_HAS_CG safety bit
  // (dpseci.md). Provenance is the tenant's single dpseci node (construct ""):
  // Quint keys a ProvenanceKey by (tenant, rule, construct) and has no int→string, so
  // a nameless block cannot yield a distinct construct string; the block a
  // dpseci came from is named by its ordinal — declaration order — exactly as
  // fabric interfaces are numbered.
  pure def dpseciObjs(name: str, container: Container, blocks: List[Crypto]): Set[PlannedObject] =
    blocks.foldl({ i: 0, set: Set() }, (acc, k) =>
      { i: acc.i + 1,
        set: acc.set.union(Set({
          key: { tenant: name, family: Dpseci, ordinal: acc.i + 1 },
          container: container,
          attributes: DpseciAttrs({ cfg: dpseciCfg(k.flows) }),
          provenance: { tenant: name, rule: "dpseci", construct: "" } })) }).set

  // A crypto block's dpseci create block, derived purely from its own flows
  // (dpseci-typestate design D3/D4): priorities are the uniform deployed constant
  // [2; numQueues] with no intent knob (kernel-vs-2 semantics are baseline unknown #4),
  // and options carry HAS_CG only (ADR-0013: HAS_OPR/OPR_SHARED would bake in bits whose
  // cost is baseline unknown #6). Flows are refused outside 1..16 before derivation
  // (intent/refuse.qnt CryptoFlowsOverDevice), so the block is in-envelope by construction.
  pure def dpseciCfg(flows: int): dsl::CreateCfg = {
    options: { flags: Set(dsl::HasCg), escapes: Set() },
    numQueues: flows,
    priorities: dsl::uniformPriorities(flows, 2),
  }

  // A priced tenant's dpni create block, derived purely from its consumer
  // (dpni-typestate design D3): the profile follows the Dataplane (the construct
  // rides deriveProfile for totality only — at intent level all of a tenant's
  // dpnis share the tenant's dataplane, so one cfg per tenant). Start from the
  // profile's block, overlay the sizing's num_queues (T poll / cpus kernel), and
  // set num_cgs = num_queues + 8 under CUSTOM_CG (the deployed heuristic,
  // baseline dpni.md "Intent mapping"); every other field stays the profile's.
  // UserspaceEvent never reaches here (compile refuses it, intent/refuse.qnt),
  // so the Unpriced arm is total-but-undefined — it falls back to the kernel
  // block, the same "undefined on refused intents" idiom as negative counts.
  pure def dpniCfg(dp: Dataplane, numQueues: int): CreateCfg =
    match deriveProfile(dp, PhysicalPort) {
      | Derived(p) =>
          val withQ = profileCfg(p).with("numQueues", numQueues)
          if (profileMask(p).flags.contains(CustomCg)) withQ.with("numCgs", numQueues + 8)
          else withQ
      | Unpriced => profileCfg(ProfileKernel)
    }

  // Who steers a shared uplink's demux, read off the steering tenant's dataplane
  // (design D5 (dpdmux-typestate)): the kernel's evb driver or the DPDK flow API.
  // Restool is never an owner, so DPDMUX-I2 holds by construction. UserspaceEvent
  // is refused before derivation (intent/refuse.qnt UnpricedDataplane), so its
  // DpdkFlow arm is total-but-undefined, the dpniCfg Unpriced idiom.
  pure def steeringOwnerOf(dp: Dataplane): dmx::SteeringOwner =
    match dp { | KernelNetlink => dmx::KernelEvb | _ => dmx::DpdkFlow }

  // The method an owner derives, from its DPDMUX-I1 matrix row: kernel evb takes
  // MAC, the method ls-addmux hardcodes (baseline dpdmux.md "Option inventory");
  // DPDK flow takes CUSTOM, its row's only method. Restool operates nothing and
  // is never derived (steeringOwnerOf), so its arm is total-but-undefined.
  pure def muxMethodOf(owner: dmx::SteeringOwner): dmx::Method =
    if (owner == dmx::KernelEvb) dmx::MethodMac else if (owner == dmx::DpdkFlow) dmx::MethodCustom else dmx::MethodNone

  // A shared uplink's dpdmux create block (design D5 (dpdmux-typestate)): the
  // family's own block with the owner's method and num_ifs = consumer count.
  // default_if 0, the MC-default max_* sizes, and custom_key_size never sent
  // (DPDMUX-I6) all ride the family block unchanged, never restated here.
  pure def dpdmuxCfg(dp: Dataplane, numIfs: int): dmx::CreateCfg =
    dmx::KERNEL_CFG.with("method", muxMethodOf(steeringOwnerOf(dp))).with("numIfs", numIfs)

  // One dpdmux per shared uplink the tenant steers, ordinal by shared-uplink
  // name (steeredUplinks), in the steering tenant's own container.
  // That placement is design D5 (dpdmux-typestate); the node is keyed by the construct name.
  pure def dpdmuxObjs(intent: Intent, s: Sizing, dp: Dataplane): Set[PlannedObject] =
    steeredUplinks(intent, s.name).foldl({ i: 0, set: Set() }, (acc, u) =>
      { i: acc.i + 1,
        set: acc.set.union(Set({
          key: { tenant: s.name, family: Dpdmux, ordinal: acc.i + 1 },
          container: s.container,
          attributes: DpdmuxAttrs({ cfg: dpdmuxCfg(dp, u.consumers.length()) }),
          provenance: { tenant: s.name, rule: "dpdmux", construct: u.name } })) }).set

  pure def tenantObjs(intent: Intent, inv: Inventory, c: Tenant): Set[PlannedObject] =
    val s = sizeTenant(intent, inv, c)
    dprcObjs(s)
      .union(sizedObjs(s.name, Dpio, s.container, s.effectiveDpio.value, Unsized, "dpio"))
      .union(sizedObjs(s.name, Dpmcp, s.container, s.effectiveDpmcp.value, Unsized, "dpmcp"))
      .union(sizedObjs(s.name, Dpbp, s.container, s.effectiveDpbp.value, Unsized, "dpbp"))
      .union(sizedObjs(s.name, Dpcon, s.container, s.effectiveDpcon.value, Unsized, "dpcon"))
      .union(sizedObjs(s.name, Dpni, s.container, s.dpnis, DpniAttrs({ cfg: dpniCfg(c.dataplane, s.numQueues) }), "dpnis"))
      // one dpseci per crypto block owned by c, each sized by its own flows.
      .union(dpseciObjs(s.name, s.container, cryptoBlocksOf(intent, s.name)))
      .union(dpswObjs(intent, s))
      .union(dpdmuxObjs(intent, s, c.dataplane))

  // dprtc.0 is pinned in Root (key ordinal 1), exactly one, kernel-owned (dprtc.md,
  // DPRTC-I1 singleton / DPRTC-I2 kernel-owned). dpdbg is never derived.
  pure val dprtcKey: ObjectKey = { tenant: KERNEL, family: Dprtc, ordinal: 1 }
  pure val dprtcObj: PlannedObject =
    { key: dprtcKey, container: Root, attributes: Unsized, provenance: { tenant: KERNEL, rule: "dprtc", construct: "" } }

  // The reserved kernel is nameable as a link interface end without being
  // declared (task 2.6c): a kernel-namespace pseudo-wire names "kernel" at an
  // end, and its link-end dpni lands in Root under the kernel draw rules. When
  // a link names the kernel but the intent never declared it, the derivation
  // materialises the reserved kernel so its dpni exists; a declared kernel is
  // left untouched.
  //
  // Bead 093.8 (vocabulary-v2 4b.2): the pure core materialises the kernel on the
  // LINK trigger only. A port-only kernel reference (a Kernel-case port with no
  // kernel link and no declared kernel) is now accepted, not refused (D2 (ADR-0002) killed the
  // TenantAbsent{"kernel"} wrinkle), but its kernel is materialised by the tools
  // shell's `complete_kernel` (crates/dpaa2-tools/src/main.rs), NOT here — the shell
  // owns the port-only completion so the pure derivation stays link-triggered and
  // input-faithful. The Rust twin `effective_tenants` (crates/dpaa2-api/src/derive.rs)
  // carries the same split.
  pure def kernelDeclared(intent: Intent): bool =
    intent.tenants.select(c => c.name == KERNEL).length() > 0
  pure def linkNamesKernel(intent: Intent): bool =
    intent.links.select(l => l.interfaceA == Kernel or l.interfaceB == Kernel).length() > 0
  pure def effectiveTenants(intent: Intent, inv: Inventory): List[Tenant] =
    if (linkNamesKernel(intent) and not(kernelDeclared(intent)))
      intent.tenants.append(kernelTenant(inv.cpus))
    else intent.tenants

  pure def allObjs(intent: Intent, inv: Inventory): Set[PlannedObject] =
    effectiveTenants(intent, inv).foldl(Set(dprtcObj), (acc, c) =>
      if (hasPricing(c)) acc.union(tenantObjs(intent, inv, c)) else acc)

  // ---- emission order (object-model.md §5 step 1) ----
  // A kernel dpio draws a dpmcp, so dpio precedes dpmcp (ADR-0012).

  pure def companionKeys(name: str, fam: Family, n: int): List[ObjectKey] =
    countRange(n).foldl([], (acc, i) => acc.append({ tenant: name, family: fam, ordinal: i }))

  pure def tenantOrder(intent: Intent, s: Sizing): List[ObjectKey] =
    (if (s.isRootKernel or s.isRestricted) [] else [{ tenant: s.name, family: Dprc, ordinal: 1 }])
      .concat(companionKeys(s.name, Dpio, s.effectiveDpio.value))
      .concat(companionKeys(s.name, Dpmcp, s.effectiveDpmcp.value))
      .concat(companionKeys(s.name, Dpbp, s.effectiveDpbp.value))
      .concat(companionKeys(s.name, Dpcon, s.effectiveDpcon.value))
      .concat(companionKeys(s.name, Dpni, s.dpnis))
      .concat(companionKeys(s.name, Dpseci, s.numDpseci))
      .concat(companionKeys(s.name, Dpsw, s.numDpsw))
      .concat(companionKeys(s.name, Dpdmux, s.numDpdmux))

  // Tenants emit in tenant-NAME order (ADR-0015 decision 5, task 3.3d): the
  // effective-tenant list is sorted by name before the fold, so the emission
  // order — like every dpni ordinal — is a function of names, never of the
  // `[tenant.<name>]` document position. objs/provenance are order-free (a Set /
  // a Map), so this is the one seam a tenant reorder could have leaked through.
  pure def fullOrder(intent: Intent, inv: Inventory): List[ObjectKey] =
    [dprtcKey].concat(
      sortByRank(effectiveTenants(intent, inv), c => nameRank(c.name)).foldl([], (acc, c) =>
        if (hasPricing(c)) acc.concat(tenantOrder(intent, sizeTenant(intent, inv, c))) else acc))

  // ---- provenance nodes ----

  pure def dpioNode(s: Sizing): ProvenanceNode =
    { rule: "dpio", anchor: "ADR-0012 (companions.qnt companionDraw)", mark: Measured,
      request: s.effectiveDpio.request, extra: s.effectiveDpio.extra, value: s.effectiveDpio.value,
      inputs: Set({ tenant: s.name, rule: if (s.isKernel) "cpus" else "T", construct: "" }), constructs: Set() }

  pure def dpbpNode(s: Sizing): ProvenanceNode =
    { rule: "dpbp",
      anchor: if (s.isKernel) "ADR-0012 (companions.qnt companionDraw); families/dpsw.qnt + dpseci.qnt draw; pool-objects design D9 per-port probe draw"
              else "ADR-0012 (companions.qnt companionDraw)",
      mark: Measured, request: s.effectiveDpbp.request, extra: s.effectiveDpbp.extra, value: s.effectiveDpbp.value,
      inputs: if (s.isKernel) Set({ tenant: s.name, rule: "dpnis", construct: "" }, { tenant: s.name, rule: "ports", construct: "" }) else Set(), constructs: Set() }

  // A kernel tenant's dpmcp node also inputs each steered dpdmux's companion
  // node (muxNames: the shared uplinks it steers).
  pure def dpmcpNode(s: Sizing, muxNames: Set[str]): ProvenanceNode =
    { rule: "dpmcp",
      anchor: if (s.isKernel) "ADR-0012 (companions.qnt companionDraw); families/dpsw.qnt + dpseci.qnt draw; pool-objects design D9 per-port probe draw"
              else "companions.qnt: one MC portal per process",
      mark: Measured, request: s.effectiveDpmcp.request, extra: s.effectiveDpmcp.extra, value: s.effectiveDpmcp.value,
      inputs: if (s.isKernel) Set({ tenant: s.name, rule: "cpus", construct: "" }, { tenant: s.name, rule: "dpnis", construct: "" }, { tenant: s.name, rule: "ports", construct: "" })
                                .union(muxNames.map(n => { tenant: s.name, rule: "dpdmux-dpmcp", construct: n }))
              else Set(),
      constructs: Set() }

  pure def dpniQueuesNode(s: Sizing): ProvenanceNode =
    { rule: "dpni-queues",
      anchor: if (s.isKernel) "dpni.md line 64/226-236: ls-addni injects nproc; DPCON-I1"
              else "ADR-0012: transmit queues >= T",
      mark: Measured, request: s.numQueues, extra: None, value: s.numQueues,
      inputs: Set({ tenant: s.name, rule: if (s.isKernel) "cpus" else "T", construct: "" }), constructs: Set() }

  pure def dpconNode(s: Sizing): ProvenanceNode =
    { rule: "dpcon",
      anchor: if (s.isKernel) "dpcon.md DPCON-I1: one dpcon per polled queue; pool-objects design D9 per-port probe draw"
              else "dpcon.md DPCON-I1: one dpcon per polled queue",
      mark: Measured,
      request: s.effectiveDpcon.request, extra: s.effectiveDpcon.extra, value: s.effectiveDpcon.value,
      inputs: if (s.isKernel) Set({ tenant: s.name, rule: "dpnis", construct: "" }, { tenant: s.name, rule: "dpni-queues", construct: "" }, { tenant: s.name, rule: "ports", construct: "" })
              else Set({ tenant: s.name, rule: "dpnis", construct: "" }, { tenant: s.name, rule: "dpni-queues", construct: "" }),
      constructs: Set() }

  // One dpsw node per Hardware fabric, keyed by the fabric name (construct).
  pure def dpswNode(intent: Intent, f: Fabric): ProvenanceNode =
    val ni = hwFabricAttachPoints(intent, f).length()
    { rule: "dpsw", anchor: "driver-required: ctrl_if=on flooding=PER_FDB broadcast=PER_FDB max_fdbs=num_ifs (dpsw.md; bind verified V-DPSW-1, flooding/broadcast refusal verified V-DPSW-4 rev 1, ctrl_if/max_fdbs refusals kernel-source-read)", mark: Measured,
      request: ni, extra: None, value: ni, inputs: Set(), constructs: Set(f.name) }

  // One MAC-table sizing node per Hardware fabric, keyed like the dpsw node
  // (same tenant, construct = fabric name) and inputting the dpsw node. The
  // value is max_fdb_entries = mac_table_size × num_ifs when declared, 1024 when
  // not; the rule name and anchor distinguish the two.
  pure def macTableNode(intent: Intent, tenant: str, f: Fabric): ProvenanceNode =
    val ni = hwFabricAttachPoints(intent, f).length()
    val v = maxFdbEntriesOf(f.macTableSize, ni)
    val dpswKey = Set({ tenant: tenant, rule: "dpsw", construct: f.name })
    match f.macTableSize {
      | Some(_) =>
          { rule: "mac-table", anchor: "mac_table_size × num_ifs; kernel per-port FDB split (dpsw.md)", mark: Measured,
            request: v, extra: None, value: v, inputs: dpswKey, constructs: Set(f.name) }
      | None =>
          { rule: "mac-table-default", anchor: "default=1024 (DPAA2UM T101 p.867, p.505); 0-sentinel ambiguous (p.487: 64)", mark: Measured,
            request: v, extra: None, value: v, inputs: dpswKey, constructs: Set(f.name) }
    }

  // ---- shared-uplink provenance: one node per derived dpdmux value ----
  // Every node is keyed (steering tenant, rule, shared-uplink name), so a dry
  // run names the rule behind each dpdmux_cfg value (design D5 (dpdmux-typestate)).

  pure def muxKey(tenant: str, rule: str, u: SharedUplink): ProvenanceKey =
    { tenant: tenant, rule: rule, construct: u.name }

  pure def muxNode(rule: str, anchor: str, v: int, inputs: Set[ProvenanceKey], u: SharedUplink): ProvenanceNode =
    { rule: rule, anchor: anchor, mark: Measured, request: v, extra: None, value: v,
      inputs: inputs, constructs: Set(u.name) }

  // The value rules a dpdmux node inputs: one per dpdmux_cfg value.
  pure val MUX_VALUE_RULES: Set[str] = Set(
    "dpdmux-num-ifs", "dpdmux-method", "dpdmux-default-if", "dpdmux-manip", "dpdmux-bridge",
    "dpdmux-custom-key-size", "dpdmux-max-dmat-entries", "dpdmux-max-mc-groups")

  // The steering tenant's nodes for one shared uplink: the object node, a node
  // per cfg value, the uplink/downlink edge nodes, and the kernel companion node.
  // Valueless pinned facts (method, manip, bridge, custom_key_size) carry 0/1:
  // the rule name and anchor are the provenance, the value lives in the cfg.
  pure def addSharedUplinkProv(m: ProvenanceKey -> ProvenanceNode, tenant: str, dp: Dataplane, u: SharedUplink): ProvenanceKey -> ProvenanceNode =
    val cfg = dpdmuxCfg(dp, u.consumers.length())
    val m1 = m
      .put(muxKey(tenant, "dpdmux", u),
           muxNode("dpdmux", "design D5 (dpdmux-typestate): one dpdmux per shared uplink, every cfg value derived", 1,
                   MUX_VALUE_RULES.map(r => muxKey(tenant, r, u)), u))
      .put(muxKey(tenant, "dpdmux-num-ifs", u),
           muxNode("dpdmux-num-ifs", "design D5 (dpdmux-typestate): num_ifs = consumer count", cfg.numIfs, Set(), u))
      .put(muxKey(tenant, "dpdmux-method", u),
           muxNode("dpdmux-method",
                   if (steeringOwnerOf(dp) == dmx::KernelEvb)
                     "DPDMUX-I1 kernel-evb row: MAC, the method ls-addmux hardcodes (baseline dpdmux.md Option inventory)"
                   else
                     "DPDMUX-I1 DPDK-flow row: CUSTOM, the row's only method (baseline dpdmux.md Intent mapping)",
                   0, Set(), u))
      .put(muxKey(tenant, "dpdmux-default-if", u),
           muxNode("dpdmux-default-if", "baseline dpdmux.md Option inventory: default_if 0, the uplink", cfg.defaultIf, Set(), u))
      .put(muxKey(tenant, "dpdmux-manip", u),
           muxNode("dpdmux-manip", "baseline dpdmux.md Option inventory: manip NONE, the only parseable value", 0, Set(), u))
      .put(muxKey(tenant, "dpdmux-bridge", u),
           muxNode("dpdmux-bridge", "design D5 (dpdmux-typestate): BRIDGE_EN (VEB) pinned; VEPA waits for a consumer that drives it", 1, Set(), u))
      .put(muxKey(tenant, "dpdmux-custom-key-size", u),
           muxNode("dpdmux-custom-key-size", "DPDMUX-I6: custom_key_size never sent; presence trips the create V5 gate", 0, Set(), u))
      .put(muxKey(tenant, "dpdmux-max-dmat-entries", u),
           muxNode("dpdmux-max-dmat-entries", "baseline dpdmux.md Option inventory: MC default max_dmat_entries", cfg.maxDmatEntries, Set(), u))
      .put(muxKey(tenant, "dpdmux-max-mc-groups", u),
           muxNode("dpdmux-max-mc-groups", "baseline dpdmux.md Option inventory: MC default max_mc_groups", cfg.maxMcGroups, Set(), u))
      .put(muxKey(tenant, "dpdmux-uplink", u),
           muxNode("dpdmux-uplink", "DPDMUX-I8: the uplink dpmac sits at interface 0", 0,
                   Set(muxKey(tenant, "dpdmux", u)), u))
      .put(muxKey(tenant, "dpdmux-downlink", u),
           muxNode("dpdmux-downlink", "design D5 (dpdmux-typestate): consumer dpnis at interfaces 1..num_ifs, in consumer order",
                   cfg.numIfs,
                   u.consumers.foldl(Set(muxKey(tenant, "dpdmux", u)), (acc, c) => acc.union(Set({ tenant: c, rule: "dpnis", construct: "" }))), u))
    if (dp == KernelNetlink)
      m1.put(muxKey(tenant, "dpdmux-dpmcp", u),
             muxNode("dpdmux-dpmcp", "DPDMUX-I6: the companion dpmcp sits in the demux's own container, never the ls-addmux root (families/dpdmux.qnt draw)",
                     dpdmuxParams.draw.dpmcp, Set(muxKey(tenant, "dpdmux", u)), u))
    else m1

  pure val dprtcNode: ProvenanceNode =
    { rule: "dprtc", anchor: "DPRTC-I1 singleton, DPRTC-I2 kernel-owned", mark: Measured,
      request: 1, extra: None, value: 1, inputs: Set(), constructs: Set() }

  pure def linkEdgeNode(l: Link): ProvenanceNode =
    { rule: "link-edge", anchor: "object-model.md §2, DPNI-I9 pseudo-wire", mark: Measured,
      request: 0, extra: None, value: 0,
      inputs: Set({ tenant: tenantRefName(l.interfaceA), rule: "dpnis", construct: "" }, { tenant: tenantRefName(l.interfaceB), rule: "dpnis", construct: "" }),
      constructs: Set(l.name) }

  pure def fabricEdgeNode(f: Fabric): ProvenanceNode =
    { rule: "fabric-edge", anchor: "DPAA2 User Manual §2.2.2 fig. 6c; dpsw.md", mark: Measured,
      request: 0, extra: None, value: 0, inputs: Set({ tenant: f.forwardedBy, rule: "dpsw", construct: f.name }),
      constructs: Set(f.name) }

  // The forwarder's end of every 6b pseudo-wire a Software fabric carries; inputs
  // are the forwarder's and each wired peer's dpnis.
  pure def fabricWireNode(intent: Intent, g: Fabric): ProvenanceNode =
    { rule: "fabric-wire", anchor: "DPAA2 User Manual §2.2.2 fig. 6b; object-model.md §2 DPNI-I9", mark: Measured,
      request: 0, extra: None, value: 0,
      inputs: g.members.foldl(Set({ tenant: g.forwardedBy, rule: "dpnis", construct: "" }), (acc, m) =>
        match memberTenant(intent, m) {
          | Some(c) => if (c != g.forwardedBy) acc.union(Set({ tenant: c, rule: "dpnis", construct: "" })) else acc
          | None => acc
        }),
      constructs: Set(g.name) }

  pure def addTenantProv(intent: Intent, inv: Inventory, m: ProvenanceKey -> ProvenanceNode, c: Tenant): ProvenanceKey -> ProvenanceNode =
    val s = sizeTenant(intent, inv, c)
    val nm = s.name
    val pn = terminatedPortNames(intent, nm)
    val np = terminatedPorts(intent, nm).length()
    // the tenant's derived dpni options (dpni-typestate design D3): flags + raw escapes chosen
    val optCfg = dpniCfg(c.dataplane, s.numQueues)
    val nOpts = optCfg.options.flags.size() + optCfg.options.escapes.size()
    val m1 = m
      .put({ tenant: nm, rule: "ports", construct: "" },
           { rule: "ports", anchor: "design D1: declared port constructs", mark: Measured,
             request: np, extra: None, value: np, inputs: Set(), constructs: pn })
      .put({ tenant: nm, rule: "dpnis", construct: "" },
           { rule: "dpnis", anchor: "object-model.md §2: one dpni per terminated port, link end, fabric membership",
             mark: Measured, request: s.dpnis, extra: None, value: s.dpnis, inputs: Set(),
             constructs: dpniConstructs(intent, nm) })
      .put({ tenant: nm, rule: "dpio", construct: "" }, dpioNode(s))
      .put({ tenant: nm, rule: "dpbp", construct: "" }, dpbpNode(s))
      .put({ tenant: nm, rule: "dpmcp", construct: "" },
           dpmcpNode(s, steeredUplinks(intent, nm).foldl(Set(), (acc, u) => acc.union(Set(u.name)))))
      .put({ tenant: nm, rule: "dpni-queues", construct: "" }, dpniQueuesNode(s))
      .put({ tenant: nm, rule: "dpni-options", construct: "" },
           { rule: "dpni-options",
             anchor: if (s.isKernel)
                       "dpni-typestate design D3: kernel profile (kernel-netlink) — HAS_KEY_MASKING only, baseline dpni.md Intent mapping"
                     else
                       "dpni-typestate design D3: PMD profile (userspace-poll) — consumer-typed, baseline dpni.md Intent mapping",
             mark: Measured, request: nOpts, extra: None, value: nOpts,
             inputs: Set({ tenant: nm, rule: "dpni-queues", construct: "" }), constructs: Set() })
      .put({ tenant: nm, rule: "dpcon", construct: "" }, dpconNode(s))
    val m2 = if (s.isKernel)
               m1.put({ tenant: nm, rule: "cpus", construct: "" },
                      { rule: "cpus", anchor: "ADR-0012: one dpio per online CPU", mark: Measured,
                        request: s.cpus, extra: None, value: s.cpus, inputs: Set(), constructs: Set() })
             else
               m1.put({ tenant: nm, rule: "T", construct: "" },
                      { rule: "T",
                        anchor: "design D3: T = 1 + Σ workers over terminated ports; workers-per-port table (10G⇒2, 25G⇒5), unmeasured",
                        mark: Unmeasured,
                        request: s.t, extra: None, value: s.t,
                        inputs: Set({ tenant: nm, rule: "ports", construct: "" }), constructs: pn })
    val m3 = if (s.isRootKernel or s.isRestricted) m2
             else m2.put({ tenant: nm, rule: "dprc", construct: "" },
                         { rule: "dprc", anchor: "dprc.md: restool-default child options", mark: Measured,
                           request: 1, extra: None, value: 1, inputs: Set(), constructs: Set(nm) })
    // The tenant's single dpseci node (task 2.6e): value is the accelerator
    // count (one dpseci per crypto block), each dpseci's own num_queues = its
    // block's flows lives in the object's DpseciAttrs, traced to the block by
    // ordinal. constructs names the crypto-owning tenant (a nameless block has
    // no string identity to key by).
    val m4 = if (s.numDpseci > 0)
               m3.put({ tenant: nm, rule: "dpseci", construct: "" },
                      { rule: "dpseci", anchor: "dpseci-typestate design D3/D4 (dpseci.md): num_queues = each block's flows; priorities all-2, the verified deployed profile (no intent knob — kernel-vs-2 semantics are baseline unknown #4); options DPSECI_OPT_HAS_CG only per ADR-0013 (HAS_OPR/OPR_SHARED bake in bits whose cost is baseline unknown #6)",
                        mark: Measured, request: s.numDpseci, extra: None, value: s.numDpseci,
                        inputs: Set(), constructs: Set(nm) })
             else m3
    // one dpsw node plus its MAC-table sizing node per owned Hardware fabric
    // (both keyed by the fabric name)
    val m5 = hwOwnedFabrics(intent, nm).foldl(m4, (mm, f) =>
      mm.put({ tenant: nm, rule: "dpsw", construct: f.name }, dpswNode(intent, f))
        .put({ tenant: nm, rule: macTableRule(f), construct: f.name }, macTableNode(intent, nm, f)))
    // the shared-uplink nodes per steered dpdmux (keyed by the construct name)
    val m6 = steeredUplinks(intent, nm).foldl(m5, (mm, u) => addSharedUplinkProv(mm, nm, c.dataplane, u))
    // one port-edge node per owned terminated port (keyed by the port name)
    terminatedPorts(intent, nm).foldl(m6, (mm, p) =>
      mm.put({ tenant: nm, rule: "port-edge", construct: p.name },
             { rule: "port-edge", anchor: "object-model.md §2: dpni<->dpmac edge", mark: Measured,
               request: 0, extra: None, value: 0,
               inputs: Set({ tenant: nm, rule: "dpnis", construct: "" }), constructs: Set(p.name) }))

  pure def fullProv(intent: Intent, inv: Inventory): ProvenanceKey -> ProvenanceNode =
    val base = Map({ tenant: KERNEL, rule: "dprtc", construct: "" } -> dprtcNode)
    val withC = effectiveTenants(intent, inv).foldl(base, (m, c) => if (hasPricing(c)) addTenantProv(intent, inv, m, c) else m)
    val withL = intent.links.foldl(withC, (m, l) => m.put({ tenant: tenantRefName(l.interfaceA), rule: "link-edge", construct: l.name }, linkEdgeNode(l)))
    intent.fabrics.foldl(withL, (m, f) =>
      if (f.switching == Hardware)
        m.put({ tenant: f.forwardedBy, rule: "fabric-edge", construct: f.name }, fabricEdgeNode(f))
      else
        m.put({ tenant: f.forwardedBy, rule: "fabric-wire", construct: f.name }, fabricWireNode(intent, f)))

  // ---- edges ----

  // Port (6a): the tenant's dpni for the port ↔ its dpmac (object-model.md §2).
  pure def portEdges(intent: Intent): Set[Edge] =
    intent.tenants.foldl(Set(), (acc, c) =>
      acc.union(terminatedPorts(intent, c.name).foldl(Set(), (a2, p) =>
        a2.union(Set({
          a: ObjectAttach({ key: { tenant: c.name, family: Dpni,
                             ordinal: ordinalWhere(originList(intent, c.name), o => isPort(o, p.name)) }, port: 0 }),
          b: MacAttach(p.dpmac),
          provenance: { tenant: c.name, rule: "port-edge", construct: p.name } })))))

  // Link (6b): the two link-end dpnis.
  pure def linkEdges(intent: Intent): Set[Edge] =
    intent.links.foldl(Set(), (acc, l) =>
      acc.union(Set({
        a: ObjectAttach({ key: { tenant: tenantRefName(l.interfaceA), family: Dpni,
                           ordinal: ordinalWhere(originList(intent, tenantRefName(l.interfaceA)), o => isLinkSide(o, l.name, 0)) }, port: 0 }),
        b: ObjectAttach({ key: { tenant: tenantRefName(l.interfaceB), family: Dpni,
                           ordinal: ordinalWhere(originList(intent, tenantRefName(l.interfaceB)), o => isLinkSide(o, l.name, 1)) }, port: 0 }),
        provenance: { tenant: tenantRefName(l.interfaceA), rule: "link-edge", construct: l.name } })))

  pure def dpswOrdinalOf(intent: Intent, f: Fabric): int =
    hwOwnedFabrics(intent, f.forwardedBy).foldl({ i: 0, found: -1 }, (acc, g) =>
      { i: acc.i + 1, found: if (acc.found >= 0) acc.found else if (g.name == f.name) acc.i else -1 }).found + 1

  // Hardware fabric (6c): one edge per dpsw interface, dpsw.if index ↔ the
  // interface endpoint (hwFabricAttachPoints order).
  pure def edgesForHwFabric(intent: Intent, f: Fabric): Set[Edge] =
    val dpswKey = { tenant: f.forwardedBy, family: Dpsw, ordinal: dpswOrdinalOf(intent, f) }
    hwFabricAttachPoints(intent, f).foldl({ ifx: 0, set: Set() }, (acc, endB) =>
      { ifx: acc.ifx + 1,
        set: acc.set.union(Set({ a: ObjectAttach({ key: dpswKey, port: acc.ifx }), b: endB,
                                 provenance: { tenant: f.forwardedBy, rule: "fabric-edge", construct: f.name } })) }).set

  pure def fabricEdges(intent: Intent): Set[Edge] =
    intent.fabrics.foldl(Set(), (acc, f) =>
      if (f.switching == Hardware) acc.union(edgesForHwFabric(intent, f)) else acc)

  // Software fabric (6b): for each member resolving to a tenant C ≠ forwarder,
  // the forwarder's wire dpni ↔ C's wire dpni. MPort members contribute only
  // their port-edge; MFabric(Hardware) members contribute their fabric-edge
  // on the hardware side.
  pure def wireEdges(intent: Intent): Set[Edge] =
    intent.fabrics.foldl(Set(), (acc, g) =>
      if (g.switching == Software)
        g.members.foldl(acc, (a2, m) =>
          match memberTenant(intent, m) {
            | Some(c) => if (c != g.forwardedBy)
                           a2.union(Set({
                             a: ObjectAttach({ key: { tenant: g.forwardedBy, family: Dpni,
                                                ordinal: ordinalWhere(originList(intent, g.forwardedBy), o => isWireOwnerOf(o, g.name, c)) }, port: 0 }),
                             b: ObjectAttach({ key: { tenant: c, family: Dpni,
                                                ordinal: ordinalWhere(originList(intent, c), o => isWireMemberOf(o, g.name)) }, port: 0 }),
                             provenance: { tenant: g.forwardedBy, rule: "fabric-wire", construct: g.name } }))
                         else a2
            | None => a2
          })
      else acc)

  pure def dpdmuxOrdinalOf(intent: Intent, u: SharedUplink): int =
    steeredUplinks(intent, u.steeredBy).foldl({ i: 0, found: -1 }, (acc, g) =>
      { i: acc.i + 1, found: if (acc.found >= 0) acc.found else if (g.name == u.name) acc.i else -1 }).found + 1

  // Shared uplink: dpdmux.if0 ↔ the uplink dpmac (DPDMUX-I8), then dpdmux.if1..N
  // ↔ each consumer's downlink dpni in consumer-list order.
  // That interface layout is design D5 (dpdmux-typestate). The uplink always takes
  // interface 0; an unresolved uplink port is refused, so its empty arm never compiles.
  pure def edgesForSharedUplink(intent: Intent, u: SharedUplink): Set[Edge] =
    val muxKeyOf = { tenant: u.steeredBy, family: Dpdmux, ordinal: dpdmuxOrdinalOf(intent, u) }
    val uplinkEdge = match portByName(intent, u.uplink) {
      | Some(p) => Set({ a: ObjectAttach({ key: muxKeyOf, port: 0 }), b: MacAttach(p.dpmac),
                         provenance: { tenant: u.steeredBy, rule: "dpdmux-uplink", construct: u.name } })
      | None => Set()
    }
    u.consumers.foldl({ ifx: 1, set: uplinkEdge }, (acc, c) =>
      { ifx: acc.ifx + 1,
        set: acc.set.union(Set({
          a: ObjectAttach({ key: muxKeyOf, port: acc.ifx }),
          b: ObjectAttach({ key: { tenant: c, family: Dpni,
                             ordinal: ordinalWhere(originList(intent, c), o => isDownlinkOf(o, u.name)) }, port: 0 }),
          provenance: { tenant: u.steeredBy, rule: "dpdmux-downlink", construct: u.name } })) }).set

  pure def sharedUplinkEdges(intent: Intent): Set[Edge] =
    intent.sharedUplinks.foldl(Set(), (acc, u) => acc.union(edgesForSharedUplink(intent, u)))

  // ---- the derivation ----

  // compile derives objects by name/identity and never reads a construct's `from`
  // clause: the rename clause widens the matcher's acceptance set, not the plan
  // (ADR-0015 decision 10 / task 6.5 — the clause is the matcher's, not compile's).
  pure def derive(intent: Intent, inv: Inventory): Plan =
    { objs: allObjs(intent, inv),
      edges: portEdges(intent).union(linkEdges(intent)).union(fabricEdges(intent)).union(wireEdges(intent))
               .union(sharedUplinkEdges(intent)),
      order: fullOrder(intent, inv),
      provenance: fullProv(intent, inv) }

  // A value use for every sum-type constructor inside the module: the
  // verify-path flattener drops a constructor whose only value use sits in
  // another module (QNT404; see types.qnt ETH_IFS block).
  pure val CONTAINERS_USE: Set[Container] = Set(Root, Child("c"))
  pure val ATTRS_USE: Set[Attributes] = Set(
    Unsized,
    DpniAttrs({ cfg: profileCfg(ProfileKernel) }),
    DpseciAttrs({ cfg: dsl::KERNEL_CFG }),
    DpswAttrs({ numIfs: 0, maxFdbs: 0, maxFdbEntries: 0, perFdbFlooding: false, perFdbBroadcast: false, ctrlIf: false }),
    DpdmuxAttrs({ cfg: dmx::KERNEL_CFG }),
    DprcAttrs({ options: Set() }))
  pure val MARKS_USE: Set[Measurement] = Set(Measured, Unmeasured)
  pure val ORIGINS_USE: Set[Origin] = Set(
    OPort({ name: "p", dpmac: 0, rate: 0, tenant: Named("c"), from: NotRenamed }),
    OLink({ link: { name: "l", interfaceA: Named("c"), interfaceB: Named("d"), from: NotRenamed }, side: 0 }),
    OAttach("f"),
    OWireOwner({ fabric: "f", peer: "c" }),
    OWireMember("f"),
    ODownlink("u"))
  pure val ATTACH_POINTS_USE: Set[AttachPoint] = Set(
    ObjectAttach({ key: { tenant: "c", family: Dpni, ordinal: 0 }, port: 0 }),
    MacAttach(0))
}
