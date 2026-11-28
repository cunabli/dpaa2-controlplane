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
use dpaa2_api::intent::compiled::Attributes;
use dpaa2_api::intent::refuse::{Compiled, compile};
use dpaa2_api::intent::{
    Crypto, Dataplane, Extra, Fabric, Intent, Isolation, Member, Port, SharedUplink, Switching,
    Tenant, TenantRef, kernel_tenant,
};
use dpaa2_api::plan::Class;
use dpaa2_api::plan::dpdmux::{MuxPlan, MuxRefusal, MuxStep, plan_shared_uplink};
use dpaa2_api::plan::reconcile::{ReconcileOptions, reconcile_with};
use dpaa2_tools::engine::{self, DemuxVerdict, DemuxWork};
use dpaa2_tools::render::{
    render_demuxes, render_dry_run, render_links, render_refusals, render_switches,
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
