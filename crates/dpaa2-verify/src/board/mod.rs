//! The board-suite half of the harness: the restool adapter and driver, the
//! read-back snapshot and coded safety envelope, the batch-suite generator, the
//! machine-readable verdicts, and the four-ledger cross-check (R1–R10).

pub mod adapter;
/// The passive ioctl-payload capture tap: the corpus parser and the recorder
/// seam (dpsw-typestate D7; ADR-0004 §6/§8).
pub mod capture;
/// The offline byte-differential over the banked capture corpus
/// (mc-portal-backend design D15).
pub mod differential;
pub mod driver;
/// The read-only fit-check emitter: renders a board sitting from a probe
/// plan (2026-08-30-verify-foundation task 4.1, 2026-08-22-restool-baseline design D12).
pub mod fitcheck;
pub mod generate;
/// The fsl-mc ioctl command-id policy as code (2026-08-30-verify-foundation task 6.5).
pub mod ioctlpolicy;
/// Cross-checks the hand-maintained coverage/baseline/suite/roadmap docs.
pub mod ledger;
/// The live two-run differential (mc-portal-backend design D7).
pub mod livediff;
/// The MC command status table as code (2026-08-30-verify-foundation task 6.4).
pub mod mcstatus;
/// The capture-tap referee: tap payloads against the journal's sent frames
/// (mc-portal-backend design D10).
pub mod referee;
/// The refusal differential: a tapped refusal against the inferred status
/// (tier-c-families design D6).
pub mod refusal;
pub mod replay;
pub mod safety;
pub mod snapshot;
/// Typed teardown for automated board runs (mc-portal-backend design D17).
pub mod teardown;
/// Machine-readable verdicts and their per-suite index (2026-08-30-verify-foundation task 6.2).
pub mod verdict;
