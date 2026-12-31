//! The mutation ITF-replay rung (object-mutations design D5): every frozen trace of
//! `models/orchestration/mutation.qnt` replays through the Rust `judge` and `Accepted::check`.
//! Each judged state is lifted to the judgment's inputs and its verdict re-derived, and each
//! check step to the check's finding and its outcome re-derived, never trusted from the trace's
//! structure; a drifted model, `judge` or check fails here (regenerate with
//! `pnpm model:freeze-mutation`).

use std::collections::BTreeSet;

use dpaa2_api::contract::{ActError, ActObject, ActVerb, AttemptedAct};
use dpaa2_api::core::error::Error;
use dpaa2_api::core::family::Family;
use dpaa2_api::core::model::ObjectRef;
use dpaa2_tools::orchestration::mutation::{
    Accepted, Expectation, Finding, Reading, Verdict, judge,
};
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

/// Every check outcome the frozen traces must exercise.
const CHECKS: [&str; 3] = ["shown", "differs", "not taken"];

/// Every verb of the model's `VERBS`, each of which the frozen traces must judge.
const MODEL_VERBS: [&str; 7] = [
    "create",
    "create-labelled-plugged",
    "destroy",
    "config",
    "vfio-bind",
    "connect",
    "lock",
];

/// The act a replayed check names.
struct ReplayedAct;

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

fn act_verb(name: &str) -> ActVerb {
    VERBS
        .into_iter()
        .find(|verb| verb.as_str() == name)
        .unwrap_or_else(|| panic!("no act verb {name}"))
}

fn object() -> ObjectRef {
    ObjectRef::new(Family::Dprc, 1)
}

fn act_error(name: &str) -> ActError {
    ActError {
        act: Some(AttemptedAct {
            verb: act_verb(name),
            object: ActObject::Existing(object()),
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

/// Re-derives the check a `Checking` state's next state records: lifts whether the check was
/// taken, the board it read and what the act asked to a finding, runs `Accepted::check`, and
/// asserts its outcome equals the model's; gives the outcome's kind.
fn rederive_check(state: &Value, next: &Value, path: &std::path::Path) -> &'static str {
    let sent = state["sent"].as_array().expect("sent").len();
    let act = &state["verb"]["acts"][sent - 1];
    let name = act["name"].as_str().expect("act name");
    let asked = reading(&act["check"]["value"]);
    let (kind, finding) = match tag(&next["checkRead"]) {
        "Taken" if reading(&state["board"]) == asked => ("shown", Ok(Finding::Shows)),
        "Taken" => (
            "differs",
            Ok(Finding::Differs(Error::Backend("differs".to_owned()))),
        ),
        _ => (
            "not taken",
            Err(Error::Backend(
                next["checkRead"]["value"]
                    .as_str()
                    .expect("read failure")
                    .to_owned(),
            )),
        ),
    };
    let rust = Accepted::<ReplayedAct>::new(act_verb(name), object())
        .check(finding)
        .err()
        .map(|error| act_name(&error));
    assert_eq!(rust, failed_act(&next["acts"]), "{}", path.display());
    kind
}

#[test]
fn every_frozen_verdict_rederives_through_judge() {
    let dir = format!(
        "{}/../../models/traces/mutation",
        env!("CARGO_MANIFEST_DIR")
    );
    let mut seen = BTreeSet::new();
    let mut checks = BTreeSet::new();
    let mut verbs = BTreeSet::new();
    let mut traces = 0;
    for entry in std::fs::read_dir(&dir).unwrap_or_else(|e| panic!("read {dir}: {e}")) {
        let path = entry.expect("entry").path();
        let text = std::fs::read_to_string(&path).expect("read trace");
        let itf: Value = serde_json::from_str(&text).expect("parse trace");
        traces += 1;
        for pair in itf["states"].as_array().expect("states").windows(2) {
            // Only the check step leaves the checking phase.
            if tag(&pair[0]["phase"]) == "Checking" && tag(&pair[1]["phase"]) != "Checking" {
                checks.insert(rederive_check(&pair[0], &pair[1], &path));
            }
        }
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
            verbs.insert(
                state["verb"]["name"]
                    .as_str()
                    .expect("verb name")
                    .to_owned(),
            );
        }
        assert!(judged > 0, "{} has no judged state", path.display());
    }
    assert!(traces > 0, "no trace under {dir}");
    assert_eq!(seen, CASES.map(str::to_owned).into_iter().collect());
    assert_eq!(checks, CHECKS.into_iter().collect());
    assert_eq!(verbs, MODEL_VERBS.map(str::to_owned).into_iter().collect());
}
