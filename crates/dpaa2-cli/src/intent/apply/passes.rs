//! The passes of a run, in the order the engine takes them, and what the run comes to
//! (nested-cli task 3.3).
//!
//! Each pass is one engine entry, taken under the run's recording and failure policy; the host
//! `.link` step is left to `systemd service apply` (nested-cli design D13).

use std::cell::RefCell;
use std::collections::BTreeSet;
use std::path::Path;
use std::rc::Rc;
use std::time::Duration;

use dpaa2_api::contract::{JournalHandle, KernelControl, McControl, Recording};
use dpaa2_api::core::error::Error;
use dpaa2_api::core::family::Family;
use dpaa2_api::core::model::{DesiredTopology, ObservedTopology};
use dpaa2_api::intent::refuse::Warning;
use dpaa2_api::plan::pool::PoolDrift;
use dpaa2_api::plan::populate::ChildPlan;
use dpaa2_api::plan::rollback::{ActuationRecord, RunJournal};
use dpaa2_api::plan::rollback_exec::{FailureDisposition, apply_failure_policy};
use dpaa2_tools::Gate;
use dpaa2_tools::engine::{
    self, ConvergeConfig, FamilyPruneOutcome, Outcome, PoolPass, PruneOutcome,
    RootDpniPruneOutcome,
};
use dpaa2_trace::CaptureSource;

// Grouped, as the layout scan reads a sibling module: the parent's shared intent items and this
// command's refusals.
use super::{
    refusals,
    super::{Convergence, refused},
};
use crate::configuration::load;
use crate::error::report::Failure;

/// What a run comes to.
pub(crate) enum Run {
    /// Every pass converged.
    Converged(Box<Converged>),
    /// A pass refused; `standing` holds what the passes before it did.
    Refused {
        failure: Failure,
        standing: Vec<ActuationRecord>,
    },
    /// The ports did not converge in time; the later passes still ran.
    Late {
        failure: Failure,
        standing: Vec<ActuationRecord>,
    },
    /// A command failed while acting, and the failure policy ran.
    Failed {
        error: Error,
        disposition: FailureDisposition,
    },
}

/// What a converged run did and reads after its passes.
pub(crate) struct Converged {
    /// The notes the compile attached to the accepted intent.
    pub(crate) warnings: BTreeSet<Warning>,
    /// The acts the run recorded, in order.
    pub(crate) journal: Vec<ActuationRecord>,
    pub(crate) containers: PruneOutcome,
    /// The dpdmux prune, then the dpsw prune.
    pub(crate) families: [FamilyPruneOutcome; 2],
    pub(crate) root_dpnis: RootDpniPruneOutcome,
    /// The root pools after the shrink, for the capacity only a reboot clears.
    pub(crate) pools: PoolDrift,
    /// Each existing child after the passes, for the same.
    pub(crate) population: Vec<ChildPlan>,
    pub(crate) desired: DesiredTopology,
    /// One observation after the passes, for the ports' kernel names.
    pub(crate) observed: ObservedTopology,
}

/// What runs on the seated board once every pass converged, before the seat ends. It reads the
/// board and may replace the run's last observation; it changes nothing on the board.
pub(crate) trait AfterConverged {
    /// Runs on the converged run, its journal attached, with the same seated backends.
    fn after<M: McControl, K: KernelControl>(
        &mut self,
        converged: &mut Converged,
        mc: &M,
        kernel: &K,
    );
}

/// Nothing runs after the passes.
impl AfterConverged for () {
    fn after<M: McControl, K: KernelControl>(&mut self, _: &mut Converged, _: &M, _: &K) {}
}

/// How the passes end, before the journal is attached.
enum Ending {
    Converged(Box<Converged>),
    Refused(Failure),
    Late(Failure),
}

/// Runs every pass on the board under the recording layer and the selected failure policy, then
/// `after` on a converged run.
pub(crate) fn converge<M: McControl + CaptureSource, K: KernelControl>(
    mc: M,
    kernel: K,
    file: &Path,
    options: &Convergence,
    after: &mut impl AfterConverged,
) -> Run {
    let journal: JournalHandle = Rc::new(RefCell::new(RunJournal::new()));
    let mc = Recording::new(mc, Rc::clone(&journal));
    let kernel = Recording::new(kernel, Rc::clone(&journal));
    let ending = passes(&mc, &kernel, file, options);
    // A snapshot, so the undo dispatch never aliases the live journal.
    let recorded = journal.borrow().clone();
    let standing = || recorded.iter().copied().collect();
    match ending {
        Ok(Ending::Converged(mut converged)) => {
            converged.journal = standing();
            after.after(&mut converged, &mc, &kernel);
            Run::Converged(converged)
        }
        Ok(Ending::Refused(failure)) => Run::Refused {
            failure,
            standing: standing(),
        },
        Ok(Ending::Late(failure)) => Run::Late {
            failure,
            standing: standing(),
        },
        Err(error) => {
            let policy = options.execution.on_failure.into();
            let disposition = apply_failure_policy(policy, &recorded, &mc, &kernel);
            Run::Failed { error, disposition }
        }
    }
}

