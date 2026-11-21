// The backend routing contract (portal-carried-surface design D6): one
// dispatcher drives two transports, restool and the portal, while the
// migration ledger flips family by family.
//
// It states two things:
// (a) Each operation's step list: the families its typed steps belong to.
//     A row is our operation's structure, never restool's wire footprint;
//     restool's wider chatter lives only in docs/findings/mc-response-surface.md.
//     The step lists are permanent and outlive the campaign as the composite
//     spec (the bead-t4s direction).
// (b) The routing rule: each step rides the backend its family's ledger row
//     names. This half retires when the last family flips.
//
// It is not differential testing; comparing the two backends is the
// livediff and sitting machinery in dpaa2-verify (mc-portal-backend design D19).
//
// Crediting steps to families (mc-portal-backend design D4): a create or
// destroy frame is a step of its target family, together with the dprc
// session it rides and the walk that finds that session. Free-standing dprc
// verbs (plug, label, connect, get_connection, a standalone get_obj scan) are
// dprc steps. The bus rescan and the restool start-up dpmng check are no steps.
//
// A ledger state is the set of families flipped to the portal; the projection
// drift check in crates/dpaa2-mc/src/dispatch.rs keeps every family's rows on
// one backend, so a step is judged by its family. Under the rule an operation
// whose steps are all one family routes as one unit (backend-local), and a
// cross-family operation rides the dispatch (portal-carried-surface design D4).
// `whole` is the dispatch that sends every step to the owner's backend;
// `splitLegs` names the steps it would put on a refused backend.
//
// Refusal is directional: a step is refused only when it rides the portal
// while its family's rows name restool. Restool is the qualified incumbent,
// so the danger is the portal driving an unflipped family's steps early; at
// the all-portal end no restool step occurs.
//
// Named invariants (models/COVERAGE.md, "Backend routing contract" section):
//   noRefusedLeg; singleNeverSplits. `campaignTest` walks the portal-carried-surface D3 order and
//   is frozen for the dispatch.rs replay (`pnpm model:freeze-routing`).
module backend_routing {
  import types.* from "../core/types"

  type Composite = { method: str, owner: Family, legs: List[Family] }
  // Trace boundary: the frozen trace and the replay read family names.
  type Leg = { family: str, backend: str }
  type Route = { method: str, owner: str, legs: List[Leg], split: List[str] }

  // The tier-C families are a non-goal of portal-carried-surface (roadmap #13).
  pure val TIER_C: Set[Family] = Set(Dpaiop, Dpci, Dpdcei, Dpdmai, Dprtc, Dpdbg)
  pure val CAMPAIGN: Set[Family] = FAMILIES.exclude(TIER_C)

  pure def name(f: Family): str = match f {
    | Dprc => "dprc" | Dpni => "dpni" | Dpmac => "dpmac" | Dpbp => "dpbp"
    | Dpio => "dpio" | Dpcon => "dpcon" | Dpmcp => "dpmcp" | Dpseci => "dpseci"
    | Dpsw => "dpsw" | Dpdmux => "dpdmux" | Dpaiop => "dpaiop" | Dpci => "dpci"
    | Dpdcei => "dpdcei" | Dpdmai => "dpdmai" | Dprtc => "dprtc" | Dpdbg => "dpdbg"
  }

  pure def names(l: List[Family]): List[str] = l.foldl([], (acc, f) => acc.append(name(f)))

