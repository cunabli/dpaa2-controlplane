//! The passes of the reconciler: each observes one concern, plans the difference to the intent
//! and asks the run for the verbs that close it; the pipeline runs them in order (change
//! typed-orchestration, design D5).
//!
//! The passes are generic over the [`McControl`](dpaa2_api::contract::McControl) and
//! [`KernelControl`](dpaa2_api::contract::KernelControl) contract, so the whole
//! convergence loop runs against the in-memory fake with no board
//! (restool-baseline design D10). A pass does not gain the mutation's reads or checks: it
//! sends a verb's acts and reads its census again on the next pass.

mod admission;
mod containers;
mod demuxes;
mod links;
mod pools;
mod population;
mod ports;
mod prune;
mod switches;

pub use admission::*;
pub use containers::*;
pub use demuxes::*;
pub use links::*;
pub use pools::*;
pub use population::*;
pub use ports::*;
pub use prune::*;
pub use switches::*;

use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use dpaa2_api::core::error::Error;
use dpaa2_api::core::family::Family;
use dpaa2_api::core::model::DprcId;
use dpaa2_api::core::types::ConstructName;
use dpaa2_api::intent::KERNEL;
use dpaa2_api::intent::compiled::{CompiledPlan, Container};
use dpaa2_api::plan::Class;
use dpaa2_api::plan::dprc::ObservedContainer;
use dpaa2_api::plan::matcher::{DuplicateRows, pair_tenant_containers};

/// Policy for a convergence run.
#[derive(Clone, Copy, Debug)]
pub struct ConvergeConfig {
    /// Overall wall-clock budget before giving up.
    pub deadline: Duration,
    /// Delay between re-observation passes (accounts for async netdev appearance).
    pub poll_interval: Duration,
    /// Whether to tear down declared-absent ports and undeclared containers.
    /// dprc-hardening design D8 widened the intent-layer prune (D7) to
    /// containers behind `--allow disruptive` (PASS4-F5).
    pub prune: bool,
    /// The maximum disruption class the run may actuate (ADR-0015 decision 12). A
    /// plan whose headline exceeds this is refused, not applied — the default allows
    /// [`Class::Hitless`] only, and [`Class::Disruptive`] is never implied.
    pub allow: Class,
}

impl Default for ConvergeConfig {
    fn default() -> Self {
        Self {
            deadline: Duration::from_secs(30),
            poll_interval: Duration::from_millis(250),
            prune: false,
            allow: Class::Hitless,
        }
    }
}

/// A planner row that cannot be judged yet: it waits on a construct an earlier pass creates
/// (bead dpaa2-controlplane-eim). A plan renders it; a converge pass turns it into
/// [`Pending::interlock`], since creation precedes these passes within one run (bead
/// dpaa2-controlplane-6pd), so a pending row there is a creator bug, never a wait.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pending {
    /// The awaited construct's family: [`Family::Dprc`] for an unobserved container,
    /// [`Family::Dpni`] for an uncreated peer.
    pub family: Family,
    /// The awaited construct: a container's tenant label or a peer's construct name.
    pub waits_on: ConstructName,
    interlock: String,
}

impl Pending {
    /// The loud pass-ordering error a converge pass raises for this row.
    #[must_use]
    pub fn interlock(self) -> Error {
        Error::Backend(self.interlock)
    }
}

/// The [`Pending`] verdict for a row whose container is not observed yet, waiting on the
/// container's tenant (root, always observed, names the kernel).
fn container_pending(container: &Container, interlock: String) -> Pending {
    let waits_on = match container {
        Container::Root => ConstructName::from(KERNEL),
        Container::Child(tenant) => ConstructName::from(tenant),
    };
    Pending {
        family: Family::Dprc,
        waits_on,
        interlock,
    }
}

/// The refusal for a dprc, dpsw, or dpdmux label the board carries on two or more rows
/// (design D4; matcher-unification): the match names the rows and the pass acts on none of
/// them, so the operator resolves what the board cannot disambiguate.
fn ambiguity_refusal(refusals: DuplicateRows) -> Error {
    let named: Vec<String> = refusals
        .into_iter()
        .map(|(a, rows)| {
            let container = match &a.container {
                Container::Root => KERNEL.to_owned(),
                Container::Child(tenant) => tenant.to_string(),
            };
            let label = a.label.as_ref().map_or("", ConstructName::as_str);
            let rows: Vec<String> = rows.iter().map(ToString::to_string).collect();
            format!(
                "{} `{label}` in `{container}` is carried by rows {}",
                a.family,
                rows.join(", ")
            )
        })
        .collect();
    Error::Config(format!(
        "ambiguous board rows, resolve the duplicate: {}",
        named.join("; ")
    ))
}

/// The declared-name recognition set the root census and dispatch judge custody against —
/// every planned object's label (companions wear their consumer's name, ADR-0015). The same
/// label-fingerprint declaredness the inventory and the `plan::dprc` prune use (ADR-0010 §4
/// refined by ADR-0015), so a reconciler-grown companion reads back managed.
fn root_declared(plan: &CompiledPlan) -> BTreeSet<ConstructName> {
    plan.objects.iter().map(|o| o.label().clone()).collect()
}

/// Each planned tenant's observed container id, the one verdict every pass resolves a
/// tenant through (design D5; matcher-unification; row 14); a duplicate label refuses.
fn children_of(
    plan: &CompiledPlan,
    observed: &BTreeMap<DprcId, ObservedContainer>,
) -> Result<BTreeMap<ConstructName, DprcId>, Error> {
    pair_tenant_containers(plan, observed).map_err(ambiguity_refusal)
}

/// The MC container id a planned [`Container`] resolves to, or `None` when a child container is
/// not yet observed (cross-dprc-links design D2): the root is `root`, the run's root; a child is
/// read from the observed label→id map `plan_population` also builds.
fn link_container_id(
    root: DprcId,
    container: &Container,
    children: &BTreeMap<ConstructName, DprcId>,
) -> Option<DprcId> {
    match container {
        Container::Root => Some(root),
        Container::Child(tenant) => children.get(&ConstructName::from(tenant)).copied(),
    }
}

