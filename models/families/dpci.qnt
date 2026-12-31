// dpci family parameters (dpci.md, Tier C). Created + dprc connect; no
// kernel driver — userspace/DPDK consumers only, so a restool-only dpci
// is created-but-never-enabled and may never leave link-down (DPCI-I5).
// Its Tx priority capacity is the peer's count, not its own (DPCI-I1,
// asymmetry), so a pair is connected only when both ends carry one count
// (pairPrioritiesAgree below).
//
// Named invariants (modeled; dispositions in models/COVERAGE.md):
//   DPCI-I1 core/connect.qnt legalPair + main.qnt DPCI_I1Test/DPCI_I1CrossFamilyTest,
//     its priority half families/dpci.qnt pairPrioritiesAgree + main.qnt
//     DPCI_I1PrioritiesAgreeTest;
//   DPCI-I2 structural (no dpci options state);
//   DPCI-I3 main.qnt DPCI_I3Test + families/dpci.qnt createTriggersRescan=false;
//   DPCI-I5 main.qnt DPCI_I5Test.
// Apalache-marked subset: none.
module dpci {
  import types.* from "../core/types"

  pure val dpciParams: FamilyParams = {
    creatable: true,
    placement: AnyContainer,
    singleton: false,
    pooled: false,
    resetOnBind: false,
    hasKernelDriver: false,       // no kernel driver (§3)
    hotBindAvailable: false,      // driver-less
    endpointPorts: 1,             // dpci↔dpci, the only same-family-only edge (§2)
    createTriggersRescan: false,  // dpci creates trigger no rescan (DPCI-I3)
    draw: { dpmcp: 0, dpbp: 0, dpcon: 0 },
  }

  // DPCI-I1 priority half — the two ends of a dpci pair carry the same
  // priority count. An end's Tx capacity is its peer's count, and after a
  // connect of a 1- and a 2-priority end each end reads its own count as the
  // peer's, so the effective count cannot be read back (dpci.md unknown 5).
  // The board accepts such a connect; the library refuses it before any act
  // (object-mutations task 3.5.1). CoreState carries no per-object cfg, so
  // canConnect cannot evaluate it: named here as the law over the two
  // created counts, the seam a per-instance num_priorities plugs into.
  pure def pairPrioritiesAgree(a: int, b: int): bool = a == b
}
