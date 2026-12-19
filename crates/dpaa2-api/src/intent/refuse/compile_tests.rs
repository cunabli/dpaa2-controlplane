//! `compile` against the smallest intent that triggers each refusal variant
//! (one per variant, asserting the *complete* set — the model's scenario-twin
//! style), and one positive test per companion rule (design
//! D3/D4/D5/D6a; 2026-09-06-intent-layer). The
//! reference-board intent is the oracle for the poll-mode draws (ADR-0013 §7,
//! `models/intent/scenarios/reference.qnt`).

use std::collections::{BTreeMap, BTreeSet};

use super::{Compiled, Referrer, Refusal, Warning, compile};
use crate::core::family::Family;
use crate::core::inventory::{Availability, Ceiling, Inventory};
use crate::core::model::{
    DpmacId, DpniId, LinkType, MacAddr, ObservedDpmac, ObservedDpni, ObservedTopology,
};
use crate::core::types::TenantName;
use crate::families::dpdmux::{SteeringOwner, operable};
use crate::families::dpmac::{MacRelation, judge_mac_relation_observed};
use crate::families::dpseci::{DpseciCfg, DpseciOpt, OptionMask};
use crate::intent::compiled::{AttachPoint, Attributes, Container, ProvenanceKey, ProvenanceNode};
use crate::intent::{
    Crypto, Dataplane, Extra, Fabric, Intent, Isolation, Link, Member, Port, SharedUplink,
    Switching, Tenant, TenantRef, kernel_tenant,
};
use crate::plan::reconcile::reconcile;
// The reference-board inventory is single-sourced in the testkit seam
// (`crate::testkit`); both this unit-test suite and the `compile_props`
// integration suite build it from there (ADR-0013 §7).
use crate::testkit::{offer, ref_inventory};

// ---- builders ----

/// The reference board inventory at the reference online-CPU count (16).
fn ref_inv() -> Inventory {
    ref_inventory(16)
}

fn tenant(name: &str, dp: Dataplane, cores: i64, iso: Isolation) -> Tenant {
    Tenant {
        name: name.into(),
        dataplane: dp,
        max_cores: cores,
        isolation: iso,
        renamed: None,
        priority: None,
    }
}

/// A restricted tenant pooling `pool` — the `Isolation::Restricted` payload
/// carries the holder name (2026-09-08-vocabulary-v2 D1).
fn restricted(pool: &str) -> Isolation {
    Isolation::Restricted { pool: pool.into() }
}

fn poll(name: &str) -> Tenant {
    tenant(name, Dataplane::UserspacePoll, 16, Isolation::Isolated)
}
fn knl(name: &str) -> Tenant {
    tenant(name, Dataplane::KernelNetlink, 16, Isolation::Isolated)
}
fn port(name: &str, dpmac: u32, rate: i64, tenant: &str) -> Port {
    Port {
        name: name.into(),
        dpmac: DpmacId::new(dpmac),
        rate,
        tenant: TenantRef::from_name(tenant.into()),
        mac: None,
        mac_mode: crate::core::model::MacMode::Assert,
        renamed: None,
    }
}
fn link(name: &str, a: &str, b: &str) -> Link {
    Link {
        name: name.into(),
        interface_a: TenantRef::from_name(a.into()),
        interface_b: TenantRef::from_name(b.into()),
        renamed: None,
    }
}

fn err(intent: &Intent, inv: &Inventory) -> BTreeSet<Refusal> {
    compile(intent, inv).expect_err("intent must be refused")
}
fn ok(intent: &Intent, inv: &Inventory) -> Compiled {
    compile(intent, inv).expect("intent must compile")
}

// ---- plan accessors ----

fn count_fam(c: &Compiled, tenant: &str, family: Family) -> usize {
    c.plan
        .objects
        .iter()
        .filter(|o| o.key().tenant.as_str() == tenant && o.key().family == family)
        .count()
}
fn attributes_of(c: &Compiled, tenant: &str, family: Family, ordinal: u32) -> Attributes {
    c.plan
        .objects
        .iter()
        .find(|o| {
            o.key().tenant.as_str() == tenant
                && o.key().family == family
                && o.key().ordinal == ordinal
        })
        .map(|o| o.attributes().clone())
        .expect("object present")
}
fn container_of(c: &Compiled, tenant: &str, family: Family, ordinal: u32) -> Container {
    c.plan
        .objects
        .iter()
        .find(|o| {
            o.key().tenant.as_str() == tenant
                && o.key().family == family
                && o.key().ordinal == ordinal
        })
        .map(|o| o.container().clone())
        .expect("object present")
}
fn provenance<'a>(
    c: &'a Compiled,
    tenant: &str,
    rule: &str,
    construct: &str,
) -> &'a ProvenanceNode {
    c.plan
        .provenance
        .iter()
        .find(|(k, _)| {
            k.tenant.as_str() == tenant
                && k.rule.as_str() == rule
                && k.construct.as_str() == construct
        })
        .map(|(_, v)| v)
        .expect("provenance node present")
}

// ======================================================================
// one test per Refusal variant (23) — the smallest triggering intent
// ======================================================================

#[test]
fn refuse_tenant_absent() {
    let intent = Intent {
        ports: vec![port("wan0", 7, 10_000, "ghost")],
        ..Intent::empty()
    };
    assert_eq!(
        err(&intent, &ref_inv()),
        BTreeSet::from([Refusal::TenantAbsent {
            referrer: Referrer::Port("wan0".into()),
            tenant: "ghost".into(),
        }])
    );
}

#[test]
fn kernel_forwarded_fabric_resolves_without_a_declared_kernel() {
    // A hardware fabric forwarded by the reserved kernel, with tenant-only members
    // and no kernel-owned port, resolves at compile: the forwarder names the
    // kernel, a resolving referent never declared (design D1, 2026-09-06-intent-layer;
    // mirroring
    // parse's `resolves`). Materialisation is owned elsewhere, so the empty
    // refusal set is the whole answer — in particular no `TenantAbsent` for the
    // forwarder.
    let intent = Intent {
        tenants: vec![knl("a")],
        fabrics: vec![Fabric {
            name: "hw".into(),
            switching: Switching::Hardware,
            forwarded_by: "kernel".into(),
            members: vec![Member::Tenant("a".into())],
            mac_table_size: None,
            renamed: None,
        }],
        ..Intent::empty()
    };
    assert_eq!(compile(&intent, &ref_inv()).err(), None);
}

#[test]
fn kernel_crypto_allocation_resolves() {
    // A crypto allocation whose tenant is the reserved kernel, with no kernel port,
    // resolves as the fabric forwarder does (design D1, 2026-09-06-intent-layer): the
    // reserved kernel is a resolving referent without being declared, so the
    // complete refusal set is empty and carries no `TenantAbsent`.
    let intent = Intent {
        crypto: vec![Crypto {
            tenant: "kernel".into(),
            flows: 4,
        }],
        ..Intent::empty()
    };
    assert_eq!(compile(&intent, &ref_inv()).err(), None);
}

#[test]
fn refuse_member_unresolved() {
    let intent = Intent {
        tenants: vec![knl("sw")],
        fabrics: vec![Fabric {
            name: "f".into(),
            switching: Switching::Software,
            forwarded_by: "sw".into(),
            members: vec![Member::Tenant("ghost".into())],
            mac_table_size: None,
            renamed: None,
        }],
        ..Intent::empty()
    };
    assert_eq!(
        err(&intent, &ref_inv()),
        BTreeSet::from([Refusal::MemberUnresolved {
            fabric: "f".into(),
            member: Member::Tenant("ghost".into()),
        }])
    );
}

