//! Intents the plan refuses before acting, each refusal a coded entry naming its construct
//! (nested-cli task 3.2).

use dpaa2_api::contract::fake::FakeBackend;
use dpaa2_api::core::family::Family;
use dpaa2_api::core::inventory::Ceiling;
use dpaa2_api::testkit::ref_inventory;
use dpaa2_cli::error::exit::Exit;

use super::{REFERENCE, fresh, intent_file, plan_with, reference};

/// The refusal of `intent` on `board`, in both forms: the table text and the JSON entries.
fn refused(board: fn() -> FakeBackend, file: &str) -> (String, Vec<serde_json::Value>) {
    let (code, stdout, stderr) = plan_with(board, "table", file, &[]);
    assert_eq!(code, Exit::Refused, "{stdout}{stderr}");
    assert_eq!(stdout, "");
    let (code, stdout, _) = plan_with(board, "json", file, &[]);
    assert_eq!(code, Exit::Refused);
    let document: serde_json::Value = serde_json::from_str(&stdout).unwrap();
    assert_eq!(document["kind"], "error");
    (stderr, document["errors"].as_array().unwrap().clone())
}

fn objects(entries: &[serde_json::Value]) -> Vec<&str> {
    entries
        .iter()
        .filter_map(|entry| entry["object"].as_str())
        .collect()
}

const TWO_KERNEL_PORTS: &str = "
[port.lan0]
dpmac = \"dpmac.7\"
rate = 10000
tenant = \"kernel\"

[port.lan1]
dpmac = \"dpmac.9\"
rate = 10000
tenant = \"kernel\"
";

#[test]
fn a_port_on_a_reserved_dpmac_is_refused() {
    let file = intent_file("[port.wan0]\ndpmac = \"dpmac.17\"\nrate = 1000\ntenant = \"kernel\"\n");
    let (stderr, entries) = refused(reference, &file);
    assert_eq!(objects(&entries), ["port 'wan0'"]);
    snapshot!("reserved_anchor", stderr);
}

#[test]
fn a_mac_table_above_the_hardware_field_is_refused() {
    let file = intent_file(&format!(
        "{TWO_KERNEL_PORTS}
[fabric.lan]
switching = \"hardware\"
forwarded_by = \"kernel\"
members = [\"lan0\", \"lan1\"]
mac_table_size = 40000
"
    ));
    let (stderr, entries) = refused(reference, &file);
    assert_eq!(objects(&entries), ["fabric 'lan'"]);
    snapshot!("mac_table_overflow", stderr);
}

#[test]
fn a_mac_table_on_a_software_fabric_is_refused() {
    let file = intent_file(
        "[fabric.br]\nswitching = \"software\"\nforwarded_by = \"kernel\"\nmembers = []\nmac_table_size = 256\n",
    );
    let (stderr, entries) = refused(reference, &file);
    assert!(objects(&entries).contains(&"fabric 'br'"), "{stderr}");
    snapshot!("mac_table_on_software_fabric", stderr);
}

#[test]
fn a_hardware_fabric_without_members_is_refused() {
    let file = intent_file(
        "[fabric.lan]\nswitching = \"hardware\"\nforwarded_by = \"kernel\"\nmembers = []\n",
    );
    let (stderr, entries) = refused(reference, &file);
    assert!(objects(&entries).contains(&"fabric 'lan'"), "{stderr}");
    snapshot!("empty_fabric", stderr);
}

const VPP: &str = "
[tenant.vpp]
dataplane = \"userspace-poll\"
max_cores = 16

[port.p7]
dpmac = \"dpmac.7\"
rate = 10000
tenant = \"kernel\"
";

#[test]
fn a_shared_uplink_steered_by_another_than_its_port_owner_is_refused() {
    let file = intent_file(&format!(
        "{VPP}
[shared_uplink.up0]
steered_by = \"vpp\"
uplink = \"p7\"
consumers = [\"kernel\", \"vpp\"]
"
    ));
    let (stderr, entries) = refused(reference, &file);
    assert_eq!(objects(&entries), ["shared uplink 'up0'"]);
    snapshot!("shared_uplink_tenant_mismatch", stderr);
}

#[test]
fn a_shared_uplink_naming_what_is_not_declared_is_refused() {
    let file = intent_file(&format!(
        "{VPP}
[shared_uplink.up0]
steered_by = \"ghost\"
uplink = \"p9\"
consumers = [\"vpp\", \"nobody\", \"vpp\"]

[shared_uplink.up1]
steered_by = \"kernel\"
uplink = \"p8\"
consumers = []
"
    ));
    let (stderr, _) = refused(reference, &file);
    snapshot!("shared_uplink_structure", stderr);
}

/// A board whose dpbp ceiling is observed at zero.
fn no_dpbp() -> FakeBackend {
    let mut inventory = ref_inventory(16);
    inventory.ceilings.insert(
        Family::Dpbp,
        Ceiling::Observed {
            n: 0,
            provenance: "a board with no dpbp".to_owned(),
        },
    );
    fresh(inventory)
}

#[test]
fn an_intent_above_a_ceiling_is_refused_with_the_amounts() {
    let (stderr, entries) = refused(no_dpbp, REFERENCE);
    assert!(objects(&entries).contains(&"dpbp"), "{stderr}");
    assert!(!stderr.contains('{'), "{stderr}");
    snapshot!("infeasible", stderr);
}

#[test]
fn a_shared_uplink_with_more_consumers_than_the_hardware_field_is_refused() {
    // One consumer more than the 16-bit `num_ifs` field holds, all one tenant, so the only
    // other refusal is the repeat.
    let consumers = vec!["\"kernel\""; 65_536].join(", ");
    let file = intent_file(&format!(
        "{VPP}
[shared_uplink.up0]
steered_by = \"kernel\"
uplink = \"p7\"
consumers = [{consumers}]
"
    ));
    let (stderr, entries) = refused(reference, &file);
    let codes: Vec<&str> = entries
        .iter()
        .filter_map(|entry| entry["code"].as_str())
        .collect();
    assert!(codes.contains(&"E0137"), "{stderr}");
    snapshot!("shared_uplink_consumer_overflow", stderr);
    let (_, stdout, _) = plan_with(reference, "json", &file, &[]);
    snapshot!("shared_uplink_consumer_overflow_json", stdout);
}
