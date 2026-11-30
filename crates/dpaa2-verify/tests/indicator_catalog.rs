//! The indicator catalog the IR exports (ADR-0028) and the reader that consumes it must
//! agree: the on-disk export parses into exactly the minted rows, each carrying evidence, a
//! revisit trigger, and a sighting under the pinned firmware.

use std::collections::BTreeSet;

use dpaa2_verify::intent::catalog::Catalog;

/// The pinned MC firmware (ADR-0004 §4).
const PINNED_FW: &str = "10.39.0";

/// The lx2160a IR export, re-read from disk to prove the file parses.
fn ir() -> String {
    let path = format!(
        "{}/../../data/dpaa2/lx2160a/gen/lx2160a.json",
        env!("CARGO_MANIFEST_DIR")
    );
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {path}: {e}"))
}

#[test]
fn the_exported_catalog_holds_the_minted_rows() {
    let catalog = Catalog::parse(&ir()).expect("the exported catalog parses");
    let ids: BTreeSet<&str> = catalog.indicators.iter().map(|i| i.id.as_str()).collect();
    assert_eq!(
        ids,
        BTreeSet::from([
            "dprc-get-res-ids-harness-only",
            "restool-bracketing-chatter",
            "restool-label-tail",
        ])
    );
    for ind in &catalog.indicators {
        assert!(!ind.evidence.is_empty(), "{}: no evidence", ind.id);
        assert!(!ind.revisit.is_empty(), "{}: no revisit trigger", ind.id);
        assert!(
            ind.sightings.iter().any(|s| s.fw == PINNED_FW),
            "{}: no sighting under {PINNED_FW}",
            ind.id
        );
        assert_eq!(catalog.get(&ind.id), Some(ind));
    }
    assert_eq!(Catalog::load().indicators, catalog.indicators);
}

#[test]
fn a_row_missing_its_revisit_trigger_fails_parse() {
    let json = r#"{"indicators": {"x-row": {"id": "x-row", "behavior": "b",
        "evidence": [{"id": "s/c@L1"}], "sightings": [{"observed": {"id": "s/c@L1"}, "fw": "10.39.0"}]}}}"#;
    let err = Catalog::parse(json).expect_err("a row without revisit must not parse");
    assert!(err.contains("revisit"), "{err}");
}