#[test]
fn refuse_self_member() {
    let intent = Intent {
        tenants: vec![knl("sw")],
        fabrics: vec![Fabric {
            name: "f".into(),
            switching: Switching::Software,
            forwarded_by: "sw".into(),
            members: vec![Member::Tenant("sw".into())],
            mac_table_size: None,
            renamed: None,
        }],
        ..Intent::empty()
    };
    assert_eq!(
        err(&intent, &ref_inv()),
        BTreeSet::from([Refusal::SelfMember {
            fabric: "f".into(),
            member: Member::Tenant("sw".into()),
        }])
    );
}

// ---- co-located same-construct rows (design D4; matcher-unification) ----
//
// Holder `h` is public; `a` and `b` pool it, so all three land in `Child(h)`.
// Each test names its identity-key table row (design D5; matcher-unification).

fn pooled(extra: &[Tenant]) -> Vec<Tenant> {
    let mut v = vec![
        kernel_tenant(16),
        tenant("h", Dataplane::UserspacePoll, 16, Isolation::Public),
        tenant("a", Dataplane::UserspacePoll, 16, restricted("h")),
        tenant("b", Dataplane::UserspacePoll, 16, restricted("h")),
    ];
    v.extend_from_slice(extra);
    v
}

fn fabric(key: &str, switching: Switching, forwarded_by: &str, members: &[&str]) -> Fabric {
    Fabric {
        name: key.into(),
        switching,
        forwarded_by: forwarded_by.into(),
        members: members
            .iter()
            .map(|m| Member::Tenant((*m).into()))
            .collect(),
        mac_table_size: None,
        renamed: None,
    }
}

fn uplink_consumed_by(consumers: &[&str]) -> Intent {
    Intent {
        tenants: pooled(&[]),
        ports: vec![port("p7", 7, 10_000, "kernel")],
        shared_uplinks: vec![SharedUplink {
            name: "up0".into(),
            steered_by: "kernel".into(),
            uplink: "p7".into(),
            consumers: consumers.iter().map(|c| (*c).into()).collect(),
            renamed: None,
        }],
        ..Intent::empty()
    }
}

fn co_located(key: &str, tenants: &[&str]) -> BTreeSet<Refusal> {
    BTreeSet::from([Refusal::CoLocatedConstruct {
        construct: key.into(),
        tenants: tenants.iter().map(|t| (*t).into()).collect(),
    }])
}

/// Row 4: the single-tenant self-link refuses as `LinkSelfLoop` alone.
#[test]
fn self_link_refuses_as_self_loop_alone() {
    let intent = Intent {
        tenants: pooled(&[]),
        links: vec![link("wire", "a", "a")],
        ..Intent::empty()
    };
    assert_eq!(
        err(&intent, &ref_inv()),
        BTreeSet::from([Refusal::LinkSelfLoop {
            link: "wire".into()
        }])
    );
}

/// Row 5: a link between a holder and its drawer refuses.
#[test]
fn refuse_co_located_link_holders() {
    let intent = Intent {
        tenants: pooled(&[]),
        links: vec![link("wire", "h", "a")],
        ..Intent::empty()
    };
    assert_eq!(err(&intent, &ref_inv()), co_located("wire", &["a", "h"]));
}

/// Row 6: one tenant attaching a hardware fabric from a shared container compiles.
#[test]
fn hw_fabric_attach_alone_compiles() {
    let intent = Intent {
        tenants: pooled(&[]),
        fabrics: vec![fabric("lan", Switching::Hardware, "kernel", &["a"])],
        ..Intent::empty()
    };
    ok(&intent, &ref_inv());
}

/// Row 7: two pooled tenants attaching one hardware fabric refuse.
#[test]
fn refuse_co_located_hw_fabric_attach() {
    let intent = Intent {
        tenants: pooled(&[]),
        fabrics: vec![fabric("lan", Switching::Hardware, "kernel", &["a", "b"])],
        ..Intent::empty()
    };
    assert_eq!(err(&intent, &ref_inv()), co_located("lan", &["a", "b"]));
}

/// Row 8: the forwarder's one wire-owner row per member compiles.
#[test]
fn forwarder_wire_owner_multiplicity_compiles() {
    let intent = Intent {
        tenants: vec![poll("fw"), poll("m1"), poll("m2")],
        fabrics: vec![fabric("br", Switching::Software, "fw", &["m1", "m2"])],
        ..Intent::empty()
    };
    let c = ok(&intent, &ref_inv());
    assert_eq!(count_fam(&c, "fw", Family::Dpni), 2);
}

/// Row 10: two pooled members of one software fabric refuse.
#[test]
fn refuse_co_located_wire_members() {
    let intent = Intent {
        tenants: pooled(&[poll("fw")]),
        fabrics: vec![fabric("br", Switching::Software, "fw", &["a", "b"])],
        ..Intent::empty()
    };
    assert_eq!(err(&intent, &ref_inv()), co_located("br", &["a", "b"]));
}

/// Row 10, second form: a member pooled into its own forwarder's container refuses.
#[test]
fn refuse_member_co_located_with_forwarder() {
    let intent = Intent {
        tenants: pooled(&[]),
        fabrics: vec![fabric("br", Switching::Software, "h", &["a"])],
        ..Intent::empty()
    };
    assert_eq!(err(&intent, &ref_inv()), co_located("br", &["a", "h"]));
}

/// Row 11: one consumer of a shared uplink in a shared container compiles.
#[test]
fn downlink_consumer_alone_compiles() {
    ok(&uplink_consumed_by(&["a"]), &ref_inv());
}

/// Row 12: two pooled consumers of one shared uplink refuse.
#[test]
fn refuse_co_located_downlink_consumers() {
    assert_eq!(
        err(&uplink_consumed_by(&["a", "b"]), &ref_inv()),
        co_located("up0", &["a", "b"])
    );
}

#[test]
fn refuse_unanchored() {
    let intent = Intent {
        tenants: vec![knl("t")],
        ports: vec![port("wan0", 99, 10_000, "t")],
        ..Intent::empty()
    };
    assert_eq!(
        err(&intent, &ref_inv()),
        BTreeSet::from([Refusal::Unanchored {
            port: "wan0".into(),
            dpmac: DpmacId::new(99),
        }])
    );
}

#[test]
fn refuse_reserved() {
    let intent = Intent {
        tenants: vec![knl("t")],
        ports: vec![port("wan0", 17, 1_000, "t")],
        ..Intent::empty()
    };
    assert_eq!(
        err(&intent, &ref_inv()),
        BTreeSet::from([Refusal::Reserved {
            port: "wan0".into(),
            dpmac: DpmacId::new(17),
            why: "it carries dpni.0, the board's management interface".to_owned(),
        }])
    );
}

#[test]
fn refuse_foreign() {
    let mut inv = ref_inv();
    inv.dpmacs
        .extend([offer(11, 25_000, Availability::Foreign("dpl".to_owned()))]);
    let intent = Intent {
        tenants: vec![knl("t")],
        ports: vec![port("wan0", 11, 25_000, "t")],
        ..Intent::empty()
    };
    assert_eq!(
        err(&intent, &inv),
        BTreeSet::from([Refusal::Foreign {
            port: "wan0".into(),
            dpmac: DpmacId::new(11),
            owner: "dpl".to_owned(),
        }])
    );
}

#[test]
fn refuse_double_claimed() {
    let intent = Intent {
        tenants: vec![knl("t")],
        ports: vec![port("wan0", 7, 10_000, "t"), port("wan1", 7, 10_000, "t")],
        ..Intent::empty()
    };
    assert_eq!(
        err(&intent, &ref_inv()),
        BTreeSet::from([Refusal::DoubleClaimed {
            dpmac: DpmacId::new(7),
            constructs: vec!["wan0".into(), "wan1".into()],
        }])
    );
}

#[test]
fn refuse_over_rate() {
    let intent = Intent {
        tenants: vec![knl("t")],
        ports: vec![port("wan0", 7, 25_000, "t")],
        ..Intent::empty()
    };
    assert_eq!(
        err(&intent, &ref_inv()),
        BTreeSet::from([Refusal::OverRate {
            port: "wan0".into(),
            rate: 25_000,
            max_rate: 10_000,
        }])
    );
}

