// The dpni create-option surface as a sum-typed state machine — the
// isomorphic twin (ADR-0002 §3, quint-is-the-spec) of the Rust typestates
// this change grows (dpni-typestate design D8, model first). Authored model-first;
// sums/payloads are what the Rust encoding must mirror. Everything below
// traces to docs/baseline/dpni.md — the twelve live options and their
// ranges from "Option inventory: used vs available", the flag vocabulary
// and the raw escape from the same section, the two profiles from its
// production-profiles list, the dead options and num_rx_tcs from its
// "Dead options"/"Never settable" notes, and the observation asymmetry
// from "Attribute mutability".
//
// The pure option surface (types, profiles, deriveProfile) lives in `module
// dpni` above so the intent compiler can import it (intent/derive.qnt); this
// lifecycle module imports it and adds the stateful create/destroy machine.
//
// Named invariants (dispositions in models/COVERAGE.md "dpni create-surface
// invariants"):
//   CreateRangeRefusal  no accepted create sits outside the restool envelope;
//   ProfileTotality     every (Dataplane, interface construct) maps to exactly
//                       one of the two board-verified option sets (dpni-typestate design D3);
//   DeadOptionParity    the eleven dead options and num_rx_tcs never ride an
//                       accepted create (unrepresentable by construct, dpni-typestate design D2);
//   WriteOnlyDistKeySize dist_key_size participates in create, never in
//                       observation (dpni-typestate design D4; DPNI-I12);
//   McClearedFlags      observation is invariant under the bits the MC silently
//                       clears — SHARED_CONGESTION and raw 0x4000 (V-DPNI-7/9);
//   SizingCoupledToFlags without CUSTOM_CG num_cgs observes 1, without HAS_OPR
//                       num_opr observes 0 (V-DPNI-8).
// Apalache-marked subset: the stateInvariants conjunction — all six
// (create-range and dead-parity are state-expressible over world; totality,
// write-only, cleared-flags and sizing-coupling are finite-quantified
// constants), per the DoD model gate.
module dpni_lifecycle {
  import intent_types.* from "../intent/types"
  import dpni.* from "./dpni"

  // A field is in the restool envelope when it is either 0 (the option omitted,
  // so the MC applies its own default — baseline "Option inventory": an omitted
  // flag sends literal 0) or an explicit value inside the restool range.
  pure def inRange(v: int, hi: int): bool = v == 0 or (v >= 1 and v <= hi)

  // No accepted create sits outside the verified restool envelope (baseline
  // "Option inventory" ranges; the tightest verified bounds, dpni-typestate design D2).
  pure def inEnvelope(cfg: CreateCfg): bool = and {
    inRange(cfg.numQueues, NUM_QUEUES_HI),
    inRange(cfg.numTcs, 16),
    inRange(cfg.macFilterEntries, 80),
    inRange(cfg.vlanFilterEntries, 16),
    inRange(cfg.qosEntries, 64),
    inRange(cfg.fsEntries, 1024),
    inRange(cfg.numCgs, 128),
    inRange(cfg.distKeySize, 56),
    inRange(cfg.numCeetmCh, 32),
    inRange(cfg.numOpr, 128),
    cfg.options.flags.subseteq(MC_VOCABULARY),
  }

  // The observation surface (baseline "Attribute mutability", read-back
  // asymmetry): dpni_attr omits dist_key_size, so it can never be read back and
  // is write-only (dpni-typestate design D4). The model observation mirrors that omission — it
  // carries no distKeySize field, so the reconciler cannot claim drift on it.
  type Observation = {
    options: OptionMask,
    numQueues: int, numTcs: int,
    macFilterEntries: int, vlanFilterEntries: int,
    qosEntries: int, fsEntries: int,
    numCgs: int, numCeetmCh: int, numOpr: int,
  }

  // The bits the MC silently clears on a bare create (board-verified V-DPNI-7 rev 2
  // + V-DPNI-9 rev 2, 2026-09-19): SHARED_CONGESTION (0x8, a named flag) and the
  // raw 0x4000 HAS_REPLICATION escape. The create is accepted rc=0 with no refusal,
  // yet the bits are absent from the dpni_attr.options read-back — so observation
  // must strip them, not echo them.
  pure val MC_CLEARED_FLAGS: OptionMask =
    { flags: Set(SharedCongestion), escapes: Set(HasReplication) }

