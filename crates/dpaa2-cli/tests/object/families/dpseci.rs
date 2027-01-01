//! `object dpseci show` on a fake board with a crypto interface read in full and one whose read
//! the board refuses (nested-cli task 5.5), and the verbs that create, destroy and label crypto
//! interfaces on a board the test keeps (object-mutations task 3.2).

use std::collections::BTreeMap;

use dpaa2_api::contract::fake::FakeBackend;
use dpaa2_api::contract::{DpseciDetail, DpseciPortalReadout, McControl};
use dpaa2_api::core::family::Family;
use dpaa2_api::core::model::{DprcId, ObjectRef};
use dpaa2_api::core::types::ConstructName;
use dpaa2_api::families::dprc::{ContainerState, Options};
use dpaa2_api::families::dpseci::{DpseciCfg, DpseciOpt, OptionMask, RawEscape};
use dpaa2_api::families::pool_lifecycle::{ObservedPoolObject, RawDriver, RawLabel};
use dpaa2_api::intent::compiled::Container;
use dpaa2_api::plan::dprc::ObservedContainer;
use dpaa2_cli::error::exit::Exit;

use crate::common::board::Kept;
use crate::common::{BoardOf, run_on};

/// Asserts a snapshot kept beside the other `object` snapshots, named by its command path.
macro_rules! snapshot {
    ($name:expr, $value:expr) => {
        insta::with_settings!({ snapshot_path => "../snapshots" }, {
            insta::assert_snapshot!($name, $value);
        })
    };
}

/// Why the board refuses the read of dpseci.1, as the library words it.
const REASON: &str = "opening /dev/dprc.1 failed: Permission denied";

fn row(id: u32, label: &str) -> ObservedPoolObject {
    ObservedPoolObject {
        object: ObjectRef::new(Family::Dpseci, id),
        label: RawLabel::from(label),
        plugged: true,
        drawn: false,
    }
}

/// The child dprc.2 holds dpseci.0, unlabelled, read in full with a named option and a raw bit;
/// the root holds dpseci.1, whose read through the container's device the board refuses.
fn board() -> FakeBackend {
    let child = DprcId::new(2);
    let observed = DpseciDetail {
        num_tx_queues: Some(2),
        num_rx_queues: Some(2),
        tx_priorities: vec![1, 2],
        portal: DpseciPortalReadout::Observed {
            options: OptionMask::empty()
                .with_flag(DpseciOpt::HasCg)
                .with_escape(RawEscape::new(0x4)),
            api_major: 5,
            api_minor: 3,
        },
    };
    let refused = DpseciDetail {
        num_tx_queues: Some(2),
        num_rx_queues: Some(2),
        tx_priorities: vec![1, 1],
        portal: DpseciPortalReadout::Unobservable {
            reason: REASON.to_owned(),
        },
    };
    FakeBackend::new()
        .with_container(
            child,
            ObservedContainer {
                state: ContainerState::Populated,
                options: Options {
                    spawn: false,
                    alloc: true,
                    obj_create: true,
                    topology_changes: false,
                },
                label: "neta".into(),
                placement: Container::Root,
                residents: BTreeMap::new(),
            },
        )
        .with_pool_object(child, row(0, ""))
        .with_pool_object(FakeBackend::DEFAULT_ROOT, row(1, "crypto0"))
        .with_dpseci_detail(ObjectRef::new(Family::Dpseci, 0), observed)
        .with_dpseci_detail(ObjectRef::new(Family::Dpseci, 1), refused)
}

/// Runs `object dpseci` with `arguments` on the board, in `format`.
fn dpseci(format: &str, arguments: &[&str]) -> (Exit, String, String) {
    let mut command = vec!["dpaa2ctl", "--format", format, "object", "dpseci"];
    command.extend_from_slice(arguments);
    run_on(&command, BoardOf(board))
}

fn json(stdout: &str) -> serde_json::Value {
    serde_json::from_str(stdout).unwrap()
}

