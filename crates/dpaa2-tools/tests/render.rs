//! Snapshot tests over the pure render functions (design D9; ADR-0006). Inputs are built
//! through the public API — a hand-built [`Intent`] and [`Inventory`] compiled by
//! [`compile`] — so the frozen text is the operator's real dry-run, board-free.

use std::collections::BTreeMap;

use dpaa2_api::contract::fake::FakeBackend;
use dpaa2_api::core::family::Family;
use dpaa2_api::core::inventory::{
    Availability, Ceiling, DpmacLinkType, DpmacOffer, EthInterface, Inventory,
};
use dpaa2_api::core::model::{DpmacId, DprcId, MacMode, ObjectRef};
use dpaa2_api::families::dpdmux::Refusal;
use dpaa2_api::families::dpio::derived_seats;
use dpaa2_api::families::pool_lifecycle::{
    ObservedPoolObject, PoolFamily, RawLabel, derived_requirement,
};
use dpaa2_api::intent::compiled::Attributes;
use dpaa2_api::intent::compiled::Container;
use dpaa2_api::intent::refuse::{Compiled, compile};
use dpaa2_api::intent::{
    Crypto, Dataplane, Extra, Fabric, Intent, Isolation, Member, Port, SharedUplink, Switching,
    Tenant, TenantRef, kernel_tenant,
};
use dpaa2_api::plan::Class;
use dpaa2_api::plan::dpdmux::{MuxPlan, MuxRefusal, MuxStep, plan_shared_uplink};
use dpaa2_api::plan::reconcile::{ReconcileOptions, reconcile_with};
use dpaa2_api::testkit::ref_inventory;
use dpaa2_tools::engine::{self, DemuxVerdict, DemuxWork};
use dpaa2_tools::render::{
    render_admission, render_admission_refusal, render_demuxes, render_dry_run, render_links,
    render_pool_drift, render_refusals, render_switches,
};

const RESERVED_17: &str = "ADR-0003 §3: management plane (dpni.0)";

fn offer(id: u32, rate: i64, avail: Availability) -> (DpmacId, DpmacOffer) {
    let d = DpmacId::new(id);
    (
        d,
        DpmacOffer {
            id: d,
            max_rate: rate,
            eth_if: EthInterface::Xfi,
            link_type: DpmacLinkType::Phy,
            avail,
        },
    )
}

fn inventory() -> Inventory {
    let dpmacs = BTreeMap::from([
        offer(17, 1_000, Availability::Reserved(RESERVED_17.to_owned())),
        offer(4, 25_000, Availability::Free),
        offer(7, 10_000, Availability::Free),
        offer(9, 10_000, Availability::Free),
    ]);
    let ceilings = BTreeMap::from([
        (Family::Dprc, Ceiling::Unknown),
        (
            Family::Dpni,
            Ceiling::Observed {
                n: 18,
                provenance: "ADR-0011 decision 2".to_owned(),
            },
        ),
        (Family::Dpbp, Ceiling::Counted(63)),
        (Family::Dpio, Ceiling::Unknown),
        (Family::Dpcon, Ceiling::Unknown),
        (
            Family::Dpmcp,
            Ceiling::Observed {
                n: 203,
                provenance: "ADR-0011 decision 3".to_owned(),
            },
        ),
        (Family::Dpseci, Ceiling::Unknown),
        (Family::Dpsw, Ceiling::Unknown),
    ]);
    Inventory {
        cpus: 16,
        dpmacs,
        labels: BTreeMap::new(),
        ceilings,
    }
}

fn poll(name: &str) -> Tenant {
    Tenant {
        name: name.into(),
        dataplane: Dataplane::UserspacePoll,
        max_cores: 16,
        isolation: Isolation::Isolated,
        renamed: None,
        priority: None,
    }
}

fn port(name: &str, dpmac: u32, rate: i64, tenant: &str) -> Port {
    Port {
        name: name.into(),
        dpmac: DpmacId::new(dpmac),
        rate,
        tenant: TenantRef::from_name(tenant.into()),
        mac: None,
        mac_mode: MacMode::Assert,
        renamed: None,
    }
}