#[test]
fn refuse_fabric_not_kernel_forwarded() {
    // A forwarder-owned member port keeps the fabric non-empty so EmptyFabric stays silent (`main.qnt` `fabricNotKernelForwardedTest` twin).
    let intent = Intent {
        tenants: vec![knl("sw")],
        ports: vec![port("p", 7, 10_000, "sw")],
        fabrics: vec![Fabric {
            name: "f".into(),
            switching: Switching::Hardware,
            forwarded_by: "sw".into(),
            members: vec![Member::Port("p".into())],
            mac_table_size: None,
            renamed: None,
        }],
        ..Intent::empty()
    };
    assert_eq!(
        err(&intent, &ref_inv()),
        BTreeSet::from([Refusal::FabricNotKernelForwarded {
            fabric: "f".into(),
            forwarded_by: "sw".into(),
        }])
    );
}

#[test]
fn refuse_port_tenant_mismatch() {
    let intent = Intent {
        tenants: vec![kernel_tenant(16), knl("other")],
        ports: vec![port("p", 7, 10_000, "other")],
        fabrics: vec![Fabric {
            name: "f".into(),
            switching: Switching::Hardware,
            forwarded_by: "kernel".into(),
            members: vec![Member::Port("p".into())],
            mac_table_size: None,
            renamed: None,
        }],
        ..Intent::empty()
    };
    assert_eq!(
        err(&intent, &ref_inv()),
        BTreeSet::from([Refusal::PortTenantMismatch {
            fabric: "f".into(),
            port: "p".into(),
            tenant: "other".into(),
        }])
    );
}

#[test]
fn refuse_unsupported_edge() {
    // Each fabric carries a member port so EmptyFabric stays silent (`main.qnt` `unsupportedEdgeTest` twin).
    let intent = Intent {
        tenants: vec![kernel_tenant(16)],
        ports: vec![
            port("p8", 8, 10_000, "kernel"),
            port("p9", 9, 10_000, "kernel"),
        ],
        fabrics: vec![
            Fabric {
                name: "f1".into(),
                switching: Switching::Hardware,
                forwarded_by: "kernel".into(),
                members: vec![Member::Fabric("f2".into()), Member::Port("p9".into())],
                mac_table_size: None,
                renamed: None,
            },
            Fabric {
                name: "f2".into(),
                switching: Switching::Hardware,
                forwarded_by: "kernel".into(),
                members: vec![Member::Port("p8".into())],
                mac_table_size: None,
                renamed: None,
            },
        ],
        ..Intent::empty()
    };
    assert_eq!(
        err(&intent, &ref_inv()),
        BTreeSet::from([Refusal::UnsupportedEdge {
            fabric: "f1".into(),
            member: "f2".into(),
        }])
    );
}

#[test]
fn refuse_empty_fabric() {
    // A kernel-forwarded Hardware fabric with no members derives zero dpsw interfaces;
    // the MC's num_ifs is 1–65535, so the 0-port switch is refused (`refuse.qnt` `emptyFabricRefusals`).
    let intent = Intent {
        tenants: vec![kernel_tenant(16)],
        fabrics: vec![Fabric {
            name: "esw".into(),
            switching: Switching::Hardware,
            forwarded_by: "kernel".into(),
            members: vec![],
            mac_table_size: None,
            renamed: None,
        }],
        ..Intent::empty()
    };
    assert_eq!(
        err(&intent, &ref_inv()),
        BTreeSet::from([Refusal::EmptyFabric {
            fabric: "esw".into(),
        }])
    );
}

#[test]
fn refuse_vpp_steered_domain() {
    // A Hardware fabric a UserspacePoll (VPP) tenant forwards is refused by the regime rule (dpsw-typestate design D4; DPSW-I6): only the kernel drives a dpsw.
    // Empty members also co-fire EmptyFabric, so only the FabricNotKernelForwarded membership is asserted, not the whole Refused set.
    let intent = Intent {
        tenants: vec![poll("vpp")],
        fabrics: vec![Fabric {
            name: "vsw".into(),
            switching: Switching::Hardware,
            forwarded_by: "vpp".into(),
            members: vec![],
            mac_table_size: None,
            renamed: None,
        }],
        ..Intent::empty()
    };
    assert!(
        err(&intent, &ref_inv()).contains(&Refusal::FabricNotKernelForwarded {
            fabric: "vsw".into(),
            forwarded_by: "vpp".into(),
        })
    );
}

#[test]
fn refuse_unknown_rate_class() {
    let mut inv = ref_inv();
    inv.dpmacs.extend([offer(12, 100_000, Availability::Free)]);
    let intent = Intent {
        tenants: vec![poll("t")],
        ports: vec![port("wan0", 12, 40_000, "t")],
        ..Intent::empty()
    };
    assert_eq!(
        err(&intent, &inv),
        BTreeSet::from([Refusal::UnknownRateClass {
            tenant: "t".into(),
            rates: vec![40_000],
        }])
    );
}

#[test]
fn refuse_core_budget_exceeded() {
    let intent = Intent {
        tenants: vec![tenant(
            "t",
            Dataplane::UserspacePoll,
            1,
            Isolation::Isolated,
        )],
        ports: vec![port("wan0", 7, 10_000, "t")],
        ..Intent::empty()
    };
    assert_eq!(
        err(&intent, &ref_inv()),
        BTreeSet::from([Refusal::CoreBudgetExceeded {
            tenant: "t".into(),
            t: 3,
            max_cores: 1,
        }])
    );
}

#[test]
fn refuse_queue_envelope_exceeded() {
    // Seven free 25G dpmacs the poll tenant anchors: T = 1 + 7·5 = 36 queues past the 32 envelope, max_cores 36 clears the budget (bead guu.4a).
    let mut inv = ref_inv();
    for id in [20, 21, 22, 23] {
        let (d, o) = offer(id, 25_000, Availability::Free);
        inv.dpmacs.insert(d, o);
    }
    let intent = Intent {
        tenants: vec![tenant(
            "t",
            Dataplane::UserspacePoll,
            36,
            Isolation::Isolated,
        )],
        ports: vec![
            port("q1", 4, 25_000, "t"),
            port("q2", 5, 25_000, "t"),
            port("q3", 6, 25_000, "t"),
            port("q4", 20, 25_000, "t"),
            port("q5", 21, 25_000, "t"),
            port("q6", 22, 25_000, "t"),
            port("q7", 23, 25_000, "t"),
        ],
        ..Intent::empty()
    };
    assert_eq!(
        err(&intent, &inv),
        BTreeSet::from([Refusal::QueueEnvelopeExceeded {
            tenant: "t".into(),
            num_queues: 36,
            hi: 32,
        }])
    );
}

#[test]
fn refuse_queue_envelope_exceeded_kernel() {
    // A kernel-netlink tenant derives num_queues = cpus; 40 online CPUs exceed the 32 envelope (bead guu.4a).
    let intent = Intent {
        tenants: vec![knl("t")],
        ..Intent::empty()
    };
    assert_eq!(
        err(&intent, &ref_inventory(40)),
        BTreeSet::from([Refusal::QueueEnvelopeExceeded {
            tenant: "t".into(),
            num_queues: 40,
            hi: 32,
        }])
    );
}

#[test]
fn refuse_extra_not_companion() {
    let mut extras = BTreeSet::new();
    extras.insert(Extra {
        tenant: "t".into(),
        family: Family::Dpni,
        count: 1,
    });
    let intent = Intent {
        tenants: vec![knl("t")],
        extras,
        ..Intent::empty()
    };
    assert_eq!(
        err(&intent, &ref_inv()),
        BTreeSet::from([Refusal::ExtraNotCompanion {
            tenant: "t".into(),
            family: Family::Dpni,
        }])
    );
}