#[test]
fn show_reads_queues_priorities_options_with_a_raw_bit_and_the_api_version() {
    let (code, stdout, stderr) = dpseci("table", &["show", "dpseci.0"]);
    assert_eq!((code, stderr.as_str()), (Exit::Done, ""));
    assert_eq!(
        stdout,
        "id: dpseci.0\ncontainer: dprc.2\nlabel: -\nplugged: yes\nnum_tx_queues: 2\n\
         num_rx_queues: 2\ntx_priorities: 1,2\noptions: has_cg,0x4\napi_version: 5.3\n"
    );
    snapshot!("show__table", stdout);
    let (code, stdout, stderr) = dpseci("json", &["show", "dpseci.0"]);
    assert_eq!((code, stderr.as_str()), (Exit::Done, ""));
    assert_eq!(
        json(&stdout),
        serde_json::json!({
            "kind": "dpseci",
            "schema_version": 1,
            "family": "dpseci",
            "id": "dpseci.0",
            "container": "dprc.2",
            "label": null,
            "plugged": true,
            "num_tx_queues": 2,
            "num_rx_queues": 2,
            "tx_priorities": [1, 2],
            "options": ["has_cg", "0x4"],
            "api_version": { "major": 5, "minor": 3 },
        })
    );
    snapshot!("show__json", stdout);
}

#[test]
fn show_of_a_dpseci_whose_read_the_board_refuses_is_a_coded_refusal() {
    let (code, stdout, stderr) = dpseci("table", &["show", "dpseci.1"]);
    assert_eq!((code, stdout.as_str()), (Exit::Refused, ""));
    assert_eq!(
        stderr,
        format!(
            "error[E0416]: board-not-accessible: dpseci.1 could not be read: {REASON}\n  \
             object: dpseci.1\n"
        )
    );
    snapshot!("show__not_accessible_table", stderr);
    let (code, stdout, stderr) = dpseci("json", &["show", "dpseci.1"]);
    assert_eq!((code, stderr.as_str()), (Exit::Refused, ""));
    let document = json(&stdout);
    assert_eq!(document["errors"][0]["name"], "board-not-accessible");
    assert!(stdout.contains(REASON), "{stdout}");
    snapshot!("show__not_accessible_json", stdout);
}

#[test]
fn show_of_an_absent_dpseci_is_a_coded_refusal() {
    let (code, stdout, stderr) = dpseci("table", &["show", "dpseci.9"]);
    assert_eq!((code, stdout.as_str()), (Exit::Refused, ""));
    assert_eq!(
        stderr,
        "error[E0415]: object-not-found: dpseci.9 is not held by dprc.1\n  object: dpseci.9\n"
    );
    snapshot!("show__absent_table", stderr);
    let (code, stdout, stderr) = dpseci("json", &["show", "dpseci.9"]);
    assert_eq!((code, stderr.as_str()), (Exit::Refused, ""));
    assert_eq!(json(&stdout)["errors"][0]["name"], "object-not-found");
    snapshot!("show__absent_json", stdout);
}

#[test]
fn show_takes_only_a_dpseci() {
    let (code, stdout, _) = dpseci("table", &["show", "dpni.0"]);
    assert_eq!((code, stdout.as_str()), (Exit::Usage, ""));
}

/// An empty board with one child container, `dprc.2`, made by the board's own create.
fn with_child() -> FakeBackend {
    let board = FakeBackend::new();
    let child = board
        .dprc_create(
            FakeBackend::DEFAULT_ROOT,
            Options::DEFAULT,
            &ConstructName::from("neta"),
        )
        .unwrap();
    assert_eq!(child, DprcId::new(2));
    board
}

/// Runs `object dpseci` with `arguments`, in `format`, on a fresh board `fresh` builds and the
/// test keeps: the exit, stdout, stderr and the board as the run left it.
fn act(
    fresh: fn() -> FakeBackend,
    format: &str,
    arguments: &[&str],
) -> (Exit, String, String, Kept) {
    let board = Kept::new(fresh());
    let mut command = vec!["dpaa2ctl", "--format", format, "object", "dpseci"];
    command.extend_from_slice(arguments);
    let (code, stdout, stderr) = run_on(&command, board.clone());
    (code, stdout, stderr, board)
}

/// The row `container`, the root when `None`, lists for `object` on the kept board.
fn listed(kept: &Kept, container: Option<DprcId>, object: &str) -> Option<ObservedPoolObject> {
    kept.0
        .observe_objects(container)
        .unwrap()
        .into_iter()
        .find(|row| row.object.to_string() == object)
}

