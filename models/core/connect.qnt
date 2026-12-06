// View 2 — connect edges (object-model.md §2).
// Connections are owned by the dprc family: restool is type-agnostic,
// the MC validates pair legality. Pure helpers; actions in machine.qnt.
//
// Named invariants: none here — the phase-2 encodings live in
// core/invariants.qnt and models/main.qnt under baseline ids.
module connect {
  import types.* from "./types"

  // Edge inventory (§2 table), unordered — both orders checked.
  pure def legalPair(a: Family, b: Family): bool =
    Set(
      (Dpni, Dpmac),    // physical port; MAC inherited dpmac→dpni (DPNI-I3)
      (Dpni, Dpni),     // point-to-point incl. cross-container, and loopback (DPNI-I9)
      (Dpni, Dpsw),     // switch port membership
      (Dpni, Dpdmux),   // demux downlink
      (Dpsw, Dpmac),    // switch uplink
      (Dpdmux, Dpmac),  // demux uplink — port 0 only since MC 10.37
      (Dpci, Dpci)      // inter-partition link; the only same-family-only edge (DPCI-I1)
    ).exists(p => p == (a, b) or p == (b, a))

  // dpdmux port-kind law, the two ADR-0022 dpdmux edge rows
  // (dpdmux-typestate design D3): the uplink dpdmux.N.0 faces a dpmac
  // only, a downlink dpdmux.N.M (M >= 1) faces a dpni only (dpdmux.md;
  // MC ≥ 10.37 refuses non-dpmac uplinks older firmware accepted). Pinned
  // 10.39 accepts a dpni on either interface and then cannot undo it
  // (V-DPDMUX-2), so the guard stays ahead of the firmware (ADR-0009).
  pure def legalPorts(a: Endpoint, b: Endpoint): bool = and {
    if (a.obj.fam == Dpdmux and b.obj.fam == Dpmac) a.port == 0 else true,
    if (b.obj.fam == Dpdmux and a.obj.fam == Dpmac) b.port == 0 else true,
    if (a.obj.fam == Dpdmux and b.obj.fam == Dpni) a.port >= 1 else true,
    if (b.obj.fam == Dpdmux and a.obj.fam == Dpni) b.port >= 1 else true,
  }

  // DPSW-I10 — switch-port membership is bounded by the switch's immutable
  // create-time num_ifs (dpsw-typestate design D5; the two ADR-0022 dpsw
  // edge-row laws): a connect to dpsw.N.M is refused for M >= num_ifs.
  // CoreState carries no per-object cfg, so num_ifs is read at family scope
  // from endpointPorts (dpswParams, "fixed at model scope, refine
  // per-scenario") — the seam a per-instance num_ifs plugs into; the generic
  // validEndpoint cap coincides with it at this scope. Named here as the
  // dpsw edge-row law, not a parallel connection path.
  pure def dpswPortBound(params: Family -> FamilyParams, e: Endpoint): bool =
    if (e.obj.fam == Dpsw) e.port < params.get(Dpsw).endpointPorts else true

  // Teardown-ordering law, typed on the edge KIND (ADR-0019 edge facet):
  // a dpni↔dpmac edge demands that the edge be severed (the dpmac
  // handed back from KernelOwned to Offered, producing a severed witness)
  // before the dpni's kernel-face unbinds. Unbinding first strands the port
  // driverless — the standalone MAC driver's re-attach defers while the edge
  // still faces a dpni and nothing re-runs it (ADR-0008 §8; dpmac.md
  // "Kernel-side behavior"). The dpdmux uplink dpdmux↔dpmac joins the class
  // on its clean disconnect verdict (V-DPDMUX-3 rev 1; the upgrade
  // condition of design D3 (dpdmux-typestate)). Every other edge kind is vacuous:
  // dpni↔dpni has no driver-handback mechanism, the dpdmux downlink is
  // un-disconnectable on the pinned firmware (ADR-0009); dpsw's change is here — both dpsw edge kinds get
  // connect and disconnect faces with no severed-witness demand, the baseline
  // records no teardown hazard for them (dpsw-typestate design D5) — while
  // dpci still waits for its own change. The dpmac family action consumes this guard
  // (families/dpmac.qnt dpmac_lifecycle); dpmac-typestate task 2.2 mirrors
  // it as the Rust typestate witness (ADR-0002).
  pure def edgeDemandsSeveredWitness(a: Family, b: Family): bool =
    (a == Dpni and b == Dpmac) or (a == Dpmac and b == Dpni) or
    (a == Dpdmux and b == Dpmac) or (a == Dpmac and b == Dpdmux)

