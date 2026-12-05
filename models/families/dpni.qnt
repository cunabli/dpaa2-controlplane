// dpni family parameters (dpni.md). The created-then-bound consumer the
// canonical lifecycle order was board-validated on (C1 [verified]).
//
// Named invariants (modeled; dispositions in models/COVERAGE.md):
//   DPNI-I1 structural (LAW 1, no cfg block in state); DPNI-I2 main.qnt DPNI_I2Test;
//   DPNI-I3 retro/reconciler.qnt association runs (itf-replay);
//   DPNI-I4 machine.qnt kernelBind census guard + main.qnt DPNI_I4Test;
//   DPNI-I8 main.qnt DPNI_I8Test;
//   DPNI-I9 core/invariants.qnt DPNI_I9 + main.qnt DPNI_I9Test;
//   DPNI-I11 main.qnt IOCTL_OK/DPNI_I11Test + core/ioctl_policy.qnt.
// Apalache-marked subset: DPNI-I9, DPNI-I11.
module dpni {
  import types.* from "../core/types"
  // The consumer type is the intent vocabulary's Dataplane, not a local copy:
  // the profile is consumer-typed (baseline "Intent mapping", [verified]), and
  // ADR-0002's isomorphism binds this sum to the Rust family's consumer input.
  import intent_types.* from "../intent/types"

  pure val dpniParams: FamilyParams = {
    creatable: true,
    placement: AnyContainer,
    singleton: false,
    pooled: false,
    resetOnBind: true,            // bind resets the object (DPNI-I2, breaking)
    hasKernelDriver: true,        // fsl_dpaa2_eth binds on plug
    hotBindAvailable: true,       // board-anchored (V-LIFE-DPNI-1)
    endpointPorts: 1,             // dpni↔dpmac/dpni/dpsw/dpdmux edges (§2)
    createTriggersRescan: false,  // most creates trigger no rescan (DPCI-I3)
    // fsl_dpaa2_eth probe census (§3): 1 dpmcp, 1 dpbp,
    // min(affine-dpio CPUs, num_queues) dpcons — abstracted to 1 at
    // model scope (DPCON-I1: one per polled queue); refine via a model
    // const if a phase-2 invariant needs the coupling. dpio is borrowed
    // from the shared service, never drawn.
    draw: { dpmcp: 1, dpbp: 1, dpcon: 1 },
  }

  // The interface construct an intent gives a dpni (baseline "Intent mapping";
  // ADR-0005): a physical port (dpni↔dpmac), a host-injection pair (dpni↔dpni
  // across containers), a loopback (dpni↔self), or a fabric port (dpsw/dpdmux,
  // the future endpoint the baseline names).
  type InterfaceConstruct =
    | PhysicalPort
    | InjectionPair
    | Loopback
    | FabricPort

  pure val CONSTRUCTS: Set[InterfaceConstruct] =
    Set(PhysicalPort, InjectionPair, Loopback, FabricPort)

  // The MC 10.39 option-flag vocabulary (baseline "Option inventory"). The flib
  // header carries 14 flags ending STASHING_DIS 0x2000; docs/baseline/dpni.md
  // names ten of them and no per-flag value but STASHING_DIS's — the four
  // unnamed flags are a recorded gap, not invented here. HAS_REPLICATION
  // (0x4000) is deliberately absent: it lives in restool's map but not the MC
  // 14-flag header (baseline, unknown-register #8), so it is not vocabulary.
  type DpniOpt =
    | SingleSender        // DPNI_OPT_SINGLE_SENDER
    | CustomCg            // DPNI_OPT_CUSTOM_CG
    | HasKeyMasking       // DPNI_OPT_HAS_KEY_MASKING
    | HasOpr              // DPNI_OPT_HAS_OPR
    | OprPerTc            // DPNI_OPT_OPR_PER_TC
    | TxFrmRelease        // DPNI_OPT_TX_FRM_RELEASE
    | HasPolicing         // DPNI_OPT_HAS_POLICING
    | SharedCongestion    // DPNI_OPT_SHARED_CONGESTION
    | NoMacFilter         // DPNI_OPT_NO_MAC_FILTER
    | StashingDis         // DPNI_OPT_STASHING_DIS (0x2000)

  pure val MC_VOCABULARY: Set[DpniOpt] =
    Set(SingleSender, CustomCg, HasKeyMasking, HasOpr, OprPerTc,
        TxFrmRelease, HasPolicing, SharedCongestion, NoMacFilter, StashingDis)

  // The raw-mask escapes, first-class provenance-carrying constructors, not a
  // backdoor (dpni-typestate design D2). restool's --options parser falls back to strtoull, so
  // dprc-script passes 0x80000000 (PFDR_IN_PEB) — deployed and working, never
  // named in any header (baseline "Option inventory"/"--options parsing", and
  // unknown-register #10), and it persists bit-exact on read-back (board-verified
  // V-DPNI-5, 2026-09-19). 0x4000 (HAS_REPLICATION) rides restool's strtoull map
  // the same way but the MC silently clears it on create (board-verified V-DPNI-9,
  // 2026-09-19); it is carried here as an escape, not DpniOpt vocabulary, so a
  // create can request it and the observation law (McClearedFlags) predicts its
  // erasure. Clearing is per-bit, not a raw-bits rule: 0x80000000 survives while
  // 0x4000 does not.
  type RawEscape =
    | PfdrInPeb           // 0x80000000, deployed [verified in use], persists on read-back (V-DPNI-5)
    | HasReplication      // 0x4000, restool-mapped, MC silently clears (V-DPNI-9, 2026-09-19)