/// The `observe_pool` scope for a container id — `None` for `root`, the run's root (the
/// sentinel), `Some(id)` for a child, matching the child-population resolution
/// (pool-objects design D11).
fn link_observe_scope(root: DprcId, id: DprcId) -> Option<DprcId> {
    (id != root).then_some(id)
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, BTreeSet};
    use std::time::Duration;

    use crate::orchestration::run::Run;
    use dpaa2_api::contract::{ActError, McControl};
    use dpaa2_api::core::error::Error;
    use dpaa2_api::core::family::Family;
    use dpaa2_api::core::inventory::Ceiling;
    use dpaa2_api::core::model::{DpmacId, DpniId, DprcId};
    use dpaa2_api::core::types::{ConstructName, TenantName};
    use dpaa2_api::families::dpdmux::DpdmuxCfg;
    use dpaa2_api::families::dpio::derived_seats;
    use dpaa2_api::families::dprc::Options;
    use dpaa2_api::families::pool_lifecycle::{
        ObservedPoolObject, PoolFamily, RawLabel, derived_requirement,
    };
    use dpaa2_api::intent::KERNEL;
    use dpaa2_api::intent::compiled::{
        AttachPoint, Attributes, Container, ObjectKey, PlannedObject, ProvenanceKey,
    };
    use dpaa2_api::plan::Class;
    use dpaa2_api::plan::admission::AdmissionRefusal;
    use dpaa2_api::plan::connect::{LinkDryRunAction, LinkEdgePlan, LinkSlot};
    use dpaa2_api::plan::dpdmux::{MuxPlan, MuxRefusal, MuxStep};
    use dpaa2_api::plan::dprc::{
        ConsumerContainer, ConsumerConvergence, ContainerPlan, ContainerVerdict,
    };
    use dpaa2_api::plan::dpsw::cfg_from_attributes;

    use super::*;

    /// A declared container with no matching convergence (count drift) is a loud
    /// `Error::Backend`, not a silent zip truncation (synthesis row 9).
    #[test]
    fn pair_containers_rejects_mismatched_lengths() {
        let convergence = ConsumerConvergence {
            container: ConsumerContainer {
                tenant: "router".into(),
                label: "router".into(),
                options: Options::DEFAULT,
                placement: Container::Root,
                provenance: ProvenanceKey::new("router", "dprc", ""),
            },
            plan: ContainerPlan::new(),
            verdict: ContainerVerdict::Converged,
        };
        // One declared convergence, zero paired objects: the undispatched-container drift.
        let err = pair_containers(&[], std::slice::from_ref(&convergence))
            .expect_err("mismatched lengths must be a loud error");
        assert!(matches!(err, Error::Backend(_)));
    }

    /// The root-reconcile link pass at the engine seam, driven through the in-memory fake
    /// (cross-dprc-links task 5.2): dpni↔dpni links wire in every container arrangement —
    /// root↔root (create + connect + plug + idempotent re-run), root↔child, and child↔child — the
    /// disruption gate refuses below `Disruptive`, and a held end is a typed rewire refusal.
    mod links {
        use dpaa2_api::contract::fake::FakeBackend;
        use dpaa2_api::core::model::ObjectRef;
        use dpaa2_api::families::dpni::DpniCfg;
        use dpaa2_api::families::dprc::Options;
        use dpaa2_api::intent::refuse::{Compiled, compile};
        use dpaa2_api::intent::{
            Dataplane, Intent, Isolation, Link, Tenant, TenantRef, kernel_tenant,
        };
        use dpaa2_api::testkit::ref_inventory;

        use super::*;

        const LINK: &str = "l0";

        fn link_cfg(allow: Class) -> ConvergeConfig {
            ConvergeConfig {
                deadline: Duration::from_secs(5),
                poll_interval: Duration::ZERO,
                prune: false,
                allow,
            }
        }

        fn isolated(name: TenantName) -> Tenant {
            Tenant {
                name,
                dataplane: Dataplane::UserspacePoll,
                max_cores: 16,
                isolation: Isolation::Isolated,
                renamed: None,
                priority: None,
            }
        }

        fn link(a: TenantRef, b: TenantRef) -> Link {
            Link {
                name: LINK.into(),
                interface_a: a,
                interface_b: b,
                renamed: None,
            }
        }

        fn compiled(tenants: Vec<Tenant>, l: Link) -> Compiled {
            let intent = Intent {
                tenants,
                links: vec![l],
                ..Intent::empty()
            };
            compile(&intent, &ref_inventory(16)).expect("the link intent compiles")
        }

        // root↔child: the kernel end in dprc.1 and an isolated tenant's end in its own child (two
        // tenants sharing one container refuse at compile; design D4; matcher-unification).
        fn compiled_root_child() -> Compiled {
            compiled(
                vec![kernel_tenant(16), isolated("neta".into())],
                link(TenantRef::Kernel, TenantRef::from_name("neta".into())),
            )
        }

        fn link_label() -> ConstructName {
            ConstructName::from(LINK)
        }

        fn link_rows(mc: &FakeBackend, scope: Option<DprcId>) -> Vec<ObjectRef> {
            mc.observe_pool(scope, Family::Dpni)
                .unwrap()
                .into_iter()
                .filter(|r| r.label.as_str() == LINK)
                .map(|r| r.object)
                .collect()
        }

        fn plugged_ref(mc: &FakeBackend, object: ObjectRef) -> bool {
            mc.observe_pool(None, Family::Dpni)
                .unwrap()
                .iter()
                .any(|r| r.object == object && r.plugged)
        }

        fn connection(mc: &FakeBackend, object: ObjectRef) -> Option<ObjectRef> {
            mc.dprc_get_connection(DpniId::new(object.ordinal()))
                .unwrap()
        }

        // Registers an observed child container and seeds one link-end dpni in it, as the child
        // population would have (Half A), returning the seeded dpni's ref.
        fn seed_child_end(mc: &FakeBackend, tenant: &str) -> (DprcId, ObjectRef) {
            let label = ConstructName::from(tenant);
            let child = mc
                .dprc_create(FakeBackend::DEFAULT_ROOT, Options::DEFAULT, &label)
                .expect("child container");
            let id = mc
                .create_dpni_in(child, &DpniCfg::defaults(), &link_label())
                .expect("seed child link dpni");
            (child, ObjectRef::new(Family::Dpni, id.into_inner()))
        }

        /// D5 row 14 (design D4; matcher-unification): two child containers labelled `neta`
        /// make the container pass and the passes keyed on the children map refuse with one
        /// named refusal, and nothing is dispatched.
        #[test]
        fn duplicate_label_container_refuses_identically_at_every_site() {
            let compiled = compiled_root_child();
            let mc = FakeBackend::new();
            let label = ConstructName::from("neta");
            let a = mc
                .dprc_create(FakeBackend::DEFAULT_ROOT, Options::DEFAULT, &label)
                .unwrap();
            let b = mc
                .dprc_create(FakeBackend::DEFAULT_ROOT, Options::DEFAULT, &label)
                .unwrap();
            let before = mc.audit().len();

            let text = |r: Result<(), Error>| match r {
                Err(Error::Config(text)) => text,
                other => panic!("a duplicate refuses at match: {other:?}"),
            };
            let containers = text(plan_containers(&compiled.plan, &mc).map(drop));
            assert!(
                containers.contains("dprc `neta`")
                    && containers.contains(&format!(
                        "dprc.{}, dprc.{}",
                        a.into_inner(),
                        b.into_inner()
                    )),
                "the refusal names both rows: {containers}"
            );
            assert_eq!(
                text(plan_population(&compiled.plan, &mc, &mc).map(drop)),
                containers
            );
            assert_eq!(
                text(
                    plan_links(
                        &compiled.plan,
                        &Run::new(&mc, &mc, FakeBackend::DEFAULT_ROOT)
                    )
                    .map(drop)
                ),
                containers
            );
            assert_eq!(
                text(
                    converge_containers(
                        &compiled.plan,
                        &Run::new(&mc, &mc, FakeBackend::DEFAULT_ROOT),
                        link_cfg(Class::Disruptive)
                    )
                    .map(drop)
                    .map_err(|e| e.cause)
                ),
                containers
            );
            assert_eq!(
                text(
                    converge_links(
                        &compiled.plan,
                        &Run::new(&mc, &mc, FakeBackend::DEFAULT_ROOT),
                        link_cfg(Class::Disruptive)
                    )
                    .map(drop)
                    .map_err(|e| e.cause)
                ),
                containers
            );
            assert_eq!(
                mc.audit().len(),
                before,
                "nothing dispatched: {:?}",
                mc.audit()
            );
        }

        #[test]
        fn root_end_creates_connects_plugs_and_is_idempotent() {
            // The headline: a root↔child link with its child end resident — the root dpni created,
            // connected at the ancestor, plugged — and a second pass actuates nothing.
            let compiled = compiled_root_child();
            let mc = FakeBackend::new();
            let (_child, child_end) = seed_child_end(&mc, "neta");

            assert_eq!(
                converge_links(
                    &compiled.plan,
                    &Run::new(&mc, &mc, FakeBackend::DEFAULT_ROOT),
                    link_cfg(Class::Disruptive)
                )
                .unwrap(),
                LinkOutcome::Converged
            );
            let ends = link_rows(&mc, None);
            assert_eq!(ends.len(), 1, "the root link dpni created");
            assert_eq!(
                connection(&mc, ends[0]),
                Some(child_end),
                "wired to each other"
            );
            assert_eq!(
                connection(&mc, child_end),
                Some(ends[0]),
                "symmetric endpoint"
            );
            assert!(
                plugged_ref(&mc, ends[0]),
                "the root end plugged after the connect"
            );

            // Idempotent re-run: no second root dpni, no re-connect.
            let audit = mc.audit().len();
            assert_eq!(
                converge_links(
                    &compiled.plan,
                    &Run::new(&mc, &mc, FakeBackend::DEFAULT_ROOT),
                    link_cfg(Class::Disruptive)
                )
                .unwrap(),
                LinkOutcome::Converged
            );
            assert_eq!(link_rows(&mc, None).len(), 1, "no second root dpni");
            assert_eq!(mc.audit().len(), audit, "the re-run actuates nothing");
        }

        #[test]
        fn root_to_child_connects_at_the_ancestor() {
            // A root↔child link: the child end is already resident (population's), the root end is
            // created here and the two connect at the ancestor.
            let compiled = compiled(
                vec![kernel_tenant(16), isolated("neta".into())],
                link(TenantRef::Kernel, TenantRef::from_name("neta".into())),
            );
            let mc = FakeBackend::new();
            let (_child, child_end) = seed_child_end(&mc, "neta");

            assert_eq!(
                converge_links(
                    &compiled.plan,
                    &Run::new(&mc, &mc, FakeBackend::DEFAULT_ROOT),
                    link_cfg(Class::Disruptive)
                )
                .unwrap(),
                LinkOutcome::Converged
            );
            let root_ends = link_rows(&mc, None);
            assert_eq!(root_ends.len(), 1, "the root end is created");
            assert_eq!(
                connection(&mc, root_ends[0]),
                Some(child_end),
                "root end wired to the child end at the ancestor"
            );
            assert!(plugged_ref(&mc, root_ends[0]), "the root end is plugged");
        }

        #[test]
        fn child_to_child_connects_both_resident_ends() {
            // A child↔child link: both ends are already resident, so nothing is created — the pass
            // connects the two child dpnis at the ancestor.
            let compiled = compiled(
                vec![isolated("neta".into()), isolated("netb".into())],
                link(
                    TenantRef::from_name("neta".into()),
                    TenantRef::from_name("netb".into()),
                ),
            );
            let mc = FakeBackend::new();
            let (_a, a_end) = seed_child_end(&mc, "neta");
            let (_b, b_end) = seed_child_end(&mc, "netb");

            assert_eq!(
                converge_links(
                    &compiled.plan,
                    &Run::new(&mc, &mc, FakeBackend::DEFAULT_ROOT),
                    link_cfg(Class::Disruptive)
                )
                .unwrap(),
                LinkOutcome::Converged
            );
            assert!(link_rows(&mc, None).is_empty(), "no root dpni created");
            assert_eq!(
                connection(&mc, a_end),
                Some(b_end),
                "the two child ends wired"
            );
            assert_eq!(connection(&mc, b_end), Some(a_end), "symmetric endpoint");
        }

        #[test]
        fn below_disruptive_is_refused_and_changes_nothing() {
            // A root↔child link needs its root end created, so the headline is Disruptive; a
            // Hitless allow refuses and nothing is created.
            let compiled = compiled_root_child();
            let mc = FakeBackend::new();
            seed_child_end(&mc, "neta");
            assert_eq!(
                converge_links(
                    &compiled.plan,
                    &Run::new(&mc, &mc, FakeBackend::DEFAULT_ROOT),
                    link_cfg(Class::Hitless)
                )
                .unwrap(),
                LinkOutcome::DisruptionRefused {
                    headline: Class::Disruptive,
                    allowed: Class::Hitless,
                }
            );
            assert!(
                link_rows(&mc, None).is_empty(),
                "nothing created under refusal"
            );
        }

        #[test]
        fn an_end_held_by_another_peer_is_a_rewire_refusal() {
            // DPRC-I5: a root end already wired to a foreign peer is a typed rewire refusal, and the
            // pass changes nothing — no silent reconnect.
            let compiled = compiled_root_child();
            let mc = FakeBackend::new();
            let a = mc.create_dpni(&link_label(), &DpniCfg::defaults()).unwrap();
            seed_child_end(&mc, "neta");
            let foreign = mc
                .create_dpni(&ConstructName::from("foreign"), &DpniCfg::defaults())
                .unwrap();
            let foreign_ref = ObjectRef::new(Family::Dpni, foreign.into_inner());
            mc.dprc_connect(FakeBackend::DEFAULT_ROOT, a, foreign_ref)
                .unwrap();

            let outcome = converge_links(
                &compiled.plan,
                &Run::new(&mc, &mc, FakeBackend::DEFAULT_ROOT),
                link_cfg(Class::Disruptive),
            )
            .unwrap();
            match outcome {
                LinkOutcome::RewireRefused { refusals } => {
                    assert_eq!(refusals.len(), 1);
                    assert_eq!(refusals[0].observed_peer, foreign_ref);
                }
                other => panic!("expected a rewire refusal, got {other:?}"),
            }
            assert_eq!(
                connection(&mc, ObjectRef::new(Family::Dpni, a.into_inner())),
                Some(foreign_ref),
                "the held end is not silently rewired"
            );
        }

        #[test]
        fn a_mixed_edge_foreign_held_end_refuses_before_any_create() {
            // PASS2-F1: the child end exists under the link label wired to a foreign peer, its root
            // peer not yet created — the mixed edge refuses before the missing dpni is minted (DPRC-I5).
            let compiled = compiled_root_child();
            let mc = FakeBackend::new();
            let (_child, a) = seed_child_end(&mc, "neta");
            let a = DpniId::new(a.ordinal());
            let foreign = mc
                .create_dpni(&ConstructName::from("foreign"), &DpniCfg::defaults())
                .unwrap();
            let foreign_ref = ObjectRef::new(Family::Dpni, foreign.into_inner());
            mc.dprc_connect(FakeBackend::DEFAULT_ROOT, a, foreign_ref)
                .unwrap();
            let before = mc.observe_pool(None, Family::Dpni).unwrap().len();

            let outcome = converge_links(
                &compiled.plan,
                &Run::new(&mc, &mc, FakeBackend::DEFAULT_ROOT),
                link_cfg(Class::Disruptive),
            )
            .unwrap();
            match outcome {
                LinkOutcome::RewireRefused { refusals } => {
                    assert_eq!(refusals.len(), 1);
                    assert_eq!(refusals[0].observed_peer, foreign_ref);
                    assert_eq!(
                        refusals[0].planned_peer, None,
                        "the planned peer is to-create"
                    );
                }
                other => panic!("expected a rewire refusal, got {other:?}"),
            }
            assert_eq!(
                mc.observe_pool(None, Family::Dpni).unwrap().len(),
                before,
                "no dpni is created under the refusal"
            );
        }
    }

    /// The bound-child post-bind healing at the engine seam (cross-dprc-links task 5.3): a child
    /// bound to vfio-fsl-mc whose plan still needs residents is healed under a Disruptive consent —
    /// its pending creates dispatched, ONE rebind cycle, the post-rebind re-observation the sole
    /// verdict (ADR-0017 decision 2/3) — and is a typed drift refusal under a lesser allow.
    mod healing {
        use dpaa2_api::contract::fake::FakeBackend;
        use dpaa2_api::contract::{ActObject, ActVerb};
        use dpaa2_api::core::model::{DpmacId, MacMode};
        use dpaa2_api::families::pool_lifecycle::RawDriver;
        use dpaa2_api::intent::refuse::{Compiled, compile};
        use dpaa2_api::intent::{Dataplane, Intent, Isolation, Port, Tenant, TenantRef};
        use dpaa2_api::testkit::ref_inventory;

        use super::*;

        fn compiled_router() -> Compiled {
            let router = Tenant {
                name: "router".into(),
                dataplane: Dataplane::UserspacePoll,
                max_cores: 16,
                isolation: Isolation::Isolated,
                renamed: None,
                priority: None,
            };
            let port = |name: ConstructName, dpmac: u32| Port {
                name,
                dpmac: DpmacId::new(dpmac),
                rate: 10_000,
                tenant: TenantRef::from_name("router".into()),
                mac: None,
                mac_mode: MacMode::Assert,
                renamed: None,
            };
            let intent = Intent {
                tenants: vec![router],
                ports: vec![port("wan0".into(), 7), port("wan1".into(), 9)],
                ..Intent::empty()
            };
            compile(&intent, &ref_inventory(16)).expect("the router intent compiles")
        }

        fn disruptive() -> ConvergeConfig {
            ConvergeConfig {
                allow: Class::Disruptive,
                ..ConvergeConfig::default()
            }
        }

        fn count(mc: &FakeBackend, family: Family) -> usize {
            mc.observe_pool(Some(DprcId::new(2)), family).unwrap().len()
        }

        #[test]
        fn a_refused_container_create_names_the_create() {
            let compiled = compiled_router();
            let mc = FakeBackend::new()
                .with_dprc_create_refusal(Error::Backend("no container for you".to_owned()));
            let error = converge_containers(
                &compiled.plan,
                &Run::new(&mc, &mc, FakeBackend::DEFAULT_ROOT),
                disruptive(),
            )
            .unwrap_err();
            let act = error.act.expect("the refused create names its act");
            assert_eq!(act.verb, ActVerb::Create);
            assert!(matches!(
                act.object,
                ActObject::New {
                    family: Family::Dprc,
                    ..
                }
            ));
            assert_eq!(act.container, Some(FakeBackend::DEFAULT_ROOT));
            assert!(
                matches!(&error.cause, Error::Backend(detail) if detail == "no container for you")
            );
        }

        fn vfio_unbinds(mc: &FakeBackend) -> usize {
            mc.audit()
                .iter()
                .filter(|e| e.starts_with("vfio_unbind:"))
                .count()
        }

        // A reference router whose child container is created and already bound to vfio-fsl-mc, so
        // its empty plan reads bound-and-unconverged (the ADR-0017 post-bind drift the heal targets).
        fn bound_empty_child() -> (Compiled, FakeBackend) {
            let compiled = compiled_router();
            let mc =
                FakeBackend::new().with_bound_dprc(DprcId::new(2), RawDriver::from("vfio-fsl-mc"));
            converge_containers(
                &compiled.plan,
                &Run::new(&mc, &mc, FakeBackend::DEFAULT_ROOT),
                disruptive(),
            )
            .expect("container");
            (compiled, mc)
        }

        #[test]
        fn consent_heals_a_bound_child_in_one_rebind_cycle() {
            let (compiled, mc) = bound_empty_child();
            assert_eq!(
                converge_population(
                    &compiled.plan,
                    &Run::new(&mc, &mc, FakeBackend::DEFAULT_ROOT),
                    disruptive()
                )
                .unwrap(),
                PopulationOutcome::Converged
            );
            assert_eq!(
                count(&mc, Family::Dpbp),
                2,
                "the trio resident is healed (ADR board case)"
            );
            assert_eq!(
                count(&mc, Family::Dpni),
                2,
                "the dpni rides the same child-keyed path"
            );
            assert_eq!(count(&mc, Family::Dpcon), 10);
            assert_eq!(vfio_unbinds(&mc), 1, "exactly one rebind cycle");
        }

        #[test]
        fn a_lesser_allow_refuses_with_the_typed_child_residue() {
            let (compiled, mc) = bound_empty_child();
            match converge_population(
                &compiled.plan,
                &Run::new(&mc, &mc, FakeBackend::DEFAULT_ROOT),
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
                    assert_eq!(cause, DriftCause::RebindDeclined);
                    assert!(residue.to_string().contains("hidden from the kernel"));
                }
                other => panic!("expected a declined-consent drift refusal, got {other:?}"),
            }
            assert_eq!(
                count(&mc, Family::Dpni),
                0,
                "nothing created under a declined consent"
            );
            assert_eq!(count(&mc, Family::Dpbp), 0);
            assert_eq!(
                vfio_unbinds(&mc),
                0,
                "no rebind cycle under a declined consent"
            );
        }

        #[test]
        fn a_healed_child_re_run_issues_nothing() {
            let (compiled, mc) = bound_empty_child();
            converge_population(
                &compiled.plan,
                &Run::new(&mc, &mc, FakeBackend::DEFAULT_ROOT),
                disruptive(),
            )
            .unwrap();
            assert_eq!(
                converge_population(
                    &compiled.plan,
                    &Run::new(&mc, &mc, FakeBackend::DEFAULT_ROOT),
                    disruptive()
                )
                .unwrap(),
                PopulationOutcome::Converged
            );
            assert_eq!(count(&mc, Family::Dpni), 2, "no resident re-created");
            assert_eq!(count(&mc, Family::Dpbp), 2);
            assert_eq!(
                vfio_unbinds(&mc),
                1,
                "no second rebind cycle on the idempotent re-run"
            );
        }
    }

    /// Root-scope pool convergence at the engine seam, driven through the in-memory fake
    /// (pool-objects task 3.4): the phase-1 laws — grow, free-only shrink, prune,
    /// shrink-below-draw refusal, the disruption gate, and idempotence — exercised offline.
    mod pool {
        use dpaa2_api::contract::fake::FakeBackend;
        use dpaa2_api::contract::{ActObject, ActVerb};
        use dpaa2_api::core::model::{MacMode, ObjectRef};
        use dpaa2_api::families::pool_lifecycle::{ObservedPoolObject, PoolDisposition, RawLabel};
        use dpaa2_api::intent::refuse::{Compiled, compile};
        use dpaa2_api::intent::{Intent, Port, TenantRef, kernel_tenant};
        use dpaa2_api::testkit::ref_inventory;

        use super::*;

        // The reserved kernel tenant terminating one 25G port: its dpni and pool companions
        // compile into the root container (Tenant::container ⇒ Root), so the plan carries a
        // real per-family root requirement to converge.
        fn compiled_kernel() -> Compiled {
            let intent = Intent {
                tenants: vec![kernel_tenant(16)],
                ports: vec![Port {
                    name: "lan0".into(),
                    dpmac: DpmacId::new(4),
                    rate: 25_000,
                    tenant: TenantRef::from_name("kernel".into()),
                    mac: None,
                    mac_mode: MacMode::Assert,
                    renamed: None,
                }],
                ..Intent::empty()
            };
            compile(&intent, &ref_inventory(16)).expect("kernel intent compiles")
        }

        fn pool_cfg() -> ConvergeConfig {
            ConvergeConfig {
                deadline: Duration::from_secs(5),
                poll_interval: Duration::ZERO,
                prune: false,
                // Pool creates/destroys are disruptive; the convergence tests allow it.
                allow: Class::Disruptive,
            }
        }

        fn count(mc: &FakeBackend, family: Family) -> i64 {
            i64::try_from(mc.observe_pool(None, family).unwrap().len()).unwrap()
        }

        // Seeds a plugged root dpbp; `drawn` sets the orthogonal draw facet a kernel-face would observe (pool-objects design D10).
        fn seeded(ord: u32, label: RawLabel, drawn: bool) -> ObservedPoolObject {
            ObservedPoolObject {
                object: ObjectRef::new(Family::Dpbp, ord),
                label,
                plugged: true,
                drawn,
            }
        }

        #[test]
        fn a_refused_root_pool_create_names_the_create() {
            let compiled = compiled_kernel();
            let mc = FakeBackend::new()
                .with_inventory(ref_inventory(16))
                .with_global_pool(Family::Dpbp, 0);
            let error = converge_pools(
                &compiled.plan,
                &Run::new(&mc, &mc, FakeBackend::DEFAULT_ROOT),
                pool_cfg(),
                PoolPass::Grow,
            )
            .unwrap_err();
            let act = error.act.expect("the refused pool create names its act");
            assert_eq!(act.verb, ActVerb::Create);
            assert!(matches!(
                act.object,
                ActObject::New {
                    family: Family::Dpbp,
                    ..
                }
            ));
            assert_eq!(act.container, None);
            assert!(matches!(error.cause, Error::McStatus { status: 0x8 }));
        }

        #[test]
        fn converge_pools_grows_root_to_the_derived_counts_and_is_idempotent() {
            let compiled = compiled_kernel();
            let mc = FakeBackend::new().with_inventory(ref_inventory(16));

            assert_eq!(
                converge_pools(
                    &compiled.plan,
                    &Run::new(&mc, &mc, FakeBackend::DEFAULT_ROOT),
                    pool_cfg(),
                    PoolPass::Grow
                )
                .unwrap(),
                PoolOutcome::Converged
            );
            // Each trio family reads back its derived count; dpio reads back its seat count.
            for family in POOL_TRIO {
                let req = derived_requirement(&compiled.plan, &Container::Root, family);
                assert_eq!(count(&mc, family.family()), req, "{}", family.name());
            }
            assert_eq!(
                count(&mc, Family::Dpio),
                derived_seats(&compiled.plan, &Container::Root)
            );

            // A second pass over the converged root creates nothing (idempotent).
            let before: Vec<i64> = [Family::Dpmcp, Family::Dpbp, Family::Dpcon, Family::Dpio]
                .map(|f| count(&mc, f))
                .to_vec();
            assert_eq!(
                converge_pools(
                    &compiled.plan,
                    &Run::new(&mc, &mc, FakeBackend::DEFAULT_ROOT),
                    pool_cfg(),
                    PoolPass::Grow
                )
                .unwrap(),
                PoolOutcome::Converged
            );
            let after: Vec<i64> = [Family::Dpmcp, Family::Dpbp, Family::Dpcon, Family::Dpio]
                .map(|f| count(&mc, f))
                .to_vec();
            assert_eq!(before, after, "a converged root is not grown a second time");
        }

        #[test]
        fn converge_pools_prunes_a_foreign_free_root_object() {
            let compiled = compiled_kernel();
            // Never-plugged ⇒ the root prune target (ADR-0020 decision 4).
            let foreign = ObservedPoolObject {
                object: ObjectRef::new(Family::Dpbp, 99),
                label: RawLabel::from("vendor"),
                plugged: false,
                drawn: false,
            };
            let mc = FakeBackend::new()
                .with_inventory(ref_inventory(16))
                .with_pool_object(FakeBackend::DEFAULT_ROOT, foreign.clone());

            // Grow-first tops up the deficit; shrink-last reclaims the foreign object (pool-objects design D10).
            assert_eq!(
                converge_pools(
                    &compiled.plan,
                    &Run::new(&mc, &mc, FakeBackend::DEFAULT_ROOT),
                    pool_cfg(),
                    PoolPass::Grow
                )
                .unwrap(),
                PoolOutcome::Converged
            );
            assert_eq!(
                converge_pools(
                    &compiled.plan,
                    &Run::new(&mc, &mc, FakeBackend::DEFAULT_ROOT),
                    pool_cfg(),
                    PoolPass::Shrink
                )
                .unwrap(),
                PoolOutcome::Converged
            );
            let dpbps = mc.observe_pool(None, Family::Dpbp).unwrap();
            assert!(
                !dpbps.iter().any(|o| o.object == foreign.object),
                "the foreign-free dpbp is reclaimed"
            );
            assert_eq!(
                count(&mc, Family::Dpbp),
                derived_requirement(&compiled.plan, &Container::Root, PoolFamily::Dpbp)
            );
        }

        /// Root grow-only: a managed surplus is never reclaimed; it renders as reboot-required residue (ADR-0020; rootSurplusResidueTest).
        #[test]
        fn converge_pools_reports_a_root_managed_surplus_as_residue() {
            let compiled = compiled_kernel();
            let req = derived_requirement(&compiled.plan, &Container::Root, PoolFamily::Dpbp);
            let mut mc = FakeBackend::new().with_inventory(ref_inventory(16));
            for ord in 0..u32::try_from(req + 2).unwrap() {
                mc = mc.with_pool_object(
                    FakeBackend::DEFAULT_ROOT,
                    seeded(ord, RawLabel::from(KERNEL), false),
                );
            }

            assert_eq!(
                converge_pools(
                    &compiled.plan,
                    &Run::new(&mc, &mc, FakeBackend::DEFAULT_ROOT),
                    pool_cfg(),
                    PoolPass::Shrink
                )
                .unwrap(),
                PoolOutcome::Converged
            );
            assert_eq!(
                count(&mc, Family::Dpbp),
                req + 2,
                "root surplus is never reclaimed at runtime"
            );

            let drift = plan_pools(&compiled.plan, &mc).unwrap();
            let dpbp = drift
                .families
                .iter()
                .find(|f| f.family == PoolFamily::Dpbp)
                .expect("dpbp drift");
            assert_eq!(
                dpbp.residue(),
                PoolDisposition::RebootRequired(dpaa2_api::families::pool_lifecycle::PoolResidue {
                    family: PoolFamily::Dpbp,
                    observed: req + 2,
                    required: req,
                })
            );
        }

        /// Root drawn-ness is unobservable, so a requirement below draw NEVER refuses at root — the below-draw refusal is child-scoped (ADR-0020 decision 3).
        #[test]
        fn converge_pools_never_refuses_below_draw_at_root() {
            let compiled = compiled_kernel();
            let req = derived_requirement(&compiled.plan, &Container::Root, PoolFamily::Dpbp);
            let mut mc = FakeBackend::new().with_inventory(ref_inventory(16));
            for ord in 0..u32::try_from(req + 1).unwrap() {
                mc = mc.with_pool_object(
                    FakeBackend::DEFAULT_ROOT,
                    seeded(ord, RawLabel::from(KERNEL), true),
                );
            }

            match converge_pools(
                &compiled.plan,
                &Run::new(&mc, &mc, FakeBackend::DEFAULT_ROOT),
                pool_cfg(),
                PoolPass::Shrink,
            )
            .unwrap()
            {
                PoolOutcome::Converged => {}
                other => panic!("root never refuses below draw, got {other:?}"),
            }
            assert_eq!(count(&mc, Family::Dpbp), req + 1);

            let drift = plan_pools(&compiled.plan, &mc).unwrap();
            assert!(drift.shrink_refusal().is_none(), "root raises no refusal");
            let dpbp = drift
                .families
                .iter()
                .find(|f| f.family == PoolFamily::Dpbp)
                .expect("dpbp drift");
            assert_eq!(
                dpbp.residue(),
                PoolDisposition::RebootRequired(dpaa2_api::families::pool_lifecycle::PoolResidue {
                    family: PoolFamily::Dpbp,
                    observed: req + 1,
                    required: req,
                })
            );
        }

        #[test]
        fn converge_pools_refuses_a_disruptive_pass_on_a_hitless_run() {
            let compiled = compiled_kernel();
            let mc = FakeBackend::new().with_inventory(ref_inventory(16));
            let cfg = ConvergeConfig {
                allow: Class::Hitless,
                ..pool_cfg()
            };
            assert_eq!(
                converge_pools(
                    &compiled.plan,
                    &Run::new(&mc, &mc, FakeBackend::DEFAULT_ROOT),
                    cfg,
                    PoolPass::Grow
                )
                .unwrap(),
                PoolOutcome::DisruptionRefused {
                    headline: Class::Disruptive,
                    allowed: Class::Hitless,
                }
            );
            assert!(
                mc.observe_pool(None, Family::Dpbp).unwrap().is_empty(),
                "a refused run actuates nothing"
            );
        }

        #[test]
        fn plan_pools_reports_drift_read_only() {
            let compiled = compiled_kernel();
            let mc = FakeBackend::new().with_inventory(ref_inventory(16));
            let drift = plan_pools(&compiled.plan, &mc).unwrap();

            assert_eq!(drift.families.len(), POOL_TRIO.len());
            // A fresh board needs grows, so the headline is disruptive.
            assert_eq!(drift.headline(), Class::Disruptive);
            assert!(drift.shrink_refusal().is_none());
            // Read-only: the census dispatched nothing.
            assert_eq!(
                mc.observe_pool(None, Family::Dpbp).unwrap(),
                [] as [dpaa2_api::families::pool_lifecycle::ObservedPoolObject; 0]
            );
            // The drift covers the trio families and the dpio seats.
            assert_eq!(
                drift.families.iter().map(|f| f.family).collect::<Vec<_>>(),
                POOL_TRIO
            );
            assert_eq!(drift.dpio_observed, 0);
            assert_eq!(
                drift.dpio_required,
                derived_seats(&compiled.plan, &Container::Root)
            );
        }

        #[test]
        fn admission_refuses_an_over_budget_intent_before_any_verb() {
            // Every companion is pending, so the draw exceeds zero headroom and admission refuses
            // (resource-aware-orchestration task 5.1). Reads only: nothing is dispatched (ADR-0023 design D7/D8).
            let compiled = compiled_kernel();
            let mc = FakeBackend::new().with_inventory(ref_inventory(16));

            let (admission, _drift, _switches) = plan_admission(
                &compiled.plan,
                &Run::new(&mc, &mc, FakeBackend::DEFAULT_ROOT),
            )
            .unwrap();
            let refusals = admission
                .verdict
                .expect_err("the over-budget intent is refused");
            assert!(
                refusals
                    .iter()
                    .any(|r| matches!(r, AdmissionRefusal::Pool { .. })),
                "a pool budget is named: {refusals:?}"
            );
            assert!(
                mc.created_cfgs().is_empty(),
                "no dpni was created before the refusal"
            );
            assert!(
                mc.audit().is_empty(),
                "no create/destroy verb reached the board: {:?}",
                mc.audit()
            );
        }

        #[test]
        fn admission_admits_a_converged_board_with_zero_free() {
            // Spec scenario "A converged intent re-admits" (ADR-0023 design D8/D7): nothing pending, nothing dispatched.
            let compiled = compiled_kernel();
            let mut mc = FakeBackend::new().with_inventory(ref_inventory(16));
            for family in POOL_TRIO {
                let label = root_family_label(&compiled.plan, family.family());
                let req = derived_requirement(&compiled.plan, &Container::Root, family);
                for ord in 0..u32::try_from(req).unwrap() {
                    mc = mc.with_pool_object(
                        FakeBackend::DEFAULT_ROOT,
                        ObservedPoolObject {
                            object: ObjectRef::new(family.family(), ord),
                            label: RawLabel::from(label.as_str()),
                            plugged: true,
                            drawn: true,
                        },
                    );
                }
            }
            let seats = derived_seats(&compiled.plan, &Container::Root);
            for ord in 0..u32::try_from(seats).unwrap() {
                mc = mc.with_pool_object(
                    FakeBackend::DEFAULT_ROOT,
                    ObservedPoolObject {
                        object: ObjectRef::new(Family::Dpio, ord),
                        label: RawLabel::from(KERNEL),
                        plugged: true,
                        drawn: true,
                    },
                );
            }

            let before = mc.audit().len();
            let (admission, _drift, _switches) = plan_admission(
                &compiled.plan,
                &Run::new(&mc, &mc, FakeBackend::DEFAULT_ROOT),
            )
            .unwrap();
            assert!(
                admission.verdict.is_ok(),
                "a converged board re-admits: {:?}",
                admission.verdict
            );
            assert!(
                admission.draw.pool.is_empty() && admission.draw.fdb == 0,
                "the pending draw is empty: {:?}",
                admission.draw
            );
            for row in &admission.face.pools {
                if let dpaa2_api::plan::capacity::PoolHeadroom::Free(n) = row.headroom {
                    assert_eq!(n, 0, "{:?} shows zero free headroom", row.family);
                }
            }
            assert_eq!(mc.audit().len(), before, "admission dispatched nothing");
        }
    }

    /// Child-population convergence at the engine seam (pool-objects design D10): a probe-
    /// discovered below-draw surfaces as the typed [`PopulationOutcome::ShrinkRefused`] on the
    /// operator surface, not an [`Error`].
    mod population {
        use std::collections::BTreeMap;

        use dpaa2_api::contract::fake::FakeBackend;
        use dpaa2_api::contract::{ActObject, ActVerb};
        use dpaa2_api::core::model::{DpmacId, MacMode, ObjectRef};
        use dpaa2_api::families::dprc::ContainerState;
        use dpaa2_api::families::pool_lifecycle::{
            ObservedPoolObject, RawLabel, derived_requirement,
        };
        use dpaa2_api::intent::refuse::{Compiled, compile};
        use dpaa2_api::intent::{Dataplane, Intent, Isolation, Port, Tenant, TenantRef};
        use dpaa2_api::plan::dprc::ObservedContainer;
        use dpaa2_api::testkit::ref_inventory;

        use super::*;

        // The reference userspace-poll router (two 10G ports, T = 5), whose objects compile
        // into a child container.
        fn compiled_router() -> Compiled {
            let router = Tenant {
                name: "router".into(),
                dataplane: Dataplane::UserspacePoll,
                max_cores: 16,
                isolation: Isolation::Isolated,
                renamed: None,
                priority: None,
            };
            let port = |name: ConstructName, dpmac: u32| Port {
                name,
                dpmac: DpmacId::new(dpmac),
                rate: 10_000,
                tenant: TenantRef::from_name("router".into()),
                mac: None,
                mac_mode: MacMode::Assert,
                renamed: None,
            };
            let intent = Intent {
                tenants: vec![router],
                ports: vec![
                    port(ConstructName::from("wan0"), 7),
                    port(ConstructName::from("wan1"), 9),
                ],
                ..Intent::empty()
            };
            compile(&intent, &ref_inventory(16)).expect("intent compiles")
        }

        fn pop_cfg() -> ConvergeConfig {
            ConvergeConfig {
                deadline: Duration::from_secs(5),
                poll_interval: Duration::ZERO,
                prune: false,
                allow: Class::Disruptive,
            }
        }

        #[test]
        fn a_refused_child_pool_create_names_the_create() {
            let compiled = compiled_router();
            let child = DprcId::new(2);
            let mc = FakeBackend::new()
                .with_container(
                    child,
                    ObservedContainer {
                        state: ContainerState::Created,
                        options: Options::DEFAULT,
                        label: ConstructName::from("router"),
                        placement: Container::Child("router".into()),
                        residents: BTreeMap::new(),
                    },
                )
                .with_global_pool(Family::Dpbp, 0);
            let error = converge_population(
                &compiled.plan,
                &Run::new(&mc, &mc, FakeBackend::DEFAULT_ROOT),
                pop_cfg(),
            )
            .unwrap_err();
            let act = error.act.expect("the refused child create names its act");
            assert_eq!(act.verb, ActVerb::Create);
            assert!(matches!(
                act.object,
                ActObject::New {
                    family: Family::Dpbp,
                    ..
                }
            ));
            assert_eq!(act.container, Some(child));
            assert!(matches!(error.cause, Error::McStatus { status: 0x8 }));
        }

        #[test]
        fn child_discovered_draw_is_a_typed_shrink_refused_outcome() {
            let compiled = compiled_router();
            let child = DprcId::new(2);
            let container = Container::Child("router".into());
            let req = derived_requirement(&compiled.plan, &container, PoolFamily::Dpbp);

            // A created, unbound child labelled "router" plus req+1 in-use dpbp: the census
            // reads them free (restool-shaped), so the plan emits a destroy the probe refuses.
            let mut mc = FakeBackend::new().with_container(
                child,
                ObservedContainer {
                    state: ContainerState::Created,
                    options: Options::DEFAULT,
                    label: ConstructName::from("router"),
                    placement: Container::Child("router".into()),
                    residents: BTreeMap::new(),
                },
            );
            for ord in 0..=req {
                mc = mc.with_in_use_pool_object(
                    child,
                    ObservedPoolObject {
                        object: ObjectRef::new(Family::Dpbp, u32::try_from(ord).unwrap()),
                        label: RawLabel::from("router"),
                        plugged: true,
                        drawn: false,
                    },
                );
            }

            match converge_population(
                &compiled.plan,
                &Run::new(&mc, &mc, FakeBackend::DEFAULT_ROOT),
                pop_cfg(),
            )
            .unwrap()
            {
                PopulationOutcome::ShrinkRefused { label, refusal } => {
                    assert_eq!(label.as_str(), "router");
                    assert_eq!(refusal.family, PoolFamily::Dpbp);
                    assert_eq!(refusal.requirement, req);
                    assert_eq!(refusal.drawn, req + 1);
                }
                other => panic!("expected a typed ShrinkRefused, got {other:?}"),
            }
        }
    }

    /// The switched-domain create/teardown pass and the ADR-0023 completeness guard, driven
    /// through the in-memory fake (dpsw-typestate task 6.4): create order (create → connects →
    /// plug), interposition sever-first, idempotence, the drift destroy-and-recreate's
    /// unbind-before-destroy order, the allow gate, the undeclared-dpsw prune, and the guard refusal.
    mod switched {
        use std::collections::BTreeMap;

        use dpaa2_api::contract::DpswDetail;
        use dpaa2_api::contract::fake::FakeBackend;
        use dpaa2_api::core::model::{DpmacId, MacMode, ObjectRef};
        use dpaa2_api::families::dpsw::{
            BroadcastCfg, ComponentType, FdbAgingTime, FloodingCfg, MaxFdbEntries, MaxFdbMcGroups,
            MaxFdbs, MaxVlans, NumIfs, ObservedOpts,
        };
        use dpaa2_api::intent::refuse::{Compiled, compile};
        use dpaa2_api::intent::{
            Crypto, Dataplane, Fabric, Intent, Isolation, Member, Port, Switching, Tenant,
            TenantRef, kernel_tenant,
        };
        use dpaa2_api::testkit::ref_inventory;

        use super::*;

        fn disruptive() -> ConvergeConfig {
            ConvergeConfig {
                allow: Class::Disruptive,
                prune: true,
                ..ConvergeConfig::default()
            }
        }

        /// The V-DPSW-5 switched-domain operand built in Rust (mirrors
        /// `models/board/V-DPSW-5/intent-a.toml`): the `edge` userspace-poll tenant joins a
        /// kernel-forwarded dpsw whose uplink is the wired dpmac.7, member order `[uplink, edge]`.
        fn compiled_switched() -> Compiled {
            let edge = Tenant {
                name: "edge".into(),
                dataplane: Dataplane::UserspacePoll,
                max_cores: 16,
                isolation: Isolation::Isolated,
                renamed: None,
                priority: None,
            };
            let uplink = Port {
                name: "uplink".into(),
                dpmac: DpmacId::new(7),
                rate: 10_000,
                tenant: TenantRef::Kernel,
                mac: None,
                mac_mode: MacMode::Assert,
                renamed: None,
            };
            let lan = Fabric {
                name: "lan".into(),
                switching: Switching::Hardware,
                forwarded_by: "kernel".into(),
                members: vec![Member::Port("uplink".into()), Member::Tenant("edge".into())],
                mac_table_size: Some(256),
                renamed: None,
            };
            let mut intent = Intent {
                tenants: vec![edge],
                ports: vec![uplink],
                fabrics: vec![lan],
                ..Intent::empty()
            };
            crate::complete_kernel(&mut intent, 16);
            compile(&intent, &ref_inventory(16)).expect("the switched intent compiles")
        }

        /// Stands up the prerequisite board state a switched-domain create reads: the child
        /// containers and the member dpnis the population pass creates.
        fn with_populated_members(c: &Compiled) -> FakeBackend {
            let mc = FakeBackend::new().with_inventory(ref_inventory(16));
            converge_containers(
                &c.plan,
                &Run::new(&mc, &mc, FakeBackend::DEFAULT_ROOT),
                disruptive(),
            )
            .expect("containers");
            converge_population(
                &c.plan,
                &Run::new(&mc, &mc, FakeBackend::DEFAULT_ROOT),
                disruptive(),
            )
            .expect("population");
            mc
        }

        fn index_of(audit: &[String], prefix: &str) -> usize {
            audit
                .iter()
                .position(|e| e.starts_with(prefix))
                .unwrap_or_else(|| panic!("no audit entry `{prefix}` in {audit:?}"))
        }

        /// A clean observed detail with the given port count — all sig lines present, no escape.
        fn detail_with_num_ifs(num_ifs: u16) -> DpswDetail {
            DpswDetail {
                num_ifs: NumIfs::new(num_ifs).ok(),
                max_vlans: MaxVlans::new(16).ok(),
                max_fdbs: MaxFdbs::new(num_ifs).ok(),
                max_fdb_entries: MaxFdbEntries::new(512).ok(),
                fdb_aging_time: FdbAgingTime::new(300).ok(),
                max_fdb_mc_groups: MaxFdbMcGroups::new(32).ok(),
                component_type: Some(ComponentType::CVlan),
                flooding_cfg: Some(FloodingCfg::PerFdb),
                broadcast_cfg: Some(BroadcastCfg::PerFdb),
                mem_size: None,
                options: Some(ObservedOpts::empty()),
                ifaces: BTreeMap::new(),
            }
        }

        // The dpsw twin of the fresh-board demux preview: plan_switches resolves no peer, so a fresh board previews the create without erring (bead dpaa2-controlplane-eim).
        #[test]
        fn a_fresh_board_previews_the_switch_without_erring() {
            let c = compiled_switched();
            let mc = FakeBackend::new().with_inventory(ref_inventory(16));
            let work = plan_switches(&c.plan, &Run::new(&mc, &mc, FakeBackend::DEFAULT_ROOT))
                .expect("the preview never errs");
            assert!(
                matches!(
                    work[..],
                    [SwitchWork {
                        verdict: SwitchVerdict::Create,
                        ..
                    }]
                ),
                "the lone dpsw previews its create"
            );
            assert!(mc.audit().is_empty(), "no verb reached the board");
        }

        /// The switch-pass conformance twin (design D6 item 3; matcher-unification; D5 rows
        /// 6, 15): after a converge beside a foreign root dpsw, each member dpni the switch
        /// faces resolves as `match_board` restricted to (dpni, container) pairs it, and the
        /// dpsw the pass judges present is the one the relation pairs over the root dpsw rows.
        #[test]
        fn switch_pass_resolution_is_the_relation_restricted() {
            use dpaa2_api::plan::matcher::{
                BoardObject, ConfigFacet, Handle, MatchObject, MatchVerdict, match_board,
            };
            let c = compiled_switched();
            let mc = with_populated_members(&c);
            let lan = planned_root_dpsws(&c.plan)[0];
            let cfg = cfg_from_attributes(lan.attributes()).unwrap();
            mc.create_dpsw_in(None, &cfg, &ConstructName::from("other"))
                .unwrap();
            converge_switches(
                &c.plan,
                &Run::new(&mc, &mc, FakeBackend::DEFAULT_ROOT),
                disruptive(),
            )
            .unwrap();

            let fabric = super::demuxed::fabric_pass(&c, &mc);
            assert_eq!(fabric.len(), 1, "the edge member resolves: {fabric:?}");
            assert_eq!(fabric, super::demuxed::fabric_relation(&c, &mc));

            let board: BTreeSet<BoardObject> = mc
                .observe_pool(None, Family::Dpsw)
                .unwrap()
                .into_iter()
                .map(|r| BoardObject {
                    family: Family::Dpsw,
                    handle: Handle::new(r.object.ordinal()),
                    label: Some(ConstructName::from(r.label.as_str())),
                    container: Container::Root,
                    anchor: BTreeSet::new(),
                    peer: None,
                    config: ConfigFacet::Anchored,
                })
                .collect();
            let compiled = BTreeSet::from([MatchObject {
                family: Family::Dpsw,
                name: lan.label().clone(),
                row: 0,
                container: Container::Root,
                anchor: BTreeSet::new(),
                peer: None,
                config: ConfigFacet::Anchored,
                from: None,
            }]);
            let MatchVerdict::Ok(verdict) = match_board(&board, &compiled) else {
                panic!("a lone lan row never refuses");
            };
            assert_eq!(
                verdict.pairs.len(),
                1,
                "the relation pairs the created dpsw"
            );
            let work =
                plan_switches(&c.plan, &Run::new(&mc, &mc, FakeBackend::DEFAULT_ROOT)).unwrap();
            assert!(
                matches!(
                    work[..],
                    [SwitchWork {
                        verdict: SwitchVerdict::Converged,
                        ..
                    }]
                ),
                "the pass judges the paired row present"
            );
        }

        /// D5 row 15 (design D4; matcher-unification): two root dpsw rows labelled `lan` with
        /// one config refuse at match naming both rows, and the pass dispatches nothing.
        #[test]
        fn duplicate_label_dpsws_refuse_naming_both_rows() {
            let c = compiled_switched();
            let mc = with_populated_members(&c);
            let lan = planned_root_dpsws(&c.plan)[0];
            let cfg = cfg_from_attributes(lan.attributes()).unwrap();
            let a = mc.create_dpsw_in(None, &cfg, lan.label()).unwrap();
            let b = mc.create_dpsw_in(None, &cfg, lan.label()).unwrap();
            let before = mc.audit().len();

            let Err(Error::Config(text)) =
                plan_switches(&c.plan, &Run::new(&mc, &mc, FakeBackend::DEFAULT_ROOT))
            else {
                panic!("a duplicate label refuses at match");
            };
            assert!(
                text.contains("dpsw `lan`") && text.contains(&format!("{a}, {b}")),
                "the refusal names both rows: {text}"
            );
            assert!(
                converge_switches(
                    &c.plan,
                    &Run::new(&mc, &mc, FakeBackend::DEFAULT_ROOT),
                    disruptive()
                )
                .is_err()
            );
            assert!(
                !mc.audit()[before..]
                    .iter()
                    .any(|e| e.starts_with("create_dpsw:") || e.starts_with("connect_switch_port:")),
                "nothing dispatched: {:?}",
                mc.audit()
            );
        }

        #[test]
        fn create_orders_create_then_connects_then_plug() {
            let c = compiled_switched();
            let mc = with_populated_members(&c);

            assert_eq!(
                converge_switches(
                    &c.plan,
                    &Run::new(&mc, &mc, FakeBackend::DEFAULT_ROOT),
                    disruptive()
                )
                .unwrap(),
                SwitchOutcome::Converged
            );

            let audit = mc.audit();
            let create = index_of(&audit, "create_dpsw:");
            let plug = index_of(&audit, "plug_dpsw:");
            let connects: Vec<usize> = audit
                .iter()
                .enumerate()
                .filter(|(_, e)| e.starts_with("connect_switch_port:"))
                .map(|(i, _)| i)
                .collect();
            assert_eq!(connects.len(), 2, "both fabric edges connect: {audit:?}");
            assert!(
                create < connects[0],
                "create precedes the connects: {audit:?}"
            );
            assert!(
                *connects.iter().max().unwrap() < plug,
                "the plug lands last, after every connect: {audit:?}"
            );
            // The uplink connect faces bare dpmac.7 (the ADR-0022 uplink edge row).
            assert!(
                audit.iter().any(|e| e.contains("->dpmac.7")),
                "the uplink port faces dpmac.7: {audit:?}"
            );
            // The created dpsw reads back plugged.
            let row = mc
                .observe_pool(None, Family::Dpsw)
                .unwrap()
                .into_iter()
                .find(|r| r.label.as_str() == "lan")
                .expect("the lan dpsw is present");
            assert!(row.plugged, "the dpsw is plugged after the create");
        }

        #[test]
        fn second_run_is_idempotent_and_dispatches_nothing() {
            let c = compiled_switched();
            let mc = with_populated_members(&c);
            converge_switches(
                &c.plan,
                &Run::new(&mc, &mc, FakeBackend::DEFAULT_ROOT),
                disruptive(),
            )
            .unwrap();
            let creates_before = mc
                .audit()
                .iter()
                .filter(|e| e.starts_with("create_dpsw:"))
                .count();

            assert_eq!(
                converge_switches(
                    &c.plan,
                    &Run::new(&mc, &mc, FakeBackend::DEFAULT_ROOT),
                    disruptive()
                )
                .unwrap(),
                SwitchOutcome::Converged
            );
            let creates_after = mc
                .audit()
                .iter()
                .filter(|e| e.starts_with("create_dpsw:"))
                .count();
            assert_eq!(creates_before, 1, "one create on the first run");
            assert_eq!(
                creates_after, 1,
                "the second run creates nothing (idempotence)"
            );
        }

        #[test]
        fn interposition_severs_before_the_switch_is_created() {
            let c = compiled_switched();
            // The uplink dpmac.7 already faces a dpni (the flat edge the switched convergence
            // re-homes): the pass severs it before wiring (dpsw-typestate design D10).
            let mc =
                with_populated_members(&c).with_connected_dpni(DpniId::new(99), DpmacId::new(7));

            converge_switches(
                &c.plan,
                &Run::new(&mc, &mc, FakeBackend::DEFAULT_ROOT),
                disruptive(),
            )
            .unwrap();
            let audit = mc.audit();
            let sever = index_of(&audit, "disconnect:dpni.99");
            let create = index_of(&audit, "create_dpsw:");
            assert!(
                sever < create,
                "the dpni–dpmac sever precedes the switch create: {audit:?}"
            );
        }

        #[test]
        fn child_container_dpni_on_the_uplink_severs_before_create() {
            // The V-DPSW-5 witness shape (dpsw-typestate design D10): the edge tenant's
            // CHILD-container dpni stands flat on dpmac.7 first, so the detection must reach it
            // through the child-container sweep, not just the root `connected_to` edge.
            let c = compiled_switched();
            let mc = with_populated_members(&c);
            let edge_id = mc
                .observe_containers()
                .unwrap()
                .iter()
                .find(|(_, cont)| cont.label.as_str() == "edge")
                .map(|(id, _)| *id)
                .expect("the edge child container exists");
            let member = mc
                .observe_pool(Some(edge_id), Family::Dpni)
                .unwrap()
                .into_iter()
                .next()
                .expect("the edge member dpni exists");
            let member_dpni = DpniId::new(member.object.ordinal());
            mc.dprc_connect(
                FakeBackend::DEFAULT_ROOT,
                member_dpni,
                ObjectRef::new(Family::Dpmac, 7),
            )
            .expect("seed the flat child dpni↔dpmac.7 edge");

            converge_switches(
                &c.plan,
                &Run::new(&mc, &mc, FakeBackend::DEFAULT_ROOT),
                disruptive(),
            )
            .unwrap();
            let audit = mc.audit();
            let sever = index_of(&audit, &format!("disconnect:{member_dpni}"));
            let create = index_of(&audit, "create_dpsw:");
            assert!(
                sever < create,
                "the child dpni–dpmac sever precedes the switch create: {audit:?}"
            );
        }

        #[test]
        fn cfg_drift_recreates_with_unbind_before_destroy() {
            let c = compiled_switched();
            let mc = with_populated_members(&c);
            // A standing dpsw labelled `lan` whose observed signature (4 ports) drifts from the
            // compiled 2-port plan: the repair is destroy-and-recreate, never in-place.
            let old = ObjectRef::new(Family::Dpsw, 77);
            let mc = mc.with_dpsw_object(
                FakeBackend::DEFAULT_ROOT,
                old,
                &"lan".into(),
                detail_with_num_ifs(4),
            );

            assert_eq!(
                converge_switches(
                    &c.plan,
                    &Run::new(&mc, &mc, FakeBackend::DEFAULT_ROOT),
                    disruptive()
                )
                .unwrap(),
                SwitchOutcome::Converged
            );
            let audit = mc.audit();
            let unbind = index_of(&audit, "unbind_current:dpsw.77");
            let destroy = index_of(&audit, "destroy:dpsw.77");
            let create = index_of(&audit, "create_dpsw:");
            assert!(
                unbind < destroy,
                "the kernel unbind precedes the destroy (ADR-0008 §8): {audit:?}"
            );
            assert!(
                destroy < create,
                "the destroy precedes the recreate: {audit:?}"
            );
        }

        #[test]
        fn allow_gate_refuses_below_disruptive_and_changes_nothing() {
            let c = compiled_switched();
            let mc = with_populated_members(&c);
            let hitless = ConvergeConfig {
                allow: Class::Hitless,
                ..ConvergeConfig::default()
            };

            match converge_switches(
                &c.plan,
                &Run::new(&mc, &mc, FakeBackend::DEFAULT_ROOT),
                hitless,
            )
            .unwrap()
            {
                SwitchOutcome::DisruptionRefused { headline, allowed } => {
                    assert_eq!(headline, Class::Disruptive);
                    assert_eq!(allowed, Class::Hitless);
                }
                SwitchOutcome::Converged => panic!("a disruptive create must refuse below allow"),
            }
            assert!(
                !mc.audit().iter().any(|e| e.starts_with("create_dpsw:")),
                "nothing is created under the refused gate"
            );
        }

        #[test]
        fn port_beyond_num_ifs_refuses_typed_before_any_dispatch() {
            // DPSW-I10 on the live path (dpsw-hardening design D1 fold): a fabric-edge beyond the
            // created num_ifs (2 here) is SwitchPlan::PortOverflow; no intent compiles one, so inject it witness-built at ifx 5.
            let mut c = compiled_switched();
            let dpsw_key = c
                .plan
                .objects
                .iter()
                .find(|o| {
                    matches!(o.attributes(), Attributes::Dpsw { .. })
                        && o.container() == &Container::Root
                })
                .expect("the lan dpsw is planned")
                .key()
                .clone();
            let mc = with_populated_members(&c);
            let lan = Fabric {
                name: "lan".into(),
                switching: Switching::Hardware,
                forwarded_by: "kernel".into(),
                members: vec![],
                mac_table_size: Some(256),
                renamed: None,
            };
            c.plan
                .edges
                .insert(lan.edge(&dpsw_key, 5, AttachPoint::Mac(DpmacId::new(9))));

            let err = converge_switches(
                &c.plan,
                &Run::new(&mc, &mc, FakeBackend::DEFAULT_ROOT),
                disruptive(),
            )
            .expect_err("a beyond-num_ifs edge must refuse typed");
            match &err.cause {
                Error::SwitchPortOverflow(overflow) => assert_eq!(
                    overflow.offending,
                    [5].into_iter().collect(),
                    "the overflow names the beyond-num_ifs port: {overflow:?}"
                ),
                other => {
                    panic!("port overflow must surface as Error::SwitchPortOverflow, got {other:?}")
                }
            }
            let audit = mc.audit();
            for verb in [
                "create_dpsw:",
                "connect_switch_port:",
                "plug_dpsw:",
                "disconnect:",
            ] {
                assert!(
                    !audit.iter().any(|e| e.starts_with(verb)),
                    "no `{verb}` mutation before the typed refusal: {audit:?}"
                );
            }
        }

        #[test]
        fn prune_tears_down_an_undeclared_dpsw_unbind_before_destroy() {
            let c = compiled_switched();
            let mc = FakeBackend::new().with_inventory(ref_inventory(16));
            // A managed-labelled root dpsw the plan does not declare (`ghost`): a prune candidate.
            let ghost = ObjectRef::new(Family::Dpsw, 42);
            let mc = mc.with_dpsw_object(
                FakeBackend::DEFAULT_ROOT,
                ghost,
                &"ghost".into(),
                detail_with_num_ifs(2),
            );

            match prune_family(&c.plan, &mc, &mc, disruptive(), Family::Dpsw, |mc, o| {
                mc.destroy_dpsw(None, o)
            })
            .unwrap()
            {
                FamilyPruneOutcome::Pruned { pruned, .. } => assert_eq!(pruned, vec![ghost]),
                other => panic!("expected the ghost dpsw pruned, got {other:?}"),
            }
            let audit = mc.audit();
            let unbind = index_of(&audit, "unbind_current:dpsw.42");
            let destroy = index_of(&audit, "destroy:dpsw.42");
            assert!(
                unbind < destroy,
                "the kernel unbind precedes the destroy (ADR-0008 §8): {audit:?}"
            );
            assert!(
                mc.observe_pool(None, Family::Dpsw).unwrap().is_empty(),
                "the ghost dpsw is gone after the prune"
            );
        }

        #[test]
        fn prune_without_the_prune_flag_reports_only() {
            let c = compiled_switched();
            let ghost = ObjectRef::new(Family::Dpsw, 42);
            let mc = FakeBackend::new()
                .with_inventory(ref_inventory(16))
                .with_dpsw_object(
                    FakeBackend::DEFAULT_ROOT,
                    ghost,
                    &"ghost".into(),
                    detail_with_num_ifs(2),
                );
            let no_prune = ConvergeConfig {
                allow: Class::Disruptive,
                prune: false,
                ..ConvergeConfig::default()
            };
            match prune_family(&c.plan, &mc, &mc, no_prune, Family::Dpsw, |mc, o| {
                mc.destroy_dpsw(None, o)
            })
            .unwrap()
            {
                FamilyPruneOutcome::ReportOnly { candidates, .. } => {
                    assert_eq!(candidates, vec![ghost]);
                }
                other => panic!("expected report-only, got {other:?}"),
            }
            assert!(
                !mc.audit().iter().any(|e| e.starts_with("destroy:")),
                "nothing is destroyed without --prune"
            );
        }

        #[test]
        fn reify_guard_refuses_a_construct_with_no_executor() {
            // A crypto block compiles to a dpseci, which no ensure pass reifies today: the guard
            // refuses it typed rather than dropping it silently (ADR-0023 "no dead family").
            let scratch = Tenant {
                name: "scratch".into(),
                dataplane: Dataplane::UserspacePoll,
                max_cores: 16,
                isolation: Isolation::Isolated,
                renamed: None,
                priority: None,
            };
            let intent = Intent {
                tenants: vec![scratch],
                crypto: vec![Crypto {
                    tenant: "scratch".into(),
                    flows: 4,
                }],
                ..Intent::empty()
            };
            let c = compile(&intent, &ref_inventory(16)).expect("the crypto intent compiles");
            match reify_guard(&c.plan) {
                Err(refusal) => {
                    assert_eq!(refusal.family, Family::Dpseci);
                    // The refusal names the dpseci dispatch row's retirement trigger verbatim
                    // (ADR-0023 design D10), the string the task 3.2 twin compares against the model.
                    assert_eq!(refusal.trigger, "crypto-provisioning change");
                    let message = refusal.to_string();
                    assert!(message.contains("cannot reify"));
                    assert!(message.contains(refusal.trigger));
                }
                Ok(()) => panic!("a dpseci construct has no executor and must be refused"),
            }

            // The switched plan names only reifiable constructs (dpni/dprc/dpsw/companions).
            assert!(reify_guard(&compiled_switched().plan).is_ok());
        }

        /// The kernel as a member of its own hardware fabric: its host-port dpni is a root dpni
        /// that only the `lan.ifN<->dpni` edge carries (bead dpaa2-controlplane-6pd).
        fn kernel_member_intent() -> Intent {
            let uplink = Port {
                name: "uplink".into(),
                dpmac: DpmacId::new(7),
                rate: 10_000,
                tenant: TenantRef::Kernel,
                mac: None,
                mac_mode: MacMode::Assert,
                renamed: None,
            };
            let lan = Fabric {
                name: "lan".into(),
                switching: Switching::Hardware,
                forwarded_by: KERNEL.into(),
                members: vec![Member::Port("uplink".into()), Member::Tenant(KERNEL.into())],
                mac_table_size: Some(256),
                renamed: None,
            };
            let mut intent = Intent {
                ports: vec![uplink],
                fabrics: vec![lan],
                ..Intent::empty()
            };
            crate::complete_kernel(&mut intent, 16);
            intent
        }

        /// Runs every apply pass in pipeline order, asserting each converges or prunes nothing.
        pub(super) fn all_ensure_passes(intent: &Intent, c: &Compiled, mc: &FakeBackend) {
            all_ensure_passes_on(intent, c, mc, FakeBackend::DEFAULT_ROOT);
        }

        /// [`all_ensure_passes`] on a board opened at `root`.
        pub(super) fn all_ensure_passes_on(
            intent: &Intent,
            c: &Compiled,
            mc: &FakeBackend,
            root: DprcId,
        ) {
            let cfg = disruptive();
            let run = Run::new(mc, mc, root);
            let (admission, _drift, _switches) = plan_admission(&c.plan, &run).unwrap();
            assert!(admission.verdict.is_ok(), "{:?}", admission.verdict);
            let grown = converge_pools(&c.plan, &run, cfg, PoolPass::Grow).unwrap();
            assert!(matches!(grown, PoolOutcome::Converged), "{grown:?}");
            let desired = c.desired_topology_root(intent);
            assert_eq!(ensure(&desired, &run, cfg).unwrap(), Outcome::Converged);
            assert_eq!(
                converge_containers(&c.plan, &run, cfg).unwrap(),
                ContainerOutcome::Converged
            );
            assert_eq!(
                converge_population(&c.plan, &run, cfg).unwrap(),
                PopulationOutcome::Converged
            );
            assert_eq!(
                converge_links(&c.plan, &run, cfg).unwrap(),
                LinkOutcome::Converged
            );
            assert_eq!(
                converge_switches(&c.plan, &run, cfg).unwrap(),
                SwitchOutcome::Converged
            );
            assert_eq!(
                converge_demuxes(&c.plan, &run, cfg).unwrap(),
                DemuxOutcome::Converged
            );
            assert!(matches!(
                prune_containers(&c.plan, &run, cfg).unwrap(),
                PruneOutcome::Clean
            ));
            assert!(matches!(
                prune_family(&c.plan, mc, mc, cfg, Family::Dpdmux, |mc, o| mc
                    .destroy_dpdmux(None, o))
                .unwrap(),
                FamilyPruneOutcome::Clean {
                    family: Family::Dpdmux
                }
            ));
            assert!(matches!(
                prune_family(&c.plan, mc, mc, cfg, Family::Dpsw, |mc, o| mc
                    .destroy_dpsw(None, o))
                .unwrap(),
                FamilyPruneOutcome::Clean {
                    family: Family::Dpsw
                }
            ));
            assert!(matches!(
                prune_root_dpnis(&c.plan, &run, cfg).unwrap(),
                RootDpniPruneOutcome::Clean
            ));
            let shrunk = converge_pools(&c.plan, &run, cfg, PoolPass::Shrink).unwrap();
            assert!(matches!(shrunk, PoolOutcome::Converged), "{shrunk:?}");
        }

        // A kernel member of a kernel-forwarded hardware fabric converges on an unseeded fake: a
        // pass creates its root host-port dpni before the switch pass resolves it, and the
        // re-run plans nothing (house rule 6 fixpoint; bead dpaa2-controlplane-6pd).
        #[test]
        fn hw_fabric_kernel_member_converges_end_to_end_on_a_fresh_board() {
            let intent = kernel_member_intent();
            let c =
                compile(&intent, &ref_inventory(16)).expect("the kernel-member intent compiles");
            let snapshot = FakeBackend::new().with_inventory(ref_inventory(16));
            let (refused, _drift, _switches) = plan_admission(
                &c.plan,
                &Run::new(&snapshot, &snapshot, FakeBackend::DEFAULT_ROOT),
            )
            .unwrap();
            // Headroom only, the V-ROLLBACK-1 operator staging: draw + 1 free DPL-born rows per pool family.
            let mut mc = FakeBackend::new().with_inventory(ref_inventory(16));
            let mut ordinal = 1000;
            for (&family, &draw) in &refused.draw.pool {
                for _ in 0..=draw {
                    mc = mc.with_pool_object(
                        FakeBackend::DEFAULT_ROOT,
                        ObservedPoolObject {
                            object: ObjectRef::new(family, ordinal),
                            label: RawLabel::from(""),
                            plugged: true,
                            drawn: false,
                        },
                    );
                    ordinal += 1;
                }
            }
            all_ensure_passes(&intent, &c, &mc);
            let dpnis = mc.observe_pool(None, Family::Dpni).unwrap();
            assert!(
                dpnis.iter().any(|r| r.label.as_str() == "lan" && r.plugged),
                "the kernel's host-port dpni is created and plugged: {dpnis:?}"
            );
            let audit = mc.audit();
            assert_eq!(
                audit
                    .iter()
                    .filter(|e| e.starts_with("connect_switch_port:"))
                    .count(),
                2,
                "both fabric edges connect: {audit:?}"
            );

            let (before, created) = (mc.audit().len(), mc.created_cfgs().len());
            all_ensure_passes(&intent, &c, &mc);
            assert_eq!(
                mc.audit().len(),
                before,
                "the re-run dispatches nothing: {:?}",
                mc.audit()
            );
            assert_eq!(mc.created_cfgs().len(), created, "no dpni is re-created");
        }

        /// A kernel-forwarded software fabric with two member tenants: the kernel holds one
        /// `br`-labelled wire dpni per member peer, so root carries two same-label dpnis (bead
        /// dpaa2-controlplane-chn).
        pub(super) fn two_member_software_fabric_intent() -> Intent {
            let member = |n: &str| Tenant {
                name: n.into(),
                dataplane: Dataplane::UserspacePoll,
                max_cores: 4,
                isolation: Isolation::Isolated,
                renamed: None,
                priority: None,
            };
            let br = Fabric {
                name: "br".into(),
                switching: Switching::Software,
                forwarded_by: KERNEL.into(),
                members: vec![Member::Tenant("a".into()), Member::Tenant("b".into())],
                mac_table_size: None,
                renamed: None,
            };
            Intent {
                tenants: vec![kernel_tenant(16), member("a"), member("b")],
                fabrics: vec![br],
                ..Intent::empty()
            }
        }

        // Each software-fabric wire pairs a distinct root forwarder row with its member's row,
        // and the re-run plans nothing (house rule 6 fixpoint; bead dpaa2-controlplane-chn).
        #[test]
        fn sw_fabric_two_members_pair_distinct_rows_and_rerun_is_a_fixpoint() {
            let intent = two_member_software_fabric_intent();
            let c =
                compile(&intent, &ref_inventory(16)).expect("the software-fabric intent compiles");
            // Preconditions: two `br` dpnis in root, each the forwarder end of its own wire edge.
            let root_br: Vec<_> = c
                .plan
                .objects
                .iter()
                .filter(|o| {
                    o.key().family == Family::Dpni
                        && o.container() == &Container::Root
                        && o.label().as_str() == "br"
                })
                .map(|o| o.key().clone())
                .collect();
            assert_eq!(
                root_br.len(),
                2,
                "two same-label dpnis in root: {root_br:?}"
            );
            let forwarder_ends: Vec<_> = c
                .plan
                .edges
                .iter()
                .filter_map(dpaa2_api::intent::compiled::Edge::link_edge_dpnis)
                .map(|(a, _)| a.clone())
                .collect();
            assert_eq!(
                forwarder_ends, root_br,
                "each root `br` dpni ends its own wire edge"
            );

            let snapshot = FakeBackend::new().with_inventory(ref_inventory(16));
            let (refused, _drift, _switches) = plan_admission(
                &c.plan,
                &Run::new(&snapshot, &snapshot, FakeBackend::DEFAULT_ROOT),
            )
            .unwrap();
            // Headroom only, the V-ROLLBACK-1 operator staging: draw + 1 free DPL-born rows per pool family.
            let mut mc = FakeBackend::new().with_inventory(ref_inventory(16));
            let mut ordinal = 1000;
            for (&family, &draw) in &refused.draw.pool {
                for _ in 0..=draw {
                    mc = mc.with_pool_object(
                        FakeBackend::DEFAULT_ROOT,
                        ObservedPoolObject {
                            object: ObjectRef::new(family, ordinal),
                            label: RawLabel::from(""),
                            plugged: true,
                            drawn: false,
                        },
                    );
                    ordinal += 1;
                }
            }
            all_ensure_passes(&intent, &c, &mc);
            // Each member's `br` row is wired to a distinct root `br` row, and back.
            let mut root_peers = Vec::new();
            for &id in mc.observe_containers().unwrap().keys() {
                for r in mc.observe_pool(Some(id), Family::Dpni).unwrap() {
                    let member = DpniId::new(r.object.ordinal());
                    let peer = mc
                        .dprc_get_connection(member)
                        .unwrap()
                        .expect("member wired");
                    assert_eq!(
                        mc.dprc_get_connection(DpniId::new(peer.ordinal())).unwrap(),
                        Some(r.object),
                        "the wire is symmetric"
                    );
                    root_peers.push(peer);
                }
            }
            root_peers.sort();
            root_peers.dedup();
            assert_eq!(
                root_peers.len(),
                2,
                "two distinct root rows: {root_peers:?}"
            );

            // The fake never synthesizes the VFIO bind read-back; script it as run 1 dispatched it.
            let mc = super::matrix::with_board_only_read_backs(&c, mc);
            let (before, created) = (mc.audit().len(), mc.created_cfgs().len());
            all_ensure_passes(&intent, &c, &mc);
            assert_eq!(
                mc.audit().len(),
                before,
                "the re-run dispatches nothing: {:?}",
                mc.audit()
            );
            assert_eq!(mc.created_cfgs().len(), created, "no dpni is re-created");
            let rows = plan_links(&c.plan, &Run::new(&mc, &mc, FakeBackend::DEFAULT_ROOT))
                .expect("the dry-run plans the converged board");
            assert!(
                !rows
                    .iter()
                    .any(|r| matches!(r.action, LinkDryRunAction::Held(_))),
                "the dry-run refuses no link: {rows:?}"
            );
        }
    }

    /// The shared-uplink pass driven through the in-memory fake (dpdmux-typestate task 4.2): the
    /// fresh-board order, the converged fixpoint, typed drift and unobservable outcomes, the allow
    /// gate, and the endpoint teardown through the dpni destroy path.
    mod demuxed {
        use std::collections::BTreeMap;

        use dpaa2_api::contract::fake::FakeBackend;
        use dpaa2_api::contract::{DpdmuxDetail, DpdmuxIfDetail, DpswIfFace};
        use dpaa2_api::core::model::{DpmacId, MacMode, ObjectRef};
        use dpaa2_api::families::dpdmux::{Method, Refusal};
        use dpaa2_api::families::dpsw::CounterReadout;
        use dpaa2_api::intent::refuse::{Compiled, compile};
        use dpaa2_api::intent::{
            Dataplane, Intent, Isolation, Port, SharedUplink, Tenant, TenantRef, kernel_tenant,
        };
        use dpaa2_api::testkit::ref_inventory;

        use super::*;

        const DEMUX: ObjectRef = ObjectRef::new(Family::Dpdmux, 950);

        fn disruptive() -> ConvergeConfig {
            ConvergeConfig {
                allow: Class::Disruptive,
                ..ConvergeConfig::default()
            }
        }

        /// The `derive.rs` kernel-steered fixture: the kernel steers `up0` over dpmac.7 for
        /// itself and the `vpp` poll-mode tenant, so the demux lives in root.
        fn compiled_shared() -> Compiled {
            let vpp = Tenant {
                name: "vpp".into(),
                dataplane: Dataplane::UserspacePoll,
                max_cores: 8,
                isolation: Isolation::Isolated,
                renamed: None,
                priority: None,
            };
            let p7 = Port {
                name: "p7".into(),
                dpmac: DpmacId::new(7),
                rate: 10_000,
                tenant: TenantRef::Kernel,
                mac: None,
                mac_mode: MacMode::default(),
                renamed: None,
            };
            let up0 = SharedUplink {
                name: "up0".into(),
                steered_by: KERNEL.into(),
                uplink: "p7".into(),
                consumers: vec![KERNEL.into(), "vpp".into()],
                renamed: None,
            };
            let intent = Intent {
                tenants: vec![kernel_tenant(16), vpp],
                ports: vec![p7],
                shared_uplinks: vec![up0],
                ..Intent::empty()
            };
            compile(&intent, &ref_inventory(16)).expect("the shared-uplink intent compiles")
        }

        /// The board a demux create reads: the vpp child populated and the kernel's root
        /// downlink dpni created by the link pass, the root pools NOT grown (so the companion is missing).
        fn with_consumers(c: &Compiled) -> FakeBackend {
            let mc = FakeBackend::new().with_inventory(ref_inventory(16));
            converge_containers(
                &c.plan,
                &Run::new(&mc, &mc, FakeBackend::DEFAULT_ROOT),
                disruptive(),
            )
            .expect("containers");
            converge_population(
                &c.plan,
                &Run::new(&mc, &mc, FakeBackend::DEFAULT_ROOT),
                disruptive(),
            )
            .expect("population");
            converge_links(
                &c.plan,
                &Run::new(&mc, &mc, FakeBackend::DEFAULT_ROOT),
                disruptive(),
            )
            .expect("links");
            mc
        }

        fn demux_obj(c: &Compiled) -> &PlannedObject {
            c.plan
                .objects
                .iter()
                .find(|o| o.key().family == Family::Dpdmux)
                .expect("the up0 demux is planned")
        }

        pub(super) fn demux_cfg(c: &Compiled) -> DpdmuxCfg {
            match demux_obj(c).attributes() {
                Attributes::Dpdmux { cfg } => *cfg,
                other => panic!("not a dpdmux: {other:?}"),
            }
        }

        /// The planned `(ifx, peer)` pairs resolved against the board, through the pass's own resolver.
        pub(super) fn peers(c: &Compiled, mc: &FakeBackend) -> Vec<(u32, ObjectRef)> {
            let children: BTreeMap<ConstructName, DprcId> = mc
                .observe_containers()
                .unwrap()
                .iter()
                .map(|(&id, cont)| (cont.label.clone(), id))
                .collect();
            let run = Run::new(mc, mc, FakeBackend::DEFAULT_ROOT);
            let cache = LinkPoolCache::new(&run);
            switch_edges(&c.plan, demux_obj(c).key())
                .iter()
                .map(|(ifx, far)| {
                    (
                        *ifx,
                        resolve_switch_peer(&c.plan, &cache, &children, far)
                            .unwrap()
                            .unwrap(),
                    )
                })
                .collect()
        }

        /// A pinned-board read-back of a plugged demux of `cfg` with interfaces `0..=num_ifs` faced per `peers`.
        pub(super) fn detail_of(cfg: &DpdmuxCfg, peers: &[(u32, ObjectRef)]) -> DpdmuxDetail {
            let peers: BTreeMap<u32, ObjectRef> = peers.iter().copied().collect();
            DpdmuxDetail {
                id: Some(DEMUX.ordinal()),
                plugged: Some(true),
                options: None,
                method: Some(cfg.method),
                manip: None,
                num_ifs: Some(cfg.num_ifs),
                default_if: Some(cfg.default_if),
                mem_size: None,
                max_dmat_entries: None,
                max_mc_groups: None,
                max_vlan_ids: None,
                custom_key_size: None,
                ifaces: (0..=cfg.num_ifs)
                    .map(|ifx| {
                        let face = peers
                            .get(&ifx)
                            .map_or(DpswIfFace::Disconnected, |&p| DpswIfFace::Connected(p));
                        let read = DpdmuxIfDetail {
                            face,
                            link: None,
                            max_frame_length: None,
                            counters: CounterReadout::new(vec![]),
                        };
                        (ifx, read)
                    })
                    .collect(),
            }
        }

        /// Seeds a present `up0` demux in root reading back `detail`.
        fn with_demux(mc: FakeBackend, detail: DpdmuxDetail) -> FakeBackend {
            mc.with_pool_object(
                FakeBackend::DEFAULT_ROOT,
                ObservedPoolObject {
                    object: DEMUX,
                    label: RawLabel::from("up0"),
                    plugged: true,
                    drawn: false,
                },
            )
            .with_dpdmux_detail(DEMUX, detail)
        }

        fn root_dpmcps(mc: &FakeBackend) -> Vec<ObservedPoolObject> {
            mc.observe_pool(None, Family::Dpmcp).unwrap()
        }

        fn mutations(mc: &FakeBackend) -> Vec<String> {
            mc.audit()
                .into_iter()
                .filter(|e| {
                    [
                        "create_dpdmux:",
                        "connect_demux_port:",
                        "plug_dpdmux:",
                        "destroy:",
                        "unbind:",
                    ]
                    .iter()
                    .any(|verb| e.starts_with(verb))
                })
                .collect()
        }

        // The dpdmux dispatch row is Execute (dpdmux-typestate task 7.1), so the ensure path
        // reaches `converge_demuxes` instead of refusing the whole intent.
        #[test]
        fn reify_guard_admits_the_shared_uplink_plan() {
            assert!(reify_guard(&compiled_shared().plan).is_ok());
        }

        // Scenario "A pool-tight container refuses the shared-uplink honestly" (capacity-census delta, DPDMUX-I5).
        #[test]
        fn a_pool_tight_root_refuses_the_demux_companion_naming_dpmcp() {
            let c = compiled_shared();
            let mut mc = FakeBackend::new().with_inventory(ref_inventory(16));
            let seed = |family: Family, n: i64, label: &ConstructName, mc: FakeBackend| {
                (0..u32::try_from(n).unwrap()).fold(mc, |mc, ord| {
                    let row = ObservedPoolObject {
                        object: ObjectRef::new(family, ord),
                        label: RawLabel::from(label.as_str()),
                        plugged: true,
                        drawn: true,
                    };
                    mc.with_pool_object(FakeBackend::DEFAULT_ROOT, row)
                })
            };
            for family in POOL_TRIO {
                let req = derived_requirement(&c.plan, &Container::Root, family);
                let n = if family == PoolFamily::Dpmcp {
                    req - 1
                } else {
                    req
                };
                let label = root_family_label(&c.plan, family.family());
                mc = seed(family.family(), n, &label, mc);
            }
            let seats = derived_seats(&c.plan, &Container::Root);
            mc = seed(Family::Dpio, seats, &ConstructName::from(KERNEL), mc);

            let (admission, _drift, _switches) =
                plan_admission(&c.plan, &Run::new(&mc, &mc, FakeBackend::DEFAULT_ROOT)).unwrap();
            assert_eq!(
                admission.verdict,
                Err(vec![AdmissionRefusal::Pool {
                    family: Family::Dpmcp,
                    draw: 1,
                    headroom: 0,
                }])
            );
            assert_eq!(admission.draw.pool.get(&Family::Dpmcp), Some(&1));
            assert!(mc.audit().is_empty(), "no verb reached the board");
        }

        // A shared-uplink intent on a board whose bp row reads `free`; nothing is grown or created yet.
        fn fresh_board_with_bp_free(free: i64) -> FakeBackend {
            let mut inv = ref_inventory(16);
            inv.ceilings.insert(Family::Dpbp, Ceiling::Counted(free));
            FakeBackend::new().with_inventory(inv)
        }

        fn observed_children(mc: &FakeBackend) -> BTreeMap<ConstructName, DprcId> {
            mc.observe_containers()
                .unwrap()
                .iter()
                .map(|(&id, cont)| (cont.label.clone(), id))
                .collect()
        }

        /// Each fabric-facing dpni's row as the switch and demux passes resolve it, edge by edge.
        pub(super) fn fabric_pass(
            c: &Compiled,
            mc: &FakeBackend,
        ) -> BTreeMap<ObjectKey, ObjectRef> {
            let children = observed_children(mc);
            let run = Run::new(mc, mc, FakeBackend::DEFAULT_ROOT);
            let cache = LinkPoolCache::new(&run);
            let mut pass = BTreeMap::new();
            for mux in c.plan.objects.iter().filter(|o| {
                matches!(
                    o.attributes(),
                    Attributes::Dpdmux { .. } | Attributes::Dpsw { .. }
                )
            }) {
                for (_, far) in switch_edges(&c.plan, mux.key()) {
                    if let AttachPoint::Object { key, .. } = &far
                        && let Ok(Ok(row)) = resolve_switch_peer(&c.plan, &cache, &children, &far)
                    {
                        pass.insert(key.clone(), row);
                    }
                }
            }
            pass
        }

        /// The same rows re-derived from `match_board` restricted to (dpni, container): every
        /// dpni row of each container holding a fabric end, against the ends planned there.
        pub(super) fn fabric_relation(
            c: &Compiled,
            mc: &FakeBackend,
        ) -> BTreeMap<ObjectKey, ObjectRef> {
            use dpaa2_api::plan::matcher::{
                BoardObject, ConfigFacet, Handle, MatchObject, MatchVerdict, match_board,
            };
            let children = observed_children(mc);
            let ends = fabric_dpnis(&c.plan);
            let mut relation = BTreeMap::new();
            let containers: BTreeSet<&Container> = ends.iter().map(|e| e.container()).collect();
            for container in containers {
                let Some(id) = link_container_id(FakeBackend::DEFAULT_ROOT, container, &children)
                else {
                    continue;
                };
                let board: BTreeSet<BoardObject> = mc
                    .observe_pool(
                        link_observe_scope(FakeBackend::DEFAULT_ROOT, id),
                        Family::Dpni,
                    )
                    .unwrap()
                    .into_iter()
                    .map(|r| BoardObject {
                        family: Family::Dpni,
                        handle: Handle::new(r.object.ordinal()),
                        label: Some(ConstructName::from(r.label.as_str())),
                        container: container.clone(),
                        anchor: BTreeSet::new(),
                        peer: None,
                        config: ConfigFacet::Anchored,
                    })
                    .collect();
                let here: Vec<&&PlannedObject> =
                    ends.iter().filter(|e| e.container() == container).collect();
                let compiled: BTreeSet<MatchObject> = (0u32..)
                    .zip(&here)
                    .map(|(row, end)| MatchObject {
                        family: Family::Dpni,
                        name: end.label().clone(),
                        row,
                        container: container.clone(),
                        anchor: BTreeSet::new(),
                        peer: None,
                        config: ConfigFacet::Anchored,
                        from: None,
                    })
                    .collect();
                let MatchVerdict::Ok(verdict) = match_board(&board, &compiled) else {
                    panic!("pool rows carry one facet, so a lone label never refuses");
                };
                for p in verdict.pairs {
                    let end = here[usize::try_from(p.compiled.row).unwrap()];
                    relation.insert(
                        end.key().clone(),
                        ObjectRef::new(Family::Dpni, p.handle.into_inner()),
                    );
                }
            }
            relation
        }

        /// The dpdmux row `match_board` pairs with `up0` over every root dpdmux row.
        fn demux_relation(mc: &FakeBackend) -> Option<ObjectRef> {
            use dpaa2_api::plan::matcher::{
                BoardObject, ConfigFacet, Handle, MatchObject, MatchVerdict, match_board,
            };
            let board: BTreeSet<BoardObject> = mc
                .observe_pool(None, Family::Dpdmux)
                .unwrap()
                .into_iter()
                .map(|r| BoardObject {
                    family: Family::Dpdmux,
                    handle: Handle::new(r.object.ordinal()),
                    label: Some(ConstructName::from(r.label.as_str())),
                    container: Container::Root,
                    anchor: BTreeSet::new(),
                    peer: None,
                    config: ConfigFacet::Anchored,
                })
                .collect();
            let compiled = BTreeSet::from([MatchObject {
                family: Family::Dpdmux,
                name: ConstructName::from("up0"),
                row: 0,
                container: Container::Root,
                anchor: BTreeSet::new(),
                peer: None,
                config: ConfigFacet::Anchored,
                from: None,
            }]);
            let MatchVerdict::Ok(verdict) = match_board(&board, &compiled) else {
                panic!("a lone up0 row never refuses");
            };
            verdict
                .pairs
                .first()
                .map(|p| ObjectRef::new(Family::Dpdmux, p.handle.into_inner()))
        }

        /// The demux-pass conformance twin (design D6 item 3; matcher-unification; D5 rows
        /// 11, 16): beside a foreign root dpdmux row of lower handle, the pass's present demux
        /// and each consumer dpni it faces equal `match_board`'s verdict restricted to the
        /// family and container, re-derived from the board rows (house rule 6).
        #[test]
        fn demux_pass_resolution_is_the_relation_restricted() {
            let c = compiled_shared();
            let mc = with_consumers(&c);
            converge_pools(
                &c.plan,
                &Run::new(&mc, &mc, FakeBackend::DEFAULT_ROOT),
                disruptive(),
                PoolPass::Grow,
            )
            .expect("root pools");
            let peers = peers(&c, &mc);
            let mc = with_demux(mc, detail_of(&demux_cfg(&c), &peers)).with_pool_object(
                FakeBackend::DEFAULT_ROOT,
                ObservedPoolObject {
                    object: ObjectRef::new(Family::Dpdmux, 1),
                    label: RawLabel::from("other"),
                    plugged: true,
                    drawn: false,
                },
            );

            let fabric = fabric_pass(&c, &mc);
            assert_eq!(fabric.len(), 2, "both consumer dpnis resolve: {fabric:?}");
            assert_eq!(fabric, fabric_relation(&c, &mc));
            let run = Run::new(&mc, &mc, FakeBackend::DEFAULT_ROOT);
            let cache = LinkPoolCache::new(&run);
            let consumers = root_fabric_dpnis(&c.plan);
            assert!(
                !root_fabric_dpnis_pending(&cache, &c.plan, &observed_children(&mc), &consumers)
                    .unwrap(),
                "the root consumer pairs with its plugged row"
            );
            let work =
                plan_demuxes(&c.plan, &Run::new(&mc, &mc, FakeBackend::DEFAULT_ROOT)).unwrap();
            let [
                DemuxWork {
                    verdict: DemuxVerdict::Judged { present, .. },
                    ..
                },
            ] = &work[..]
            else {
                panic!("the lone demux is judged");
            };
            assert_eq!(*present, demux_relation(&mc));
            assert_eq!(*present, Some(DEMUX));
        }

        /// D5 row 16 (design D4; matcher-unification): two root dpdmux rows labelled `up0`
        /// refuse at match naming both rows, whatever their configs, and the pass dispatches
        /// nothing.
        #[test]
        fn duplicate_label_demuxes_refuse_naming_both_rows() {
            let c = compiled_shared();
            let mc = with_consumers(&c);
            converge_pools(
                &c.plan,
                &Run::new(&mc, &mc, FakeBackend::DEFAULT_ROOT),
                disruptive(),
                PoolPass::Grow,
            )
            .expect("root pools");
            let peers = peers(&c, &mc);
            let twin = ObjectRef::new(Family::Dpdmux, 951);
            let mc = with_demux(mc, detail_of(&demux_cfg(&c), &peers))
                .with_pool_object(
                    FakeBackend::DEFAULT_ROOT,
                    ObservedPoolObject {
                        object: twin,
                        label: RawLabel::from("up0"),
                        plugged: true,
                        drawn: false,
                    },
                )
                .with_dpdmux_detail(twin, detail_of(&demux_cfg(&c), &peers));

            let Err(Error::Config(text)) =
                plan_demuxes(&c.plan, &Run::new(&mc, &mc, FakeBackend::DEFAULT_ROOT))
            else {
                panic!("a duplicate label refuses at match");
            };
            assert!(
                text.contains("dpdmux `up0`") && text.contains("dpdmux.950, dpdmux.951"),
                "the refusal names both rows: {text}"
            );
            assert!(
                converge_demuxes(
                    &c.plan,
                    &Run::new(&mc, &mc, FakeBackend::DEFAULT_ROOT),
                    disruptive()
                )
                .is_err()
            );
            assert!(mutations(&mc).is_empty(), "{:?}", mc.audit());
        }

        // Fresh board, consumers unobserved: plan_demuxes previews the demux pending, admission still prices it on the bp row (V-DPDMUX-3 rev 1).
        #[test]
        fn a_fresh_board_prices_the_pending_demux_on_the_bp_row() {
            let c = compiled_shared();
            let mc = fresh_board_with_bp_free(63);
            let work = plan_demuxes(&c.plan, &Run::new(&mc, &mc, FakeBackend::DEFAULT_ROOT))
                .expect("the preview waits, never errs");
            let [
                DemuxWork {
                    verdict: DemuxVerdict::Pending(p),
                    ..
                },
            ] = &work[..]
            else {
                panic!("the verdict authority waits on consumers");
            };
            assert_eq!(
                (p.family, p.waits_on.as_str()),
                (Family::Dpni, "up0"),
                "it waits on the kernel's root downlink dpni"
            );
            let (admission, _drift, _switches) =
                plan_admission(&c.plan, &Run::new(&mc, &mc, FakeBackend::DEFAULT_ROOT)).unwrap();
            let dpbp = admission.draw.pool.get(&Family::Dpbp).copied().unwrap_or(0);
            // Root grow + the demux + the unobserved vpp child's 2 dpbp creates (V-ROLLBACK-1 rev 6).
            assert_eq!(
                admission.draw.global.get(&Family::Dpbp),
                Some(&(dpbp + 1 + 2))
            );
            assert!(mc.audit().is_empty(), "no verb reached the board");
        }

        // The pass-ordering interlock: the demux pass run without its creator passes fails loud, dispatching nothing (bead dpaa2-controlplane-eim).
        #[test]
        fn converging_demuxes_without_the_creator_passes_errs_loud() {
            let c = compiled_shared();
            let mc = FakeBackend::new().with_inventory(ref_inventory(16));
            let err = converge_demuxes(
                &c.plan,
                &Run::new(&mc, &mc, FakeBackend::DEFAULT_ROOT),
                disruptive(),
            )
            .expect_err("a pending row at converge is a creator bug");
            assert_eq!(
                err.to_string(),
                "backend failure: planned peer `up0` (kernel/dpni/1) is not yet created in its container"
            );
            assert!(mc.audit().is_empty(), "no verb reached the board");
        }

        // The bp row at 1 cannot cover the dpbp grow, the demux, and the vpp child's 2 dpbp creates: refused naming the bp row with the summed draw.
        #[test]
        fn an_exhausted_bp_row_refuses_the_fresh_board_demux_with_the_summed_draw() {
            let c = compiled_shared();
            let mc = fresh_board_with_bp_free(1);
            let (admission, _drift, _switches) =
                plan_admission(&c.plan, &Run::new(&mc, &mc, FakeBackend::DEFAULT_ROOT)).unwrap();
            assert_eq!(admission.draw.pool.get(&Family::Dpbp), Some(&1));
            let refused = AdmissionRefusal::GlobalPool {
                family: Family::Dpbp,
                draw: 4,
                headroom: 1,
            };
            assert!(admission.verdict.as_ref().unwrap_err().contains(&refused));
            assert!(mc.audit().is_empty(), "no verb reached the board");
        }

        // A drained bp row leaves no root dpbp grow, so the demux and the vpp child's 2 dpbp creates draw it: the global row still renders, refused.
        #[test]
        fn a_demux_only_bp_draw_renders_its_global_row_refused() {
            let c = compiled_shared();
            let mc = fresh_board_with_bp_free(0);
            let (admission, _drift, _switches) =
                plan_admission(&c.plan, &Run::new(&mc, &mc, FakeBackend::DEFAULT_ROOT)).unwrap();
            assert!(!admission.draw.pool.contains_key(&Family::Dpbp));
            let refused = AdmissionRefusal::GlobalPool {
                family: Family::Dpbp,
                draw: 3,
                headroom: 0,
            };
            assert!(admission.verdict.as_ref().unwrap_err().contains(&refused));
        }

        // Scenario: a fresh board plans companion → create → uplink → downlinks → plug, dispatched in that order.
        #[test]
        fn fresh_board_dispatches_companion_create_uplink_downlinks_then_plug() {
            let c = compiled_shared();
            let mc = with_consumers(&c);
            let peers = peers(&c, &mc);
            assert!(root_dpmcps(&mc).is_empty(), "the root pools are not grown");

            assert_eq!(
                converge_demuxes(
                    &c.plan,
                    &Run::new(&mc, &mc, FakeBackend::DEFAULT_ROOT),
                    disruptive()
                )
                .unwrap(),
                DemuxOutcome::Converged
            );

            let companions = root_dpmcps(&mc);
            assert_eq!(companions.len(), 1, "one companion dpmcp: {companions:?}");
            assert_eq!(companions[0].label.as_str(), "up0");
            let created = mc
                .observe_pool(None, Family::Dpdmux)
                .unwrap()
                .into_iter()
                .find(|r| r.label.as_str() == "up0")
                .expect("the up0 demux is created")
                .object;
            assert!(
                companions[0].object.ordinal() < created.ordinal(),
                "the companion is minted before the demux"
            );
            let mut want = vec![format!("create_dpdmux:{created}")];
            want.extend(
                peers
                    .iter()
                    .map(|(ifx, peer)| format!("connect_demux_port:{created}.{ifx}->{peer}")),
            );
            want.push(format!("plug_dpdmux:{created}"));
            assert_eq!(
                mutations(&mc),
                want,
                "create, uplink (0), downlinks in order, then the plug last"
            );
            assert_eq!(peers[0], (0, ObjectRef::new(Family::Dpmac, 7)));
        }

        /// The 8.3 witness intent's shape: an untenanted `p7` on dpmac.7 shared as `wan`, steered
        /// by the kernel for itself and the `remote` poll-mode tenant.
        fn r1_intent() -> Intent {
            let remote = Tenant {
                name: "remote".into(),
                dataplane: Dataplane::UserspacePoll,
                max_cores: 8,
                isolation: Isolation::Isolated,
                renamed: None,
                priority: None,
            };
            let p7 = Port {
                name: "p7".into(),
                dpmac: DpmacId::new(7),
                rate: 10_000,
                tenant: TenantRef::Kernel,
                mac: None,
                mac_mode: MacMode::default(),
                renamed: None,
            };
            let wan = SharedUplink {
                name: "wan".into(),
                steered_by: KERNEL.into(),
                uplink: "p7".into(),
                consumers: vec![KERNEL.into(), "remote".into()],
                renamed: None,
            };
            Intent {
                tenants: vec![kernel_tenant(16), remote],
                ports: vec![p7],
                shared_uplinks: vec![wan],
                ..Intent::empty()
            }
        }

        /// Runs the apply phases in pipeline order up to the demux pass, asserting each converges.
        fn r1_phases_to_demuxes(intent: &Intent, c: &Compiled, mc: &FakeBackend) {
            let (admission, _drift, _switches) =
                plan_admission(&c.plan, &Run::new(mc, mc, FakeBackend::DEFAULT_ROOT)).unwrap();
            assert!(admission.verdict.is_ok(), "{:?}", admission.verdict);
            let grown = converge_pools(
                &c.plan,
                &Run::new(mc, mc, FakeBackend::DEFAULT_ROOT),
                disruptive(),
                PoolPass::Grow,
            )
            .unwrap();
            assert!(matches!(grown, PoolOutcome::Converged), "{grown:?}");
            let desired = c.desired_topology_root(intent);
            assert_eq!(
                ensure(
                    &desired,
                    &Run::new(mc, mc, FakeBackend::DEFAULT_ROOT),
                    disruptive()
                )
                .unwrap(),
                Outcome::Converged
            );
            assert_eq!(
                converge_containers(
                    &c.plan,
                    &Run::new(mc, mc, FakeBackend::DEFAULT_ROOT),
                    disruptive()
                )
                .unwrap(),
                ContainerOutcome::Converged
            );
            assert_eq!(
                converge_population(
                    &c.plan,
                    &Run::new(mc, mc, FakeBackend::DEFAULT_ROOT),
                    disruptive()
                )
                .unwrap(),
                PopulationOutcome::Converged
            );
            assert_eq!(
                converge_links(
                    &c.plan,
                    &Run::new(mc, mc, FakeBackend::DEFAULT_ROOT),
                    disruptive()
                )
                .unwrap(),
                LinkOutcome::Converged
            );
            assert_eq!(
                converge_switches(
                    &c.plan,
                    &Run::new(mc, mc, FakeBackend::DEFAULT_ROOT),
                    disruptive()
                )
                .unwrap(),
                SwitchOutcome::Converged
            );
        }

        // R1 offline pre-check (dpdmux-typestate design D9): the full shared-uplink intent converges
        // end to end on a fresh fake, the engine creating the kernel downlink dpni, and re-plans nothing.
        #[test]
        fn r1_shared_uplink_intent_converges_end_to_end_on_a_fresh_board() {
            let intent = r1_intent();
            let c = compile(&intent, &ref_inventory(16)).expect("the R1 intent compiles");
            let snapshot = FakeBackend::new().with_inventory(ref_inventory(16));
            let (refused, _drift, _switches) = plan_admission(
                &c.plan,
                &Run::new(&snapshot, &snapshot, FakeBackend::DEFAULT_ROOT),
            )
            .unwrap();
            // Headroom only, the V-ROLLBACK-1 operator staging: draw + 1 free DPL-born rows per pool family.
            let mut mc = FakeBackend::new().with_inventory(ref_inventory(16));
            let mut ordinal = 1000;
            for (&family, &draw) in &refused.draw.pool {
                for _ in 0..=draw {
                    mc = mc.with_pool_object(
                        FakeBackend::DEFAULT_ROOT,
                        ObservedPoolObject {
                            object: ObjectRef::new(family, ordinal),
                            label: RawLabel::from(""),
                            plugged: true,
                            drawn: false,
                        },
                    );
                    ordinal += 1;
                }
            }
            r1_phases_to_demuxes(&intent, &c, &mc);
            let wan = mc.observe_pool(None, Family::Dpni).unwrap();
            assert!(
                wan.iter().any(|r| r.label.as_str() == "wan" && r.plugged),
                "the link pass created and plugged the kernel downlink dpni: {wan:?}"
            );

            let run = Run::new(&mc, &mc, FakeBackend::DEFAULT_ROOT);
            let work = plan_demuxes(&c.plan, &run).expect("every consumer dpni exists");
            let DemuxVerdict::Judged {
                present: None,
                plan: MuxPlan::Steps(steps),
            } = &work[0].verdict
            else {
                panic!("a fresh create is planned");
            };
            let kinds: Vec<&str> = steps
                .iter()
                .map(|s| match s {
                    MuxStep::CreateCompanion { .. } => "companion",
                    MuxStep::CreateDemux { .. } => "create",
                    MuxStep::ConnectUplink { .. } => "uplink",
                    MuxStep::ConnectDownlink { .. } => "downlink",
                    MuxStep::DestroyEndpoint { .. } => "destroy",
                    MuxStep::PlugDemux { .. } => "plug",
                })
                .collect();
            // The pool grow already minted the companion: the root dpmcp census counts the demux's draw (DPDMUX-I6).
            assert_eq!(kinds, ["create", "uplink", "downlink", "downlink", "plug"]);
            assert_eq!(
                converge_demuxes(&c.plan, &run, disruptive()).unwrap(),
                DemuxOutcome::Converged
            );
            let verbs: Vec<String> = mutations(&mc)
                .iter()
                .map(|e| e.split(':').next().unwrap_or_default().to_owned())
                .collect();
            assert_eq!(
                verbs,
                [
                    "create_dpdmux",
                    "connect_demux_port",
                    "connect_demux_port",
                    "connect_demux_port",
                    "plug_dpdmux"
                ]
            );

            let created = mc
                .observe_pool(None, Family::Dpdmux)
                .unwrap()
                .into_iter()
                .find(|r| r.label.as_str() == "wan")
                .expect("the wan demux is created")
                .object;
            // The fake synthesizes no demux or VFIO read-back, so the re-run scripts what the dispatch did.
            let read_back = detail_of(&demux_cfg(&c), &peers(&c, &mc));
            let child = *mc.observe_containers().unwrap().keys().next().unwrap();
            let mc = mc.with_dpdmux_detail(created, read_back).with_bound_dprc(
                child,
                dpaa2_api::families::pool_lifecycle::RawDriver::from("vfio-fsl-mc"),
            );
            let (audit, dpnis) = (mc.audit().len(), mc.created_cfgs().len());
            r1_phases_to_demuxes(&intent, &c, &mc);
            let again =
                plan_demuxes(&c.plan, &Run::new(&mc, &mc, FakeBackend::DEFAULT_ROOT)).unwrap();
            assert!(matches!(
                &again[0].verdict,
                DemuxVerdict::Judged { plan, .. } if plan.is_converged()
            ));
            assert_eq!(
                mc.audit().len(),
                audit,
                "the re-run dispatches nothing: {:?}",
                mc.audit()
            );
            assert_eq!(mc.created_cfgs().len(), dpnis, "no dpni is re-created");
        }

        // Scenario: idempotent re-run — the converged read-back dispatches nothing (house rule 6 fixpoint).
        #[test]
        fn converged_read_back_dispatches_nothing() {
            let c = compiled_shared();
            let mc = with_consumers(&c);
            converge_pools(
                &c.plan,
                &Run::new(&mc, &mc, FakeBackend::DEFAULT_ROOT),
                disruptive(),
                PoolPass::Grow,
            )
            .expect("root pools");
            let peers = peers(&c, &mc);
            let mc = with_demux(mc, detail_of(&demux_cfg(&c), &peers));
            let dpmcps = root_dpmcps(&mc).len();

            let work =
                plan_demuxes(&c.plan, &Run::new(&mc, &mc, FakeBackend::DEFAULT_ROOT)).unwrap();
            assert!(matches!(
                &work[0].verdict,
                DemuxVerdict::Judged { present: Some(DEMUX), plan } if plan.is_converged()
            ));
            assert_eq!(
                pending_demux_creates(&c.plan, &Run::new(&mc, &mc, FakeBackend::DEFAULT_ROOT))
                    .unwrap(),
                0,
                "admission fixpoint"
            );
            assert_eq!(
                converge_demuxes(
                    &c.plan,
                    &Run::new(&mc, &mc, FakeBackend::DEFAULT_ROOT),
                    disruptive()
                )
                .unwrap(),
                DemuxOutcome::Converged
            );
            assert!(mutations(&mc).is_empty(), "{:?}", mc.audit());
            assert_eq!(root_dpmcps(&mc).len(), dpmcps, "no companion minted");
        }

        // Level-triggered plug (DPRC-I2): a converged demux read back unplugged plans and dispatches the plug alone, then re-plans nothing.
        #[test]
        fn an_unplugged_converged_demux_dispatches_the_plug_alone() {
            let c = compiled_shared();
            let mc = with_consumers(&c);
            converge_pools(
                &c.plan,
                &Run::new(&mc, &mc, FakeBackend::DEFAULT_ROOT),
                disruptive(),
                PoolPass::Grow,
            )
            .expect("root pools");
            let peers = peers(&c, &mc);
            let mut unplugged = detail_of(&demux_cfg(&c), &peers);
            unplugged.plugged = Some(false);
            let mc = with_demux(mc, unplugged);

            let work =
                plan_demuxes(&c.plan, &Run::new(&mc, &mc, FakeBackend::DEFAULT_ROOT)).unwrap();
            assert!(matches!(
                &work[0].verdict,
                DemuxVerdict::Judged { plan: MuxPlan::Steps(steps), .. }
                    if steps == &[MuxStep::PlugDemux { container: FakeBackend::DEFAULT_ROOT }]
            ));
            assert_eq!(
                converge_demuxes(
                    &c.plan,
                    &Run::new(&mc, &mc, FakeBackend::DEFAULT_ROOT),
                    disruptive()
                )
                .unwrap(),
                DemuxOutcome::Converged
            );
            assert_eq!(mutations(&mc), vec![format!("plug_dpdmux:{DEMUX}")]);
            let again =
                plan_demuxes(&c.plan, &Run::new(&mc, &mc, FakeBackend::DEFAULT_ROOT)).unwrap();
            assert!(matches!(
                &again[0].verdict,
                DemuxVerdict::Judged { plan, .. } if plan.is_converged()
            ));
        }

        // An undeclared managed-labelled root demux is unbound then destroyed; the declared `up0` stays (DPDMUX-I7 read-back verdict).
        #[test]
        fn prune_tears_down_an_undeclared_demux_unbind_before_destroy() {
            let c = compiled_shared();
            let mc = with_consumers(&c);
            let peers = peers(&c, &mc);
            let ghost = ObjectRef::new(Family::Dpdmux, 951);
            let mc = with_demux(mc, detail_of(&demux_cfg(&c), &peers)).with_pool_object(
                FakeBackend::DEFAULT_ROOT,
                ObservedPoolObject {
                    object: ghost,
                    label: RawLabel::from("ghost"),
                    plugged: true,
                    drawn: false,
                },
            );

            let prune = ConvergeConfig {
                prune: true,
                ..disruptive()
            };
            assert_eq!(
                prune_family(&c.plan, &mc, &mc, prune, Family::Dpdmux, |mc, o| mc
                    .destroy_dpdmux(None, o))
                .unwrap(),
                FamilyPruneOutcome::Pruned {
                    family: Family::Dpdmux,
                    pruned: vec![ghost]
                }
            );
            let audit = mc.audit();
            let at = |entry: &str| audit.iter().position(|e| e == entry);
            let (unbind, destroy) = (at("unbind_current:dpdmux.951"), at("destroy:dpdmux.951"));
            assert!(unbind.is_some() && destroy.is_some(), "{audit:?}");
            assert!(
                unbind < destroy,
                "the kernel unbind precedes the destroy (ADR-0008 §8): {audit:?}"
            );
            let left: Vec<ObjectRef> = mc
                .observe_pool(None, Family::Dpdmux)
                .unwrap()
                .into_iter()
                .map(|r| r.object)
                .collect();
            assert_eq!(left, vec![DEMUX], "the declared demux stays");
        }

        #[test]
        fn demux_prune_without_the_prune_flag_reports_only() {
            let c = compiled_shared();
            let ghost = ObjectRef::new(Family::Dpdmux, 951);
            let mc = FakeBackend::new().with_pool_object(
                FakeBackend::DEFAULT_ROOT,
                ObservedPoolObject {
                    object: ghost,
                    label: RawLabel::from("ghost"),
                    plugged: true,
                    drawn: false,
                },
            );
            let no_prune = ConvergeConfig {
                allow: Class::Disruptive,
                prune: false,
                ..ConvergeConfig::default()
            };
            assert_eq!(
                prune_family(&c.plan, &mc, &mc, no_prune, Family::Dpdmux, |mc, o| mc
                    .destroy_dpdmux(None, o))
                .unwrap(),
                FamilyPruneOutcome::ReportOnly {
                    family: Family::Dpdmux,
                    candidates: vec![ghost]
                }
            );
            assert!(mutations(&mc).is_empty(), "{:?}", mc.audit());
        }

        // DPDMUX-I4: drift refuses typed, never repairs; nothing is dispatched, not even the companion.
        #[test]
        fn immutable_drift_refuses_typed_with_nothing_dispatched() {
            let c = compiled_shared();
            let mc = with_consumers(&c);
            let peers = peers(&c, &mc);
            let drifted = DpdmuxCfg {
                method: Method::CVlan,
                ..demux_cfg(&c)
            };
            let mc = with_demux(mc, detail_of(&drifted, &peers));

            assert_eq!(
                converge_demuxes(
                    &c.plan,
                    &Run::new(&mc, &mc, FakeBackend::DEFAULT_ROOT),
                    disruptive()
                )
                .unwrap(),
                DemuxOutcome::Refused {
                    label: "up0".into(),
                    refusal: MuxRefusal::Drift(Refusal::ImmutableDrift),
                }
            );
            assert!(mutations(&mc).is_empty(), "{:?}", mc.audit());
            assert!(root_dpmcps(&mc).is_empty(), "no companion minted");
        }

        // An unobservable read-back judges nothing: never read as absent, never refused (dpseci-typestate design D9).
        #[test]
        fn unobservable_read_back_judges_nothing() {
            let c = compiled_shared();
            let mc = with_consumers(&c);
            let peers = peers(&c, &mc);
            let mut blind = detail_of(&demux_cfg(&c), &peers);
            blind.method = None;
            let mc = with_demux(mc, blind);

            assert_eq!(
                converge_demuxes(
                    &c.plan,
                    &Run::new(&mc, &mc, FakeBackend::DEFAULT_ROOT),
                    disruptive()
                )
                .unwrap(),
                DemuxOutcome::Unobservable {
                    labels: vec!["up0".into()]
                }
            );
            assert!(mutations(&mc).is_empty(), "{:?}", mc.audit());
            assert!(root_dpmcps(&mc).is_empty(), "no companion minted");
        }

        // ADR-0015 decision 12: the disruptive headline refuses below allow with nothing dispatched.
        #[test]
        fn allow_gate_refuses_below_disruptive_and_changes_nothing() {
            let c = compiled_shared();
            let mc = with_consumers(&c);
            let hitless = ConvergeConfig::default();

            assert_eq!(
                converge_demuxes(
                    &c.plan,
                    &Run::new(&mc, &mc, FakeBackend::DEFAULT_ROOT),
                    hitless
                )
                .unwrap(),
                DemuxOutcome::DisruptionRefused {
                    headline: Class::Disruptive,
                    allowed: Class::Hitless,
                }
            );
            assert!(mutations(&mc).is_empty(), "{:?}", mc.audit());
            assert!(root_dpmcps(&mc).is_empty(), "no companion minted");
        }

        // Scenario: downlink teardown is the endpoint's destruction, through the dpni unbind → destroy path.
        #[test]
        fn a_held_downlink_destroys_its_dpni_through_the_destroy_path() {
            let c = compiled_shared();
            let mc = with_consumers(&c);
            converge_pools(
                &c.plan,
                &Run::new(&mc, &mc, FakeBackend::DEFAULT_ROOT),
                disruptive(),
                PoolPass::Grow,
            )
            .expect("root pools");
            let mut held = peers(&c, &mc);
            held[2].1 = ObjectRef::new(Family::Dpni, 99);
            let mc = with_demux(mc, detail_of(&demux_cfg(&c), &held));

            assert_eq!(
                converge_demuxes(
                    &c.plan,
                    &Run::new(&mc, &mc, FakeBackend::DEFAULT_ROOT),
                    disruptive()
                )
                .unwrap(),
                DemuxOutcome::Converged
            );
            assert_eq!(
                mutations(&mc),
                vec!["unbind:dpni.99".to_owned(), "destroy:dpni.99".to_owned()],
                "unbind precedes destroy (ADR-0008 §8), and no connect this pass"
            );
        }
    }

    /// The standing conformance matrix (bead dpaa2-controlplane-v8n): every derivable intent
    /// shape, `derive.rs` dpni origins (port, link side, attach, wire owner, wire member,
    /// downlink) crossed with tenant placements (root kernel, root restricted-to-kernel, own
    /// child, holder's child), compiles and runs every apply pass in pipeline order on an
    /// unseeded fake staged with pool headroom only, converges refusal-free with each planned
    /// dpni on the board, and re-runs as a fixpoint (house rule 6). A refusal shape refuses
    /// typed, identically on both runs, with no verb dispatched. The perturbed-board runners
    /// `converges_after` and `refuses_after` perturb a converged board between runs, so the
    /// matrix also covers boards where the identity assumption does not hold
    /// (design D6 point 4; matcher-unification).
    ///
    /// Recorded create-without-prune asymmetries (bead dpaa2-controlplane-v8n): the passes
    /// create child dpnis inside declared containers, child demuxes, and same-label surplus
    /// root dpnis, but no prune pass removes a surplus of any of the three, so the matrix
    /// intentionally asserts no prune symmetry for them; it asserts only that a converged
    /// board prunes nothing.
    mod matrix {
        use dpaa2_api::contract::fake::FakeBackend;
        use dpaa2_api::core::model::{DpmacId, LinkType, MacAddr, MacMode, ObjectRef};
        use dpaa2_api::families::pool_lifecycle::RawDriver;
        use dpaa2_api::intent::refuse::{Compiled, compile};
        use dpaa2_api::intent::{
            Crypto, Dataplane, Fabric, Intent, Isolation, Link, Member, Port, SharedUplink,
            Switching, Tenant, TenantRef, kernel_tenant,
        };
        use dpaa2_api::testkit::ref_inventory;

        use super::demuxed::{demux_cfg, detail_of, peers};
        use super::switched::{all_ensure_passes, all_ensure_passes_on};
        use super::*;

        fn tenant(
            name: impl Into<TenantName>,
            dataplane: Dataplane,
            isolation: Isolation,
        ) -> Tenant {
            Tenant {
                name: name.into(),
                dataplane,
                max_cores: 8,
                isolation,
                renamed: None,
                priority: None,
            }
        }

        fn poll(name: impl Into<TenantName>) -> Tenant {
            tenant(name, Dataplane::UserspacePoll, Isolation::Isolated)
        }

        /// A public userspace-poll holder a restricted drawer pools.
        fn holder(name: impl Into<TenantName>) -> Tenant {
            tenant(name, Dataplane::UserspacePoll, Isolation::Public)
        }

        /// A restricted drawer: kernel-netlink in root when it pools the kernel, else
        /// userspace-poll in its holder's child (the dataplane must match the holder).
        fn drawer(name: impl Into<TenantName>, pool: impl Into<TenantName>) -> Tenant {
            let pool = pool.into();
            let dataplane = if pool.is_kernel() {
                Dataplane::KernelNetlink
            } else {
                Dataplane::UserspacePoll
            };
            tenant(name, dataplane, Isolation::Restricted { pool })
        }

        fn port(name: impl Into<ConstructName>, dpmac: u32, owner: impl Into<TenantName>) -> Port {
            Port {
                name: name.into(),
                dpmac: DpmacId::new(dpmac),
                rate: 10_000,
                tenant: TenantRef::from_name(owner.into()),
                mac: None,
                mac_mode: MacMode::Assert,
                renamed: None,
            }
        }

        fn link(
            name: impl Into<ConstructName>,
            a: impl Into<TenantName>,
            b: impl Into<TenantName>,
        ) -> Link {
            Link {
                name: name.into(),
                interface_a: TenantRef::from_name(a.into()),
                interface_b: TenantRef::from_name(b.into()),
                renamed: None,
            }
        }

        fn fabric(
            name: impl Into<ConstructName>,
            switching: Switching,
            by: impl Into<TenantName>,
            members: Vec<Member>,
        ) -> Fabric {
            Fabric {
                name: name.into(),
                switching,
                forwarded_by: by.into(),
                members,
                mac_table_size: (switching == Switching::Hardware).then_some(256),
                renamed: None,
            }
        }

        fn shared(
            name: impl Into<ConstructName>,
            by: impl Into<TenantName>,
            uplink: impl Into<ConstructName>,
            consumers: impl IntoIterator<Item = impl Into<TenantName>>,
        ) -> SharedUplink {
            SharedUplink {
                name: name.into(),
                steered_by: by.into(),
                uplink: uplink.into(),
                consumers: consumers.into_iter().map(Into::into).collect(),
                renamed: None,
            }
        }

        fn t(name: impl Into<TenantName>) -> Member {
            Member::Tenant(name.into())
        }

        fn p(name: impl Into<ConstructName>) -> Member {
            Member::Port(name.into())
        }

        fn f(name: impl Into<ConstructName>) -> Member {
            Member::Fabric(name.into())
        }

        /// The intent corpus, one fixture per shape.
        ///
        /// The collision shapes (design D5 table; matcher-unification): the `WireOwner` row
        /// (row 8; design D5; matcher-unification) converges here as `sw_fabric_owner_two_members`.
        /// The co-located shapes (rows 5, 7, 10, 12; design D5; matcher-unification) refuse at
        /// compile, before this matrix's `compile`, and are pinned by `intent::refuse::compile_tests`: `refuse_co_located_link_holders`,
        /// `refuse_co_located_hw_fabric_attach`, `refuse_co_located_wire_members`,
        /// `refuse_member_co_located_with_forwarder`, `refuse_co_located_downlink_consumers`.
        mod shapes {
            use super::*;

            fn intent(tenants: Vec<Tenant>) -> Intent {
                Intent {
                    tenants,
                    ..Intent::empty()
                }
            }

            /// Port origin, root kernel: the kernel terminates `p7`.
            pub(super) fn port_on_root_kernel() -> Intent {
                Intent {
                    ports: vec![port("p7", 7, KERNEL)],
                    ..intent(vec![])
                }
            }

            /// Port origin, root restricted-to-kernel: the drawer terminates `p7` in root.
            pub(super) fn port_on_root_restricted() -> Intent {
                Intent {
                    ports: vec![port("p7", 7, "sec")],
                    ..intent(vec![kernel_tenant(16), drawer("sec", KERNEL)])
                }
            }

            /// Port origin, own child: an isolated poll tenant terminates `p7`.
            pub(super) fn port_on_own_child() -> Intent {
                Intent {
                    ports: vec![port("p7", 7, "vpp")],
                    ..intent(vec![poll("vpp")])
                }
            }

            /// Port origin, holder's child: the holder and its drawer each terminate a port.
            pub(super) fn port_on_holder_child() -> Intent {
                Intent {
                    ports: vec![port("p7", 7, "pri"), port("p8", 8, "sec")],
                    ..intent(vec![holder("pri"), drawer("sec", "pri")])
                }
            }

            /// Link sides, root kernel to own child.
            pub(super) fn link_root_kernel_to_child() -> Intent {
                Intent {
                    links: vec![link("l0", KERNEL, "vpp")],
                    ..intent(vec![kernel_tenant(16), poll("vpp")])
                }
            }

            /// Link sides, own child to own child.
            pub(super) fn link_child_to_child() -> Intent {
                Intent {
                    links: vec![link("l0", "a", "b")],
                    ..intent(vec![poll("a"), poll("b")])
                }
            }

            /// Link sides, root restricted-to-kernel to own child.
            pub(super) fn link_root_restricted_to_child() -> Intent {
                Intent {
                    links: vec![link("l0", "sec", "vpp")],
                    ..intent(vec![kernel_tenant(16), drawer("sec", KERNEL), poll("vpp")])
                }
            }

            /// Link sides, holder's child to own child.
            pub(super) fn link_holder_child_to_child() -> Intent {
                Intent {
                    links: vec![link("l0", "sec", "vpp")],
                    ..intent(vec![holder("pri"), drawer("sec", "pri"), poll("vpp")])
                }
            }

            /// Attach origin, own child: the V-DPSW-5 hardware fabric over the kernel's `uplink`.
            pub(super) fn attach_own_child() -> Intent {
                let lan = fabric(
                    "lan",
                    Switching::Hardware,
                    KERNEL,
                    vec![p("uplink"), t("edge")],
                );
                Intent {
                    ports: vec![port("uplink", 7, KERNEL)],
                    fabrics: vec![lan],
                    ..intent(vec![poll("edge")])
                }
            }

            /// Attach origin, root kernel, no demux edge: the kernel is a member of its own
            /// hardware fabric (the bead dpaa2-controlplane-6pd class).
            pub(super) fn attach_root_kernel_no_demux() -> Intent {
                let lan = fabric(
                    "lan",
                    Switching::Hardware,
                    KERNEL,
                    vec![p("uplink"), t(KERNEL)],
                );
                Intent {
                    ports: vec![port("uplink", 7, KERNEL)],
                    fabrics: vec![lan],
                    ..intent(vec![])
                }
            }

            /// Attach origin, root restricted-to-kernel, no demux edge.
            pub(super) fn attach_root_restricted_no_demux() -> Intent {
                let lan = fabric(
                    "lan",
                    Switching::Hardware,
                    KERNEL,
                    vec![p("uplink"), t("sec")],
                );
                Intent {
                    ports: vec![port("uplink", 7, KERNEL)],
                    fabrics: vec![lan],
                    ..intent(vec![kernel_tenant(16), drawer("sec", KERNEL)])
                }
            }

            /// Attach origin, holder's child.
            pub(super) fn attach_holder_child() -> Intent {
                let lan = fabric(
                    "lan",
                    Switching::Hardware,
                    KERNEL,
                    vec![p("uplink"), t("sec")],
                );
                Intent {
                    ports: vec![port("uplink", 7, KERNEL)],
                    fabrics: vec![lan],
                    ..intent(vec![holder("pri"), drawer("sec", "pri")])
                }
            }

            /// Software fabric, wire owner in root kernel, one member in its own child.
            pub(super) fn sw_fabric_owner_root_kernel() -> Intent {
                Intent {
                    fabrics: vec![fabric("br", Switching::Software, KERNEL, vec![t("vpp")])],
                    ..intent(vec![kernel_tenant(16), poll("vpp")])
                }
            }

            /// Software fabric, wire owner in root kernel holding one same-label row per member
            /// (D5 row 8; design D2; matcher-unification): the peer rung pairs each row.
            pub(super) fn sw_fabric_owner_two_members() -> Intent {
                Intent {
                    fabrics: vec![fabric(
                        "br",
                        Switching::Software,
                        KERNEL,
                        vec![t("a"), t("b")],
                    )],
                    ..intent(vec![kernel_tenant(16), poll("a"), poll("b")])
                }
            }

            /// Software fabric, wire owner in root restricted-to-kernel.
            pub(super) fn sw_fabric_owner_root_restricted() -> Intent {
                Intent {
                    fabrics: vec![fabric("br", Switching::Software, "sec", vec![t("vpp")])],
                    ..intent(vec![kernel_tenant(16), drawer("sec", KERNEL), poll("vpp")])
                }
            }

            /// Software fabric, wire owner and member each in their own child.
            pub(super) fn sw_fabric_owner_own_child() -> Intent {
                Intent {
                    fabrics: vec![fabric("br", Switching::Software, "vpp", vec![t("a")])],
                    ..intent(vec![poll("vpp"), poll("a")])
                }
            }

            /// Software fabric, wire owner in its own child holding one same-label row per
            /// member (row 8; design D5; matcher-unification): the population pass pairs each.
            pub(super) fn sw_fabric_owner_own_child_two_members() -> Intent {
                Intent {
                    fabrics: vec![fabric(
                        "br",
                        Switching::Software,
                        "vpp",
                        vec![t("a"), t("b")],
                    )],
                    ..intent(vec![poll("vpp"), poll("a"), poll("b")])
                }
            }

            /// Software fabric, wire owner in its holder's child.
            pub(super) fn sw_fabric_owner_holder_child() -> Intent {
                Intent {
                    fabrics: vec![fabric("br", Switching::Software, "sec", vec![t("vpp")])],
                    ..intent(vec![holder("pri"), drawer("sec", "pri"), poll("vpp")])
                }
            }

            /// Software fabric, wire member in root restricted-to-kernel.
            pub(super) fn sw_fabric_member_root_restricted() -> Intent {
                Intent {
                    fabrics: vec![fabric("br", Switching::Software, "vpp", vec![t("sec")])],
                    ..intent(vec![kernel_tenant(16), drawer("sec", KERNEL), poll("vpp")])
                }
            }

            /// Software fabric, wire member in its holder's child.
            pub(super) fn sw_fabric_member_holder_child() -> Intent {
                Intent {
                    fabrics: vec![fabric("br", Switching::Software, KERNEL, vec![t("sec")])],
                    ..intent(vec![kernel_tenant(16), holder("pri"), drawer("sec", "pri")])
                }
            }

            /// Chain: a child-forwarded software fabric lists a hardware fabric, so its forwarder
            /// attaches through the chained interface.
            pub(super) fn chain_sw_lists_hw() -> Intent {
                let lan = fabric("lan", Switching::Hardware, KERNEL, vec![p("uplink")]);
                let br = fabric("br", Switching::Software, "vpp", vec![t("a"), f("lan")]);
                Intent {
                    ports: vec![port("uplink", 7, KERNEL)],
                    fabrics: vec![lan, br],
                    ..intent(vec![poll("vpp"), poll("a")])
                }
            }

            /// Chain: a hardware fabric lists a kernel-forwarded software fabric, so the kernel
            /// attaches in root through the member interface (Attach root, no demux edge).
            pub(super) fn chain_hw_lists_sw() -> Intent {
                let lan = fabric(
                    "lan",
                    Switching::Hardware,
                    KERNEL,
                    vec![p("uplink"), f("br")],
                );
                let br = fabric("br", Switching::Software, KERNEL, vec![t("vpp")]);
                Intent {
                    ports: vec![port("uplink", 7, KERNEL)],
                    fabrics: vec![lan, br],
                    ..intent(vec![poll("vpp")])
                }
            }

            /// Downlink origin, root kernel and own child: the R1 kernel-steered shared uplink.
            pub(super) fn shared_uplink_kernel_steered() -> Intent {
                Intent {
                    ports: vec![port("p7", 7, KERNEL)],
                    shared_uplinks: vec![shared("wan", KERNEL, "p7", [KERNEL, "remote"])],
                    ..intent(vec![poll("remote")])
                }
            }

            /// Downlink origin, root restricted-to-kernel.
            pub(super) fn shared_uplink_root_restricted_consumer() -> Intent {
                Intent {
                    ports: vec![port("p7", 7, KERNEL)],
                    shared_uplinks: vec![shared("wan", KERNEL, "p7", ["sec", "remote"])],
                    ..intent(vec![drawer("sec", KERNEL), poll("remote")])
                }
            }

            /// Downlink origin, holder's child.
            pub(super) fn shared_uplink_holder_child_consumer() -> Intent {
                Intent {
                    ports: vec![port("p7", 7, KERNEL)],
                    shared_uplinks: vec![shared("wan", KERNEL, "p7", ["sec", "remote"])],
                    ..intent(vec![holder("pri"), drawer("sec", "pri"), poll("remote")])
                }
            }

            /// Downlink origin, own children, under a DPDK-claimed demux in the steering child.
            pub(super) fn shared_uplink_child_steered() -> Intent {
                Intent {
                    ports: vec![port("p7", 7, "vpp")],
                    shared_uplinks: vec![shared("wan", "vpp", "p7", ["vpp", "remote"])],
                    ..intent(vec![poll("vpp"), poll("remote")])
                }
            }

            /// Crypto: a dpseci has no executor, so the run refuses before any verb.
            pub(super) fn crypto_refused() -> Intent {
                Intent {
                    crypto: vec![Crypto {
                        tenant: "scratch".into(),
                        flows: 4,
                    }],
                    ..intent(vec![poll("scratch")])
                }
            }
        }

        /// The board the pipeline would compile against, with the kernel completed the same way.
        fn compiled(mut intent: Intent) -> (Intent, Compiled) {
            crate::complete_kernel(&mut intent, 16);
            let c = compile(&intent, &ref_inventory(16)).expect("the shape compiles");
            (intent, c)
        }

        /// An unseeded fake staged with headroom only, the V-ROLLBACK-1 operator staging:
        /// draw + 1 free DPL-born rows per pool family, beside the inventory's DPC-born dpmacs
        /// (the dispatch table's `NoCreate` row, which no pass creates).
        fn with_headroom(c: &Compiled) -> FakeBackend {
            with_headroom_at(c, FakeBackend::DEFAULT_ROOT)
        }

        /// [`with_headroom`] on a board opened at `root`.
        fn with_headroom_at(c: &Compiled, root: DprcId) -> FakeBackend {
            let snapshot = FakeBackend::new().with_inventory(ref_inventory(16));
            let (admission, _drift, _switches) = plan_admission(
                &c.plan,
                &Run::new(&snapshot, &snapshot, FakeBackend::DEFAULT_ROOT),
            )
            .unwrap();
            let mut mc = FakeBackend::new()
                .with_root(root)
                .with_inventory(ref_inventory(16));
            for &id in ref_inventory(16).dpmacs.keys() {
                let last = u8::try_from(id.into_inner()).unwrap();
                mc = mc.with_dpmac(id, LinkType::Phy, MacAddr::new([0x02, 0, 0, 0, 0, last]));
            }
            let mut ordinal = 1000;
            for (&family, &draw) in &admission.draw.pool {
                for _ in 0..=draw {
                    let row = ObservedPoolObject {
                        object: ObjectRef::new(family, ordinal),
                        label: RawLabel::from(""),
                        plugged: true,
                        drawn: false,
                    };
                    mc = mc.with_pool_object(root, row);
                    ordinal += 1;
                }
            }
            mc
        }

        /// The board scope of a planned container: root, or the child dprc carrying its label.
        fn scope_of(mc: &FakeBackend, container: &Container) -> Option<DprcId> {
            let Container::Child(name) = container else {
                return None;
            };
            let found = mc
                .observe_containers()
                .unwrap()
                .into_iter()
                .find_map(|(id, cont)| (cont.label.as_str() == name.as_str()).then_some(id));
            Some(found.unwrap_or_else(|| panic!("no container for {name}")))
        }

        /// Every planned dpni stands on the board in its planned container, by label.
        fn assert_every_dpni_reified(c: &Compiled, mc: &FakeBackend) {
            for o in c
                .plan
                .objects
                .iter()
                .filter(|o| o.key().family == Family::Dpni)
            {
                let scope = scope_of(mc, o.container());
                let rows = mc.observe_pool(scope, Family::Dpni).unwrap();
                assert!(
                    rows.iter().any(|r| r.label.as_str() == o.label().as_str()),
                    "planned {:?} is not on the board: {rows:?}",
                    o.key()
                );
            }
        }

        /// Scripts the board-only read-backs the fake never synthesizes, exactly as the first run
        /// dispatched them: each VFIO-bound child, and each created demux's detail.
        pub(super) fn with_board_only_read_backs(c: &Compiled, mut mc: FakeBackend) -> FakeBackend {
            let audit = mc.audit();
            let ids: Vec<DprcId> = mc.observe_containers().unwrap().keys().copied().collect();
            for id in ids {
                if audit.contains(&format!("vfio_bind:{id}")) {
                    mc = mc.with_bound_dprc(id, RawDriver::from("vfio-fsl-mc"));
                }
            }
            if let Some(demux) = c
                .plan
                .objects
                .iter()
                .find(|o| o.key().family == Family::Dpdmux)
            {
                let created = mc
                    .observe_pool(scope_of(&mc, demux.container()), Family::Dpdmux)
                    .unwrap()
                    .into_iter()
                    .find(|r| r.label.as_str() == demux.label().as_str())
                    .expect("the demux is created")
                    .object;
                let read_back = detail_of(&demux_cfg(c), &peers(c, &mc));
                mc = mc.with_dpdmux_detail(created, read_back);
            }
            mc
        }

        /// The convergence row: refusal-free on run 1, every dpni reified, nothing on run 2.
        fn converges_twice(intent: Intent) {
            let (intent, c) = compiled(intent);
            reify_guard(&c.plan).expect("every construct has an executor");
            let mc = with_headroom(&c);
            all_ensure_passes(&intent, &c, &mc);
            assert_every_dpni_reified(&c, &mc);

            let mc = with_board_only_read_backs(&c, mc);
            let (before, created) = (mc.audit().len(), mc.created_cfgs().len());
            reify_guard(&c.plan).expect("every construct has an executor");
            all_ensure_passes(&intent, &c, &mc);
            assert_eq!(
                mc.audit().len(),
                before,
                "the re-run dispatches nothing: {:?}",
                mc.audit()
            );
            assert_eq!(mc.created_cfgs().len(), created, "no dpni is re-created");
        }

        /// On a board opened at dprc.5, a root demux with its ports, a root link end and a
        /// root-to-child link converge in dprc.5, and the re-run dispatches nothing
        /// (object-mutations task 3.9.3). The fake refuses any act sent to a container it does
        /// not hold, dprc.1 included.
        #[test]
        fn another_root_converges_in_it_and_reruns_clean() {
            let root = DprcId::new(5);
            let mut intent = shapes::shared_uplink_kernel_steered();
            intent.tenants.push(poll("vpp"));
            intent.links.push(link("l0", KERNEL, "vpp"));
            let (intent, c) = compiled(intent);
            let mc = with_headroom_at(&c, root);
            all_ensure_passes_on(&intent, &c, &mc, root);
            assert_every_dpni_reified(&c, &mc);

            let mc = with_board_only_read_backs(&c, mc);
            let before = mc.audit().len();
            all_ensure_passes_on(&intent, &c, &mc, root);
            assert_eq!(
                mc.audit()[before..],
                [] as [String; 0],
                "the re-run dispatches nothing"
            );

            let listed = mc.observe_objects(None).unwrap();
            let lists = |object: ObjectRef| listed.iter().any(|row| row.object == object);
            for family in [Family::Dpdmux, Family::Dpni] {
                assert!(
                    listed.iter().any(|row| row.object.family() == family),
                    "dprc.5 lists no {family}: {listed:?}"
                );
            }
            let children = mc.observe_containers().unwrap();
            assert_eq!(children.len(), 2, "{children:?}");
            for id in children.keys() {
                assert!(*id > root, "{id} is numbered past the root");
                assert!(
                    lists(ObjectRef::new(Family::Dprc, id.into_inner())),
                    "dprc.5 is the parent of {id}"
                );
            }
        }

        /// The refusal row: the same typed refusal on both runs, before any verb.
        fn refuses_twice(intent: Intent) -> ReifyRefusal {
            let (_intent, c) = compiled(intent);
            let mc = with_headroom(&c);
            let first = reify_guard(&c.plan).expect_err("the shape refuses typed");
            let second = reify_guard(&c.plan).expect_err("the shape refuses typed");
            assert_eq!(first, second, "the refusal is identical across runs");
            assert!(mc.audit().is_empty(), "no verb reached the board");
            first
        }

        /// The perturbed convergence row (design D6 point 4; matcher-unification): run 1,
        /// then `perturb` makes a board where the identity assumption does not hold, then run
        /// 2 must converge and dispatch nothing.
        fn converges_after(intent: Intent, perturb: fn(&Compiled, FakeBackend) -> FakeBackend) {
            let (intent, c) = compiled(intent);
            let mc = with_headroom(&c);
            all_ensure_passes(&intent, &c, &mc);
            let mc = perturb(&c, with_board_only_read_backs(&c, mc));
            let before = mc.audit().len();
            all_ensure_passes(&intent, &c, &mc);
            assert_eq!(
                mc.audit()[before..],
                [] as [String; 0],
                "the perturbed re-run dispatches nothing"
            );
        }

        /// The first refusal the apply passes return, in pipeline order.
        fn first_refusal(intent: &Intent, c: &Compiled, mc: &FakeBackend) -> String {
            let cfg = ConvergeConfig {
                allow: Class::Disruptive,
                prune: true,
                ..ConvergeConfig::default()
            };
            let desired = c.desired_topology_root(intent);
            let passes: [&dyn Fn() -> Result<(), ActError>; 8] = [
                &|| {
                    plan_admission(&c.plan, &Run::new(mc, mc, FakeBackend::DEFAULT_ROOT))
                        .map(drop)
                        .map_err(ActError::from)
                },
                &|| {
                    converge_pools(
                        &c.plan,
                        &Run::new(mc, mc, FakeBackend::DEFAULT_ROOT),
                        cfg,
                        PoolPass::Grow,
                    )
                    .map(drop)
                },
                &|| ensure(&desired, &Run::new(mc, mc, FakeBackend::DEFAULT_ROOT), cfg).map(drop),
                &|| {
                    converge_containers(&c.plan, &Run::new(mc, mc, FakeBackend::DEFAULT_ROOT), cfg)
                        .map(drop)
                },
                &|| {
                    converge_population(&c.plan, &Run::new(mc, mc, FakeBackend::DEFAULT_ROOT), cfg)
                        .map(drop)
                },
                &|| {
                    converge_links(&c.plan, &Run::new(mc, mc, FakeBackend::DEFAULT_ROOT), cfg)
                        .map(drop)
                },
                &|| {
                    converge_switches(&c.plan, &Run::new(mc, mc, FakeBackend::DEFAULT_ROOT), cfg)
                        .map(drop)
                },
                &|| {
                    converge_demuxes(&c.plan, &Run::new(mc, mc, FakeBackend::DEFAULT_ROOT), cfg)
                        .map(drop)
                },
            ];
            for pass in passes {
                match pass() {
                    Ok(()) => {}
                    Err(ActError {
                        cause: Error::Config(text),
                        ..
                    }) => return text,
                    Err(other) => panic!("a refusal at match is a config refusal: {other:?}"),
                }
            }
            panic!("no pass refused the perturbed board")
        }

        /// The perturbed refusal row (design D4; matcher-unification): run 1, then `perturb`
        /// leaves an environment-made duplicate, then both re-runs return the same named
        /// refusal and nothing is dispatched after the perturbation.
        fn refuses_after(
            intent: Intent,
            perturb: fn(&Compiled, FakeBackend) -> FakeBackend,
        ) -> String {
            let (intent, c) = compiled(intent);
            let mc = with_headroom(&c);
            all_ensure_passes(&intent, &c, &mc);
            let mc = perturb(&c, with_board_only_read_backs(&c, mc));
            let before = mc.audit().len();
            let first = first_refusal(&intent, &c, &mc);
            assert_eq!(
                first,
                first_refusal(&intent, &c, &mc),
                "one refusal across runs"
            );
            assert_eq!(
                mc.audit()[before..],
                [] as [String; 0],
                "nothing dispatched after the perturbation"
            );
            first
        }

        /// Swaps which forwarder `br` row each member's row is wired to, so the wires disagree
        /// with handle order and only the peer rung pairs them.
        fn swap_br_wires(_c: &Compiled, mc: FakeBackend) -> FakeBackend {
            let scopes =
                std::iter::once(None).chain(mc.observe_containers().unwrap().into_keys().map(Some));
            let rows: Vec<DpniId> = scopes
                .map(|scope| {
                    mc.observe_pool(scope, Family::Dpni)
                        .unwrap()
                        .into_iter()
                        .filter(|r| r.label.as_str() == "br")
                        .map(|r| DpniId::new(r.object.ordinal()))
                        .collect::<Vec<_>>()
                })
                .find(|rows| rows.len() == 2)
                .expect("one container holds the forwarder's two br rows");
            let [low, high] = rows[..] else {
                unreachable!("two rows found");
            };
            let peer = |d| mc.dprc_get_connection(d).unwrap().expect("a wired br row");
            let (low_peer, high_peer) = (peer(low), peer(high));
            for d in [low, high] {
                mc.dprc_disconnect(FakeBackend::DEFAULT_ROOT, d).unwrap();
            }
            mc.dprc_connect(FakeBackend::DEFAULT_ROOT, low, high_peer)
                .unwrap();
            mc.dprc_connect(FakeBackend::DEFAULT_ROOT, high, low_peer)
                .unwrap();
            mc
        }

        fn duplicate_vpp_container(_c: &Compiled, mc: FakeBackend) -> FakeBackend {
            mc.dprc_create(
                FakeBackend::DEFAULT_ROOT,
                Options::DEFAULT,
                &ConstructName::from("vpp"),
            )
            .unwrap();
            mc
        }

        fn duplicate_root_dpsw(c: &Compiled, mc: FakeBackend) -> FakeBackend {
            let dpsw = planned_root_dpsws(&c.plan)[0];
            let cfg = cfg_from_attributes(dpsw.attributes()).unwrap();
            mc.create_dpsw_in(None, &cfg, dpsw.label()).unwrap();
            mc
        }

        fn duplicate_demux(c: &Compiled, mc: FakeBackend) -> FakeBackend {
            let demux = c
                .plan
                .objects
                .iter()
                .find(|o| o.key().family == Family::Dpdmux)
                .expect("a planned demux");
            let scope = scope_of(&mc, demux.container()).unwrap_or(FakeBackend::DEFAULT_ROOT);
            let row = ObservedPoolObject {
                object: ObjectRef::new(Family::Dpdmux, 9_999),
                label: RawLabel::from(demux.label().as_str()),
                plugged: true,
                drawn: false,
            };
            mc.with_pool_object(scope, row)
        }

        macro_rules! converges {
            ($($shape:ident),* $(,)?) => {
                $(
                    #[test]
                    fn $shape() {
                        converges_twice(shapes::$shape());
                    }
                )*
            };
        }

        converges! {
            port_on_root_kernel,
            port_on_root_restricted,
            port_on_own_child,
            port_on_holder_child,
            link_root_kernel_to_child,
            link_child_to_child,
            link_root_restricted_to_child,
            link_holder_child_to_child,
            attach_own_child,
            attach_root_kernel_no_demux,
            attach_root_restricted_no_demux,
            attach_holder_child,
            sw_fabric_owner_root_kernel,
            sw_fabric_owner_two_members,
            sw_fabric_owner_root_restricted,
            sw_fabric_owner_own_child,
            sw_fabric_owner_own_child_two_members,
            sw_fabric_owner_holder_child,
            sw_fabric_member_root_restricted,
            sw_fabric_member_holder_child,
            chain_sw_lists_hw,
            chain_hw_lists_sw,
            shared_uplink_kernel_steered,
            shared_uplink_root_restricted_consumer,
            shared_uplink_holder_child_consumer,
            shared_uplink_child_steered,
        }

        /// Each link end's row as the links pass resolves it, edge by edge.
        fn links_pass_pairing(c: &Compiled, mc: &FakeBackend) -> BTreeMap<ObjectKey, ObjectRef> {
            let children: BTreeMap<ConstructName, DprcId> = mc
                .observe_containers()
                .unwrap()
                .iter()
                .map(|(&id, cont)| (cont.label.clone(), id))
                .collect();
            let run = Run::new(mc, mc, FakeBackend::DEFAULT_ROOT);
            let cache = LinkPoolCache::new(&run);
            let mut pass = BTreeMap::new();
            for (a_key, b_key) in c
                .plan
                .edges
                .iter()
                .filter_map(dpaa2_api::intent::compiled::Edge::link_edge_dpnis)
            {
                let LinkEdgePlan::Wire { a, b } =
                    resolve_link_edge(&cache, &c.plan, a_key, b_key, &children).unwrap()
                else {
                    panic!("both ends resolve on this fixture");
                };
                for (key, slot) in [(a_key, a), (b_key, b)] {
                    if let LinkSlot::Have(end) = slot {
                        pass.insert(
                            key.clone(),
                            ObjectRef::new(Family::Dpni, end.dpni.into_inner()),
                        );
                    }
                }
            }
            pass
        }

        /// The root dpni rows as the relation reads them: label, wire, and the one config facet a
        /// pool row carries (no config read-back).
        fn root_board(mc: &FakeBackend) -> BTreeSet<dpaa2_api::plan::matcher::BoardObject> {
            use dpaa2_api::plan::matcher::{BoardObject, ConfigFacet, Handle};
            mc.observe_pool(None, Family::Dpni)
                .unwrap()
                .into_iter()
                .map(|r| BoardObject {
                    family: Family::Dpni,
                    handle: Handle::new(r.object.ordinal()),
                    label: Some(ConstructName::from(r.label.as_str())),
                    container: Container::Root,
                    anchor: BTreeSet::new(),
                    peer: mc
                        .dprc_get_connection(DpniId::new(r.object.ordinal()))
                        .unwrap()
                        .map(|o| ConstructName::from(o.to_string())),
                    config: ConfigFacet::Anchored,
                })
                .collect()
        }

        /// The links-pass conformance twin (design D6 item 3; matcher-unification): over a root
        /// holding two `br` rows where the higher handle is wired to member `a`, the pass's
        /// pairing of each root end equals `match_board`'s verdict restricted to (dpni, root),
        /// re-derived from the board rows and their wires (house rule 6). A first-label-match
        /// pairing differs on this fixture, so it would fail the twin. Pool rows carry no config
        /// read-back, so the family's rows are interchangeable (D5 row 8) and no refusal arm
        /// applies here.
        #[test]
        fn links_pass_pairing_is_the_relation_restricted() {
            use dpaa2_api::plan::matcher::{ConfigFacet, MatchObject, MatchVerdict, match_board};
            let c = compile(
                &super::switched::two_member_software_fabric_intent(),
                &ref_inventory(16),
            )
            .expect("the software-fabric intent compiles");
            let mc = FakeBackend::new();
            let (label, cfg) = (
                ConstructName::from("br"),
                dpaa2_api::families::dpni::DpniCfg::defaults(),
            );
            let member_row = |tenant: &str| {
                let child = mc
                    .dprc_create(
                        FakeBackend::DEFAULT_ROOT,
                        Options::DEFAULT,
                        &ConstructName::from(tenant),
                    )
                    .unwrap();
                let id = mc.create_dpni_in(child, &cfg, &label).unwrap();
                ObjectRef::new(Family::Dpni, id.into_inner())
            };
            let members = BTreeMap::from([
                (TenantName::from("a"), member_row("a")),
                (TenantName::from("b"), member_row("b")),
            ]);
            let low = mc.create_dpni(&label, &cfg).unwrap();
            let high = mc.create_dpni(&label, &cfg).unwrap();
            let high_ref = ObjectRef::new(Family::Dpni, high.into_inner());
            mc.dprc_connect(
                FakeBackend::DEFAULT_ROOT,
                high,
                members[&TenantName::from("a")],
            )
            .unwrap();
            mc.dprc_connect(
                FakeBackend::DEFAULT_ROOT,
                DpniId::new(members[&TenantName::from("a")].ordinal()),
                high_ref,
            )
            .unwrap();

            let pass = links_pass_pairing(&c, &mc);

            // The relation: match_board over the root dpni rows and the root link ends, each end
            // keyed to the member row its edge wires.
            let key_of = |o: ObjectRef| ConstructName::from(o.to_string());
            let board = root_board(&mc);
            let root_ends: Vec<(ObjectKey, TenantName)> = c
                .plan
                .edges
                .iter()
                .filter_map(dpaa2_api::intent::compiled::Edge::link_edge_dpnis)
                .map(|(a, b)| (a.clone(), b.tenant.clone()))
                .collect();
            let compiled: BTreeSet<MatchObject> = (0u32..)
                .zip(&root_ends)
                .map(|(row, (_, member))| MatchObject {
                    family: Family::Dpni,
                    name: label.clone(),
                    row,
                    container: Container::Root,
                    anchor: BTreeSet::new(),
                    peer: Some(key_of(members[member])),
                    config: ConfigFacet::Anchored,
                    from: None,
                })
                .collect();
            let MatchVerdict::Ok(verdict) = match_board(&board, &compiled) else {
                panic!("interchangeable rows never refuse");
            };
            let relation: BTreeMap<ObjectKey, ObjectRef> = verdict
                .pairs
                .iter()
                .map(|p| {
                    let (key, _) = &root_ends[usize::try_from(p.compiled.row).unwrap()];
                    (
                        key.clone(),
                        ObjectRef::new(Family::Dpni, p.handle.into_inner()),
                    )
                })
                .collect();
            assert!(verdict.created.is_empty() && verdict.removed.is_empty());

            let pass_root: BTreeMap<ObjectKey, ObjectRef> = root_ends
                .iter()
                .map(|(key, _)| (key.clone(), pass[key]))
                .collect();
            assert_eq!(
                pass_root, relation,
                "the pass pairs as the relation does, row for row"
            );
            let first_label: BTreeMap<ObjectKey, ObjectRef> = root_ends
                .iter()
                .map(|(key, _)| (key.clone(), ObjectRef::new(Family::Dpni, low.into_inner())))
                .collect();
            assert_ne!(
                first_label, relation,
                "a first-label-match pairing fails the twin"
            );
        }

        #[test]
        fn crypto_refused() {
            let refusal = refuses_twice(shapes::crypto_refused());
            assert_eq!(refusal.family, Family::Dpseci);
            assert_eq!(refusal.trigger, "crypto-provisioning change");
        }

        // D5 row 8 on a board whose wires disagree with handle order (design D6; matcher-unification).
        #[test]
        fn sw_fabric_owner_two_members_rewired() {
            converges_after(shapes::sw_fabric_owner_two_members(), swap_br_wires);
        }

        // D5 row 8 in the forwarder's own child, wires against handle order (design D6; matcher-unification).
        #[test]
        fn sw_fabric_owner_own_child_two_members_rewired() {
            converges_after(
                shapes::sw_fabric_owner_own_child_two_members(),
                swap_br_wires,
            );
        }

        // D5 row 14: a second container carrying the tenant label (design D4; matcher-unification).
        #[test]
        fn dprc_duplicate() {
            let text = refuses_after(shapes::port_on_own_child(), duplicate_vpp_container);
            assert!(text.contains("dprc `vpp`"), "{text}");
        }

        // D5 row 15: a second root dpsw carrying the fabric label (design D4; matcher-unification).
        #[test]
        fn dpsw_duplicate() {
            let text = refuses_after(shapes::attach_own_child(), duplicate_root_dpsw);
            assert!(text.contains("dpsw `lan`"), "{text}");
        }

        // D5 row 16: a second dpdmux carrying the shared uplink's label (design D4; matcher-unification).
        #[test]
        fn dpdmux_duplicate() {
            let text = refuses_after(shapes::shared_uplink_kernel_steered(), duplicate_demux);
            assert!(text.contains("dpdmux `wan`"), "{text}");
        }
    }
}
