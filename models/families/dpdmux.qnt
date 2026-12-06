// dpdmux family parameters (dpdmux.md, Tier B). Staging dpaa2-evb
// binds, or DPDK claims via VFIO. In the reset-on-bind class
// (DPDMUX-I3, breaking) — uniquely, a prior owner may store skip-reset
// policy (set_resetable) that a later reset honors: carried as mutable
// state in the dpdmux_lifecycle reset facet (dpdmux_lifecycle.qnt), not a parameter here.
//
// The dpdmux_lifecycle module (dpdmux_lifecycle.qnt) grows the stub into the created-
// configured demux (dpdmux-typestate task 2.1 and design D2/D5/D6/D8): the
// steering-owner matrix as type law (DPDMUX-I1), create ≠ manage
// (DPDMUX-I2), the immutable cfg with default_if the sole mutable field
// (DPDMUX-I4), the ls-addmux vendor shape as a refusal (DPDMUX-I6), the
// observable-signature census with read-back-only convergence
// (DPDMUX-I7), and the resetable skip-mask as carried mutable state behind
// a conservative facet parameter (DPDMUX-I3).
//
// Named invariants (modeled; dispositions in models/COVERAGE.md):
//   DPDMUX-I1 dpdmux_lifecycle SteeringOwnerOperatesMethod + MatrixLaw;
//   DPDMUX-I2 dpdmux_lifecycle RestoolNeverOperates;
//   DPDMUX-I3 main.qnt DPDMUX_I3Test (reset core: object attributes only)
//     + dpdmux_lifecycle BindNeverKnownClean (the skip-mask facet: rule
//     table only);
//   DPDMUX-I4 dpdmux_lifecycle CfgImmutableButDefaultIf + DriftVerdictMapping;
//   DPDMUX-I5 main.qnt DPDMUX_I5Test;
//   DPDMUX-I6 dpdmux_lifecycle VendorRecipeUnrepresentable + vendorRecipeRefusedTest;
//   DPDMUX-I7 dpdmux_lifecycle BeliefFromReadBackOnly + judgeCensus;
//   DPDMUX-I8 core/connect.qnt legalPorts + main.qnt DPDMUX_I8Test
//     + families/dpdmux_scenario.qnt DPDMUX_I8NonZeroUplinkTest/DPDMUX_I8DpniUplinkRefusedTest;
//   V-DPDMUX-2 downlink teardown core/connect.qnt edgeDestroyOnly (machine.qnt
//     disconnectEdgeAt) + main.qnt DPDMUX_V2DownlinkDisconnectRefusedTest
//     /DPDMUX_V2DownlinkDestroyTeardownTest;
//   V-DPDMUX-3 rev 1 uplink teardown core/connect.qnt edgeDemandsSeveredWitness
//     + main.qnt DPDMUX_V3UplinkDisconnectCleanTest.
// Apalache-marked subset (dpdmux-typestate task 2.4): DPDMUX-I8 edge legality
//   via core/invariants.qnt DPNI_I9 (legalPorts on every connection, main);
//   and the dpdmux_lifecycle stateInvariants conjunction (its own header).
module dpdmux {
  import types.* from "../core/types"

  pure val dpdmuxParams: FamilyParams = {
    creatable: true,
    placement: AnyContainer,
    singleton: false,
    pooled: false,
    resetOnBind: true,            // DPDMUX-I3, breaking
    hasKernelDriver: true,        // staging dpaa2-evb (§3)
    // Board-anchored 2026-08-23 (V-DPDMUX-1). The evb driver is
    // compiled into the reference kernel and gates its probe on the
    // object's API version alone — no configuration to get right,
    // unlike dpsw.
    hotBindAvailable: true,
    // dpdmux.N.M (§2): port 0 is the uplink (dpmac-only since MC 10.37,
    // enforced in core connect.legalPorts); 1 downlink at model scope.
    endpointPorts: 2,
    createTriggersRescan: false,
    draw: { dpmcp: 1, dpbp: 0, dpcon: 0 },  // §3 census
  }
}
