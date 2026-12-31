//! The dpdmux vocabulary the shared-uplink derivation reads — the Rust twin of the
//! steering matrix and create block in `models/families/dpdmux.qnt` module
//! `dpdmux_lifecycle` (design D5 (dpdmux-typestate)).
//!
//! Filed under `families/` so the path mirrors the model one-to-one (ADR-0018). The
//! module carries the owner/method matrix as a type law (DPDMUX-I1), the create block
//! the compiler derives, the drift verdict and its refusal (DPDMUX-I4), and the census
//! signature judgment (DPDMUX-I7). No runtime verb exists here (DPDMUX-I2). The plan
//! surface lands with the reconciler plan seam (dpdmux-typestate task 4.2).

use std::collections::BTreeSet;
use std::fmt;

use crate::core::model::ObjectRef;

/// The five methods restool parses (`dpdmux.qnt` `Method`; baseline dpdmux.md
/// "Option inventory" `--method`). `S_VLAN` is neither parseable nor printable by
/// restool, so it has no variant.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub enum Method {
    /// `DPDMUX_METHOD_NONE`.
    None,
    /// `DPDMUX_METHOD_MAC`, FDB-steered.
    Mac,
    /// `DPDMUX_METHOD_C_VLAN`.
    CVlan,
    /// `DPDMUX_METHOD_C_VLAN_MAC`.
    CVlanMac,
    /// `DPDMUX_METHOD_CUSTOM`, the DPDK flow API's key.
    Custom,
}

impl Method {
    /// The restool spelling, for dry-run text.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::None => "NONE",
            Self::Mac => "MAC",
            Self::CVlan => "C_VLAN",
            Self::CVlanMac => "C_VLAN_MAC",
            Self::Custom => "CUSTOM",
        }
    }
}

/// Who steers the demux at runtime (`dpdmux.qnt` `SteeringOwner`). The model's third
/// owner, restool, operates nothing (DPDMUX-I2) and the intent path never derives it,
/// so it has no spelling here.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub enum SteeringOwner {
    /// The kernel's dpaa2-evb driver.
    KernelEvb,
    /// The DPDK flow API.
    DpdkFlow,
}

/// The methods an owner can operate, the fixed matrix of DPDMUX-I1 (`dpdmux.qnt`
/// `operates`). Kernel evb is method-gated (its FDB and VLAN handlers need MAC or
/// VLAN keys; CUSTOM is not in the kernel's enum); DPDK's flow API needs CUSTOM.
#[must_use]
pub const fn operates(owner: SteeringOwner) -> &'static [Method] {
    match owner {
        SteeringOwner::KernelEvb => &[Method::None, Method::Mac, Method::CVlan, Method::CVlanMac],
        SteeringOwner::DpdkFlow => &[Method::Custom],
    }
}

/// Whether `owner` can operate `method` (`dpdmux.qnt` `operable`; DPDMUX-I1).
#[must_use]
pub fn operable(owner: SteeringOwner, method: Method) -> bool {
    operates(owner).contains(&method)
}

/// The dpdmux create block (`dpdmux.qnt` `CreateCfg`; baseline dpdmux.md "Option
/// inventory"). VEB (`BRIDGE_EN`) and manip NONE are pinned, and `mem_size` and
/// `max_vlan_ids` ride MC defaults, so none has a field (design D5 (dpdmux-typestate)).
/// `sends_custom_key_size` is presence on the wire: restool sends the option on
/// presence and the V5 gate fires on presence, so the derivation keeps it false (DPDMUX-I6).
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub struct DpdmuxCfg {
    /// `--method`.
    pub method: Method,
    /// `--num-ifs`, the downlink count.
    pub num_ifs: u32,
    /// `--default-if`, 0..=`num_ifs`.
    pub default_if: u32,
    /// `--max-dmat-entries`.
    pub max_dmat_entries: u16,
    /// `--max-mc-groups`.
    pub max_mc_groups: u16,
    /// Whether `--custom-key-size` is sent at all.
    pub sends_custom_key_size: bool,
}

