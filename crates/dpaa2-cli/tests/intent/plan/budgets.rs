//! What the plan draws and where it lands: the admission, the unknown ceilings, the tenants'
//! containers, the undeclared containers, and the pool counts (nested-cli task 3.2).

use dpaa2_api::contract::fake::FakeBackend;
use dpaa2_api::core::family::Family;
use dpaa2_api::core::inventory::Ceiling;
use dpaa2_api::core::model::{DprcId, ObjectRef};
use dpaa2_api::families::dprc::{ObservedResident, Options, ResidentKind};
use dpaa2_api::families::pool_lifecycle::{ObservedPoolObject, RawLabel};
use dpaa2_api::testkit::ref_inventory;
use dpaa2_tools::orchestration::passes;
use dpaa2_tools::orchestration::run::Run;

use super::{
    REFERENCE, compiled, container_with, disruptive, document, empty, fresh, intent_file,
    reference, table,
};

/// The kernel terminating one 25G port.
const KERNEL_PORT: &str = "
[port.lan0]
dpmac = \"dpmac.4\"
rate = 25000
tenant = \"kernel\"
";

/// The kernel steers `up0` over dpmac.7 for itself and a poll-mode tenant.
pub const KERNEL_STEERED: &str = "
[tenant.vpp]
dataplane = \"userspace-poll\"
max_cores = 8

[port.p7]
dpmac = \"dpmac.7\"
rate = 10000
tenant = \"kernel\"

[shared_uplink.up0]
steered_by = \"kernel\"
uplink = \"p7\"
consumers = [\"kernel\", \"vpp\"]
";

/// The admission row of `family` in `scope` (`board` or a container id), if any.
fn budget<'a>(
    document: &'a serde_json::Value,
    scope: &str,
    family: &str,
) -> Option<&'a serde_json::Value> {
    document["admission"]["budgets"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| {
            let here = match scope {
                "board" => row["scope"]["board"] == true,
                id => row["scope"]["container"]["id"] == id,
            };
            here && row["family"] == family
        })
}

/// The pool count of `family` in the root.
fn root_census<'a>(document: &'a serde_json::Value, family: &str) -> &'a serde_json::Value {
    document["census"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["container"]["id"] == "dprc.1" && row["family"] == family)
        .unwrap()
}

/// `count` root objects of `family` labelled `label`, plugged, drawn or not.
fn seed_labelled(
    board: FakeBackend,
    family: Family,
    first: u32,
    count: u32,
    label: &str,
    drawn: bool,
) -> FakeBackend {
    (first..first + count).fold(board, |board, ordinal| {
        board.with_pool_object(
            FakeBackend::DEFAULT_ROOT,
            ObservedPoolObject {
                object: ObjectRef::new(family, ordinal),
                label: RawLabel::from(label),
                plugged: true,
                drawn,
            },
        )
    })
}

#[test]
fn a_fresh_board_admits_the_plan_and_lists_the_unknown_ceilings() {
    let document = document(reference, REFERENCE, &[]);
    assert_eq!(document["admission"]["verdict"], "admitted");
    let ceilings = document["ceilings"].as_array().unwrap();
    assert!(ceilings.iter().all(|row| row["ceiling"].is_null()));
    assert!(
        ceilings
            .iter()
            .any(|row| row["family"] == "dpio" && row["needed"] == 29)
    );
    let stdout = table(reference, REFERENCE, &[]);
    assert!(
        stdout.contains("\nceilings: 3\n  FAMILY  NEEDED  CEILING\n"),
        "{stdout}"
    );
}

#[test]
fn an_over_budget_root_pool_is_a_refused_row() {
    let file = intent_file(KERNEL_PORT);
    let document = document(empty, &file, &[]);
    assert_eq!(document["admission"]["verdict"], "refused");
    let row = budget(&document, "dprc.1", "dpbp").unwrap();
    assert_eq!(row["verdict"], "refused");
    assert_eq!(row["free"], 0);
}

