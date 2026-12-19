//! Suite V-DPRC-9, end-to-end consumer-container convergence (dprc-encapsulation task 5.3):
//! its plan, converge, idempotence, status, prune plan and prune apply run on a fresh fake
//! board through the commands the suite calls, each step's exit checked as the suite checks
//! it. The suite judges exits only and greps no step output, so it stays outside the vacuity
//! lint's reach.

use dpaa2_api::contract::fake::FakeBackend;
use dpaa2_api::core::model::DprcId;
use dpaa2_api::families::pool_lifecycle::RawDriver;
use dpaa2_cli::error::exit::Exit;

use super::repository;
use crate::common::board::{Kept, fresh};
use crate::common::run_on;

const SUITE: &str = include_str!("../../../../models/board/V-DPRC-9/V-DPRC-9.sh");

/// A fresh board whose `vdprc9` child reads bound to vfio-fsl-mc, as the board does.
fn board() -> FakeBackend {
    fresh().with_bound_dprc(DprcId::new(2), RawDriver::from("vfio-fsl-mc"))
}

#[test]
fn every_step_exits_as_the_suite_expects() {
    let board = Kept::new(board());
    let a = repository("models/board/V-DPRC-9/intent-a.toml");
    let b = repository("models/board/V-DPRC-9/intent-b.toml");
    let steps: [(u32, &str, &str, &[&str]); 6] = [
        (1, "intent-a", "intent plan", &["plan"]),
        (
            2,
            "intent-a",
            "intent apply --allow disruptive",
            &["apply", "--allow", "disruptive"],
        ),
        (
            4,
            "intent-a",
            "intent apply --allow disruptive",
            &["apply", "--allow", "disruptive"],
        ),
        (5, "intent-a", "intent status", &["status"]),
        (6, "intent-b", "intent plan --prune", &["plan", "--prune"]),
        (
            7,
            "intent-b",
            "intent apply --prune --allow disruptive",
            &["apply", "--prune", "--allow", "disruptive"],
        ),
    ];
    for (n, operand, command, verb) in steps {
        let line = format!(
            "run {n} \"$DPAA2CTL\" --config models/board/V-DPRC-9/{operand}.toml {command}\n"
        );
        assert!(SUITE.contains(&line), "the suite runs {line:?}");
        let config = if operand == "intent-a" { &a } else { &b };
        let mut arguments = vec!["dpaa2ctl", "--config", config, "intent"];
        arguments.extend_from_slice(verb);
        let (code, stdout, stderr) = run_on(&arguments, board.clone());
        // Step 6 is informational (`expect_any`); every other step is `expect_zero`.
        assert_eq!(code, Exit::Done, "step {n}:\n{stdout}{stderr}");
        if n == 7 {
            assert!(stdout.contains("  dprc.2  candidate  destroy"), "{stdout}");
        }
    }
}