/// The create of two queues with priorities 2 and 4, then `more`.
fn create_words<'a>(more: &[&'a str]) -> Vec<&'a str> {
    let mut words = vec![
        "create",
        "--label",
        "sec0",
        "--num-queues",
        "2",
        "--tx-priorities",
        "2,4",
    ];
    words.extend_from_slice(more);
    words
}

/// Runs the create `words` on a fresh board `fresh` builds: the new crypto interface is read
/// back as `container` holds it, labelled sec0, plugged as `plugged` says, with two queues of
/// priorities 2 and 4 and the `options`.
fn creates(
    fresh: fn() -> FakeBackend,
    words: &[&str],
    container: Option<DprcId>,
    options: &[&str],
    plugged: bool,
    case: &str,
) {
    let holder = container.map_or_else(|| "dprc.1".to_owned(), |child| child.to_string());
    let (code, stdout, stderr, kept) = act(fresh, "json", words);
    assert_eq!((code, stderr.as_str()), (Exit::Done, ""));
    let created = json(&stdout);
    let id = created["id"].as_str().unwrap().to_owned();
    assert_eq!(
        created,
        serde_json::json!({
            "kind": "dpseci",
            "schema_version": 1,
            "family": "dpseci",
            "id": id,
            "container": holder,
            "label": "sec0",
            "plugged": plugged,
            "num_tx_queues": 2,
            "num_rx_queues": 2,
            "tx_priorities": [2, 4],
            "options": options,
            "api_version": { "major": 5, "minor": 4 },
        })
    );
    let row = listed(&kept, container, &id).expect("the holder lists the crypto interface");
    assert_eq!((row.label.as_str(), row.plugged), ("sec0", plugged));
    if container.is_some() {
        assert_eq!(listed(&kept, None, &id), None);
    }
    snapshot!(format!("create__{case}json"), stdout);
    let (code, stdout, _, _) = act(fresh, "table", words);
    assert_eq!(code, Exit::Done);
    snapshot!(format!("create__{case}table"), stdout);
}

#[test]
fn a_root_create_answers_with_the_new_crypto_interface() {
    creates(FakeBackend::new, &create_words(&[]), None, &[], true, "");
}

#[test]
fn a_create_told_not_to_plug_leaves_the_crypto_interface_unplugged() {
    let words = create_words(&["--plug", "false"]);
    creates(FakeBackend::new, &words, None, &[], false, "unplugged_");
}

#[test]
fn a_create_told_to_plug_answers_as_the_default() {
    let (code, stdout, stderr, _) = act(FakeBackend::new, "json", &create_words(&[]));
    let told = act(FakeBackend::new, "json", &create_words(&["--plug", "true"]));
    assert_eq!((told.0, told.1, told.2), (code, stdout, stderr));
}

#[test]
fn a_create_in_a_child_is_held_there() {
    let words = create_words(&["--container", "dprc.2"]);
    creates(
        with_child,
        &words,
        Some(DprcId::new(2)),
        &[],
        true,
        "child_",
    );
}

#[test]
fn a_create_giving_every_option_reads_each_back() {
    let words = create_words(&["--options", "has_cg,has_opr"]);
    creates(
        FakeBackend::new,
        &words,
        None,
        &["has_cg", "has_opr"],
        true,
        "every_option_",
    );
}

/// Runs the create `words` on an empty board: a usage error that creates nothing; its stderr.
fn refused(words: &[&str]) -> String {
    let (code, stdout, stderr, kept) = act(FakeBackend::new, "table", words);
    assert_eq!((code, stdout.as_str()), (Exit::Usage, ""), "{stderr}");
    assert_eq!(kept.0.observe_objects(None).unwrap(), Vec::new());
    assert_eq!(kept.0.audit(), Vec::<String>::new());
    stderr
}

#[test]
fn a_create_without_its_queues_or_its_priorities_is_a_usage_error() {
    let stderr = refused(&["create", "--label", "sec0", "--tx-priorities", "1"]);
    assert!(stderr.contains("--num-queues"), "{stderr}");
    let stderr = refused(&["create", "--label", "sec0", "--num-queues", "1"]);
    assert!(stderr.contains("--tx-priorities"), "{stderr}");
}