/// A userspace-poll router on two 10G ports with a dpio extra, beside a
/// kernel-owned port (the kernel tenant declared explicitly, as the frontend's
/// completion would inject it): exercises the poll-mode T tree, the raise-only
/// extra, and the kernel per-CPU draw all at once.
#[test]
fn dry_run_reference() {
    let intent = Intent {
        tenants: vec![kernel_tenant(16), poll("router")],
        ports: vec![
            port("wan0", 7, 10_000, "router"),
            port("wan1", 9, 10_000, "router"),
            port("lan0", 4, 25_000, "kernel"),
        ],
        extras: [Extra {
            tenant: "router".into(),
            family: Family::Dpio,
            count: 3,
        }]
        .into_iter()
        .collect(),
        ..Intent::empty()
    };
    let compiled = compile(&intent, &inventory()).expect("intent must compile");
    let desired = compiled.desired_topology_root(&intent);
    // Empty board: the dry-run prints the transitions that would build the ports.
    let observed = dpaa2_api::core::model::ObservedTopology {
        dpnis: vec![],
        dpmacs: vec![],
    };
    let plan = reconcile_with(
        &desired,
        &observed,
        ReconcileOptions::default(),
        &std::collections::BTreeSet::new(),
    );
    insta::assert_snapshot!(render_dry_run(&compiled.plan, &compiled.warnings, &plan));
}

/// A crypto tenant plus a warning-bearing mix, to freeze the warnings block and a
/// dpseci provenance node.
#[test]
fn dry_run_crypto_and_warning() {
    let intent = Intent {
        tenants: vec![poll("router")],
        ports: vec![
            port("wan0", 7, 10_000, "router"),
            port("wan1", 4, 25_000, "router"),
        ],
        crypto: vec![Crypto {
            tenant: "router".into(),
            flows: 4,
        }],
        ..Intent::empty()
    };
    let compiled = compile(&intent, &inventory()).expect("intent must compile");
    let desired = compiled.desired_topology_root(&intent);
    let observed = dpaa2_api::core::model::ObservedTopology {
        dpnis: vec![],
        dpmacs: vec![],
    };
    let plan = reconcile_with(
        &desired,
        &observed,
        ReconcileOptions::default(),
        &std::collections::BTreeSet::new(),
    );
    insta::assert_snapshot!(render_dry_run(&compiled.plan, &compiled.warnings, &plan));
}

/// A kernel-steered switched domain with a declared `mac_table_size`: the dry-run
/// names the MAC-table sizing rule (`mac-table`) above the base `dpsw` rule it
/// inputs, and the dpsw attrs line carries the derived `max_fdb_entries`
/// (256 × 2 ports = 512) (dpsw-typestate task 2.1). `cpus = 1` keeps the dpio draw
/// small so the dpsw block is easy to read.
#[test]
fn dry_run_switched_domain() {
    let mut inv = inventory();
    inv.cpus = 1;
    let intent = Intent {
        tenants: vec![kernel_tenant(1)],
        ports: vec![
            port("lan0", 7, 10_000, "kernel"),
            port("lan1", 9, 10_000, "kernel"),
        ],
        fabrics: vec![Fabric {
            name: "lan".into(),
            switching: Switching::Hardware,
            forwarded_by: "kernel".into(),
            members: vec![Member::Port("lan0".into()), Member::Port("lan1".into())],
            mac_table_size: Some(256),
            renamed: None,
        }],
        ..Intent::empty()
    };
    let compiled = compile(&intent, &inv).expect("intent must compile");
    let desired = compiled.desired_topology_root(&intent);
    let observed = dpaa2_api::core::model::ObservedTopology {
        dpnis: vec![],
        dpmacs: vec![],
    };
    let plan = reconcile_with(
        &desired,
        &observed,
        ReconcileOptions::default(),
        &std::collections::BTreeSet::new(),
    );
    let dry = render_dry_run(&compiled.plan, &compiled.warnings, &plan);
    // A fresh board with no dpsw pool rows: plan_switches judges the lone root dpsw a Create, so
    // the preview shows the Disruptive headline the switch pass would gate on (dpsw-hardening task 5.1).
    let mc = FakeBackend::new();
    let switches = engine::plan_switches(&compiled.plan, &mc).expect("switch plan must read");
    let switches = render_switches(&compiled.plan, &switches);
    insta::assert_snapshot!(format!("{dry}{switches}"));
}

