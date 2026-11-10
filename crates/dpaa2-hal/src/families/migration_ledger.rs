//! Migration-ledger checks: the ledger in the interface-descriptor IR export
//! (ADR-0026) is re-derived against the compiled command sums, never trusted
//! on its own (mc-portal-backend design D5).
//!
//! Command words repeat across families (every close is `0x8001`), so every
//! comparison keys on `(family, word)`.

use std::collections::{BTreeMap, HashSet};

use super::whitelist_sweep::every_word;

/// The silicon export: it carries the ledger rows.
const SILICON_JSON: &str = include_str!("../../../../data/dpaa2/lx2160a/gen/lx2160a.json");
/// The platform export: it carries the verb catalogue.
const PLATFORM_JSON: &str = include_str!("../../../../data/dpaa2/gen/dpaa2.json");

/// One ledger row, keyed `family.verb`.
struct LedgerRow {
    id: String,
    version: u8,
    backend: String,
    evidence: usize,
}

/// Catalogued verb id to its command word.
type Catalogue = BTreeMap<String, u16>;

/// Every `(family, word)` the compiled sums encode.
type Encoded = HashSet<(String, u16)>;

fn family(id: &str) -> &str {
    id.split_once('.').map_or(id, |(family, _)| family)
}

fn ledger() -> Vec<LedgerRow> {
    let ir: serde_json::Value = serde_json::from_str(SILICON_JSON).unwrap();
    ir["ledger"]
        .as_object()
        .expect("the IR exports a ledger")
        .values()
        .map(|row| LedgerRow {
            id: row["id"].as_str().unwrap().to_owned(),
            version: u8::try_from(row["version"].as_u64().unwrap()).unwrap(),
            backend: row["backend"].as_str().unwrap().to_owned(),
            evidence: row["evidence"].as_array().unwrap().len(),
        })
        .collect()
}

fn catalogue() -> Catalogue {
    let ir: serde_json::Value = serde_json::from_str(PLATFORM_JSON).unwrap();
    ir["verbs"]
        .as_object()
        .expect("the IR exports a verb catalogue")
        .iter()
        .map(|(id, verb)| {
            let word = u16::try_from(verb["word"].as_u64().unwrap()).unwrap();
            (id.clone(), word)
        })
        .collect()
}

/// The sweep's words keyed by family. The shared close counts for every
/// family the sweep opens.
fn encoded() -> Encoded {
    let words = every_word();
    let opened: Vec<&str> = words
        .iter()
        .filter_map(|(label, _)| label.strip_prefix("OPEN "))
        .collect();
    let mut encoded = Encoded::new();
    for (label, id) in &words {
        let family = match label.split_once(' ') {
            None if label == "CLOSE" => {
                for family in &opened {
                    encoded.insert(((*family).to_owned(), id.raw()));
                }
                continue;
            }
            Some(("legacy", _)) => "dpseci",
            Some(("DPMNG", _)) => "dpmng",
            Some(("OPEN" | "GET_API_VERSION", family) | (family, _)) => family,
            None => panic!("sweep label names no family: {label}"),
        };
        assert!(
            family.starts_with("dp") && family.bytes().all(|b| b.is_ascii_lowercase()),
            "sweep label names no family: {label}"
        );
        encoded.insert((family.to_owned(), id.raw()));
        // The catalogue files a child's create/destroy under its target family (mc-portal-backend design D4).
        if let Some(("dprc", variant)) = label.split_once(' ') {
            let ident: String = variant
                .chars()
                .take_while(char::is_ascii_alphanumeric)
                .collect();
            let target = ident
                .strip_prefix("Create")
                .or_else(|| ident.strip_prefix("Destroy"))
                .map(str::to_ascii_lowercase);
            if let Some(target) = target.filter(|target| target != "container") {
                assert!(
                    target.starts_with("dp") && target.bytes().all(|b| b.is_ascii_lowercase()),
                    "dprc lifecycle variant names no family: {label}"
                );
                encoded.insert((target, id.raw()));
            }
        }
    }
    encoded
}

/// Portal rows that cite no gate evidence.
fn premature_flips(ledger: &[LedgerRow]) -> Vec<String> {
    ledger
        .iter()
        .filter(|row| row.backend == "portal" && row.evidence == 0)
        .map(|row| row.id.clone())
        .collect()
}

/// Catalogued verbs of a family with any portal row that the compiled sums
/// do not encode.
fn undercounted_verbs(
    ledger: &[LedgerRow],
    catalogue: &Catalogue,
    encoded: &Encoded,
) -> Vec<String> {
    let portal: HashSet<&str> = ledger
        .iter()
        .filter(|row| row.backend == "portal")
        .map(|row| family(&row.id))
        .collect();
    catalogue
        .iter()
        .filter(|(id, word)| {
            portal.contains(family(id)) && !encoded.contains(&(family(id).to_owned(), **word))
        })
        .map(|(id, _)| id.clone())
        .collect()
}

