//! Migration-ledger checks: the ledger in the interface-descriptor IR export
//! (ADR-0026) is re-derived against the compiled verb vocabulary, never trusted
//! on its own (mc-portal-backend design D5).
//!
//! Command words repeat across families (every close is `0x8001`), so every
//! comparison keys on `(family, word)`.

use std::collections::{BTreeMap, HashSet};

use super::whitelist_sweep::{FAMILY_VERBS, every_word};

/// The silicon export: it carries the ledger rows.
const SILICON_JSON: &str = include_str!("../../../../data/dpaa2/lx2160a/gen/lx2160a.json");
/// The platform export: it carries the verb catalogue.
const PLATFORM_JSON: &str = include_str!("../../../../data/dpaa2/gen/dpaa2.json");

/// One ledger row, keyed `family.verb`.
struct LedgerRow {
    id: String,
    version: u8,
    backend: String,
    /// The file each evidence citation points at.
    evidence: Vec<String>,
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
            evidence: row["evidence"]
                .as_array()
                .unwrap()
                .iter()
                .map(|e| e["file"].as_str().unwrap().to_owned())
                .collect(),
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
            Some(("DPMNG", _)) => "dpmng",
            Some(("OPEN" | "GET_API_VERSION", family) | (family, _)) => family,
            None => panic!("sweep label names no family: {label}"),
        };
        assert!(
            family.starts_with("dp") && family.bytes().all(|b| b.is_ascii_lowercase()),
            "sweep label names no family: {label}"
        );
        encoded.insert((family.to_owned(), id.raw()));
    }
    // A dprc child's create/destroy also counts for its subject, the target family (mc-portal-backend design D4).
    for (_, verbs) in FAMILY_VERBS {
        for (_, id, _, subject, _) in verbs {
            encoded.insert(((*subject).to_owned(), id.raw()));
        }
    }
    encoded
}

/// Portal rows that cite no gate evidence.
fn premature_flips(ledger: &[LedgerRow]) -> Vec<String> {
    ledger
        .iter()
        .filter(|row| row.backend == "portal" && row.evidence.is_empty())
        .map(|row| row.id.clone())
        .collect()
}

/// Unreachable rows short of their structural proof: an invariant plus a
/// witnessed refusal (ADR-0026). The invariant is a docs/baseline/ citation.
fn unproven_unreachables(ledger: &[LedgerRow]) -> Vec<String> {
    ledger
        .iter()
        .filter(|row| {
            row.backend == "unreachable"
                && (row.evidence.len() < 2
                    || !row
                        .evidence
                        .iter()
                        .any(|file| file.starts_with("docs/baseline/")))
        })
        .map(|row| row.id.clone())
        .collect()
}

/// Rows still routed to restool. The campaign is terminal: tier-c-families
/// flipped the last family, so any such row is a flip-back.
fn restool_rows(ledger: &[LedgerRow]) -> Vec<String> {
    ledger
        .iter()
        .filter(|row| row.backend == "restool")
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

/// Compiled verbs with no ledger row, as `subject.name`, in sweep order.
fn rowless_verbs(ledger: &[LedgerRow]) -> Vec<String> {
    let ids: HashSet<&str> = ledger.iter().map(|row| row.id.as_str()).collect();
    FAMILY_VERBS
        .iter()
        .flat_map(|(_, verbs)| verbs.iter())
        .map(|(_, _, _, subject, name)| format!("{subject}.{name}"))
        .filter(|id| !ids.contains(id.as_str()))
        .collect()
}

/// Synthetic evidence files: a board capture and a structural invariant.
const CAPTURE: &str = "models/board/fixture.mc";
const BASELINE: &str = "docs/baseline/fixture.md";

fn row(id: &str, version: u8, backend: &str, evidence: &[&str]) -> LedgerRow {
    LedgerRow {
        id: id.to_owned(),
        version,
        backend: backend.to_owned(),
        evidence: evidence.iter().map(|&file| file.to_owned()).collect(),
    }
}

#[test]
fn the_exported_ledger_covers_the_catalogue() {
    let (ledger, catalogue) = (ledger(), catalogue());
    let ids: HashSet<&str> = ledger.iter().map(|row| row.id.as_str()).collect();
    assert_eq!(ids, catalogue.keys().map(String::as_str).collect());
}

// A misspelt name or subject drops its verb out of the ledger, so it shows up
// here (mc-portal-backend design D10).
#[test]
fn every_verb_names_its_ledger_row() {
    assert_eq!(rowless_verbs(&ledger()), Vec::<String>::new());
}

#[test]
fn the_exported_ledger_flips_no_portal_row_without_evidence() {
    assert_eq!(premature_flips(&ledger()), Vec::<String>::new());
}

#[test]
fn the_exported_ledger_rules_no_verb_unreachable_without_proof() {
    assert_eq!(unproven_unreachables(&ledger()), Vec::<String>::new());
}

#[test]
fn the_exported_ledger_routes_no_verb_to_restool() {
    assert_eq!(restool_rows(&ledger()), Vec::<String>::new());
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
        row("dpbp.open", 1, "portal", &[]),
        row("dpbp.close", 1, "portal", &[CAPTURE]),
    ];
    assert_eq!(premature_flips(&ledger), ["dpbp.open"]);
}

