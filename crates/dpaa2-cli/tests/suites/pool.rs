//! Suite V-POOL-6, root-scope pool convergence (pool-objects task 3.14): its grow, hitless
//! refusal, idempotence, intent-b narrow and kept-dpmcp reads run on a fresh fake board through
//! the commands the suite calls, each step's greps checked against what the command printed.
//! The two foreign dpbps are restool creates the fake does not make; of what the dpaa2ctl
//! steps print they change only the census dpbp prune count, which the greps leave open.

use dpaa2_cli::error::exit::Exit;

use super::{assert_live_only, assert_step, grep, repository, shell_function};
use crate::common::board::{Kept, fresh};
use crate::common::{intent_file, run_on};

const SUITE: &str = include_str!("../../../../models/board/V-POOL-6/V-POOL-6.sh");

/// Step 7: no destroy row for the root dpcon pool; the suite runs it negated.
const DPCON_DESTROY: &str = "^  [a-z]+ +destroy +dpcon/kernel ";

/// The suite's step greps, each checked below against its command's output.
const PREFLIGHT_GREPS: [(u32, &str); 11] = [
    (
        1,
        r"^  disruptive +create +(dpbp|dpcon|dpmcp)/kernel +[0-9]+ +- +dprc[.]1 +tenant/kernel$",
    ),
    (
        2,
        r"^error\[E0300\]: disruption-not-allowed: the plan needs class disruptive, ",
    ),
    (
        7,
        "^dpbp required=[0-9]+ managed=[0-9]+ prune=[0-9]+ reboot=true$",
    ),
    (
        7,
        "^dpmcp required=[0-9]+ managed=[0-9]+ prune=[0-9]+ reboot=true$",
    ),
    (
        7,
        "^dpcon required=[0-9]+ managed=[0-9]+ prune=[0-9]+ reboot=true$",
    ),
    (7, "^dpcon required=32 managed=[0-9]+ prune=0 reboot=true$"),
    (7, DPCON_DESTROY),
    (8, "^  dpbp +[0-9]+ +dprc[.]1$"),
    (8, "^  dpmcp +[0-9]+ +dprc[.]1$"),
    (8, "^  dpcon +[0-9]+ +dprc[.]1$"),
    (11, "^dpmcp required=20 managed=20 prune=0 reboot=false$"),
];

/// The suite's greps no fake can feed, each with its reason.
const LIVE_ONLY: [(u32, &str, &str); 1] = [(
    9,
    r"(^| )dpbp\.0( |$)",
    "reads restool's root listing of the board's DPL-born dpbp.0; the fake has no restool",
)];

/// Runs `arguments` on `board`, asserting the suite runs them as written in `line`.
fn step(board: &Kept, line: &str, arguments: &[&str]) -> (Exit, String, String) {
    assert!(SUITE.contains(line), "the suite runs {line:?}");
    run_on(arguments, board.clone())
}

/// The suite's own census rows of step `n`'s JSON plan.
fn census(n: u32, json: &str) -> String {
    let file = format!("step-{n}-plan.json");
    shell_function(SUITE, "census", &format!("census {n}"), &[(&file, json)])
}

/// The step greps of step `n` but the negated one, which the plan must miss.
fn positive(n: u32, text: &str) {
    let greps: Vec<(u32, &str)> = PREFLIGHT_GREPS
        .into_iter()
        .filter(|(_, pattern)| *pattern != DPCON_DESTROY)
        .collect();
    assert_step(SUITE, &greps, n, text);
}

