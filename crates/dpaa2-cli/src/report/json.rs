//! The JSON form: one document per report (nested-cli task 2.1; nested-cli design D6).

use std::io::{self, Write};

use super::Report;

/// The fields every document carries first, with the report's own fields beside them.
#[derive(serde::Serialize)]
struct Envelope<'a, R> {
    kind: &'static str,
    schema_version: u32,
    #[serde(flatten)]
    report: &'a R,
}

/// The document `report` is written as, as one JSON value; `null` for a report that cannot be
/// written as JSON.
pub(super) fn document<R: Report>(report: &R) -> serde_json::Value {
    let envelope = Envelope {
        kind: R::KIND,
        schema_version: R::SCHEMA_VERSION,
        report,
    };
    serde_json::to_value(envelope).unwrap_or_default()
}

/// Writes `report` as one pretty-printed JSON document and a newline.
pub(super) fn write<R: Report>(report: &R, out: &mut dyn Write) -> io::Result<()> {
    let envelope = Envelope {
        kind: R::KIND,
        schema_version: R::SCHEMA_VERSION,
        report,
    };
    serde_json::to_writer_pretty(&mut *out, &envelope)?;
    out.write_all(b"\n")
}

#[cfg(test)]
mod tests {
    use super::write;

    crate::report::report! {
        /// One port.
        record Port { id: u32, up: bool, speed: Option<u64> }
        /// One object.
        show Object("object", 1) { identity: String, mac: Option<String>, ports: Vec<Port> }
        /// Every port.
        list Ports("port_list", 2) of Port;
    }

    fn render<R: crate::report::Report>(report: &R) -> String {
        let mut out = Vec::new();
        write(report, &mut out).unwrap();
        String::from_utf8(out).unwrap()
    }

    #[test]
    fn a_show_is_one_document_with_kind_and_version_first() {
        let object = Object {
            identity: "dpni.1".to_owned(),
            mac: None,
            ports: vec![Port {
                id: 0,
                up: true,
                speed: Some(10_000),
            }],
        };
        let text = render(&object);
        assert!(text.ends_with("}\n") && !text.ends_with("\n\n"), "{text:?}");
        let document: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(
            document,
            serde_json::json!({
                "kind": "object",
                "schema_version": 1,
                "identity": "dpni.1",
                "mac": null,
                "ports": [{ "id": 0, "up": true, "speed": 10000 }],
            })
        );
        assert!(
            text.starts_with(
                "{\n  \"kind\": \"object\",\n  \"schema_version\": 1,\n  \"identity\""
            )
        );
    }

    #[test]
    fn a_list_carries_its_rows_under_items_and_its_own_version() {
        let ports = Ports {
            items: vec![Port {
                id: 1,
                up: false,
                speed: None,
            }],
        };
        let document: serde_json::Value = serde_json::from_str(&render(&ports)).unwrap();
        assert_eq!(
            document,
            serde_json::json!({
                "kind": "port_list",
                "schema_version": 2,
                "items": [{ "id": 1, "up": false, "speed": null }],
            })
        );
    }
}
