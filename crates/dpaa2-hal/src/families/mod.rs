//! Per-family MC command vocabulary: each family's handle marker and its
//! sealed type-level verbs, filed one module per family
//! (mc-portal-backend design D1, D3, D12).
//!
//! Mirrors `dpaa2-api`'s `families/` layout so the two crates line up by path.

pub mod dpaiop;
pub mod dpbp;
pub mod dpci;
pub mod dpcon;
pub mod dpdbg;
pub mod dpdcei;
pub mod dpdmai;
pub mod dpdmux;
pub mod dpio;
pub mod dpmac;
pub mod dpmcp;
pub mod dpni;
pub mod dprc;
pub mod dprtc;
pub mod dpseci;
pub mod dpsw;
#[cfg(test)]
mod migration_ledger;
#[cfg(test)]
mod whitelist_sweep;