/// The passes; a library error is a failure while acting, a refused pass stops the run.
#[allow(clippy::too_many_lines)] // one stage per pass, in the engine's order
fn passes<M: McControl, K: KernelControl>(
    mc: &M,
    kernel: &K,
    file: &Path,
    options: &Convergence,
) -> Result<Ending, Error> {
    // The test-only hold is parsed first, so a malformed value refuses before any command
    // (bead dpaa2-controlplane-lah.30).
    let hold = match engine::test_hold_from_env() {
        Ok(hold) => hold,
        Err(refusal) => return Ok(Ending::Refused(refusals::unclassified(refusal))),
    };
    let intent = match load(file) {
        Ok(intent) => intent,
        Err(failure) => return Ok(Ending::Refused(failure)),
    };
    // Compile, the completeness guard and admission, all before any command (ADR-0023).
    let (intent, compiled) = match dpaa2_tools::ensure_gate(mc, intent) {
        Ok(Gate::Admitted(intent, compiled)) => (intent, compiled),
        Ok(Gate::Refused(refusal)) => {
            let failure = refusals::admission(&refusal).unwrap_or_else(|| refused(&refusal));
            return Ok(Ending::Refused(failure));
        }
        Err(error) => return Ok(Ending::Refused(error.into())),
    };
    let plan = &compiled.plan;
    let desired = compiled.desired_topology_root(&intent);
    let config = ConvergeConfig {
        deadline: Duration::from_secs(options.deadline),
        prune: options.execution.prune,
        allow: options.allow.into(),
        ..ConvergeConfig::default()
    };
    let stop = |failure: Option<Failure>| failure.map(Ending::Refused);

    // Grow first: the kernel interface's bind draws its companions from the root pool.
    let grown = engine::converge_pools(plan, mc, config, PoolPass::Grow)?;
    if let Some(ending) = stop(refusals::pools(&grown)) {
        return Ok(ending);
    }
    let outcome = engine::ensure(&desired, mc, kernel, config)?;
    if let Some(ending) = stop(refusals::ports(&outcome)) {
        return Ok(ending);
    }
    let containers = engine::converge_containers(plan, mc, config)?;
    if let Some(ending) = stop(refusals::containers(&containers)) {
        return Ok(ending);
    }
    // The witness's ordering hook holds here, after the root grow and the kernel bind
    // (bead dpaa2-controlplane-lah.30).
    if let Some(hold) = hold {
        engine::run_test_hold(hold);
    }
    let population = engine::converge_population(plan, mc, kernel, config)?;
    if let Some(ending) = stop(refusals::population(&population)) {
        return Ok(ending);
    }
    let links = engine::converge_links(plan, mc, config)?;
    if let Some(ending) = stop(refusals::links(&links)) {
        return Ok(ending);
    }
    let switches = engine::converge_switches(plan, mc, kernel, config)?;
    if let Some(ending) = stop(refusals::switches(&switches)) {
        return Ok(ending);
    }
    let demuxes = engine::converge_demuxes(plan, mc, kernel, config)?;
    if let Some(ending) = stop(refusals::demuxes(&demuxes)) {
        return Ok(ending);
    }
    let pruned_containers = engine::prune_containers(plan, mc, kernel, config)?;
    if let Some(ending) = stop(refusals::pruned_containers(&pruned_containers)) {
        return Ok(ending);
    }
    // Demuxes first: teardown reverses create, and the demux converged last
    // (bead dpaa2-controlplane-17y.28).
    let demux_prune = engine::prune_family(plan, mc, kernel, config, Family::Dpdmux, |mc, o| {
        mc.destroy_dpdmux(None, o)
    })?;
    if let Some(ending) = stop(refusals::family(&demux_prune)) {
        return Ok(ending);
    }
    let switch_prune = engine::prune_family(plan, mc, kernel, config, Family::Dpsw, |mc, o| {
        mc.destroy_dpsw(None, o)
    })?;
    if let Some(ending) = stop(refusals::family(&switch_prune)) {
        return Ok(ending);
    }
    let root_dpnis = engine::prune_root_dpnis(plan, mc, kernel, config)?;
    if let Some(ending) = stop(refusals::root_dpnis(&root_dpnis)) {
        return Ok(ending);
    }
    // Shrink last, once every consumer that drew the pool is gone.
    let shrunk = engine::converge_pools(plan, mc, config, PoolPass::Shrink)?;
    if let Some(ending) = stop(refusals::pools(&shrunk)) {
        return Ok(ending);
    }
    // Root capacity is grow-only: the surplus these reads find stays until a reboot (ADR-0020).
    let pools = engine::plan_pools(plan, mc)?;
    let population = engine::plan_population(plan, mc, kernel)?;
    if let Outcome::DeadlineExceeded { .. } = outcome {
        return Ok(Ending::Late(refusals::late(&outcome)));
    }
    let observed = engine::observe(mc, kernel)?;
    Ok(Ending::Converged(Box::new(Converged {
        warnings: compiled.warnings.clone(),
        journal: Vec::new(),
        containers: pruned_containers,
        families: [demux_prune, switch_prune],
        root_dpnis,
        pools,
        population,
        desired,
        observed,
    })))
}
