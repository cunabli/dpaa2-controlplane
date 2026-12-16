//! The Trace as one JSON document, for a file a person or a program reads (ADR-0027).

use std::fmt::Write as _;

use crate::core::capture::{Attempt, Outcome, Provenance};
use crate::core::export::Exporter;

/// Collects attempts in wire order and finishes into the `trace` document.
#[derive(Debug, Default)]
pub struct JsonExporter {
    attempts: Vec<Attempt>,
}

impl JsonExporter {
    /// The document text: pretty JSON with its keys in declared order, ending in a newline.
    #[must_use]
    pub fn finish(self) -> String {
        let mut text = String::from("{\n  \"kind\": \"trace\",\n  \"schema_version\": 1,\n");
        if self.attempts.is_empty() {
            text.push_str("  \"attempts\": []\n}\n");
            return text;
        }
        text.push_str("  \"attempts\": [\n");
        for (index, attempt) in self.attempts.iter().enumerate() {
            if index > 0 {
                text.push_str(",\n");
            }
            row(&mut text, attempt);
        }
        text.push_str("\n  ]\n}\n");
        text
    }
}

impl Exporter for JsonExporter {
    fn export(&mut self, attempts: &[Attempt]) {
        self.attempts.extend_from_slice(attempts);
    }
}

/// Writes one attempt row, indented as an element of `attempts`.
fn row(text: &mut String, attempt: &Attempt) {
    let outcome = match attempt.outcome {
        Outcome::Answered(response) => format!("\"answered\": \"{}\"", hex(&response)),
        Outcome::Refused { errno } => {
            format!("\"refused\": {{\n          \"errno\": {errno}\n        }}")
        }
    };
    let _ = write!(
        text,
        "    {{\n      \"seq\": {},\n      \"family\": {},\n      \"verb\": {},\n      \
         \"provenance\": \"{}\",\n      \"command\": \"{}\",\n      \"outcome\": {{\n        \
         {outcome}\n      }}\n    }}",
        attempt.seq,
        string(attempt.family),
        string(attempt.verb),
        provenance(attempt.provenance),
        hex(&attempt.command),
    );
}

/// `text` as a JSON string literal.
fn string(text: &str) -> String {
    serde_json::to_string(text).unwrap_or_default()
}

fn provenance(provenance: Provenance) -> &'static str {
    match provenance {
        Provenance::ObservedLive => "observed_live",
        Provenance::ObservedFake => "observed_fake",
        Provenance::DecodedCorpus => "decoded_corpus",
        Provenance::Synthetic => "synthetic",
    }
}

fn hex(frame: &[u8; 64]) -> String {
    let mut text = String::with_capacity(128);
    for byte in frame {
        let _ = write!(text, "{byte:02x}");
    }
    text
}

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use super::JsonExporter;
    use crate::core::capture::{CaptureLog, Provenance};
    use crate::core::export::Exporter;

    fn document(exporter: JsonExporter) -> Value {
        let text = exporter.finish();
        assert!(text.ends_with("}\n"), "{text}");
        assert!(
            text.starts_with(
                "{\n  \"kind\": \"trace\",\n  \"schema_version\": 1,\n  \"attempts\": ["
            ),
            "{text}"
        );
        serde_json::from_str(&text).unwrap()
    }

    #[test]
    fn an_answered_attempt_carries_both_frames_in_hex() {
        let mut log = CaptureLog::new(Provenance::ObservedLive);
        log.append([0xab; 64], [0x01; 64], "dprc", "open");
        let mut exporter = JsonExporter::default();
        exporter.export(&log.drain_attempts());
        let document = document(exporter);
        assert_eq!(document["kind"], "trace");
        assert_eq!(document["schema_version"], 1);
        let row = &document["attempts"][0];
        assert_eq!(row["seq"], 0);
        assert_eq!(
            (&row["family"], &row["verb"]),
            (&"dprc".into(), &"open".into())
        );
        assert_eq!(row["provenance"], "observed_live");
        assert_eq!(row["command"], "ab".repeat(64));
        assert_eq!(
            row["outcome"],
            serde_json::json!({ "answered": "01".repeat(64) })
        );
    }

    #[test]
    fn a_refused_attempt_carries_its_errno() {
        let mut log = CaptureLog::new(Provenance::Synthetic);
        log.refuse([0; 64], 16, "dprc", "close");
        let mut exporter = JsonExporter::default();
        exporter.export(&log.drain_attempts());
        let document = document(exporter);
        let row = &document["attempts"][0];
        assert_eq!(row["provenance"], "synthetic");
        assert_eq!(
            row["outcome"],
            serde_json::json!({ "refused": { "errno": 16 } })
        );
    }

    #[test]
    fn no_attempt_is_a_valid_document() {
        let document = document(JsonExporter::default());
        assert_eq!(document["attempts"], serde_json::json!([]));
    }

    #[test]
    fn two_batches_keep_wire_order() {
        let mut log = CaptureLog::new(Provenance::ObservedFake);
        let mut exporter = JsonExporter::default();
        log.append([0; 64], [0; 64], "dprc", "open");
        log.refuse([0; 64], 16, "dprc", "close");
        exporter.export(&log.drain_attempts());
        log.append([0; 64], [0; 64], "dprc", "close");
        exporter.export(&log.drain_attempts());
        let document = document(exporter);
        let seqs: Vec<&Value> = document["attempts"]
            .as_array()
            .unwrap()
            .iter()
            .map(|row| &row["seq"])
            .collect();
        assert_eq!(seqs, [0, 1, 2]);
    }
}
