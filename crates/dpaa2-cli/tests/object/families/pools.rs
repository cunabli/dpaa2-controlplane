//! `object <family> show` for the pool families, one loop over the families, on one fake board
//! (nested-cli task 5.4), and the verbs that create, destroy and label them on a board the test
//! keeps (object-mutations task 3.1).

use std::collections::BTreeMap;

use dpaa2_api::contract::McControl;
use dpaa2_api::contract::fake::FakeBackend;
use dpaa2_api::core::family::Family;
use dpaa2_api::core::model::{DprcId, ObjectRef};
use dpaa2_api::core::types::ConstructName;
use dpaa2_api::families::dpio::Priorities;
use dpaa2_api::families::dprc::{ContainerState, Options};
use dpaa2_api::families::pool_lifecycle::{ObservedPoolObject, RawDriver, RawLabel};
use dpaa2_api::intent::compiled::Container;
use dpaa2_api::plan::dprc::ObservedContainer;
use dpaa2_cli::error::exit::Exit;

use crate::common::board::Kept;
use crate::common::{BoardOf, intent_file, run_on};

/// The families whose `show` reads custody.
const POOLS: [Family; 4] = [Family::Dpbp, Family::Dpio, Family::Dpcon, Family::Dpmcp];

/// A configuration file no test writes.
const NO_FILE: &str = "/no/such/directory/topology.toml";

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

fn row(family: Family, id: u32, label: &str, plugged: bool) -> ObservedPoolObject {
    ObservedPoolObject {
        object: ObjectRef::new(family, id),
        label: RawLabel::from(label),
        plugged,
        drawn: false,
    }
}

/// Of every pool family, the child dprc.2 holds object 3 labelled neta; the root holds object 4
/// unlabelled and unplugged, and object 5 labelled vendor.
fn board() -> FakeBackend {
    let child = DprcId::new(2);
    let mut board = FakeBackend::new().with_container(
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
    );
    for family in POOLS {
        board = board
            .with_pool_object(child, row(family, 3, "neta", true))
            .with_pool_object(FakeBackend::DEFAULT_ROOT, row(family, 4, "", false))
            .with_pool_object(FakeBackend::DEFAULT_ROOT, row(family, 5, "vendor", true));
    }
    board
}

/// A configuration file that declares the name neta.
fn declaring() -> String {
    intent_file("[port.neta]\ndpmac = \"dpmac.7\"\nrate = 10000\n")
}

/// Runs `object <family> show <object>` on the board, in `format`, with `config` as the
/// configuration file.
fn show(format: &str, family: Family, object: &str, config: &str) -> (Exit, String, String) {
    let command = [
        "dpaa2ctl",
        "--format",
        format,
        "--config",
        config,
        "object",
        family.as_str(),
        "show",
        object,
    ];
    run_on(&command, BoardOf(board))
}

/// The keys the report of an object of `family` adds to a pool object's, which no backend reads
/// back.
fn unknown_keys(family: Family) -> &'static [&'static str] {
    match family {
        Family::Dpio => &["num_priorities", "channel_mode"],
        Family::Dpcon => &["num_priorities"],
        _ => &[],
    }
}

fn json(stdout: &str) -> serde_json::Value {
    serde_json::from_str(stdout).unwrap()
}

#[test]
fn show_of_a_declared_label_reads_managed_custody() {
    let config = declaring();
    for family in POOLS {
        let name = family.as_str();
        let object = format!("{name}.3");
        let (code, stdout, stderr) = show("table", family, &object, &config);
        assert_eq!((code, stderr.as_str()), (Exit::Done, ""), "{family}");
        let unknown: String = unknown_keys(family)
            .iter()
            .flat_map(|key| [key, ": unknown\n"])
            .collect();
        assert_eq!(
            stdout,
            format!(
                "id: {object}\ncontainer: dprc.2\nlabel: neta\nplugged: yes\ncustody: managed\n\
                 {unknown}"
            ),
            "{family}"
        );
        snapshot!(format!("object__{name}__show__table"), stdout);
        let (code, stdout, stderr) = show("json", family, &object, &config);
        assert_eq!((code, stderr.as_str()), (Exit::Done, ""), "{family}");
        let mut expected = serde_json::json!({
            "kind": name,
            "schema_version": 1,
            "family": name,
            "id": object,
            "container": "dprc.2",
            "label": "neta",
            "plugged": true,
            "custody": "managed",
        });
        for key in unknown_keys(family) {
            expected[key] = serde_json::Value::Null;
        }
        assert_eq!(json(&stdout), expected, "{family}");
        snapshot!(format!("object__{name}__show__json"), stdout);
    }
}