/// A kernel-steered shared uplink feeding the kernel and a poll-mode consumer: the
/// dry-run roots the dpdmux at its object rule and names every derived cfg value's
/// rule beneath it, the companion `dpdmux-dpmcp` under the kernel's dpmcp, and the
/// `dpdmux-uplink`/`dpdmux-downlink` edges (spec scenario "Dry-run names the provenance
/// per derived value", dpdmux-typestate). `cpus = 1` keeps the dpio draw small.
#[test]
fn dry_run_shared_uplink() {
    let mut inv = inventory();
    inv.cpus = 1;
    let intent = Intent {
        tenants: vec![kernel_tenant(1), poll("vpp")],
        ports: vec![port("p7", 7, 10_000, "kernel")],
        shared_uplinks: vec![SharedUplink {
            name: "up0".into(),
            steered_by: "kernel".into(),
            uplink: "p7".into(),
            consumers: vec!["kernel".into(), "vpp".into()],
            renamed: None,
        }],
        ..Intent::empty()
    };
    let compiled = compile(&intent, &inv).expect("intent must compile");
    let desired = compiled.desired_topology_root(&intent);
    let observed = dpaa2_api::core::model::ObservedTopology {
        dpnis: vec![],
        dpmacs: vec![],
    };
    let plan = reconcile_with(
        &desired,
        &observed,
        ReconcileOptions::default(),
        &std::collections::BTreeSet::new(),
    );
    let dry = render_dry_run(&compiled.plan, &compiled.warnings, &plan);
    for rule in [
        "dpdmux",
        "dpdmux-num-ifs",
        "dpdmux-method",
        "dpdmux-default-if",
        "dpdmux-manip",
        "dpdmux-bridge",
        "dpdmux-custom-key-size",
        "dpdmux-max-dmat-entries",
        "dpdmux-max-mc-groups",
        "dpdmux-uplink",
        "dpdmux-downlink",
        "dpdmux-dpmcp",
    ] {
        assert!(
            dry.contains(&format!("{rule} ")) || dry.contains(&format!("[{rule}]")),
            "dry run names {rule}"
        );
    }
    insta::assert_snapshot!(dry);
}

/// The `dry_run_shared_uplink` intent compiled, beside its planned dpdmux.
fn shared_uplink_plan() -> Compiled {
    let mut inv = inventory();
    inv.cpus = 1;
    let intent = Intent {
        tenants: vec![kernel_tenant(1), poll("vpp")],
        ports: vec![port("p7", 7, 10_000, "kernel")],
        shared_uplinks: vec![SharedUplink {
            name: "up0".into(),
            steered_by: "kernel".into(),
            uplink: "p7".into(),
            consumers: vec!["kernel".into(), "vpp".into()],
            renamed: None,
        }],
        ..Intent::empty()
    };
    compile(&intent, &inv).expect("intent must compile")
}

/// One demux work item over the plan's dpdmux, its class the max over its steps as
/// `plan_demuxes` folds it.
fn demux_work(compiled: &Compiled, verdict: DemuxVerdict) -> DemuxWork<'_> {
    let obj = compiled
        .plan
        .objects
        .iter()
        .find(|o| matches!(o.attributes(), Attributes::Dpdmux { .. }))
        .expect("the plan carries a dpdmux");
    let class = match &verdict {
        DemuxVerdict::Judged {
            plan: MuxPlan::Steps(steps),
            ..
        } => steps.iter().map(MuxStep::class).max().unwrap_or_default(),
        _ => Class::default(),
    };
    DemuxWork {
        obj,
        verdict,
        class,
    }
}

