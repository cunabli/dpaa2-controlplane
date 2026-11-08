//! The ioctl policy the IR exports (ADR-0026) and the code that resolves
//! against it must agree, so a drift fails here rather than surprising an
//! operator when the kernel refuses a command the policy said was fine.
//!
//! Three cross-checks: the IR verb keys match the generated Quint
//! `VERB_CMDIDS` keys (the model owns the same catalogue); every verb row's
//! command ids recompute through the whitelist to a non-refusal verdict;
//! the probes are refused by that same whitelist. A fourth asserts the operator note reaches a suite
//! whose steps need `CAP_NET_ADMIN`.

use std::collections::{BTreeMap, BTreeSet};

use dpaa2_verify::board::adapter::{CreateArgs, parse_mbt_trace};
use dpaa2_verify::board::generate::{RecoveryGuarantee, SuiteKind, SuiteSpec, generate};
use dpaa2_verify::board::ioctlpolicy::{Whitelist, parse_outside, parse_verbs};
use dpaa2_verify::board::safety::{RunClass, TrafficClass};

/// One IR export (ADR-0026), re-read from disk to prove the file parses.
fn ir(rel: &str) -> String {
    let path = format!("{}/../../data/dpaa2/{rel}", env!("CARGO_MANIFEST_DIR"));
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {path}: {e}"))
}

/// The kernel whitelist export.
fn whitelist() -> Whitelist {
    Whitelist::parse(&ir("lx2160a/gen/lx2160a.json"))
}

/// The verbs/probes/invocations export.
fn verbs_json() -> String {
    ir("gen/dpaa2.json")
}

#[test]
fn ir_verb_keys_match_the_quint_verb_catalogue() {
    // The IR verb keys and the generated Quint `VERB_CMDIDS` keys come
    // from one generator run, so they must agree: the model owns the same
    // verb→cmdid catalogue the Rust side reads out of the IR export (ADR-0026).
    let ir_keys: BTreeSet<String> = parse_verbs(&verbs_json(), &whitelist())
        .into_iter()
        .map(|r| r.key)
        .collect();

    let qnt_path = format!(
        "{}/../../models/core/ioctl_policy.qnt",
        env!("CARGO_MANIFEST_DIR")
    );
    let qnt = std::fs::read_to_string(&qnt_path).unwrap_or_else(|e| panic!("read {qnt_path}: {e}"));
    // The generator writes each entry as `    "<key>" -> Set(…)`; PROBES
    // entries render `"<id>" -> 0x…` and carry no `Set`, so keying on
    // ` -> Set` selects the VERB_CMDIDS block only.
    let qnt_keys: BTreeSet<String> = qnt
        .lines()
        .filter_map(|l| {
            let l = l.trim_start();
            let rest = l.strip_prefix('"')?;
            let (key, tail) = rest.split_once('"')?;
            tail.trim_start()
                .starts_with("-> Set")
                .then(|| key.to_owned())
        })
        .collect();

    assert_eq!(
        ir_keys, qnt_keys,
        "IR verb keys and ioctl_policy.qnt VERB_CMDIDS keys disagree"
    );
}

#[test]
fn every_table_verdict_recomputes_from_the_whitelist() {
    let wl = whitelist();
    assert!(
        !wl.entries.is_empty(),
        "the exported IR JSON (ADR-0026) carried no whitelist rows"
    );

    for row in parse_verbs(&verbs_json(), &wl) {
        assert!(
            !row.verdict.contains("refused"),
            "verb {:?} resolves to a refusal: {}",
            row.key,
            row.verdict
        );
        // Only `dprc sync` lists no command ids; `dprc generate-dpl` carries
        // its full call ids in the IR export and is recomputed like any row.
    }
}

#[test]
fn dpsw_verbs_resolve_through_the_whitelist() {
    // The three dpsw verbs the shim now emits (dpsw-typestate task 4.1) must each resolve to
    // an accepted §1 whitelist row, or the kernel refuses a command the shim drives.
    use dpaa2_verify::board::ioctlpolicy::Verdict;
    let wl = whitelist();
    let verbs = parse_verbs(&verbs_json(), &wl);
    for key in ["dpsw create", "dpsw destroy", "dpsw info"] {
        let row = verbs
            .iter()
            .find(|r| r.key == key)
            .unwrap_or_else(|| panic!("no §2 verb row for {key:?}"));
        assert!(!row.cmdids.is_empty(), "{key:?} lists no command ids");
        for &id in &row.cmdids {
            assert!(
                matches!(wl.check(id), Verdict::Accepted { .. }),
                "{key:?} cmdid {id:#06x} is not accepted by the whitelist"
            );
        }
    }
}

#[test]
fn dpdmux_verbs_resolve_through_the_whitelist() {
    // The three dpdmux verbs the shim now emits (dpdmux-typestate task 5.1) must each resolve
    // to an accepted §1 whitelist row, or the kernel refuses a command the shim drives.
    use dpaa2_verify::board::ioctlpolicy::Verdict;
    let wl = whitelist();
    let verbs = parse_verbs(&verbs_json(), &wl);
    for key in ["dpdmux create", "dpdmux destroy", "dpdmux info"] {
        let row = verbs
            .iter()
            .find(|r| r.key == key)
            .unwrap_or_else(|| panic!("no §2 verb row for {key:?}"));
        assert!(!row.cmdids.is_empty(), "{key:?} lists no command ids");
        for &id in &row.cmdids {
            assert!(
                matches!(wl.check(id), Verdict::Accepted { .. }),
                "{key:?} cmdid {id:#06x} is not accepted by the whitelist"
            );
        }
    }
}

#[test]
fn outside_the_whitelist_probes_are_refused() {
    let wl = whitelist();
    let probes = parse_outside(&verbs_json());
    assert!(!probes.is_empty(), "no §3 probes parsed");
    for (cmd, id) in probes {
        assert_eq!(
            wl.check(id),
            dpaa2_verify::board::ioctlpolicy::Verdict::Refused,
            "{cmd:?} (cmdid {id:#06x}) is on the whitelist, so §3 mislabels it"
        );
    }
}

#[test]
fn a_cap_net_admin_suite_carries_the_operator_note() {
    // V-READBACK-1 creates a DPNI (DPNI_CMDID_CREATE, CAP_NET_ADMIN), so
    // its regenerated header must tell the operator to run as root.
    let path = format!(
        "{}/../../models/board/V-READBACK-1/vreadback1.itf.json",
        env!("CARGO_MANIFEST_DIR")
    );
    let json = std::fs::read_to_string(&path).expect("read committed trace");
    let trace = parse_mbt_trace(&json).expect("parse trace");
    let spec = SuiteSpec {
        id: "V-READBACK-1".to_owned(),
        run: RunClass {
            class: TrafficClass::ObjectLifecycleOnly,
            flagged: false,
        },
        kind: SuiteKind::Standard,
        trace_file: path.clone(),
        hook: None,
        create_args: CreateArgs::default(),
        expected_refusals: BTreeMap::new(),
        pool_record: false,
        face_markers: BTreeMap::new(),
        step_notes: BTreeMap::new(),
        references: Vec::new(),
    };
    let suite = generate(&spec, &trace, RecoveryGuarantee::Verified).expect("generate");
    assert!(
        suite.script.contains("# operator: run as root — "),
        "{}",
        suite.script
    );
    assert!(
        suite
            .script
            .contains("gates on CAP_NET_ADMIN (docs/baseline/mc-ioctl-policy.md)"),
        "{}",
        suite.script
    );
}