#[test]
fn refuse_extra_not_positive() {
    let mut extras = BTreeSet::new();
    extras.insert(Extra {
        tenant: "t".into(),
        family: Family::Dpio,
        count: 0,
    });
    let intent = Intent {
        tenants: vec![knl("t")],
        extras,
        ..Intent::empty()
    };
    assert_eq!(
        err(&intent, &ref_inv()),
        BTreeSet::from([Refusal::ExtraNotPositive {
            tenant: "t".into(),
            family: Family::Dpio,
            count: 0,
        }])
    );
}

#[test]
fn refuse_crypto_flows_not_positive() {
    let intent = Intent {
        tenants: vec![knl("t")],
        crypto: vec![Crypto {
            tenant: "t".into(),
            flows: 0,
        }],
        ..Intent::empty()
    };
    assert_eq!(
        err(&intent, &ref_inv()),
        BTreeSet::from([Refusal::CryptoFlowsNotPositive {
            tenant: "t".into(),
            ordinal: 1,
            flows: 0,
        }])
    );
}

#[test]
fn refuse_crypto_flows_over_device() {
    let intent = Intent {
        tenants: vec![knl("t")],
        crypto: vec![Crypto {
            tenant: "t".into(),
            flows: 17,
        }],
        ..Intent::empty()
    };
    assert_eq!(
        err(&intent, &ref_inv()),
        BTreeSet::from([Refusal::CryptoFlowsOverDevice {
            tenant: "t".into(),
            ordinal: 1,
            flows: 17,
            max_flows: 16,
        }])
    );
}

#[test]
fn refuse_infeasible() {
    let mut inv = ref_inv();
    inv.ceilings.insert(
        Family::Dpni,
        Ceiling::Observed {
            n: 0,
            provenance: "a static dpni bracket of 0".to_owned(),
        },
    );
    let intent = Intent {
        tenants: vec![knl("t")],
        ports: vec![port("wan0", 7, 10_000, "t")],
        ..Intent::empty()
    };
    assert_eq!(
        err(&intent, &inv),
        BTreeSet::from([Refusal::Infeasible {
            family: Family::Dpni,
            needed: 1,
            available: 0,
        }])
    );
}

#[test]
fn refuse_unpriced_dataplane() {
    let intent = Intent {
        tenants: vec![tenant(
            "t",
            Dataplane::UserspaceEvent,
            16,
            Isolation::Isolated,
        )],
        ..Intent::empty()
    };
    assert_eq!(
        err(&intent, &ref_inv()),
        BTreeSet::from([Refusal::UnpricedDataplane {
            tenant: "t".into(),
            dataplane: Dataplane::UserspaceEvent,
        }])
    );
}

#[test]
fn refuse_holder_not_public() {
    let intent = Intent {
        tenants: vec![
            tenant("t", Dataplane::KernelNetlink, 16, restricted("h")),
            knl("h"), // Isolated, not Public
        ],
        ..Intent::empty()
    };
    assert_eq!(
        err(&intent, &ref_inv()),
        BTreeSet::from([Refusal::HolderNotPublic {
            tenant: "t".into(),
            holder: "h".into(),
        }])
    );
}

#[test]
fn refuse_pool_chain() {
    // t -> h, and h itself pools g (h is Restricted): h is not Public, so t's
    // holder is both not-public and pooled — HolderNotPublic and PoolChain
    // co-fire. h itself pools the Public g cleanly, so h is not refused.
    let intent = Intent {
        tenants: vec![
            tenant("g", Dataplane::KernelNetlink, 16, Isolation::Public),
            tenant("h", Dataplane::KernelNetlink, 16, restricted("g")),
            tenant("t", Dataplane::KernelNetlink, 16, restricted("h")),
        ],
        ..Intent::empty()
    };
    assert_eq!(
        err(&intent, &ref_inv()),
        BTreeSet::from([
            Refusal::HolderNotPublic {
                tenant: "t".into(),
                holder: "h".into(),
            },
            Refusal::PoolChain {
                tenant: "t".into(),
                holder: "h".into(),
            },
        ])
    );
}

/// Spec scenario "A port named `pool` cannot collide in refusal rendering"
/// (2026-09-08-vocabulary-v2 D3, PASS3-F13): an operator legally declares a port named
/// `pool` and a restricted tenant whose holder is undeclared. The missing-holder
/// refusal identifies the drawing tenant through [`Referrer::Pool`] — a typed
/// site, not a `ConstructName` carrying the literal `"pool"` — so it is
/// distinguishable from anything referring to the port. Before 2026-09-08-vocabulary-v2 D3 both rendered a
/// `construct: "pool"` and collided.
#[test]
fn port_named_pool_does_not_collide_with_pool_referrer() {
    let intent = Intent {
        tenants: vec![
            kernel_tenant(16),
            tenant("t", Dataplane::KernelNetlink, 16, restricted("ghost")),
        ],
        // A perfectly legal port an operator named `pool`, owned by the kernel.
        ports: vec![port("pool", 7, 10_000, "kernel")],
        ..Intent::empty()
    };
    // The only refusal is the missing pool holder, keyed by the DRAWING tenant `t`
    // via the typed referrer — never a construct string that a port could match.
    assert_eq!(
        err(&intent, &ref_inv()),
        BTreeSet::from([Refusal::TenantAbsent {
            referrer: Referrer::Pool("t".into()),
            tenant: "ghost".into(),
        }])
    );
}

// ---- 2026-09-08-vocabulary-v2 D4: the three programmatic-parity refusals ----

/// Spec scenario "A programmatic self-loop link is refused" (2026-09-08-vocabulary-v2 D4): an
/// `Intent` built in Rust (never parsed) with a link whose two ends name the same
/// tenant is refused `LinkSelfLoop`, and the refused compile hands out no plan.
#[test]
fn programmatic_self_loop_link_is_refused() {
    let intent = Intent {
        tenants: vec![kernel_tenant(16)],
        links: vec![link("wire", "kernel", "kernel")],
        ..Intent::empty()
    };
    // `compile` returns the refusal set (Err), so derivation's plan is never
    // handed out; the self-loop is named.
    assert_eq!(
        err(&intent, &ref_inv()),
        BTreeSet::from([Refusal::LinkSelfLoop {
            link: "wire".into()
        }])
    );
}

/// Spec scenario "A programmatic kernel declaration is refused" (2026-09-08-vocabulary-v2 D4):
/// an `Intent` built in Rust declaring a tenant named `kernel` of a NON-reserved
/// shape is refused `KernelDeclared`. The reserved `kernel_tenant` is exempt — it
/// is materialised, not declared — so the many intents carrying it still compile.
#[test]
fn programmatic_kernel_declaration_is_refused() {
    let intent = Intent {
        tenants: vec![tenant(
            "kernel",
            Dataplane::UserspacePoll,
            8,
            Isolation::Isolated,
        )],
        ..Intent::empty()
    };
    assert_eq!(
        err(&intent, &ref_inv()),
        BTreeSet::from([Refusal::KernelDeclared])
    );
}

/// Spec scenario "A programmatic rename double-claim is refused" (2026-09-08-vocabulary-v2 D4):
/// an `Intent` built in Rust whose port `e0` renames from a currently-declared,
/// not-itself-renamed port `wan0` is refused `RenameDoubleClaim` naming both.
#[test]
fn programmatic_rename_double_claim_is_refused() {
    let mk = |name: &str, dpmac: u32, from: Option<&str>| Port {
        name: name.into(),
        dpmac: DpmacId::new(dpmac),
        rate: 10_000,
        tenant: TenantRef::from_name("router".into()),
        mac: None,
        mac_mode: crate::core::model::MacMode::Assert,
        renamed: from.map(Into::into),
    };
    let intent = Intent {
        tenants: vec![poll("router")],
        ports: vec![mk("e0", 7, Some("wan0")), mk("wan0", 8, None)],
        ..Intent::empty()
    };
    assert_eq!(
        err(&intent, &ref_inv()),
        BTreeSet::from([Refusal::RenameDoubleClaim {
            construct: "e0".into(),
            from: "wan0".into(),
        }])
    );
}