/// Rows whose version differs from the version the compiled sums encode for
/// the same family and command base.
fn version_disagreements(
    ledger: &[LedgerRow],
    catalogue: &Catalogue,
    encoded: &Encoded,
) -> Vec<String> {
    let mut red = Vec::new();
    for row in ledger {
        let Some(&word) = catalogue.get(&row.id) else {
            continue;
        };
        for (family, sent) in encoded {
            if family == self::family(&row.id)
                && sent >> 4 == word >> 4
                && sent & 0xf != u16::from(row.version)
            {
                red.push(format!(
                    "{}: ledger v{}, encoded v{}",
                    row.id,
                    row.version,
                    sent & 0xf
                ));
            }
        }
    }
    red.sort();
    red
}

fn row(id: &str, version: u8, backend: &str, evidence: usize) -> LedgerRow {
    LedgerRow {
        id: id.to_owned(),
        version,
        backend: backend.to_owned(),
        evidence,
    }
}

#[test]
fn the_exported_ledger_covers_the_catalogue() {
    let (ledger, catalogue) = (ledger(), catalogue());
    let ids: HashSet<&str> = ledger.iter().map(|row| row.id.as_str()).collect();
    assert_eq!(ids, catalogue.keys().map(String::as_str).collect());
}

#[test]
fn the_exported_ledger_flips_no_portal_row_without_evidence() {
    assert_eq!(premature_flips(&ledger()), Vec::<String>::new());
}

#[test]
fn every_portal_family_has_every_catalogued_verb_encoded() {
    let red = undercounted_verbs(&ledger(), &catalogue(), &encoded());
    assert!(red.is_empty(), "catalogued but not encoded: {red:#?}");
}

#[test]
fn the_exported_ledger_pins_the_encoded_versions() {
    let red = version_disagreements(&ledger(), &catalogue(), &encoded());
    assert!(red.is_empty(), "version disagreements: {red:#?}");
}

#[test]
fn a_portal_row_without_evidence_trips_the_premature_flip_check() {
    let ledger = [
        row("dpbp.open", 1, "portal", 0),
        row("dpbp.close", 1, "portal", 1),
    ];
    assert_eq!(premature_flips(&ledger), ["dpbp.open"]);
}

#[test]
fn a_portal_family_verb_absent_from_the_sums_trips_the_undercount_check() {
    let ledger = [
        row("dpbp.open", 1, "portal", 1),
        row("dpcon.open", 1, "restool", 0),
    ];
    let catalogue = Catalogue::from([
        ("dpbp.open".to_owned(), 0x8041),
        ("dpbp.get_attr".to_owned(), 0x0041),
        ("dpcon.get_attr".to_owned(), 0x0041),
    ]);
    // dpcon encodes the shared get_attr word; it does not cover dpbp.
    let encoded = Encoded::from([("dpbp".to_owned(), 0x8041), ("dpcon".to_owned(), 0x0041)]);
    assert_eq!(
        undercounted_verbs(&ledger, &catalogue, &encoded),
        ["dpbp.get_attr"]
    );
}

#[test]
fn a_ledger_version_the_sums_disagree_with_trips_the_version_check() {
    let ledger = [
        row("dpni.get_attr", 1, "restool", 0),
        row("dpbp.get_attr", 1, "restool", 0),
    ];
    let catalogue = Catalogue::from([
        ("dpni.get_attr".to_owned(), 0x0041),
        ("dpbp.get_attr".to_owned(), 0x0041),
    ]);
    // Only dpni encodes the base at v3; dpbp's v1 word must not mask it.
    let encoded = Encoded::from([("dpni".to_owned(), 0x0043), ("dpbp".to_owned(), 0x0041)]);
    assert_eq!(
        version_disagreements(&ledger, &catalogue, &encoded),
        ["dpni.get_attr: ledger v1, encoded v3"]
    );
}

#[test]
fn dprc_child_lifecycle_counts_for_the_target_family() {
    let (catalogue, encoded) = (catalogue(), encoded());
    for id in ["dpbp.create", "dpseci.destroy"] {
        let word = catalogue[id];
        assert!(
            encoded.contains(&(family(id).to_owned(), word)),
            "{id} not credited"
        );
        assert!(
            encoded.contains(&("dprc".to_owned(), word)),
            "{id} lost its dprc key"
        );
    }
}
