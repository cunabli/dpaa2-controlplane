//! Suite V-HAL-1, the restool-absent acceptance (tier-c-families task 8.3): its converge,
//! observe and teardown cycle run on a fresh fake board through the commands the suite calls,
//! each step's greps checked against what the command printed.

use dpaa2_cli::error::exit::Exit;

use super::{assert_step, grep, repository, shell_value};
use crate::common::board::{Kept, fresh};
use crate::common::{intent_file, run_on};

const SUITE: &str = include_str!("../../../../models/board/V-HAL-1/V-HAL-1.sh");

/// Step 7: a child dprc in the closing census's added set, a surviving container.
const CHILD_DPRC: &str = "^dprc[.]";

/// The suite's step greps, each checked below against its command's output.
const PREFLIGHT_GREPS: [(u32, &str); 9] = [
    (2, "^changes: none$"),
    (2, "^  dprc/hal +hal +create +disruptive "),
    (4, "^plan: hitless$"),
    (4, "^changes: none$"),
    (4, "^connection: connected$"),
    (4, "^peer: dpmac[.]5$"),
    (6, "^prune: 1$"),
    (6, "^  dprc[.][0-9]+ +candidate +destroy$"),
    (7, CHILD_DPRC),
];

/// Runs `arguments` on `board`, asserting the suite runs them as written in `line`.
fn step(board: &Kept, line: &str, arguments: &[&str]) -> (Exit, String, String) {
    assert!(SUITE.contains(line), "the suite runs {line:?}");
    run_on(arguments, board.clone())
}

#[test]
fn the_cycle_prints_every_step_grep() {
    let board = Kept::new(fresh());
    let intent = repository("models/board/V-HAL-1/intent.toml");

    let (code, plan, _) = step(
        &board,
        "run 2 \"$DPAA2CTL\" --config \"$INTENT\" intent plan\n",
        &["dpaa2ctl", "--config", &intent, "intent", "plan"],
    );
    assert_eq!(code, Exit::Done);
    let refused = shell_value(SUITE, "REFUSED", &[("step-2-out.txt", &plan)]);
    assert_eq!(refused, "", "the unstaged fake admits:\n{plan}");
    assert_step(SUITE, &PREFLIGHT_GREPS, 2, &plan);

    let (code, applied, stderr) = step(
        &board,
        "run 3 \"$DPAA2CTL\" --config \"$INTENT\" intent apply --allow disruptive\n",
        &[
            "dpaa2ctl",
            "--config",
            &intent,
            "intent",
            "apply",
            "--allow",
            "disruptive",
        ],
    );
    assert_eq!((code, stderr.as_str()), (Exit::Done, ""));
    let made = [("step-3-out.txt", applied.as_str())];
    let child = shell_value(SUITE, "MADE_CHILD", &made);
    let dpni = shell_value(SUITE, "DPNI", &made);
    assert_eq!(
        (child.as_str(), dpni.as_str()),
        ("dprc.2", "dpni.144"),
        "{applied}"
    );

    let (code, _, _) = step(
        &board,
        "run 4 \"$DPAA2CTL\" --config \"$INTENT\" intent status\n",
        &["dpaa2ctl", "--config", &intent, "intent", "status"],
    );
    assert_eq!(code, Exit::Done);
    let (code, converged, _) = step(
        &board,
        "\"$DPAA2CTL\" --config \"$INTENT\" intent plan > \"$RESULTS/step-4-plan.txt\"",
        &["dpaa2ctl", "--config", &intent, "intent", "plan"],
    );
    assert_eq!(code, Exit::Done);
    let (code, shown, _) = step(
        &board,
        "\"$DPAA2CTL\" object dpni show \"${DPNI:-dpni.none}\" > \"$RESULTS/step-4-dpni.txt\"",
        &["dpaa2ctl", "object", "dpni", "show", &dpni],
    );
    assert_eq!(code, Exit::Done);
    assert!(
        shown.contains(&format!("\ncontainer: {child}\n")),
        "{shown}"
    );
    assert_step(SUITE, &PREFLIGHT_GREPS, 4, &format!("{converged}{shown}"));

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
    assert_step(SUITE, &PREFLIGHT_GREPS, 6, &pruned);
}

/// The step-7 survivor grep reads a `ls` row of the added set: a leftover child dprc hits, the
/// grow-only residue the root takes back does not.
#[test]
fn the_closing_census_grep_finds_only_a_surviving_container() {
    assert!(SUITE.contains("! grep -q '^dprc[.]' \"$RESULTS/step-7-added.txt\""));
    assert!(grep(CHILD_DPRC, "dpbp.9\ndprc.2\n"));
    assert!(!grep(CHILD_DPRC, "dpbp.9\ndpcon.40\ndpio.17\n"));
}

/// The teardown backstop the EXIT trap runs is the step-6 teardown.
#[test]
fn the_backstop_teardown_is_the_step_6_command() {
    assert!(SUITE.contains(
        "\"$DPAA2CTL\" --config \"$RESULTS/teardown-empty.toml\" intent apply --prune --allow disruptive \\\n"
    ));
}
