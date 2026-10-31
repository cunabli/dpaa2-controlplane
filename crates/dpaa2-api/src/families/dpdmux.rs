//! The dpdmux vocabulary the shared-uplink derivation reads — the Rust twin of the
//! steering matrix and create block in `models/families/dpdmux.qnt` module
//! `dpdmux_lifecycle` (design D5 (dpdmux-typestate)).
//!
//! Filed under `families/` so the path mirrors the model one-to-one (ADR-0018). Only
//! the intent-path slice lands here: the owner/method matrix (DPDMUX-I1) and the
//! create block the compiler derives. The census, the immutability refusal, and the
//! plan land with the reconciler (dpdmux-typestate task 4.1).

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
}
