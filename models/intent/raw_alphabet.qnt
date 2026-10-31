// The dirty raw alphabet (openspec change `intent-layer`, task 3.3e, bead
// gqf.48; intent/alphabet.qnt is the accepted-intent counterpart). The finite
// alphabet random simulation draws `RawIntent`s from, grown one construct per
// step from the empty document — deliberately producing the near-misses the
// gqf.39 hole hid: dangling references, the reserved `kernel` declared,
// zero/negative counts, self-loop links, unresolved fabric members,
// non-companion/unknown extra families, and a `renamed = { from }` naming a
// currently-declared construct not itself renamed away (task 6.3, drawn on the
// port via R_FROMS). (Duplicate port/link names are no longer
// among them: task 3.3d keyed each family, so an intra-family duplicate is
// unrepresentable and the cross-family collision — disjoint name pools here — is
// covered by the directed rawDuplicateNameTest, a recorded unknown in the sweep.) Validity is NOT encoded in
// the generator — that is exactly how gqf.39 stayed invisible; the draw sets
// mix clean and dirty values freely, and `parse` (intent/intent_raw.qnt) is what
// separates them.
//
// The rung (rawInvariants) is the three named laws over every reachable raw:
// parseOkWellFormed (the surface-refusal law — an accepted parse is well-formed),
// acceptedSurvives (the no-surprise law — accepted declarations survive
// verbatim), and nearMissRefusedByName (every near-miss present is refused by its
// own name). The witnesses below evidence that the near-miss states are actually
// visited (`pnpm model:coverage` counts them), so a law that held only because a
// shape was never reached is caught.
//
// Named invariants: rawInvariants (parseOkWellFormed, acceptedSurvives,
//   nearMissRefusedByName, over the alphabet's reachable raws).
// Apalache-marked subset: none.
module intent_raw_alphabet {
  import types.* from "../core/types"            // Family
  import intent_types.* from "./types"           // Dataplane, Isolation, Switching, ISOLATIONS, SWITCHINGS, KERNEL, …
  import intent_raw.* from "./intent_raw"        // RawIntent, parse, parseRefusals, the laws, the is*/has* predicates

  var raw: RawIntent

  // ---- the finite dirty alphabet ----

  // Two non-kernel tenant names; the reserved kernel is drawable only through
  // addKernelTenant (the reserved-name near-miss).
  pure val R_TENANTS: Set[str] = Set("c1", "c2")
  // Ports and links are keyed maps now (task 3.3d), so an intra-family duplicate
  // is unrepresentable — a repeated key overwrites. The DuplicateName near-miss
  // survives only across families (a port and a fabric of one name); these name
  // pools are disjoint from R_FABRIC_NAMES, so that cross-family collision is
  // unreachable in the random sweep and is covered by the directed
  // rawDuplicateNameTest instead (intent_raw.qnt) — a recorded unknown, never a
  // silent gap (COVERAGE.md raw section).
  pure val R_PORT_NAMES: Set[str] = Set("p1", "p2")
  pure val R_LINK_NAMES: Set[str] = Set("l1", "l2")
  pure val R_FABRIC_NAMES: Set[str] = Set("f1", "f2")
  // Tenant references: two declared, the reserved kernel, "" (a kernel-defaulting
  // port tenant), and "ghost" — undeclared, the dangling-reference near-miss.
  pure val R_TENANT_REFS: Set[str] = Set("c1", "c2", "kernel", "", "ghost")
  // Counts: negative and zero are representable (parse carries them; compile
  // refuses ExtraNotPositive) — the zero/negative near-miss.
  pure val R_COUNTS: Set[int] = Set(-1, 0, 1, 2)
  pure val R_RATES: Set[int] = Set(-1, 0, 10000)
  pure val R_DPMACS: Set[int] = Set(7, 8, 99)
  // Family names: a companion, a non-companion real family, and an unknown one
  // (the UnknownExtraFamily near-miss). ExtraNotCompanion is compile's, not
  // parse's — "dpni" parses, so it is not a raw refusal here.
  pure val R_FAMILIES: Set[str] = Set("dpio", "dpni", "dpwidget")
  // Fabric member draws: a port, a tenant, the kernel, a declared fabric, and
  // "ghost" — the unresolved-member near-miss.
  pure val R_MEMBERS: Set[str] = Set("p1", "c1", "kernel", "f1", "ghost")
  // Pool draws: "" and a name, so both isolation/pool contradictions arise.
  pure val R_POOLS: Set[str] = Set("", "c1")
  // `renamed.from` draws for a port (task 6.3): "" the common absent case, "old0"
  // an undeclared source (the clean plain rename, inert), and "p1" a declared port
  // — the RenamedFromDeclared near-miss when that `p1` carries no clause of its own.
  // Other constructs keep `from = ""` fixed here; their namespaces are covered by the
  // directed runs (intent_raw.qnt), keeping the random state space small.
  pure val R_FROMS: Set[str] = Set("", "old0", "p1")
  // Shared-uplink draws (dpdmux-typestate task 3.3): a "ghost" owner, uplink, or
  // consumer is the dangling near-miss; the kernel resolves undeclared.
  pure val R_STEERING: Set[str] = Set("c1", "kernel", "ghost")
  pure val R_UPLINKS: Set[str] = Set("p1", "ghost")
  pure val R_CONSUMER_LISTS: Set[List[str]] = Set(["c1"], ["kernel", "c2"], ["c1", "ghost"])

