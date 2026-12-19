//! Suite V-MVP-1, the MVP converged from one intent (pool-objects task 4.3): its precondition
//! gate, hitless refusal, converge, idempotence, surplus heal, highwater residue and teardown
//! run on a fresh fake board through the commands the suite calls, each step's greps checked
//! against what the command printed. The two foreign dpbps are restool creates the fake does
//! not make; of what the dpaa2ctl steps print they change only the prune row of the step-8
//! apply, which no grep reads.

use dpaa2_api::contract::fake::FakeBackend;
use dpaa2_api::core::model::DprcId;
use dpaa2_api::families::pool_lifecycle::RawDriver;
use dpaa2_cli::error::exit::Exit;

use super::{assert_live_only, assert_step, grep, repository, shell_function, shell_value};
use crate::common::board::{Kept, fresh};
use crate::common::{intent_file, run_on};

const SUITE: &str = include_str!("../../../../models/board/V-MVP-1/V-MVP-1.sh");

/// Step 13: no destroy row for the root dpcon pool; the suite runs it negated.
const DPCON_DESTROY: &str = "^  [a-z]+ +destroy +dpcon/kernel ";

/// The suite's step greps, each checked below against its command's output.
const PREFLIGHT_GREPS: [(u32, &str); 13] = [
    (
        1,
        r"^  disruptive +create +(dpbp|dpcon|dpmcp)/kernel +[0-9]+ +- +dprc[.]1 +tenant/kernel$",
    ),
    (1, "^  router in dprc/router$"),
    (
        2,
        r"^error\[E0300\]: disruption-not-allowed: the plan needs class disruptive, ",
    ),
    (6, "^changes: none$"),
    (11, "^  dpcon +[0-9]+ +dprc[.]1$"),
    (11, "^  dpmcp +[0-9]+ +dprc[.]1$"),
    (11, "^  dpbp +[0-9]+ +dprc[.]1$"),
    (11, "^  dpio +[0-9]+ +dprc[.]1$"),
    (12, "^dpbp required=2 managed=2 prune=0 reboot=false$"),
    (
        13,
        "^dpcon required=32 managed=[0-9]+ prune=[0-9]+ reboot=true$",
    ),
    (13, "^dpcon required=32 managed=[0-9]+ prune=0 reboot=true$"),
    (13, DPCON_DESTROY),
    (15, "^  dpcon +[0-9]+ +dprc[.]1$"),
];

/// The suite's greps no fake can feed, each with its reason.
const LIVE_ONLY: [(u32, &str, &str); 2] = [
    (
        9,
        r"(^| )dpbp\.0( |$)",
        "reads restool's root listing of the board's DPL-born dpbp.0; the fake has no restool",
    ),
    (
        10,
        r"(^| )$CHILD( |\$)",
        "reads restool's root listing after the teardown for the router child; the fake has no restool",
    ),
];

/// The router child the run makes, by the fake's next container.
const CHILD: u32 = 2;

/// A fresh board whose router child reads bound to vfio-fsl-mc, as the board does.
fn board() -> FakeBackend {
    fresh().with_bound_dprc(DprcId::new(CHILD), RawDriver::from("vfio-fsl-mc"))
}

/// Runs `arguments` on `board`, asserting the suite runs them as written in `line`.
fn step(board: &Kept, line: &str, arguments: &[&str]) -> (Exit, String, String) {
    assert!(SUITE.contains(line), "the suite runs {line:?}");
    run_on(arguments, board.clone())
}

/// The suite's own census rows of step `n`'s JSON plan of the plain intent on `board`.
fn census(board: &Kept, intent: &str, n: u32) -> String {
    let (code, json, _) = step(
        board,
        &format!(
            "\"$DPAA2CTL\" --config \"$INTENT\" --format json intent plan > \"$RESULTS/step-{n}-plan.json\""
        ),
        &[
            "dpaa2ctl", "--config", intent, "--format", "json", "intent", "plan",
        ],
    );
    assert_eq!(code, Exit::Done);
    assert!(SUITE.contains(&format!("census {n} > \"$RESULTS/step-{n}-census.txt\"\n")));
    let file = format!("step-{n}-plan.json");
    shell_function(SUITE, "census", &format!("census {n}"), &[(&file, &json)])
}