#[test]
#[allow(clippy::too_many_lines)] // one block per suite step keeps the walk readable
fn the_walk_prints_every_step_grep() {
    let board = Kept::new(fresh());
    let a = repository("models/board/V-POOL-6/intent-a.toml");
    let b = repository("models/board/V-POOL-6/intent-b.toml");
    let plan_a = ["dpaa2ctl", "--config", &a, "intent", "plan"];
    let apply_a = [
        "dpaa2ctl",
        "--config",
        &a,
        "intent",
        "apply",
        "--allow",
        "disruptive",
    ];

    let (code, plan, _) = step(
        &board,
        "run 1 \"$DPAA2CTL\" --config models/board/V-POOL-6/intent-a.toml intent plan\n",
        &plan_a,
    );
    assert_eq!(code, Exit::Done);
    assert_step(SUITE, &PREFLIGHT_GREPS, 1, &plan);

    let (code, stdout, refusal) = step(
        &board,
        "run 2 \"$DPAA2CTL\" --config models/board/V-POOL-6/intent-a.toml intent apply\n",
        &["dpaa2ctl", "--config", &a, "intent", "apply"],
    );
    assert_eq!((code, stdout.as_str()), (Exit::Refused, ""));
    assert!(SUITE.contains("if [ \"$rc\" = 3 ]; then"));
    assert_step(SUITE, &PREFLIGHT_GREPS, 2, &refusal);

    let grow = "run 3 \"$DPAA2CTL\" --config models/board/V-POOL-6/intent-a.toml intent apply --allow disruptive\n";
    let (code, _, stderr) = step(&board, grow, &apply_a);
    assert_eq!((code, stderr.as_str()), (Exit::Done, ""));
    let (code, _, _) = step(
        &board,
        "run 4 \"$DPAA2CTL\" --config models/board/V-POOL-6/intent-a.toml intent plan\n",
        &plan_a,
    );
    assert_eq!(code, Exit::Done);
    let again = "run 5 \"$DPAA2CTL\" --config models/board/V-POOL-6/intent-a.toml intent apply --allow disruptive\n";
    let (code, _, _) = step(&board, again, &apply_a);
    assert_eq!(code, Exit::Done);

    let (code, narrowed, _) = step(
        &board,
        "run 7 \"$DPAA2CTL\" --config models/board/V-POOL-6/intent-b.toml intent plan\n",
        &["dpaa2ctl", "--config", &b, "intent", "plan"],
    );
    assert_eq!(code, Exit::Done);
    let (code, json, _) = step(
        &board,
        "\"$DPAA2CTL\" --config models/board/V-POOL-6/intent-b.toml --format json intent plan > \"$RESULTS/step-7-plan.json\"",
        &[
            "dpaa2ctl", "--config", &b, "--format", "json", "intent", "plan",
        ],
    );
    assert_eq!(code, Exit::Done);
    assert!(SUITE.contains("census 7 > \"$RESULTS/step-7-census.txt\"\n"));
    positive(7, &format!("{}{narrowed}", census(7, &json)));
    assert!(SUITE.contains(&format!(
        "! grep -qE '{DPCON_DESTROY}' \"$RESULTS/step-7-out.txt\"; check 7 $?"
    )));
    assert!(!grep(DPCON_DESTROY, &narrowed), "{narrowed}");
    assert!(grep(
        DPCON_DESTROY,
        "  disruptive  destroy  dpcon/kernel  2  -  dprc.1  tenant/kernel\n"
    ));

    let (code, applied, _) = step(
        &board,
        "run 8 \"$DPAA2CTL\" --config models/board/V-POOL-6/intent-b.toml intent apply --allow disruptive\n",
        &[
            "dpaa2ctl",
            "--config",
            &b,
            "intent",
            "apply",
            "--allow",
            "disruptive",
        ],
    );
    assert_eq!(code, Exit::Done);
    assert_step(SUITE, &PREFLIGHT_GREPS, 8, &applied);

    let (code, _, _) = step(
        &board,
        "run 11 \"$DPAA2CTL\" --config models/board/V-POOL-6/intent-a.toml intent plan\n",
        &plan_a,
    );
    assert_eq!(code, Exit::Done);
    let (code, json, _) = step(
        &board,
        "\"$DPAA2CTL\" --config models/board/V-POOL-6/intent-a.toml --format json intent plan > \"$RESULTS/step-11-plan.json\"",
        &[
            "dpaa2ctl", "--config", &a, "--format", "json", "intent", "plan",
        ],
    );
    assert_eq!(code, Exit::Done);
    assert!(SUITE.contains("census 11 > \"$RESULTS/step-11-census.txt\"\n"));
    assert_step(SUITE, &PREFLIGHT_GREPS, 11, &census(11, &json));

    let empty = intent_file("");
    let (code, _, _) = run_on(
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
        board,
    );
    assert_eq!(code, Exit::Done);
}

/// The census rows are the root's alone: a child container's rows never reach a root grep.
#[test]
fn the_census_skips_a_child_container() {
    let json = "{\n  \"census\": [\n    {\n      \"container\": {\n        \"id\": \"dprc.2\",\n        \"label\": \"router\"\n      },\n      \"family\": \"dpcon\",\n      \"required\": 32,\n      \"managed\": 34,\n      \"population\": 34,\n      \"prune\": 0,\n      \"below_drawn\": null,\n      \"reboot_required\": true\n    }\n  ],\n  \"prune\": 0\n}\n";
    assert_eq!(census(7, json), "");
    let root = json.replace("dprc.2", "dprc.1");
    assert_eq!(
        census(7, &root),
        "dpcon required=32 managed=34 prune=0 reboot=true\n"
    );
}

/// The restool read stays a grep the suite runs.
#[test]
fn the_live_only_grep_is_the_suites() {
    assert_live_only(SUITE, &LIVE_ONLY);
}

/// The teardown the EXIT trap runs is the empty-intent prune apply.
#[test]
fn the_backstop_teardown_is_the_empty_prune_apply() {
    assert!(SUITE.contains(
        "\"$DPAA2CTL\" --config \"$RESULTS/teardown-empty.toml\" intent apply --prune --allow disruptive \\\n"
    ));
}
