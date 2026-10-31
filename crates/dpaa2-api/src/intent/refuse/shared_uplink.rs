//! Per-shared-uplink refusal validators: name resolution of the steering tenant, the
//! uplink port, and the consumers, then the uplink's tenancy and the `num_ifs` envelope
//! (ADR-0018 "Refusals split by construct").
//!
//! No matrix refusal exists: `steered_by` fixes the method through the steering
//! tenant's dataplane, so a restool-only owner has no spelling (DPDMUX-I2).

use std::collections::BTreeSet;

use crate::intent::Intent;
use crate::intent::derive::port_by_name;

use super::Refusal;
use super::tenant::tenant_names;

/// The 16-bit `num_ifs` field envelope (`refuse.qnt` `MUX_NUM_IFS_ENVELOPE`).
const MUX_NUM_IFS_ENVELOPE: u32 = 65535;

/// Structural totality only, so the derivation is never partial (`refuse.qnt`
/// `sharedUplinkRefusals`): the steering tenant, every consumer, and the uplink port
/// must be declared, and at least one consumer must exist, each listed once. Unlike a
/// fabric forwarder, `steered_by` does not exempt the reserved kernel: an undeclared
/// kernel derives no dpdmux to wire. The tenancy and `num_ifs` envelope refusals are not
/// structural and live in [`shared_uplink_rules_refusals`].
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
        let mut seen = BTreeSet::new();
        for c in &u.consumers {
            if !names.contains(c) {
                out.insert(Refusal::ConsumerUnresolved {
                    shared_uplink: u.name.clone(),
                    tenant: c.clone(),
                });
            }
            if !seen.insert(c) {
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

/// The uplink port belongs to the steering tenant, as a fabric member port belongs to
/// the forwarder, and the consumer count fits the `num_ifs` field, so an over-envelope
/// shape refuses at compile, never at dispatch (`refuse.qnt` `sharedUplinkRulesRefusals`;
/// design D5 (dpdmux-typestate)).
pub(super) fn shared_uplink_rules_refusals(intent: &Intent, out: &mut BTreeSet<Refusal>) {
    for u in &intent.shared_uplinks {
        if let Some(port) = port_by_name(intent, &u.uplink)
            && port.tenant.resolved() != u.steered_by
        {
            out.insert(Refusal::UplinkTenantMismatch {
                shared_uplink: u.name.clone(),
                port: u.uplink.clone(),
                tenant: port.tenant.resolved(),
                steered_by: u.steered_by.clone(),
            });
        }
        let num_ifs = u32::try_from(u.consumers.len()).unwrap_or(u32::MAX);
        if num_ifs > MUX_NUM_IFS_ENVELOPE {
            out.insert(Refusal::ConsumerOverflow {
                shared_uplink: u.name.clone(),
                num_ifs,
                bound: MUX_NUM_IFS_ENVELOPE,
            });
        }
    }
}
