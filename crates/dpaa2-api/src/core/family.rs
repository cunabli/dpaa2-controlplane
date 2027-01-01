//! The MC object families and DPRC permission bits (object-model.md §3).
//!
//! Transcribed from `models/core/types.qnt` (`Family`, `Permission`): the derived
//! object plan keys every object by `(tenant, family, ordinal)` (design D6; ADR-0004), so
//! the family is part of an object's identity, and a child DPRC's create options
//! are a set of these permission bits (`dprc.md`).

use core::fmt;

/// One of the sixteen MC object families (object-model.md §3).
///
/// The full set is transcribed even though the intent derivation emits only
/// [`DERIVED_FAMILIES`]: refusals and provenance name families outside that set
/// (`Dpmac` as a port anchor, `Dprtc` pinned in root), and the plan's
/// containment invariant is stated over the whole space (ADR-0013 §6 `INTENT_I1`).
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub enum Family {
    /// Resource container (`dprc.N`).
    Dprc,
    /// Network interface (`dpni.N`).
    Dpni,
    /// MAC / `SerDes` lane (`dpmac.N`).
    Dpmac,
    /// Buffer pool (`dpbp.N`).
    Dpbp,
    /// I/O portal (`dpio.N`).
    Dpio,
    /// Concentrator (`dpcon.N`).
    Dpcon,
    /// MC command portal (`dpmcp.N`).
    Dpmcp,
    /// Security/CAAM interface (`dpseci.N`).
    Dpseci,
    /// Ethernet switch (`dpsw.N`).
    Dpsw,
    /// Demux (`dpdmux.N`).
    Dpdmux,
    /// AIOP (`dpaiop.N`).
    Dpaiop,
    /// Communication interface (`dpci.N`).
    Dpci,
    /// Compression/decompression engine (`dpdcei.N`).
    Dpdcei,
    /// DMA interface (`dpdmai.N`).
    Dpdmai,
    /// Real-time clock (`dprtc.N`).
    Dprtc,
    /// Debug object (`dpdbg.N`).
    Dpdbg,
}

impl Family {
    /// The restool type name (`dpni`, `dprc`, …), the prefix a rendered label
    /// carries (ADR-0010: the label is a projection of the key).
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Dprc => "dprc",
            Self::Dpni => "dpni",
            Self::Dpmac => "dpmac",
            Self::Dpbp => "dpbp",
            Self::Dpio => "dpio",
            Self::Dpcon => "dpcon",
            Self::Dpmcp => "dpmcp",
            Self::Dpseci => "dpseci",
            Self::Dpsw => "dpsw",
            Self::Dpdmux => "dpdmux",
            Self::Dpaiop => "dpaiop",
            Self::Dpci => "dpci",
            Self::Dpdcei => "dpdcei",
            Self::Dpdmai => "dpdmai",
            Self::Dprtc => "dprtc",
            Self::Dpdbg => "dpdbg",
        }
    }

    /// The variant name as `models/core/types.qnt` spells it (`"Dprc"`,
    /// `"Dpni"`, …) — the capitalised `type Family =` constructor, distinct
    /// from the lowercase restool [`Family::as_str`]. It is the token the ITF
    /// trace tags carry and the token the batch plan/snapshot files serialise
    /// (`"fam": "Dprc"`), so the verify adapter's serde and the model lint both
    /// key on it (ADR-0014: this projection is the tie between the Rust copy and
    /// the model, checked by `intent_lint` R14).
    ///
    /// The exhaustive `match` is that tie's teeth: a variant added, removed, or
    /// renamed cannot compile until this arm and [`ALL_FAMILIES`] change with it.
    #[must_use]
    pub const fn variant_name(self) -> &'static str {
        match self {
            Self::Dprc => "Dprc",
            Self::Dpni => "Dpni",
            Self::Dpmac => "Dpmac",
            Self::Dpbp => "Dpbp",
            Self::Dpio => "Dpio",
            Self::Dpcon => "Dpcon",
            Self::Dpmcp => "Dpmcp",
            Self::Dpseci => "Dpseci",
            Self::Dpsw => "Dpsw",
            Self::Dpdmux => "Dpdmux",
            Self::Dpaiop => "Dpaiop",
            Self::Dpci => "Dpci",
            Self::Dpdcei => "Dpdcei",
            Self::Dpdmai => "Dpdmai",
            Self::Dprtc => "Dprtc",
            Self::Dpdbg => "Dpdbg",
        }
    }

    /// What the family's objects are to a connection: the twin of `endpointRole` in
    /// `models/core/connect.qnt` over the family's `endpointPorts` in `models/families/*.qnt`
    /// (ADR-0030).
    #[must_use]
    pub const fn endpoint_role(self) -> EndpointRole {
        match self {
            Self::Dpni | Self::Dpci | Self::Dpmac => EndpointRole::Edge,
            Self::Dpsw | Self::Dpdmux => EndpointRole::Hub,
            Self::Dprc
            | Self::Dpbp
            | Self::Dpio
            | Self::Dpcon
            | Self::Dpmcp
            | Self::Dpseci
            | Self::Dpaiop
            | Self::Dpdcei
            | Self::Dpdmai
            | Self::Dprtc
            | Self::Dpdbg => EndpointRole::Leaf,
        }
    }
}