/// An unconverged shared uplink on a fresh board previews the demux pass in order —
/// companion, create, uplink, each downlink — each step with the class ensure executes
/// (spec scenario "Dry-run and ensure agree on the demux story", dpdmux-typestate task 6.2).
/// The steps come from the pure planner, the same authority `plan_demuxes` calls.
#[test]
fn dry_run_shared_uplink_fresh_demux() {
    let compiled = shared_uplink_plan();
    let obj = demux_work(&compiled, DemuxVerdict::Unobservable).obj;
    let Attributes::Dpdmux { cfg } = obj.attributes() else {
        unreachable!("demux_work found a dpdmux")
    };
    let edges = [
        (0, ObjectRef::new(Family::Dpmac, 7)),
        (1, ObjectRef::new(Family::Dpni, 1)),
        (2, ObjectRef::new(Family::Dpni, 2)),
    ];
    let plan = plan_shared_uplink(obj.label(), DprcId::ROOT, cfg, &edges, false, None);
    let work = demux_work(
        &compiled,
        DemuxVerdict::Judged {
            present: None,
            plan,
        },
    );
    insta::assert_snapshot!(render_demuxes(&compiled.plan, &[work]));
}

/// A fresh board previews the shared uplink without erring (bead dpaa2-controlplane-eim): the
/// link pass names the root consumer dpni it creates, and the demux row waits on that consumer.
#[test]
fn dry_run_shared_uplink_fresh_board() {
    let compiled = shared_uplink_plan();
    let mc = FakeBackend::new();
    let links = engine::plan_links(&compiled.plan, &mc).expect("link plan must read");
    let demuxes = engine::plan_demuxes(&compiled.plan, &mc).expect("the preview waits, never errs");
    insta::assert_snapshot!(format!(
        "{}{}",
        render_links(&compiled.plan, &links),
        render_demuxes(&compiled.plan, &demuxes)
    ));
}

/// A converged shared uplink previews no planned action (spec scenario "Dry-run and ensure
/// agree on the demux story", dpdmux-typestate task 6.2).
#[test]
fn dry_run_shared_uplink_converged() {
    let compiled = shared_uplink_plan();
    let work = demux_work(
        &compiled,
        DemuxVerdict::Judged {
            present: Some(ObjectRef::new(Family::Dpdmux, 0)),
            plan: MuxPlan::Steps(vec![]),
        },
    );
    insta::assert_snapshot!(render_demuxes(&compiled.plan, &[work]));
}

/// An immutable drift previews the typed refusal in operator terms (DPDMUX-I4).
#[test]
fn dry_run_shared_uplink_drift_refused() {
    let compiled = shared_uplink_plan();
    let work = demux_work(
        &compiled,
        DemuxVerdict::Judged {
            present: Some(ObjectRef::new(Family::Dpdmux, 0)),
            plan: MuxPlan::Refused(MuxRefusal::Drift(Refusal::ImmutableDrift)),
        },
    );
    insta::assert_snapshot!(render_demuxes(&compiled.plan, &[work]));
}

/// An unobservable demux previews judges-nothing, never an absent demux's create
/// (dpseci-typestate design D9).
#[test]
fn dry_run_shared_uplink_unobservable() {
    let compiled = shared_uplink_plan();
    let work = demux_work(&compiled, DemuxVerdict::Unobservable);
    insta::assert_snapshot!(render_demuxes(&compiled.plan, &[work]));
}

/// The five shared-uplink structural refusals render in operator terms, naming the
/// shared uplink and the offending tenant or port (design D5 (dpdmux-typestate)).
#[test]
fn refusal_shared_uplink_structure() {
    let intent = Intent {
        tenants: vec![kernel_tenant(16), poll("vpp")],
        shared_uplinks: vec![
            SharedUplink {
                name: "up0".into(),
                steered_by: "ghost".into(),
                uplink: "p9".into(),
                consumers: vec!["vpp".into(), "nobody".into(), "vpp".into()],
                renamed: None,
            },
            SharedUplink {
                name: "up1".into(),
                steered_by: "kernel".into(),
                uplink: "p8".into(),
                consumers: vec![],
                renamed: None,
            },
        ],
        ..Intent::empty()
    };
    let refusals = compile(&intent, &inventory()).expect_err("intent must be refused");
    insta::assert_snapshot!(render_refusals(&refusals));
}