#[test]
fn a_queue_count_out_of_range_is_a_usage_error() {
    for count in ["0", "17"] {
        let words = [
            "create",
            "--label",
            "sec0",
            "--num-queues",
            count,
            "--tx-priorities",
            "1",
        ];
        let stderr = refused(&words);
        let sentence = format!("{count} is outside 1 to {}", DpseciCfg::MAX_QUEUE_NUM);
        assert!(stderr.contains(&sentence), "{stderr}");
        if count == "17" {
            snapshot!("create__queues_out_of_range_table", stderr);
        }
    }
}

#[test]
fn a_priority_out_of_range_is_a_usage_error() {
    for priority in ["0", "9"] {
        let list = format!("1,{priority}");
        let words = [
            "create",
            "--label",
            "sec0",
            "--num-queues",
            "2",
            "--tx-priorities",
            &list,
        ];
        let stderr = refused(&words);
        let sentence = format!("{priority} is outside 1 to {}", DpseciCfg::MAX_PRIORITY);
        assert!(stderr.contains(&sentence), "{stderr}");
        if priority == "9" {
            snapshot!("create__priority_out_of_range_table", stderr);
        }
    }
}

// The check runs once each value is parsed, so its usage line names the whole command.
#[test]
fn a_priority_count_unlike_the_queue_count_is_a_usage_error() {
    let words = [
        "create",
        "--label",
        "sec0",
        "--num-queues",
        "2",
        "--tx-priorities",
        "1",
    ];
    let stderr = refused(&words);
    assert!(
        stderr.starts_with(
            "error: --num-queues says 2 and --tx-priorities lists 1; give one priority per queue\n"
        ),
        "{stderr}"
    );
    assert!(
        stderr.contains("Usage: dpaa2ctl object dpseci create "),
        "{stderr}"
    );
    snapshot!("create__priority_count_table", stderr);
}

#[test]
fn an_unknown_option_word_or_a_repeated_list_is_a_usage_error() {
    let stderr = refused(&create_words(&["--options", "bogus"]));
    assert!(stderr.contains("bogus"), "{stderr}");
    for repeated in [
        create_words(&["--options", "has_cg", "--options", "has_opr"]),
        create_words(&["--tx-priorities", "2,4"]),
    ] {
        let stderr = refused(&repeated);
        assert!(stderr.contains("cannot be used multiple times"), "{stderr}");
    }
}

#[test]
fn a_destroy_unlists_the_crypto_interface() {
    let arguments = ["destroy", "dpseci.0"];
    let (code, stdout, stderr, kept) = act(board, "json", &arguments);
    assert_eq!((code, stderr.as_str()), (Exit::Done, ""));
    let destroyed = json(&stdout);
    assert_eq!(destroyed["kind"], "object_presence");
    assert_eq!(destroyed["listed"], false);
    assert_eq!(listed(&kept, Some(DprcId::new(2)), "dpseci.0"), None);
    snapshot!("destroy__json", stdout);
    let (code, stdout, _, _) = act(board, "table", &arguments);
    assert_eq!(code, Exit::Done);
    snapshot!("destroy__table", stdout);
}

#[test]
fn a_destroy_of_an_absent_crypto_interface_is_refused_before_any_act() {
    let arguments = ["destroy", "dpseci.9"];
    let (code, stdout, stderr, kept) = act(board, "json", &arguments);
    assert_eq!((code, stderr.as_str()), (Exit::Refused, ""));
    assert_eq!(json(&stdout)["errors"][0]["code"], "E0415");
    assert_eq!(kept.0.audit(), Vec::<String>::new());
    snapshot!("destroy__absent_json", stdout);
    let (code, stdout, stderr, _) = act(board, "table", &arguments);
    assert_eq!((code, stdout.as_str()), (Exit::Refused, ""));
    snapshot!("destroy__absent_table", stderr);
}

#[test]
fn a_config_sets_the_label_and_reads_it_back() {
    let arguments = ["config", "dpseci.0", "--label", "sec1"];
    let (code, stdout, stderr, kept) = act(board, "json", &arguments);
    assert_eq!((code, stderr.as_str()), (Exit::Done, ""));
    assert_eq!(json(&stdout)["label"], "sec1");
    let row = listed(&kept, Some(DprcId::new(2)), "dpseci.0").unwrap();
    assert_eq!(row.label.as_str(), "sec1");
    snapshot!("config__json", stdout);
    let (code, stdout, _, _) = act(board, "table", &arguments);
    assert_eq!(code, Exit::Done);
    snapshot!("config__table", stdout);
}