/// One shared uplink `up0` over the kernel-owned port `p7` (dpmac.7), steered by
/// `steered_by` and feeding `consumers` (`main.qnt` `sharedUplinkIntent`).
fn shared_uplink_intent(steered_by: impl Into<TenantName>, consumers: Vec<TenantName>) -> Intent {
    Intent {
        tenants: vec![kernel_tenant(16), poll("vpp")],
        ports: vec![port("p7", 7, 10_000, "kernel")],
        shared_uplinks: vec![SharedUplink {
            name: "up0".into(),
            steered_by: steered_by.into(),
            uplink: "p7".into(),
            consumers,
            renamed: None,
        }],
        ..Intent::empty()
    }
}

/// The structural shared-uplink refusals (design D5 (dpdmux-typestate); `main.qnt`
/// `sharedUplinkRefusalsTest`): an undeclared steering tenant, uplink port, or
/// consumer, an empty consumer list, a consumer listed twice (refused once, naming
/// it), and an uplink port also claimed by a fabric — each the complete set.
#[test]
fn refuse_shared_uplink_structure() {
    // The kernel-owned uplink also mismatches the ghost steering tenant, as a fabric
    // member port co-fires `PortTenantMismatch` with an absent forwarder.
    let ghost_steer = shared_uplink_intent("ghost", vec!["vpp".into()]);
    assert_eq!(
        err(&ghost_steer, &ref_inv()),
        BTreeSet::from([
            Refusal::SteeringTenantUnresolved {
                shared_uplink: "up0".into(),
                tenant: "ghost".into(),
            },
            Refusal::UplinkTenantMismatch {
                shared_uplink: "up0".into(),
                port: "p7".into(),
                tenant: "kernel".into(),
                steered_by: "ghost".into(),
            },
        ])
    );
    let ghost_consumer = shared_uplink_intent("kernel", vec!["vpp".into(), "ghost".into()]);
    assert_eq!(
        err(&ghost_consumer, &ref_inv()),
        BTreeSet::from([Refusal::ConsumerUnresolved {
            shared_uplink: "up0".into(),
            tenant: "ghost".into(),
        }])
    );
    let mut ghost_uplink = shared_uplink_intent("kernel", vec!["kernel".into(), "vpp".into()]);
    ghost_uplink.ports.clear();
    assert_eq!(
        err(&ghost_uplink, &ref_inv()),
        BTreeSet::from([Refusal::UplinkUnresolved {
            shared_uplink: "up0".into(),
            port: "p7".into(),
        }])
    );
    let empty = shared_uplink_intent("kernel", vec![]);
    assert_eq!(
        err(&empty, &ref_inv()),
        BTreeSet::from([Refusal::EmptySharedUplink {
            shared_uplink: "up0".into(),
        }])
    );
    let dup = shared_uplink_intent("kernel", vec!["vpp".into(), "kernel".into(), "vpp".into()]);
    assert_eq!(
        err(&dup, &ref_inv()),
        BTreeSet::from([Refusal::DuplicateConsumer {
            shared_uplink: "up0".into(),
            tenant: "vpp".into(),
        }])
    );
    let mut doubled = shared_uplink_intent("kernel", vec!["kernel".into(), "vpp".into()]);
    doubled.fabrics = vec![Fabric {
        name: "lan".into(),
        switching: Switching::Hardware,
        forwarded_by: "kernel".into(),
        members: vec![Member::Port("p7".into())],
        mac_table_size: None,
        renamed: None,
    }];
    assert!(err(&doubled, &ref_inv()).contains(&Refusal::DoubleClaimed {
        dpmac: DpmacId::new(7),
        constructs: vec!["lan".into(), "up0".into()],
    }));
}

/// The steering tenant is resolved against the declared tenants only: unlike a fabric
/// forwarder, an undeclared reserved kernel is not exempt (`refuse.qnt` rule 16).
#[test]
fn refuse_shared_uplink_steered_by_undeclared_kernel() {
    let mut intent = shared_uplink_intent("kernel", vec!["vpp".into()]);
    intent.tenants = vec![poll("vpp")];
    intent.ports = vec![port("p7", 7, 10_000, "vpp")];
    assert_eq!(
        err(&intent, &ref_inv()),
        BTreeSet::from([
            Refusal::SteeringTenantUnresolved {
                shared_uplink: "up0".into(),
                tenant: "kernel".into(),
            },
            Refusal::UplinkTenantMismatch {
                shared_uplink: "up0".into(),
                port: "p7".into(),
                tenant: "vpp".into(),
                steered_by: "kernel".into(),
            },
        ])
    );
}

/// An uplink port owned by another tenant than the steering one refuses, the fabric
/// `PortTenantMismatch` law (design D5 (dpdmux-typestate); `main.qnt`
/// `sharedUplinkRulesRefusalsTest`).
#[test]
fn refuse_shared_uplink_tenant_mismatch() {
    let intent = shared_uplink_intent("vpp", vec!["kernel".into(), "vpp".into()]);
    assert_eq!(
        err(&intent, &ref_inv()),
        BTreeSet::from([Refusal::UplinkTenantMismatch {
            shared_uplink: "up0".into(),
            port: "p7".into(),
            tenant: "kernel".into(),
            steered_by: "vpp".into(),
        }])
    );
}

/// 65536 consumers drive `num_ifs` past its 16-bit field envelope: compile refuses
/// naming the count and the bound, never reaching dispatch (design D5 (dpdmux-typestate)).
/// The synthetic consumers are undeclared, so `ConsumerUnresolved` co-fires per name.
#[test]
fn refuse_shared_uplink_consumer_overflow() {
    let consumers: Vec<TenantName> = (0..65_536).map(|i| format!("c{i}").into()).collect();
    let refusals = err(&shared_uplink_intent("kernel", consumers), &ref_inv());
    assert!(refusals.contains(&Refusal::ConsumerOverflow {
        shared_uplink: "up0".into(),
        num_ifs: 65_536,
        bound: 65_535,
    }));
}

/// A DPDK-steered shared uplink compiles: the matrix is full, so no owner the
/// vocabulary can spell is refused, and the derived method is one the owner operates
/// (DPDMUX-I1). Its convergence face stays typed unwitnessed (dpdmux-typestate design D2).
#[test]
fn dpdk_steered_shared_uplink_compiles() {
    let mut intent = shared_uplink_intent("vpp", vec!["kernel".into(), "vpp".into()]);
    intent.ports = vec![port("p7", 7, 10_000, "vpp")];
    let c = ok(&intent, &ref_inv());
    let Attributes::Dpdmux { cfg } = attributes_of(&c, "vpp", Family::Dpdmux, 1) else {
        panic!("a dpdmux");
    };
    assert!(operable(SteeringOwner::DpdkFlow, cfg.method));
}

