// dpio family parameters (dpio.md). NOT pooled — there is no
// FSL_MC_POOL_DPIO (DPIO-I1); the kernel binds each dpio to the dpio
// driver as a per-CPU shared service, and DPDK claims them exclusively
// per thread. The dpio driver itself draws a dpmcp at probe — the
// dpio→dpmcp ordering edge inside the pool-companion phase (§4).
//
// dpio is unpooled, so it owns its own stateful machine `dpio_lifecycle` (dpio_lifecycle.qnt)
// rather than instantiating the pooled pool_lifecycle substrate — it reuses the
// shared core transforms (create_allocate/lifecycle) for the dpmcp it draws at
// probe, re-deriving nothing (pool-objects design D7 as amended, ADR-0019).
//
// Named invariants (modeled; dispositions in models/COVERAGE.md):
//   DPIO-I1 core/invariants.qnt DPIO_I1 + main.qnt DPMCP_I1Test
//     + dpio_lifecycle probeDrawTest (the probe-time dpmcp draw);
//   DPIO-I2 dpio_lifecycle DPIO_I2_seatBound + seatBoundRefusedTest
//     (regime-typed seat arithmetic; docs/baseline/dpio.md "Lifecycle ordering
//     and dependencies");
//   DPIO-I3 dpio_lifecycle DPIO_I3_modeDead + noChannelReportsPrioritiesTest
//     (Breaking: notification capability from reported num_priorities, the
//     channel_mode attribute dead in the kernel; docs/baseline/dpio.md
//     "Kernel-side behavior");
//   DPIO-I4 structural (state carries no dpio-to-CPU pairing).
// Apalache-marked subset: DPIO-I1 (core); DPIO-I2, DPIO-I3 (dpio_lifecycle
// stateInvariants).
module dpio {
  import types.* from "../core/types"

  pure val dpioParams: FamilyParams = {
    creatable: true,
    placement: AnyContainer,
    singleton: false,
    pooled: false,                // regime-typed, never pooled (DPIO-I1/I2)
    resetOnBind: false,
    hasKernelDriver: true,
    hotBindAvailable: false,      // every per-CPU seat taken at boot
    endpointPorts: 0,             // no endpoint surface (§2)
    createTriggersRescan: false,
    draw: { dpmcp: 1, dpbp: 0, dpcon: 0 },  // the forgotten draw (§3 census)
  }

  // Seat-regime vocabulary (dpio.md "Option inventory"/"Lifecycle ordering").
  // dpio is seat-typed, not pooled (DPIO-I1): the pool_lifecycle machine counts
  // dpios by regime, never as one pool (DPIO-I2). channel_mode is a create field
  // the kernel later ignores (DPIO-I3, Breaking).
  type ChannelMode = LocalChannel | NoChannel   // DPIO_LOCAL_CHANNEL | DPIO_NO_CHANNEL
  type SeatRegime = KernelSeat | DpdkSeat        // per-CPU service | per-thread exclusive

  // The finite draw alphabets, hosted here so every constructor has a value use
  // outside the pattern machine's main module — the QNT404 flattener rule the
  // verify rung needs (families/params.qnt header; companions.qnt REF_* precedent).
  pure val CHANNEL_MODES: Set[ChannelMode] = Set(LocalChannel, NoChannel)
  pure val SEAT_REGIMES: Set[SeatRegime] = Set(KernelSeat, DpdkSeat)

  // dpio is grow-only (pool-objects design D4/D10; ADR-0008 §4 race): a seat cannot be torn
  // down live, so a surplus is NOT destroyed — it renders as a typed reboot-required residue,
  // observed vs required stated, never a silent carve-out. RebootRequired names the
  // reconciliation path (a reboot rebinds the seats, ADR-0003 §7 recovery); Converged when the
  // observed seat count already meets the required one.
  type SeatResidue = { regime: SeatRegime, observed: int, required: int }
  type SeatDisposition = Converged | RebootRequired(SeatResidue)
}
