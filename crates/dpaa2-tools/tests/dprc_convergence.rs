//! Child-DPRC (consumer container) convergence, prune and population through the engine,
//! driven entirely against the in-memory fake backend (design D2/D10; ADR-0002,
//! restool-baseline; reconciler delta; task 4.2). No board is touched.
//!
//! The acceptance scenario "Consumer declared on an empty board"
//! (`specs/reconciler/spec.md`): a declared consumer converges to exactly its child DPRC
//! — derived options/label/placement, no companion-population steps — and the second run
//! plans zero actions.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;

use dpaa2_api::contract::fake::FakeBackend;
use dpaa2_api::contract::{JournalHandle, McControl, Recording};
use dpaa2_api::core::error::Error;
use dpaa2_api::core::family::Family;
use dpaa2_api::core::model::{DpmacId, DpniId, DprcId, MacMode, ObjectRef, ObservedDpni};
use dpaa2_api::core::types::ConstructName;
use dpaa2_api::families::dprc::{ContainerState, ObservedResident, Options, ResidentKind};
use dpaa2_api::families::pool_lifecycle::{
    ObservedPoolObject, PoolDisposition, RawDriver, RawLabel,
};
use dpaa2_api::intent::compiled::{BindingRegime, Container};
use dpaa2_api::intent::refuse::{Compiled, compile};
use dpaa2_api::intent::{
    Dataplane, Intent, Isolation, KERNEL, Port, Tenant, TenantRef, kernel_tenant,
};
use dpaa2_api::plan::Class;
use dpaa2_api::plan::dprc::{
    Attribution, ContainerVerdict, ObservedContainer, OptionBit, PruneBucket,
};
use dpaa2_api::plan::rollback::{FailurePolicy, RunJournal};
use dpaa2_api::plan::rollback_exec::{FailureDisposition, apply_failure_policy};
use dpaa2_api::testkit::ref_inventory;
use dpaa2_tools::orchestration::passes::{
    self, ContainerOutcome, ConvergeConfig, PoolOutcome, PoolPass, PopulationOutcome, PruneOutcome,
    RootDpniPruneOutcome,
};
use dpaa2_tools::orchestration::run::Run;

/// A single isolated userspace-poll consumer ("router") on one 10G port — the smallest
/// intent that derives exactly one consumer child DPRC.
fn compiled_router() -> Compiled {
    let intent = Intent {
        tenants: vec![Tenant {
            name: "router".into(),
            dataplane: Dataplane::UserspacePoll,
            max_cores: 4,
            isolation: Isolation::Isolated,
            renamed: None,
            priority: None,
        }],
        ports: vec![Port {
            name: "wan0".into(),
            dpmac: DpmacId::new(7),
            rate: 10_000,
            tenant: TenantRef::from_name("router".into()),
            mac: None,
            mac_mode: MacMode::Assert,
            renamed: None,
        }],
        ..Intent::empty()
    };
    compile(&intent, &ref_inventory(16)).expect("router intent must compile")
}

/// The router consumer plus a kernel-terminated root port: the root kernel interface derives
/// root pool companions, so the grow phase dispatches before the child-DPRC create.
fn compiled_router_with_kernel_port() -> Compiled {
    let mut intent = Intent {
        tenants: vec![
            kernel_tenant(16),
            Tenant {
                name: "router".into(),
                dataplane: Dataplane::UserspacePoll,
                max_cores: 4,
                isolation: Isolation::Isolated,
                renamed: None,
                priority: None,
            },
        ],
        ..Intent::empty()
    };
    for (name, dpmac, tenant) in [("wan0", 7, "router"), ("lan0", 9, KERNEL)] {
        intent.ports.push(Port {
            name: name.into(),
            dpmac: DpmacId::new(dpmac),
            rate: 10_000,
            tenant: TenantRef::from_name(tenant.into()),
            mac: None,
            mac_mode: MacMode::Assert,
            renamed: None,
        });
    }
    compile(&intent, &ref_inventory(16)).expect("router-with-kernel intent must compile")
}

fn disruptive_cfg() -> ConvergeConfig {
    ConvergeConfig {
        allow: Class::Disruptive,
        ..ConvergeConfig::default()
    }
}

#[test]
fn consumer_on_empty_board_converges_to_only_the_container_and_reruns_clean() {
    let compiled = compiled_router();
    let backend = FakeBackend::new();

    // Empty board: exactly one consumer, planned to create only its child DPRC — no
    // companion/dpni steps — with the derived mask/label/placement (reconciler delta).
    let planned = passes::plan_containers(&compiled.plan, &backend).unwrap();
    assert_eq!(planned.len(), 1);
    let router = &planned[0];
    assert_eq!(router.container.label.as_str(), "router");
    assert_eq!(router.container.options, Options::DEFAULT);
    assert_eq!(router.container.placement, Container::Root);
    assert_eq!(router.plan.steps.len(), 1, "one create, no companion steps");
    assert_eq!(
        router.verdict,
        ContainerVerdict::Diverged(vec![dpaa2_api::plan::dprc::Divergence::Missing])
    );

    // First run: converges the container.
    assert_eq!(
        passes::converge_containers(
            &compiled.plan,
            &Run::new(&backend, &backend, FakeBackend::DEFAULT_ROOT),
            disruptive_cfg()
        )
        .unwrap(),
        ContainerOutcome::Converged
    );
    let observed = backend.observe_containers().unwrap();
    assert_eq!(observed.len(), 1, "exactly the child DPRC was created");
    let seen = observed.values().next().unwrap();
    assert_eq!(seen.label.as_str(), "router");
    assert_eq!(seen.options, Options::DEFAULT);
    assert_eq!(seen.placement, Container::Root);

    // Second run: zero planned actions, converged verdict, no new container.
    let replan = passes::plan_containers(&compiled.plan, &backend).unwrap();
    assert!(
        replan.iter().all(|c| c.plan.is_converged()),
        "the second run plans zero actions"
    );
    assert_eq!(replan[0].verdict, ContainerVerdict::Converged);
    assert_eq!(
        passes::converge_containers(
            &compiled.plan,
            &Run::new(&backend, &backend, FakeBackend::DEFAULT_ROOT),
            disruptive_cfg()
        )
        .unwrap(),
        ContainerOutcome::Converged
    );
    assert_eq!(
        backend.observe_containers().unwrap().len(),
        1,
        "re-run is idempotent: no second container"
    );
}

