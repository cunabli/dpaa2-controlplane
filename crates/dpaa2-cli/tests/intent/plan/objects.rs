//! The objects a plan derives and what sized them (nested-cli task 3.2).

use super::{document, intent_file, reference, table};

/// A poll-mode router mixing a 10G and a 25G port, with a crypto block of four flows.
const CRYPTO: &str = "
[tenant.router]
dataplane = \"userspace-poll\"
max_cores = 16

[port.wan0]
dpmac = \"dpmac.7\"
rate = 10000
tenant = \"router\"

[port.wan1]
dpmac = \"dpmac.4\"
rate = 25000
tenant = \"router\"

[[crypto]]
tenant = \"router\"
flows = 4
";

#[test]
fn a_crypto_block_is_a_dpseci_and_a_rate_mix_is_noted() {
    let file = intent_file(CRYPTO);
    let document = document(reference, &file, &[]);
    let dpseci = document["objects"]
        .as_array()
        .unwrap()
        .iter()
        .find(|object| object["family"] == "dpseci")
        .unwrap();
    assert_eq!(dpseci["settings"]["num_queues"], 4);
    assert!(
        document["warnings"]
            .as_array()
            .unwrap()
            .iter()
            .any(|warning| warning["warning"] == "unmeasured_combination"
                && warning["tenant"] == "router"),
        "{document}"
    );
    snapshot!("crypto_table", table(reference, &file, &[]));
}