  // Teardown-class law for the dpdmux downlink (dpdmux-typestate design D3):
  // no disconnect exists, the only teardown is destroying an endpoint
  // (destroyT drops its edges). The downlink dpni↔dpdmux is destroy-only by
  // type — a dpni accepted on any interface is un-disconnectable from every
  // end (V-DPDMUX-2, ADR-0009). The uplink dpdmux↔dpmac left this class on
  // its clean disconnect verdict (V-DPDMUX-3 rev 1,
  // design D3 (dpdmux-typestate)): it is in the edgeDemandsSeveredWitness class instead.
  pure def edgeDestroyOnly(a: Family, b: Family): bool =
    (a == Dpdmux and b == Dpni) or (b == Dpdmux and a == Dpni)

  // The pair of the edge holding e, judged by edgeDestroyOnly.
  pure def edgeOfDestroyOnly(s: CoreState, e: Endpoint): bool =
    s.conns.exists(c => (c._1 == e or c._2 == e)
                        and edgeDestroyOnly(c._1.obj.fam, c._2.obj.fam))

  pure def endpointsOf(s: CoreState): Set[Endpoint] =
    s.conns.map(c => Set(c._1, c._2)).flatten()

  // Cardinality one: an endpoint has at most one peer; reconnect
  // requires disconnect first (DPNI-I9, DPCI-I1).
  pure def connected(s: CoreState, e: Endpoint): bool =
    endpointsOf(s).contains(e)

  pure def objConnected(s: CoreState, o: ObjId): bool =
    endpointsOf(s).exists(e => e.obj == o)

  pure def validEndpoint(s: CoreState, params: Family -> FamilyParams,
                         e: Endpoint): bool = and {
    s.objs.keys().contains(e.obj),
    e.port >= 0,
    e.port < params.get(e.obj.fam).endpointPorts,
  }

  // dprc connect is issued on a common ancestor of both endpoints
  // (always satisfiable via the root — no extra gate here), both
  // endpoints currently disconnected, endpoints allowed to live in
  // different containers (DPRC-I5, DPNI-I9 verified cross-container).
  // No plug-state guard: connect-then-plug and plug-then-connect are
  // both legal — only the dpni side gets ENDPOINT_CHANGED and the late
  // side absorbs it (§2).
  pure def canConnect(s: CoreState, params: Family -> FamilyParams,
                      a: Endpoint, b: Endpoint): bool = and {
    validEndpoint(s, params, a),
    validEndpoint(s, params, b),
    legalPair(a.obj.fam, b.obj.fam),
    legalPorts(a, b),
    dpswPortBound(params, a),      // DPSW-I10 switch-port membership bound
    dpswPortBound(params, b),
    not(connected(s, a)),
    not(connected(s, b)),
  }

  // One reason a connect is refused, one variant per conjunct of
  // core/connect.canConnect, in its order (bead dpaa2-controlplane-t799.8.1).
  type ConnectBlocker =
    | LeftEndInvalid | RightEndInvalid | PairIllegal | PortsIllegal
    | LeftSwitchPortUnbound | RightSwitchPortUnbound
    | LeftEndConnected | RightEndConnected

  // The canConnect conjuncts that are false for a and b, each condition next to
  // its blocker (bead dpaa2-controlplane-t799.8.1).
  pure def connectBlockers(s: CoreState, params: Family -> FamilyParams,
                           a: Endpoint, b: Endpoint): Set[ConnectBlocker] =
    val checks: Set[(bool, ConnectBlocker)] = Set(
      (validEndpoint(s, params, a), LeftEndInvalid),
      (validEndpoint(s, params, b), RightEndInvalid),
      (legalPair(a.obj.fam, b.obj.fam), PairIllegal),
      (legalPorts(a, b), PortsIllegal),
      (dpswPortBound(params, a), LeftSwitchPortUnbound),
      (dpswPortBound(params, b), RightSwitchPortUnbound),
      (not(connected(s, a)), LeftEndConnected),
      (not(connected(s, b)), RightEndConnected),
    )
    checks.filter(((holds, _)) => not(holds)).map(((_, blocker)) => blocker)
}