#[test]
fn a_refused_create_is_attributed_and_does_not_converge() {
    // A typed MC status refusal (0x6, SPAWN absent) reaches the run's one failure seam as an
    // error naming the discriminated permission gap — never a collapsed denial, never a
    // convergence (design D4; ADR-0003; plan-rollback review M1; bead dpaa2-controlplane-985).
    let compiled = compiled_router();
    let backend = FakeBackend::new().with_dprc_create_refusal(Error::McStatus { status: 0x6 });
    let err = passes::converge_containers(
        &compiled.plan,
        &Run::new(&backend, &backend, FakeBackend::DEFAULT_ROOT),
        disruptive_cfg(),
    )
    .unwrap_err();
    let text = err.to_string();
    assert!(
        text.contains("the child DPRC for `router` was denied")
            && text.contains(
                &Attribution::PermissionGap {
                    bit: OptionBit::Spawn
                }
                .to_string()
            )
            && text.contains("spawn"),
        "the error carries the attributed spawn permission gap: {text}"
    );
    assert!(
        backend.observe_containers().unwrap().is_empty(),
        "a refused create leaves no container"
    );
}

/// The acceptance of bead dpaa2-controlplane-985 (plan-rollback review M1; rollback spec "An
/// overcommit unwinds the executed prefix"): a successful pool grow then a child-DPRC create
/// bouncing `McStatus{0x8}` reaches the run's one failure seam as an error, and the default policy
/// unwinds the journal the grow wrote.
#[test]
fn a_mid_run_container_overcommit_reaches_the_failure_seam_and_rolls_back() {
    let compiled = compiled_router_with_kernel_port();
    let journal: JournalHandle = Rc::new(RefCell::new(RunJournal::new()));
    let mc = Recording::new(
        FakeBackend::new().with_dprc_create_refusal(Error::McStatus { status: 0x8 }),
        Rc::clone(&journal),
    );

    passes::converge_pools(
        &compiled.plan,
        &Run::new(&mc, &mc, FakeBackend::DEFAULT_ROOT),
        disruptive_cfg(),
        PoolPass::Grow,
    )
    .unwrap();
    let grown = journal.borrow().len();
    assert!(grown > 0, "the grow phase journals an executed prefix");

    let text = passes::converge_containers(
        &compiled.plan,
        &Run::new(&mc, &mc, FakeBackend::DEFAULT_ROOT),
        disruptive_cfg(),
    )
    .unwrap_err()
    .to_string();
    assert!(
        text.contains("the child DPRC for `router` was denied") && text.contains("overcommit"),
        "0x8 with allocation allowed reads as overcommit: {text}"
    );

    let recorded = journal.borrow().clone();
    assert_eq!(recorded.len(), grown, "the refused create adds no row");
    let FailureDisposition::RolledBack(report) =
        apply_failure_policy(FailurePolicy::default(), &recorded, &mc, &mc)
    else {
        panic!("the default policy rolls back");
    };
    // Root pool objects are grow-only (ADR-0020): every grown row is typed residue.
    assert!(report.unwound.is_empty(), "no root pool row is reversible");
    assert!(report.unreversed.is_empty(), "no undo verb failed");
    assert_eq!(
        report.residue.len(),
        grown,
        "every journaled row is accounted for"
    );
}

#[test]
fn observe_container_returns_present_and_absent() {
    // The per-candidate seam (dpni-typestate task 4.2): a seeded id reads back Some; an unseeded id is honest absence (None).
    let backend = FakeBackend::new().with_container(
        DprcId::new(5),
        orphan_container("foreign", Options::DEFAULT, Container::Root),
    );
    let seen = backend
        .observe_container(DprcId::new(5))
        .unwrap()
        .expect("seeded container reads back present");
    assert_eq!(seen.label.as_str(), "foreign");
    assert!(backend.observe_container(DprcId::new(9)).unwrap().is_none());
}

#[test]
fn converge_reobserves_the_created_candidate_per_id() {
    // The post-dispatch verdict re-observes the created container by id (dpni-typestate design D5): the fake mints dprc.2, which reads back converged.
    let compiled = compiled_router();
    let backend = FakeBackend::new();
    assert_eq!(
        passes::converge_containers(
            &compiled.plan,
            &Run::new(&backend, &backend, FakeBackend::DEFAULT_ROOT),
            disruptive_cfg()
        )
        .unwrap(),
        ContainerOutcome::Converged
    );
    let seen = backend
        .observe_container(DprcId::new(2))
        .unwrap()
        .expect("the created dprc.2 is re-observable by its id");
    assert_eq!(seen.label.as_str(), "router");
}

// ---- undeclared-consumer prune under the double gate (dprc-encapsulation task 4.3) ----

fn prune_disruptive_cfg() -> ConvergeConfig {
    ConvergeConfig {
        prune: true,
        allow: Class::Disruptive,
        ..ConvergeConfig::default()
    }
}

/// An empty intent: no declared consumer, so every observed child container is undeclared.
fn compiled_empty() -> Compiled {
    compile(&Intent::empty(), &ref_inventory(16)).expect("empty intent must compile")
}