  pure def clearMcBits(m: OptionMask): OptionMask = {
    flags: m.flags.exclude(MC_CLEARED_FLAGS.flags),
    escapes: m.escapes.exclude(MC_CLEARED_FLAGS.escapes),
  }

  // An unset (0) request reads back the MC's own default — the fill shape num_opr
  // already models under HAS_OPR, but ungated. Three fields carry it: mac_filter_entries
  // 16, fs_entries 64, num_ceetm_ch 1 (board probe 2026-09-25, MC 10.39 restool v2.4;
  // baseline dpni.md --mac-filter-entries/--fs-entries/--num-channels, V-READBACK-1).
  pure def fillUnset(v: int, dflt: int): int = if (v == 0) dflt else v

  // Observation predicts the board read-back, not the request (board-verified
  // V-DPNI-5/7/8/9, 2026-09-19): the cleared bits are stripped, num_cgs is honored
  // only under CUSTOM_CG (else the MC forces 1), num_opr is observed only under
  // HAS_OPR (else 0; under HAS_OPR an unset request fills the MC default 8, V-DPNI-5),
  // and the three ungated fields fill their MC default when unset (board probe
  // 2026-09-25) — modelling the fill keeps a bare block off the pool-objects design D12 loop.
  pure def observe(cfg: CreateCfg): Observation = {
    options: clearMcBits(cfg.options),
    numQueues: cfg.numQueues, numTcs: cfg.numTcs,
    macFilterEntries: fillUnset(cfg.macFilterEntries, 16),
    vlanFilterEntries: cfg.vlanFilterEntries,
    qosEntries: cfg.qosEntries, fsEntries: fillUnset(cfg.fsEntries, 64),
    numCgs: if (cfg.options.flags.contains(CustomCg)) cfg.numCgs else 1,
    numCeetmCh: fillUnset(cfg.numCeetmCh, 1),
    numOpr: if (cfg.options.flags.contains(HasOpr))
              (if (cfg.numOpr == 0) 8 else cfg.numOpr) else 0,
  }

  // ---- the unrepresentable options (dpni-typestate design D2; baseline dead/never-settable) ----

  // The eleven dead options — create-time --mac-addr and the ten v9-era --max-*
  // flags (baseline "Dead options") — plus num_rx_tcs, wired into the MC command
  // but writable by no restool option (baseline "Never settable"). num_rx_tcs is a
  // read-only echo of num_tcs on the board: 8 on the 16-TC PMD create (V-DPNI-5)
  // and 1 on the 1q/1tc kernel create (V-DPNI-6), 2026-09-19 — never settable, so
  // it stays in this parity class. None has a field in CreateCfg: they are
  // unrepresentable by construct. The enumeration exists so a refusal names each
  // one and the dpni-typestate design-D11 parity rows stay two-sided (dpni-typestate
  // design D2, the vocabulary-v2 parity precedent).
  type Unrepresentable =
    | MacAddrCreate
    | MaxSenders
    | MaxTcs
    | MaxDistPerTc
    | MaxFsEntriesPerTc
    | MaxUnicastFilters
    | MaxMulticastFilters
    | MaxVlanFilters
    | MaxQosEntries
    | MaxQosKeySize
    | MaxDistKeySize
    | NumRxTcs

  pure val DEAD_OPTIONS: Set[Unrepresentable] =
    Set(MacAddrCreate, MaxSenders, MaxTcs, MaxDistPerTc, MaxFsEntriesPerTc,
        MaxUnicastFilters, MaxMulticastFilters, MaxVlanFilters, MaxQosEntries,
        MaxQosKeySize, MaxDistKeySize)

  pure val UNREPRESENTABLE: Set[Unrepresentable] =
    DEAD_OPTIONS.union(Set(NumRxTcs))

  // ---- outcomes ----

  type Refusal =
    | RangeViolation                     // a cfg field outside the restool envelope
    | DeadOptionRefusal(Unrepresentable) // a dead option / num_rx_tcs requested
    | UnpricedDataplane                  // UserspaceEvent has no dpni profile (ADR-0012)

  type Outcome = Accepted | Refused(Refusal)

  pure def isDeadRefusal(o: Outcome): bool =
    match o {
      | Accepted => false
      | Refused(r) => match r { | DeadOptionRefusal(_) => true | _ => false }
    }

  // ---- state ----

  type DpniState = Absent | Created(CreateCfg)

  type World = {
    dpni: DpniState,
    lastOutcome: Outcome,
  }

  var world: World

