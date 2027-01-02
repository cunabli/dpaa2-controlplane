//! `systemd service apply`: the convergence `intent apply` runs, then the host step
//! (nested-cli task 4.2).

use dpaa2_api::contract::fake::FakeBackend;
use dpaa2_api::core::error::Error;
use dpaa2_cli::error::exit::Exit;

use super::{Links, converge, json, port_mac, service};
use crate::common::RecordingUdev;
use crate::common::board::{Kept, ONE_PORT, WITH_ROUTER, fresh};

/// One port the kernel already names as declared.
fn named_as_declared() -> String {
    ONE_PORT.replace("port.lan0", "port.eth1")
}

/// Runs `systemd service apply` in `format` on a board converged to `lan0`, whose interface the
/// kernel names `eth1`, with no link file yet and a udev whose triggers land.
fn repaired(format: &str, test: &str) -> (Exit, String, Kept, Links) {
    let board = Kept(
        Kept::new(fresh()).0,
        RecordingUdev::renaming(),
        FakeBackend::DEFAULT_ROOT,
    );
    converge(&board, ONE_PORT);
    let links = Links::new(test);
    let (code, stdout, stderr) = service(&board, format, "apply", ONE_PORT, &links, &[]);
    assert_eq!(stderr, "");
    (code, stdout, board, links)
}

#[test]
fn a_converged_board_gets_its_names_repaired() {
    let (code, stdout, board, links) = repaired("table", "apply-repaired");
    assert_eq!(code, Exit::Done);
    assert!(stdout.contains("\nchanges: none\n"), "{stdout}");
    assert_eq!(links.files(), ["10-dpaa2-lan0.link"]);
    assert_eq!(board.1.calls(), ["reload", "trigger eth1 lan0"]);
    snapshot!("table", stdout);

    let (code, stdout, _, _) = repaired("json", "apply-repaired-json");
    assert_eq!(code, Exit::Done);
    let document = json(&stdout);
    assert_eq!(document["kind"], "service_convergence");
    assert_eq!(document["changes"], serde_json::json!([]));
    assert_eq!(document["ports"][0]["interface"], "lan0");
    assert_eq!(document["ports"][0]["rename_with"], serde_json::Value::Null);
    assert_eq!(document["host"][0]["renamed_from"], "eth1");
    assert_eq!(document["host"][0]["interface"], "lan0");
    snapshot!("json", stdout);
}

#[test]
fn a_failure_while_converging_performs_no_host_step() {
    // The container create is refused after the root pools and the kernel port are made.
    let failing = fresh().with_dprc_create_refusal(Error::McStatus { status: 0x6 });
    let board = Kept::new(failing);
    let links = Links::new("apply-failed");
    let options = ["--allow", "disruptive"];
    let (code, stdout, _) = service(&board, "json", "apply", WITH_ROUTER, &links, &options);
    assert_eq!(code, Exit::Failed);
    assert_eq!(json(&stdout)["errors"][0]["code"], "E0501");
    assert!(!links.exists());
    assert_eq!(board.1.calls(), [] as [String; 0]);
}

#[test]
fn a_name_that_already_holds_is_written_and_not_triggered() {
    let text = named_as_declared();
    let board = Kept::new(fresh());
    converge(&board, &text);
    let links = Links::new("apply-converged");
    let (code, stdout, stderr) = service(&board, "table", "apply", &text, &links, &[]);
    assert_eq!((code, stderr.as_str()), (Exit::Done, ""), "{stderr}");
    assert!(stdout.contains("\nchanges: none\n"), "{stdout}");
    assert_eq!(links.files(), ["10-dpaa2-eth1.link"]);
    assert!(
        links
            .read("10-dpaa2-eth1.link")
            .contains(&format!("MACAddress={}\n", port_mac()))
    );
    // The name already holds, so udev reloads and renames nothing.
    assert_eq!(board.1.calls(), ["reload"]);

    let (code, stdout, _) = service(&board, "json", "apply", &text, &links, &[]);
    assert_eq!(code, Exit::Done);
    let document = json(&stdout);
    assert_eq!(document["kind"], "service_convergence");
    assert_eq!(document["changes"], serde_json::json!([]));
    assert_eq!(document["host"][0]["interface"], "eth1");
}

#[test]
fn a_misnamed_interface_is_triggered_and_a_rename_that_does_not_land_fails() {
    let board = Kept::new(fresh());
    converge(&board, ONE_PORT);
    let links = Links::new("apply-not-renamed");
    let (code, stdout, stderr) = service(&board, "table", "apply", ONE_PORT, &links, &[]);
    assert_eq!(code, Exit::Failed, "{stderr}");
    assert_eq!(stdout, "");
    assert_eq!(links.files(), ["10-dpaa2-lan0.link"]);
    // The recording udev renames nothing, so the kernel still says eth1.
    assert_eq!(board.1.calls(), ["reload", "trigger eth1 lan0"]);
    assert!(
        stderr.starts_with("error[E0505]: host-naming-failed: "),
        "{stderr}"
    );
    snapshot!("error_table", stderr);

    let (code, stdout, _) = service(&board, "json", "apply", ONE_PORT, &links, &[]);
    assert_eq!(code, Exit::Failed);
    let document = json(&stdout);
    assert_eq!(document["errors"][0]["code"], "E0505");
    assert_eq!(document["errors"][0]["object"], "port 'lan0'");
    snapshot!("error_json", stdout);
}

