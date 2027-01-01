//! Suite V-DPMAC-3, Suite A of dpmac-typestate (task 5.1): its plan, converge, port hooks,
//! idempotence and teardown run on a fresh fake board through the commands the suite calls,
//! each step's greps checked against what the command printed.

use dpaa2_api::contract::fake::FakeBackend;
use dpaa2_api::core::family::Family;
use dpaa2_api::core::model::{DpniId, DprcId, ObjectRef};
use dpaa2_api::families::dpmac::CarrierSource;
use dpaa2_api::families::pool_lifecycle::{ObservedPoolObject, RawDriver, RawLabel};
use dpaa2_cli::error::exit::Exit;

use super::{assert_step, repository, shell_value};
use crate::common::board::{Kept, fresh};
use crate::common::{intent_file, run_on};

const SUITE: &str = include_str!("../../../../models/board/V-DPMAC-3/V-DPMAC-3.sh");

/// The suite's step greps, each checked below against its command's output.
const PREFLIGHT_GREPS: [(u32, &str); 6] = [
    (3, "^arbitration: kernel-owned$"),
    (3, "^mac_relation: inherited$"),
    (3, "^  read: 28$"),
    (3, "^carrier: up$"),
    (4, "^plan: hitless$"),
    (4, "^changes: none$"),
];

/// A dpmac row of the root, as the board lists it.
fn port(number: u32) -> ObservedPoolObject {
    ObservedPoolObject {
        object: ObjectRef::new(Family::Dpmac, number),
        label: RawLabel::from(""),
        plugged: true,
        drawn: false,
    }
}

/// A fresh board that reads back what the fake never synthesizes, as the board does: the root
/// lists dpmac.7 and dpmac.5, the kernel dpni the run makes on dpmac.7 reads carrier up, and
/// the remote child the run makes reads bound to vfio-fsl-mc.
fn board() -> FakeBackend {
    fresh()
        .with_pool_object(FakeBackend::DEFAULT_ROOT, port(7))
        .with_pool_object(FakeBackend::DEFAULT_ROOT, port(5))
        .with_carrier(CarrierSource::PeerDpni(DpniId::new(1)), true)
        .with_bound_dprc(DprcId::new(2), RawDriver::from("vfio-fsl-mc"))
}

/// Runs `arguments` on `board`, asserting the suite runs them as written in `line`.
fn step(board: &Kept, line: &str, arguments: &[&str]) -> (Exit, String, String) {
    assert!(SUITE.contains(line), "the suite runs {line:?}");
    run_on(arguments, board.clone())
}

#[test]
fn the_cycle_prints_every_step_grep() {
    let board = Kept::new(board());
    let intent = repository("models/board/V-DPMAC-3/intent-a.toml");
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

    let (code, _, _) = step(
        &board,
        "run 1 \"$DPAA2CTL\" --config \"$INTENT\" intent plan\n",
        &plan,
    );
    assert_eq!(code, Exit::Done);
    let (code, applied, stderr) = step(
        &board,
        "run 2 \"$DPAA2CTL\" --config \"$INTENT\" intent apply --allow disruptive\n",
        &apply,
    );
    assert_eq!((code, stderr.as_str()), (Exit::Done, ""));
    assert!(
        applied.contains("  connect  dpni.1     dpmac.7  dprc.1\n"),
        "{applied}"
    );

    let (code, _, _) = step(
        &board,
        "run 3 \"$DPAA2CTL\" --config \"$INTENT\" intent status\n",
        &["dpaa2ctl", "--config", &intent, "intent", "status"],
    );
    assert_eq!(code, Exit::Done);
    let (code, shown, _) = step(
        &board,
        "\"$DPAA2CTL\" object dpmac show dpmac.7 > \"$RESULTS/step-3-dpmac7.txt\"",
        &["dpaa2ctl", "object", "dpmac", "show", "dpmac.7"],
    );
    assert_eq!(code, Exit::Done);
    assert_step(SUITE, &PREFLIGHT_GREPS, 3, &shown);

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

    // The RemoteOwned leg records dpmac.5's arbitration and carrier lines.
    let (code, remote, _) = step(
        &board,
        "probe step-5-dpmac5-show.txt \"$DPAA2CTL\" object dpmac show dpmac.5\n",
        &["dpaa2ctl", "object", "dpmac", "show", "dpmac.5"],
    );
    assert_eq!(code, Exit::Done);
    let line = shell_value(SUITE, "dpmac5_line", &[("step-5-dpmac5-show.txt", &remote)]);
    assert!(
        line.starts_with("arbitration: ") && line.contains(" carrier: "),
        "{line}"
    );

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
    assert_eq!(code, Exit::Done, "{pruned}");
    assert!(
        pruned.contains("  dpni.1  candidate  destroy\n"),
        "{pruned}"
    );
}

/// The teardown backstop the EXIT trap runs is the step-6 teardown.
#[test]
fn the_backstop_teardown_is_the_step_6_command() {
    assert!(SUITE.contains(
        "\"$DPAA2CTL\" --config \"$RESULTS/teardown-empty.toml\" intent apply --prune --allow disruptive \\\n"
    ));
}
