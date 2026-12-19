//! The admission staging script V-ROLLBACK-1's sitting runs first (models/board/stage-admission.sh):
//! its plan command run in-process on fake boards, and its own table readers (`refused`,
//! `row_of`, `global_row`, `fields`) run by `sh` over what the plan printed, so the counts it
//! stages are the ones asserted here.

use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

use dpaa2_api::contract::fake::FakeBackend;
use dpaa2_api::testkit::ref_inventory;
use dpaa2_cli::error::exit::Exit;

use super::repository;
use super::rollback::rev10_board;
use crate::common::board::{Kept, with_ports};
use crate::common::run_on;

const SCRIPT: &str = include_str!("../../../../models/board/stage-admission.sh");

/// The script's table readers, from their first comment up to the first plan.
fn readers() -> &'static str {
    let start = SCRIPT
        .find("# refused <file>")
        .expect("the script defines refused");
    let end = SCRIPT.find("\ndry_run before\n").expect("the script plans");
    &SCRIPT[start..end]
}

/// The plan the script captures, of the V-ROLLBACK-1 operand on `board`.
fn plan(board: FakeBackend) -> String {
    assert!(
        SCRIPT.contains(
            "\"$DPAA2CTL\" --config \"$INTENT\" intent plan > \"$RESULTS/dry-run-$1.out\""
        )
    );
    let config = repository("models/board/V-ROLLBACK-1/intent-overcommit.toml");
    let (code, stdout, _) = run_on(
        &["dpaa2ctl", "--config", &config, "intent", "plan"],
        Kept::new(board),
    );
    assert_eq!(code, Exit::Done);
    stdout
}

/// What `script` prints with the readers defined and `$1` naming a file holding `plan`.
fn read(plan: &str, script: &str) -> String {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let file = std::env::temp_dir().join(format!(
        "dpaa2ctl-staging-{}-{}.out",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::write(&file, plan).expect("write the plan");
    let output = Command::new("sh")
        .arg("-c")
        .arg(format!("{}\n{script}", readers()))
        .arg("sh")
        .arg(&file)
        .output()
        .expect("sh runs");
    std::fs::remove_file(&file).expect("remove the plan");
    String::from_utf8(output.stdout).expect("utf-8")
}

/// A census row's family, draw and headroom, as `fields` sets them.
const CENSUS: &str = "for f in dpbp dpcon dpmcp; do fields \"$(row_of \"$1\" \"$f\")\" && echo \"$fam $draw $head\"; done";

/// On a board whose root pools hold no free object, the three root rows are refused and
/// stageable, and the script stages each family's whole draw (a dpbp margin adds one).
#[test]
fn a_pool_tight_board_stages_each_refused_root_family() {
    let plan = plan(with_ports(
        FakeBackend::new().with_inventory(ref_inventory(16)),
    ));
    let refused = read(
        &plan,
        "refused \"$1\" | while read -r scope f rest; do echo \"$scope $f\"; done",
    );
    assert_eq!(
        refused, "dprc.1 dpbp\ndprc.1 dpcon\ndprc.1 dpmcp\n",
        "{plan}"
    );
    assert_eq!(
        read(&plan, CENSUS),
        "dpbp 2 0\ndpcon 32 0\ndpmcp 18 0\n",
        "{plan}"
    );
    assert!(SCRIPT.contains("target=$((draw + m)); need=$((target - head))"));
}

/// On the rev-10 staged board nothing is refused, the dpbp census reads draw 2 over
/// headroom 59, and the board-wide row reads headroom 5 over a draw of 4, so a `~2`
/// tightening stages nothing more (5 - 4 - 2 < 1).
#[test]
fn the_rev10_staged_board_needs_no_more_staging() {
    let plan = plan(rev10_board(
        include_str!("../../../../models/board/V-ROLLBACK-1/record/step-0-show-dprc1.txt"),
        include_str!("../../../../models/board/V-ROLLBACK-1/record/pool-baseline.txt"),
    ));
    assert_eq!(read(&plan, "refused \"$1\""), "", "{plan}");
    assert_eq!(
        read(
            &plan,
            "fields \"$(row_of \"$1\" dpbp)\" && echo \"$draw $head\""
        ),
        "2 59\n"
    );
    assert_eq!(
        read(
            &plan,
            "fields \"$(global_row \"$1\")\" && echo \"$fam $draw $head\""
        ),
        "dpbp 4 5\n",
        "{plan}"
    );
    assert!(SCRIPT.contains("need=$((head - draw - TIGHT))"));
}