  action init = world' = { dpni: Absent, lastOutcome: Accepted }

  // ---- transitions ----

  // The managed create face: the compiler derives the whole block from
  // (Dataplane, construct), carrying no operator-supplied option (dpni-typestate design D3).
  // A priced consumer lands its profile's create block (always in-envelope by
  // construction); UserspaceEvent is refused unpriced.
  action createDerivedAt(dp: Dataplane, ic: InterfaceConstruct): bool = all {
    world.dpni == Absent,
    match deriveProfile(dp, ic) {
      | Derived(p) =>
          world' = world
            .with("dpni", Created(profileCfg(p)))
            .with("lastOutcome", Accepted)
      | Unpriced =>
          world' = world.with("lastOutcome", Refused(UnpricedDataplane))
    },
  }

  // The bare create face (a caller handing a raw cfg): accepted only inside the
  // verified envelope, else refused RangeViolation with nothing created. The two
  // faces share this envelope guard so the refusal semantics never drift.
  action createRawAt(cfg: CreateCfg): bool = all {
    world.dpni == Absent,
    if (inEnvelope(cfg))
      world' = world
        .with("dpni", Created(cfg))
        .with("lastOutcome", Accepted)
    else
      world' = world.with("lastOutcome", Refused(RangeViolation)),
  }

  // A create carrying a dead option or num_rx_tcs: unrepresentable by construct,
  // so it can only be refused, and it names which one. Nothing is created.
  action createUnrepresentableAt(u: Unrepresentable): bool = all {
    world.dpni == Absent,
    world' = world.with("lastOutcome", Refused(DeadOptionRefusal(u))),
  }

  // destroy + re-create is the only resize path (baseline "Attribute
  // mutability", LAW 1): every cfg field is immutable, so drift is destroy, not
  // repair. Modeled so the machine can cycle under random simulation.
  action destroy: bool = all {
    world.dpni != Absent,
    world' = world.with("dpni", Absent).with("lastOutcome", Accepted),
  }

  action stutter: bool = world' = world

  // ---- nondet wrappers ----

  pure val CFG_DRAWS: Set[CreateCfg] = Set(
    profileCfg(ProfilePmd),
    profileCfg(ProfileKernel),
    profileCfg(ProfilePmd).with("numQueues", 33),  // out of envelope (>32)
  )

  action doCreateDerived = {
    nondet dp = DATAPLANE_DRAWS.oneOf()
    nondet ic = CONSTRUCTS.oneOf()
    createDerivedAt(dp, ic)
  }
  action doCreateRaw = { nondet cfg = CFG_DRAWS.oneOf() createRawAt(cfg) }
  action doCreateUnrepresentable = {
    nondet u = UNREPRESENTABLE.oneOf()
    createUnrepresentableAt(u)
  }

  action step = any {
    doCreateDerived,
    doCreateRaw,
    doCreateUnrepresentable,
    destroy,
    stutter,
  }

  // ---- named invariants (dispositions in models/COVERAGE.md) ----

  // CreateRangeRefusal — no accepted create sits outside the verified restool
  // envelope: an existing object's create block is always in-envelope (baseline
  // "Option inventory"; dpni-typestate design D2).
  val CreateRangeRefusal: bool =
    match world.dpni {
      | Created(cfg) => inEnvelope(cfg)
      | Absent => true
    }

  // ProfileTotality — every (Dataplane, interface construct) maps to exactly one
  // of the two board-verified option sets, and Unpriced arises only for the
  // unpriced UserspaceEvent (dpni-typestate design D3; baseline "Intent mapping").
  val ProfileTotality: bool =
    DATAPLANE_DRAWS.forall(dp => CONSTRUCTS.forall(ic =>
      match deriveProfile(dp, ic) {
        | Derived(p) => PROFILE_MASKS.contains(profileMask(p))
        | Unpriced => dp == UserspaceEvent
      }))

  // DeadOptionParity — the eleven dead options and num_rx_tcs never ride an
  // accepted create: they are not DpniOpt (unrepresentable by construct), so any
  // accepted create's flags sit within the MC vocabulary, and a dead-option
  // request creates nothing (dpni-typestate design D2; baseline "Dead options"/"Never settable").
  val DeadOptionParity: bool = and {
    match world.dpni {
      | Created(cfg) => cfg.options.flags.subseteq(MC_VOCABULARY)
      | Absent => true
    },
    isDeadRefusal(world.lastOutcome) implies world.dpni == Absent,
  }