#[test]
fn a_config_needs_its_label() {
    let (code, stdout, stderr, _) = act(board, "table", &["config", "dpseci.0"]);
    assert_eq!((code, stdout.as_str()), (Exit::Usage, ""));
    assert!(stderr.contains("--label"), "{stderr}");
}

/// The shown board with dpseci.2 labelled sec0 in the root, whose wire label set is accepted
/// and not applied.
fn label_not_set() -> FakeBackend {
    let detail = DpseciDetail {
        num_tx_queues: Some(1),
        num_rx_queues: Some(1),
        tx_priorities: vec![1],
        portal: DpseciPortalReadout::Observed {
            options: OptionMask::empty(),
            api_major: 5,
            api_minor: 3,
        },
    };
    board()
        .with_pool_object(FakeBackend::DEFAULT_ROOT, row(2, "sec0"))
        .with_dpseci_detail(ObjectRef::new(Family::Dpseci, 2), detail)
        .with_wire_label_set_that_does_not_take()
}

#[test]
fn a_label_the_board_does_not_apply_is_refused_with_what_it_reads() {
    let arguments = ["config", "dpseci.2", "--label", "sec1"];
    let (code, stdout, stderr, _) = act(label_not_set, "json", &arguments);
    assert_eq!((code, stderr.as_str()), (Exit::Refused, ""));
    let refused = json(&stdout);
    assert_eq!(refused["errors"][0]["code"], "E0421");
    assert_eq!(refused["standing"]["label"], "sec0");
    snapshot!("config__label_not_set_json", stdout);
    let (code, stdout, stderr, _) = act(label_not_set, "table", &arguments);
    assert_eq!((code, stdout.as_str()), (Exit::Refused, ""));
    snapshot!("config__label_not_set_table", stderr);
}

/// The shown board, with the kernel's driver holding dpseci.1 in the root.
fn driver_holds_one() -> FakeBackend {
    board().with_bound_object(
        ObjectRef::new(Family::Dpseci, 1),
        RawDriver::from("dpaa2_caam"),
    )
}

// The driver takes no crypto interface after boot, so a plug where it serves is refused.
#[test]
fn a_second_crypto_interface_plugged_where_a_driver_holds_one_is_refused() {
    let words = create_words(&[]);
    let (code, stdout, stderr, kept) = act(driver_holds_one, "json", &words);
    assert_eq!((code, stderr.as_str()), (Exit::Refused, ""));
    let refused = json(&stdout);
    assert_eq!(refused["errors"][0]["code"], "E0430");
    assert_eq!(refused["errors"][0]["act"]["action"], "create");
    assert_eq!(
        kept.0.observe_objects(None).unwrap(),
        driver_holds_one().observe_objects(None).unwrap()
    );
    assert_eq!(kept.0.audit(), Vec::<String>::new());
    snapshot!("create__driver_holds_one_json", stdout);
    let (code, stdout, stderr, _) = act(driver_holds_one, "table", &words);
    assert_eq!((code, stdout.as_str()), (Exit::Refused, ""));
    snapshot!("create__driver_holds_one_table", stderr);
}

#[test]
fn a_crypto_interface_left_unplugged_is_created_where_a_driver_holds_one() {
    let words = create_words(&["--plug", "false"]);
    let (code, stdout, stderr, kept) = act(driver_holds_one, "json", &words);
    assert_eq!((code, stderr.as_str()), (Exit::Done, ""));
    let id = json(&stdout)["id"].as_str().unwrap().to_owned();
    let row = listed(&kept, None, &id).expect("the root lists the crypto interface");
    assert!(!row.plugged);
}

#[test]
fn a_crypto_interface_is_created_plugged_in_a_child_no_driver_holds() {
    let words = create_words(&["--container", "dprc.2"]);
    let (code, stdout, stderr, kept) = act(driver_holds_one, "json", &words);
    assert_eq!((code, stderr.as_str()), (Exit::Done, ""));
    let id = json(&stdout)["id"].as_str().unwrap().to_owned();
    let row = listed(&kept, Some(DprcId::new(2)), &id).expect("the child lists it");
    assert!(row.plugged);
}
