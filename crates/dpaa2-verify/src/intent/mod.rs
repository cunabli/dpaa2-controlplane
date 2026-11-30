//! The intent-layer half of the harness: the frozen-ITF trace readers for the
//! intent, raw-surface, edits, and dprc-lifecycle alphabets, and the intent-layer
//! copy lint (R11–R16).

/// The indicator catalog reader (trace-consolidation task 4.1): known firmware behavior as
/// typed rows from the IR export (ADR-0028).
pub mod catalog;
/// The lifecycle step relation over a lifted trace (trace-consolidation task 3.1): per-step
/// admission re-derived from the core-machine guards, unknowns named (ADR-0025 §2).
pub mod conformance;
/// Refusal disposition (trace-consolidation task 4.2): a refused step matches the indicator
/// catalog as a sighting before it files a finding (ADR-0028).
pub mod disposition;
/// Reader for frozen dpdmux-lifecycle ITF traces (dpdmux-typestate task 8.1); the
/// create-configure stepped-machine twin of [`dpsw_itf`], replayed by `tests/dpdmux_replay.rs`.
pub mod dpdmux_itf;
/// Reader for frozen dpio-lifecycle ITF traces (pool-objects task 4.1); the seat-typed
/// stepped-machine twin of [`pool_itf`], replayed by `tests/dpio_replay.rs`.
pub mod dpio_itf;
/// Reader for frozen dpmac-lifecycle ITF traces (dpmac-typestate task 2.3); the boot-born-offer
/// stepped-machine twin of [`dpni_itf`], replayed by `tests/dpmac_replay.rs`.
pub mod dpmac_itf;
/// Reader for frozen dpni create-surface ITF traces (dpni-typestate task 5.1); the
/// stepped-machine twin of [`dprc_itf`], replayed by `tests/dpni_replay.rs`.
pub mod dpni_itf;
/// Reader for frozen dprc-lifecycle ITF traces (2026-09-15-dprc-encapsulation task 2.3); the
/// stepped-machine twin of [`intent_itf`], replayed by `tests/dprc_replay.rs`.
pub mod dprc_itf;
/// Reader for frozen dpseci create-surface ITF traces (dpseci-typestate task 2.3); the
/// create-surface twin of [`dpni_itf`], replayed by `tests/dpseci_replay.rs`.
pub mod dpseci_itf;
/// Reader for frozen dpsw-lifecycle ITF traces (dpsw-typestate task 6.1); the
/// create-plus-pool stepped-machine twin of [`dpseci_itf`], replayed by `tests/dpsw_replay.rs`.
pub mod dpsw_itf;
pub mod edits_itf;
pub mod intent_itf;
/// The journal→action lift (trace-consolidation task 2.1): a recorded run's journal as a
/// lifecycle-alphabet trace, verbs resolved against the ioctl policy (ADR-0025 §1/§2).
pub mod lift;
/// Reader for frozen link-lifecycle ITF traces (cross-dprc-links task 4.1); the dpni↔dpni wire
/// stepped-machine twin of [`dpmac_itf`], replayed by `tests/link_replay.rs`.
pub mod link_itf;
/// The intent-layer copy lint (R11–R16): every ADR/COVERAGE enumeration that
/// restates the `models/intent/` model is a linted copy, cross-checked here so a
/// drift fails in CI (ADR-0014).
pub mod lint;
/// The orchestration step relation over a lifted trace (trace-consolidation task 3.2): the
/// model's journal projection, per-step admission re-derived, unknowns named (ADR-0025 §2).
pub mod orchestration;
/// Reader and registry twin for frozen orchestration ITF traces (resource-aware-orchestration task 3.2);
/// the census-schema projection twin of [`dpsw_itf`], replayed by `tests/orchestration_replay.rs`,
/// with [`orchestration_itf::row_set_findings`] reconciling the dispatch's row set against
/// `pipeline.qnt`'s `TABLE`.
pub mod orchestration_itf;
/// Reader for frozen pool-lifecycle ITF traces (pool-objects task 4.1); the allocator-custody
/// stepped-machine twin of [`dpni_itf`], replayed by `tests/pool_replay.rs`.
pub mod pool_itf;
/// Trace promotion and frozen replay (trace-consolidation task 5.1): an admitted run freezes
/// with its verdict recorded, and replay re-derives it, a refusal gating as a regression
/// (ADR-0025 §4).
pub mod promotion;
/// Reader, TOML emitter, and verdict matcher for frozen raw-conformance ITF
/// traces (intent-layer task 3.3e).
pub mod raw_itf;
/// Offline conformance triage (trace-consolidation task 5.2): a journal witness is admitted
/// and promoted, or its refusal lands as a sighting or a finding, never a build failure
/// (ADR-0025 §3/§4, ADR-0028).
pub mod triage;
/// The journal witness (trace-consolidation task 5.2): a board drive's run journal frozen as
/// a results-dir file for offline judgment (ADR-0027).
pub mod witness;