  // WriteOnlyDistKeySize — dist_key_size participates in create but never in
  // observation: the observation of a create block is invariant under any
  // in-range dist_key_size, so the reconciler cannot detect drift on it
  // (dpni-typestate design D4; baseline "Attribute mutability", DPNI-I12;
  // board-verified V-DPNI-5, 2026-09-19 — dpni_attr carries no dist_key_size slot).
  pure val DIST_KEY_SIZES: Set[int] = Set(0, 1, 24, 56)

  val WriteOnlyDistKeySize: bool =
    DIST_KEY_SIZES.forall(a => DIST_KEY_SIZES.forall(b =>
      observe(profileCfg(ProfilePmd).with("distKeySize", a))
        == observe(profileCfg(ProfilePmd).with("distKeySize", b))))

  // McClearedFlags — the MC silently clears SHARED_CONGESTION and the raw 0x4000
  // HAS_REPLICATION on create (board-verified V-DPNI-7 rev 2: requested 0xd read
  // back 0x5; V-DPNI-9 rev 2: requested 0x4000 read back 0x0, 2026-09-19). The
  // observation of a create block is invariant under adding or removing those
  // bits, so — exactly as with dist_key_size — the reconciler cannot detect drift
  // on them (mirror of WriteOnlyDistKeySize; dpni-typestate design D2/D4). Base is
  // the V-DPNI-7 residue TX_FRM_RELEASE + HAS_POLICING (0x5); the four masks differ
  // only in the two cleared bits.
  pure val CLEARED_VARIANT_MASKS: Set[OptionMask] = Set(
    { flags: Set(TxFrmRelease, HasPolicing), escapes: Set() },
    { flags: Set(TxFrmRelease, HasPolicing, SharedCongestion), escapes: Set() },
    { flags: Set(TxFrmRelease, HasPolicing), escapes: Set(HasReplication) },
    { flags: Set(TxFrmRelease, HasPolicing, SharedCongestion), escapes: Set(HasReplication) })

  val McClearedFlags: bool =
    CLEARED_VARIANT_MASKS.forall(a => CLEARED_VARIANT_MASKS.forall(b =>
      observe(profileCfg(ProfileKernel).with("options", a))
        == observe(profileCfg(ProfileKernel).with("options", b))))

  // SizingCoupledToFlags — two sizing fields are silently coupled to their option
  // flags (board-verified V-DPNI-8 rev 2, 2026-09-19): num_cgs is observed only
  // under CUSTOM_CG (else the MC forces 1 for every requested 1/8/24/64/128) and
  // num_opr only under HAS_OPR (else 0/label-absent for every requested 1/16/128).
  // With the gating flag absent, the observation is invariant under the requested
  // value — so, like the write-only fields, the reconciler cannot detect drift on
  // them. The Kernel profile carries neither flag, so it is the without-flag base.
  pure val NUM_CGS_DRAWS: Set[int] = Set(1, 8, 24, 64, 128)
  pure val NUM_OPR_DRAWS: Set[int] = Set(1, 16, 128)

  val SizingCoupledToFlags: bool = and {
    NUM_CGS_DRAWS.forall(a => NUM_CGS_DRAWS.forall(b =>
      observe(profileCfg(ProfileKernel).with("numCgs", a))
        == observe(profileCfg(ProfileKernel).with("numCgs", b)))),
    NUM_OPR_DRAWS.forall(a => NUM_OPR_DRAWS.forall(b =>
      observe(profileCfg(ProfileKernel).with("numOpr", a))
        == observe(profileCfg(ProfileKernel).with("numOpr", b)))),
  }

  // The Apalache/simulator conjunction (pnpm model:simulate / model:verify pass
  // --invariant=stateInvariants): all six named invariants, marked per the DoD
  // model gate (dpni-typestate design D8).
  val stateInvariants: bool = and {
    CreateRangeRefusal,
    ProfileTotality,
    DeadOptionParity,
    WriteOnlyDistKeySize,
    McClearedFlags,
    SizingCoupledToFlags,
  }

