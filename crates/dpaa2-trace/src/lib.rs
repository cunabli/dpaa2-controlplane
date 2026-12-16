//! Wire witnesses of a run: what crossed the MC portal, in order (ADR-0027).
//!
//! "Trace" means the model-based-testing object: an ordered, replayable record
//! of what a run did, which a model checks and a harness replays. This crate is
//! never a diagnostics or span framework. It is the dynamic dual of the
//! interface-descriptor IR (ADR-0026): the IR says what the interface is, a
//! [`Capture`] says what happened on the wire.
//!
//! The crate is a zero-dependency leaf below `dpaa2-api`. An emitter that needs
//! an external dependency lives here behind a cargo feature; an emitter that
//! needs a sibling workspace crate lives in that sibling (ADR-0027).

pub mod core;

/// Exporters that need an external dependency, each behind its cargo feature (ADR-0027).
#[cfg(feature = "json")]
pub mod export {
    pub mod json;
}

pub use crate::core::capture::{Attempt, Capture, CaptureLog, CaptureSource, Outcome, Provenance};
pub use crate::core::export::{Exporter, SharedExporter};
