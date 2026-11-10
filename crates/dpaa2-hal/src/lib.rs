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
    Carrier, Family, FamilyCommand, Handle, LeakRecord, drain_leaked_handles,
};
pub use crate::core::portal::{
    ApiVersion, DpseciAttributes, DpseciRead, McPortal, Outcome, ReadResponse, TransportRefusal,
    TxQueue,
};
pub use crate::core::verb::Verb;
pub use families::dpbp::{Dpbp, DpbpCommand};
pub use families::dpcon::{Dpcon, DpconCommand};
pub use families::dpdmux::{Dpdmux, DpdmuxCommand, DpdmuxCounter};
pub use families::dpio::{Dpio, DpioCommand};
pub use families::dpmac::{Dpmac, DpmacAttributes, DpmacCounter};
pub use families::dpmcp::{Dpmcp, DpmcpCommand};
pub use families::dpni::{Dpni, DpniCommand};
pub use families::dprc::{
    DpdmuxCreate, DpdmuxMethod, DpioChannelMode, DpioCreate, DpniCreate, Dprc, DprcAttributes,
    DprcConnection, DprcObject, DpseciCreate, DpswBroadcast, DpswCreate, DpswFlooding, Endpoint,
    Label, NameRefusal, ObjectType, ResourceType,
};
pub use families::dpseci::{Dpseci, DpseciCommand};
pub use families::dpsw::{Dpsw, DpswCommand, DpswCounter};
pub use sysfs::{ETH_DRIVER, FslMcSysfs};