  // A stutter-check step for directed runs.
  action check(p: bool): bool = all { p, world' = world }

  // ---- directed runs (rung 2a): accept and refuse paths ----

  // A userspace-poll physical port derives the PMD profile, 16q/16tc, accepted.
  run createDerivedPmdTest =
    init
      .then(createDerivedAt(UserspacePoll, PhysicalPort))
      .expect(and {
        world.lastOutcome == Accepted,
        world.dpni == Created(profileCfg(ProfilePmd)),
        match world.dpni { | Created(cfg) => cfg.options == PMD_PROFILE
                                            and cfg.numQueues == 16 and cfg.numTcs == 16
                           | Absent => false },
      })

  // A kernel-netlink injection pair derives the kernel profile, 1q/1tc.
  run createDerivedKernelTest =
    init
      .then(createDerivedAt(KernelNetlink, InjectionPair))
      .expect(and {
        world.lastOutcome == Accepted,
        match world.dpni { | Created(cfg) => cfg.options == KERNEL_PROFILE
                                            and cfg.numQueues == 1 and cfg.numTcs == 1
                           | Absent => false },
      })

  // UserspaceEvent is unpriced: no dpni profile, nothing created (ADR-0012).
  run unpricedDataplaneRefusedTest =
    init
      .then(createDerivedAt(UserspaceEvent, Loopback))
      .expect(and {
        world.lastOutcome == Refused(UnpricedDataplane),
        world.dpni == Absent,
      })

  // A bare in-envelope cfg is accepted; the raw escape carries its provenance.
  run createInEnvelopeAcceptedTest =
    init
      .then(createRawAt(profileCfg(ProfilePmd)))
      .expect(and {
        world.lastOutcome == Accepted,
        match world.dpni { | Created(cfg) => cfg.options.escapes.contains(PfdrInPeb)
                                            and rawValue(PfdrInPeb) == 2147483648
                           | Absent => false },
      })

  // A cfg past the num_queues ceiling (33 > 32) is refused RangeViolation, and
  // nothing is created (baseline "Option inventory" range 1–32).
  run createOutOfEnvelopeRefusedTest =
    init
      .then(createRawAt(profileCfg(ProfilePmd).with("numQueues", 33)))
      .expect(and {
        world.lastOutcome == Refused(RangeViolation),
        world.dpni == Absent,
      })

  // A dead option (create-time --max-senders) is refused, named, nothing created.
  run deadOptionRefusedTest =
    init
      .then(createUnrepresentableAt(MaxSenders))
      .expect(and {
        world.lastOutcome == Refused(DeadOptionRefusal(MaxSenders)),
        world.dpni == Absent,
      })

  // num_rx_tcs shares the parity class: never settable, refused, nothing created.
  run numRxTcsRefusedTest =
    init
      .then(createUnrepresentableAt(NumRxTcs))
      .expect(and {
        world.lastOutcome == Refused(DeadOptionRefusal(NumRxTcs)),
        world.dpni == Absent,
      })

  // Profile totality holds over every (Dataplane, construct) combination.
  run profileTotalityTest = init.then(check(ProfileTotality))

  // The write-only law: observation is invariant under dist_key_size.
  run writeOnlyDistKeySizeTest = init.then(check(WriteOnlyDistKeySize))

  // The cleared-flags law: observation is invariant under the silently-cleared bits.
  run mcClearedFlagsTest = init.then(check(McClearedFlags))

  // The sizing-coupling law: without the gating flag, observation is invariant
  // under the requested num_cgs / num_opr.
  run sizingCoupledToFlagsTest = init.then(check(SizingCoupledToFlags))

  // The with-flag read-back the coupling gates on (board-verified V-DPNI-5,
  // 2026-09-19): the PMD block rides CUSTOM_CG and HAS_OPR, so num_cgs is honored
  // (24) and the unset num_opr fills the MC default 8.
  run sizingUnderFlagsTest =
    init.then(check(and {
      observe(profileCfg(ProfilePmd)).numCgs == 24,
      observe(profileCfg(ProfilePmd)).numOpr == 8,
    }))

  // The MC default fill on a bare kernel block: the three fields the request left unset
  // read back the MC default — mac_filter_entries 16, fs_entries 64, num_ceetm_ch 1
  // (board probe 2026-09-25, MC 10.39 restool v2.4; baseline dpni.md
  // --mac-filter-entries/--fs-entries/--num-channels, V-READBACK-1). The three fields
  // the pool-objects design D12 re-sit named (V-POOL-6 rev5 / V-MVP-1 rev2).
  run mcDefaultFillTest =
    init.then(check(and {
      observe(profileCfg(ProfileKernel)).macFilterEntries == 16,
      observe(profileCfg(ProfileKernel)).fsEntries == 64,
      observe(profileCfg(ProfileKernel)).numCeetmCh == 1,
    }))
}
