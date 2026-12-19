//! Suite V-DPDMUX-4, the shared-uplink witness (dpdmux-typestate task 8.3): its staging gate,
//! converge, read-back, idempotence and teardown run on a fresh fake board through the commands
//! the suite calls, each step's greps checked against what the command printed.

use std::collections::BTreeMap;

use dpaa2_api::contract::DpdmuxDetail;
use dpaa2_api::contract::fake::FakeBackend;
use dpaa2_api::core::family::Family;
use dpaa2_api::core::model::{DprcId, ObjectRef};
use dpaa2_api::families::dpdmux::Method;
use dpaa2_api::families::pool_lifecycle::RawDriver;
use dpaa2_api::testkit::ref_inventory;
use dpaa2_cli::error::exit::Exit;

use super::{assert_step, repository, shell_value};
use crate::common::board::{Kept, fresh, seed, with_ports};
use crate::common::{intent_file, run_on};

const SUITE: &str = include_str!("../../../../models/board/V-DPDMUX-4/V-DPDMUX-4.sh");

/// The suite's step greps, each checked below against its command's output.
const PREFLIGHT_GREPS: [(u32, &str); 9] = [
    (1, "^admission: (admitted|refused)$"),
    (1, "^admission: admitted$"),
    (5, "^num_ifs: 2$"),
    (5, "^default_if: 0$"),
    (5, "^  dpdmux[.][0-9]+[.]0 +dpmac[.]7 "),
    (5, "^  dpdmux[.][0-9]+[.]1 +dpni[.][0-9]+ "),
    (5, "^  dpdmux[.][0-9]+[.]2 +dpni[.][0-9]+ "),
    (6, "^plan: hitless$"),
    (6, "^changes: none$"),
];

/// The demux the fresh board's run creates, by the fake's next ordinal.
const DEMUX: u32 = 202;

/// A fresh board that reads back what the fake never synthesizes, as the board does: the demux
/// the run creates holds the derived block (its interfaces fill as the run connects them), and
/// the remote child the run makes reads bound to vfio-fsl-mc.
fn board() -> FakeBackend {
    let detail = DpdmuxDetail {
        id: Some(DEMUX),
        plugged: Some(true),
        options: None,
        method: Some(Method::Mac),
        manip: None,
        num_ifs: Some(2),
        default_if: Some(0),
        mem_size: None,
        max_dmat_entries: Some(64),
        max_mc_groups: Some(32),
        max_vlan_ids: None,
        custom_key_size: None,
        ifaces: BTreeMap::new(),
    };
    fresh()
        .with_dpdmux_detail(ObjectRef::new(Family::Dpdmux, DEMUX), detail)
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
    let intent = repository("models/board/V-DPDMUX-4/intent-shared-uplink.toml");

    let (code, plan, _) = step(
        &board,
        "run 1 \"$DPAA2CTL\" --config \"$INTENT\" intent plan\n",
        &["dpaa2ctl", "--config", &intent, "intent", "plan"],
    );
    assert_eq!(code, Exit::Done);
    assert_step(SUITE, &PREFLIGHT_GREPS, 1, &plan);

    let apply = "run 2 \"$DPAA2CTL\" --config \"$INTENT\" intent apply --allow disruptive\n";
    let arguments = [
        "dpaa2ctl",
        "--config",
        &intent,
        "intent",
        "apply",
        "--allow",
        "disruptive",
    ];
    let (code, applied, stderr) = step(&board, apply, &arguments);
    assert_eq!((code, stderr.as_str()), (Exit::Done, ""));
    let demux = format!("dpdmux.{DEMUX}");
    assert!(
        applied.contains(&format!("  create  {demux} ")),
        "{applied}"
    );

    let (code, _, _) = step(
        &board,
        "run 5 \"$DPAA2CTL\" --config \"$INTENT\" intent status\n",
        &["dpaa2ctl", "--config", &intent, "intent", "status"],
    );
    assert_eq!(code, Exit::Done);
    let (code, shown, _) = step(
        &board,
        "\"$DPAA2CTL\" object dpdmux show \"$DEMUX\" > \"$RESULTS/step-5-demux-row.txt\"",
        &["dpaa2ctl", "object", "dpdmux", "show", &demux],
    );
    assert_eq!(code, Exit::Done);
    assert_step(SUITE, &PREFLIGHT_GREPS, 5, &shown);
    let method = shell_value(SUITE, "method", &[("step-5-demux-row.txt", &shown)]);
    assert_eq!(method, "mac", "{shown}");

    let (code, _, _) = step(
        &board,
        "run 6 \"$DPAA2CTL\" --config \"$INTENT\" intent apply --allow disruptive\n",
        &arguments,
    );
    assert_eq!(code, Exit::Done);
    let (code, converged, _) = step(
        &board,
        "run 6b \"$DPAA2CTL\" --config \"$INTENT\" intent plan\n",
        &["dpaa2ctl", "--config", &intent, "intent", "plan"],
    );
    assert_eq!(code, Exit::Done);
    assert!(SUITE.contains("cp \"$RESULTS/step-6b-out.txt\" \"$RESULTS/step-6-plan.txt\"\n"));
    assert_step(SUITE, &PREFLIGHT_GREPS, 6, &converged);

    let empty = intent_file("");
    let (code, pruned, _) = step(
        &board,
        "run 7 \"$DPAA2CTL\" --config \"$RESULTS/step-7-empty.toml\" intent apply --prune --allow disruptive\n",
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
    assert!(pruned.contains(&format!("  {demux}  ")), "{pruned}");
}

/// Step 1 on a board whose root holds too few dpcon: the plan still exits 0 with the refused
/// verdict, and the suite's own extraction lists the refused dpcon row for the skip notice.
#[test]
fn a_tight_board_skips_with_the_refused_rows() {
    let tight = seed(
        seed(
            seed(
                with_ports(FakeBackend::new().with_inventory(ref_inventory(16))),
                Family::Dpbp,
                0,
                16,
                false,
            ),
            Family::Dpmcp,
            16,
            64,
            false,
        ),
        Family::Dpcon,
        80,
        4,
        false,
    );
    let intent = repository("models/board/V-DPDMUX-4/intent-shared-uplink.toml");
    let (code, plan, _) = step(
        &Kept::new(tight),
        "run 1 \"$DPAA2CTL\" --config \"$INTENT\" intent plan\n",
        &["dpaa2ctl", "--config", &intent, "intent", "plan"],
    );
    assert_eq!(code, Exit::Done);
    assert!(super::grep("^admission: (admitted|refused)$", &plan));
    assert!(!super::grep("^admission: admitted$", &plan), "{plan}");
    let refused = shell_value(SUITE, "REFUSED", &[("step-1-out.txt", &plan)]);
    assert!(
        refused
            .lines()
            .any(|row| row.split_whitespace().take(2).eq(["dprc.1", "dpcon"])),
        "{refused}\n{plan}"
    );
}

/// The teardown backstop the EXIT trap runs is the step-7 teardown.
#[test]
fn the_backstop_teardown_is_the_step_7_command() {
    assert!(SUITE.contains(
        "\"$DPAA2CTL\" --config \"$RESULTS/teardown-empty.toml\" intent apply --prune --allow disruptive \\\n"
    ));
}
