//! The ports pass: observe the board, reconcile each port's dpni to the intent and issue
//! its verbs until the netdevs settle (design D0; add-dpaa2-provisioning).

use std::collections::{BTreeSet, HashMap};
use std::thread::sleep;
use std::time::{Duration, Instant};

use super::ConvergeConfig;
use crate::orchestration::run::Run;
use dpaa2_api::contract::{ActError, Acting, KernelControl, McControl};
use dpaa2_api::core::error::Error;
use dpaa2_api::core::model::{DesiredTopology, DpmacId, DpniId, ObservedTopology};
use dpaa2_api::plan::reconcile::{ReconcileOptions, reconcile_with};
use dpaa2_api::plan::{Class, Plan, RebuildRefusal, Transition};

/// The result of a convergence run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// The system reached the desired state.
    Converged,
    /// The deadline elapsed with these DPMAC anchors still unconverged.
    DeadlineExceeded {
        /// Anchors whose ports had not converged when the deadline hit.
        unconverged: Vec<DpmacId>,
    },
    /// The plan's headline disruption class exceeded the run's `--allow` gate
    /// (ADR-0015 decision 12); nothing was actuated.
    DisruptionRefused {
        /// The headline class the plan would have actuated.
        headline: Class,
        /// The maximum class the run allowed.
        allowed: Class,
    },
    /// A same-run rebuild was refused so the converge loop cannot churn a just-created
    /// port dpni into the phylink crash — the loop-breaker exit (pool-objects design D12;
    /// ADR-0008 §9). Nothing was actuated for the refused ports; each refusal's field diff
    /// pins the mispredicted projection field.
    RebuildRefused {
        /// The refused same-run rebuilds, each naming its port, dpni, and field diff.
        refusals: Vec<RebuildRefusal>,
    },
}

/// Reads MC state and enriches each DPNI with its kernel netdev name.
///
/// # Errors
/// Propagates backend/kernel read failures.
pub fn observe<M: McControl, K: KernelControl>(
    mc: &M,
    kernel: &K,
) -> Result<ObservedTopology, Error> {
    let mut topo = mc.observe()?;
    for dpni in &mut topo.dpnis {
        dpni.netdev = kernel.netdev_of(dpni.id)?;
    }
    Ok(topo)
}

/// Probes MC liveness by issuing an MC command and retrying until it responds or
/// `timeout` elapses (design D5; ADR-0003). Returns `true` once the MC answers.
///
/// The MC exposes no `firmware_version` sysfs attribute on the target, so readiness
/// can only be detected by a command that round-trips through the firmware — here,
/// `observe`.
///
/// # Errors
/// Never returns the backend error; a failed probe is a not-ready signal that is
/// retried. Returns `Ok(false)` on timeout.
pub fn wait_ready<M: McControl>(
    mc: &M,
    timeout: Duration,
    interval: Duration,
) -> Result<bool, Error> {
    let start = Instant::now();
    loop {
        match mc.observe() {
            Ok(_) => {
                tracing::info!("MC is responsive");
                return Ok(true);
            }
            Err(e) => {
                if start.elapsed() >= timeout {
                    tracing::error!(error = %e, "MC not ready before timeout");
                    return Ok(false);
                }
                tracing::debug!(error = %e, "MC not ready yet; retrying");
                sleep(interval);
            }
        }
    }
}

/// Drives the convergence loop to completion or deadline.
///
/// # Errors
/// Returns an error if a backend operation fails irrecoverably.
pub fn ensure<M: McControl, K: KernelControl>(
    desired: &DesiredTopology,
    run: &Run<M, K>,
    cfg: ConvergeConfig,
) -> Result<Outcome, ActError> {
    let opts = ReconcileOptions { prune: cfg.prune };
    let start = Instant::now();
    // Spans the whole run (not one apply pass) so a same-run rebuild is refused, not churned (pool-objects design D12; ADR-0008 §9).
    let mut created: HashMap<DpmacId, DpniId> = HashMap::new();

    loop {
        let observed = observe(run.mc(), run.kernel())?;
        let run_created: BTreeSet<DpniId> = created.values().copied().collect();
        let plan = reconcile_with(desired, &observed, opts, &run_created);
        log_plan(&observed, &plan);

        if plan.is_converged() {
            tracing::info!("converged");
            return Ok(Outcome::Converged);
        }

        // The loop-breaker exit, before the headline gate and deadline so a refusal never spins to the deadline (pool-objects design D12; ADR-0008 §9).
        if !plan.refusals.is_empty() {
            tracing::debug!(count = plan.refusals.len(), "same-run rebuild refused");
            return Ok(Outcome::RebuildRefused {
                refusals: plan.refusals,
            });
        }

        // Gate on the plan's headline before touching the board (ADR-0015 decision
        // 12): the run may proceed only when the headline is within the allowed
        // class, and disruptive is never implied.
        let headline = plan.headline();
        if headline > cfg.allow {
            tracing::debug!(%headline, allowed = %cfg.allow, "plan exceeds allowed disruption class");
            return Ok(Outcome::DisruptionRefused {
                headline,
                allowed: cfg.allow,
            });
        }

        if start.elapsed() >= cfg.deadline {
            let unconverged = unconverged_anchors(&plan);
            tracing::debug!(?unconverged, "deadline exceeded before convergence");
            return Ok(Outcome::DeadlineExceeded { unconverged });
        }

        apply(&plan, &observed, run, &mut created)?;
        sleep(cfg.poll_interval);
    }
}

