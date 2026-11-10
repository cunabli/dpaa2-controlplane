//! The generic MC-portal substrate: frame codec, handles, type-level verbs,
//! firmware assertion, and the portal ioctl
//! (mc-portal-backend design D2, D3, D12).

pub mod command;
pub mod firmware;
pub mod frame;
pub mod handle;
pub mod portal;
pub mod verb;
