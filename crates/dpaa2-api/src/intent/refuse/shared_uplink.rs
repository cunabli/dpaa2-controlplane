//! Per-shared-uplink refusal validators: name resolution of the steering tenant, the
//! uplink port, and the consumers (ADR-0018 "Refusals split by construct").

use std::collections::BTreeSet;

use crate::intent::Intent;
use crate::intent::derive::port_by_name;

use super::Refusal;
use super::tenant::tenant_names;

/// Structural totality only, so the derivation is never partial (`refuse.qnt`
/// `sharedUplinkRefusals`): the steering tenant, every consumer, and the uplink port
/// must be declared, and at least one consumer must exist, each listed once. Unlike a
/// fabric forwarder, `steered_by` does not exempt the reserved kernel: an undeclared
/// kernel derives no dpdmux to wire. The matrix and `num_ifs` envelope refusals are not
/// structural and live elsewhere.
pub(super) fn shared_uplink_refusals(intent: &Intent, out: &mut BTreeSet<Refusal>) {
    let names = tenant_names(intent);
    for u in &intent.shared_uplinks {
        if !names.contains(&u.steered_by) {
            out.insert(Refusal::SteeringTenantUnresolved {
                shared_uplink: u.name.clone(),
                tenant: u.steered_by.clone(),
            });
        }
        if port_by_name(intent, &u.uplink).is_none() {
            out.insert(Refusal::UplinkUnresolved {
                shared_uplink: u.name.clone(),
                port: u.uplink.clone(),
            });
        }
        for c in &u.consumers {
            if !names.contains(c) {
                out.insert(Refusal::ConsumerUnresolved {
                    shared_uplink: u.name.clone(),
                    tenant: c.clone(),
                });
            }
            if u.consumers.iter().filter(|x| *x == c).count() > 1 {
                out.insert(Refusal::DuplicateConsumer {
                    shared_uplink: u.name.clone(),
                    tenant: c.clone(),
                });
            }
        }
        if u.consumers.is_empty() {
            out.insert(Refusal::EmptySharedUplink {
                shared_uplink: u.name.clone(),
            });
        }
    }
}