/// An orphan child container seeded with two residents (created + assigned-in) so a
/// teardown predicts a real eviction post-state (ADR-0007 §3).
fn orphan_container(
    label: impl Into<ConstructName>,
    options: Options,
    placement: Container,
) -> ObservedContainer {
    // Keyed by family-qualified ObjectRef: a created dpbp + an assigned-in dpmcp (review M1; PASS3-F14; ADR-0007 §3).
    let mut residents = BTreeMap::new();
    residents.insert(
        ObjectRef::new(Family::Dpbp, 1),
        ObservedResident {
            origin: Some(ResidentKind::CreatedIn),
            plugged: false,
        },
    );
    residents.insert(
        ObjectRef::new(Family::Dpmcp, 2),
        ObservedResident {
            origin: Some(ResidentKind::AssignedIn),
            plugged: false,
        },
    );
    ObservedContainer {
        state: ContainerState::Populated,
        options,
        label: label.into(),
        placement,
        residents,
    }
}

#[test]
fn full_fingerprint_orphan_is_pruned_and_reruns_clean() {
    // Full fingerprint + empty intent + double gate: destroyed, absent on re-observation,
    // and the second pass plans zero and reports Clean (idempotent).
    let compiled = compiled_empty();
    let backend = FakeBackend::new().with_container(
        DprcId::new(5),
        orphan_container("foreign", Options::DEFAULT, Container::Root),
    );
    assert!(matches!(
        passes::prune_containers(
            &compiled.plan,
            &Run::new(&backend, &backend, FakeBackend::DEFAULT_ROOT),
            prune_disruptive_cfg()
        )
        .unwrap(),
        PruneOutcome::Pruned { .. }
    ));
    assert!(
        backend.observe_containers().unwrap().is_empty(),
        "the orphan was torn down"
    );
    assert_eq!(
        passes::prune_containers(
            &compiled.plan,
            &Run::new(&backend, &backend, FakeBackend::DEFAULT_ROOT),
            prune_disruptive_cfg()
        )
        .unwrap(),
        PruneOutcome::Clean
    );
}

#[test]
fn prune_verdict_reobserves_destroyed_id_as_absent() {
    // The prune verdict re-checks each destroyed id via observe_container, expecting None (dpni-typestate design D5); a survivor would be an error.
    let compiled = compiled_empty();
    let backend = FakeBackend::new().with_container(
        DprcId::new(5),
        orphan_container("foreign", Options::DEFAULT, Container::Root),
    );
    assert!(matches!(
        passes::prune_containers(
            &compiled.plan,
            &Run::new(&backend, &backend, FakeBackend::DEFAULT_ROOT),
            prune_disruptive_cfg()
        )
        .unwrap(),
        PruneOutcome::Pruned { .. }
    ));
    assert!(backend.observe_container(DprcId::new(5)).unwrap().is_none());
}

#[test]
fn partial_fingerprint_orphan_is_pruned_under_the_double_gate() {
    // A non-default mask (seeded via with_container, which dprc_create's default cannot
    // produce) is a partial candidate; the double gate still tears it down.
    let compiled = compiled_empty();
    let partial = Options {
        spawn: false,
        ..Options::DEFAULT
    };
    let backend = FakeBackend::new().with_container(
        DprcId::new(5),
        orphan_container("foreign", partial, Container::Root),
    );
    assert!(matches!(
        passes::prune_containers(
            &compiled.plan,
            &Run::new(&backend, &backend, FakeBackend::DEFAULT_ROOT),
            prune_disruptive_cfg()
        )
        .unwrap(),
        PruneOutcome::Pruned { .. }
    ));
    assert!(backend.observe_containers().unwrap().is_empty());
}

#[test]
fn empty_label_container_is_report_only_and_untouched() {
    // The report-only fence (ADR-0001 §4): an unlabeled container is never dispatched,
    // even under --prune --allow disruptive, and survives.
    let compiled = compiled_empty();
    let backend = FakeBackend::new().with_container(
        DprcId::new(5),
        orphan_container("", Options::DEFAULT, Container::Root),
    );
    match passes::prune_containers(
        &compiled.plan,
        &Run::new(&backend, &backend, FakeBackend::DEFAULT_ROOT),
        prune_disruptive_cfg(),
    )
    .unwrap()
    {
        PruneOutcome::ReportOnly { items } => {
            assert_eq!(
                items[&DprcId::new(5)].classification.bucket,
                PruneBucket::ReportOnly
            );
        }
        other => panic!("expected report-only, got {other:?}"),
    }
    assert_eq!(
        backend.observe_containers().unwrap().len(),
        1,
        "the report-only container is never touched"
    );
}

#[test]
fn candidate_without_prune_is_reported_not_dispatched() {
    // First gate withheld: --allow disruptive but no --prune reports the candidate and
    // dispatches nothing.
    let compiled = compiled_empty();
    let backend = FakeBackend::new().with_container(
        DprcId::new(5),
        orphan_container("foreign", Options::DEFAULT, Container::Root),
    );
    let cfg = ConvergeConfig {
        allow: Class::Disruptive,
        ..ConvergeConfig::default()
    };
    assert!(matches!(
        passes::prune_containers(
            &compiled.plan,
            &Run::new(&backend, &backend, FakeBackend::DEFAULT_ROOT),
            cfg
        )
        .unwrap(),
        PruneOutcome::ReportOnly { .. }
    ));
    assert_eq!(backend.observe_containers().unwrap().len(), 1);
}

#[test]
fn candidate_below_disruptive_is_refused_not_dispatched() {
    // Second gate withheld: --prune but --allow below disruptive refuses, changing nothing.
    let compiled = compiled_empty();
    let backend = FakeBackend::new().with_container(
        DprcId::new(5),
        orphan_container("foreign", Options::DEFAULT, Container::Root),
    );
    let cfg = ConvergeConfig {
        prune: true,
        allow: Class::Hitless,
        ..ConvergeConfig::default()
    };
    match passes::prune_containers(
        &compiled.plan,
        &Run::new(&backend, &backend, FakeBackend::DEFAULT_ROOT),
        cfg,
    )
    .unwrap()
    {
        PruneOutcome::DisruptionRefused {
            headline, allowed, ..
        } => {
            assert_eq!(headline, Class::Disruptive);
            assert_eq!(allowed, Class::Hitless);
        }
        other => panic!("expected disruption-refused, got {other:?}"),
    }
    assert_eq!(backend.observe_containers().unwrap().len(), 1);
}

