//! Board-free tests over the southbound selector (mc-portal-backend task 5.5; design D6;
//! provisioning-cli spec "Southbound selection is an invocation concern" and "The incident lever
//! is visible in the run report"). Each render is asserted free of internal type names (`::`)
//! and process anchors (`ADR`), the operator-data-terms contract.

use dpaa2_tools::render::render_southbound;

/// Asserts the operator-data-terms contract on a rendered report.
fn assert_operator_terms(text: &str) {
    assert!(!text.contains("ADR"), "no process anchors: {text}");
    assert!(!text.contains("::"), "no internal type names: {text}");
}

/// With no flag the report names the ledger default and each family's ledger backend.
#[test]
fn default_rides_ledger() {
    let text = render_southbound(
        false,
        &[
            ("dprc", "restool"),
            ("dpni", "portal"),
            ("dpmac", "restool"),
        ],
    );
    assert!(text.contains("ledger default"), "{text}");
    assert!(text.contains("  dpni: portal"), "{text}");
    assert!(text.contains("  dprc: restool"), "{text}");
    assert_operator_terms(&text);
    insta::assert_snapshot!(text);
}

/// Under `--southbound restool` the report names the lever and the backends actually used.
#[test]
fn forced_run_names_lever() {
    let text = render_southbound(
        true,
        &[
            ("dprc", "restool"),
            ("dpni", "restool"),
            ("dpmac", "restool"),
        ],
    );
    assert!(text.contains("--southbound restool"), "{text}");
    assert!(text.contains("portal was bypassed"), "{text}");
    assert!(text.contains("did not apply"), "{text}");
    assert!(text.contains("  dpni: restool"), "{text}");
    assert!(!text.contains(": portal"), "{text}");
    assert_operator_terms(&text);
    insta::assert_snapshot!(text);
}

/// A topology document carrying a transport key is refused as an unknown key, through the same
/// parse `compile_intent` loads with.
#[test]
fn intent_transport_key_is_refused() {
    for (doc, key) in [
        (
            "southbound = \"restool\"\n[intent]\nschema = 1\n",
            "southbound",
        ),
        ("[intent]\nschema = 1\nbackend = \"portal\"\n", "backend"),
    ] {
        let err = dpaa2_config::parse_str(doc).expect_err("a transport key is not intent");
        let text = err.to_string();
        assert!(text.contains("unknown field"), "{text}");
        assert!(text.contains(key), "{text}");
    }
}
