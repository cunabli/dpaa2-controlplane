// The frozen-trace scenario twin (dpni-typestate task 5.1, dpni-typestate design D8): the
// create/read-back/primary-MAC walk `dpaa2-verify`'s tests/dpni_replay.rs replays
// against dpaa2_api::families::dpni, board-free. dpni_lifecycle's World carries no
// primary MAC (the runtime slot the Rust family adds beside the immutable cfg,
// dpni-typestate design D1), so this scenario module wraps that world with the MAC field and a
// mac-mutation step, restricting the action set to the create → read-back →
// mac-mutation scenario the twins pin. It reuses dpni_lifecycle's create semantics
// verbatim (envelope guard, dead-option parity, profile derivation) and adds nothing
// to its invariants — the runs are directed, frozen via `pnpm model:freeze-dpni`,
// and each `.expect` is the freeze-time check.
//
// Every directed run's world is one var (`world`), so the frozen ITF is the
// single-var shape tests/dpni_replay.rs decodes (mirroring dprc_lifecycle).
module dpni_scenario {
  import intent_types.* from "../intent/types"
  import dpni.* from "./dpni"
  // dpni_lifecycle's create surface, reused so the scenario never restates a
  // semantics the invariants pin (selective imports: the lifecycle `var world`
  // does not leak into this module's state).
  import dpni_lifecycle.DpniState from "./dpni_lifecycle"
  import dpni_lifecycle.Absent from "./dpni_lifecycle"
  import dpni_lifecycle.Created from "./dpni_lifecycle"
  import dpni_lifecycle.Outcome from "./dpni_lifecycle"
  import dpni_lifecycle.Accepted from "./dpni_lifecycle"
  import dpni_lifecycle.Refused from "./dpni_lifecycle"
  import dpni_lifecycle.RangeViolation from "./dpni_lifecycle"
  import dpni_lifecycle.DeadOptionRefusal from "./dpni_lifecycle"
  import dpni_lifecycle.UnpricedDataplane from "./dpni_lifecycle"
  import dpni_lifecycle.Unrepresentable from "./dpni_lifecycle"
  import dpni_lifecycle.MaxSenders from "./dpni_lifecycle"
  import dpni_lifecycle.NumRxTcs from "./dpni_lifecycle"
  import dpni_lifecycle.inEnvelope from "./dpni_lifecycle"
  import dpni_lifecycle.MC_CLEARED_FLAGS from "./dpni_lifecycle"

  // The primary MAC as six bytes — the Rust runtime slot MacAddr([u8;6])
  // (dpni-typestate design D1). All-zero is the unset MAC (MacAddr::ZERO), the
  // value create lands until a setter writes it.
  type MacBytes = List[int]
  pure val ZERO_MAC: MacBytes = [0, 0, 0, 0, 0, 0]

  // What the last recorded outcome was judged on, so a trace says which input
  // was refused, not only the verdict (bead dpaa2-controlplane-t799.8.7).
  // A refusing create records its input; NoAttempt beside every acceptance.
  type Attempt =
    | NoAttempt
    | CreateDerivedAttempt({ dataplane: Dataplane, interface: InterfaceConstruct })
    | CreateRawAttempt(CreateCfg)
    | CreateUnrepresentableAttempt(Unrepresentable)

  // The scenario world: dpni_lifecycle's create state plus the runtime MAC.
  type World = {
    dpni: DpniState,
    primaryMac: MacBytes,
    lastOutcome: Outcome,
    lastAttempt: Attempt,
  }

  var world: World