/// Applies a plan's transitions once. Wait-only transitions (`Bind`) merely nudge
/// the kernel; the loop re-observes to detect the resulting netdev.
///
/// # Errors
/// Returns an error if any actuation fails.
// `created` is ensure's own run-scoped map, never a caller-chosen hasher.
#[allow(clippy::implicit_hasher)]
pub fn apply<M: McControl, K: KernelControl>(
    plan: &Plan,
    observed: &ObservedTopology,
    run: &Run<M, K>,
    created: &mut HashMap<DpmacId, DpniId>,
) -> Result<(), ActError> {
    let mc = &Acting::new(run.mc());
    let kernel = &Acting::new(run.kernel());
    for t in &plan.transitions {
        match t {
            Transition::Create { port, label, cfg } => {
                let id = run.create_dpni(label, cfg)?;
                created.insert(*port, id);
                tracing::info!(%port, %id, %label, "created dpni");
            }
            Transition::Connect { port } => {
                let id = resolve(*port, created, observed)?;
                run.connect(id, *port)?;
                tracing::info!(%port, %id, "connected dpni to dpmac");
            }
            Transition::SetMac { port, mac } => {
                let id = resolve(*port, created, observed)?;
                mc.set_mac(id, *mac)?;
                tracing::info!(%port, %id, %mac, "set dpni primary mac");
            }
            Transition::Bind { port } => {
                let id = resolve(*port, created, observed)?;
                kernel.bind(id)?;
                tracing::debug!(%port, %id, "nudged bind; awaiting netdev");
            }
            Transition::Disconnect { dpni } => {
                mc.dprc_disconnect(run.root(), *dpni)?;
                tracing::info!(%dpni, "disconnected dpni");
            }
            Transition::Unbind { proof } => {
                // After the disconnect severed the edge, before destroy — a destroy-while-bound is refused (ADR-0008 §8/§9).
                let dpni = proof.dpni();
                kernel.unbind(dpni)?;
                tracing::info!(%dpni, "unbound dpni from fsl_dpaa2_eth");
            }
            Transition::Destroy { dpni } => {
                mc.destroy(*dpni)?;
                tracing::info!(%dpni, "destroyed dpni");
            }
            Transition::SetLabel { dpni, label } => {
                // The matcher's relabel lowering (ADR-0015 decisions 9-10): set-label is
                // decision 9's repair verb, never a destroy/create.
                run.set_label(*dpni, label)?;
                tracing::info!(%dpni, %label, "relabelled dpni to construct name");
            }
        }
    }
    Ok(())
}

/// Resolves the DPNI addressed by a port-anchored transition.
fn resolve(
    port: DpmacId,
    created: &HashMap<DpmacId, DpniId>,
    observed: &ObservedTopology,
) -> Result<DpniId, Error> {
    created
        .get(&port)
        .copied()
        .or_else(|| observed.dpni_connected_to(port).map(|d| d.id))
        .ok_or_else(|| Error::Backend(format!("no DPNI resolvable for {port}")))
}

/// The set of anchors a non-converged plan still needs to act on.
fn unconverged_anchors(plan: &Plan) -> Vec<DpmacId> {
    let mut anchors = Vec::new();
    for t in &plan.transitions {
        let anchor = match t {
            Transition::Create { port, .. }
            | Transition::Connect { port }
            | Transition::Bind { port }
            | Transition::SetMac { port, .. } => Some(*port),
            _ => None,
        };
        if let Some(a) = anchor
            && !anchors.contains(&a)
        {
            anchors.push(a);
        }
    }
    anchors
}

fn log_plan(observed: &ObservedTopology, plan: &Plan) {
    tracing::debug!(
        dpnis = observed.dpnis.len(),
        dpmacs = observed.dpmacs.len(),
        transitions = plan.transitions.len(),
        "observed state and computed plan"
    );
    for d in &plan.drift {
        tracing::warn!(dpni = %d.dpni, attribute = %d.attribute, detail = %d.detail, "immutable drift refused");
    }
    for a in &plan.assertions {
        tracing::warn!(port = %a.port, field = %a.field, detail = %a.detail, "assert-only mismatch");
    }
}
