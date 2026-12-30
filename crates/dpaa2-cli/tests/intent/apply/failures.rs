//! A run that fails while acting: exit 4 with the error report, what was undone and what remains
//! (nested-cli task 3.3). Carries what the flat rollback tests assert onto the command.

use dpaa2_api::contract::McControl;
use dpaa2_api::core::error::Error;
use dpaa2_api::core::family::Family;
use dpaa2_api::core::model::DprcId;
use dpaa2_cli::error::exit::Exit;

use super::super::plan::wiring::{SHARED_UPLINK, unreadable_demux};
use super::board::Kept;
use super::{ONE_PORT, WITH_ROUTER, apply, fresh, json, with_ports};

const DISRUPTIVE: &[&str] = &["--allow", "disruptive"];

/// A board whose container create is refused for a missing permission: the run grows the root
/// pools and makes the kernel port first, then fails.
fn denied() -> Kept {
    Kept::new(fresh().with_dprc_create_refusal(Error::McStatus { status: 0x6 }))
}

/// The lines of a section, its head included, up to the next section.
fn section<'a>(text: &'a str, head: &str) -> Vec<&'a str> {
    let mut lines = text.lines().skip_while(|line| !line.starts_with(head));
    let first = lines.next().into_iter();
    first
        .chain(lines.take_while(|line| line.starts_with(' ')))
        .collect()
}

#[test]
fn a_rollback_names_what_it_undid_and_what_remains() {
    let board = denied();
    let (code, stdout, stderr) = apply(&board, "table", WITH_ROUTER, DISRUPTIVE);
    assert_eq!(code, Exit::Failed);
    assert_eq!(stdout, "");
    assert!(
        stderr.starts_with(
            "error[E0501]: run-rolled-back: while creating the containers: the container lacks \
             the spawn permission\n"
        ),
        "{stderr}"
    );
    assert_eq!(
        section(&stderr, "undone:"),
        [
            "undone: 3",
            "  ACTION   OBJECT  PEER     IN",
            "  bind     dpni.1  -        -",
            "  connect  dpni.1  dpmac.4  dprc.1",
            "  create   dpni.1  -        dprc.1",
        ]
    );
    let remains = section(&stderr, "remains:");
    assert!(remains[0].starts_with("remains: "), "{stderr}");
    assert!(
        remains[2..]
            .iter()
            .all(|line| line.starts_with("  clean-on-reboot  create  ")),
        "{stderr}"
    );
    // The undone dpni is gone from the board.
    assert_eq!(board.0.observe().unwrap().dpnis, []);

    let (code, stdout, _) = apply(&denied(), "json", WITH_ROUTER, DISRUPTIVE);
    assert_eq!(code, Exit::Failed);
    let document = json(&stdout);
    assert_eq!(document["kind"], "error");
    assert_eq!(document["errors"][0]["code"], "E0501");
    assert_eq!(document["errors"][0]["object"], "router");
    assert_eq!(document["undone"].as_array().unwrap().len(), 3);
    assert_eq!(document["undone"][0]["action"], "bind");
    assert_eq!(document["remains"][0]["state"], "clean-on-reboot");
}

/// A child handoff whose device never appeared on the bus: the rollback names the failed bind,
/// its container and the path, in the system's words (bead dpaa2-controlplane-zkxr.51).
#[test]
fn a_failed_child_bind_names_the_container_and_the_reason() {
    let board = Kept::new(fresh().with_vfio_override_refusal(|| Error::KernelBind {
        dprc: DprcId::new(2),
        path: "/sys/bus/fsl-mc/devices/dprc.2".into(),
        source: std::io::Error::new(
            std::io::ErrorKind::TimedOut,
            "the device did not appear within 5 seconds",
        ),
    }));
    let (code, _, stderr) = apply(&board, "table", WITH_ROUTER, DISRUPTIVE);
    assert_eq!(code, Exit::Failed);
    assert!(
        stderr.starts_with(
            "error[E0501]: run-rolled-back: while creating the objects inside each container: \
             the host refused the read or write: the device did not appear within 5 seconds\n  \
             object: dprc.2\n"
        ),
        "{stderr}"
    );
}

