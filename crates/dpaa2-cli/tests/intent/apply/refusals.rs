//! A run refused before acting: exit 3, the coded error report alone, and the board unchanged
//! (nested-cli task 3.3).

use dpaa2_api::contract::McControl;
use dpaa2_api::contract::fake::FakeBackend;
use dpaa2_api::core::family::Family;
use dpaa2_api::core::inventory::Ceiling;
use dpaa2_api::core::model::DprcId;
use dpaa2_api::families::pool_lifecycle::RawDriver;
use dpaa2_api::intent::compiled::dprc_default_options;
use dpaa2_api::plan::dprc::options_from_permissions;
use dpaa2_api::testkit::ref_inventory;
use dpaa2_cli::error::exit::Exit;
use dpaa2_tools::orchestration::passes;
use dpaa2_tools::orchestration::run::Run;

use super::super::plan::{compiled, container_with, disruptive};
use super::board::Kept;
use super::{ONE_PORT, ROUTER, apply, fresh, json, seed, with_ports};

/// The board's pools as the run left them: every pool object of the root.
fn pool_objects(board: &Kept) -> usize {
    [Family::Dpbp, Family::Dpmcp, Family::Dpcon, Family::Dpio]
        .into_iter()
        .map(|family| {
            board
                .0
                .observe_pool(Some(FakeBackend::DEFAULT_ROOT), family)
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
        "--config",
        "tests/intent/fixtures/no-such-file.toml",
    ];
    let (code, _, stderr) = crate::common::run_on(&arguments, board.clone());
    assert_eq!(code, Exit::Refused);
    assert!(stderr.starts_with("error[E0002]: "), "{stderr}");
}

#[test]
fn a_pending_rebind_is_refused_without_the_disruptive_allowance() {
    // The router's container is handed to VFIO and the containers pass added residents to it
    // since, so only a rebind lets the kernel see them.
    let board = Kept::new(fresh().with_bound_dprc(DprcId::new(2), RawDriver::from("vfio-fsl-mc")));
    let plan = compiled(&board.0, ROUTER).plan;
    passes::converge_containers(
        &plan,
        &Run::new(&*board.0, &*board.0, FakeBackend::DEFAULT_ROOT),
        disruptive(),
    )
    .unwrap();
    let containers = board.0.observe_containers().unwrap();
    let topology = board.0.observe().unwrap();
    let (code, stdout, stderr) = apply(&board, "table", ROUTER, &[]);
    assert_eq!((code, stdout.as_str()), (Exit::Refused, ""), "{stderr}");
    let error = stderr
        .lines()
        .find(|line| line.starts_with("error["))
        .unwrap();
    assert_eq!(
        error,
        "error[E0301]: container-rebind-refused: container dprc.2 holds objects added after it \
         was handed to its consumer; they stay hidden until a rebind, which --allow=disruptive \
         allows"
    );
    assert!(stderr.contains("\n  object: router\n"), "{stderr}");
    assert_eq!(board.0.observe_containers().unwrap(), containers);
    assert_eq!(board.0.observe().unwrap(), topology);
    // The consented run rebinds the container, and status finds nothing left to rebind.
    let (code, _, stderr) = apply(&board, "table", ROUTER, &["--allow", "disruptive"]);
    assert_eq!(code, Exit::Done, "{stderr}");
    let file = super::super::plan::intent_file(ROUTER);
    let arguments = [
        "dpaa2ctl", "--format", "json", "intent", "status", "--config", &file,
    ];
    let (_, stdout, _) = crate::common::run_on(&arguments, board.clone());
    assert_eq!(json(&stdout)["pending_rebind"], serde_json::json!([]));
}

#[test]
fn prune_without_the_disruptive_allowance_is_refused_and_destroys_nothing() {
    let options = options_from_permissions(&dprc_default_options());
    let board = Kept::new(fresh().with_container(DprcId::new(3), container_with("old", options)));
    let containers = board.0.observe_containers().unwrap();
    let topology = board.0.observe().unwrap();
    let (code, stdout, stderr) = apply(&board, "table", "", &["--prune"]);
    assert_eq!((code, stdout.as_str()), (Exit::Refused, ""), "{stderr}");
    assert!(!stderr.contains("undone"), "{stderr}");
    // The engine logs the refusal at debug, so the default stderr is the coded report alone.
    assert!(stderr.starts_with("error[E0300]"), "{stderr}");
    snapshot!("prune_refused_table", stderr);
    let (code, stdout, _) = apply(&board, "json", "", &["--prune"]);
    assert_eq!(code, Exit::Refused);
    assert!(json(&stdout).get("undone").is_none(), "{stdout}");
    snapshot!("prune_refused_json", stdout);
    assert_eq!(board.0.observe_containers().unwrap(), containers);
    assert_eq!(board.0.observe().unwrap(), topology);
}
