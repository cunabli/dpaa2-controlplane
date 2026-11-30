//! The journal witness (trace-conformance spec; ADR-0025 §2, ADR-0027; bead
//! dpaa2-controlplane-4dy6.13): a board drive's run journal frozen as a results-dir file,
//! judged later offline. Unlike a promoted trace it carries no verdict and freezes whatever
//! the run did, refused futures included.
//!
//! The rows are the promoted trace's own rows, so the two files share one vocabulary.

use dpaa2_api::plan::rollback::RunJournal;
use dpaa2_trace::Provenance;
use serde::{Deserialize, Serialize};

use crate::intent::promotion::{self, EntryDto, ProvenanceDto};

/// The schema tag every journal witness carries.
const SCHEMA: &str = "dpaa2-verify/journal-witness/v1";

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct JournalWitness {
    schema: String,
    provenance: ProvenanceDto,
    journal: Vec<EntryDto>,
}

/// The witness file bytes for `journal`: pretty JSON, newline-terminated.
///
/// # Errors
///
/// Returns the serde error.
pub fn to_json(provenance: Provenance, journal: &RunJournal) -> Result<String, String> {
    let witness = JournalWitness {
        schema: SCHEMA.to_owned(),
        provenance: provenance.into(),
        journal: promotion::entries(journal),
    };
    serde_json::to_string_pretty(&witness)
        .map(|s| s + "\n")
        .map_err(|e| format!("journal witness: {e}"))
}

/// Rebuilds the run journal and its provenance from a witness file.
///
/// # Errors
///
/// Names what refused: an unknown variant or field, a bad frame, or a schema mismatch.
pub fn parse(text: &str) -> Result<(RunJournal, Provenance), String> {
    let witness: JournalWitness =
        serde_json::from_str(text).map_err(|e| format!("journal witness: {e}"))?;
    if witness.schema != SCHEMA {
        return Err(format!(
            "journal witness: schema `{}`, expected `{SCHEMA}`",
            witness.schema
        ));
    }
    Ok((
        promotion::rebuild(&witness.journal),
        witness.provenance.into(),
    ))
}