/// A downlink dpni never routes through the inherit-from-dpmac default (DPMAC-I2 scope, ADR-0001 C2):
/// the compiled topology carries no port for the uplink or the downlinks, so a
/// converged board whose downlinks show MC-assigned MACs plans no set-mac, asserts no
/// mismatch, and the uplink dpmac has no dpni peer to judge.
#[test]
fn downlink_mac_absent_plans_no_mutation() {
    let intent = shared_uplink_intent("kernel", vec!["kernel".into(), "vpp".into()]);
    let c = ok(&intent, &ref_inv());
    let desired = c.desired_topology_root(&intent);
    assert_eq!(desired.ports(), []);
    assert_eq!(c.desired_topology(&intent).ports(), []);

    let burned_in = MacAddr::new([0x00, 0x04, 0x9f, 0x00, 0x00, 0x07]);
    let downlink = |id: u32, last: u8| ObservedDpni {
        id: DpniId::new(id),
        label: Some("up0".into()),
        connected_to: None,
        mac: Some(MacAddr::new([0x00, 0x00, 0x00, 0x00, 0x01, last])),
        netdev: None,
        attributes: BTreeMap::new(),
        cfg_observation: None,
    };
    let observed = ObservedTopology {
        dpnis: vec![downlink(1, 1), downlink(2, 2)],
        dpmacs: vec![ObservedDpmac {
            id: DpmacId::new(7),
            link_type: LinkType::Phy,
            mac: Some(burned_in),
        }],
    };
    let plan = reconcile(&desired, &observed);
    assert_eq!(plan.transitions, []);
    assert_eq!(plan.assertions, []);
    assert_eq!(plan.drift, []);
    let peer_mac = observed
        .dpni_connected_to(DpmacId::new(7))
        .and_then(|d| d.mac);
    assert_eq!(
        judge_mac_relation_observed(peer_mac, burned_in, None),
        MacRelation::Pending
    );
}

#[test]
fn refuse_pool_dataplane_mismatch() {
    let intent = Intent {
        tenants: vec![tenant(
            "t",
            Dataplane::UserspacePoll,
            16,
            restricted("kernel"),
        )],
        ..Intent::empty()
    };
    assert_eq!(
        err(&intent, &ref_inv()),
        BTreeSet::from([Refusal::PoolDataplaneMismatch {
            tenant: "t".into(),
            drawer: Dataplane::UserspacePoll,
            holder: Dataplane::KernelNetlink,
        }])
    );
}

// ======================================================================
// one positive test per companion rule (design D3/D4/D6a; 2026-09-06-intent-layer)
// ======================================================================

/// The reference board intent: poll-mode per-thread draws and dpcon per polled
/// queue (ADR-0012; `dpcon.md` DPCON-I1; reference.qnt `referencePlanShapeTest`).
fn reference_intent() -> Intent {
    Intent {
        tenants: vec![kernel_tenant(16), poll("router")],
        ports: vec![
            port("wan0", 7, 10_000, "router"),
            port("wan1", 9, 10_000, "router"),
        ],
        ..Intent::empty()
    }
}

#[test]
fn pollmode_per_thread_draws_and_dpcon_per_polled_queue() {
    let c = ok(&reference_intent(), &ref_inv());
    // T = 1 + 2 + 2 = 5, visibly unmeasured.
    let t = provenance(&c, "router", "T", "");
    assert_eq!(t.value, 5);
    assert_eq!(t.mark, crate::intent::compiled::Measurement::Unmeasured);
    assert_eq!(count_fam(&c, "router", Family::Dpni), 2);
    assert_eq!(
        attributes_of(&c, "router", Family::Dpni, 1),
        Attributes::Dpni {
            cfg: crate::intent::derive::dpni_cfg(Dataplane::UserspacePoll, 5)
        }
    );
    assert_eq!(count_fam(&c, "router", Family::Dpio), 10); // 2·T
    assert_eq!(count_fam(&c, "router", Family::Dpbp), 2);
    assert_eq!(count_fam(&c, "router", Family::Dpmcp), 1);
    assert_eq!(count_fam(&c, "router", Family::Dpcon), 10); // dpnis·T
}

#[test]
fn dpni_option_profile_follows_the_binding_consumer() {
    // dpni-typestate design D3: two tenants differing only in dataplane, same construct
    // (a physical port) — poll consumer's dpni gets the PMD mask, kernel-netlink the kernel.
    use crate::families::dpni::Profile;
    let intent = Intent {
        tenants: vec![kernel_tenant(16), poll("app")],
        ports: vec![
            port("k7", 7, 10_000, "kernel"),
            port("a9", 9, 10_000, "app"),
        ],
        ..Intent::empty()
    };
    let c = ok(&intent, &ref_inv());
    let Attributes::Dpni { cfg: kernel_cfg } = attributes_of(&c, "kernel", Family::Dpni, 1) else {
        panic!("kernel dpni")
    };
    assert_eq!(kernel_cfg.options, Profile::Kernel.mask());
    let Attributes::Dpni { cfg: app_cfg } = attributes_of(&c, "app", Family::Dpni, 1) else {
        panic!("app dpni")
    };
    assert_eq!(app_cfg.options, Profile::Pmd.mask());
}

#[test]
fn dpni_cfg_overlays_num_queues_and_custom_cg() {
    // dpni-typestate design D3 / `dpni.qnt` `dpniCfg`: a poll consumer at 5 queues overlays
    // num_queues=5, num_cgs=5+8=13 under CUSTOM_CG at PMD's 16 TCs; a kernel one takes the count at 1 TC, default num_cgs.
    use crate::families::dpni::DpniOpt;
    let pmd = crate::intent::derive::dpni_cfg(Dataplane::UserspacePoll, 5);
    assert_eq!(pmd.num_queues.get(), 5);
    assert_eq!(pmd.num_cgs.get(), 13);
    assert_eq!(pmd.num_tcs.get(), 16);
    assert!(pmd.options.contains(DpniOpt::CustomCg));

    let knl = crate::intent::derive::dpni_cfg(Dataplane::KernelNetlink, 16);
    assert_eq!(knl.num_queues.get(), 16);
    assert_eq!(knl.num_tcs.get(), 1);
    assert_eq!(knl.num_cgs.get(), 0);
}

#[test]
fn dpni_options_provenance_node_carries_the_profile_anchor() {
    // dpni-typestate design D3: the dry-run plan carries a dpni-options node whose value
    // is the flag + escape count of the derived mask and whose anchor names the profile.
    let c = ok(&reference_intent(), &ref_inv());
    let opts = provenance(&c, "router", "dpni-options", "");
    assert_eq!(opts.value, 6); // 5 PMD flags + PfdrInPeb
    assert!(opts.anchor.contains("PMD profile"), "{}", opts.anchor);
    let kopts = provenance(&c, "kernel", "dpni-options", "");
    assert_eq!(kopts.value, 1); // HAS_KEY_MASKING only
    assert!(kopts.anchor.contains("kernel profile"), "{}", kopts.anchor);
}

#[test]
fn undeclared_reserved_kernel_full_percpu_draw_in_root() {
    // A link names the kernel without declaring it: it is materialised in Root
    // with the full per-CPU dpio draw (design D6a).
    let intent = Intent {
        tenants: vec![poll("app")],
        links: vec![link("up", "app", "kernel")],
        ..Intent::empty()
    };
    let c = ok(&intent, &ref_inv());
    assert_eq!(count_fam(&c, "kernel", Family::Dpio), 16); // one per online CPU
    assert_eq!(container_of(&c, "kernel", Family::Dpio, 1), Container::Root);
    // the reserved kernel lives in Root itself — it derives no child dprc.
    assert_eq!(count_fam(&c, "kernel", Family::Dprc), 0);
    assert_eq!(provenance(&c, "kernel", "cpus", "").value, 16);
}

#[test]
fn kernel_terminated_port_folds_the_probe_draw_into_the_pool() {
    // dpaa2-eth's per-port probe draw folds into the pool (pool-objects design D9, task 3.7):
    // on 16 cpus dpmcp 17+1=18, dpbp 1+1=2, dpcon 16+16=32; dpio stays 16 (per-CPU seats,
    // pool-objects design D4). The dpmcp node lists the "ports" input.
    let intent = Intent {
        tenants: vec![kernel_tenant(16)],
        ports: vec![port("lan0", 4, 25_000, "kernel")],
        ..Intent::empty()
    };
    let c = ok(&intent, &ref_inv());
    assert_eq!(count_fam(&c, "kernel", Family::Dpmcp), 18);
    assert_eq!(count_fam(&c, "kernel", Family::Dpbp), 2);
    assert_eq!(count_fam(&c, "kernel", Family::Dpcon), 32);
    assert_eq!(count_fam(&c, "kernel", Family::Dpio), 16);
    let dpmcp = provenance(&c, "kernel", "dpmcp", "");
    assert_eq!(dpmcp.request, 18);
    assert!(
        dpmcp.inputs.iter().any(|k| k.rule.as_str() == "ports"),
        "dpmcp node carries the ports input: {:?}",
        dpmcp.inputs
    );
}