#[test]
fn declared_consumer_is_torn_down_once_intent_empties() {
    // Acceptance: converge a declared consumer (existing flow), then re-run with an empty
    // intent under the double gate — its now-undeclared container is torn down end to end,
    // and a second re-run is Clean.
    let compiled = compiled_router();
    let backend = FakeBackend::new();
    assert_eq!(
        passes::converge_containers(
            &compiled.plan,
            &Run::new(&backend, &backend, FakeBackend::DEFAULT_ROOT),
            disruptive_cfg()
        )
        .unwrap(),
        ContainerOutcome::Converged
    );
    assert_eq!(backend.observe_containers().unwrap().len(), 1);

    let empty = compiled_empty();
    assert!(matches!(
        passes::prune_containers(
            &empty.plan,
            &Run::new(&backend, &backend, FakeBackend::DEFAULT_ROOT),
            prune_disruptive_cfg()
        )
        .unwrap(),
        PruneOutcome::Pruned { .. }
    ));
    assert!(backend.observe_containers().unwrap().is_empty());
    assert_eq!(
        passes::prune_containers(
            &empty.plan,
            &Run::new(&backend, &backend, FakeBackend::DEFAULT_ROOT),
            prune_disruptive_cfg()
        )
        .unwrap(),
        PruneOutcome::Clean
    );
}

#[test]
fn plugged_resident_orphan_prune_is_refused_not_aborted() {
    // Plugged resident → destroy is -EBUSY/MC 0xa (docs/baseline/dprc.md DPRC-I2); sound per-candidate refusal is dprc-hardening task 3.3 / PASS3-F5.
    let compiled = compiled_empty();
    let mut orphan = orphan_container("plugged-orphan", Options::DEFAULT, Container::Root);
    orphan
        .residents
        .get_mut(&ObjectRef::new(Family::Dpbp, 1))
        .expect("seed resident 1")
        .plugged = true;
    let backend = FakeBackend::new().with_container(DprcId::new(5), orphan);

    let outcome = passes::prune_containers(
        &compiled.plan,
        &Run::new(&backend, &backend, FakeBackend::DEFAULT_ROOT),
        prune_disruptive_cfg(),
    )
    .expect("a plugged-resident candidate must be a per-candidate refusal, not an aborting Err");
    assert!(
        !matches!(outcome, PruneOutcome::Clean),
        "a refused candidate is reported, not silently clean"
    );
    assert_eq!(
        backend.observe_containers().unwrap().len(),
        1,
        "a refused teardown leaves the plugged orphan in place (destroy is -EBUSY)"
    );
}

#[test]
fn locked_orphan_prune_is_lock_gated_and_survives() {
    // Locked → destroy is lock-stripped (docs/baseline/dprc.md DPRC-I11); sound lock-gate is dprc-hardening task 3.3.
    let compiled = compiled_empty();
    let mut orphan = orphan_container("locked-orphan", Options::DEFAULT, Container::Root);
    orphan.state = ContainerState::Locked;
    let backend = FakeBackend::new().with_container(DprcId::new(5), orphan);

    let outcome = passes::prune_containers(
        &compiled.plan,
        &Run::new(&backend, &backend, FakeBackend::DEFAULT_ROOT),
        prune_disruptive_cfg(),
    )
    .unwrap();
    assert!(
        !matches!(outcome, PruneOutcome::Pruned { .. }),
        "a locked candidate is lock-gated, not torn down"
    );
    assert_eq!(
        backend.observe_containers().unwrap().len(),
        1,
        "a Locked orphan survives the prune: destroy is lock-stripped (dprc.md DPRC-I11)"
    );
}

// ---- child population after container convergence (pool-objects design D11) ----

/// The reference router (two 10G ports, T = 5): its child derives TWO dpnis plus its
/// poll-mode companions, the arity the population reads from the plan (never a constant).
fn compiled_reference() -> Compiled {
    let port = |name: &str, dpmac: u32| Port {
        name: name.into(),
        dpmac: DpmacId::new(dpmac),
        rate: 10_000,
        tenant: TenantRef::from_name("router".into()),
        mac: None,
        mac_mode: MacMode::Assert,
        renamed: None,
    };
    let intent = Intent {
        tenants: vec![Tenant {
            name: "router".into(),
            dataplane: Dataplane::UserspacePoll,
            max_cores: 16,
            isolation: Isolation::Isolated,
            renamed: None,
            priority: None,
        }],
        ports: vec![port("wan0", 7), port("wan1", 9)],
        ..Intent::empty()
    };
    compile(&intent, &ref_inventory(16)).expect("reference intent must compile")
}

/// A single isolated kernel-netlink tenant ("edge") terminating one 10G port: its dpni lands in
/// the edge tenant's own child dprc, which the control plane binds to `fsl_mc_dprc` explicitly — never
/// VFIO (ADR-0013 §283-293; bead dpaa2-controlplane-dbf.19 / V-DPSW-5 rev 2).
fn compiled_kernel_edge() -> Compiled {
    let intent = Intent {
        tenants: vec![Tenant {
            name: "edge".into(),
            dataplane: Dataplane::KernelNetlink,
            max_cores: 16,
            isolation: Isolation::Isolated,
            renamed: None,
            priority: None,
        }],
        ports: vec![Port {
            name: "lan0".into(),
            dpmac: DpmacId::new(7),
            rate: 10_000,
            tenant: TenantRef::from_name("edge".into()),
            mac: None,
            mac_mode: MacMode::Assert,
            renamed: None,
        }],
        ..Intent::empty()
    };
    compile(&intent, &ref_inventory(16)).expect("kernel-edge intent must compile")
}