#[test]
fn a_refused_convergence_performs_no_host_step() {
    let board = Kept::new(fresh());
    let links = Links::new("apply-refused");
    // The fresh board needs a disruptive run, and the default allows none.
    let (code, stdout, stderr) = service(&board, "table", "apply", ONE_PORT, &links, &[]);
    assert_eq!(code, Exit::Refused, "{stderr}");
    assert_eq!(stdout, "");
    let error = stderr
        .lines()
        .find(|line| line.starts_with("error["))
        .unwrap();
    assert!(error.starts_with("error[E0300]: "), "{stderr}");
    assert!(!links.exists());
    assert_eq!(board.1.calls(), [] as [String; 0]);
}

#[test]
fn a_udev_that_cannot_reload_fails_with_the_host_code() {
    let board = Kept(
        Kept::new(fresh()).0,
        RecordingUdev::refusing(),
        FakeBackend::DEFAULT_ROOT,
    );
    let links = Links::new("apply-no-reload");
    let options = ["--allow", "disruptive"];
    let (code, stdout, _) = service(&board, "json", "apply", ONE_PORT, &links, &options);
    assert_eq!(code, Exit::Failed);
    let document = json(&stdout);
    assert_eq!(document["errors"][0]["code"], "E0505");
    assert_ne!(document["errors"][0]["code"], "E0003");
    // The board converged in this run: its acts stand, and nothing was undone.
    assert_eq!(document["undone"], serde_json::json!([]));
    assert_ne!(document["remains"].as_array().unwrap().len(), 0);
    assert_eq!(links.files(), ["10-dpaa2-lan0.link"]);
    assert_eq!(board.1.calls(), ["reload"]);
}

#[test]
fn a_udev_trigger_that_fails_fails_with_the_host_code() {
    let board = Kept(
        Kept::new(fresh()).0,
        RecordingUdev::failing(),
        FakeBackend::DEFAULT_ROOT,
    );
    converge(&board, ONE_PORT);
    let links = Links::new("apply-trigger-failed");
    let (code, stdout, stderr) = service(&board, "table", "apply", ONE_PORT, &links, &[]);
    assert_eq!((code, stdout.as_str()), (Exit::Failed, ""), "{stderr}");
    assert!(
        stderr.starts_with(
            "error[E0505]: host-naming-failed: the command failed: udevadm trigger for eth1 \
             did not succeed: exit status: 1\n"
        ),
        "{stderr}"
    );
    assert_eq!(board.1.calls(), ["reload", "trigger eth1 lan0"]);
    let (code, stdout, _) = service(&board, "json", "apply", ONE_PORT, &links, &[]);
    assert_eq!(code, Exit::Failed);
    assert_eq!(json(&stdout)["errors"][0]["code"], "E0505");
}

#[test]
fn the_unit_runs_one_apply_command_the_tool_parses() {
    let unit = include_str!("../../../../../packaging/systemd/dpaa2-provision.service");
    let lines: Vec<(&str, &str)> = unit
        .lines()
        .filter(|line| line.starts_with("Exec"))
        .map(|line| line.split_once('=').unwrap())
        .collect();
    let keys: Vec<&str> = lines.iter().map(|(key, _)| *key).collect();
    assert_eq!(keys, ["ExecStartPre", "ExecStart", "ExecReload"]);

    // Each value parses under the tool's own command tree; the path is its subcommand names.
    let path = |value: &str| {
        let arguments = value.strip_prefix("/usr/bin/dpaa2ctl ").unwrap();
        let matches = dpaa2_cli::command()
            .try_get_matches_from(std::iter::once("dpaa2ctl").chain(arguments.split(' ')))
            .unwrap_or_else(|error| panic!("{value}: {error}"));
        let mut names = Vec::new();
        let mut current = &matches;
        while let Some((name, next)) = current.subcommand() {
            names.push(name.to_owned());
            current = next;
        }
        names
    };
    let (start_pre, start, reload) = (lines[0].1, lines[1].1, lines[2].1);
    assert_eq!(path(start_pre), ["mc", "wait-ready"]);
    assert_eq!(path(start), ["systemd", "service", "apply"]);
    assert_eq!(path(reload), ["systemd", "service", "apply"]);
    assert_eq!(start, reload);
}