#[test]
fn kernel_netlink_namespace_child_resident_draws_dpio_zero() {
    // A declared kernel-netlink namespace with a wire to the kernel: child-
    // resident, so zero extra dpio, but its dpni still runs `cpus` queues and
    // prices `cpus` dpcons (design D6a; the vwire scenario).
    let intent = Intent {
        tenants: vec![knl("ns")],
        links: vec![link("veth", "ns", "kernel")],
        ..Intent::empty()
    };
    let c = ok(&intent, &ref_inv());
    assert_eq!(count_fam(&c, "ns", Family::Dpio), 0); // child-resident
    assert_eq!(count_fam(&c, "ns", Family::Dpni), 1);
    assert_eq!(
        attributes_of(&c, "ns", Family::Dpni, 1),
        // cpus transmit queues, kernel profile
        Attributes::Dpni {
            cfg: crate::intent::derive::dpni_cfg(Dataplane::KernelNetlink, 16)
        }
    );
    assert_eq!(count_fam(&c, "ns", Family::Dpcon), 16); // dpnis·cpus
    // a namespace is isolated: its own kernel-bound child dprc.
    assert_eq!(count_fam(&c, "ns", Family::Dprc), 1);
    assert_eq!(
        container_of(&c, "ns", Family::Dpni, 1),
        Container::Child("ns".into())
    );
}

#[test]
fn dpseci_per_crypto_block_sized_by_its_own_flows() {
    let intent = Intent {
        tenants: vec![knl("sec")],
        crypto: vec![
            Crypto {
                tenant: "sec".into(),
                flows: 4,
            },
            Crypto {
                tenant: "sec".into(),
                flows: 8,
            },
        ],
        ..Intent::empty()
    };
    let c = ok(&intent, &ref_inv());
    assert_eq!(count_fam(&c, "sec", Family::Dpseci), 2);
    // Each block derives its full create cfg: num_queues = flows, priorities all-2,
    // options HAS_CG only (dpseci-typestate design D3/D4).
    assert_eq!(
        attributes_of(&c, "sec", Family::Dpseci, 1),
        Attributes::Dpseci {
            cfg: DpseciCfg::new(
                OptionMask::empty().with_flag(DpseciOpt::HasCg),
                4,
                vec![2; 4]
            )
            .unwrap(),
        }
    );
    assert_eq!(
        attributes_of(&c, "sec", Family::Dpseci, 2),
        Attributes::Dpseci {
            cfg: DpseciCfg::new(
                OptionMask::empty().with_flag(DpseciOpt::HasCg),
                8,
                vec![2; 8]
            )
            .unwrap(),
        }
    );
    // one dpseci provenance node per tenant; its value is the accelerator count.
    assert_eq!(provenance(&c, "sec", "dpseci", "").value, 2);
}

#[test]
fn dpsw_hardware_fabric() {
    let intent = Intent {
        tenants: vec![kernel_tenant(16)],
        ports: vec![
            port("p7", 7, 10_000, "kernel"),
            port("p8", 8, 10_000, "kernel"),
        ],
        fabrics: vec![Fabric {
            name: "br".into(),
            switching: Switching::Hardware,
            forwarded_by: "kernel".into(),
            members: vec![Member::Port("p7".into()), Member::Port("p8".into())],
            mac_table_size: None,
            renamed: None,
        }],
        ..Intent::empty()
    };
    let c = ok(&intent, &ref_inv());
    assert_eq!(count_fam(&c, "kernel", Family::Dpsw), 1);
    assert_eq!(
        attributes_of(&c, "kernel", Family::Dpsw, 1),
        Attributes::Dpsw {
            num_ifs: 2,
            max_fdbs: 2,
            max_fdb_entries: 1024,
            per_fdb_flooding: true,
            per_fdb_broadcast: true,
            ctrl_if: true,
        }
    );
    assert_eq!(provenance(&c, "kernel", "dpsw", "br").value, 2);
    // undeclared mac_table_size defaults the sizing node to mac-table-default=1024.
    let mt = provenance(&c, "kernel", "mac-table-default", "br");
    assert_eq!(mt.value, 1024);
    assert_eq!(mt.request, 1024);
    assert_eq!(
        mt.anchor,
        "default=1024 (DPAA2UM T101 p.867, p.505); 0-sentinel ambiguous (p.487: 64)"
    );
    // the sizing node inputs the dpsw node of the same fabric.
    assert!(
        mt.inputs
            .contains(&ProvenanceKey::new("kernel", "dpsw", "br"))
    );
    // the two member ports are dpsw interfaces (fabric-edges), not port-edges.
    assert_eq!(c.plan.edges.len(), 2);
}

/// A kernel-steered Hardware fabric with one `UserspacePoll` (VPP) tenant member: the
/// dpsw sizes to `num_ifs` 1, and that interface's endpoint is the VPP tenant's dpni —
/// switch-port membership (`derive.qnt` `hwFabricAttachPoints`, `attachPoint`).
#[test]
fn dpsw_switch_port_member_is_a_vpp_dpni() {
    let intent = Intent {
        tenants: vec![kernel_tenant(16), poll("vpp")],
        fabrics: vec![Fabric {
            name: "br".into(),
            switching: Switching::Hardware,
            forwarded_by: "kernel".into(),
            members: vec![Member::Tenant("vpp".into())],
            mac_table_size: None,
            renamed: None,
        }],
        ..Intent::empty()
    };
    let c = ok(&intent, &ref_inv());
    assert_eq!(
        attributes_of(&c, "kernel", Family::Dpsw, 1),
        Attributes::Dpsw {
            num_ifs: 1,
            max_fdbs: 1,
            max_fdb_entries: 1024,
            per_fdb_flooding: true,
            per_fdb_broadcast: true,
            ctrl_if: true,
        }
    );
    // the one dpsw interface attaches the VPP tenant's dpni (0-port surface).
    let iface = c
        .plan
        .edges
        .iter()
        .find(|e| matches!(e.a(), AttachPoint::Object { key, .. } if key.family == Family::Dpsw))
        .expect("a dpsw fabric-edge");
    assert!(matches!(
        iface.b(),
        AttachPoint::Object { key, port: 0 }
            if key.family == Family::Dpni && key.tenant.as_str() == "vpp"
    ));
}

/// A declared `mac_table_size` sizes `max_fdb_entries` as the product with the
/// interface count (`derive.qnt` `maxFdbEntriesOf` Some arm): 512 × 4 ports = 2048,
/// and the sizing provenance node is named `mac-table` with the product value, the
/// product × split anchor, and the dpsw node as input.
#[test]
fn dpsw_mac_table_declared_sizes_the_product() {
    let intent = Intent {
        tenants: vec![kernel_tenant(16)],
        ports: vec![
            port("p5", 3, 10_000, "kernel"),
            port("p6", 4, 10_000, "kernel"),
            port("p7", 7, 10_000, "kernel"),
            port("p8", 8, 10_000, "kernel"),
        ],
        fabrics: vec![Fabric {
            name: "br".into(),
            switching: Switching::Hardware,
            forwarded_by: "kernel".into(),
            members: vec![
                Member::Port("p5".into()),
                Member::Port("p6".into()),
                Member::Port("p7".into()),
                Member::Port("p8".into()),
            ],
            mac_table_size: Some(512),
            renamed: None,
        }],
        ..Intent::empty()
    };
    let c = ok(&intent, &ref_inv());
    assert_eq!(
        attributes_of(&c, "kernel", Family::Dpsw, 1),
        Attributes::Dpsw {
            num_ifs: 4,
            max_fdbs: 4,
            max_fdb_entries: 2048,
            per_fdb_flooding: true,
            per_fdb_broadcast: true,
            ctrl_if: true,
        }
    );
    let mt = provenance(&c, "kernel", "mac-table", "br");
    assert_eq!(mt.value, 2048);
    assert_eq!(mt.request, 2048);
    assert_eq!(
        mt.anchor,
        "mac_table_size × num_ifs; kernel per-port FDB split (dpsw.md)"
    );
    assert!(
        mt.inputs
            .contains(&ProvenanceKey::new("kernel", "dpsw", "br"))
    );
}

