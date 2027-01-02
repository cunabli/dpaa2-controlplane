//! Pins the board-suite V-DPDMUX-4 operand offline (dpdmux-typestate task 8.3, bead
//! dpaa2-controlplane-17y.21): the committed `intent-shared-uplink.toml` the witness sitting
//! runs through `dpaa2ctl` must equal the R1 offline pre-check intent (`r1_intent()` in
//! crates/dpaa2-tools/src/orchestration/passes/mod.rs, the dpdmux-typestate design D9 rule
//! R1), so a drift in the operand fails here instead of on the board mid-sitting. No board is
//! touched — the operand is parsed by the shipped `dpaa2-config` parser, completed exactly as
//! `compile_intent` completes it (`dpaa2_tools::complete_kernel` injects the reserved
//! kernel tenant), and compiled against the reference inventory.

use dpaa2_api::core::family::Family;
use dpaa2_api::core::model::{DpmacId, MacMode};
use dpaa2_api::intent::compiled::Container;
use dpaa2_api::intent::refuse::compile;
use dpaa2_api::intent::{
    Dataplane, Intent, Isolation, KERNEL, Port, SharedUplink, Tenant, TenantRef, kernel_tenant,
};
use dpaa2_api::testkit::ref_inventory;

const CPUS: u32 = 16;

/// The R1 intent, field for field: an untenanted `p7` on dpmac.7 shared as `wan`, steered by
/// the kernel for itself and the `remote` poll-mode tenant.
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
        tenants: vec![kernel_tenant(i64::from(CPUS)), remote],
        ports: vec![p7],
        shared_uplinks: vec![wan],
        ..Intent::empty()
    }
}

#[test]
fn shared_uplink_operand_is_the_r1_intent_and_compiles_one_root_demux() {
    let toml = std::fs::read_to_string(format!(
        "{}/../../models/board/V-DPDMUX-4/intent-shared-uplink.toml",
        env!("CARGO_MANIFEST_DIR")
    ))
    .expect("read the V-DPDMUX-4 operand");
    let mut intent: Intent = dpaa2_config::parse_str(&toml).expect("the operand parses");
    dpaa2_tools::complete_kernel(&mut intent, CPUS);
    assert_eq!(
        intent,
        r1_intent(),
        "the board operand drifted from the R1 offline pre-check intent"
    );

    let c = compile(&intent, &ref_inventory(CPUS)).expect("the operand compiles");
    let demuxes: Vec<_> = c
        .plan
        .objects
        .iter()
        .filter(|o| o.key().family == Family::Dpdmux)
        .collect();
    assert_eq!(demuxes.len(), 1, "one dpdmux for the one shared uplink");
    assert_eq!(
        demuxes[0].container(),
        &Container::Root,
        "the kernel-steered demux lands in the root container"
    );
}