/// The kernel-steered plan's root pools, one dpmcp short.
fn pool_tight() -> FakeBackend {
    let board = FakeBackend::new().with_inventory(ref_inventory(16));
    let plan = compiled(&board, KERNEL_STEERED).plan;
    let mut board = board;
    let mut first = 0;
    for family in [Family::Dpmcp, Family::Dpbp, Family::Dpcon, Family::Dpio] {
        let required = match family {
            Family::Dpio => dpaa2_api::families::dpio::derived_seats(
                &plan,
                &dpaa2_api::intent::compiled::Container::Root,
            ),
            _ => dpaa2_api::families::pool_lifecycle::derived_requirement(
                &plan,
                &dpaa2_api::intent::compiled::Container::Root,
                match family {
                    Family::Dpmcp => dpaa2_api::families::pool_lifecycle::PoolFamily::Dpmcp,
                    Family::Dpbp => dpaa2_api::families::pool_lifecycle::PoolFamily::Dpbp,
                    _ => dpaa2_api::families::pool_lifecycle::PoolFamily::Dpcon,
                },
            ),
        };
        let count = u32::try_from(if family == Family::Dpmcp {
            required - 1
        } else {
            required
        })
        .unwrap();
        board = seed_labelled(board, family, first, count, "kernel", true);
        first += count;
    }
    board
}

#[test]
fn a_pool_tight_root_refuses_the_demux_companion_dpmcp() {
    let file = intent_file(KERNEL_STEERED);
    let document = document(pool_tight, &file, &[]);
    let row = budget(&document, "dprc.1", "dpmcp").unwrap();
    assert_eq!(
        (row["needed"].as_i64(), row["free"].as_i64()),
        (Some(1), Some(0))
    );
    assert_eq!(row["verdict"], "refused");
}

/// A fresh board whose board-wide dpbp pool has `free` left.
fn bp_free(free: i64) -> FakeBackend {
    let mut inventory = ref_inventory(16);
    inventory
        .ceilings
        .insert(Family::Dpbp, Ceiling::Counted(free));
    FakeBackend::new().with_inventory(inventory)
}

#[test]
fn an_exhausted_board_dpbp_pool_is_refused_on_the_summed_draw() {
    let file = intent_file(KERNEL_STEERED);
    let document = document(|| bp_free(1), &file, &[]);
    let row = budget(&document, "board", "dpbp").unwrap();
    assert_eq!(
        (row["needed"].as_i64(), row["free"].as_i64()),
        (Some(4), Some(1))
    );
    assert_eq!(row["verdict"], "refused");
}

#[test]
fn a_demux_only_dpbp_draw_is_judged_on_the_board_row_alone() {
    let file = intent_file(KERNEL_STEERED);
    let document = document(|| bp_free(0), &file, &[]);
    let row = budget(&document, "board", "dpbp").unwrap();
    assert_eq!(
        (row["needed"].as_i64(), row["free"].as_i64()),
        (Some(3), Some(0))
    );
    assert_eq!(row["verdict"], "refused");
    assert!(budget(&document, "dprc.1", "dpbp").is_none(), "{document}");
}

#[test]
fn the_pool_counts_name_the_root_pools_and_the_seats() {
    let file = intent_file(KERNEL_PORT);
    let document = document(reference, &file, &[]);
    for family in ["dpbp", "dpmcp", "dpcon", "dpio"] {
        let row = root_census(&document, family);
        assert!(row["required"].as_i64().unwrap() > 0, "{row}");
    }
}

/// The kernel's root dpbp pool holds two more than it needs, all free.
fn managed_surplus() -> FakeBackend {
    seed_labelled(
        fresh(ref_inventory(16)),
        Family::Dpbp,
        200,
        4,
        "kernel",
        false,
    )
}

/// The kernel's root dpbp pool holds one more than it needs, all drawn.
fn drawn_surplus() -> FakeBackend {
    seed_labelled(
        fresh(ref_inventory(16)),
        Family::Dpbp,
        200,
        3,
        "kernel",
        true,
    )
}

#[test]
fn a_root_surplus_stays_until_a_reboot() {
    let file = intent_file(KERNEL_PORT);
    let document = document(managed_surplus, &file, &[]);
    assert_eq!(root_census(&document, "dpbp")["reboot_required"], true);
}