/// A declared `mac_table_size` whose product with the interface count overruns the
/// 16-bit `max_fdb_entries` bound is refused typed, carrying the operator's own
/// numbers (`refuse.qnt` `macTableRefusals`): 40000 × 2 ports = 80000 > 65535.
#[test]
fn dpsw_mac_table_overflow_is_refused() {
    let intent = Intent {
        tenants: vec![kernel_tenant(16)],
        ports: vec![
            port("p7", 7, 10_000, "kernel"),
            port("p8", 8, 10_000, "kernel"),
        ],
        fabrics: vec![Fabric {
            name: "br".into(),
            switching: Switching::Hardware,
            forwarded_by: "kernel".into(),
            members: vec![Member::Port("p7".into()), Member::Port("p8".into())],
            mac_table_size: Some(40_000),
            renamed: None,
        }],
        ..Intent::empty()
    };
    assert_eq!(
        err(&intent, &ref_inv()),
        BTreeSet::from([Refusal::MacTableOverflow {
            fabric: "br".into(),
            num_ifs: 2,
            mac_table_size: 40_000,
            bound: 65535,
        }])
    );
}

/// A software-switched fabric declaring `mac_table_size` is refused typed, naming
/// the fabric (`refuse.qnt` `macTableRefusals` Software arm).
#[test]
fn dpsw_mac_table_on_software_fabric_is_refused() {
    let intent = Intent {
        tenants: vec![knl("sw")],
        fabrics: vec![Fabric {
            name: "br".into(),
            switching: Switching::Software,
            forwarded_by: "sw".into(),
            members: vec![],
            mac_table_size: Some(256),
            renamed: None,
        }],
        ..Intent::empty()
    };
    assert_eq!(
        err(&intent, &ref_inv()),
        BTreeSet::from([Refusal::MacTableOnSoftwareFabric {
            fabric: "br".into(),
        }])
    );
}

/// A hardware fabric whose member count drives `max_fdbs` past its u8 field envelope
/// (0..=255) is refused typed at compile with the operator's own count, rather than
/// dying at dispatch as a construction error (`refuse.qnt` `memberCountRefusals`;
/// dpsw-hardening design D2): 256 member interfaces exceed the 255 `max_fdbs` bound.
#[test]
fn dpsw_member_count_overflow_is_refused() {
    let intent = Intent {
        tenants: vec![kernel_tenant(16)],
        ports: vec![port("p7", 7, 10_000, "kernel")],
        fabrics: vec![Fabric {
            name: "br".into(),
            switching: Switching::Hardware,
            forwarded_by: "kernel".into(),
            members: (0..256).map(|_| Member::Port("p7".into())).collect(),
            mac_table_size: None,
            renamed: None,
        }],
        ..Intent::empty()
    };
    assert_eq!(
        err(&intent, &ref_inv()),
        BTreeSet::from([Refusal::FabricMemberOverflow {
            fabric: "br".into(),
            num_ifs: 256,
            bound: 255,
        }])
    );
}

#[test]
fn extras_only_raise_a_count() {
    let mut extras = BTreeSet::new();
    extras.insert(Extra {
        tenant: "router".into(),
        family: Family::Dpio,
        count: 3,
    });
    let intent = Intent {
        tenants: vec![kernel_tenant(16), poll("router")],
        ports: vec![port("wan0", 7, 10_000, "router")],
        extras,
        ..Intent::empty()
    };
    let c = ok(&intent, &ref_inv());
    // request = 2·T = 2·3 = 6; extra 3 raises it to 9 (raise-only).
    let node = provenance(&c, "router", "dpio", "");
    assert_eq!(node.request, 6);
    assert_eq!(node.extra, Some(3));
    assert_eq!(node.value, 9);
    assert_eq!(count_fam(&c, "router", Family::Dpio), 9);
}

#[test]
fn restricted_tenant_pools_into_its_holders_container() {
    // A DPDK secondary (restricted) pools a userspace-poll primary (public): it
    // derives no dprc of its own and its objects sit in the holder's container,
    // but it keeps its own dpmcp draw (design D6a; the reference 3-vs-1 dpmcp).
    let intent = Intent {
        tenants: vec![
            tenant("prim", Dataplane::UserspacePoll, 16, Isolation::Public),
            tenant("sec", Dataplane::UserspacePoll, 16, restricted("prim")),
        ],
        ..Intent::empty()
    };
    let c = ok(&intent, &ref_inv());
    assert_eq!(count_fam(&c, "sec", Family::Dprc), 0); // no dprc of its own
    assert_eq!(count_fam(&c, "prim", Family::Dprc), 1);
    assert_eq!(count_fam(&c, "sec", Family::Dpmcp), 1); // its own portal draw
    assert_eq!(
        container_of(&c, "sec", Family::Dpmcp, 1),
        Container::Child("prim".into())
    );
}

// ---- the DesiredTopology seam (design D10/D11; 2026-09-06-intent-layer) ----

#[test]
fn compile_pairs_a_coherent_desired_topology() {
    let intent = reference_intent();
    let c = ok(&intent, &ref_inv());
    let topology = c.desired_topology(&intent);
    assert_eq!(topology.ports().len(), 2);
    // the two terminated ports are the whole port-edge set.
    assert_eq!(topology.plan().edges.len(), 2);
}

#[test]
fn desired_topology_keeps_the_operators_mac_intent() {
    // The port's MAC and mode are actuation-only facts the derivation never
    // reads, but the projection must carry them (design D9, 2026-09-06-intent-layer).
    let mac = crate::core::model::MacAddr::new([0x02, 0, 0, 0, 0, 0x07]);
    let intent = Intent {
        tenants: vec![kernel_tenant(16)],
        ports: vec![Port {
            mac: Some(mac),
            mac_mode: crate::core::model::MacMode::Actuate,
            ..port("wan0", 7, 10_000, "kernel")
        }],
        ..Intent::empty()
    };
    let c = ok(&intent, &ref_inv());
    let topology = c.desired_topology(&intent);
    let projected = &topology.ports()[0];
    assert_eq!(projected.mac, Some(mac));
    assert_eq!(projected.mac_mode, crate::core::model::MacMode::Actuate);
}

#[test]
fn compile_is_deterministic() {
    let intent = reference_intent();
    let inv = ref_inv();
    assert_eq!(compile(&intent, &inv), compile(&intent, &inv));
}

#[test]
fn warnings_flag_unmeasured_cross_class_mix() {
    // A userspace-poll tenant terminating a 10G and a 25G port: the formula prices
    // the mix but flags it unmeasured (design D3, 2026-09-06-intent-layer).
    let intent = Intent {
        tenants: vec![poll("router")],
        ports: vec![
            port("wan0", 7, 10_000, "router"),
            port("wan1", 4, 25_000, "router"),
        ],
        ..Intent::empty()
    };
    let c = ok(&intent, &ref_inv());
    assert!(c.warnings.contains(&Warning::UnmeasuredCombination {
        tenant: "router".into(),
        rates: vec![10_000, 25_000],
    }));
}
