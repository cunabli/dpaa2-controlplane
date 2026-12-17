//! What the invocation selects, as the plan states it: the failure policy and the backend
//! (nested-cli task 3.2).

use dpaa2_cli::error::exit::Exit;

use super::{REFERENCE, document, intent_file, plan_with, reference, table};

#[test]
fn the_failure_policy_defaults_to_rollback() {
    assert!(table(reference, REFERENCE, &[]).contains("\non_failure: rollback\n"));
    assert_eq!(
        document(reference, REFERENCE, &[])["on_failure"],
        "rollback"
    );
}

#[test]
fn the_failure_policy_is_the_one_selected() {
    let stdout = table(reference, REFERENCE, &["--on-failure", "abort"]);
    assert!(stdout.contains("\non_failure: abort\n"), "{stdout}");
    let document = document(reference, REFERENCE, &["--on-failure=abort"]);
    assert_eq!(document["on_failure"], "abort");
}

#[test]
fn without_a_backend_option_each_family_rides_the_ledger() {
    let stdout = table(reference, REFERENCE, &[]);
    assert!(stdout.contains("\nbackend: ledger\n"), "{stdout}");
    let document = document(reference, REFERENCE, &[]);
    let routes = document["routes"].as_array().unwrap();
    assert_ne!(routes.len(), 0);
    assert!(
        routes
            .iter()
            .all(|route| route["backend"] == "restool" || route["backend"] == "portal")
    );
}

#[test]
fn a_forced_backend_is_named_and_every_family_rides_it() {
    let stdout = table(reference, REFERENCE, &["--southbound", "restool"]);
    assert!(stdout.contains("\nbackend: restool\n"), "{stdout}");
    let document = document(reference, REFERENCE, &["--southbound", "restool"]);
    assert_eq!(document["backend"], "restool");
    let routes = document["routes"].as_array().unwrap();
    assert!(routes.iter().all(|route| route["backend"] == "restool"));
    assert!(routes.iter().any(|route| route["family"] == "dpni"));
}

#[test]
fn an_intent_naming_a_transport_is_refused() {
    for key in ["southbound = \"restool\"", "backend = \"portal\""] {
        let file = intent_file(&format!("{key}\n"));
        let (code, _, stderr) = plan_with(reference, "table", &file, &[]);
        assert_eq!(code, Exit::Refused, "{stderr}");
        assert!(stderr.starts_with("error[E0100]: "), "{stderr}");
        assert!(stderr.contains("unknown field"), "{stderr}");
    }
}