#[test]
fn show_without_a_configuration_file_reads_unknown_custody() {
    let (code, stdout, stderr) = show("table", Family::Dpbp, "dpbp.3", NO_FILE);
    assert_eq!((code, stderr.as_str()), (Exit::Done, ""));
    assert_eq!(
        stdout,
        "id: dpbp.3\ncontainer: dprc.2\nlabel: neta\nplugged: yes\ncustody: unknown\n"
    );
    snapshot!("object__dpbp__show__unknown_custody_table", stdout);
    let (code, stdout, stderr) = show("json", Family::Dpbp, "dpbp.3", NO_FILE);
    assert_eq!((code, stderr.as_str()), (Exit::Done, ""));
    assert_eq!(json(&stdout)["custody"], serde_json::Value::Null);
    snapshot!("object__dpbp__show__unknown_custody_json", stdout);
}

#[test]
fn show_with_an_invalid_configuration_file_is_a_coded_failure() {
    let invalid = intent_file("[port.neta]\nrate = \"fast\"\n");
    let (code, stdout, stderr) = show("table", Family::Dpbp, "dpbp.3", &invalid);
    assert_eq!((code, stdout.as_str()), (Exit::Refused, ""));
    assert_eq!(
        stderr,
        "error[E0100]: invalid-intent: invalid type: string \"fast\", \
         expected i64\n"
    );
    let (code, stdout, stderr) = show("json", Family::Dpbp, "dpbp.3", &invalid);
    assert_eq!((code, stderr.as_str()), (Exit::Refused, ""));
    let document = json(&stdout);
    assert_eq!(document["kind"], "error");
    assert_eq!(document["errors"][0]["code"], "E0100");
}

#[test]
fn show_of_an_unlabelled_object_reads_dpl_born_custody() {
    let (code, stdout, stderr) = show("table", Family::Dpbp, "dpbp.4", &declaring());
    assert_eq!((code, stderr.as_str()), (Exit::Done, ""));
    assert_eq!(
        stdout,
        "id: dpbp.4\ncontainer: dprc.1\nlabel: -\nplugged: no\ncustody: dpl-born\n"
    );
    snapshot!("object__dpbp__show__dpl_born_table", stdout);
}

#[test]
fn show_of_an_undeclared_label_reads_foreign_custody() {
    let (code, stdout, stderr) = show("table", Family::Dpbp, "dpbp.5", &declaring());
    assert_eq!((code, stderr.as_str()), (Exit::Done, ""));
    assert_eq!(
        stdout,
        "id: dpbp.5\ncontainer: dprc.1\nlabel: vendor\nplugged: yes\ncustody: foreign\n"
    );
    snapshot!("object__dpbp__show__foreign_table", stdout);
}

#[test]
fn show_of_an_absent_pool_object_is_a_coded_refusal() {
    let (code, stdout, stderr) = show("table", Family::Dpbp, "dpbp.9", NO_FILE);
    assert_eq!((code, stdout.as_str()), (Exit::Refused, ""));
    assert_eq!(
        stderr,
        "error[E0415]: object-not-found: dpbp.9 is not held by dprc.1\n  object: dpbp.9\n"
    );
    snapshot!("object__dpbp__show__absent_table", stderr);
    let (code, stdout, stderr) = show("json", Family::Dpbp, "dpbp.9", NO_FILE);
    assert_eq!((code, stderr.as_str()), (Exit::Refused, ""));
    assert_eq!(json(&stdout)["errors"][0]["name"], "object-not-found");
    snapshot!("object__dpbp__show__absent_json", stdout);
}