/// The family's own block (`dpdmux.qnt` `KERNEL_CFG`): MAC, one downlink (the
/// family's two endpoint ports minus the uplink), default interface 0, the MC-default
/// table sizes, no `custom_key_size`.
pub const KERNEL_CFG: DpdmuxCfg = DpdmuxCfg {
    method: Method::Mac,
    num_ifs: 1,
    default_if: 0,
    max_dmat_entries: 64,
    max_mc_groups: 32,
    sends_custom_key_size: false,
};

// ---- the matrix as a type law (`dpdmux.qnt` `operates`; DPDMUX-I1) ----

/// The methods the kernel's evb driver operates, the `KernelEvb` row of `operates`.
/// CUSTOM has no variant, so a kernel-steered CUSTOM demux cannot be spelled.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub enum KernelMethod {
    /// `DPDMUX_METHOD_NONE`.
    None,
    /// `DPDMUX_METHOD_MAC`.
    Mac,
    /// `DPDMUX_METHOD_C_VLAN`.
    CVlan,
    /// `DPDMUX_METHOD_C_VLAN_MAC`.
    CVlanMac,
}

impl From<KernelMethod> for Method {
    fn from(m: KernelMethod) -> Self {
        match m {
            KernelMethod::None => Self::None,
            KernelMethod::Mac => Self::Mac,
            KernelMethod::CVlan => Self::CVlan,
            KernelMethod::CVlanMac => Self::CVlanMac,
        }
    }
}

/// An owner paired with a method it can operate (DPDMUX-I1 by construction). The DPDK
/// arm carries no method: its only method is CUSTOM.
///
/// ```compile_fail
/// use dpaa2_api::families::dpdmux::{KernelMethod, Steering};
/// // The kernel row has no CUSTOM, so the inoperable pairing does not type-check.
/// let _ = Steering::KernelEvb(KernelMethod::Custom);
/// ```
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub enum Steering {
    /// The kernel's dpaa2-evb driver steers with a kernel method.
    KernelEvb(KernelMethod),
    /// The DPDK flow API steers with CUSTOM.
    DpdkFlow,
}

impl Steering {
    /// The steering owner of this pairing.
    #[must_use]
    pub const fn owner(self) -> SteeringOwner {
        match self {
            Self::KernelEvb(_) => SteeringOwner::KernelEvb,
            Self::DpdkFlow => SteeringOwner::DpdkFlow,
        }
    }

    /// The raw wire method of this pairing.
    #[must_use]
    pub fn method(self) -> Method {
        match self {
            Self::KernelEvb(m) => m.into(),
            Self::DpdkFlow => Method::Custom,
        }
    }
}

/// A create block whose method its owner can operate (`dpdmux.qnt` `CreateRequest`
/// owner + cfg). Converts to the raw [`DpdmuxCfg`] for the wire.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub struct SteeredCfg {
    /// The owner/method pairing.
    pub steering: Steering,
    /// `--num-ifs`, the downlink count.
    pub num_ifs: u32,
    /// `--default-if`, 0..=`num_ifs`.
    pub default_if: u32,
    /// `--max-dmat-entries`.
    pub max_dmat_entries: u16,
    /// `--max-mc-groups`.
    pub max_mc_groups: u16,
    /// Whether `--custom-key-size` is sent at all.
    pub sends_custom_key_size: bool,
}

impl From<SteeredCfg> for DpdmuxCfg {
    fn from(c: SteeredCfg) -> Self {
        Self {
            method: c.steering.method(),
            num_ifs: c.num_ifs,
            default_if: c.default_if,
            max_dmat_entries: c.max_dmat_entries,
            max_mc_groups: c.max_mc_groups,
            sends_custom_key_size: c.sends_custom_key_size,
        }
    }
}

// ---- the census signature (`dpdmux.qnt` `ObservableSig`; DPDMUX-I7) ----

