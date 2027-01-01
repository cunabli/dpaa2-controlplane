//! The four hand-maintained ledgers — `models/COVERAGE.md`, the
//! `docs/baseline/dp*.md` invariant tables, `models/board/README.md`'s
//! suite ledger, and `docs/ROADMAP.md` — must agree on what is modeled,
//! deferred, and board-settled, and on which suite and owning change each
//! candidate names. Drift here silently misleads a reviewer about what
//! the board has actually settled, so it fails here instead. The real
//! files are read from the repo root; `dir_exists` checks the on-disk
//! `models/board/<id>/` directory the suite ledger promises.

use std::path::{Path, PathBuf};

use dpaa2_verify::board::ledger::{
    Coverage, LintInput, lint, parse_baseline_table, parse_coverage, parse_register, parse_roadmap,
    parse_scenario_ids, parse_suite_ledger,
};
use dpaa2_verify::board::verdict::{Index, parse_index, unstamped};
use dpaa2_verify::intent::lint::intent_lint;

/// The repository root, two levels above this crate's manifest.
fn repo_root() -> PathBuf {
    PathBuf::from(format!("{}/../..", env!("CARGO_MANIFEST_DIR")))
}

fn read(root: &Path, rel: &str) -> String {
    let path = root.join(rel);
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()))
}

#[test]
fn the_four_ledgers_agree() {
    let root = repo_root();

    let coverage_md = read(&root, "models/COVERAGE.md");
    let coverage: Coverage = parse_coverage(&coverage_md).expect("parse COVERAGE.md");

    // Every family file except the non-invariant docs.
    let skip = [
        "object-model",
        "reference-environment",
        "_template",
        "traffic-inventory",
    ];
    let mut baseline: Vec<(String, String)> = Vec::new();
    let baseline_dir = root.join("docs/baseline");
    for entry in std::fs::read_dir(&baseline_dir).expect("docs/baseline") {
        let path = entry.expect("entry").path();
        let stem = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or_default();
        let is_md = path.extension().and_then(|e| e.to_str()) == Some("md");
        if !is_md || skip.contains(&stem) {
            continue;
        }
        let md = std::fs::read_to_string(&path).expect("read baseline");
        baseline.extend(parse_baseline_table(&md));
    }

    let suites = parse_suite_ledger(&read(&root, "models/board/README.md"));
    let roadmap = parse_roadmap(&read(&root, "docs/ROADMAP.md"));
    let scenarios = parse_scenario_ids(&read(&root, "docs/baseline/traffic-inventory.md"));

    let board = root.join("models/board");
    let index: Index =
        parse_index(&read(&root, "models/board/VERDICTS.json")).expect("parse VERDICTS.json");
    let register = parse_register(&read(&root, "docs/baseline/mc-status.md"));
    let dir_exists = move |id: &str| board.join(id).is_dir();

    let input = LintInput {
        coverage: &coverage,
        baseline: &baseline,
        suites: &suites,
        roadmap: &roadmap,
        scenarios: &scenarios,
        index: &index,
        register: &register,
        dir_exists: &dir_exists,
    };

    let findings = lint(&input);
    assert!(
        findings.is_empty(),
        "ledger lint found {} disagreement(s):\n{}",
        findings.len(),
        findings.join("\n")
    );
}

/// The sustained root-portal contention row renders as a named unknown with
/// its trigger stated, never a pass, until a sitting witnesses it
/// (mc-portal-backend mbt-harness spec, "Contention stays an honest unknown
/// until sat").
#[test]
fn the_contention_row_stays_an_honest_unknown_until_sat() {
    let suites = parse_suite_ledger(&read(&repo_root(), "models/board/README.md"));
    let (_, status) = suites
        .iter()
        .find(|(id, _)| id == "V-CONTENTION-1")
        .expect("V-CONTENTION-1 suite ledger row");
    assert!(status.contains("named unknown"), "{status}");
    assert!(status.contains("trigger"), "{status}");
    assert!(!status.contains("**passed**"), "{status}");
}