#[test]
fn an_unreachable_row_without_both_proofs_trips_the_unproven_check() {
    let ledger = [
        row("dpaiop.get_attributes", 1, "unreachable", &[BASELINE]),
        row("dpaiop.get_state", 1, "unreachable", &[BASELINE, CAPTURE]),
        row("dpaiop.close", 1, "unreachable", &[CAPTURE, CAPTURE]),
    ];
    assert_eq!(
        unproven_unreachables(&ledger),
        ["dpaiop.get_attributes", "dpaiop.close"]
    );
}

#[test]
fn a_restool_row_trips_the_flip_back_check() {
    let ledger = [
        row("dpbp.open", 1, "portal", &[CAPTURE]),
        row("dpbp.close", 1, "restool", &[]),
    ];
    assert_eq!(restool_rows(&ledger), ["dpbp.close"]);
}

#[test]
fn a_ledger_missing_a_compiled_verb_names_it_in_the_rowless_check() {
    let ledger: Vec<LedgerRow> = ledger()
        .into_iter()
        .filter(|row| row.id != "dpmac.get_counter")
        .collect();
    assert_eq!(rowless_verbs(&ledger), ["dpmac.get_counter"]);
}

#[test]
fn a_portal_family_verb_absent_from_the_sums_trips_the_undercount_check() {
    let ledger = [
        row("dpbp.open", 1, "portal", &[CAPTURE]),
        row("dpcon.open", 1, "restool", &[]),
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
        row("dpni.get_attr", 1, "restool", &[]),
        row("dpbp.get_attr", 1, "restool", &[]),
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

// Pins each tier-C verb's command word to the catalogue, verb by verb, with
// the 36/36 census. It backs up the undercount gate and names each drifted
// id (tier-c-families design D8).
#[test]
fn every_tier_c_verb_carries_its_catalogued_word() {
    const TIER_C: [&str; 6] = ["dpaiop", "dpci", "dpdcei", "dpdmai", "dprtc", "dpdbg"];
    let catalogue = catalogue();
    let words = every_word();
    let opened: Vec<&str> = words
        .iter()
        .filter_map(|(label, _)| label.strip_prefix("OPEN "))
        .collect();
    let mut compiled: Vec<(String, u16)> = FAMILY_VERBS
        .iter()
        .flat_map(|(_, verbs)| verbs.iter())
        .map(|(_, id, _, subject, name)| (format!("{subject}.{name}"), id.raw()))
        .collect();
    for (label, id) in &words {
        match label.split_once(' ') {
            Some(("OPEN", family)) => compiled.push((format!("{family}.open"), id.raw())),
            Some(("GET_API_VERSION", family)) => {
                compiled.push((format!("{family}.get_api_version"), id.raw()));
            }
            None if label == "CLOSE" => {
                compiled.extend(
                    opened
                        .iter()
                        .map(|family| (format!("{family}.close"), id.raw())),
                );
            }
            _ => {}
        }
    }
    compiled.retain(|(id, _)| TIER_C.contains(&family(id)));
    let red: Vec<String> = compiled
        .iter()
        .filter(|(id, word)| catalogue.get(id) != Some(word))
        .map(|(id, word)| {
            format!(
                "{id}: encoded {word:#06x}, catalogued {:?}",
                catalogue.get(id)
            )
        })
        .collect();
    assert!(red.is_empty(), "word drift: {red:#?}");
    let catalogued = catalogue
        .keys()
        .filter(|id| TIER_C.contains(&family(id)))
        .count();
    assert_eq!((compiled.len(), catalogued), (36, 36));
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