/// The feasibility refusal renders in operator terms, never the raw struct the rev-10 step-4
/// run printed (results/V-ROLLBACK-1-rev10/step-4-out.txt).
#[test]
fn the_infeasible_refusal_speaks_operator_terms() {
    let refusals =
        std::collections::BTreeSet::from([dpaa2_api::intent::refuse::Refusal::Infeasible {
            family: Family::Dpbp,
            needed: 4,
            available: 0,
        }]);
    let text = render_refusals(&refusals);
    assert!(
        text.contains("  dpbp: the intent needs 4 object(s), above the ceiling of 0"),
        "{text}"
    );
    assert!(!text.contains('{'), "no raw struct: {text}");
}

/// The shared-uplink tenancy and `num_ifs` envelope refusals render in operator terms:
/// the owners and the remedy, the count and the 16-bit envelope, no process identifiers
/// (design D5 (dpdmux-typestate)).
#[test]
fn refusal_shared_uplink_rules() {
    let mismatch = Intent {
        tenants: vec![kernel_tenant(16), poll("vpp")],
        ports: vec![port("p7", 7, 10_000, "kernel")],
        shared_uplinks: vec![SharedUplink {
            name: "up0".into(),
            steered_by: "vpp".into(),
            uplink: "p7".into(),
            consumers: vec!["kernel".into(), "vpp".into()],
            renamed: None,
        }],
        ..Intent::empty()
    };
    let text = render_refusals(&compile(&mismatch, &inventory()).expect_err("refused"));
    assert!(text.contains(
        "shared uplink 'up0': uplink port 'p7' belongs to 'kernel' but the demux is steered by 'vpp': declare the port under the steering tenant or change the steering owner"
    ), "{text}");

    let mut overflow = mismatch;
    overflow.shared_uplinks[0].steered_by = "kernel".into();
    overflow.shared_uplinks[0].consumers = (0..65_536).map(|i| format!("c{i}").into()).collect();
    let text = render_refusals(&compile(&overflow, &inventory()).expect_err("refused"));
    assert!(
        text.contains(
            "shared uplink 'up0': 65536 consumers exceeds num_ifs (16-bit field, max 65535)"
        ),
        "the envelope line"
    );
}

/// A switched domain whose `mac_table_size` × port count overruns the 16-bit
/// `max_fdb_entries` field: the refusal text states the hardware limit and the
/// operator's own numbers, no process identifiers (dpsw-typestate task 2.1).
#[test]
fn refusal_mac_table_overflow() {
    let intent = Intent {
        tenants: vec![kernel_tenant(16)],
        ports: vec![
            port("lan0", 7, 10_000, "kernel"),
            port("lan1", 9, 10_000, "kernel"),
        ],
        fabrics: vec![Fabric {
            name: "lan".into(),
            switching: Switching::Hardware,
            forwarded_by: "kernel".into(),
            members: vec![Member::Port("lan0".into()), Member::Port("lan1".into())],
            mac_table_size: Some(40_000),
            renamed: None,
        }],
        ..Intent::empty()
    };
    let refusals = compile(&intent, &inventory()).expect_err("intent must be refused");
    insta::assert_snapshot!(render_refusals(&refusals));
}

/// A software-switched fabric declaring `mac_table_size`: the refusal names the
/// field as hardware-switch sizing the software forwarder owns itself
/// (dpsw-typestate task 2.1).
#[test]
fn refusal_mac_table_on_software_fabric() {
    let intent = Intent {
        tenants: vec![kernel_tenant(16)],
        fabrics: vec![Fabric {
            name: "br".into(),
            switching: Switching::Software,
            forwarded_by: "kernel".into(),
            members: vec![],
            mac_table_size: Some(256),
            renamed: None,
        }],
        ..Intent::empty()
    };
    let refusals = compile(&intent, &inventory()).expect_err("intent must be refused");
    insta::assert_snapshot!(render_refusals(&refusals));
}

