//! Typed, policy-free primitives for the kernel interfaces DPAA2 hardware is
//! reached through (ADR-0001 §6).
//!
//! This crate is the hexagon's lowest layer: each module speaks one kernel
//! interface (today the fsl-mc sysfs bus and the MC-portal ioctl read slice;
//! the VFIO binding and netlink link operations arrive with the changes that
//! consume them) and exposes it as plain typed operations with `std::io`
//! errors. Policy — retry, tolerance, error mapping, trait seams — belongs to
//! the adapters above (`dpaa2-mc`), never here.

pub mod command;
pub mod firmware;
pub mod frame;
pub mod handle;
pub mod portal;
pub mod sysfs;

pub use command::CommandName;
pub use firmware::{
    Asserted, AssertionRefusal, BUILT_FOR_FIRMWARE, FirmwareVersion, VersionMismatch,
};
pub use frame::{CommandId, Frame, McStatus, ResponseFrame, Token};
pub use handle::{
    Carrier, Dprc, Dpseci, Family, FamilyCommand, Handle, LeakRecord, drain_leaked_handles,
};
pub use portal::{
    ApiVersion, DpseciAttributes, DpseciRead, McPortal, Outcome, ReadResponse, TransportRefusal,
    TxQueue,
};
pub use sysfs::{ETH_DRIVER, FslMcSysfs};