#[test]
fn population_kernel_child_is_not_vfio_handed_and_judges_by_readback() {
    // bead dpaa2-controlplane-dbf.19 / ADR-0013 §283-293: the engine never VFIO-grabs a kernel
    // tenant's child; seeded bound to the kernel driver (the explicit bind), the pass reads converged.
    let compiled = compiled_kernel_edge();
    let backend =
        FakeBackend::new().with_bound_dprc(DprcId::new(2), RawDriver::from("fsl_mc_dprc"));
    assert_eq!(
        passes::converge_containers(
            &compiled.plan,
            &Run::new(&backend, &backend, FakeBackend::DEFAULT_ROOT),
            disruptive_cfg()
        )
        .unwrap(),
        ContainerOutcome::Converged
    );
    assert_eq!(
        passes::converge_population(
            &compiled.plan,
            &Run::new(&backend, &backend, FakeBackend::DEFAULT_ROOT),
            disruptive_cfg()
        )
        .unwrap(),
        PopulationOutcome::Converged
    );
    let audit = backend.audit();
    assert!(
        !audit
            .iter()
            .any(|a| a == "vfio_set_override:dprc.2" || a == "vfio_bind:dprc.2"),
        "a kernel-driven child is never VFIO-grabbed: {audit:?}"
    );
    assert!(
        !audit.iter().any(|a| a == "dprc_kernel_bind:dprc.2"),
        "an already kernel-bound child gets no bind kick (bead dpaa2-controlplane-dbf.19): {audit:?}"
    );
    let plans = passes::plan_population(&compiled.plan, &backend, &backend).unwrap();
    assert_eq!(plans.len(), 1);
    assert_eq!(plans[0].regime, BindingRegime::KernelDriven);
    assert!(plans[0].kernel_bound(), "reads back bound to fsl_mc_dprc");
    assert!(!plans[0].vfio_bound(), "never bound to vfio-fsl-mc");
}

#[test]
fn population_unbound_kernel_child_is_converging_not_an_error() {
    // bead dpaa2-controlplane-dbf.19 / ADR-0013 §283-293: a kernel child the kernel has not yet
    // auto-bound is converging on the next pass, not an error — residents created, nothing VFIO-handed.
    let compiled = compiled_kernel_edge();
    let backend = FakeBackend::new();
    assert_eq!(
        passes::converge_containers(
            &compiled.plan,
            &Run::new(&backend, &backend, FakeBackend::DEFAULT_ROOT),
            disruptive_cfg()
        )
        .unwrap(),
        ContainerOutcome::Converged
    );
    assert_eq!(
        passes::converge_population(
            &compiled.plan,
            &Run::new(&backend, &backend, FakeBackend::DEFAULT_ROOT),
            disruptive_cfg()
        )
        .unwrap(),
        PopulationOutcome::Converged,
        "an unbound kernel child converges this pass (its bind kick probes async)"
    );
    let audit = backend.audit();
    assert!(
        !audit
            .iter()
            .any(|a| a == "vfio_set_override:dprc.2" || a == "vfio_bind:dprc.2"),
        "no VFIO handoff for a kernel-driven child: {audit:?}"
    );
    assert!(
        audit.iter().any(|a| a == "dprc_kernel_bind:dprc.2"),
        "an unbound kernel child is bound to fsl_mc_dprc explicitly (bead dpaa2-controlplane-dbf.19): {audit:?}"
    );
    assert_eq!(
        backend
            .observe_pool(Some(DprcId::new(2)), Family::Dpni)
            .unwrap()
            .len(),
        1,
        "the kernel tenant's dpni is created for the explicit bind to expose"
    );
}

#[test]
fn population_converges_the_child_then_reruns_clean() {
    // pool-objects design D11 / system-integration req 1: converge the container, then populate
    // it — two dpnis (plan arity), connected to their dpmac peers, plus the derived companions
    // and dpio seats. A second population pass creates and binds nothing (idempotent; the
    // vfio_handoff no-op on re-run rides the whole pass being empty).
    let compiled = compiled_reference();
    let backend = FakeBackend::new();

    assert_eq!(
        passes::converge_containers(
            &compiled.plan,
            &Run::new(&backend, &backend, FakeBackend::DEFAULT_ROOT),
            disruptive_cfg()
        )
        .unwrap(),
        ContainerOutcome::Converged
    );
    assert_eq!(
        passes::converge_population(
            &compiled.plan,
            &Run::new(&backend, &backend, FakeBackend::DEFAULT_ROOT),
            disruptive_cfg()
        )
        .unwrap(),
        PopulationOutcome::Converged
    );

    let child = DprcId::new(2);
    let count = |f: Family| backend.observe_pool(Some(child), f).unwrap().len();
    assert_eq!(
        count(Family::Dpni),
        2,
        "arity from the plan, not a constant"
    );
    assert_eq!(count(Family::Dpbp), 2);
    assert_eq!(count(Family::Dpmcp), 1);
    assert_eq!(count(Family::Dpcon), 10);
    assert_eq!(count(Family::Dpio), 10);

    // The plan re-reads converged and a second pass leaves the census untouched.
    let plans = passes::plan_population(&compiled.plan, &backend, &backend).unwrap();
    assert_eq!(plans.len(), 1);
    assert!(plans[0].is_converged(), "the re-plan is converged");
    assert_eq!(
        passes::converge_population(
            &compiled.plan,
            &Run::new(&backend, &backend, FakeBackend::DEFAULT_ROOT),
            disruptive_cfg()
        )
        .unwrap(),
        PopulationOutcome::Converged
    );
    assert_eq!(count(Family::Dpni), 2, "re-run creates no third dpni");
    assert_eq!(count(Family::Dpio), 10, "re-run creates no extra seats");
}