#[test]
fn show_takes_only_an_object_of_its_family() {
    let (code, stdout, _) = show("table", Family::Dpbp, "dpio.3", NO_FILE);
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

/// Runs `object <family>` with `arguments`, in `format`, on a fresh board `fresh` builds and the
/// test keeps: the exit, stdout, stderr and the board as the run left it.
fn act(
    fresh: fn() -> FakeBackend,
    format: &str,
    family: Family,
    arguments: &[&str],
) -> (Exit, String, String, Kept) {
    let board = Kept::new(fresh());
    let mut command = vec!["dpaa2ctl", "--format", format, "object", family.as_str()];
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

/// Runs a create of each pool family with `arguments` on a fresh board `fresh` builds: the new
/// object is read back as `container` holds it, labelled pool0, and plugged as `plugged` says.
fn creates(
    fresh: fn() -> FakeBackend,
    arguments: &[&str],
    container: Option<DprcId>,
    plugged: bool,
    case: &str,
) {
    let holder = container.map_or_else(|| "dprc.1".to_owned(), |child| child.to_string());
    for family in POOLS {
        let name = family.as_str();
        let (code, stdout, stderr, kept) = act(fresh, "json", family, arguments);
        assert_eq!((code, stderr.as_str()), (Exit::Done, ""), "{family}");
        let created = json(&stdout);
        assert_eq!(created["kind"], name, "{family}");
        assert_eq!(created["container"], holder.as_str(), "{family}");
        assert_eq!(created["label"], "pool0", "{family}");
        assert_eq!(created["plugged"], plugged, "{family}");
        for key in unknown_keys(family) {
            assert_eq!(created[key], serde_json::Value::Null, "{family} {key}");
        }
        let id = created["id"].as_str().unwrap();
        let row = listed(&kept, container, id).expect("the holder lists the object");
        assert_eq!(
            (row.label.as_str(), row.plugged),
            ("pool0", plugged),
            "{family}"
        );
        if container.is_some() {
            assert_eq!(listed(&kept, None, id), None, "{family}");
        }
        snapshot!(format!("object__{name}__create__{case}json"), stdout);
        let (code, stdout, _, _) = act(fresh, "table", family, arguments);
        assert_eq!(code, Exit::Done, "{family}");
        snapshot!(format!("object__{name}__create__{case}table"), stdout);
    }
}

#[test]
fn a_root_create_answers_with_the_new_object_labelled_and_plugged() {
    creates(
        FakeBackend::new,
        &["create", "--label", "pool0"],
        None,
        true,
        "",
    );
}

#[test]
fn a_create_told_not_to_plug_leaves_the_object_unplugged() {
    let arguments = ["create", "--label", "pool0", "--plug", "false"];
    creates(FakeBackend::new, &arguments, None, false, "unplugged_");
}

#[test]
fn a_create_told_to_plug_answers_as_the_default() {
    for family in POOLS {
        let default = act(
            FakeBackend::new,
            "json",
            family,
            &["create", "--label", "pool0"],
        );
        let words = ["create", "--label", "pool0", "--plug", "true"];
        let told = act(FakeBackend::new, "json", family, &words);
        assert_eq!(
            (told.0, told.1, told.2),
            (default.0, default.1, default.2),
            "{family}"
        );
    }
}

#[test]
fn a_create_in_a_child_is_held_there() {
    let arguments = ["create", "--label", "pool0", "--container", "dprc.2"];
    creates(with_child, &arguments, Some(DprcId::new(2)), true, "child_");
}

#[test]
fn a_create_without_its_label_is_a_usage_error_that_creates_nothing() {
    for family in POOLS {
        let (code, stdout, stderr, kept) = act(FakeBackend::new, "table", family, &["create"]);
        assert_eq!((code, stdout.as_str()), (Exit::Usage, ""), "{family}");
        assert!(stderr.contains("--label"), "{stderr}");
        assert_eq!(
            kept.0.observe_objects(None).unwrap(),
            Vec::new(),
            "{family}"
        );
    }
}

#[test]
fn a_create_giving_every_attribute_reads_each_back_as_unknown() {
    for (family, arguments) in [
        (Family::Dpcon, &["--num-priorities", "4"][..]),
        (
            Family::Dpio,
            &["--num-priorities", "4", "--channel-mode", "no-channel"][..],
        ),
    ] {
        let name = family.as_str();
        let mut words = vec!["create", "--label", "pool0"];
        words.extend_from_slice(arguments);
        let (code, stdout, stderr, _) = act(FakeBackend::new, "json", family, &words);
        assert_eq!((code, stderr.as_str()), (Exit::Done, ""), "{family}");
        let created = json(&stdout);
        for key in unknown_keys(family) {
            assert_eq!(created[key], serde_json::Value::Null, "{family} {key}");
        }
        snapshot!(format!("object__{name}__create__every_option_json"), stdout);
        let (code, stdout, _, _) = act(FakeBackend::new, "table", family, &words);
        assert_eq!(code, Exit::Done, "{family}");
        snapshot!(
            format!("object__{name}__create__every_option_table"),
            stdout
        );
    }
}

#[test]
fn a_priority_count_out_of_range_or_an_unknown_channel_mode_is_a_usage_error() {
    for family in [Family::Dpcon, Family::Dpio] {
        for count in ["0", "9"] {
            let words = ["create", "--label", "pool0", "--num-priorities", count];
            let (code, stdout, stderr, kept) = act(FakeBackend::new, "table", family, &words);
            assert_eq!((code, stdout.as_str()), (Exit::Usage, ""), "{family}");
            let sentence = format!("{count} is outside 1 to {}", Priorities::MAX);
            assert!(stderr.contains(&sentence), "{stderr}");
            assert_eq!(
                kept.0.observe_objects(None).unwrap(),
                Vec::new(),
                "{family}"
            );
        }
    }
    let words = ["create", "--label", "pool0", "--channel-mode", "bogus"];
    let (code, stdout, stderr, _) = act(FakeBackend::new, "table", Family::Dpio, &words);
    assert_eq!((code, stdout.as_str()), (Exit::Usage, ""));
    assert!(stderr.contains("bogus"), "{stderr}");
}

#[test]
fn a_destroy_unlists_the_object() {
    for family in POOLS {
        let name = family.as_str();
        let object = format!("{name}.4");
        let (code, stdout, stderr, kept) = act(board, "json", family, &["destroy", &object]);
        assert_eq!((code, stderr.as_str()), (Exit::Done, ""), "{family}");
        let destroyed = json(&stdout);
        assert_eq!(destroyed["kind"], "object_presence", "{family}");
        assert_eq!(destroyed["listed"], false, "{family}");
        assert_eq!(listed(&kept, None, &object), None, "{family}");
        snapshot!(format!("object__{name}__destroy__json"), stdout);
        let (code, stdout, _, _) = act(board, "table", family, &["destroy", &object]);
        assert_eq!(code, Exit::Done, "{family}");
        snapshot!(format!("object__{name}__destroy__table"), stdout);
    }
}

#[test]
fn a_destroy_of_an_absent_object_is_refused_before_any_act() {
    let arguments = ["destroy", "dpbp.9"];
    let (code, stdout, stderr, kept) = act(board, "json", Family::Dpbp, &arguments);
    assert_eq!((code, stderr.as_str()), (Exit::Refused, ""));
    assert_eq!(json(&stdout)["errors"][0]["code"], "E0415");
    assert_eq!(kept.0.audit(), Vec::<String>::new());
    snapshot!("object__dpbp__destroy__absent_json", stdout);
    let (code, stdout, stderr, _) = act(board, "table", Family::Dpbp, &arguments);
    assert_eq!((code, stdout.as_str()), (Exit::Refused, ""));
    snapshot!("object__dpbp__destroy__absent_table", stderr);
}

#[test]
fn a_config_sets_the_label_and_reads_it_back() {
    for family in POOLS {
        let name = family.as_str();
        let object = format!("{name}.3");
        let arguments = ["config", object.as_str(), "--label", "lan1"];
        let (code, stdout, stderr, kept) = act(board, "json", family, &arguments);
        assert_eq!((code, stderr.as_str()), (Exit::Done, ""), "{family}");
        assert_eq!(json(&stdout)["label"], "lan1", "{family}");
        let row = listed(&kept, Some(DprcId::new(2)), &object).unwrap();
        assert_eq!(row.label.as_str(), "lan1", "{family}");
        snapshot!(format!("object__{name}__config__json"), stdout);
        let (code, stdout, _, _) = act(board, "table", family, &arguments);
        assert_eq!(code, Exit::Done, "{family}");
        snapshot!(format!("object__{name}__config__table"), stdout);
    }
}

#[test]
fn a_config_needs_its_label() {
    let (code, stdout, stderr, _) = act(board, "table", Family::Dpbp, &["config", "dpbp.3"]);
    assert_eq!((code, stdout.as_str()), (Exit::Usage, ""));
    assert!(stderr.contains("--label"), "{stderr}");
}

#[test]
fn a_config_of_an_absent_object_is_refused_before_any_act() {
    let arguments = ["config", "dpbp.9", "--label", "lan1"];
    let (code, stdout, stderr, kept) = act(board, "json", Family::Dpbp, &arguments);
    assert_eq!((code, stderr.as_str()), (Exit::Refused, ""));
    assert_eq!(json(&stdout)["errors"][0]["code"], "E0415");
    assert_eq!(kept.0.audit(), Vec::<String>::new());
    snapshot!("object__dpbp__config__absent_json", stdout);
    let (code, stdout, stderr, _) = act(board, "table", Family::Dpbp, &arguments);
    assert_eq!((code, stdout.as_str()), (Exit::Refused, ""));
    snapshot!("object__dpbp__config__absent_table", stderr);
}

/// The shown board, whose wire label set is accepted and not applied.
fn label_not_set() -> FakeBackend {
    board().with_wire_label_set_that_does_not_take()
}

#[test]
fn a_label_the_board_does_not_apply_is_refused_with_what_it_reads() {
    let arguments = ["config", "dpbp.3", "--label", "lan1"];
    let (code, stdout, stderr, _) = act(label_not_set, "json", Family::Dpbp, &arguments);
    assert_eq!((code, stderr.as_str()), (Exit::Refused, ""));
    let refused = json(&stdout);
    assert_eq!(refused["errors"][0]["code"], "E0421");
    assert_eq!(refused["standing"]["label"], "neta");
    snapshot!("object__dpbp__config__label_not_set_json", stdout);
    let (code, stdout, stderr, _) = act(label_not_set, "table", Family::Dpbp, &arguments);
    assert_eq!((code, stdout.as_str()), (Exit::Refused, ""));
    snapshot!("object__dpbp__config__label_not_set_table", stderr);
}

/// The shown board, with the kernel's driver holding dpio.5 in the root.
fn driver_holds_one() -> FakeBackend {
    board().with_bound_object(
        ObjectRef::new(Family::Dpio, 5),
        RawDriver::from("fsl_mc_dpio"),
    )
}

// The driver takes no I/O portal after boot, so a plug where it serves is refused.
#[test]
fn an_io_portal_plugged_where_a_driver_holds_one_is_refused() {
    let arguments = ["create", "--label", "pool0"];
    let (code, stdout, stderr, kept) = act(driver_holds_one, "json", Family::Dpio, &arguments);
    assert_eq!((code, stderr.as_str()), (Exit::Refused, ""));
    let refused = json(&stdout);
    assert_eq!(refused["errors"][0]["code"], "E0430");
    assert_eq!(refused["errors"][0]["act"]["action"], "create");
    assert_eq!(
        kept.0.observe_objects(None).unwrap(),
        driver_holds_one().observe_objects(None).unwrap()
    );
    assert_eq!(kept.0.audit(), Vec::<String>::new());
    snapshot!("object__dpio__create__driver_holds_one_json", stdout);
    let (code, stdout, stderr, _) = act(driver_holds_one, "table", Family::Dpio, &arguments);
    assert_eq!((code, stdout.as_str()), (Exit::Refused, ""));
    snapshot!("object__dpio__create__driver_holds_one_table", stderr);
}