  pure def rawValue(e: RawEscape): int =
    match e { | PfdrInPeb => 2147483648 | HasReplication => 16384 }   // 0x80000000, 0x4000

  // The options mask: a typed set over the MC vocabulary plus the raw escapes.
  // The shim emits the raw mask it computed itself, never operator tokens
  // (design Risks); the two halves are the single source.
  type OptionMask = { flags: Set[DpniOpt], escapes: Set[RawEscape] }

  // The twelve live create options as one create block (baseline "Option
  // inventory" table): the options mask, ten numeric fields with their restool
  // ranges, and the --container placement token. Every dpni_cfg field is
  // create-time-immutable (baseline "Attribute mutability", LAW 1), so this
  // block is the immutable type parameter of a DPNI (dpni-typestate design D1).
  type CreateCfg = {
    options: OptionMask,
    numQueues: int,          // 1–32
    numTcs: int,             // 1–16
    macFilterEntries: int,   // 1–80
    vlanFilterEntries: int,  // 1–16
    qosEntries: int,         // 1–64
    fsEntries: int,          // 1–1024
    numCgs: int,             // 1–128
    distKeySize: int,        // 1–56 (write-only, dpni-typestate design D4)
    numCeetmCh: int,         // 1–32
    numOpr: int,             // 1–128
    rootContainer: bool,     // --container: root dprc (true) or a child (false)
  }

  // The numQueues envelope ceiling, named once so the create-surface envelope
  // (inEnvelope) and the intent-side QueueEnvelopeExceeded fences share one bound
  // (baseline "Option inventory" 1–32; bead guu.4a; Rust twin NumQueues::HI).
  pure val NUM_QUEUES_HI: int = 32

  // ---- the two board-verified profiles (dpni-typestate design D3; baseline production list) ----

  type OptionProfile = ProfilePmd | ProfileKernel

  // PMD-facing dpni: SINGLE_SENDER, CUSTOM_CG, HAS_KEY_MASKING, HAS_OPR,
  // OPR_PER_TC and the raw 0x80000000, 16 queues / 16 TCs.
  pure val PMD_PROFILE: OptionMask =
    { flags: Set(SingleSender, CustomCg, HasKeyMasking, HasOpr, OprPerTc),
      escapes: Set(PfdrInPeb) }

  // kernel-facing dpni (kdpni injection pairs): HAS_KEY_MASKING only, 1 queue /
  // 1 TC — PFDR_IN_PEB and SINGLE_SENDER absent so the kernel side tx's freely.
  pure val KERNEL_PROFILE: OptionMask =
    { flags: Set(HasKeyMasking), escapes: Set() }

  pure val PROFILE_MASKS: Set[OptionMask] = Set(PMD_PROFILE, KERNEL_PROFILE)

  pure def profileMask(p: OptionProfile): OptionMask =
    match p { | ProfilePmd => PMD_PROFILE | ProfileKernel => KERNEL_PROFILE }

  // The full create block each profile derives. Fields the production scripts
  // leave unset are 0 (MC default): PMD sets 16q/16tc, vlan 16, qos 64, fs 1 and
  // num_cgs = num_queues + 8 = 24 (the deployed CUSTOM_CG heuristic, baseline
  // "Intent mapping", unknown-register #3), one CEETM channel; mac_filter,
  // dist_key_size and num_opr ride their MC defaults (0). kernel is 1q/1tc with
  // everything else at its default.
  pure def profileCfg(p: OptionProfile): CreateCfg =
    match p {
      | ProfilePmd => {
          options: PMD_PROFILE,
          numQueues: 16, numTcs: 16,
          macFilterEntries: 0, vlanFilterEntries: 16,
          qosEntries: 64, fsEntries: 1,
          numCgs: 24, distKeySize: 0,
          numCeetmCh: 1, numOpr: 0,
          rootContainer: false,
        }
      | ProfileKernel => {
          options: KERNEL_PROFILE,
          numQueues: 1, numTcs: 1,
          macFilterEntries: 0, vlanFilterEntries: 0,
          qosEntries: 0, fsEntries: 0,
          numCgs: 0, distKeySize: 0,
          numCeetmCh: 0, numOpr: 0,
          rootContainer: false,
        }
    }

  // Profile derivation is a pure function of (Dataplane, interface construct)
  // (dpni-typestate design D3): the operator never writes an option. The board keys the profile
  // on the consumer — a userspace-poll process gets PMD, the kernel gets kernel —
  // so the construct rides the signature for totality but does not split the two
  // current profiles (a third profile is a documented amendment, dpni-typestate design D3).
  // UserspaceEvent is unpriced (ADR-0012) and refused upstream (intent/refuse.qnt),
  // so it derives no dpni profile.
  type ProfileOutcome = Derived(OptionProfile) | Unpriced

  pure def deriveProfile(dp: Dataplane, ic: InterfaceConstruct): ProfileOutcome =
    match dp {
      | KernelNetlink => Derived(ProfileKernel)
      | UserspacePoll => Derived(ProfilePmd)
      | UserspaceEvent => Unpriced
    }

  // Local value-uses of the Dataplane constructors, so the verify-path flattener
  // keeps them (QNT404; the same reason families/params.qnt hosts ALL_PARAMS).
  pure val DATAPLANE_DRAWS: Set[Dataplane] =
    Set(KernelNetlink, UserspacePoll, UserspaceEvent)
}
