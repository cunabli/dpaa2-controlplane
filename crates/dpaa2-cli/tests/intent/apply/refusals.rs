//! A run refused before acting: exit 3, the coded error report alone, and the board unchanged
//! (nested-cli task 3.3).

use dpaa2_api::contract::McControl;
use dpaa2_api::contract::fake::FakeBackend;
use dpaa2_api::core::family::Family;
use dpaa2_api::core::inventory::Ceiling;
use dpaa2_api::core::model::DprcId;
use dpaa2_api::testkit::ref_inventory;
use dpaa2_cli::error::exit::Exit;

use super::board::Kept;
use super::{ONE_PORT, apply, fresh, json, seed, with_ports};

/// The board's pools as the run left them: every pool object of the root.
fn pool_objects(board: &Kept) -> usize {
    [Family::Dpbp, Family::Dpmcp, Family::Dpcon, Family::Dpio]
        .into_iter()
        .map(|family| {
            board
                .0
                .observe_pool(Some(DprcId::ROOT), family)
                .unwrap()
                .len()
        })
        .sum()
}

#[test]
fn the_default_allowance_refuses_a_disruptive_plan() {
    let board = Kept::new(fresh());
    let before = pool_objects(&board);
    let (code, stdout, stderr) = apply(&board, "table", ONE_PORT, &[]);
    assert_eq!(code, Exit::Refused);
    assert_eq!(stdout, "");
    let error = stderr
        .lines()
        .find(|line| line.starts_with("error["))
        .unwrap();
    assert_eq!(
        error,
        "error[E0300]: disruption-not-allowed: the plan needs class disruptive, but the run \
         allows only up to hitless; --allow=disruptive allows it"
    );
    assert!(!stderr.contains("undone"), "{stderr}");
    assert_eq!(pool_objects(&board), before);
    assert_eq!(board.0.observe().unwrap().dpnis, []);

    let (code, stdout, _) = apply(&board, "json", ONE_PORT, &["--allow", "boundary"]);
    assert_eq!(code, Exit::Refused);
    let document = json(&stdout);
    assert_eq!(document["errors"][0]["code"], "E0300");
    assert!(document.get("undone").is_none(), "{document}");
    snapshot!("error_json", stdout);
}

#[test]
fn an_over_budget_intent_is_refused_before_any_command() {
    // A board that has run a while: few free objects left in its root pools, and three in its
    // board-wide dpbp pool.
    let mut inventory = ref_inventory(16);
    inventory.ceilings.insert(Family::Dpbp, Ceiling::Counted(3));
    let board = with_ports(FakeBackend::new().with_inventory(inventory));
    let board = seed(board, Family::Dpbp, 0, 6, false);
    let board = seed(board, Family::Dpbp, 6, 2, true);
    let board = seed(board, Family::Dpmcp, 8, 25, false);
    let board = seed(board, Family::Dpmcp, 33, 3, true);
    let board = seed(board, Family::Dpcon, 36, 10, false);
    let board = Kept::new(seed(board, Family::Dpcon, 46, 30, true));
    let before = pool_objects(&board);
    let (code, _, stderr) = apply(&board, "table", ONE_PORT, &["--allow", "disruptive"]);
    assert_eq!(code, Exit::Refused);
    assert!(stderr.contains("error[E02"), "{stderr}");
    assert!(stderr.contains(" free, and the run needs "), "{stderr}");
    assert_eq!(pool_objects(&board), before);
    snapshot!("error_table", stderr);
}

#[test]
fn a_refused_intent_and_a_missing_file_are_refused() {
    let board = Kept::new(fresh());
    let text = ONE_PORT.replace("dpmac.4", "dpmac.99");
    let (code, _, stderr) = apply(&board, "table", &text, &[]);
    assert_eq!(code, Exit::Refused);
    assert!(stderr.starts_with("error[E0105]: "), "{stderr}");
    let arguments = [
        "dpaa2ctl",
        "intent",
        "apply",
        "--intent",
        "tests/intent/fixtures/no-such-file.toml",
    ];
    let (code, _, stderr) = crate::common::run_on(&arguments, board.clone());
    assert_eq!(code, Exit::Refused);
    assert!(stderr.starts_with("error[E0002]: "), "{stderr}");
}
