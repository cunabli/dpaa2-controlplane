//! A link end held by a foreign peer is refused, never silently rewired (DPRC-I5).

use dpaa2_api::contract::McControl;
use dpaa2_api::contract::fake::FakeBackend;
use dpaa2_api::core::model::{DpniId, ObjectRef};
use dpaa2_api::core::types::ConstructName;
use dpaa2_api::families::dpni::DpniCfg;
use dpaa2_api::families::dprc::Options;
use dpaa2_api::intent::refuse::{Compiled, compile};
use dpaa2_api::intent::{Dataplane, Intent, Isolation, Link, Tenant, TenantRef, kernel_tenant};
use dpaa2_api::plan::Class;
use dpaa2_api::testkit::ref_inventory;
use dpaa2_tools::orchestration::passes::{self, ConvergeConfig};
use dpaa2_tools::orchestration::run::Run;

const LINK: &str = "l0";

// A root↔child link: the kernel end in dprc.1 and an isolated tenant's end in its own child (two
// tenants sharing one container refuse at compile; design D4; matcher-unification).
fn compiled_root_link() -> Compiled {
    let neta = Tenant {
        name: "neta".into(),
        dataplane: Dataplane::UserspacePoll,
        max_cores: 16,
        isolation: Isolation::Isolated,
        renamed: None,
        priority: None,
    };
    let intent = Intent {
        tenants: vec![kernel_tenant(16), neta],
        links: vec![Link {
            name: LINK.into(),
            interface_a: TenantRef::Kernel,
            interface_b: TenantRef::from_name("neta".into()),
            renamed: None,
        }],
        ..Intent::empty()
    };
    compile(&intent, &ref_inventory(16)).expect("the root link intent compiles")
}

// The child end as population leaves it: neta's container observed, its link dpni resident.
fn seed_child_end(mc: &FakeBackend) -> DpniId {
    let child = mc
        .dprc_create(
            FakeBackend::DEFAULT_ROOT,
            Options::DEFAULT,
            &ConstructName::from("neta"),
        )
        .unwrap();
    mc.create_dpni_in(child, &DpniCfg::defaults(), &link_label())
        .unwrap()
}

fn disruptive() -> ConvergeConfig {
    ConvergeConfig {
        allow: Class::Disruptive,
        ..ConvergeConfig::default()
    }
}

fn link_label() -> ConstructName {
    ConstructName::from(LINK)
}

#[test]
fn converge_links_refuses_a_foreign_held_b_end() {
    // converge_links refuses a foreign-held b end rather than silently rewiring it (DPRC-I5).
    let compiled = compiled_root_link();
    let mc = FakeBackend::new();
    let _a = mc.create_dpni(&link_label(), &DpniCfg::defaults()).unwrap();
    let b = seed_child_end(&mc);
    let foreign = mc
        .create_dpni(&ConstructName::from("foreign"), &DpniCfg::defaults())
        .unwrap();
    mc.dprc_connect(
        FakeBackend::DEFAULT_ROOT,
        b,
        ObjectRef::new(dpaa2_api::core::family::Family::Dpni, foreign.into_inner()),
    )
    .unwrap();
    let outcome = passes::converge_links(
        &compiled.plan,
        &Run::new(&mc, &mc, FakeBackend::DEFAULT_ROOT),
        disruptive(),
    )
    .unwrap();
    assert!(
        matches!(outcome, passes::LinkOutcome::RewireRefused { .. }),
        "a foreign-held b end refuses: {outcome:?}"
    );
}
