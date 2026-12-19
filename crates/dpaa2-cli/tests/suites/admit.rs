//! Suite V-ADMIT-1, the live admission-refusal witness (resource-aware-orchestration task 6.1):
//! its over-budget operand planned and applied on a fresh fake board through the commands the
//! suite calls, each leg's greps checked against what it printed. The suite stays outside the
//! vacuity lint's reach (its list names the suites that carry `PREFLIGHT_GREPS`).

use dpaa2_cli::error::exit::Exit;

use super::{assert_step, repository};
use crate::common::board::{Kept, fresh};
use crate::common::run_on;

const SUITE: &str = include_str!("../../../../models/board/V-ADMIT-1/V-ADMIT-1.sh");

/// The suite's step greps, each checked below against its command's output.
const GREPS: [(u32, &str); 3] = [
    (1, "^admission: refused$"),
    (1, "^  dprc[.]1 +dpcon +[0-9]+ +[0-9]+ +refused$"),
    (
        2,
        r"^error\[E0200\]: container-budget-exceeded: the dpcon pool of the container has [0-9]+ free, and the run needs [0-9]+$",
    ),
];

/// Runs `intent <verb>` with the suite's operand on a fresh fake board, asserting the suite runs
/// it as written in `line`.
fn operand(line: &str, verb: &[&str]) -> (Exit, String, String) {
    assert!(SUITE.contains(line), "the suite runs {line:?}");
    let config = repository("models/board/V-ADMIT-1/intent-over.toml");
    let mut arguments = vec!["dpaa2ctl", "--config", &config, "intent"];
    arguments.extend_from_slice(verb);
    run_on(&arguments, Kept::new(fresh()))
}

/// Step 1: the plan exits 0 and shows the dpcon row refused.
#[test]
fn the_plan_shows_the_dpcon_row_refused() {
    let (code, plan, _) = operand(
        "run 1 \"$DPAA2CTL\" --config models/board/V-ADMIT-1/intent-over.toml intent plan\n",
        &["plan"],
    );
    assert_eq!(code, Exit::Done);
    assert_step(SUITE, &GREPS, 1, &plan);
}

/// Step 2: the apply is refused before any act, exit 3, naming the dpcon budget.
#[test]
fn the_apply_is_refused_naming_the_dpcon_budget() {
    let (code, stdout, stderr) = operand(
        "run 2 \"$DPAA2CTL\" --config models/board/V-ADMIT-1/intent-over.toml intent apply --allow disruptive\n",
        &["apply", "--allow", "disruptive"],
    );
    assert_eq!((code, stdout.as_str()), (Exit::Refused, ""));
    assert!(SUITE.contains("[ \"$rc2\" = 3 ]"));
    assert_eq!(Exit::Refused as u8, 3);
    assert_step(SUITE, &GREPS, 2, &stderr);
}
