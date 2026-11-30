//! Typed, policy-free primitives for the kernel interfaces DPAA2 hardware is
//! reached through (ADR-0001 §6).
//!
//! This crate is the hexagon's lowest layer: each module speaks one kernel
//! interface (today the fsl-mc sysfs bus and the MC-portal ioctl read slice;
//! the VFIO binding and netlink link operations arrive with the changes that
//! consume them) and exposes it as plain typed operations with `std::io`
//! errors. Policy — retry, tolerance, error mapping, trait seams — belongs to
//! the adapters above (`dpaa2-mc`), never here.

pub mod core;
pub mod families;
pub mod sysfs;

pub use crate::core::command::CommandName;
pub use crate::core::firmware::{
    Asserted, AssertionRefusal, BUILT_FOR_FIRMWARE, FirmwareVersion, VersionMismatch,
};
pub use crate::core::frame::{CommandId, Frame, McStatus, ResponseFrame, Token};
pub use crate::core::handle::{
    Carrier, Family, Handle, LeakRecord, SESSION_REQUIRES, drain_leaked_handles,
};
pub use crate::core::portal::{ApiVersion, McPortal, TransportRefusal};
pub use crate::core::verb::{Capabilities, Rerender, Verb};
pub use families::dpaiop::{Dpaiop, DpaiopAttributes, DpaiopSlVersion};
pub use families::dpbp::Dpbp;
pub use families::dpci::{Dpci, DpciAttributes, DpciPeerAttributes};
pub use families::dpcon::Dpcon;
pub use families::dpdbg::DpdbgCreate;
pub use families::dpdcei::{Dpdcei, DpdceiAttributes};
pub use families::dpdmai::{Dpdmai, DpdmaiAttributes};
pub use families::dpdmux::{Dpdmux, DpdmuxAttributes, DpdmuxCounter};
pub use families::dpio::Dpio;
pub use families::dpmac::{Dpmac, DpmacAttributes, DpmacCounter};
pub use families::dpmcp::Dpmcp;
pub use families::dpni::{Dpni, DpniAttributes, DpniLinkState};
pub use families::dprc::{
    DpaiopCreate, DpciCreate, DpdceiCreate, DpdmaiCreate, DpdmuxCreate, DpdmuxMethod,
    DpioChannelMode, DpioCreate, DpniCreate, Dprc, DprcAttributes, DprcConnection, DprcObject,
    DprcResIdsRange, DpseciCreate, DpswBroadcast, DpswCreate, DpswFlooding, Endpoint, Label,
    NameRefusal, ObjectType, ResourceType,
};
pub use families::dprtc::{Dprtc, DprtcAttributes};
pub use families::dpseci::{Dpseci, DpseciAttributes, TxQueue};
pub use families::dpsw::{Dpsw, DpswAttributes, DpswCounter, DpswTaildrop};
pub use sysfs::{ETH_DRIVER, FslMcSysfs};
