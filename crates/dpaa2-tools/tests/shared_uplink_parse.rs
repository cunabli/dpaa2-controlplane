//! A parsed shared-uplink stanza compiles through the shipped pipeline (dpdmux-typestate task 3.3):
//! parse with `dpaa2-config`, complete the reserved kernel with
//! `dpaa2_tools::complete_kernel`, compile against the reference inventory. The kernel
//! cases prove the completion fires on a shared uplink's steering owner and consumers,
//! so the backend-neutral refusals never see an undeclared kernel.

use dpaa2_api::core::family::Family;
use dpaa2_api::intent::refuse::{Compiled, compile};
use dpaa2_api::testkit::ref_inventory;

const CPUS: u32 = 16;

/// Parses, completes and compiles a topology the way `compile_intent` does.
fn compile_toml(toml: &str) -> Compiled {
    let mut intent = dpaa2_config::parse_str(toml).unwrap_or_else(|e| panic!("parse: {e}"));
    dpaa2_tools::complete_kernel(&mut intent, CPUS);
    compile(&intent, &ref_inventory(CPUS)).unwrap_or_else(|e| panic!("compile: {e:?}"))
}

fn dpdmux_count(c: &Compiled) -> usize {
    c.plan
        .objects
        .iter()
        .filter(|o| o.key().family == Family::Dpdmux)
        .count()
}

#[test]
fn a_two_tenant_shared_uplink_parses_and_compiles() {
    let c = compile_toml(
        r#"
        [intent]
        schema = 1

        [tenant.vpp]
        dataplane = "userspace-poll"
        max_cores = 8

        [tenant.app]
        dataplane = "userspace-poll"
        max_cores = 4

        [port.wan0]
        dpmac = "dpmac.7"
        rate = 10000
        tenant = "vpp"

        [shared_uplink.up0]
        steered_by = "vpp"
        uplink = "wan0"
        consumers = ["vpp", "app"]
        "#,
    );
    assert_eq!(dpdmux_count(&c), 1);
}

#[test]
fn an_undeclared_kernel_steering_owner_is_completed() {
    let c = compile_toml(
        r#"
        [intent]
        schema = 1

        [tenant.vpp]
        dataplane = "userspace-poll"
        max_cores = 8

        [port.wan0]
        dpmac = "dpmac.7"
        rate = 10000

        [shared_uplink.up0]
        steered_by = "kernel"
        uplink = "wan0"
        consumers = ["vpp"]
        "#,
    );
    assert_eq!(dpdmux_count(&c), 1);
}

#[test]
fn an_undeclared_kernel_consumer_is_completed() {
    // No port names the kernel, so only the consumer position triggers the completion.
    let c = compile_toml(
        r#"
        [intent]
        schema = 1

        [tenant.vpp]
        dataplane = "userspace-poll"
        max_cores = 8

        [port.wan0]
        dpmac = "dpmac.7"
        rate = 10000
        tenant = "vpp"

        [shared_uplink.up0]
        steered_by = "vpp"
        uplink = "wan0"
        consumers = ["kernel", "vpp"]
        "#,
    );
    assert_eq!(dpdmux_count(&c), 1);
}
