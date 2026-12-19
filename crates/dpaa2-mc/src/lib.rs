//! Southbound `restool`/sysfs backend for DPAA2 provisioning.
//!
//! This crate is the hexagon's southbound adapter: it implements the neutral
//! [`dpaa2_api::contract::McControl`] and [`dpaa2_api::contract::KernelControl`] trait seams over
//! `restool` v2.4 and the fsl-mc sysfs bus (through the `dpaa2-hal`
//! primitives), so the pure core can drive real hardware without depending on
//! either. It introduces **no `unsafe` code**.
//!
//! The implementation lives in dedicated modules; this file only wires them up and
//! re-exports the public surface:
//! - [`restool`]: the [`RestoolMc`] MC shim and command recipe.
//! - [`dispatch`]: the [`DispatchMc`] verb-owner router between restool and portal (mc-portal-backend design D5).
//! - [`kernel`]: the [`SysfsKernel`] netdev/bind adapter.
//! - [`pool`]: the pool-family delta→id dispatch edge (pool-objects design D2).
//! - [`populate`]: child-container population + the VFIO handoff (pool-objects task 3.3).
//! - [`portal`]: portal-backed observation over the typed send seam (mc-portal-backend design D13).
//! - [`portal_backend`]: the portal-backed [`McControl`](dpaa2_api::contract::McControl) (mc-portal-backend design D13).
//! - [`portal_judgment`]: static disambiguation of portal refusals (mc-portal-backend design D9).
//! - [`probe`]: the kernel root-bind read-back, judged per-target (pool-objects task 3.2).
//! - `retry`: the one bounded busy-retry loop both backends ride (portal-evidence-hardening D1).
//! - [`runner`]: the [`Runner`] seam and its `restool` process implementation.
//! - [`parse`]: pure parsers for `restool` output.
//! - [`wire`]: the restool leg of the wire-primitive port (mc-portal-backend design D16).

pub mod dispatch;
/// The refusal-equivalence vocabulary: the six verdicts a restool and a portal leg of
/// one refusal stand in (mc-portal-backend design D14).
pub mod equivalence;
#[cfg(test)]
mod error_surface;
pub mod kernel;
pub mod parse;
pub mod pool;
pub mod populate;
pub mod portal;
pub mod portal_backend;
pub mod portal_judgment;
pub mod probe;
pub mod restool;
mod retry;
pub mod runner;
pub mod wire;

pub use dispatch::{Backend, DispatchMc, LEDGER_PROJECTION};
pub use kernel::SysfsKernel;
pub use pool::{PoolDispatch, create_dpio_seat, default_dpio_cfg, dispatch_pool_deltas};
pub use populate::{
    ChildPopulation, dispatch_child_population, observe_link_census, plan_child_population,
    vfio_handoff,
};
pub use portal_backend::{
    BUILT_FOR_FIRMWARE, PortalMc, ProbeAct, ReopeningPortal, probe_root_device,
};
pub use probe::observe_bind_probe;
pub use restool::{DEFAULT_CONTAINER, DpseciObservation, DpseciReadout, RestoolMc, ceiling_of};
pub use runner::{RestoolRunner, RunOutcome, Runner};
