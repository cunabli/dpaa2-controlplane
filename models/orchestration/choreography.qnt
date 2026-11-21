// The mid-campaign composite routing law (portal-carried-surface design D6):
// for each migration-ledger state and each McControl composite, the backend
// that carries each internal leg.
//
// A ledger state is the set of families flipped to the portal; the projection
// drift check in crates/dpaa2-mc/src/dispatch.rs keeps every family's rows on
// one backend, so a leg is judged by its family. Legs are the K1 "needed verbs"
// of docs/findings/mc-response-surface.md §1, as families. The dprc session a
// create or destroy frame rides, and the walk that finds it, are credited to
// the frame's target family, as the ledger credits the frame itself
// (mc-portal-backend design D4); free-standing dprc verbs (plug, label,
// connect, get_connection, a standalone get_obj scan) are dprc legs. The bus
// rescan and the restool start-up dpmng check are no legs.
//
// The law is portal-carried-surface design D4's: each leg rides its own
// family's backend, so a composite whose legs are all one family routes as one
// unit (backend-local), and a
// cross-family composite rides the dispatch altitude. `whole` is today's
// DispatchMc (every leg on the owner's backend); `splitLegs` names the legs it
// would put on a refused backend.
//
// Refusal is directional: a leg is refused only when it rides the portal while
// its family's rows name restool. The campaign flips by whole-method ownership
// (the bead asq inventory), restool is the qualified incumbent and the verify
// side's oracle, and the portal-carried-surface D4 danger is the portal driving an unflipped family's
// legs early; at the all-portal end no restool leg occurs under the law.
//
// Named invariants (models/COVERAGE.md, "Choreography law" section):
//   noRefusedLeg; singleNeverSplits. `campaignTest` walks the portal-carried-surface D3 order and
//   is frozen for the dispatch.rs replay (`pnpm model:freeze-choreo`).
module choreography {
  type Composite = { method: str, owner: str, legs: List[str] }
  type Leg = { family: str, backend: str }
  type Route = { method: str, owner: str, legs: List[Leg], split: List[str] }

  pure val FAMILIES = Set("dprc", "dpni", "dpmac", "dpbp", "dpio", "dpcon", "dpmcp", "dpseci", "dpsw", "dpdmux")

  // One row per McControl method in trait order; pool_destroy routes by its
  // object's family, so it has one row per pool family. Comments cite K1 rows.
  pure val COMPOSITES: List[Composite] = [
    { method: "observe", owner: "dprc", legs: ["dprc", "dpni", "dpmac"] },              // K1 #1
    { method: "read_inventory", owner: "dprc", legs: ["dprc", "dpmac"] },               // K1 #2
    { method: "observe_dpmac", owner: "dpmac", legs: ["dpmac"] },                        // K1 #3
    { method: "observe_dpseci", owner: "dpseci", legs: ["dpseci"] },                     // K1 #4
    { method: "create_dpni", owner: "dpni", legs: ["dpni", "dprc"] },                    // K1 #5
    { method: "create_dpni_in", owner: "dpni", legs: ["dprc", "dpni"] },                 // K1 #6
    { method: "connect", owner: "dprc", legs: ["dprc"] },                                // K1 #7
    { method: "dprc_connect", owner: "dprc", legs: ["dprc"] },                           // K1 #8
    { method: "dprc_get_connection", owner: "dprc", legs: ["dprc"] },                    // K1 #9
    { method: "dpni_get_link_state", owner: "dpni", legs: ["dpni"] },                    // K1 #10
    { method: "set_mac", owner: "dpni", legs: ["dpni"] },                                // K1 #11
    { method: "set_label", owner: "dprc", legs: ["dprc"] },                              // K1 #12
    { method: "dprc_disconnect", owner: "dprc", legs: ["dprc"] },                        // K1 #13
    { method: "destroy", owner: "dpni", legs: ["dpni"] },                                // K1 #14
    { method: "observe_containers", owner: "dprc", legs: ["dprc"] },                     // K1 #15
    { method: "observe_container", owner: "dprc", legs: ["dprc"] },                      // K1 #16
    { method: "dprc_create", owner: "dprc", legs: ["dprc"] },                            // K1 #17
    { method: "dprc_destroy", owner: "dprc", legs: ["dprc"] },                           // K1 #18
    { method: "dprc_assign", owner: "dprc", legs: ["dprc"] },                            // K1 #19
    { method: "dprc_unassign", owner: "dprc", legs: ["dprc"] },                          // K1 #20
    { method: "dprc_set_label", owner: "dprc", legs: ["dprc"] },                         // K1 #21
    { method: "dprc_set_locked", owner: "dprc", legs: ["dprc"] },                        // K1 #22
    { method: "dpbp_create", owner: "dpbp", legs: ["dprc", "dpbp"] },                    // K1 #23
    { method: "dpmcp_create", owner: "dpmcp", legs: ["dprc", "dpmcp"] },                 // K1 #24
    { method: "dpcon_create", owner: "dpcon", legs: ["dprc", "dpcon"] },                 // K1 #25
    { method: "dpio_create", owner: "dpio", legs: ["dprc", "dpio"] },                    // K1 #26
    { method: "pool_destroy(dpbp)", owner: "dpbp", legs: ["dpbp"] },                     // K1 #27
    { method: "pool_destroy(dpcon)", owner: "dpcon", legs: ["dpcon"] },                  // K1 #27
    { method: "pool_destroy(dpio)", owner: "dpio", legs: ["dpio"] },                     // K1 #27
    { method: "pool_destroy(dpmcp)", owner: "dpmcp", legs: ["dpmcp"] },                  // K1 #27
    { method: "create_dpseci_in", owner: "dpseci", legs: ["dprc", "dpseci"] },           // K1 #28
    { method: "destroy_dpseci", owner: "dpseci", legs: ["dprc", "dpseci"] },             // K1 #29
    { method: "observe_dpsw", owner: "dpsw", legs: ["dpsw", "dprc"] },                   // K1 #30
    { method: "create_dpsw_in", owner: "dpsw", legs: ["dpsw", "dprc"] },                 // K1 #31
    { method: "destroy_dpsw", owner: "dpsw", legs: ["dpsw"] },                           // K1 #32
    { method: "create_dpdmux_in", owner: "dpdmux", legs: ["dpdmux", "dprc"] },           // K1 #33
    { method: "destroy_dpdmux", owner: "dpdmux", legs: ["dpdmux"] },                     // K1 #34
    { method: "observe_dpdmux", owner: "dpdmux", legs: ["dprc", "dpdmux"] },             // K1 #35
    { method: "connect_switch_port", owner: "dprc", legs: ["dprc"] },                    // K1 #36
    { method: "connect_demux_port", owner: "dprc", legs: ["dprc"] },                     // K1 #37
    { method: "observe_pool", owner: "dprc", legs: ["dprc"] },                           // K1 #38
  ]