/// The intent-layer copies (design-D9 for `models/intent/`): the `refuse.qnt`
/// refusal and warning vocabularies, the `invariants.qnt` plan invariants, the
/// `match.qnt` identity-across-time laws, `intent_raw.qnt`'s `FAMILY_NAMES` and
/// its three raw-surface laws, and the scenario file set are the truth;
/// `alphabet.qnt`'s witnesses, `COVERAGE.md`'s intent, identity-laws and
/// raw-surface-laws sections, ADR-0013 §5/§6/§7, the `dpaa2_api` `Warning` list
/// and lowercase `Family::as_str` names, the `.qnt`/`.toml` pairing, and the R17
/// matcher rung → witness ledger (each `match.qnt` stage to a live run, twin,
/// trace, sweep witness, or honesty entry) are copies that drift, so a
/// disagreement fails here (ADR-0014, ADR-0002 §2).
#[test]
fn the_intent_copies_agree() {
    let root = repo_root();

    let refuse = read(&root, "models/intent/refuse.qnt");
    let types = read(&root, "models/core/types.qnt");
    let intent_raw = read(&root, "models/intent/intent_raw.qnt");
    let alphabet = read(&root, "models/intent/alphabet.qnt");
    let invariants = read(&root, "models/intent/invariants.qnt");
    let match_qnt = read(&root, "models/intent/match.qnt");
    let edits_qnt = read(&root, "models/intent/edits.qnt");
    let matcher_rs = read(&root, "crates/dpaa2-api/src/plan/matcher.rs");
    let coverage = read(&root, "models/COVERAGE.md");
    let adr = read(&root, "docs/adr/0013-accepted-intent-vocabulary.md");

    // The scenario file set, as same-stem `.qnt` / `.toml` lists.
    let mut qnt_stems: Vec<String> = Vec::new();
    let mut toml_stems: Vec<String> = Vec::new();
    for entry in std::fs::read_dir(root.join("models/intent/scenarios")).expect("scenarios") {
        let path = entry.expect("entry").path();
        let stem = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or_default()
            .to_owned();
        match path.extension().and_then(|e| e.to_str()) {
            Some("qnt") => qnt_stems.push(stem),
            Some("toml") => toml_stems.push(stem),
            _ => {}
        }
    }

    // The frozen trace stems the R17 rung ledger may name as witnesses.
    let edits_trace_stems: Vec<String> = std::fs::read_dir(root.join("models/traces/intent"))
        .expect("models/traces/intent")
        .filter_map(|e| {
            let name = e.expect("entry").file_name().into_string().ok()?;
            name.strip_suffix(".itf.json").map(str::to_owned)
        })
        .collect();

    // The Rust domain copies: the `dpaa2_api::intent::refuse::Refusal` name list, the
    // `dpaa2_api::core::family::Family` variant set, the `dpaa2_api::intent::refuse::Warning` name list, and
    // the lowercase `Family::as_str` family names (ADR-0014 R14).
    let rust_families: Vec<&str> = dpaa2_api::core::family::ALL_FAMILIES
        .iter()
        .map(|f| f.variant_name())
        .collect();
    let rust_family_strs: Vec<&str> = dpaa2_api::core::family::ALL_FAMILIES
        .iter()
        .map(|f| f.as_str())
        .collect();

    let findings = intent_lint(
        &refuse,
        &types,
        &intent_raw,
        &alphabet,
        &invariants,
        &match_qnt,
        &edits_qnt,
        &matcher_rs,
        &coverage,
        &adr,
        &qnt_stems,
        &toml_stems,
        &edits_trace_stems,
        &dpaa2_api::intent::refuse::REFUSAL_VARIANTS,
        &rust_families,
        &dpaa2_api::intent::refuse::WARNING_VARIANTS,
        &rust_family_strs,
    );
    assert!(
        findings.is_empty(),
        "intent copy lint found {} disagreement(s):\n{}",
        findings.len(),
        findings.join("\n")
    );
}

/// Each family's endpoint role in the library is the one its model's `endpointPorts` gives, by
/// the rule of `models/core/connect.qnt` `endpointRole`: none a leaf, one an edge, more a hub
/// (ADR-0030).
#[test]
fn every_family_takes_the_role_its_model_endpoint_ports_give() {
    use dpaa2_api::core::family::{ALL_FAMILIES, EndpointRole};
    let root = repo_root();
    let mut findings = Vec::new();
    for family in ALL_FAMILIES {
        let rel = format!("models/families/{family}.qnt");
        let ports: Vec<u32> = read(&root, &rel)
            .lines()
            .filter_map(|line| line.trim().strip_prefix("endpointPorts:"))
            .filter_map(|value| value.split(',').next()?.trim().parse().ok())
            .collect();
        let [ports] = ports[..] else {
            findings.push(format!(
                "{rel}: {} endpointPorts fields, not one",
                ports.len()
            ));
            continue;
        };
        let role = match ports {
            0 => EndpointRole::Leaf,
            1 => EndpointRole::Edge,
            _ => EndpointRole::Hub,
        };
        if family.endpoint_role() != role {
            findings.push(format!(
                "{family}: the library says {:?}, the model's endpointPorts {ports} says {role:?}",
                family.endpoint_role()
            ));
        }
    }
    assert!(findings.is_empty(), "{}", findings.join("\n"));
}

/// Each family's kernel-driver facts in the library are the model's `hasKernelDriver` and
/// `hotBindAvailable` (object-mutations task 3.10).
#[test]
fn every_family_states_the_kernel_driver_facts_its_model_states() {
    use dpaa2_api::core::family::ALL_FAMILIES;
    let root = repo_root();
    let mut findings = Vec::new();
    for family in ALL_FAMILIES {
        let rel = format!("models/families/{family}.qnt");
        let text = read(&root, &rel);
        let facts = [
            ("hasKernelDriver:", family.has_kernel_driver()),
            ("hotBindAvailable:", family.hot_bind_available()),
        ];
        for (field, library) in facts {
            let values: Vec<bool> = text
                .lines()
                .filter_map(|line| line.trim().strip_prefix(field))
                .filter_map(|value| value.split(',').next()?.trim().parse().ok())
                .collect();
            match values[..] {
                [model] if model == library => {}
                [model] => findings.push(format!(
                    "{family}: the library says {library}, the model's {field} says {model}"
                )),
                _ => findings.push(format!("{rel}: {} {field} fields, not one", values.len())),
            }
        }
    }
    assert!(findings.is_empty(), "{}", findings.join("\n"));
}

/// Every committed bank entry since the archive-stamp floor names its durable
/// raw record (portal-evidence-hardening design D7; bead dpaa2-controlplane-ova.4).
#[test]
fn every_bank_since_the_floor_carries_an_archive_stamp() {
    let index = parse_index(&read(&repo_root(), "models/board/VERDICTS.json"))
        .expect("parse VERDICTS.json");
    assert_eq!(unstamped(&index), Vec::<String>::new());
}

#[test]
fn an_unstamped_bank_is_refused_by_its_bank_id() {
    let json = r#"{"V-X-1":{"V-X-1-rev2":{"pass":true,"date":"2026-11-29","kind":"batch",
        "revision":2,"steps":"3/3","source_hash":"fnv1a64:0","hook":null,"archive":null}}}"#;
    let index = parse_index(json).expect("parse fixture");
    assert_eq!(unstamped(&index), ["V-X-1 V-X-1-rev2"]);
}