/// The immutable fields `info` prints (`dpdmux.qnt` `ObservableSig`). `default_if` is
/// owner-mutable and `custom_key_size` is version-gated, so neither is in it.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub struct ObservableSig {
    /// The demux method.
    pub method: Method,
    /// The downlink count.
    pub num_ifs: u32,
    /// The DMAT table size.
    pub max_dmat_entries: u16,
    /// The multicast group table size.
    pub max_mc_groups: u16,
}

/// The signature a create block projects to (`dpdmux.qnt` `observableSigOf`).
#[must_use]
pub const fn observable_sig_of(cfg: &DpdmuxCfg) -> ObservableSig {
    ObservableSig {
        method: cfg.method,
        num_ifs: cfg.num_ifs,
        max_dmat_entries: cfg.max_dmat_entries,
        max_mc_groups: cfg.max_mc_groups,
    }
}

/// The signature as `info` reports it (`dpdmux.qnt` `ObservedSig`). restool prints the
/// table sizes only at command version V3 or above, so on an older API each is typed
/// absence, never a value.
/// docs/baseline/dpdmux.md "Command surface"
/// mc-backend delta (dpdmux-typestate) "A version-gated field is honest, not zero"
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub struct ObservedSig {
    /// The demux method.
    pub method: Method,
    /// The downlink count.
    pub num_ifs: u32,
    /// The DMAT table size, `None` below V3.
    pub max_dmat_entries: Option<u16>,
    /// The multicast group table size, `None` below V3.
    pub max_mc_groups: Option<u16>,
}

impl From<ObservableSig> for ObservedSig {
    fn from(sig: ObservableSig) -> Self {
        Self {
            method: sig.method,
            num_ifs: sig.num_ifs,
            max_dmat_entries: Some(sig.max_dmat_entries),
            max_mc_groups: Some(sig.max_mc_groups),
        }
    }
}

/// Whether a read-back signature matches intent, the census judgment (DPDMUX-I7;
/// `dpdmux.qnt` `observedConverged`). An absent gated field joins no comparison.
#[must_use]
pub fn census_converged(intent: &DpdmuxCfg, observed: &ObservedSig) -> bool {
    let present_eq = |seen: Option<u16>, want: u16| seen.is_none_or(|v| v == want);
    observed.method == intent.method
        && observed.num_ifs == intent.num_ifs
        && present_eq(observed.max_dmat_entries, intent.max_dmat_entries)
        && present_eq(observed.max_mc_groups, intent.max_mc_groups)
}

// ---- the observed-options read-back carrier (dpdmux-typestate task 5.2) ----

/// A named dpdmux option flag `info` can report (`restool/dpdmux_commands.c:386-399`).
/// Display-only: the census signature carries no options, VEB is pinned at create.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum DpdmuxOpt {
    /// `DPDMUX_OPT_BRIDGE_EN`, the VEB bridge.
    BridgeEn,
    /// `DPDMUX_OPT_CLS_MASK_SUPPORT`.
    ClsMaskSupport,
    /// `DPDMUX_OPT_AUTO_MAX_FRAME_LEN`.
    AutoMaxFrameLen,
}

impl DpdmuxOpt {
    /// Every flag restool names; a bit outside this array rides as a [`RawEscape`].
    pub const MC_VOCABULARY: [Self; 3] =
        [Self::BridgeEn, Self::ClsMaskSupport, Self::AutoMaxFrameLen];

    /// The variant's name, the token the observed-options line renders.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::BridgeEn => "BridgeEn",
            Self::ClsMaskSupport => "ClsMaskSupport",
            Self::AutoMaxFrameLen => "AutoMaxFrameLen",
        }
    }
}

/// One unnamed option bit, attributed and display-only, never merged into the named
/// flags (the dpseci-hardening per-bit convention; the dpsw `RawEscape` twin, kept
/// family-local). restool prints `Unrecognized options found...` instead of names here.
/// mc-backend delta (dpdmux-typestate) "A foreign undecodable demux does not kill the run"
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct RawEscape(u64);