  pure def backendOf(portal: Set[str], family: str): str =
    if (portal.contains(family)) "portal" else "restool"

  pure def refused(portal: Set[str], family: str, backend: str): bool =
    backend == "portal" and not(portal.contains(family))

  pure def singleFamily(c: Composite): bool = c.legs.foldl(true, (ok, f) => ok and f == c.owner)

  // The portal-carried-surface design D4 law: each leg rides its own family's backend.
  pure def law(portal: Set[str], c: Composite, family: str): str = backendOf(portal, family)

  // Today's DispatchMc: every leg rides the owner's backend.
  pure def whole(portal: Set[str], c: Composite, family: str): str = backendOf(portal, c.owner)

  // The legs whole routing would put on a refused backend (exported for the
  // flip precondition and the slice grillings).
  pure def splitLegs(portal: Set[str], c: Composite): List[str] =
    c.legs.select(f => refused(portal, f, whole(portal, c, f)))

  pure def noRefusedLeg(portal: Set[str]): bool =
    COMPOSITES.foldl(true, (ok, c) => ok and c.legs.foldl(true, (k, f) => k and not(refused(portal, f, law(portal, c, f)))))

  pure def singleNeverSplits(portal: Set[str]): bool =
    COMPOSITES.foldl(true, (ok, c) => ok and (not(singleFamily(c)) or c.legs.foldl(true, (k, f) => k and law(portal, c, f) == backendOf(portal, c.owner))))

  pure def routesOf(portal: Set[str]): List[Route] =
    COMPOSITES.foldl([], (acc, c) => acc.append({
      method: c.method,
      owner: c.owner,
      legs: c.legs.foldl([], (ls, f) => ls.append({ family: f, backend: law(portal, c, f) })),
      split: splitLegs(portal, c),
    }))

  pure def asSet(l: List[str]): Set[str] = l.foldl(Set(), (s, f) => s.union(Set(f)))

  // Flip order kept as a list so the frozen trace stays plain JSON.
  var portal: List[str]
  var routes: List[Route]
  var noRefused: bool
  var neverSplits: bool

  action settle(p: List[str]): bool = all {
    portal' = p,
    routes' = routesOf(asSet(p)),
    noRefused' = noRefusedLeg(asSet(p)),
    neverSplits' = singleNeverSplits(asSet(p)),
  }

  action init = settle([])

  action flip(family: str): bool = all {
    FAMILIES.contains(family),
    not(asSet(portal).contains(family)),
    settle(portal.append(family)),
  }

  action step = nondet f = FAMILIES.oneOf() flip(f)

  val choreographyInvariants = noRefused and neverSplits

  // The D3 campaign order (portal-carried-surface design D3), all on restool first.
  run campaignTest =
    init.expect(choreographyInvariants)
      .then(flip("dpio")).expect(choreographyInvariants)
      .then(flip("dpmac")).expect(choreographyInvariants)
      .then(flip("dpni")).expect(choreographyInvariants)
      .then(flip("dpsw")).expect(choreographyInvariants)
      .then(flip("dpdmux")).expect(choreographyInvariants)
      .then(flip("dpseci")).expect(choreographyInvariants)
      .then(flip("dpcon")).expect(choreographyInvariants)
      .then(flip("dpmcp")).expect(choreographyInvariants)
      .then(flip("dpbp")).expect(choreographyInvariants)
      .then(flip("dprc")).expect(choreographyInvariants and routes.foldl(true, (ok, r) => ok and r.split == []))

  // Both invariants over every ledger state.
  run exhaustiveLawTest =
    init.expect(FAMILIES.powerset().forall(p => noRefusedLeg(p) and singleNeverSplits(p)))

  // Whole routing splits a cross-family composite once its owner flips ahead
  // of dprc, and never splits a single-family one.
  run wholeSplitsTest =
    init.expect(and {
      COMPOSITES.select(c => c.method == "dpio_create").foldl(true, (ok, c) => ok and splitLegs(Set("dpio"), c) == ["dprc"]),
      FAMILIES.powerset().forall(p => COMPOSITES.select(c => singleFamily(c)).foldl(true, (ok, c) => ok and splitLegs(p, c) == [])),
    })
}