#[test]
fn an_abort_leaves_every_act_standing() {
    let board = denied();
    let options = ["--allow", "disruptive", "--on-failure", "abort"];
    let (code, _, stderr) = apply(&board, "table", WITH_ROUTER, &options);
    assert_eq!(code, Exit::Failed);
    assert!(
        stderr.starts_with("error[E0502]: run-aborted: "),
        "{stderr}"
    );
    assert!(stderr.contains("\nundone: none\nremains: "), "{stderr}");
    let remains = section(&stderr, "remains:");
    assert!(
        remains[2..]
            .iter()
            .all(|line| line.starts_with("  standing  ")),
        "{stderr}"
    );
    assert_eq!(
        remains
            .last()
            .unwrap()
            .split_whitespace()
            .collect::<Vec<_>>(),
        ["standing", "bind", "dpni.1", "-", "-"]
    );
    // Nothing was undone: the dpni stands for the next run.
    assert_eq!(board.0.observe().unwrap().dpnis.len(), 1);
}

#[test]
fn an_overcommit_is_named_apart_from_its_rollback() {
    let board = Kept::new(fresh().with_global_pool(Family::Dpbp, 1));
    let (code, _, stderr) = apply(&board, "table", ONE_PORT, DISRUPTIVE);
    assert_eq!(code, Exit::Failed);
    assert!(
        stderr.starts_with(
            "error[E0500]: mid-run-overcommit: while growing the root container's object pools: \
             the board's Management Complex refused a command with a status\n"
        ),
        "{stderr}"
    );
    assert!(stderr.contains("\nundone: none\nremains: "), "{stderr}");
    let (_, stdout, _) = apply(
        &Kept::new(fresh().with_global_pool(Family::Dpbp, 1)),
        "json",
        ONE_PORT,
        DISRUPTIVE,
    );
    let document = json(&stdout);
    assert_eq!(document["errors"][0]["firmware_status"], 8);
    assert_eq!(document["undone"], serde_json::json!([]));
}

/// The board refuses the second dpbp create: the report names the step the run was in, in plain
/// words, in the table's detail and in the JSON's detail and step (nested-cli task 6.3.4).
#[test]
fn a_mid_run_failure_names_its_step() {
    let failing = || Kept::new(fresh().with_global_pool(Family::Dpbp, 1));
    let (code, _, stderr) = apply(&failing(), "table", ONE_PORT, DISRUPTIVE);
    assert_eq!(code, Exit::Failed);
    let step = "growing the root container's object pools";
    assert!(
        stderr.starts_with(&format!("error[E0500]: mid-run-overcommit: while {step}: ")),
        "{stderr}"
    );
    let (_, stdout, _) = apply(&failing(), "json", ONE_PORT, DISRUPTIVE);
    let document = json(&stdout);
    assert_eq!(document["errors"][0]["step"], "pool-grow");
    assert_eq!(
        document["errors"][0]["detail"],
        format!("while {step}: the board's Management Complex refused a command with a status")
    );
}

/// The board refuses a dpbp create while the root pools grow: the report names that create
/// by the label it was given, beside the reason.
#[test]
fn a_failed_pool_create_names_the_act() {
    let failing = || Kept::new(fresh().with_global_pool(Family::Dpbp, 1));
    let (code, _, stderr) = apply(&failing(), "table", ONE_PORT, DISRUPTIVE);
    assert_eq!(code, Exit::Failed);
    snapshot!("failed_pool_create_table", stderr);
    let (_, stdout, _) = apply(&failing(), "json", ONE_PORT, DISRUPTIVE);
    snapshot!("failed_pool_create_json", stdout);
}

#[test]
fn a_failure_before_any_act_has_nothing_to_undo() {
    let board = Kept::new(fresh().with_global_pool(Family::Dpmcp, 0));
    let (code, stdout, _) = apply(&board, "json", ONE_PORT, DISRUPTIVE);
    assert_eq!(code, Exit::Failed);
    let document = json(&stdout);
    assert_eq!(document["errors"][0]["code"], "E0500");
    assert_eq!(document["undone"], serde_json::json!([]));
    assert_eq!(document["remains"], serde_json::json!([]));
}

#[test]
fn a_late_run_names_the_ports_that_did_not_converge() {
    let board = Kept::new(fresh().with_bind_latency(1000));
    let options = ["--allow", "disruptive", "--deadline", "0"];
    let (code, _, stderr) = apply(&board, "table", ONE_PORT, &options);
    assert_eq!(code, Exit::Failed);
    assert!(
        stderr.contains("error[E0503]: deadline-exceeded: the port on dpmac.4 still differed from the intent when the deadline passed\n  object: dpmac.4\nundone: none\nremains: "),
        "{stderr}"
    );
    let (_, stdout, _) = apply(
        &Kept::new(fresh().with_bind_latency(1000)),
        "json",
        ONE_PORT,
        &options,
    );
    let document = json(&stdout);
    assert_eq!(document["errors"][0]["object"], "dpmac.4");
    assert_eq!(document["remains"][0]["state"], "standing");
}