impl RawEscape {
    /// Builds an escape carrying one raw mask bit.
    #[must_use]
    pub const fn new(bits: u64) -> Self {
        Self(bits)
    }

    /// The raw mask bit this escape carries.
    #[must_use]
    pub const fn raw_value(self) -> u64 {
        self.0
    }
}

/// The observed options of a read-back dpdmux: the named flags plus any unnamed bit as a
/// [`RawEscape`] (the dpsw `ObservedOpts` idiom). Built additively from
/// [`ObservedOpts::empty`].
#[derive(Debug, Clone, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ObservedOpts {
    named: BTreeSet<DpdmuxOpt>,
    escapes: BTreeSet<RawEscape>,
}

impl ObservedOpts {
    /// The empty observation, no option bit decoded.
    #[must_use]
    pub fn empty() -> Self {
        Self::default()
    }

    /// Adds a named flag (builder form).
    #[must_use]
    pub fn with_named(mut self, flag: DpdmuxOpt) -> Self {
        self.named.insert(flag);
        self
    }

    /// Adds a raw escape (builder form), the only path a raw bit enters.
    #[must_use]
    pub fn with_escape(mut self, escape: RawEscape) -> Self {
        self.escapes.insert(escape);
        self
    }

    /// The named flags this observation carries.
    #[must_use]
    pub fn named(&self) -> &BTreeSet<DpdmuxOpt> {
        &self.named
    }

    /// The raw escapes this observation carries.
    #[must_use]
    pub fn escapes(&self) -> &BTreeSet<RawEscape> {
        &self.escapes
    }
}

// ---- drift (`dpdmux.qnt` `DriftVerdict`; DPDMUX-I4) ----

/// Observed-vs-intent drift (`dpdmux.qnt` `DriftVerdict`).
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub enum DriftVerdict {
    /// The read-back matches intent.
    NoDrift,
    /// Only `default_if` moved, the owner's runtime attribute.
    DefaultIfMoved,
    /// An immutable field differs: refused, never repaired in place.
    ImmutableDriftSeen,
}

impl DriftVerdict {
    /// The refusal this verdict earns, if any (`dpdmux.qnt` `Refused(ImmutableDrift)`).
    #[must_use]
    pub const fn refusal(self) -> Option<Refusal> {
        match self {
            Self::ImmutableDriftSeen => Some(Refusal::ImmutableDrift),
            Self::NoDrift | Self::DefaultIfMoved => None,
        }
    }
}

/// Classifies a read-back against intent (`dpdmux.qnt` `classifyDrift`): a signature
/// mismatch wins over a moved `default_if`.
#[must_use]
pub fn classify_drift(intent: &DpdmuxCfg, observed: &DpdmuxCfg) -> DriftVerdict {
    if observable_sig_of(intent) != observable_sig_of(observed) {
        DriftVerdict::ImmutableDriftSeen
    } else if intent.default_if != observed.default_if {
        DriftVerdict::DefaultIfMoved
    } else {
        DriftVerdict::NoDrift
    }
}

/// The refusal a drifted dpdmux earns (`dpdmux.qnt` `Refusal`, the `ImmutableDrift` case).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[must_use]
pub enum Refusal {
    /// An immutable cfg field differs from intent.
    ImmutableDrift,
}

/// The [`Refusal`] variant names, in declaration order (ADR-0014).
pub const REFUSAL_VARIANTS: [&str; 1] = ["ImmutableDrift"];

impl Refusal {
    /// This variant's name, the token [`REFUSAL_VARIANTS`] lists (ADR-0014).
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::ImmutableDrift => "ImmutableDrift",
        }
    }
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ImmutableDrift => write!(
                f,
                "the demux's method, interface count, or table sizes differ from intent and \
                 cannot change in place; destroy and recreate the demux to repair it"
            ),
        }
    }
}

/// A demux edge the connect table refuses: an interface and the peer offered to it
/// (`core/connect.qnt` `legalPair` and `legalPorts`; ADR-0009).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IllegalEdge {
    /// The demux interface.
    pub interface: u32,
    /// The peer offered to it.
    pub peer: ObjectRef,
}