#[test]
fn population_refuses_bound_child_drift_without_consent() {
    // ADR-0017 decision 3: a child bound to vfio-fsl-mc whose plan still needs residents, under a
    // sub-Disruptive allow (consent declined), is a typed drift refusal carrying the standing
    // residue — nothing is populated or healed.
    let compiled = compiled_reference();
    // dprc_create mints dprc.2; seed it bound before it is created so the empty child reads bound.
    let backend =
        FakeBackend::new().with_bound_dprc(DprcId::new(2), RawDriver::from("vfio-fsl-mc"));
    assert_eq!(
        passes::converge_containers(
            &compiled.plan,
            &Run::new(&backend, &backend, FakeBackend::DEFAULT_ROOT),
            disruptive_cfg()
        )
        .unwrap(),
        ContainerOutcome::Converged
    );

    // The default allow is Hitless — below the Disruptive rebind consent.
    match passes::converge_population(
        &compiled.plan,
        &Run::new(&backend, &backend, FakeBackend::DEFAULT_ROOT),
        ConvergeConfig::default(),
    )
    .unwrap()
    {
        PopulationOutcome::DriftRefused {
            label,
            cause,
            residue,
        } => {
            assert_eq!(label.as_str(), "router");
            assert_eq!(cause, passes::DriftCause::RebindDeclined);
            assert!(residue.to_string().contains("router"));
        }
        other => panic!("expected a declined-consent drift refusal, got {other:?}"),
    }
    assert!(
        backend
            .observe_pool(Some(DprcId::new(2)), Family::Dpni)
            .unwrap()
            .is_empty(),
        "a declined-consent drift refusal actuates nothing"
    );
}

/// A root topology dpni fixture (pool-objects design D10/D11 root-dpni prune): id, an optional
/// managed label, and an optional dpmac connection. An empty (`None`) label is the DPL/foreign
/// sentinel the one-label law exempts.
fn root_dpni(id: u32, label: Option<ConstructName>, connected: Option<u32>) -> ObservedDpni {
    ObservedDpni {
        id: DpniId::new(id),
        label,
        connected_to: connected.map(DpmacId::new),
        mac: None,
        netdev: None,
        attributes: BTreeMap::new(),
        cfg_observation: None,
    }
}

/// A root pool row wearing the kernel interface's construct label (pool-objects design D10): a
/// plugged, census-free row a consumer holds via the hidden in-use set.
fn kern_row(family: Family, ord: u32) -> ObservedPoolObject {
    ObservedPoolObject {
        object: ObjectRef::new(family, ord),
        label: RawLabel::from("kern0"),
        plugged: true,
        drawn: false,
    }
}

#[test]
fn undeclared_managed_labelled_root_dpni_prunes_under_the_double_gate() {
    // pool-objects design D10/D11: compiled_router declares "wan0"; the board carries three root
    // dpnis — the declared "wan0" (kept), an undeclared managed-labelled "kern0" (the target),
    // and an empty-label DPL-born one (exempt by the one-label law).
    let compiled = compiled_router();
    let backend = FakeBackend::new()
        .with_dpni(root_dpni(1, Some(ConstructName::from("wan0")), Some(7)))
        .with_dpni(root_dpni(2, Some(ConstructName::from("kern0")), Some(4)))
        .with_dpni(root_dpni(3, None, Some(17)));

    // First gate: `--prune` withheld ⇒ report-only, nothing torn down.
    match passes::prune_root_dpnis(
        &compiled.plan,
        &Run::new(&backend, &backend, FakeBackend::DEFAULT_ROOT),
        disruptive_cfg(),
    )
    .unwrap()
    {
        RootDpniPruneOutcome::ReportOnly { candidates } => {
            assert_eq!(
                candidates,
                vec![DpniId::new(2)],
                "only the undeclared managed-labelled dpni"
            );
        }
        other => panic!("expected report-only, got {other:?}"),
    }
    assert_eq!(
        backend.observe().unwrap().dpnis.len(),
        3,
        "report-only actuates nothing"
    );
    assert!(
        !backend.audit().iter().any(|a| a.starts_with("unbind:")),
        "report-only never touches the kernel seam: {:?}",
        backend.audit()
    );

    // Both gates held ⇒ kern0 is torn down in ADR-0008 §8 order (disconnect, unbind, destroy); the declared "wan0" and the empty-label DPL dpni survive.
    match passes::prune_root_dpnis(
        &compiled.plan,
        &Run::new(&backend, &backend, FakeBackend::DEFAULT_ROOT),
        prune_disruptive_cfg(),
    )
    .unwrap()
    {
        RootDpniPruneOutcome::Pruned { pruned } => assert_eq!(pruned, vec![DpniId::new(2)]),
        other => panic!("expected pruned, got {other:?}"),
    }
    let surviving: Vec<u32> = backend
        .observe()
        .unwrap()
        .dpnis
        .iter()
        .map(|d| d.id.into_inner())
        .collect();
    assert_eq!(
        surviving,
        vec![1, 3],
        "declared and DPL-born dpnis are untouched"
    );
    let audit = backend.audit();
    let pos = |needle: &str| {
        audit
            .iter()
            .position(|a| a == needle)
            .unwrap_or_else(|| panic!("{needle} not audited in {audit:?}"))
    };
    assert!(
        pos("disconnect:dpni.2") < pos("unbind:dpni.2")
            && pos("unbind:dpni.2") < pos("destroy:dpni.2"),
        "kern0 is disconnected, then unbound, then destroyed: {audit:?}"
    );
}

#[test]
fn unconnected_candidate_still_unbinds_and_destroys() {
    // ADR-0008 §8: a candidate with no peer skips the disconnect but is still unbound before the
    // destroy — restool refuses a destroy of a driver-bound dpni client-side.
    let compiled = compiled_empty();
    let backend =
        FakeBackend::new().with_dpni(root_dpni(2, Some(ConstructName::from("kern0")), None));

    match passes::prune_root_dpnis(
        &compiled.plan,
        &Run::new(&backend, &backend, FakeBackend::DEFAULT_ROOT),
        prune_disruptive_cfg(),
    )
    .unwrap()
    {
        RootDpniPruneOutcome::Pruned { pruned } => assert_eq!(pruned, vec![DpniId::new(2)]),
        other => panic!("expected pruned, got {other:?}"),
    }
    let audit = backend.audit();
    assert!(
        !audit.iter().any(|a| a == "disconnect:dpni.2"),
        "an unconnected candidate emits no disconnect: {audit:?}"
    );
    assert!(
        audit.iter().position(|a| a == "unbind:dpni.2")
            < audit.iter().position(|a| a == "destroy:dpni.2"),
        "unbind still precedes destroy: {audit:?}"
    );
}

