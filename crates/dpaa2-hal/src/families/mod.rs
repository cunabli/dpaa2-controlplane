//! Per-family MC command vocabulary: each family's handle marker and its
//! sealed command sum, filed one module per family as the families land
//! (mc-portal-backend design D1, D3).
//!
//! Mirrors `dpaa2-api`'s `families/` layout so the two crates line up by path.

pub mod dpbp;
pub mod dpcon;
pub mod dpdmux;
pub mod dpio;
pub mod dpmac;
pub mod dpmcp;
pub mod dpni;
pub mod dprc;
pub mod dpseci;
pub mod dpsw;
#[cfg(test)]
mod migration_ledger;
#[cfg(test)]
mod whitelist_sweep;
