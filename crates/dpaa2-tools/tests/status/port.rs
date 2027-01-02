//! A value the port detail displays never reaches the plan. No board is touched.

use std::collections::BTreeMap;
use std::time::Duration;

use dpaa2_api::contract::fake::FakeBackend;
use dpaa2_api::core::model::{DesiredPort, DesiredTopology, DpmacId, DpniId, LinkType, MacAddr};
use dpaa2_api::families::dpmac::{CarrierReading, CarrierSource, CounterRead, CounterReadout};
use dpaa2_api::plan::Class;
use dpaa2_tools::orchestration::passes::{self, ConvergeConfig, Outcome};
use dpaa2_tools::orchestration::run::Run;
use dpaa2_tools::{StatusReport, status};

const MAC_7: MacAddr = MacAddr::new([0x02, 0, 0, 0, 0, 0x07]);

fn fast_cfg() -> ConvergeConfig {
    ConvergeConfig {
        deadline: Duration::from_secs(5),
        poll_interval: Duration::ZERO,
        prune: false,
        // Provisioning from an empty board is disruptive; allow it so the detail runs over a
        // converged port (ADR-0015 decision 12).
        allow: Class::Disruptive,
    }
}

/// A converged kernel-regime PHY port on dpmac.7, carrier scripted up on its peer dpni.
fn converged_kernel_port() -> (FakeBackend, DesiredTopology) {
    let backend = FakeBackend::new()
        .with_dpmac(DpmacId::new(7), LinkType::Phy, MAC_7)
        // ensure creates dpni.1 as the peer; script its netdev carrier up (DPNI-I4).
        .with_carrier(CarrierSource::PeerDpni(DpniId::new(1)), true);
    let desired = DesiredTopology::from_ports([DesiredPort::new(DpmacId::new(7), "lan0")]);
    assert_eq!(
        passes::ensure(
            &desired,
            &Run::new(&backend, &backend, FakeBackend::DEFAULT_ROOT),
            fast_cfg()
        )
        .unwrap(),
        Outcome::Converged
    );
    (backend, desired)
}

#[test]
fn displayed_values_never_reach_the_plan() {
    // The repeated-status proof: two status runs with DIFFERENT scripted carrier/counter
    // values both plan zero actions and report converged — the display never reaches the plan.
    let (backend, desired) = converged_kernel_port();

    let observed1 = passes::observe(&backend, &backend).unwrap();
    let report1 = StatusReport::compute(&desired, &observed1);
    assert_eq!(
        report1.plan.transitions,
        [] as [dpaa2_api::plan::Transition; 0]
    );
    assert!(!report1.has_diverged());
    let reading1 = status::port_reading(
        &backend,
        &backend,
        DpmacId::new(7),
        None,
        &observed1,
        &BTreeMap::new(),
    )
    .unwrap();

    // Re-script both displayed surfaces between runs.
    backend.set_carrier(CarrierSource::PeerDpni(DpniId::new(1)), Some(false));
    backend.set_counters(
        DpmacId::new(7),
        CounterReadout::Vocabulary(
            (0..28)
                .map(|i| (format!("row-{i}"), CounterRead::Known(4242)))
                .collect(),
        ),
    );

    let observed2 = passes::observe(&backend, &backend).unwrap();
    let report2 = StatusReport::compute(&desired, &observed2);
    assert_eq!(
        report2.plan.transitions,
        [] as [dpaa2_api::plan::Transition; 0]
    );
    assert!(!report2.has_diverged());
    let reading2 = status::port_reading(
        &backend,
        &backend,
        DpmacId::new(7),
        None,
        &observed2,
        &BTreeMap::new(),
    )
    .unwrap();

    // The display changed across runs, but neither run planned anything.
    assert_eq!(reading1.carrier.unwrap(), CarrierReading::Up);
    assert_eq!(reading2.carrier.unwrap(), CarrierReading::Down);
    assert_ne!(reading1.observation.counters, reading2.observation.counters);
}