#[test]
#[allow(clippy::too_many_lines)] // one block per suite step keeps the walk readable
fn the_walk_prints_every_step_grep() {
    let board = Kept::new(board());
    let intent = repository("models/board/V-MVP-1/intent.toml");
    let highwater = repository("models/board/V-MVP-1/intent-highwater.toml");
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
    let apply_line = |n: u32| {
        format!("run {n} \"$DPAA2CTL\" --config \"$INTENT\" intent apply --allow disruptive\n")
    };
    let plan_line = |n: u32| format!("run {n} \"$DPAA2CTL\" --config \"$INTENT\" intent plan\n");

    let (code, planned, _) = step(&board, &plan_line(1), &plan);
    assert_eq!(code, Exit::Done);
    let refused = shell_value(SUITE, "REFUSED", &[("step-1-out.txt", &planned)]);
    assert_eq!(refused, "", "the unstaged fake admits:\n{planned}");
    assert_step(SUITE, &PREFLIGHT_GREPS, 1, &planned);

    let (code, stdout, refusal) = step(
        &board,
        "run 2 \"$DPAA2CTL\" --config \"$INTENT\" intent apply\n",
        &["dpaa2ctl", "--config", &intent, "intent", "apply"],
    );
    assert_eq!((code, stdout.as_str()), (Exit::Refused, ""));
    assert!(SUITE.contains("if [ \"$rc\" = 3 ]; then"));
    assert_step(SUITE, &PREFLIGHT_GREPS, 2, &refusal);

    let (code, _, stderr) = step(&board, &apply_line(3), &apply);
    assert_eq!((code, stderr.as_str()), (Exit::Done, ""));

    let (code, converged, _) = step(&board, &plan_line(6), &plan);
    assert_eq!(code, Exit::Done);
    assert_step(SUITE, &PREFLIGHT_GREPS, 6, &converged);
    for n in [7, 8] {
        let (code, _, _) = step(&board, &apply_line(n), &apply);
        assert_eq!(code, Exit::Done);
    }

    let (code, _, _) = step(&board, &plan_line(12), &plan);
    assert_eq!(code, Exit::Done);
    assert_step(SUITE, &PREFLIGHT_GREPS, 12, &census(&board, &intent, 12));

    let (code, _, _) = step(
        &board,
        "run 10 \"$DPAA2CTL\" --config models/board/V-MVP-1/intent-highwater.toml intent apply --allow disruptive\n",
        &[
            "dpaa2ctl",
            "--config",
            &highwater,
            "intent",
            "apply",
            "--allow",
            "disruptive",
        ],
    );
    assert_eq!(code, Exit::Done);

    let (code, residue, _) = step(&board, &plan_line(13), &plan);
    assert_eq!(code, Exit::Done);
    let greps: Vec<(u32, &str)> = PREFLIGHT_GREPS
        .into_iter()
        .filter(|(_, pattern)| *pattern != DPCON_DESTROY)
        .collect();
    let rows = census(&board, &intent, 13);
    assert_step(SUITE, &greps, 13, &format!("{rows}{residue}"));
    assert!(SUITE.contains(&format!(
        "! grep -qE '{DPCON_DESTROY}' \"$RESULTS/step-13-out.txt\"; check 13 $?"
    )));
    assert!(!grep(DPCON_DESTROY, &residue), "{residue}");
    assert!(grep(
        DPCON_DESTROY,
        "  disruptive  destroy  dpcon/kernel  2  -  dprc.1  tenant/kernel\n"
    ));

    let (code, applied, _) = step(&board, &apply_line(15), &apply);
    assert_eq!(code, Exit::Done);
    assert_step(SUITE, &PREFLIGHT_GREPS, 15, &applied);

    let empty = intent_file("");
    let (code, torn, _) = step(
        &board,
        "run 11 \"$DPAA2CTL\" --config \"$RESULTS/step-10-empty.toml\" intent apply --prune --allow disruptive\n",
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
    assert_step(SUITE, &PREFLIGHT_GREPS, 11, &torn);
}

/// The restool reads stay greps the suite runs.
#[test]
fn the_live_only_greps_are_the_suites() {
    assert_live_only(SUITE, &LIVE_ONLY);
}

/// The teardown the EXIT trap runs is the step-11 teardown.
#[test]
fn the_backstop_teardown_is_the_step_11_command() {
    assert!(SUITE.contains(
        "\"$DPAA2CTL\" --config \"$RESULTS/teardown-empty.toml\" intent apply --prune --allow disruptive \\\n"
    ));
}