/// A hardware switched domain with no member interfaces: the refusal states the
/// hardware bound in operator terms — a hardware switch needs at least one member
/// interface, the MC accepting 1 to 65535 (dpsw-typestate task 2.2).
#[test]
fn refusal_empty_fabric() {
    let intent = Intent {
        tenants: vec![kernel_tenant(16)],
        fabrics: vec![Fabric {
            name: "lan".into(),
            switching: Switching::Hardware,
            forwarded_by: "kernel".into(),
            members: vec![],
            mac_table_size: None,
            renamed: None,
        }],
        ..Intent::empty()
    };
    let refusals = compile(&intent, &inventory()).expect_err("intent must be refused");
    insta::assert_snapshot!(render_refusals(&refusals));
}

/// A port anchored on a Reserved dpmac: the compile is refused, and the text names
/// every broken rule with its offending construct (design D5/D10; ADR-0003, restool-baseline).
#[test]
fn refusal_reserved_anchor() {
    let intent = Intent {
        tenants: vec![kernel_tenant(16)],
        ports: vec![port("wan0", 17, 1_000, "kernel")],
        ..Intent::empty()
    };
    let refusals = compile(&intent, &inventory()).expect_err("intent must be refused");
    insta::assert_snapshot!(render_refusals(&refusals));
}

// ---- the pool-drift and admission voices (moved from the engine unit tests, nested-cli task 1.2.1) ----

/// The reserved kernel tenant terminating one 25G port on the reference inventory: the plan
/// carries a real per-family root pool requirement.
fn kernel_plan() -> Compiled {
    let intent = Intent {
        tenants: vec![kernel_tenant(16)],
        ports: vec![port("lan0", 4, 25_000, "kernel")],
        ..Intent::empty()
    };
    compile(&intent, &ref_inventory(16)).expect("kernel intent compiles")
}

/// The kernel steers `up0` over dpmac.7 for itself and the `vpp` poll-mode tenant on the
/// reference inventory, so the demux lives in root.
fn kernel_steered_plan() -> Compiled {
    let vpp = Tenant {
        max_cores: 8,
        ..poll("vpp")
    };
    let intent = Intent {
        tenants: vec![kernel_tenant(16), vpp],
        ports: vec![Port {
            tenant: TenantRef::Kernel,
            mac_mode: MacMode::default(),
            ..port("p7", 7, 10_000, "kernel")
        }],
        shared_uplinks: vec![SharedUplink {
            name: "up0".into(),
            steered_by: "kernel".into(),
            uplink: "p7".into(),
            consumers: vec!["kernel".into(), "vpp".into()],
            renamed: None,
        }],
        ..Intent::empty()
    };
    compile(&intent, &ref_inventory(16)).expect("the shared-uplink intent compiles")
}

/// `n` plugged root objects of `family` wearing `label`, drawn or not.
fn seed_root(mc: FakeBackend, family: Family, n: i64, label: &str, drawn: bool) -> FakeBackend {
    (0..u32::try_from(n).unwrap()).fold(mc, |mc, ordinal| {
        mc.with_pool_object(
            DprcId::ROOT,
            ObservedPoolObject {
                object: ObjectRef::new(family, ordinal),
                label: RawLabel::from(label),
                plugged: true,
                drawn,
            },
        )
    })
}

/// A fresh reference board whose bp row reads `free`.
fn board_with_bp_free(free: i64) -> FakeBackend {
    let mut inventory = ref_inventory(16);
    inventory
        .ceilings
        .insert(Family::Dpbp, Ceiling::Counted(free));
    FakeBackend::new().with_inventory(inventory)
}

/// A root managed surplus renders as reboot-required residue (ADR-0020).
#[test]
fn a_root_managed_surplus_renders_reboot_required() {
    let compiled = kernel_plan();
    let required = derived_requirement(&compiled.plan, &Container::Root, PoolFamily::Dpbp);
    let mc = FakeBackend::new().with_inventory(ref_inventory(16));
    let mc = seed_root(mc, Family::Dpbp, required + 2, "kernel", false);
    let drift = engine::plan_pools(&compiled.plan, &mc).unwrap();
    let text = render_pool_drift(&compiled.plan, &drift);
    assert!(text.contains("reboot-required"), "{text}");
}

