// dpsw family parameters (dpsw.md, Tier B). Kernel-only consumer:
// dpaa2-switch binds; DPDK discards dpsw (DPSW-I6). In the
// reset-on-bind class — binding additionally dismantles MC-default
// state (DPSW-I4, breaking).
//
// The dpsw_lifecycle module (dpsw_lifecycle.qnt) grows the stub into the ADR-0019 P1
// phase-machine shape with the reset facet (dpsw-typestate design D1),
// on the models/families/dpni.qnt reference idiom: the twelve-field
// immutable create block, the kernel-bindability predicate as a
// construction law (DPSW-I1), the ls-addsw vendor shape as a refusal
// (DPSW-I2), the probe as a pool consumer with a silent defer face
// (DPSW-I9), the reset facet as a visible parameter (DPSW-I4), and the
// observable-signature census (dpseci-typestate design D9, DPSW-I7).
//
// Named invariants (modeled; dispositions in models/COVERAGE.md):
//   DPSW-I1 dpsw_lifecycle BindableByConstruction + createBindableAcceptedTest;
//   DPSW-I2 dpsw_lifecycle vendorRecipeRefusedTest;
//   DPSW-I3 main.qnt DPSW_I3Test; DPSW-I4 main.qnt DPSW_I4Test
//     + dpsw_lifecycle BoundImpliesResetFacet/resetFacetTotalTest (the facet);
//   DPSW-I5 core/invariants.qnt LAW4_twoIdSpaces (DPBP_I5Test witness);
//   DPSW-I7 dpsw_lifecycle judgeCensus (census-only convergence);
//   DPSW-I9 dpsw_lifecycle probeBindAt defer face + censusCompetitorDefersTest.
// Apalache-marked subset (dpsw-typestate task 1.3): DPSW-I5 (LAW4_twoIdSpaces,
// main); DPSW-I1/I2/I4/I9 as dpsw_lifecycle state invariants and DPSW-I7 + the
// classify refusal mapping as constant pure laws (see dpsw_lifecycle.qnt);
// DPSW-I10 as a main.qnt port-bound state invariant.
module dpsw {
  import types.* from "../core/types"

  pure val dpswParams: FamilyParams = {
    creatable: true,
    placement: AnyContainer,
    singleton: false,
    pooled: false,
    resetOnBind: true,            // DPSW-I4, breaking
    hasKernelDriver: true,        // dpaa2-switch (kernel-only, DPSW-I6)
    // Board-anchored 2026-08-23 (V-DPSW-1), with a condition: only a
    // create in the configuration the driver accepts binds. It refuses
    // a dpsw whose control interface is off or whose flooding or
    // broadcast domain is not per FDB, which is exactly what restool's
    // defaults produce (dpaa2-switch.h, supports_cpu_traffic). The
    // refusal is logged, not silent.
    hotBindAvailable: true,
    // Switch ports address as dpsw.N.M (§2); the port count is
    // create-config — fixed to 2 at model scope, refine per-scenario.
    endpointPorts: 2,
    createTriggersRescan: false,
    draw: { dpmcp: 1, dpbp: 1, dpcon: 0 },  // §3 census: dpbp for ctrl-if; dpio borrowed
  }
}