  action init = raw' = emptyRaw

  // A userspace tenant with an isolation/pool combination drawn freely (both
  // contradictions reachable). put overwrites, so tenants stay <= 2 non-kernel.
  action addTenant = {
    nondet name = R_TENANTS.oneOf()
    nondet iso = RAW_ISOLATIONS.oneOf()
    nondet pool = R_POOLS.oneOf()
    all {
      raw.tenants.keys().size() < 3,
      raw' = raw.with("tenants",
        raw.tenants.put(name, { dataplane: UserspacePoll, maxCores: 8, isolation: iso, pool: pool, from: "" })),
    }
  }

  // The reserved kernel declared as a tenant — the ReservedKernel near-miss.
  action addKernelTenant = all {
    not(raw.tenants.keys().contains(KERNEL)),
    raw' = raw.with("tenants",
      raw.tenants.put(KERNEL, { dataplane: KernelNetlink, maxCores: 16, isolation: RIsolated, pool: "", from: "" })),
  }

  // A port put under its name key (task 3.3d): a "ghost"/"" tenant is the
  // dangling/kernel case, a <= 0 rate the zero/negative case. A repeat of an
  // existing name overwrites (the intra-family duplicate is unrepresentable).
  action addPort = {
    nondet nm = R_PORT_NAMES.oneOf()
    nondet dp = R_DPMACS.oneOf()
    nondet rt = R_RATES.oneOf()
    nondet tn = R_TENANT_REFS.oneOf()
    nondet fr = R_FROMS.oneOf()
    all {
      raw.ports.keys().size() < 3,
      raw' = raw.with("ports", raw.ports.put(nm, { dpmac: dp, rate: rt, tenant: tn, from: fr })),
    }
  }

  // A link put under its name key (task 3.3d): equal ends are the RawLinkSelfLoop
  // near-miss, a "ghost" end the dangling case.
  action addLink = {
    nondet nm = R_LINK_NAMES.oneOf()
    nondet a = R_TENANT_REFS.oneOf()
    nondet b = R_TENANT_REFS.oneOf()
    all {
      raw.links.keys().size() < 2,
      raw' = raw.with("links", raw.links.put(nm, { interfaceA: a, interfaceB: b, from: "" })),
    }
  }

  // A fabric with a single member drawn freely: a "ghost" member is the
  // RawMemberUnresolved near-miss, a "ghost" forwarder the dangling case.
  action addFabric = {
    nondet fn = R_FABRIC_NAMES.oneOf()
    nondet fb = R_TENANT_REFS.oneOf()
    nondet m = R_MEMBERS.oneOf()
    nondet sw = SWITCHINGS.oneOf()
    all {
      raw.fabrics.keys().size() < 2,
      raw' = raw.with("fabrics", raw.fabrics.put(fn, { switching: sw, forwardedBy: fb, members: [m], from: "" })),
    }
  }

  // One extra family per tenant table (put overwrites the tenant's inner map):
  // an unknown family is the UnknownExtraFamily near-miss, a "ghost" tenant the
  // dangling case, a <= 0 count the zero/negative case.
  action addExtra = {
    nondet t = R_TENANT_REFS.oneOf()
    nondet fam = R_FAMILIES.oneOf()
    nondet c = R_COUNTS.oneOf()
    all {
      raw.extras.keys().size() < 3,
      raw' = raw.with("extras", raw.extras.put(t, Map(fam -> c))),
    }
  }

  // The single shared uplink, every reference drawn freely.
  action addSharedUplink = {
    nondet sb = R_STEERING.oneOf()
    nondet up = R_UPLINKS.oneOf()
    nondet cs = R_CONSUMER_LISTS.oneOf()
    all {
      raw.sharedUplinks.keys().size() == 0,
      raw' = raw.with("sharedUplinks", Map("up0" -> { steeredBy: sb, uplink: up, consumers: cs, from: "" })),
    }
  }

  action stutter = raw' = raw

  action step = any {
    addTenant, addKernelTenant, addPort, addLink, addFabric, addExtra, addSharedUplink, stutter,
  }

  // ---- the rung (intent/intent_raw.qnt laws) ----

  val rawInvariants = and {
    parseOkWellFormed(raw),
    acceptedSurvives(raw),
    nearMissRefusedByName(raw),
  }

  // ---- coverage witnesses (task 3.3e) ----
  // One named predicate per near-miss dimension, counted by `pnpm model:coverage`
  // (--witnesses): the seeded run reports for how many traces each held. A
  // witness at 0 traces is a recorded unknown, never a silent gap — the honesty
  // mechanism intent/alphabet.qnt applies to the accepted-intent side.

  val wRawAccepted = match parse(raw) { | ParseOk(_) => true | ParseRefused(_) => false }
  val wRawRefused = parseRefusals(raw) != Set()
  val wReservedKernel = refusesWith(raw, isReservedKernel)
  val wDuplicateName = refusesWith(raw, isDuplicateName)
  val wRawLinkSelfLoop = refusesWith(raw, isRawLinkSelfLoop)
  val wRawMemberUnresolved = refusesWith(raw, isRawMemberUnresolved)
  val wUnknownExtraFamily = refusesWith(raw, isUnknownExtraFamily)
  val wRenamedFromDeclared = refusesWith(raw, isRenamedFromDeclared)
  val wTenantAbsent = refusesWith(raw, isTenantAbsent)
  val wPoolWithoutRestricted = refusesWith(raw, isPoolWithoutRestricted)
  val wRestrictedWithoutPool = refusesWith(raw, isRestrictedWithoutPool)
  // The zero/negative-count near-miss is representable in the surface (parse
  // carries it through; compile refuses it) — witnessed on the raw shape.
  val wNonPositiveExtra =
    raw.extras.keys().exists(t => raw.extras.get(t).keys().exists(f => raw.extras.get(t).get(f) <= 0))
  val wNonPositiveRate = raw.ports.keys().exists(n => raw.ports.get(n).rate <= 0)
  // Structure: the shapes a trace must reach to exercise the clauses.
  val wKernelDeclared = raw.tenants.keys().contains(KERNEL)
  val wRawPortPresent = raw.ports.keys().size() > 0
  val wRawLinkPresent = raw.links.keys().size() > 0
  val wRawFabricPresent = raw.fabrics.keys().size() > 0
  val wRawExtraPresent = raw.extras.keys().size() > 0
  // The shared-uplink stanza (dpdmux-typestate task 3.3): present, lowered, and each
  // dangling reference refused at parse.
  val wRawSharedUplinkPresent = raw.sharedUplinks.keys().size() > 0
  val wRawSharedUplinkAccepted =
    match parse(raw) { | ParseOk(i) => i.sharedUplinks.length() > 0 | ParseRefused(_) => false }
  val wRawSteeringTenantUnresolved = refusesWith(raw, isSteeringTenantUnresolved)
  val wRawUplinkUnresolved = refusesWith(raw, isUplinkUnresolved)
  val wRawConsumerUnresolved = refusesWith(raw, isConsumerUnresolved)
}