#[test]
fn root_dpni_prune_gates_never_touch_the_kernel_seam() {
    // pool-objects design D10/D11: `--prune` withheld ⇒ ReportOnly; a below-disruptive allow ⇒
    // DisruptionRefused. Neither dispatches, so the kernel unbind seam stays untouched.
    let compiled = compiled_empty();
    let backend =
        FakeBackend::new().with_dpni(root_dpni(2, Some(ConstructName::from("kern0")), Some(4)));

    assert!(matches!(
        passes::prune_root_dpnis(
            &compiled.plan,
            &Run::new(&backend, &backend, FakeBackend::DEFAULT_ROOT),
            disruptive_cfg()
        )
        .unwrap(),
        RootDpniPruneOutcome::ReportOnly { .. }
    ));
    let refuse_cfg = ConvergeConfig {
        prune: true,
        allow: Class::Hitless,
        ..ConvergeConfig::default()
    };
    match passes::prune_root_dpnis(
        &compiled.plan,
        &Run::new(&backend, &backend, FakeBackend::DEFAULT_ROOT),
        refuse_cfg,
    )
    .unwrap()
    {
        RootDpniPruneOutcome::DisruptionRefused {
            headline, allowed, ..
        } => {
            assert_eq!(headline, Class::Disruptive);
            assert_eq!(allowed, Class::Hitless);
        }
        other => panic!("expected disruption-refused, got {other:?}"),
    }
    assert!(
        !backend.audit().iter().any(|a| a.starts_with("unbind:")),
        "neither gate touches the kernel seam: {:?}",
        backend.audit()
    );
}

/// ADR-0020 decisions 1/4: PLUGGED root pool capacity is grow-only residue — the shrink pass reclaims it neither before nor after the consumer teardown; only the consumer dpni is pruned.
#[test]
fn root_pool_plugged_capacity_is_grow_only_residue_after_teardown() {
    let compiled = compiled_empty();
    let backend = FakeBackend::new()
        .with_dpni(root_dpni(1, Some(ConstructName::from("kern0")), Some(4)))
        .with_in_use_pool_object(FakeBackend::DEFAULT_ROOT, kern_row(Family::Dpbp, 1))
        .with_in_use_pool_object(FakeBackend::DEFAULT_ROOT, kern_row(Family::Dpmcp, 2));

    assert_eq!(
        passes::converge_pools(
            &compiled.plan,
            &Run::new(&backend, &backend, FakeBackend::DEFAULT_ROOT),
            prune_disruptive_cfg(),
            PoolPass::Shrink
        )
        .unwrap(),
        PoolOutcome::Converged,
        "root plugged capacity is residue, never a runtime reclaim"
    );

    assert_eq!(
        passes::converge_pools(
            &compiled.plan,
            &Run::new(&backend, &backend, FakeBackend::DEFAULT_ROOT),
            prune_disruptive_cfg(),
            PoolPass::Grow
        )
        .unwrap(),
        PoolOutcome::Converged
    );
    assert!(matches!(
        passes::prune_root_dpnis(
            &compiled.plan,
            &Run::new(&backend, &backend, FakeBackend::DEFAULT_ROOT),
            prune_disruptive_cfg()
        )
        .unwrap(),
        RootDpniPruneOutcome::Pruned { .. }
    ));
    assert_eq!(
        passes::converge_pools(
            &compiled.plan,
            &Run::new(&backend, &backend, FakeBackend::DEFAULT_ROOT),
            prune_disruptive_cfg(),
            PoolPass::Shrink
        )
        .unwrap(),
        PoolOutcome::Converged
    );
    assert_eq!(
        backend.observe_pool(None, Family::Dpbp).unwrap().len(),
        1,
        "root plugged capacity is grow-only residue, retained after teardown (ADR-0020)"
    );
    assert_eq!(backend.observe_pool(None, Family::Dpmcp).unwrap().len(), 1);
    assert!(
        backend.observe().unwrap().dpnis.is_empty(),
        "the kernel dpni was pruned"
    );

    // The residue is reported, never silent: the grown, still-labelled root capacity renders on
    // the dry-run surface even at the empty intent, where `managed` reads zero (ADR-0020 decision 2).
    let drift = passes::plan_pools(&compiled.plan, &backend).unwrap();
    let residue_families: Vec<Family> = drift
        .families
        .iter()
        .filter(|f| f.residue() != PoolDisposition::Converged)
        .map(|f| f.family.family())
        .collect();
    assert_eq!(
        residue_families,
        vec![Family::Dpmcp, Family::Dpbp],
        "both grown root families report reboot-required residue"
    );
}

#[test]
fn container_prune_unbinds_and_disconnects_before_destroy() {
    // pool-objects design D11 teardown walk: a VFIO-bound child with a connected child dpni is
    // unbound and its dpni disconnected BEFORE its residents are destroyed.
    let compiled = compiled_empty();
    let backend = FakeBackend::new()
        .with_container(
            DprcId::new(5),
            orphan_container("foreign", Options::DEFAULT, Container::Root),
        )
        .with_bound_dprc(DprcId::new(5), RawDriver::from("vfio-fsl-mc"))
        .with_pool_object(
            DprcId::new(5),
            ObservedPoolObject {
                object: ObjectRef::new(Family::Dpni, 10),
                label: RawLabel::from("foreign"),
                plugged: true,
                drawn: false,
            },
        );
    // The child dpni is connected to a root dpmac from the common ancestor (DPNI-I9 form).
    backend
        .dprc_connect(
            FakeBackend::DEFAULT_ROOT,
            DpniId::new(10),
            ObjectRef::new(Family::Dpmac, 4),
        )
        .unwrap();

    assert!(matches!(
        passes::prune_containers(
            &compiled.plan,
            &Run::new(&backend, &backend, FakeBackend::DEFAULT_ROOT),
            prune_disruptive_cfg()
        )
        .unwrap(),
        PruneOutcome::Pruned { .. }
    ));
    let audit = backend.audit();
    let pos = |needle: &str| {
        audit
            .iter()
            .position(|a| a.contains(needle))
            .unwrap_or_else(|| panic!("{needle} not audited in {audit:?}"))
    };
    assert!(
        pos("unbind_current") < pos("disconnect"),
        "unbind before disconnect: {audit:?}"
    );
    assert!(
        pos("disconnect") < pos("dprc_destroy"),
        "disconnect before destroy: {audit:?}"
    );
}