  action init = world' = {
    dpni: Absent, primaryMac: ZERO_MAC, lastOutcome: Accepted, lastAttempt: NoAttempt,
  }

  // The managed create face (dpni_lifecycle.createDerivedAt, carrying the MAC).
  action createDerivedAt(dp: Dataplane, ic: InterfaceConstruct): bool = all {
    world.dpni == Absent,
    match deriveProfile(dp, ic) {
      | Derived(p) =>
          world' = world
            .with("dpni", Created(profileCfg(p)))
            .with("lastOutcome", Accepted)
            .with("lastAttempt", NoAttempt)
      | Unpriced =>
          world' = world
            .with("lastOutcome", Refused(UnpricedDataplane))
            .with("lastAttempt", CreateDerivedAttempt({ dataplane: dp, interface: ic }))
    },
  }

  // The bare create face (dpni_lifecycle.createRawAt, carrying the MAC): the shared
  // envelope guard, so refusal semantics never drift from dpni_lifecycle.
  action createRawAt(cfg: CreateCfg): bool = all {
    world.dpni == Absent,
    if (inEnvelope(cfg))
      world' = world
        .with("dpni", Created(cfg))
        .with("lastOutcome", Accepted)
        .with("lastAttempt", NoAttempt)
    else
      world' = world
        .with("lastOutcome", Refused(RangeViolation))
        .with("lastAttempt", CreateRawAttempt(cfg)),
  }

  // A create carrying a dead option / num_rx_tcs: refused by name, nothing created.
  action createUnrepresentableAt(u: Unrepresentable): bool = all {
    world.dpni == Absent,
    world' = world
      .with("lastOutcome", Refused(DeadOptionRefusal(u)))
      .with("lastAttempt", CreateUnrepresentableAttempt(u)),
  }

  // The one runtime mutation in today's create contract (dpni-typestate design D1): the primary
  // MAC moves, the immutable create block is untouched.
  action setPrimaryMacTo(mac: MacBytes): bool = all {
    world.dpni != Absent,
    world' = world
      .with("primaryMac", mac)
      .with("lastOutcome", Accepted)
      .with("lastAttempt", NoAttempt),
  }

  // A non-zero primary MAC for the mutation walk (locally administered, last octet 7).
  pure val SAMPLE_MAC: MacBytes = [2, 0, 0, 0, 0, 7]

  // ---- directed twins (one per task-5.1 deliverable) ----

  // PMD-profile create + read-back: a userspace-poll physical port lands the PMD
  // block, 16q/16tc; the observation is the read-back.
  run scenarioPmdCreateReadbackTest =
    init
      .then(createDerivedAt(UserspacePoll, PhysicalPort))
      .expect(and {
        world.lastOutcome == Accepted,
        world.dpni == Created(profileCfg(ProfilePmd)),
        world.primaryMac == ZERO_MAC,
      })

  // kernel-profile create + read-back: a kernel-netlink injection pair lands the
  // kernel block, 1q/1tc.
  run scenarioKernelCreateReadbackTest =
    init
      .then(createDerivedAt(KernelNetlink, InjectionPair))
      .expect(and {
        world.lastOutcome == Accepted,
        world.dpni == Created(profileCfg(ProfileKernel)),
      })

  // envelope refusal: num_queues 33 (> 32) is refused RangeViolation, nothing created.
  run scenarioEnvelopeRefusedTest =
    init
      .then(createRawAt(profileCfg(ProfilePmd).with("numQueues", 33)))
      .expect(and {
        world.lastOutcome == Refused(RangeViolation),
        world.dpni == Absent,
      })

  // dead-option refusal: create-time --max-senders is refused, named, nothing created.
  run scenarioDeadOptionRefusedTest =
    init
      .then(createUnrepresentableAt(MaxSenders))
      .expect(and {
        world.lastOutcome == Refused(DeadOptionRefusal(MaxSenders)),
        world.dpni == Absent,
      })

  // num_rx_tcs refusal: the never-settable field shares the parity class.
  run scenarioNumRxTcsRefusedTest =
    init
      .then(createUnrepresentableAt(NumRxTcs))
      .expect(and {
        world.lastOutcome == Refused(DeadOptionRefusal(NumRxTcs)),
        world.dpni == Absent,
      })

  // write-only dist_key_size: a PMD block with dist_key_size 56 is created; the
  // read-back (observation) drops dist_key_size, so it equals the plain PMD
  // observation — the write-only law the replay checks (dpni-typestate design D4).
  run scenarioWriteOnlyDistKeySizeTest =
    init
      .then(createRawAt(profileCfg(ProfilePmd).with("distKeySize", 56)))
      .expect(and {
        world.lastOutcome == Accepted,
        match world.dpni {
          | Created(cfg) => cfg.distKeySize == 56
          | Absent => false
        },
      })

  // primary-MAC mutation: create the PMD dpni, then set the primary MAC; the
  // create block is untouched, only the runtime MAC moves (dpni-typestate design D1).
  run scenarioPrimaryMacMutationTest =
    init
      .then(createDerivedAt(UserspacePoll, PhysicalPort))
      .then(setPrimaryMacTo(SAMPLE_MAC))
      .expect(and {
        world.lastOutcome == Accepted,
        world.dpni == Created(profileCfg(ProfilePmd)),
        world.primaryMac == SAMPLE_MAC,
      })

  // A PMD block augmented with the MC-cleared bits (SHARED_CONGESTION flag + raw
  // 0x4000 HAS_REPLICATION escape, MC_CLEARED_FLAGS): the create keeps them
  // verbatim, the read-back strips both (dpni-hardening bead B; V-DPNI-7/9 rev 2).
  pure val PMD_WITH_MC_CLEARED: CreateCfg =
    profileCfg(ProfilePmd).with("options",
      { flags: PMD_PROFILE.flags.union(MC_CLEARED_FLAGS.flags),
        escapes: PMD_PROFILE.escapes.union(MC_CLEARED_FLAGS.escapes) })

  // McClearedFlags create/read-back: the augmented block is created carrying both
  // cleared bits, so the replay decodes HAS_REPLICATION and checks the observation
  // strips them (dpni-hardening bead B).
  run scenarioMcClearedCreateReadbackTest =
    init
      .then(createRawAt(PMD_WITH_MC_CLEARED))
      .expect(and {
        world.lastOutcome == Accepted,
        match world.dpni {
          | Created(cfg) => and {
              cfg.options.flags.contains(SharedCongestion),
              cfg.options.escapes.contains(HasReplication),
            }
          | Absent => false
        },
      })

  // Unpriced refusal: a UserspaceEvent dataplane derives no dpni profile, so the
  // create is refused UnpricedDataplane and nothing is created (ADR-0012; bead B).
  run scenarioUnpricedRefusedTest =
    init
      .then(createDerivedAt(UserspaceEvent, Loopback))
      .expect(and {
        world.lastOutcome == Refused(UnpricedDataplane),
        world.dpni == Absent,
      })
}
