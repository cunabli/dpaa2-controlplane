//! Suite V-DPSW-5, the switched-domain witness (dpsw-typestate task 6.2): its flat converge,
//! switched plan and converge, idempotence and teardown run on a fresh fake board through the
//! commands the suite calls, each step's greps checked against what the command printed. The
//! dpsw, its interfaces and the member dpni are read through restool, which the fake lacks.

use dpaa2_cli::error::exit::Exit;

use super::{assert_live_only, assert_step, repository};
use crate::common::board::{Kept, fresh};
use crate::common::{intent_file, run_on};

const SUITE: &str = include_str!("../../../../models/board/V-DPSW-5/V-DPSW-5.sh");

/// The suite's step greps, each checked below against its command's output.
const PREFLIGHT_GREPS: [(u32, &str); 1] = [(4, "^changes: none$")];

/// The suite's greps no fake can feed, each with its reason.
const LIVE_ONLY: [(u32, &str, &str); 2] = [
    (
        3,
        r"dpmac\.7($|[^0-9])",
        "reads restool's dpsw info for the uplink interface; the fake has no restool",
    ),
    (
        3,
        r"dpni\.[0-9]+",
        "reads restool's dpsw info for the member interface; the fake has no restool",
    ),
];

/// Runs `arguments` on `board`, asserting the suite runs them as written in `line`.
fn step(board: &Kept, line: &str, arguments: &[&str]) -> (Exit, String, String) {
    assert!(SUITE.contains(line), "the suite runs {line:?}");
    run_on(arguments, board.clone())
}

#[test]
fn the_cycle_prints_every_step_grep() {
    let board = Kept::new(fresh());
    let flat = repository("models/board/V-DPSW-5/intent-flat.toml");
    let intent = repository("models/board/V-DPSW-5/intent-a.toml");
    let plan = ["dpaa2ctl", "--config", &intent, "intent", "plan"];
    let apply = [
        "dpaa2ctl",
        "--config",
        &intent,
        "intent",
        "apply",
        "--allow",
        "disruptive",
    ];

    let (code, _, stderr) = step(
        &board,
        "run 1 \"$DPAA2CTL\" --config \"$INTENT_FLAT\" intent apply --allow disruptive\n",
        &[
            "dpaa2ctl",
            "--config",
            &flat,
            "intent",
            "apply",
            "--allow",
            "disruptive",
        ],
    );
    assert_eq!((code, stderr.as_str()), (Exit::Done, ""));
    let (code, _, _) = step(
        &board,
        "run 2 \"$DPAA2CTL\" --config \"$INTENT\" intent plan\n",
        &plan,
    );
    assert_eq!(code, Exit::Done);
    let (code, switched, stderr) = step(
        &board,
        "run 3 \"$DPAA2CTL\" --config \"$INTENT\" intent apply --allow disruptive\n",
        &apply,
    );
    assert_eq!((code, stderr.as_str()), (Exit::Done, ""));
    assert!(switched.contains(" dpmac.7 "), "{switched}");

    let (code, converged, _) = step(
        &board,
        "run 4 \"$DPAA2CTL\" --config \"$INTENT\" intent plan\n",
        &plan,
    );
    assert_eq!(code, Exit::Done);
    assert_step(SUITE, &PREFLIGHT_GREPS, 4, &converged);
    let (code, _, _) = step(
        &board,
        "run 5 \"$DPAA2CTL\" --config \"$INTENT\" intent apply --allow disruptive\n",
        &apply,
    );
    assert_eq!(code, Exit::Done);

    let empty = intent_file("");
    let (code, pruned, _) = step(
        &board,
        "run 6 \"$DPAA2CTL\" --config \"$RESULTS/step-6-empty.toml\" intent apply --prune --allow disruptive\n",
        &[
            "dpaa2ctl",
            "--config",
            &empty,
            "intent",
            "apply",
            "--prune",
            "--allow",
            "disruptive",
        ],
    );
    assert_eq!(code, Exit::Done);
    assert!(pruned.contains("  dpsw."), "{pruned}");
}

/// The restool reads stay greps the suite runs.
#[test]
fn the_live_only_greps_are_the_suites() {
    assert_live_only(SUITE, &LIVE_ONLY);
}

/// The teardown the EXIT trap runs is the step-6 teardown.
#[test]
fn the_backstop_teardown_is_the_step_6_command() {
    assert!(SUITE.contains(
        "\"$DPAA2CTL\" --config \"$RESULTS/teardown-empty.toml\" intent apply --prune --allow disruptive \\\n"
    ));
}