#[test]
fn a_refusal_after_acts_leaves_them_standing() {
    let board = Kept::new(fresh().with_readback_drift());
    let (code, _, stderr) = apply(&board, "table", ONE_PORT, DISRUPTIVE);
    assert_eq!(code, Exit::Failed);
    assert!(
        stderr.contains("error[E0504]: same-run-rebuild-refused: dpni.1 on dpmac.4 read back different from the plan in num_queues: planned 16, read 1\n  object: dpni.1\nundone: none\n"),
        "{stderr}"
    );
    assert!(
        stderr.contains("\n  standing  connect  dpni.1     dpmac.4  dprc.1\n"),
        "{stderr}"
    );
}

/// A run on a converged board that adds a kernel port and a router: only this run's acts are
/// undone or left.
#[test]
fn a_later_run_unwinds_only_its_own_acts() {
    let board = denied();
    let (code, _, _) = apply(&board, "table", ONE_PORT, DISRUPTIVE);
    assert_eq!(code, Exit::Done);
    let text = format!(
        "{WITH_ROUTER}[port.lan1]\ndpmac = \"dpmac.5\"\nrate = 25000\ntenant = \"kernel\"\n"
    );
    let (code, stdout, stderr) = apply(&board, "table", &text, DISRUPTIVE);
    assert_eq!((code, stdout.as_str()), (Exit::Failed, ""));
    assert!(!stderr.contains("dpni.1"), "{stderr}");
    snapshot!("rolled_back_table", stderr);
    // The first run's port stands; this run's is gone.
    let dpnis = board.0.observe().unwrap().dpnis;
    assert_eq!(
        dpnis
            .iter()
            .map(|dpni| dpni.id.to_string())
            .collect::<Vec<_>>(),
        ["dpni.1"]
    );
    let board = denied();
    let _ = apply(&board, "table", ONE_PORT, DISRUPTIVE);
    let (code, stdout, _) = apply(&board, "json", &text, DISRUPTIVE);
    assert_eq!(code, Exit::Failed);
    snapshot!("rolled_back_json", stdout);
}

#[test]
fn an_unreadable_demux_is_named_by_its_shared_uplink() {
    let board = Kept::new(with_ports(unreadable_demux()));
    let (code, _, stderr) = apply(&board, "table", SHARED_UPLINK, DISRUPTIVE);
    assert!(matches!(code, Exit::Refused | Exit::Failed), "{stderr}");
    assert!(
        stderr.contains(
            "error[E0414]: shared-uplink-unobservable: shared uplink up0 could not be read \
             back, so the run judged nothing for it\n  object: up0\n"
        ),
        "{stderr}"
    );
}

/// A failing run: a maker of the board it runs on, the intent, the options.
type FailingRun = (fn() -> Kept, &'static str, &'static [&'static str]);

#[test]
fn every_apply_that_exits_non_zero_prints_its_coded_report() {
    let late: &'static [&'static str] = &["--allow", "disruptive", "--deadline", "0"];
    // Each run on a board of its own, as a run changes the board it acts on.
    let runs: [FailingRun; 6] = [
        (denied, WITH_ROUTER, DISRUPTIVE),
        (
            || Kept::new(fresh().with_global_pool(Family::Dpbp, 1)),
            ONE_PORT,
            DISRUPTIVE,
        ),
        (
            || Kept::new(fresh().with_global_pool(Family::Dpmcp, 0)),
            ONE_PORT,
            DISRUPTIVE,
        ),
        (
            || Kept::new(fresh().with_bind_latency(1000)),
            ONE_PORT,
            late,
        ),
        (
            || Kept::new(fresh().with_readback_drift()),
            ONE_PORT,
            DISRUPTIVE,
        ),
        (|| Kept::new(fresh()), ONE_PORT, &[]),
    ];
    for (board, text, options) in runs {
        let (code, stdout, stderr) = apply(&board(), "table", text, options);
        assert_ne!(code, Exit::Done, "{stdout}");
        assert!(stderr.starts_with("error[E"), "{stderr}");
        let (code, stdout, _) = apply(&board(), "json", text, options);
        assert_ne!(code, Exit::Done, "{stdout}");
        assert_eq!(json(&stdout)["kind"], "error", "{stdout}");
    }
}
