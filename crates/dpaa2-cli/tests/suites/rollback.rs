//! Suite V-ROLLBACK-1, the mid-run overcommit witness (plan-rollback task 7.1): the plan it
//! reads its precondition from and the re-run refusal, on fake boards parsed verbatim from the
//! rev-10 sitting captures, and the overcommit report on a fake whose board-wide dpbp pool runs
//! dry after the root grow.

use dpaa2_api::contract::fake::FakeBackend;
use dpaa2_api::core::family::Family;
use dpaa2_api::core::model::ObjectRef;
use dpaa2_api::families::pool_lifecycle::{ObservedPoolObject, RawLabel};
use dpaa2_api::testkit::ref_inventory;
use dpaa2_cli::error::exit::Exit;
use dpaa2_cli::report::color::TerminalFacts;

use super::{assert_step, repository, run_sh, shell_value};
use crate::common::board::{Kept, fresh};
use crate::common::{NoBoard, run_on, run_with};

const SUITE: &str = include_str!("../../../../models/board/V-ROLLBACK-1/V-ROLLBACK-1.sh");

/// The witness-build probe the suite runs before any mutating step.
const WITNESS_PROBE: &str = "WITNESS=\"$(DPAA2CTL_TEST_HOLD_BEFORE_CHILD_POPULATION=malformed \"$DPAA2CTL\" --config \"$OPERAND\" intent check 2>&1)\"\n";

/// Step 2: the coded overcommit line.
const OVERCOMMIT: &str = r"^error\[E0500\]: mid-run-overcommit: ";
/// Step 2: the closing guidance the overcommit's code carries.
const REAPPLY: &str = "is refused until headroom returns";

/// The suite's step greps, each checked below against its command's output. None is live-only:
/// the fake reproduces the step-2 overcommit with a board-wide dpbp pool that runs dry after the
/// root grow, so only the drain writer's race stays for the board.
const PREFLIGHT_GREPS: [(u32, &str); 7] = [
    (1, "^on_failure: rollback$"),
    (1, "^admission: admitted$"),
    (2, OVERCOMMIT),
    (2, "^undone: [1-9][0-9]*$"),
    (2, "^  clean-on-reboot "),
    (2, REAPPLY),
    (
        4,
        r"^error\[E0201\]: board-budget-exceeded: the board-wide dpbp pool has [0-9]+ free, and the run needs [0-9]+$",
    ),
];

/// A fake board parsed verbatim from a rev-10 capture pair: the MC-global listing decoded by
/// the backends' own `ceiling_of`, and the root `dprc show` rows as the census.
pub(super) fn rev10_board(show: &str, pools: &str) -> FakeBackend {
    let listing = dpaa2_mc::parse::parse_resources(pools);
    let mut inventory = ref_inventory(16);
    for (family, ceiling) in &mut inventory.ceilings {
        *ceiling = dpaa2_mc::ceiling_of(*family, &listing);
    }
    let mut board = FakeBackend::new().with_inventory(inventory);
    for row in dpaa2_mc::parse::parse_dprc_rows(show) {
        if matches!(
            row.family,
            Family::Dpbp | Family::Dpcon | Family::Dpmcp | Family::Dpio
        ) {
            board = board.with_pool_object(
                FakeBackend::DEFAULT_ROOT,
                ObservedPoolObject {
                    object: ObjectRef::new(row.family, row.num),
                    label: RawLabel::from(row.label.as_str()),
                    plugged: row.plugged,
                    drawn: false,
                },
            );
        }
    }
    board
}

/// Runs `intent <verb>` on `board` with the suite's operand, asserting the suite runs it as
/// written in `line`.
fn operand(board: FakeBackend, line: &str, verb: &[&str]) -> (Exit, String, String) {
    assert!(SUITE.contains(line), "the suite runs {line:?}");
    let config = repository("models/board/V-ROLLBACK-1/intent-overcommit.toml");
    let mut arguments = vec!["dpaa2ctl", "--config", &config, "intent"];
    arguments.extend_from_slice(verb);
    run_on(&arguments, Kept::new(board))
}

/// Step 1 on the rev-10 staged board: the plan admits with drain room on both ledgers, and the
/// suite's own reads give the census draw and headroom and the board-wide free.
#[test]
fn the_rev10_step1_plan_admits_with_drain_room_on_both_ledgers() {
    let board = rev10_board(
        include_str!("../../../../models/board/V-ROLLBACK-1/record/step-0-show-dprc1.txt"),
        include_str!("../../../../models/board/V-ROLLBACK-1/record/pool-baseline.txt"),
    );
    let (code, plan, _) = operand(
        board,
        "run 1 \"$DPAA2CTL\" --config \"$OPERAND\" intent plan\n",
        &["plan"],
    );
    assert_eq!(code, Exit::Done);
    assert_step(SUITE, &PREFLIGHT_GREPS, 1, &plan);
    let files = [("step-1-out.txt", plan.as_str())];
    let read = |name| shell_value(SUITE, name, &files);
    assert_eq!(
        (read("D"), read("F"), read("G")),
        ("2".to_owned(), "59".to_owned(), "5".to_owned()),
        "{plan}"
    );
}