  // One row per McControl method in trait order; pool_destroy routes by its
  // object's family, so it has one row per pool family. A row is our typed
  // operation's step list, never restool's wire footprint; comments cite the
  // K1 rows (docs/findings/mc-response-surface.md §1) the steps were first read from.
  pure val COMPOSITES: List[Composite] = [
    { method: "observe", owner: Dprc, legs: [Dprc, Dpni, Dpmac] },       // K1 #1
    { method: "read_inventory", owner: Dprc, legs: [Dprc, Dpmac] },      // K1 #2
    { method: "observe_dpmac", owner: Dpmac, legs: [Dpmac] },            // K1 #3
    { method: "observe_dpseci", owner: Dpseci, legs: [Dpseci] },         // K1 #4
    { method: "create_dpni", owner: Dpni, legs: [Dpni, Dprc] },          // K1 #5
    { method: "create_dpni_in", owner: Dpni, legs: [Dprc, Dpni] },       // K1 #6
    { method: "connect", owner: Dprc, legs: [Dprc] },                    // K1 #7
    { method: "dprc_connect", owner: Dprc, legs: [Dprc] },               // K1 #8
    { method: "dprc_get_connection", owner: Dprc, legs: [Dprc] },        // K1 #9
    { method: "dpni_get_link_state", owner: Dpni, legs: [Dpni] },        // K1 #10
    { method: "set_mac", owner: Dpni, legs: [Dpni] },                    // K1 #11
    { method: "set_label", owner: Dprc, legs: [Dprc] },                  // K1 #12
    { method: "dprc_disconnect", owner: Dprc, legs: [Dprc] },            // K1 #13
    { method: "destroy", owner: Dpni, legs: [Dpni] },                    // K1 #14
    { method: "observe_containers", owner: Dprc, legs: [Dprc] },         // K1 #15
    { method: "observe_container", owner: Dprc, legs: [Dprc] },          // K1 #16
    { method: "dprc_create", owner: Dprc, legs: [Dprc] },                // K1 #17
    { method: "dprc_destroy", owner: Dprc, legs: [Dprc] },               // K1 #18
    { method: "dprc_assign", owner: Dprc, legs: [Dprc] },                // K1 #19
    { method: "dprc_unassign", owner: Dprc, legs: [Dprc] },              // K1 #20
    { method: "dprc_set_label", owner: Dprc, legs: [Dprc] },             // K1 #21
    { method: "dprc_set_locked", owner: Dprc, legs: [Dprc] },            // K1 #22
    { method: "dpbp_create", owner: Dpbp, legs: [Dprc, Dpbp] },          // K1 #23
    { method: "dpmcp_create", owner: Dpmcp, legs: [Dprc, Dpmcp] },       // K1 #24
    { method: "dpcon_create", owner: Dpcon, legs: [Dprc, Dpcon] },       // K1 #25
    { method: "dpio_create", owner: Dpio, legs: [Dprc, Dpio] },          // K1 #26
    { method: "pool_destroy(dpbp)", owner: Dpbp, legs: [Dpbp] },         // K1 #27
    { method: "pool_destroy(dpcon)", owner: Dpcon, legs: [Dpcon] },      // K1 #27
    { method: "pool_destroy(dpio)", owner: Dpio, legs: [Dpio] },         // K1 #27
    { method: "pool_destroy(dpmcp)", owner: Dpmcp, legs: [Dpmcp] },      // K1 #27
    { method: "create_dpseci_in", owner: Dpseci, legs: [Dprc, Dpseci] }, // K1 #28
    // K1 #29's dprc show survival read is restool's own readback; the typed destroy is
    // single-family, as destroy_dpsw and destroy_dpdmux (ruling R-3.3-3, bead teb.9).
    { method: "destroy_dpseci", owner: Dpseci, legs: [Dpseci] },         // K1 #29
    // K1 #30's per-port get_connection reads are restool's chatter; the typed
    // observe reads the attributes alone (ruling R-3.3-1, bead teb.9).
    { method: "observe_dpsw", owner: Dpsw, legs: [Dpsw] },               // K1 #30
    { method: "create_dpsw_in", owner: Dpsw, legs: [Dpsw, Dprc] },       // K1 #31
    { method: "destroy_dpsw", owner: Dpsw, legs: [Dpsw] },               // K1 #32
    { method: "create_dpdmux_in", owner: Dpdmux, legs: [Dpdmux, Dprc] }, // K1 #33
    { method: "destroy_dpdmux", owner: Dpdmux, legs: [Dpdmux] },         // K1 #34
    { method: "observe_dpdmux", owner: Dpdmux, legs: [Dprc, Dpdmux] },   // K1 #35
    { method: "connect_switch_port", owner: Dprc, legs: [Dprc] },        // K1 #36
    { method: "connect_demux_port", owner: Dprc, legs: [Dprc] },         // K1 #37
    { method: "observe_pool", owner: Dprc, legs: [Dprc] },               // K1 #38
  ]