impl fmt::Display for IllegalEdge {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "a demux cannot face {} on interface {}: interface 0 takes a dpmac only, the others \
             a dpni only",
            self.peer, self.interface
        )
    }
}

/// An interface a demux does not have: a demux has its uplink, interface 0, and `num_ifs`
/// downlinks (`core/connect.qnt` `validEndpoint`; object-mutations task 3.4).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InterfaceOverflow {
    /// The demux's downlink count.
    pub num_ifs: u32,
    /// The interface asked for.
    pub interface: u32,
}

impl fmt::Display for InterfaceOverflow {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "demux interface {} does not exist: the demux has interfaces 0 to {}",
            self.interface, self.num_ifs
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The matrix rows are disjoint and cover every method (`dpdmux.qnt` `MatrixLaw`).
    #[test]
    fn matrix_rows_partition_the_methods() {
        let all = [
            Method::None,
            Method::Mac,
            Method::CVlan,
            Method::CVlanMac,
            Method::Custom,
        ];
        for m in all {
            assert_ne!(
                operable(SteeringOwner::KernelEvb, m),
                operable(SteeringOwner::DpdkFlow, m),
                "{m:?} must sit in exactly one row"
            );
        }
    }

    const KERNEL_METHODS: [KernelMethod; 4] = [
        KernelMethod::None,
        KernelMethod::Mac,
        KernelMethod::CVlan,
        KernelMethod::CVlanMac,
    ];

    /// Every constructible pairing is operable (DPDMUX-I1 by construction).
    #[test]
    fn every_steering_is_operable() {
        let all = KERNEL_METHODS
            .map(Steering::KernelEvb)
            .into_iter()
            .chain([Steering::DpdkFlow]);
        for s in all {
            assert!(operable(s.owner(), s.method()), "{s:?}");
        }
    }

    #[test]
    fn kernel_methods_round_trip_to_raw() {
        let raw = [Method::None, Method::Mac, Method::CVlan, Method::CVlanMac];
        for (k, m) in KERNEL_METHODS.into_iter().zip(raw) {
            assert_eq!(Method::from(k), m);
            assert_eq!(Steering::KernelEvb(k).method(), m);
        }
    }

    #[test]
    fn dpdk_steered_cfg_yields_custom() {
        let cfg = DpdmuxCfg::from(SteeredCfg {
            steering: Steering::DpdkFlow,
            num_ifs: 2,
            default_if: 0,
            max_dmat_entries: 64,
            max_mc_groups: 32,
            sends_custom_key_size: false,
        });
        assert_eq!(cfg.method, Method::Custom);
        assert_eq!(cfg.num_ifs, 2);
    }

    #[test]
    fn kernel_steered_cfg_matches_kernel_cfg() {
        let cfg = DpdmuxCfg::from(SteeredCfg {
            steering: Steering::KernelEvb(KernelMethod::Mac),
            num_ifs: 1,
            default_if: 0,
            max_dmat_entries: 64,
            max_mc_groups: 32,
            sends_custom_key_size: false,
        });
        assert_eq!(cfg, KERNEL_CFG);
    }

    // Twin of `dpdmux.qnt` `DriftVerdictMapping`, one row per verdict arm.
    #[test]
    fn drift_equal_is_no_drift() {
        assert_eq!(
            classify_drift(&KERNEL_CFG, &KERNEL_CFG),
            DriftVerdict::NoDrift
        );
    }

    #[test]
    fn drift_default_if_alone_moved() {
        let observed = DpdmuxCfg {
            default_if: 1,
            ..KERNEL_CFG
        };
        assert_eq!(
            classify_drift(&KERNEL_CFG, &observed),
            DriftVerdict::DefaultIfMoved
        );
    }