/// Step 2: a board-wide dpbp pool that holds only the root grow's draw refuses the child
/// population's dpbp create mid-run, as the drain does on the board; the run exits 4 with the
/// coded overcommit, what it undid and the clean-on-reboot residue, and the code's explanation
/// carries the closing guidance.
#[test]
fn the_overcommit_report_carries_every_step_2_grep() {
    let (code, stdout, report) = operand(
        fresh().with_global_pool(Family::Dpbp, 2),
        "\"$DPAA2CTL\" --config \"$OPERAND\" intent apply --allow disruptive\n",
        &["apply", "--allow", "disruptive"],
    );
    assert_eq!((code, stdout.as_str()), (Exit::Failed, ""));
    let code = shell_value(SUITE, "CODE", &[("step-2-err.txt", &report)]);
    assert_eq!(code, "E0500", "{report}");
    assert!(SUITE.contains("\"$DPAA2CTL\" --explain \"${CODE:-E0000}\""));
    let (exit, explained, _) = run_on(&["dpaa2ctl", "--explain", &code], NoBoard);
    assert_eq!(exit, Exit::Done);
    assert_step(SUITE, &PREFLIGHT_GREPS, 2, &format!("{report}{explained}"));
}

/// Step 4 on the rev-10 drained board (the board-wide listing drops the `bp` row): the re-run
/// refuses at admission on the board-wide dpbp row before any act, exit 3.
#[test]
fn the_rev10_step4_rerun_refuses_on_the_board_wide_row() {
    let board = rev10_board(
        include_str!("../../../../models/board/V-ROLLBACK-1/record/step-3-show-dprc1.txt"),
        include_str!("../../../../models/board/V-ROLLBACK-1/record/pool-post.txt"),
    );
    let (code, _, stderr) = operand(
        board,
        "run 4 \"$DPAA2CTL\" --config \"$OPERAND\" intent apply --allow disruptive\n",
        &["apply", "--allow", "disruptive"],
    );
    assert_eq!(code, Exit::Refused, "{stderr}");
    assert_step(SUITE, &PREFLIGHT_GREPS, 4, &stderr);
}

/// The witness-build probe reads only the intent file: a witness build refuses the malformed
/// hold with the E0006 the suite greps for, and a default build ignores it and checks the file.
#[test]
fn the_witness_probe_refuses_only_in_the_witness_build() {
    assert!(
        SUITE.contains(WITNESS_PROBE),
        "the suite runs {WITNESS_PROBE:?}"
    );
    assert!(SUITE.contains("case \"$WITNESS\" in *E0006*)"));
    let config = repository("models/board/V-ROLLBACK-1/intent-overcommit.toml");
    let terminal = TerminalFacts {
        #[cfg(feature = "board-witness")]
        test_hold: Some("malformed".to_owned()),
        ..TerminalFacts::default()
    };
    // The board panics if asked for, so the probe never opens it.
    let (code, _, stderr) = run_with(
        &["dpaa2ctl", "--config", &config, "intent", "check"],
        &terminal,
        NoBoard,
    );
    let witness = cfg!(feature = "board-witness");
    let expected = if witness { Exit::Refused } else { Exit::Done };
    assert_eq!(code, expected, "{stderr}");
    assert_eq!(stderr.contains("E0006"), witness, "{stderr}");
}

/// Step 3 on a board where only the run's own port dpmac.4 reads unbound: the suite's grading
/// passes and prints no line starting with FAIL, since a sitting driver stops a slot on one.
#[test]
fn the_step_3_residents_check_prints_no_fail_for_the_runs_own_port() {
    let start = SUITE
        .find("if residents_post >/dev/null; then")
        .expect("the step-3 residents check");
    let end = start + SUITE[start..].find("\n\n# step 4").expect("step 4 follows");
    // The helper reads the given snapshot instead of sysfs; `log` prints as the suite's does.
    let script = format!(
        ". {}\nresidents_snapshot() {{ :; }}\nlog() {{ echo \"$1\"; }}\n{}",
        repository("models/board/residents.sh"),
        &SUITE[start..end]
    );
    let residents = "dpmac.4 fsl_dpaa2_mac unbound\ndpmac.5 fsl_dpaa2_mac fsl_dpaa2_mac\n";
    let printed = run_sh("step3", &script, &[("residents-post.txt", residents)]);
    assert!(
        printed.lines().any(|line| line.starts_with("PASS step 3")),
        "{printed}"
    );
    assert!(
        !printed.lines().any(|line| line.starts_with("FAIL")),
        "{printed}"
    );
}
