//! The verbs that create, destroy, label and unbind the families the wire seam alone creates:
//! dpci, dpdcei, dpdmai, dprtc and dpdbg, on a board the test keeps, one loop where the families
//! share a scenario (object-mutations task 3.5), and the connect and disconnect of communication
//! interfaces (object-mutations task 3.5.1).

use dpaa2_api::contract::McControl;
use dpaa2_api::contract::fake::FakeBackend;
use dpaa2_api::core::family::Family;
use dpaa2_api::core::model::{DprcId, ObjectRef};
use dpaa2_api::core::types::ConstructName;
use dpaa2_api::families::dpci::Priorities;
use dpaa2_api::families::dprc::Options;
use dpaa2_api::families::pool_lifecycle::{ObservedPoolObject, RawDriver, RawLabel};
use dpaa2_cli::error::exit::Exit;
use dpaa2_tools::orchestration::mutation::families::dpci::{CommunicationInterfaces, PairEnd};
use dpaa2_tools::orchestration::mutation::{Connect, Create, CreateOperands, EdgeConnectOperands};
use dpaa2_tools::orchestration::run::Run;

use crate::common::board::Kept;
use crate::common::run_on;

/// Asserts a snapshot kept beside the other `object` snapshots, under its full name.
macro_rules! snapshot {
    ($name:expr, $value:expr) => {
        insta::with_settings!({
            snapshot_path => "../snapshots",
            prepend_module_to_snapshot => false,
        }, {
            insta::assert_snapshot!($name, $value);
        })
    };
}

/// The families the wire seam alone creates.
const FAMILIES: [Family; 5] = [
    Family::Dpci,
    Family::Dpdcei,
    Family::Dpdmai,
    Family::Dprtc,
    Family::Dpdbg,
];

/// The families with no endpoint, which a create plugs unless told not to.
const LEAVES: [Family; 4] = [Family::Dpdcei, Family::Dpdmai, Family::Dprtc, Family::Dpdbg];

/// The label a create of `family` gives.
fn label(family: Family) -> &'static str {
    match family {
        Family::Dpci => "ipc0",
        Family::Dpdcei => "zip0",
        Family::Dpdmai => "dma0",
        Family::Dprtc => "clock0",
        _ => "debug0",
    }
}

/// The required options of a create of `family` beside its label, each with a value in range.
fn values(family: Family) -> &'static [&'static str] {
    match family {
        Family::Dpci => &["--num-priorities", "2"],
        Family::Dpdcei => &["--engine", "compression", "--priority", "1"],
        Family::Dpdmai => &["--num-queues", "4", "--priorities", "1,2"],
        _ => &[],
    }
}