#[test]
fn a_drawn_root_surplus_is_not_refused() {
    let file = intent_file(KERNEL_PORT);
    let document = document(drawn_surplus, &file, &[]);
    assert_eq!(root_census(&document, "dpbp")["reboot_required"], true);
    assert_eq!(document["refused"], serde_json::json!([]));
}

#[test]
fn a_missing_container_is_created() {
    let stdout = table(reference, REFERENCE, &[]);
    assert!(
        stdout.contains(
            "\ncontainers: 1\n  CONTAINER    TENANT  ACTION  CLASS       BOUND  DRIVER\n  \
             dprc/router  router  create  disruptive  -      -\n"
        ),
        "{stdout}"
    );
}

/// An undeclared container holding a created and an assigned-in resident.
fn orphan(label: &str, options: Options) -> dpaa2_api::plan::dprc::ObservedContainer {
    let mut container = container_with(label, options);
    for (object, origin) in [
        (ObjectRef::new(Family::Dpbp, 1), ResidentKind::CreatedIn),
        (ObjectRef::new(Family::Dpmcp, 2), ResidentKind::AssignedIn),
    ] {
        container.residents.insert(
            object,
            ObservedResident {
                origin: Some(origin),
                plugged: false,
            },
        );
    }
    container
}

/// A full candidate, a partial one, and an unlabelled container.
fn undeclared() -> FakeBackend {
    reference()
        .with_container(DprcId::new(2), orphan("full", Options::DEFAULT))
        .with_container(
            DprcId::new(3),
            orphan(
                "partial",
                Options {
                    spawn: false,
                    ..Options::DEFAULT
                },
            ),
        )
        .with_container(DprcId::new(4), orphan("", Options::DEFAULT))
}

#[test]
fn undeclared_containers_are_candidates_or_left_alone() {
    let stdout = table(undeclared, REFERENCE, &[]);
    assert!(stdout.contains("\nprune: 3\n"), "{stdout}");
    snapshot!("undeclared_table", stdout);
    let document = document(undeclared, REFERENCE, &["--prune"]);
    let kinds: Vec<(&str, &str)> = document["prune"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| {
            (
                row["kind"].as_str().unwrap(),
                row["disposition"].as_str().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        kinds,
        [
            ("candidate", "destroy"),
            ("partial-candidate", "destroy"),
            ("report-only", "untouched")
        ]
    );
    assert_eq!(
        document["prune"][1]["unmatched"],
        serde_json::json!(["options"])
    );
    assert_eq!(document["prune"][0]["parent_gains"], 1);
}

#[test]
fn no_undeclared_container_is_prune_none() {
    assert!(table(reference, REFERENCE, &[]).contains("\nprune: none\n"));
}

/// The reference router's child, created and populated by a run.
fn converged_child() -> FakeBackend {
    let board = reference();
    let plan = compiled(
        &board,
        &std::fs::read_to_string(REFERENCE)
            .unwrap()
            .replace("[intent]\nschema = 1\n", ""),
    )
    .plan;
    passes::converge_containers(
        &plan,
        &Run::new(&board, &board, FakeBackend::DEFAULT_ROOT),
        disruptive(),
    )
    .unwrap();
    passes::converge_population(
        &plan,
        &Run::new(&board, &board, FakeBackend::DEFAULT_ROOT),
        disruptive(),
    )
    .unwrap();
    board
}

#[test]
fn a_converged_child_plans_no_population_change() {
    let document = document(converged_child, REFERENCE, &[]);
    let child = document["containers"][0]["container"]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    assert!(
        document["changes"]
            .as_array()
            .unwrap()
            .iter()
            .all(|row| row["in"]["id"] != child.as_str()),
        "{document}"
    );
    for row in document["census"].as_array().unwrap() {
        if row["container"]["id"] == child.as_str() {
            assert_eq!(row["required"], row["managed"], "{row}");
        }
    }
    snapshot!(
        "converged_child_table",
        table(converged_child, REFERENCE, &[])
    );
}