    #[test]
    fn drift_immutable_field_is_seen() {
        let method = DpdmuxCfg {
            method: Method::CVlan,
            ..KERNEL_CFG
        };
        let num_ifs = DpdmuxCfg {
            num_ifs: 2,
            ..KERNEL_CFG
        };
        let dmat = DpdmuxCfg {
            max_dmat_entries: 1,
            ..KERNEL_CFG
        };
        let mc = DpdmuxCfg {
            max_mc_groups: 1,
            ..KERNEL_CFG
        };
        for observed in [method, num_ifs, dmat, mc] {
            assert_eq!(
                classify_drift(&KERNEL_CFG, &observed),
                DriftVerdict::ImmutableDriftSeen
            );
        }
    }

    #[test]
    fn drift_immutable_wins_over_default_if() {
        let observed = DpdmuxCfg {
            num_ifs: 2,
            default_if: 1,
            ..KERNEL_CFG
        };
        assert_eq!(
            classify_drift(&KERNEL_CFG, &observed),
            DriftVerdict::ImmutableDriftSeen
        );
    }

    #[test]
    fn immutable_drift_refuses_with_destroy_and_recreate() {
        let observed = DpdmuxCfg {
            method: Method::Custom,
            ..KERNEL_CFG
        };
        let refusal = classify_drift(&KERNEL_CFG, &observed).refusal();
        assert_eq!(refusal, Some(Refusal::ImmutableDrift));
        let text = Refusal::ImmutableDrift.to_string();
        assert!(text.contains("destroy and recreate"), "{text}");
        assert_eq!(DriftVerdict::NoDrift.refusal(), None);
        assert_eq!(DriftVerdict::DefaultIfMoved.refusal(), None);
    }

    #[test]
    fn refusal_names_match_variants() {
        assert_eq!([Refusal::ImmutableDrift.name()], REFUSAL_VARIANTS);
    }

    /// The full-info face of a create block, as a V3+ `info` prints it.
    fn faced(cfg: &DpdmuxCfg) -> ObservedSig {
        observable_sig_of(cfg).into()
    }

    /// The pinned board's face (API 6.10): the table sizes are absent.
    fn gated(cfg: &DpdmuxCfg) -> ObservedSig {
        ObservedSig {
            max_dmat_entries: None,
            max_mc_groups: None,
            ..faced(cfg)
        }
    }

    // Self-application fixpoint (house rule 6): intent's own face judges converged.
    #[test]
    fn census_equal_signature_converges() {
        assert!(census_converged(&KERNEL_CFG, &faced(&KERNEL_CFG)));
    }

    #[test]
    fn census_each_signature_field_poisons() {
        let sig = faced(&KERNEL_CFG);
        let drifted = [
            ObservedSig {
                method: Method::CVlan,
                ..sig
            },
            ObservedSig { num_ifs: 2, ..sig },
            ObservedSig {
                max_dmat_entries: Some(1),
                ..sig
            },
            ObservedSig {
                max_mc_groups: Some(1),
                ..sig
            },
        ];
        for observed in drifted {
            assert!(!census_converged(&KERNEL_CFG, &observed), "{observed:?}");
        }
    }

    #[test]
    fn census_ignores_default_if() {
        let moved = DpdmuxCfg {
            default_if: 1,
            ..KERNEL_CFG
        };
        assert!(census_converged(&KERNEL_CFG, &faced(&moved)));
    }

    // Scenario: a version-gated field is honest, not zero.
    #[test]
    fn census_gated_absence_converges_on_the_pinned_board() {
        assert!(census_converged(&KERNEL_CFG, &gated(&KERNEL_CFG)));
    }

    #[test]
    fn census_gated_absence_never_masks_a_present_drift() {
        let sig = gated(&KERNEL_CFG);
        let drifted = [
            ObservedSig {
                method: Method::CVlan,
                ..sig
            },
            ObservedSig { num_ifs: 2, ..sig },
            ObservedSig {
                max_mc_groups: Some(1),
                ..sig
            },
        ];
        for observed in drifted {
            assert!(!census_converged(&KERNEL_CFG, &observed), "{observed:?}");
        }
    }
}