#[test]
fn container_prune_unbind_is_driver_agnostic_and_level_triggered() {
    // bead dbf.19 / V-DPSW-5 rev 1 7.2 pre-check: the teardown unbind now goes read-first through
    // the driver-agnostic unbind_current — a kernel-dprc-bound container unbinds through the same
    // seam, an unbound one records nothing (the old unconditional vfio_unbind errored ENODEV).
    let compiled = compiled_empty();

    let kernel_bound = FakeBackend::new()
        .with_container(
            DprcId::new(5),
            orphan_container("foreign", Options::DEFAULT, Container::Root),
        )
        .with_bound_dprc(DprcId::new(5), RawDriver::from("fsl_mc_dprc"));
    assert!(matches!(
        passes::prune_containers(
            &compiled.plan,
            &Run::new(&kernel_bound, &kernel_bound, FakeBackend::DEFAULT_ROOT),
            prune_disruptive_cfg()
        )
        .unwrap(),
        PruneOutcome::Pruned { .. }
    ));
    let audit = kernel_bound.audit();
    assert!(
        audit.iter().any(|a| a == "unbind_current:dprc.5"),
        "a kernel-bound container is unbound through the driver-agnostic seam: {audit:?}"
    );

    // Unbound candidate: bound_driver reads None, so the unbind is skipped (level-triggered).
    let unbound = FakeBackend::new().with_container(
        DprcId::new(6),
        orphan_container("foreign", Options::DEFAULT, Container::Root),
    );
    assert!(matches!(
        passes::prune_containers(
            &compiled.plan,
            &Run::new(&unbound, &unbound, FakeBackend::DEFAULT_ROOT),
            prune_disruptive_cfg()
        )
        .unwrap(),
        PruneOutcome::Pruned { .. }
    ));
    assert!(
        !unbound
            .audit()
            .iter()
            .any(|a| a.starts_with("unbind_current:")),
        "an unbound container records no unbind: {:?}",
        unbound.audit()
    );
}

#[test]
fn container_prune_skips_disconnect_for_an_unconnected_child_dpni() {
    // bead dbf.19 / board sitting V-DPSW-5 rev 1: a candidate child holds two dpnis — one still
    // connected to a root peer, one left UNCONNECTED by the interposition sever. An unconditional
    // DPRC_DISCONNECT on the unconnected one is NO_RESOURCE (0x8) on the board and aborts the run;
    // reading dprc_get_connection first means exactly the standing edge is severed.
    let compiled = compiled_empty();
    let child = DprcId::new(5);
    let backend = FakeBackend::new()
        .with_container(
            child,
            orphan_container("foreign", Options::DEFAULT, Container::Root),
        )
        .with_bound_dprc(child, RawDriver::from("vfio-fsl-mc"))
        .with_pool_object(
            child,
            ObservedPoolObject {
                object: ObjectRef::new(Family::Dpni, 10),
                label: RawLabel::from("foreign"),
                plugged: true,
                drawn: false,
            },
        )
        .with_pool_object(
            child,
            ObservedPoolObject {
                object: ObjectRef::new(Family::Dpni, 11),
                label: RawLabel::from("foreign"),
                plugged: true,
                drawn: false,
            },
        );
    // Only dpni.10 stands connected; dpni.11 is left unconnected (its edge already severed).
    backend
        .dprc_connect(
            FakeBackend::DEFAULT_ROOT,
            DpniId::new(10),
            ObjectRef::new(Family::Dpmac, 4),
        )
        .unwrap();

    assert!(matches!(
        passes::prune_containers(
            &compiled.plan,
            &Run::new(&backend, &backend, FakeBackend::DEFAULT_ROOT),
            prune_disruptive_cfg()
        )
        .unwrap(),
        PruneOutcome::Pruned { .. }
    ));
    let disconnects: Vec<String> = backend
        .audit()
        .into_iter()
        .filter(|a| a.starts_with("disconnect:"))
        .collect();
    assert_eq!(
        disconnects,
        vec!["disconnect:dpni.10"],
        "exactly the connected dpni is disconnected; the unconnected one is skipped: {:?}",
        backend.audit()
    );
}

#[test]
fn dpio_seat_residue_reads_observed_above_required() {
    // pool-objects design D4/D10: an observed dpio seat count above the required is typed
    // reboot-required residue (observed vs required, ADR-0003 §7) — never a live destroy.
    let compiled = compiled_empty(); // derived dpio requirement 0
    let backend = FakeBackend::new()
        .with_pool_object(
            FakeBackend::DEFAULT_ROOT,
            ObservedPoolObject {
                object: ObjectRef::new(Family::Dpio, 0),
                label: RawLabel::from("kern0"),
                plugged: true,
                drawn: false,
            },
        )
        .with_pool_object(
            FakeBackend::DEFAULT_ROOT,
            ObservedPoolObject {
                object: ObjectRef::new(Family::Dpio, 1),
                label: RawLabel::from("kern0"),
                plugged: true,
                drawn: false,
            },
        );
    let drift = passes::plan_pools(&compiled.plan, &backend).unwrap();
    assert_eq!(drift.dpio_observed, 2);
    assert_eq!(drift.dpio_required, 0);
}
