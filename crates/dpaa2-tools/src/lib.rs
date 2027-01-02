//! Imperative shell for DPAA2 provisioning: the convergence loop, status reporting,
//! and stable-naming `.link` generation that drive the pure core against a concrete
//! backend.
//!
//! The logic lives in a library so it can be exercised against the in-memory fake
//! backend with no hardware (design D10; restool-baseline); the `dpaa2ctl` binary is a thin CLI over
//! it.

pub mod link;
pub mod orchestration;
pub mod status;

use std::collections::BTreeSet;

use dpaa2_api::contract::McControl;
use dpaa2_api::core::error::Error;
use dpaa2_api::core::types::TenantName;
use dpaa2_api::intent::refuse::{Compiled, Refusal, compile};
use dpaa2_api::intent::{Intent, kernel_tenant};
use dpaa2_api::plan::admission::AdmissionRefusal;

use crate::orchestration::run::Run;

pub use orchestration::passes::{
    ContainerOutcome, ConvergeConfig, Outcome, PoolDrift, PoolFamilyDrift, PoolOutcome,
    PopulationOutcome, apply, converge_containers, converge_pools, converge_population, ensure,
    observe, plan_containers, plan_pools, plan_population,
};
pub use status::{PortStatus, StatusReport};

/// Reserved-kernel completion (design D1; restool-baseline): the config parser never creates a kernel
/// [`dpaa2_api::intent::Tenant`] — a port with no tenant defaults to the reserved name — so the
/// frontend injects `kernel_tenant(cpus)` at index 0 when a port terminates the kernel,
/// or a shared uplink names it as steering owner or consumer (dpdmux-typestate task 3.3),
/// and no kernel tenant is declared. A link naming the kernel is materialised inside
/// `compile`'s `effective_tenants`, so this completes the port and shared-uplink cases
/// only (the `dpaa2-verify` `intent_pairing` normative note; bead gqf.19).
///
/// Lib-side so the one definition is shared: the frontend `compile_intent` pipeline and the
/// operand-pin suites consume this single site rather than hand-mirroring its body
/// (dpseci-hardening design D3).
pub fn complete_kernel(intent: &mut Intent, cpus: u32) {
    let declared = intent.tenants.iter().any(|t| t.name.is_kernel());
    let names_kernel = intent.ports.iter().any(|p| p.tenant.is_kernel())
        || intent
            .shared_uplinks
            .iter()
            .any(|u| u.steered_by.is_kernel() || u.consumers.iter().any(TenantName::is_kernel));
    if names_kernel && !declared {
        intent.tenants.insert(0, kernel_tenant(i64::from(cpus)));
    }
}

/// The outcome of a pre-dispatch gate: the compiled intent it admits, or the typed refusal
/// the frontend renders in the operator voice (nested-cli task 1.2.1).
// A gate is built once per run, so the unboxed admitted pair costs nothing worth an indirection.
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Gate {
    /// The completed intent and its compilation, ready for the verbs.
    Admitted(Intent, Compiled),
    /// The stage that refused, with its typed reasons.
    Refused(GateRefusal),
}

/// The stage a gate refused at, carrying that stage's typed refusal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GateRefusal {
    /// The intent does not compile against the live inventory.
    Compile(BTreeSet<Refusal>),
    /// A planned construct has no executor (ADR-0023 "no dead family").
    Incomplete(orchestration::passes::ReifyRefusal),
    /// The pending draw exceeds a budget (ADR-0023 design D5).
    Admission(Vec<AdmissionRefusal>),
}

/// The CLI's compile stage: completes the reserved kernel and compiles against the board's
/// LIVE inventory, so an operand preflight shares the binary's stage order. A refusal comes
/// back as [`GateRefusal::Compile`].
///
/// # Errors
/// Propagates a backend read failure.
pub fn compile_on_board<M: McControl>(mc: &M, mut intent: Intent) -> Result<Gate, Error> {
    let inventory = mc.read_inventory()?;
    complete_kernel(&mut intent, inventory.cpus);
    Ok(match compile(&intent, &inventory) {
        Ok(compiled) => Gate::Admitted(intent, compiled),
        Err(refusals) => Gate::Refused(GateRefusal::Compile(refusals)),
    })
}

/// The pre-dispatch gate `intent apply` runs, in order: compile on the board, the completeness guard,
/// then admission (ADR-0023 design D5/D7). A refusal comes back typed before any verb runs.
///
/// # Errors
/// Propagates a backend read failure.
pub fn ensure_gate<M: McControl, K>(run: &Run<M, K>, intent: Intent) -> Result<Gate, Error> {
    let (intent, compiled) = match compile_on_board(run.mc(), intent)? {
        Gate::Admitted(intent, compiled) => (intent, compiled),
        refused @ Gate::Refused(_) => return Ok(refused),
    };
    if let Err(refusal) = orchestration::passes::reify_guard(&compiled.plan) {
        return Ok(Gate::Refused(GateRefusal::Incomplete(refusal)));
    }
    let (admission, _drift, _switches) =
        orchestration::passes::plan_admission(&compiled.plan, run)?;
    if let Err(refusals) = admission.verdict {
        return Ok(Gate::Refused(GateRefusal::Admission(refusals)));
    }
    Ok(Gate::Admitted(intent, compiled))
}
