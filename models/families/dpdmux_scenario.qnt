// The three refused dpdmux edge connects over the core machine, each announcing
// the connect it tries and why it is refused (bead dpaa2-controlplane-t799.8.8),
// the way link_lifecycle's connectAlreadyConnectedRefusedTest does. The runs
// moved here from main.qnt so the core machine gains no variable; their traces
// are frozen under traces/families/dpdmux/edges/ (dpdmux-typestate task 8.1).
//
// These runs judge edges only. The core machine carries no demux config or
// label, so the runs fix none; config and drift are judged in dpdmux_lifecycle
// (bead dpaa2-controlplane-t799.9).
//
//   pnpm exec quint test models/families/dpdmux_scenario.qnt --main=dpdmux_scenario
//
//   pnpm model:verify:dpdmux
//
// Named invariants: BLOCKERS_EXACT, checked in each announce guard and by
// Apalache from initEdges and stepEdges; not a stateInvariants conjunct.
module dpdmux_scenario {
  import types.* from "../core/types"
  import connect.* from "../core/connect"
  import params.* from "./params"

  // DPC-born dpmacs of the reference environment, as main.qnt boots them.
  pure val REF_DPMACS: Set[int] = Set(3, 4, 5, 6, 7, 8, 9, 10, 17)

  import machine(
    PARAMS = ALL_PARAMS,
    BOOT_DPMACS = REF_DPMACS
  ).* from "../core/machine"

  // The attempt a run announces just before a refused step, so the trace
  // records what the refused step tried and why. Every other step clears it.
  type Attempt =
    | NoAttempt
    | ConnectAttempt({ left: Endpoint, right: Endpoint, because: Set[ConnectBlocker] })

  var lastAttempt: Attempt

  pure val dpni0: ObjId = { fam: Dpni, num: 0 }
  pure val dpdmux0: ObjId = { fam: Dpdmux, num: 0 }
  pure def ep(o: ObjId): Endpoint = { obj: o, port: 0 }
  pure val mac8: ObjId = { fam: Dpmac, num: 8 }
  pure val mac9: ObjId = { fam: Dpmac, num: 9 }

  // A core machine step that clears the announced attempt.
  action cleared(coreStep: bool): bool = all { coreStep, lastAttempt' = NoAttempt }

  action initEdges = cleared(init)
  action stepEdges = cleared(step)

  // A connect is admitted exactly when connectBlockers names no blocker, for
  // every pair of the machine's candidate endpoints, so a claim cannot drift.
  val BLOCKERS_EXACT: bool =
    candidateEndpoints.forall(a => candidateEndpoints.forall(b =>
      canConnect(s, ALL_PARAMS, a, b) == (connectBlockers(s, ALL_PARAMS, a, b) == Set())))

  // Records the attempted connect and why it is refused, and leaves the machine
  // unchanged. It fires only when the claim is exactly what connectBlockers computes.
  action announceConnect(left: Endpoint, right: Endpoint, because: Set[ConnectBlocker]): bool = all {
    because != Set(),
    BLOCKERS_EXACT,
    connectBlockers(s, ALL_PARAMS, left, right) == because,
    s' = s,
    lastVerbs' = lastVerbs,
    lastAttempt' = ConnectAttempt({ left: left, right: right, because: because }),
  }

  // DPDMUX-I8: only interface 0 faces a dpmac, so a downlink port is refused.
  run DPDMUX_I8NonZeroUplinkTest =
    initEdges
      .then(cleared(createObjectAt(Dpdmux, dprc1)))
      .then(announceConnect({ obj: dpdmux0, port: 1 }, ep(mac8), Set(PortsIllegal)))
      .then(cleared(connectEdgeAt({ obj: dpdmux0, port: 1 }, ep(mac8))).fail())

  // DPDMUX-I8 / V-DPDMUX-2: a dpni is refused on the uplink — pinned 10.39
  // accepts it there and cannot undo it (connect.legalPorts, ADR-0009).
  run DPDMUX_I8DpniUplinkRefusedTest =
    initEdges
      .then(cleared(createObjectAt(Dpni, dprc1)))
      .then(cleared(createObjectAt(Dpdmux, dprc1)))
      .then(announceConnect(ep(dpni0), { obj: dpdmux0, port: 0 }, Set(PortsIllegal)))
      .then(cleared(connectEdgeAt(ep(dpni0), { obj: dpdmux0, port: 0 })).fail())

  // The uplink held by another dpmac refuses a second one on interface 0
  // (cardinality; plan/dpdmux.rs MuxRefusal::UplinkHeld, dpdmux-typestate task 8.1).
  run DPDMUX_UplinkHeldRefusedTest =
    initEdges
      .then(cleared(createObjectAt(Dpdmux, dprc1)))
      .then(cleared(connectEdgeAt({ obj: dpdmux0, port: 0 }, ep(mac8))))
      .then(announceConnect({ obj: dpdmux0, port: 0 }, ep(mac9), Set(LeftEndConnected)))
      .then(cleared(connectEdgeAt({ obj: dpdmux0, port: 0 }, ep(mac9))).fail())
}
