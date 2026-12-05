// dpseci family parameters (dpseci.md). Created-then-bound: dpaa2_caam
// or VFIO/PMD binds. Not in the reset-on-bind class; unbind-side resets
// are version-gated instead (≤ 5.3 leaves armed state behind,
// DPSECI-I5) — the core's unbind transform already models "no
// guarantee".
//
// The dpseci_lifecycle module (dpseci_lifecycle.qnt) grows the stub into the ADR-0019 P2
// configured-object shape, on the models/families/dpni.qnt reference idiom
// (closed opt enum + raw escape + OptionMask + CreateCfg, then the
// restool refusal surface, create/destroy machine, and directed runs).
// dpseci is simpler than dpni: no profile/derivation table lives in the
// model (priorities and option derivation are a Rust-phase concern,
// dpseci-typestate design D3/D4), and the surface carries no mutating verb
// at all, so cfg immutability (DPSECI-I1) holds by construction. Unlike
// dpni — whose option surface lives in `module dpni` because
// intent/derive.qnt imports it — dpseci's create-surface types sit in
// `dpseci_lifecycle`: no external module consumes them, and the generic
// names (CreateCfg, OptionMask, RawEscape, MC_VOCABULARY, HasOpr) would
// collide with dpni's in `params.qnt`, which imports every family with `.*`.
// `module dpseci` therefore stays the thin params face the corpus imports.
//
// Named invariants (modeled; dispositions in models/COVERAGE.md):
//   DPSECI-I1 dpseci_lifecycle CfgImmutable (create-time values persist;
//     no mutating verb exists on the family surface);
//   DPSECI-I4 dpseci_lifecycle CongestionBirthCapability (the congestion
//     backstop exists iff HAS_CG was set at create, fixed for life);
//   DPSECI-I9 dpseci SEC_COUNTERS_BLOCK_GLOBAL (block-global counter law,
//     per-object attribution structurally impossible — a comment-anchored
//     law, not a state machine);
//   DPSECI-I5 main.qnt DPSECI_I5Test; DPSECI-I7 structural (LAW 5);
//   DPSECI-I8 main.qnt DPSECI_I8Test.
// Apalache-marked subset: none.
module dpseci {
  import types.* from "../core/types"

  // The queue-pair ceiling of one dpseci device: a single object carries at
  // most 16 Tx/Rx queue pairs, so a crypto block demanding more flows than
  // this cannot be realized by one device (intent/refuse.qnt refuses it; the
  // remedy is splitting the demand across blocks). Verified in the NXP trees:
  //   DPSECI_MAX_QUEUE_NUM == 16 —
  //   .build/src/linux/drivers/crypto/caam/dpseci.h:25 (kernel),
  //   .build/src/dpdk/drivers/crypto/dpaa2_sec/mc/fsl_dpseci.h:25 (DPDK MC).
  pure val DPSECI_MAX_QUEUE_NUM: int = 16

  pure val dpseciParams: FamilyParams = {
    creatable: true,
    placement: AnyContainer,
    singleton: false,
    pooled: false,
    resetOnBind: false,
    hasKernelDriver: true,        // dpaa2_caam (§3)
    hotBindAvailable: false,      // crypto names claimed for the boot
    endpointPorts: 0,             // no endpoint surface (§2)
    createTriggersRescan: false,
    draw: { dpmcp: 1, dpbp: 0, dpcon: 0 },  // §3 census; dpio borrowed
  }

  // DPSECI-I9 (baseline "MC API notes"): dpseci_get_sec_counters returns seven
  // u64 counters that are global to the SEC block, not per-dpseci — two
  // dpsecis (the board's exact layout) read the same set. Per-object counter
  // attribution is structurally impossible, so the model offers no per-object
  // counter observable at all; the law is that absence, recorded as a
  // comment-anchored constant rather than a state machine.
  pure val SEC_COUNTERS_BLOCK_GLOBAL: bool = true
}