/// A drawn root surplus is residue, never a below-draw refusal (ADR-0020 decision 3).
#[test]
fn a_drawn_root_surplus_renders_residue_not_a_refusal() {
    let compiled = kernel_plan();
    let required = derived_requirement(&compiled.plan, &Container::Root, PoolFamily::Dpbp);
    let mc = FakeBackend::new().with_inventory(ref_inventory(16));
    let mc = seed_root(mc, Family::Dpbp, required + 1, "kernel", true);
    let drift = engine::plan_pools(&compiled.plan, &mc).unwrap();
    let text = render_pool_drift(&compiled.plan, &drift);
    assert!(!text.contains("REFUSED"), "{text}");
    assert!(text.contains("reboot-required"), "{text}");
}

/// The read-only pool drift names the pass and the dpio seats.
#[test]
fn the_pool_drift_names_the_pass_and_the_seats() {
    let compiled = kernel_plan();
    let mc = FakeBackend::new().with_inventory(ref_inventory(16));
    let drift = engine::plan_pools(&compiled.plan, &mc).unwrap();
    let text = render_pool_drift(&compiled.plan, &drift);
    assert!(text.contains("root pool convergence"), "{text}");
    assert!(text.contains("dpio seats"), "{text}");
}

/// An over-budget intent's admission refusal names the pool budget.
#[test]
fn an_over_budget_admission_refusal_names_the_pool() {
    let compiled = kernel_plan();
    let mc = FakeBackend::new().with_inventory(ref_inventory(16));
    let (admission, _drift, _switches) = engine::plan_admission(&compiled.plan, &mc).unwrap();
    let refusals = admission
        .verdict
        .expect_err("the over-budget intent is refused");
    let text = render_admission_refusal(&refusals);
    assert!(text.contains("refused: pool"), "{text}");
}

/// A root one dpmcp short renders the demux companion's dpmcp row refused.
#[test]
fn a_pool_tight_root_renders_the_dpmcp_row_refused() {
    let compiled = kernel_steered_plan();
    let mut mc = FakeBackend::new().with_inventory(ref_inventory(16));
    for family in [PoolFamily::Dpmcp, PoolFamily::Dpbp, PoolFamily::Dpcon] {
        let required = derived_requirement(&compiled.plan, &Container::Root, family);
        let n = if family == PoolFamily::Dpmcp {
            required - 1
        } else {
            required
        };
        // The label a root grow stamps: a planned root object of the family, else the kernel.
        let label = compiled
            .plan
            .objects
            .iter()
            .find(|o| o.container() == &Container::Root && o.key().family == family.family())
            .map_or("kernel", |o| o.label().as_str());
        mc = seed_root(mc, family.family(), n, label, true);
    }
    let seats = derived_seats(&compiled.plan, &Container::Root);
    mc = seed_root(mc, Family::Dpio, seats, "kernel", true);
    let (admission, _drift, _switches) = engine::plan_admission(&compiled.plan, &mc).unwrap();
    let text = render_admission(&admission);
    assert!(text.contains("dpmcp draw=1 headroom=0 [refused]"), "{text}");
}

/// An exhausted bp row renders its mc-global row refused with the summed draw.
#[test]
fn an_exhausted_bp_row_renders_the_summed_global_row_refused() {
    let compiled = kernel_steered_plan();
    let mc = board_with_bp_free(1);
    let (admission, _drift, _switches) = engine::plan_admission(&compiled.plan, &mc).unwrap();
    let text = render_admission(&admission);
    assert!(
        text.contains("  mc-global dpbp draw=4 headroom=1 [refused]"),
        "{text}"
    );
}

/// A demux-only bp draw renders its global row refused and no census row.
#[test]
fn a_demux_only_bp_draw_renders_only_its_global_row() {
    let compiled = kernel_steered_plan();
    let mc = board_with_bp_free(0);
    let (admission, _drift, _switches) = engine::plan_admission(&compiled.plan, &mc).unwrap();
    let text = render_admission(&admission);
    assert!(
        text.contains("  mc-global dpbp draw=3 headroom=0 [refused]"),
        "{text}"
    );
    assert!(!text.contains("  dpbp draw="), "{text}");
}