impl Family {
    /// Whether the family's objects live in the root container only: the twin of the
    /// `RootOnly` placement in `models/families/{dpdbg,dpmac}.qnt` (`models/core/types.qnt`).
    #[must_use]
    pub const fn root_only(self) -> bool {
        matches!(self, Self::Dpdbg | Self::Dpmac)
    }

    /// Whether the board holds at most one object of the family: the twin of `singleton` in
    /// `models/families/{dprtc,dpdbg}.qnt` (`models/core/types.qnt` `FamilyParams`).
    #[must_use]
    pub const fn singleton(self) -> bool {
        matches!(self, Self::Dprtc | Self::Dpdbg)
    }

    /// Whether a kernel driver serves the family's objects: the twin of `hasKernelDriver` in
    /// `models/families/*.qnt` (`models/core/types.qnt` `FamilyParams`).
    #[must_use]
    pub const fn has_kernel_driver(self) -> bool {
        matches!(
            self,
            Self::Dprc
                | Self::Dpni
                | Self::Dpmac
                | Self::Dpsw
                | Self::Dpdmux
                | Self::Dprtc
                | Self::Dpio
                | Self::Dpseci
                | Self::Dpdmai
        )
    }

    /// Whether the family's kernel driver takes an object plugged after boot: the twin of
    /// `hotBindAvailable` in `models/families/*.qnt` (`models/core/types.qnt` `FamilyParams`).
    #[must_use]
    pub const fn hot_bind_available(self) -> bool {
        matches!(
            self,
            Self::Dprc | Self::Dpni | Self::Dpmac | Self::Dpsw | Self::Dpdmux | Self::Dprtc
        )
    }
}

/// What a family's objects are to a connection, read from its endpoint surface
/// (`models/core/connect.qnt` `EndpointRole`).
///
/// For a family with a create, the role decides which verb plugs a new object (ADR-0030).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum EndpointRole {
    /// No endpoint.
    Leaf,
    /// One endpoint.
    Edge,
    /// Interfaces.
    Hub,
}

/// Every family, in `types.qnt` declaration order (`FAMILIES`). The full space
/// an object key ranges over (design D6; ADR-0004), so a caller with only a name — the
/// verify adapter deserialising `"fam": "Dprc"`, the model lint enumerating the
/// Rust copy — recovers the value by scanning it. Length-pinned to 16: a
/// seventeenth family cannot land here without the pin, [`Family::variant_name`],
/// and the model all moving together (ADR-0014).
pub const ALL_FAMILIES: [Family; 16] = [
    Family::Dprc,
    Family::Dpni,
    Family::Dpmac,
    Family::Dpbp,
    Family::Dpio,
    Family::Dpcon,
    Family::Dpmcp,
    Family::Dpseci,
    Family::Dpsw,
    Family::Dpdmux,
    Family::Dpaiop,
    Family::Dpci,
    Family::Dpdcei,
    Family::Dpdmai,
    Family::Dprtc,
    Family::Dpdbg,
];

impl fmt::Display for Family {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// The families the intent derivation emits (design D4 (ADR-0003); `types.qnt`
/// `DERIVED_FAMILIES`): the ceilings map's domain and the request/extra
/// families. `Dpmac`, `Dprtc`, `Dpdbg` are outside it — a dpmac is a port
/// anchor, dprtc.0 is pinned rather than sized, dpdbg is never derived.
pub const DERIVED_FAMILIES: [Family; 9] = [
    Family::Dprc,
    Family::Dpni,
    Family::Dpbp,
    Family::Dpio,
    Family::Dpcon,
    Family::Dpmcp,
    Family::Dpseci,
    Family::Dpsw,
    Family::Dpdmux,
];

/// A DPRC permission bit (`models/core/types.qnt` `Permission`; `dprc.md` §1).
///
/// A child DPRC is created with a set of these; which bit gates which operation
/// is an open matrix, so the model carries the whole set as one value.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub enum Permission {
    /// Spawn child containers.
    Spawn,
    /// Allocate pool objects.
    Alloc,
    /// Create and destroy objects.
    ObjCreate,
    /// Configure interrupts.
    IrqCfg,
    /// Change topology (connect/disconnect).
    TopologyChanges,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_debug_object_and_the_mac_port_live_in_the_root_only() {
        let root_only: Vec<Family> = ALL_FAMILIES.into_iter().filter(|f| f.root_only()).collect();
        assert_eq!(root_only, [Family::Dpmac, Family::Dpdbg]);
    }

    #[test]
    fn only_the_clock_and_the_debug_object_are_single() {
        let single: Vec<Family> = ALL_FAMILIES.into_iter().filter(|f| f.singleton()).collect();
        assert_eq!(single, [Family::Dprtc, Family::Dpdbg]);
    }

    #[test]
    fn only_the_portal_the_crypto_and_the_dma_drivers_take_no_new_object() {
        let boot_only: Vec<Family> = ALL_FAMILIES
            .into_iter()
            .filter(|f| f.has_kernel_driver() && !f.hot_bind_available())
            .collect();
        assert_eq!(boot_only, [Family::Dpio, Family::Dpseci, Family::Dpdmai]);
    }
}
