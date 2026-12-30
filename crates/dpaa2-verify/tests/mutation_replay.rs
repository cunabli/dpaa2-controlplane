//! The mutation ITF-replay rung (object-mutations design D5): every frozen trace of
//! `models/orchestration/mutation.qnt` replays through the Rust `judge`. Each judged
//! state is lifted to the judgment's inputs and its verdict re-derived, never trusted from the
//! trace's structure; a drifted model or `judge` fails here (regenerate with
//! `pnpm model:freeze-mutation`).

use std::collections::BTreeSet;

use dpaa2_api::contract::{ActError, ActObject, ActVerb, AttemptedAct};
use dpaa2_api::core::error::Error;
use dpaa2_api::core::family::Family;
use dpaa2_api::core::model::ObjectRef;
use dpaa2_tools::orchestration::mutation::{Expectation, Reading, Verdict, judge};
use serde_json::Value;

/// Every verdict case the model names.
const CASES: [&str; 6] = [
    "Done",
    "Contradicted",
    "Absent",
    "RefusedUnchanged",
    "FailedChanged",
    "Unreadable",
];

const VERBS: [ActVerb; 9] = [
    ActVerb::Create,
    ActVerb::Destroy,
    ActVerb::Connect,
    ActVerb::Disconnect,
    ActVerb::Assign,
    ActVerb::Unassign,
    ActVerb::Config,
    ActVerb::Bind,
    ActVerb::Unbind,
];

/// A verdict reduced to its case and payload: the failed act's name, the read before, the read
/// after, and why the read after was not taken.
type Judged = (
    String,
    Option<String>,
    Option<Reading<i64>>,
    Option<Reading<i64>>,
    Option<String>,
);

fn tag(value: &Value) -> &str {
    value["tag"].as_str().expect("a sum value carries its tag")
}

fn reading(value: &Value) -> Reading<i64> {
    match tag(value) {
        "Missing" => Reading::Missing,
        "Held" => Reading::Held(
            value["value"]["#bigint"]
                .as_str()
                .and_then(|n| n.parse().ok())
                .expect("a held reading carries an integer"),
        ),
        other => panic!("unknown reading {other}"),
    }
}

/// The failed act's name, `None` when every act was accepted.
fn failed_act(acts: &Value) -> Option<String> {
    (tag(acts) == "ActFailed").then(|| acts["value"].as_str().expect("act name").to_owned())
}

fn act_error(name: &str) -> ActError {
    let verb = VERBS
        .into_iter()
        .find(|verb| verb.as_str() == name)
        .unwrap_or_else(|| panic!("no act verb {name}"));
    ActError {
        act: Some(AttemptedAct {
            verb,
            object: ActObject::Existing(ObjectRef::new(Family::Dprc, 1)),
            peer: None,
            container: None,
        }),
        cause: Error::Backend("refused".to_owned()),
    }
}

fn expectation(value: &Value) -> Expectation {
    match tag(value) {
        "ShowsHeld" => Expectation::ShowsHeld,
        "ShowsMissing" => Expectation::ShowsMissing,
        "ShowsEither" => Expectation::ShowsEither,
        other => panic!("unknown expectation {other}"),
    }
}

fn act_name(error: &ActError) -> String {
    error
        .act
        .as_ref()
        .expect("a failed act is named")
        .verb
        .as_str()
        .to_owned()
}

fn rust_judged(verdict: Verdict<i64, String>) -> Judged {
    match verdict {
        Verdict::Done { after } => ("Done".to_owned(), None, None, Some(after), None),
        Verdict::Contradicted { after } => {
            ("Contradicted".to_owned(), None, None, Some(after), None)
        }
        Verdict::Absent => ("Absent".to_owned(), None, None, None, None),
        Verdict::RefusedUnchanged { error, after } => (
            "RefusedUnchanged".to_owned(),
            Some(act_name(&error)),
            None,
            Some(after),
            None,
        ),
        Verdict::FailedChanged {
            error,
            before,
            after,
        } => (
            "FailedChanged".to_owned(),
            Some(act_name(&error)),
            Some(before),
            Some(after),
            None,
        ),
        Verdict::Unreadable { error, read } => (
            "Unreadable".to_owned(),
            error.as_ref().map(act_name),
            None,
            None,
            Some(read),
        ),
    }
}

fn model_judged(verdict: &Value) -> Judged {
    let case = tag(verdict).to_owned();
    let payload = &verdict["value"];
    match case.as_str() {
        "Done" | "Contradicted" => (case, None, None, Some(reading(payload)), None),
        "Absent" => (case, None, None, None, None),
        "RefusedUnchanged" => (
            case,
            Some(payload["act"].as_str().expect("act").to_owned()),
            None,
            Some(reading(&payload["after"])),
            None,
        ),
        "FailedChanged" => (
            case,
            Some(payload["act"].as_str().expect("act").to_owned()),
            Some(reading(&payload["before"])),
            Some(reading(&payload["after"])),
            None,
        ),
        "Unreadable" => (
            case,
            failed_act(&payload["acts"]),
            None,
            None,
            Some(payload["read"].as_str().expect("read failure").to_owned()),
        ),
        other => panic!("unknown verdict {other}"),
    }
}

#[test]
fn every_frozen_verdict_rederives_through_judge() {
    let dir = format!(
        "{}/../../models/traces/mutation",
        env!("CARGO_MANIFEST_DIR")
    );
    let mut seen = BTreeSet::new();
    let mut traces = 0;
    for entry in std::fs::read_dir(&dir).unwrap_or_else(|e| panic!("read {dir}: {e}")) {
        let path = entry.expect("entry").path();
        let text = std::fs::read_to_string(&path).expect("read trace");
        let itf: Value = serde_json::from_str(&text).expect("parse trace");
        traces += 1;
        let mut judged = 0;
        for state in itf["states"].as_array().expect("states") {
            if tag(&state["phase"]) != "Judged" {
                continue;
            }
            judged += 1;
            let before = reading(&state["before"]);
            let acts = failed_act(&state["acts"]).map_or(Ok(()), |name| Err(act_error(&name)));
            let after = match tag(&state["after"]) {
                "Taken" => Ok(reading(&state["after"]["value"])),
                _ => Err(state["after"]["value"]
                    .as_str()
                    .expect("read failure")
                    .to_owned()),
            };
            let rust = rust_judged(judge(
                before,
                acts,
                after,
                expectation(&state["verb"]["expectation"]),
            ));
            let model = model_judged(&state["phase"]["value"]);
            assert_eq!(rust, model, "{}", path.display());
            seen.insert(model.0);
        }
        assert!(judged > 0, "{} has no judged state", path.display());
    }
    assert!(traces > 0, "no trace under {dir}");
    assert_eq!(seen, CASES.map(str::to_owned).into_iter().collect());
}