/// The words of a create of `family` that gives every required option, then `extra`.
fn create_words(family: Family, extra: &[&'static str]) -> Vec<&'static str> {
    let mut words = vec!["create", "--label", label(family)];
    words.extend_from_slice(values(family));
    words.extend_from_slice(extra);
    words
}

fn json(stdout: &str) -> serde_json::Value {
    serde_json::from_str(stdout).unwrap()
}

/// Runs `object <family>` with `arguments`, in `format`, on a fresh board `fresh` builds and the
/// test keeps: the exit, stdout, stderr and the board as the run left it.
fn act(
    fresh: fn() -> FakeBackend,
    format: &str,
    family: Family,
    arguments: &[&str],
) -> (Exit, String, String, Kept) {
    act_on(fresh, FakeBackend::DEFAULT_ROOT, format, family, arguments)
}

/// [`act`] on a board opened at `root`.
fn act_on(
    fresh: fn() -> FakeBackend,
    root: DprcId,
    format: &str,
    family: Family,
    arguments: &[&str],
) -> (Exit, String, String, Kept) {
    let board = Kept::on(fresh(), root);
    let mut command = vec!["dpaa2ctl", "--format", format, "object", family.as_str()];
    command.extend_from_slice(arguments);
    let (code, stdout, stderr) = run_on(&command, board.clone());
    (code, stdout, stderr, board)
}

/// The rows of `family` that `container`, the root when `None`, lists on the kept board.
fn listed(kept: &Kept, container: Option<DprcId>, family: Family) -> Vec<ObservedPoolObject> {
    kept.0
        .observe_objects(container)
        .unwrap()
        .into_iter()
        .filter(|row| row.object.family() == family)
        .collect()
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

/// Runs a create of each family in `families` with `extra` on a fresh board `fresh` builds: the
/// one new object is held by `container`, labelled, and plugged as `plugged` says for the family.
fn creates(
    families: &[Family],
    fresh: fn() -> FakeBackend,
    extra: &[&'static str],
    container: Option<DprcId>,
    plugged: fn(Family) -> bool,
    case: &str,
) {
    for &family in families {
        let name = family.as_str();
        let words = create_words(family, extra);
        let (code, stdout, stderr, kept) = act(fresh, "json", family, &words);
        assert_eq!((code, stderr.as_str()), (Exit::Done, ""), "{family}");
        let created = json(&stdout);
        let [row] = &listed(&kept, container, family)[..] else {
            panic!("{family}: one object is listed");
        };
        assert_eq!(created["id"], row.object.to_string(), "{family}");
        assert_eq!(
            (row.label.as_str(), row.plugged),
            (label(family), plugged(family)),
            "{family}"
        );
        assert_eq!(created["label"], label(family), "{family}");
        assert_eq!(created["plugged"], plugged(family), "{family}");
        snapshot!(format!("object__{name}__create__{case}json"), stdout);
        let (code, stdout, _, _) = act(fresh, "table", family, &words);
        assert_eq!(code, Exit::Done, "{family}");
        snapshot!(format!("object__{name}__create__{case}table"), stdout);
    }
}

#[test]
fn a_root_create_labels_the_object_and_plugs_it_unless_it_has_an_endpoint() {
    let plugged = |family| family != Family::Dpci;
    creates(&FAMILIES, FakeBackend::new, &[], None, plugged, "");
}

#[test]
fn a_create_told_not_to_plug_leaves_the_object_unplugged() {
    let extra = ["--plug", "false"];
    creates(
        &LEAVES,
        FakeBackend::new,
        &extra,
        None,
        |_| false,
        "unplugged_",
    );
}

#[test]
fn a_create_in_a_child_is_held_there() {
    let extra = ["--container", "dprc.2"];
    let families = &FAMILIES[..4];
    let plugged = |family| family != Family::Dpci;
    creates(
        families,
        with_child,
        &extra,
        Some(DprcId::new(2)),
        plugged,
        "child_",
    );
}

/// Runs `words` against `family` on an empty board: a usage error that sends nothing; its
/// stderr.
fn usage_error(family: Family, words: &[&str]) -> String {
    let (code, stdout, stderr, kept) = act(FakeBackend::new, "table", family, words);
    assert_eq!(
        (code, stdout.as_str()),
        (Exit::Usage, ""),
        "{family}: {stderr}"
    );
    assert_eq!(
        kept.0.observe_objects(None).unwrap(),
        Vec::new(),
        "{family}"
    );
    assert_eq!(kept.0.audit(), Vec::<String>::new(), "{family}");
    stderr
}

#[test]
fn a_create_without_a_required_option_is_a_usage_error_naming_it() {
    for family in FAMILIES {
        let words = create_words(family, &[]);
        for (place, option) in words
            .iter()
            .enumerate()
            .filter(|(_, word)| word.starts_with("--"))
        {
            let mut missing = words.clone();
            missing.drain(place..place + 2);
            let stderr = usage_error(family, &missing);
            assert!(stderr.contains(option), "{family} {option}: {stderr}");
        }
    }
}

#[test]
fn a_value_out_of_range_or_an_unknown_word_is_a_usage_error() {
    let cases = [
        (Family::Dpci, "--num-priorities", "0", "0 is outside 1 to 2"),
        (Family::Dpci, "--num-priorities", "3", "3 is outside 1 to 2"),
        (Family::Dpdcei, "--priority", "0", "0 is outside 1 to 8"),
        (Family::Dpdcei, "--priority", "9", "9 is outside 1 to 8"),
        (Family::Dpdcei, "--engine", "bogus", "bogus"),
        (Family::Dpdmai, "--num-queues", "0", "0 is outside 1 to 16"),
        (
            Family::Dpdmai,
            "--num-queues",
            "17",
            "17 is outside 1 to 16",
        ),
        (Family::Dpdmai, "--priorities", "0,1", "0 is outside 1 to 8"),
        (Family::Dpdmai, "--priorities", "1,9", "9 is outside 1 to 8"),
        (Family::Dpdmai, "--priorities", "1,x", "x is not a number"),
    ];
    for (family, option, value, sentence) in cases {
        let mut words = create_words(family, &[]);
        let place = words.iter().position(|word| *word == option).unwrap();
        words[place + 1] = value;
        let stderr = usage_error(family, &words);
        assert!(stderr.contains(sentence), "{family} {option}: {stderr}");
    }
}

// The count is checked once each value is parsed, so its usage line names the whole command.
#[test]
fn priorities_other_than_two_are_a_usage_error() {
    for (given, count) in [("1", 1), ("1,2,3", 3)] {
        let mut words = create_words(Family::Dpdmai, &[]);
        let place = words
            .iter()
            .position(|word| *word == "--priorities")
            .unwrap();
        words[place + 1] = given;
        let stderr = usage_error(Family::Dpdmai, &words);
        let sentence =
            format!("error: --priorities lists {count}; give exactly two, written A,B\n");
        assert!(stderr.starts_with(&sentence), "{stderr}");
        if count == 1 {
            snapshot!("object__dpdmai__create__count_table", stderr);
        }
    }
}

#[test]
fn a_communication_interface_create_has_no_plug() {
    let words = create_words(Family::Dpci, &["--plug", "true"]);
    let stderr = usage_error(Family::Dpci, &words);
    assert!(stderr.contains("--plug"), "{stderr}");
}

#[test]
fn a_debug_object_create_has_no_container() {
    let words = create_words(Family::Dpdbg, &["--container", "dprc.2"]);
    let stderr = usage_error(Family::Dpdbg, &words);
    assert!(stderr.contains("--container"), "{stderr}");
}

fn row(family: Family, id: u32, label: &str, plugged: bool) -> ObservedPoolObject {
    ObservedPoolObject {
        object: ObjectRef::new(family, id),
        label: RawLabel::from(label),
        plugged,
        drawn: false,
    }
}

/// The object of `family` the seeded board holds.
fn seeded(family: Family) -> String {
    let ordinal = if family == Family::Dpci { 3 } else { 0 };
    format!("{}.{ordinal}", family.as_str())
}

/// The root holds one object of each family, at an ordinal the fake reads: dpci.3, unplugged
/// with no peer, then dpdcei.0, dpdmai.0, dprtc.0 and dpdbg.0, plugged; none is labelled.
fn board() -> FakeBackend {
    FAMILIES.iter().fold(FakeBackend::new(), |board, &family| {
        let ordinal = if family == Family::Dpci { 3 } else { 0 };
        let object = row(family, ordinal, "", family != Family::Dpci);
        board.with_pool_object(FakeBackend::DEFAULT_ROOT, object)
    })
}

// The board holds one clock and one debug object, so a second is refused before any act.
#[test]
fn a_second_clock_or_debug_object_is_refused_and_listed_once() {
    for (family, second) in [(Family::Dprtc, "clock1"), (Family::Dpdbg, "debug1")] {
        let name = family.as_str();
        let words = ["create", "--label", second];
        let (code, stdout, stderr, kept) = act(board, "json", family, &words);
        assert_eq!((code, stderr.as_str()), (Exit::Refused, ""), "{family}");
        let refused = json(&stdout);
        assert_eq!(refused["errors"][0]["code"], "E0428", "{family}");
        assert_eq!(refused["errors"][0]["act"]["action"], "create", "{family}");
        assert_eq!(
            listed(&kept, None, family),
            [row(family, 0, "", true)],
            "{family}"
        );
        assert_eq!(kept.0.audit(), Vec::<String>::new(), "{family}");
        snapshot!(format!("object__{name}__create__second_json"), stdout);
        let (code, stdout, stderr, _) = act(board, "table", family, &words);
        assert_eq!((code, stdout.as_str()), (Exit::Refused, ""), "{family}");
        snapshot!(format!("object__{name}__create__second_table"), stderr);
    }
}

/// An empty board whose wire create is refused.
fn create_refused() -> FakeBackend {
    FakeBackend::new().with_wire_create_refusal()
}

#[test]
fn a_refused_create_names_the_create_and_lists_nothing() {
    for family in FAMILIES {
        let words = create_words(family, &[]);
        let (code, stdout, stderr, kept) = act(create_refused, "json", family, &words);
        assert_eq!((code, stderr.as_str()), (Exit::Refused, ""), "{family}");
        assert_eq!(
            json(&stdout)["errors"][0]["act"]["action"],
            "create",
            "{family}"
        );
        assert_eq!(
            kept.0.observe_objects(None).unwrap(),
            Vec::new(),
            "{family}"
        );
    }
    let words = create_words(Family::Dprtc, &[]);
    let (_, stdout, _, _) = act(create_refused, "json", Family::Dprtc, &words);
    snapshot!("object__dprtc__create__refused_json", stdout);
    let (code, stdout, stderr, _) = act(create_refused, "table", Family::Dprtc, &words);
    assert_eq!((code, stdout.as_str()), (Exit::Refused, ""));
    snapshot!("object__dprtc__create__refused_table", stderr);
}

/// An empty board whose wire label set is accepted and not applied.
fn label_not_set() -> FakeBackend {
    FakeBackend::new().with_wire_label_set_that_does_not_take()
}

#[test]
fn a_create_whose_label_does_not_show_fails_with_the_object_as_it_stands() {
    for family in FAMILIES {
        let words = create_words(family, &[]);
        let (code, stdout, stderr, kept) = act(label_not_set, "json", family, &words);
        assert_eq!((code, stderr.as_str()), (Exit::Failed, ""), "{family}");
        let failed = json(&stdout);
        assert_eq!(failed["errors"][0]["act"]["action"], "config", "{family}");
        let [row] = &listed(&kept, None, family)[..] else {
            panic!("{family}: the created object stands");
        };
        assert_eq!((row.label.as_str(), row.plugged), ("", false), "{family}");
    }
    let words = create_words(Family::Dprtc, &[]);
    let (_, stdout, _, _) = act(label_not_set, "json", Family::Dprtc, &words);
    snapshot!("object__dprtc__create__label_not_set_json", stdout);
    let (code, stdout, stderr, _) = act(label_not_set, "table", Family::Dprtc, &words);
    assert_eq!((code, stdout.as_str()), (Exit::Failed, ""));
    snapshot!("object__dprtc__create__label_not_set_table", stderr);
}

/// An empty board whose plug is accepted and not applied.
fn plug_not_set() -> FakeBackend {
    FakeBackend::new().with_assign_that_does_not_take()
}

#[test]
fn a_create_whose_plug_does_not_show_fails_with_the_object_as_it_stands() {
    for family in LEAVES {
        let words = create_words(family, &[]);
        let (code, stdout, stderr, kept) = act(plug_not_set, "json", family, &words);
        assert_eq!((code, stderr.as_str()), (Exit::Failed, ""), "{family}");
        assert_eq!(
            json(&stdout)["errors"][0]["act"]["action"],
            "assign",
            "{family}"
        );
        let [row] = &listed(&kept, None, family)[..] else {
            panic!("{family}: the created object stands");
        };
        assert_eq!(
            (row.label.as_str(), row.plugged),
            (label(family), false),
            "{family}"
        );
    }
    let words = create_words(Family::Dprtc, &[]);
    let (_, stdout, _, _) = act(plug_not_set, "json", Family::Dprtc, &words);
    snapshot!("object__dprtc__create__plug_not_set_json", stdout);
    let (code, stdout, stderr, _) = act(plug_not_set, "table", Family::Dprtc, &words);
    assert_eq!((code, stdout.as_str()), (Exit::Failed, ""));
    snapshot!("object__dprtc__create__plug_not_set_table", stderr);
}

#[test]
fn a_destroy_unlists_the_object() {
    for family in FAMILIES {
        let name = family.as_str();
        let object = seeded(family);
        let (code, stdout, stderr, kept) = act(board, "json", family, &["destroy", &object]);
        assert_eq!((code, stderr.as_str()), (Exit::Done, ""), "{family}");
        let destroyed = json(&stdout);
        assert_eq!(destroyed["kind"], "object_presence", "{family}");
        assert_eq!(destroyed["listed"], false, "{family}");
        assert_eq!(listed(&kept, None, family), Vec::new(), "{family}");
        snapshot!(format!("object__{name}__destroy__json"), stdout);
        let (code, stdout, _, _) = act(board, "table", family, &["destroy", &object]);
        assert_eq!(code, Exit::Done, "{family}");
        snapshot!(format!("object__{name}__destroy__table"), stdout);
    }
}

#[test]
fn a_destroy_or_a_config_of_an_absent_object_is_refused_before_any_act() {
    for family in FAMILIES {
        let name = family.as_str();
        let object = format!("{name}.9");
        for words in [
            vec!["destroy", object.as_str()],
            vec!["config", object.as_str(), "--label", "spare"],
        ] {
            let (code, stdout, stderr, kept) = act(board, "json", family, &words);
            assert_eq!((code, stderr.as_str()), (Exit::Refused, ""), "{family}");
            assert_eq!(json(&stdout)["errors"][0]["code"], "E0415", "{family}");
            assert_eq!(kept.0.audit(), Vec::<String>::new(), "{family}");
        }
    }
    let arguments = ["destroy", "dprtc.9"];
    let (_, stdout, _, _) = act(board, "json", Family::Dprtc, &arguments);
    snapshot!("object__dprtc__destroy__absent_json", stdout);
    let (_, _, stderr, _) = act(board, "table", Family::Dprtc, &arguments);
    snapshot!("object__dprtc__destroy__absent_table", stderr);
    let arguments = ["config", "dprtc.9", "--label", "spare"];
    let (_, stdout, _, _) = act(board, "json", Family::Dprtc, &arguments);
    snapshot!("object__dprtc__config__absent_json", stdout);
    let (_, _, stderr, _) = act(board, "table", Family::Dprtc, &arguments);
    snapshot!("object__dprtc__config__absent_table", stderr);
}

#[test]
fn a_config_sets_the_label_and_reads_it_back() {
    for family in FAMILIES {
        let name = family.as_str();
        let object = seeded(family);
        let arguments = ["config", object.as_str(), "--label", "spare"];
        let (code, stdout, stderr, kept) = act(board, "json", family, &arguments);
        assert_eq!((code, stderr.as_str()), (Exit::Done, ""), "{family}");
        let [row] = &listed(&kept, None, family)[..] else {
            panic!("{family}: one object is listed");
        };
        assert_eq!(row.label.as_str(), "spare", "{family}");
        assert_eq!(json(&stdout)["label"], "spare", "{family}");
        snapshot!(format!("object__{name}__config__json"), stdout);
        let (code, stdout, _, _) = act(board, "table", family, &arguments);
        assert_eq!(code, Exit::Done, "{family}");
        snapshot!(format!("object__{name}__config__table"), stdout);
    }
}

#[test]
fn a_config_needs_its_label() {
    for family in FAMILIES {
        let stderr = usage_error(family, &["config", &seeded(family)]);
        assert!(stderr.contains("--label"), "{family}: {stderr}");
    }
}

/// The driver the kernel binds the board's clock to.
fn driver() -> RawDriver {
    RawDriver::from("ptp_dpaa2")
}

/// The seeded board, its dprtc.0 bound to the kernel driver.
fn bound() -> FakeBackend {
    board().with_bound_object(ObjectRef::new(Family::Dprtc, 0), driver())
}

#[test]
fn an_unbind_takes_the_clock_from_its_driver() {
    let (code, stdout, stderr, _) = act(bound, "json", Family::Dprtc, &["unbind", "dprtc.0"]);
    assert_eq!((code, stderr.as_str()), (Exit::Done, ""));
    assert_eq!(json(&stdout)["driver"], serde_json::Value::Null);
    snapshot!("object__dprtc__unbind__json", stdout);
    let (code, stdout, _, _) = act(bound, "table", Family::Dprtc, &["unbind", "dprtc.0"]);
    assert_eq!(code, Exit::Done);
    snapshot!("object__dprtc__unbind__table", stdout);
}

/// The bound board, whose unbind leaves the driver.
fn unbind_leaves_the_driver() -> FakeBackend {
    bound().with_object_unbind_that_leaves_the_driver()
}

// The two reads agree, so the refusal exits 3.
#[test]
fn an_unbind_that_leaves_the_driver_is_refused_naming_it() {
    let arguments = ["unbind", "dprtc.0"];
    let (code, stdout, stderr, _) =
        act(unbind_leaves_the_driver, "json", Family::Dprtc, &arguments);
    assert_eq!((code, stderr.as_str()), (Exit::Refused, ""));
    let refused = json(&stdout);
    assert_eq!(refused["errors"][0]["code"], "E0419");
    assert_eq!(refused["standing"]["driver"], driver().as_str());
    snapshot!("object__dprtc__unbind__still_bound_json", stdout);
    let (code, stdout, stderr, _) =
        act(unbind_leaves_the_driver, "table", Family::Dprtc, &arguments);
    assert_eq!((code, stdout.as_str()), (Exit::Refused, ""));
    snapshot!("object__dprtc__unbind__still_bound_table", stderr);
}

/// An empty board holding dpci.0 and dpci.1, made by the family's create, unplugged and
/// unconnected, of `priorities` and `peer_priorities` priority levels.
fn ends(priorities: u8, peer_priorities: u8) -> FakeBackend {
    let board = FakeBackend::new();
    for (label, count) in [("ipc0", priorities), ("ipc1", peer_priorities)] {
        let operands = CreateOperands {
            container: None,
            label: ConstructName::from(label),
            configuration: Priorities::new(count).unwrap(),
        };
        CommunicationInterfaces::create(
            &Run::new(&board, &board, FakeBackend::DEFAULT_ROOT),
            &operands,
        )
        .unwrap();
    }
    board
}

/// Two communication interfaces of two priority levels each.
fn pair() -> FakeBackend {
    ends(2, 2)
}

/// Two communication interfaces of one and two priority levels.
fn mismatched() -> FakeBackend {
    ends(1, 2)
}

/// The pair, dpci.0 connected to dpci.1 and both plugged.
fn wired() -> FakeBackend {
    let board = pair();
    let operands = EdgeConnectOperands::new(PairEnd::new(0), PairEnd::new(1), true)
        .expect("a pair the family takes");
    CommunicationInterfaces::connect(
        &Run::new(&board, &board, FakeBackend::DEFAULT_ROOT),
        &operands,
    )
    .unwrap();
    board
}

/// Whether `ordinal`, a communication interface of the root, is plugged on the kept board.
fn plugged(kept: &Kept, ordinal: u32) -> bool {
    listed(kept, None, Family::Dpci)
        .iter()
        .any(|row| row.object == ObjectRef::new(Family::Dpci, ordinal) && row.plugged)
}

#[test]
fn a_connect_answers_with_both_interfaces_plugged_and_facing_each_other() {
    let arguments = ["connect", "dpci.0", "dpci.1"];
    let (code, stdout, stderr, kept) = act(pair, "json", Family::Dpci, &arguments);
    assert_eq!((code, stderr.as_str()), (Exit::Done, ""));
    let connected = json(&stdout);
    assert_eq!(connected["plugged"], true);
    assert_eq!(connected["connection"], "connected");
    assert_eq!(connected["peer"], "dpci.1");
    assert!(plugged(&kept, 0) && plugged(&kept, 1));
    snapshot!("object__dpci__connect__json", stdout);
    let (code, stdout, _, _) = act(pair, "table", Family::Dpci, &arguments);
    assert_eq!(code, Exit::Done);
    snapshot!("object__dpci__connect__table", stdout);
}

#[test]
fn a_connect_without_the_plug_leaves_both_interfaces_unplugged() {
    let arguments = ["connect", "dpci.0", "dpci.1", "--plug", "false"];
    let (code, stdout, stderr, kept) = act(pair, "json", Family::Dpci, &arguments);
    assert_eq!((code, stderr.as_str()), (Exit::Done, ""));
    let connected = json(&stdout);
    assert_eq!(connected["plugged"], false);
    assert_eq!(connected["peer"], "dpci.1");
    assert!(!plugged(&kept, 0) && !plugged(&kept, 1));
    snapshot!("object__dpci__connect__unplugged_json", stdout);
    let (code, stdout, _, _) = act(pair, "table", Family::Dpci, &arguments);
    assert_eq!(code, Exit::Done);
    snapshot!("object__dpci__connect__unplugged_table", stdout);
}

#[test]
fn a_disconnect_answers_with_the_interface_disconnected() {
    let (code, stdout, stderr, _) = act(wired, "json", Family::Dpci, &["disconnect", "dpci.0"]);
    assert_eq!((code, stderr.as_str()), (Exit::Done, ""));
    let disconnected = json(&stdout);
    assert_eq!(disconnected["connection"], "disconnected");
    assert_eq!(disconnected["peer"], serde_json::Value::Null);
    snapshot!("object__dpci__disconnect__json", stdout);
    let (code, stdout, _, _) = act(wired, "table", Family::Dpci, &["disconnect", "dpci.0"]);
    assert_eq!(code, Exit::Done);
    snapshot!("object__dpci__disconnect__table", stdout);
}

// The library reads both priority counts before it acts, so nothing is sent.
#[test]
fn a_connect_of_differing_priority_counts_is_refused_before_any_act() {
    let arguments = ["connect", "dpci.0", "dpci.1"];
    let (code, stdout, stderr, kept) = act(mismatched, "json", Family::Dpci, &arguments);
    assert_eq!((code, stderr.as_str()), (Exit::Refused, ""));
    let refused = json(&stdout);
    assert_eq!(refused["errors"][0]["code"], "E0429");
    assert_eq!(refused["errors"][0]["act"]["action"], "connect");
    assert!(!plugged(&kept, 0) && !plugged(&kept, 1));
    assert_eq!(kept.0.audit(), Vec::<String>::new());
    snapshot!("object__dpci__connect__priorities_differ_json", stdout);
    let (code, stdout, stderr, _) = act(mismatched, "table", Family::Dpci, &arguments);
    assert_eq!((code, stdout.as_str()), (Exit::Refused, ""));
    snapshot!("object__dpci__connect__priorities_differ_table", stderr);
}

#[test]
fn a_connect_naming_one_interface_twice_is_a_usage_error() {
    let stderr = usage_error(Family::Dpci, &["connect", "dpci.1", "dpci.1"]);
    assert!(
        stderr.starts_with(
            "error: dpci.1 cannot be connected to itself; name another communication interface\n"
        ),
        "{stderr}"
    );
    snapshot!("object__dpci__connect__same_table", stderr);
    let stderr = usage_error(Family::Dpci, &["connect", "dpci.1", "dpni.2"]);
    assert!(
        stderr.contains("dpni.2 is a dpni; it must be a dpci"),
        "{stderr}"
    );
}

/// The pair, whose connect is accepted and not applied.
fn connect_not_taken() -> FakeBackend {
    pair().with_connect_that_does_not_take()
}

/// The wired pair, whose disconnect is accepted and not applied.
fn disconnect_not_taken() -> FakeBackend {
    wired().with_disconnect_that_does_not_take()
}

// The connect plugs both ends before the act that does not show, so its two reads differ and it
// fails; the disconnect changes nothing, so it is refused.
#[test]
fn a_wiring_act_the_board_does_not_show_names_the_interface() {
    for (name, fresh, arguments, exit_code, code, action) in [
        (
            "connect__not_set_",
            connect_not_taken as fn() -> FakeBackend,
            &["connect", "dpci.0", "dpci.1"][..],
            Exit::Failed,
            "E0423",
            "connect",
        ),
        (
            "disconnect__not_set_",
            disconnect_not_taken,
            &["disconnect", "dpci.0"],
            Exit::Refused,
            "E0424",
            "disconnect",
        ),
    ] {
        let (exit, stdout, stderr, _) = act(fresh, "json", Family::Dpci, arguments);
        assert_eq!((exit, stderr.as_str()), (exit_code, ""), "{name}");
        let refused = json(&stdout);
        assert_eq!(refused["errors"][0]["code"], code, "{name}");
        assert_eq!(refused["errors"][0]["act"]["action"], action, "{name}");
        snapshot!(format!("object__dpci__{name}json"), stdout);
        let (exit, stdout, stderr, _) = act(fresh, "table", Family::Dpci, arguments);
        assert_eq!((exit, stdout.as_str()), (exit_code, ""), "{name}");
        assert!(stderr.contains("dpci.0"), "{name}: {stderr}");
        snapshot!(format!("object__dpci__{name}table"), stderr);
    }
}

/// An empty board opened at `dprc.5`, a root other than `dprc.1`.
fn another_root() -> FakeBackend {
    FakeBackend::new().with_root(DprcId::new(5))
}

#[test]
fn on_another_root_a_create_then_a_connect_act_in_that_root() {
    let kept = Kept::on(another_root(), DprcId::new(5));
    let run = |words: &[&str]| {
        let mut command = vec!["dpaa2ctl", "--root", "dprc.5", "--format", "json"];
        command.extend_from_slice(&["object", "dpci"]);
        command.extend_from_slice(words);
        let (code, stdout, stderr) = run_on(&command, kept.clone());
        assert_eq!((code, stderr.as_str()), (Exit::Done, ""), "{words:?}");
        json(&stdout)
    };
    let words = create_words(Family::Dpci, &[]);
    let ends = [run(&words), run(&words)].map(|created| created["id"].as_str().unwrap().to_owned());
    let connected = run(&["connect", &ends[0], &ends[1]]);
    assert_eq!(connected["peer"], ends[1].as_str());
    assert_eq!(connected["plugged"], true);
    let listed = listed(&kept, Some(DprcId::new(5)), Family::Dpci);
    assert_eq!(listed.len(), 2);
    assert!(listed.iter().all(|row| row.plugged));
}

// The debug object's create takes no container, so the run's root is where it lands.
#[test]
fn on_another_root_a_debug_object_create_lands_in_that_root() {
    let words = ["--root", "dprc.5", "create", "--label", "debug0"];
    let (code, stdout, stderr, kept) =
        act_on(another_root, DprcId::new(5), "json", Family::Dpdbg, &words);
    assert_eq!((code, stderr.as_str()), (Exit::Done, ""));
    let created = json(&stdout);
    assert_eq!(created["container"], "dprc.5");
    let [row] = &listed(&kept, Some(DprcId::new(5)), Family::Dpdbg)[..] else {
        panic!("one debug object is listed in the root");
    };
    assert_eq!(created["id"], row.object.to_string());
}