  pure def backendOf(portal: Set[Family], family: Family): str =
    if (portal.contains(family)) "portal" else "restool"

  pure def refused(portal: Set[Family], family: Family, backend: str): bool =
    backend == "portal" and not(portal.contains(family))

  pure def singleFamily(c: Composite): bool = c.legs.foldl(true, (ok, f) => ok and f == c.owner)

  // The routing rule: each step rides its own family's backend.
  pure def law(portal: Set[Family], c: Composite, family: Family): str = backendOf(portal, family)

  // Every step rides the owner's backend.
  pure def whole(portal: Set[Family], c: Composite, family: Family): str = backendOf(portal, c.owner)

  // The steps whole routing would put on a refused backend (exported for the
  // flip precondition and the slice grillings).
  pure def splitLegs(portal: Set[Family], c: Composite): List[Family] =
    c.legs.select(f => refused(portal, f, whole(portal, c, f)))

  pure def noRefusedLeg(portal: Set[Family]): bool =
    COMPOSITES.foldl(true, (ok, c) => ok and c.legs.foldl(true, (k, f) => k and not(refused(portal, f, law(portal, c, f)))))

  pure def singleNeverSplits(portal: Set[Family]): bool =
    COMPOSITES.foldl(true, (ok, c) => ok and (not(singleFamily(c)) or c.legs.foldl(true, (k, f) => k and law(portal, c, f) == backendOf(portal, c.owner))))

  pure def routesOf(portal: Set[Family]): List[Route] =
    COMPOSITES.foldl([], (acc, c) => acc.append({
      method: c.method,
      owner: name(c.owner),
      legs: c.legs.foldl([], (ls, f) => ls.append({ family: name(f), backend: law(portal, c, f) })),
      split: names(splitLegs(portal, c)),
    }))

  // The ledger state a flip-order list of family names spells.
  pure def ledger(p: List[str]): Set[Family] = CAMPAIGN.filter(f => p.foldl(false, (k, s) => k or s == name(f)))

  // Flip order kept as a list of names so the frozen trace stays plain JSON.
  var portal: List[str]
  var routes: List[Route]
  var noRefused: bool
  var neverSplits: bool

  action settle(p: List[str]): bool = all {
    portal' = p,
    routes' = routesOf(ledger(p)),
    noRefused' = noRefusedLeg(ledger(p)),
    neverSplits' = singleNeverSplits(ledger(p)),
  }

  action init = settle([])

  action flip(family: Family): bool = all {
    CAMPAIGN.contains(family),
    not(ledger(portal).contains(family)),
    settle(portal.append(name(family))),
  }

  action step = nondet f = CAMPAIGN.oneOf() flip(f)

  val routingInvariants = noRefused and neverSplits

  // The D3 campaign order (portal-carried-surface design D3), all on restool first.
  run campaignTest =
    init.expect(routingInvariants)
      .then(flip(Dpio)).expect(routingInvariants)
      .then(flip(Dpmac)).expect(routingInvariants)
      .then(flip(Dpni)).expect(routingInvariants)
      .then(flip(Dpsw)).expect(routingInvariants)
      .then(flip(Dpdmux)).expect(routingInvariants)
      .then(flip(Dpseci)).expect(routingInvariants)
      .then(flip(Dpcon)).expect(routingInvariants)
      .then(flip(Dpmcp)).expect(routingInvariants)
      .then(flip(Dpbp)).expect(routingInvariants)
      .then(flip(Dprc)).expect(routingInvariants and routes.foldl(true, (ok, r) => ok and r.split == []))

  // Both invariants over every ledger state.
  run exhaustiveLawTest =
    init.expect(CAMPAIGN.powerset().forall(p => noRefusedLeg(p) and singleNeverSplits(p)))

  // Whole routing splits a cross-family operation once its owner flips ahead
  // of dprc, and never splits a single-family one.
  run wholeSplitsTest =
    init.expect(and {
      COMPOSITES.select(c => c.method == "dpio_create").foldl(true, (ok, c) => ok and splitLegs(Set(Dpio), c) == [Dprc]),
      CAMPAIGN.powerset().forall(p => COMPOSITES.select(c => singleFamily(c)).foldl(true, (ok, c) => ok and splitLegs(p, c) == [])),
    })
}
