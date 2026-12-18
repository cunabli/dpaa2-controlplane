//! `systemd service plan` previews both halves and changes nothing (nested-cli task 4.2).

use dpaa2_cli::error::exit::Exit;

use super::{Links, converge, json, port_mac, service};
use crate::common::board::{Kept, ONE_PORT, fresh};
use crate::common::{intent_file, run_on};

#[test]
fn the_plan_lists_the_file_and_the_rename_and_writes_nothing() {
    let board = Kept::new(fresh());
    converge(&board, ONE_PORT);
    let links = Links::new("plan-rename");
    let (code, stdout, stderr) = service(&board, "table", "plan", ONE_PORT, &links, &[]);
    assert_eq!((code, stderr.as_str()), (Exit::Done, ""), "{stderr}");
    let host = stdout.split_once("\nhost: 1\n").unwrap().1;
    let row: Vec<&str> = host.lines().nth(1).unwrap().split_whitespace().collect();
    let file = format!("{}/10-dpaa2-lan0.link", links.text());
    assert_eq!(row, ["lan0", &file, &port_mac(), "eth1", "lan0"]);
    snapshot!("table", stdout);

    let (code, stdout, _) = service(&board, "json", "plan", ONE_PORT, &links, &[]);
    assert_eq!(code, Exit::Done);
    let document = json(&stdout);
    assert_eq!(document["kind"], "service_plan");
    assert_eq!(document["host"][0]["object"]["id"], "dpni.1");
    assert_eq!(document["host"][0]["rename_to"], "lan0");
    snapshot!("json", stdout);

    assert!(!links.exists());
    assert_eq!(board.1.calls(), [] as [String; 0]);
}

#[test]
fn a_port_whose_dpni_is_not_made_yet_reads_new() {
    let board = Kept::new(fresh());
    let links = Links::new("plan-fresh");
    let (code, stdout, stderr) = service(&board, "table", "plan", ONE_PORT, &links, &[]);
    assert_eq!((code, stderr.as_str()), (Exit::Done, ""), "{stderr}");
    let host = stdout.split_once("\nhost: 1\n").unwrap().1;
    let row: Vec<&str> = host.lines().nth(1).unwrap().split_whitespace().collect();
    // The dpmac gives the MAC before the dpni exists; the interface has no name yet.
    assert_eq!(row[2..], [port_mac().as_str(), "new", "-"]);
    snapshot!("fresh_table", stdout);

    let (code, stdout, _) = service(&board, "json", "plan", ONE_PORT, &links, &[]);
    assert_eq!(code, Exit::Done);
    let document = json(&stdout);
    let row = &document["host"][0];
    assert_eq!(row["object"], serde_json::Value::Null);
    assert_eq!(row["interface"], serde_json::Value::Null);
    assert_eq!(row["rename_to"], serde_json::Value::Null);
    snapshot!("fresh_json", stdout);
    assert!(!links.exists());
}

#[test]
fn the_board_half_is_the_plan_intent_plan_shows() {
    let board = Kept::new(fresh());
    converge(&board, ONE_PORT);
    let links = Links::new("plan-twin");
    let file = intent_file(ONE_PORT);
    for format in ["table", "json"] {
        let arguments = [
            "dpaa2ctl", "--format", format, "intent", "plan", "--config", &file,
        ];
        let (code, intent, _) = run_on(&arguments, board.clone());
        assert_eq!(code, Exit::Done);
        let (code, both, _) = service(&board, format, "plan", ONE_PORT, &links, &[]);
        assert_eq!(code, Exit::Done);
        if format == "table" {
            let host = both.strip_prefix(intent.as_str()).unwrap();
            assert!(host.starts_with("host: 1\n"), "{host}");
        } else {
            let (mut intent, mut both) = (json(&intent), json(&both));
            for document in [&mut intent, &mut both] {
                document.as_object_mut().unwrap().remove("kind");
            }
            assert!(both.as_object_mut().unwrap().remove("host").is_some());
            assert_eq!(both, intent);
        }
    }
}
