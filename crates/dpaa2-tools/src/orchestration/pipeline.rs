//! The intent run: the gate, then every pass in the engine's order under the run's recording and
//! failure policy, and what the run comes to (object-mutations task 1.1.2).
//!
//! Each pass is one engine entry; the host `.link` step is left to the frontend
//! (nested-cli design D13).

use std::collections::BTreeSet;

use dpaa2_api::contract::{ActError, KernelControl, McControl, Recording};
use dpaa2_api::core::error::Error;
use dpaa2_api::core::family::Family;
use dpaa2_api::core::model::{DesiredTopology, ObservedTopology};
use dpaa2_api::intent::Intent;
use dpaa2_api::intent::refuse::{Compiled, Warning};
use dpaa2_api::plan::pool::PoolDrift;
use dpaa2_api::plan::populate::ChildPlan;
use dpaa2_api::plan::rollback::{ActuationRecord, FailurePolicy};
use dpaa2_api::plan::rollback_exec::{FailureDisposition, apply_failure_policy};
use dpaa2_trace::CaptureSource;

use crate::orchestration::passes::{
    self, ContainerOutcome, ConvergeConfig, DemuxOutcome, FamilyPruneOutcome, LinkOutcome, Outcome,
    PoolOutcome, PoolPass, PopulationOutcome, PruneOutcome, RootDpniPruneOutcome, SwitchOutcome,
};
use crate::orchestration::run::Run;
use crate::{Gate, GateRefusal};

/// What a run comes to.
#[derive(Debug)]
pub enum RunOutcome {
    /// Every pass converged.
    Converged(Box<Converged>),
    /// A pass refused and stopped the run.
    Stopped {
        /// The outcome that stopped it.
        by: Stopped,
        /// What the passes before it did.
        standing: Vec<ActuationRecord>,
    },
    /// The ports did not converge in time; the later passes still ran.
    Late {
        /// The port pass's deadline outcome.
        outcome: Outcome,
        /// What the passes did.
        standing: Vec<ActuationRecord>,
    },
    /// A command failed while acting and the failure policy ran.
    Failed {
        /// The pass the command failed in.
        step: Pass,
        /// The failure, naming the act it was attempting.
        error: ActError,
        /// What the failure policy did.
        disposition: FailureDisposition,
    },
}

/// The outcome that stopped a run, one variant per kind of pass that can stop it.
#[derive(Debug)]
pub enum Stopped {
    /// The gate refused before any command.
    Gate(GateRefusal),
    /// The pool grow or the pool shrink.
    Pools(PoolOutcome),
    /// The port pass.
    Ports(Outcome),
    /// The child container pass.
    Containers(ContainerOutcome),
    /// The child population pass.
    Population(PopulationOutcome),
    /// The link pass.
    Links(LinkOutcome),
    /// The switch pass.
    Switches(SwitchOutcome),
    /// The shared-uplink pass.
    Demuxes(DemuxOutcome),
    /// The undeclared container prune.
    ContainerPrune(PruneOutcome),
    /// The dpdmux prune or the dpsw prune.
    FamilyPrune(FamilyPruneOutcome),
    /// The root dpni prune.
    RootDpniPrune(RootDpniPruneOutcome),
}

/// The engine entry a run was in, in the order the passes take them (nested-cli task 6.3.4).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pass {
    /// The root pool grow.
    PoolGrow,
    /// The port pass.
    Ports,
    /// The child container pass.
    Containers,
    /// The child population pass.
    Population,
    /// The link pass.
    Links,
    /// The switch pass.
    Switches,
    /// The shared-uplink pass.
    Demuxes,
    /// The undeclared container prune.
    ContainerPrune,
    /// The dpdmux prune.
    DemuxPrune,
    /// The dpsw prune.
    SwitchPrune,
    /// The root dpni prune.
    RootDpniPrune,
    /// The root pool shrink.
    PoolShrink,
    /// The root pool read after the passes.
    PoolRead,
    /// The child population read after the passes.
    PopulationRead,
    /// The last observation.
    Observe,
}

impl Pass {
    /// Every pass, in order.
    pub const ALL: [Self; 15] = [
        Self::PoolGrow,
        Self::Ports,
        Self::Containers,
        Self::Population,
        Self::Links,
        Self::Switches,
        Self::Demuxes,
        Self::ContainerPrune,
        Self::DemuxPrune,
        Self::SwitchPrune,
        Self::RootDpniPrune,
        Self::PoolShrink,
        Self::PoolRead,
        Self::PopulationRead,
        Self::Observe,
    ];

    /// Tags an engine error with this pass.
    fn tag<E: Into<ActError>>(self) -> impl FnOnce(E) -> (Self, ActError) {
        move |error| (self, error.into())
    }
}

/// What a converged run did and reads after its passes.
#[derive(Debug)]
pub struct Converged {
    /// The notes the compile attached to the accepted intent.
    pub warnings: BTreeSet<Warning>,
    /// The acts the run recorded, in order.
    pub journal: Vec<ActuationRecord>,
    /// The undeclared container prune.
    pub containers: PruneOutcome,
    /// The dpdmux prune, then the dpsw prune.
    pub families: [FamilyPruneOutcome; 2],
    /// The root dpni prune.
    pub root_dpnis: RootDpniPruneOutcome,
    /// The root pools after the shrink, for the capacity only a reboot clears.
    pub pools: PoolDrift,
    /// Each existing child after the passes, for the same.
    pub population: Vec<ChildPlan>,
    /// The root topology the intent asks for.
    pub desired: DesiredTopology,
    /// One observation after the passes, for the ports' kernel names.
    pub observed: ObservedTopology,
}

/// How the passes end, before the journal is attached.
enum Ending {
    Converged(Box<Converged>),
    Stopped(Stopped),
    Late(Outcome),
}

/// Runs the gate and every pass on `run` under its recording layers and `policy`, calling
/// `before` ahead of each pass, then `after` on a converged run with the same recording backends.
///
/// # Errors
/// Propagates a backend read failure in the gate, before any command.
pub fn converge<M: McControl + CaptureSource, K: KernelControl>(
    run: Run<M, K>,
    intent: Intent,
    config: ConvergeConfig,
    policy: FailurePolicy,
    before: impl FnMut(Pass),
    after: impl FnOnce(&mut Converged, &Recording<M>, &Recording<K>),
) -> Result<RunOutcome, Error> {
    let run = run.recording();
    // Compile, the completeness guard and admission, all before any command (ADR-0023).
    let ending = match crate::ensure_gate(&run, intent)? {
        Gate::Admitted(intent, compiled) => passes(&run, &intent, &compiled, config, before),
        Gate::Refused(refusal) => Ok(Ending::Stopped(Stopped::Gate(refusal))),
    };
    // A snapshot, so the undo dispatch never aliases the live journal.
    let recorded = run.journal();
    let standing = || recorded.iter().copied().collect();
    Ok(match ending {
        Ok(Ending::Converged(mut converged)) => {
            converged.journal = standing();
            after(&mut converged, run.mc(), run.kernel());
            RunOutcome::Converged(converged)
        }
        Ok(Ending::Stopped(by)) => RunOutcome::Stopped {
            by,
            standing: standing(),
        },
        Ok(Ending::Late(outcome)) => RunOutcome::Late {
            outcome,
            standing: standing(),
        },
        Err((step, error)) => {
            let disposition = apply_failure_policy(policy, &recorded, run.mc(), run.kernel());
            RunOutcome::Failed {
                step,
                error,
                disposition,
            }
        }
    })
}

/// The passes; a library error is a failure while acting, a refused pass stops the run.
#[allow(clippy::too_many_lines)] // one stage per pass, in the engine's order
fn passes<M: McControl, K: KernelControl>(
    run: &Run<M, K>,
    intent: &Intent,
    compiled: &Compiled,
    config: ConvergeConfig,
    mut before: impl FnMut(Pass),
) -> Result<Ending, (Pass, ActError)> {
    let (mc, kernel) = (run.mc(), run.kernel());
    let plan = &compiled.plan;
    let desired = compiled.desired_topology_root(intent);
    let stop = |by| Ok(Ending::Stopped(by));

    // Grow first: the kernel interface's bind draws its companions from the root pool.
    before(Pass::PoolGrow);
    let grown =
        passes::converge_pools(plan, run, config, PoolPass::Grow).map_err(Pass::PoolGrow.tag())?;
    if grown.stops() {
        return stop(Stopped::Pools(grown));
    }
    before(Pass::Ports);
    let outcome = passes::ensure(&desired, run, config).map_err(Pass::Ports.tag())?;
    if outcome.stops() {
        return stop(Stopped::Ports(outcome));
    }
    before(Pass::Containers);
    let containers =
        passes::converge_containers(plan, run, config).map_err(Pass::Containers.tag())?;
    if containers.stops() {
        return stop(Stopped::Containers(containers));
    }
    before(Pass::Population);
    let population =
        passes::converge_population(plan, run, config).map_err(Pass::Population.tag())?;
    if population.stops() {
        return stop(Stopped::Population(population));
    }
    before(Pass::Links);
    let links = passes::converge_links(plan, run, config).map_err(Pass::Links.tag())?;
    if links.stops() {
        return stop(Stopped::Links(links));
    }
    before(Pass::Switches);
    let switches = passes::converge_switches(plan, run, config).map_err(Pass::Switches.tag())?;
    if switches.stops() {
        return stop(Stopped::Switches(switches));
    }
    before(Pass::Demuxes);
    let demuxes = passes::converge_demuxes(plan, run, config).map_err(Pass::Demuxes.tag())?;
    if demuxes.stops() {
        return stop(Stopped::Demuxes(demuxes));
    }
    before(Pass::ContainerPrune);
    let pruned_containers =
        passes::prune_containers(plan, run, config).map_err(Pass::ContainerPrune.tag())?;
    if pruned_containers.stops() {
        return stop(Stopped::ContainerPrune(pruned_containers));
    }
    // Demuxes first: teardown reverses create, and the demux converged last
    // (bead dpaa2-controlplane-17y.28).
    before(Pass::DemuxPrune);
    let demux_prune = passes::prune_family(plan, mc, kernel, config, Family::Dpdmux, |mc, o| {
        mc.destroy_dpdmux(None, o)
    })
    .map_err(Pass::DemuxPrune.tag())?;
    if demux_prune.stops() {
        return stop(Stopped::FamilyPrune(demux_prune));
    }
    before(Pass::SwitchPrune);
    let switch_prune = passes::prune_family(plan, mc, kernel, config, Family::Dpsw, |mc, o| {
        mc.destroy_dpsw(None, o)
    })
    .map_err(Pass::SwitchPrune.tag())?;
    if switch_prune.stops() {
        return stop(Stopped::FamilyPrune(switch_prune));
    }
    before(Pass::RootDpniPrune);
    let root_dpnis =
        passes::prune_root_dpnis(plan, run, config).map_err(Pass::RootDpniPrune.tag())?;
    if root_dpnis.stops() {
        return stop(Stopped::RootDpniPrune(root_dpnis));
    }
    // Shrink last, once every consumer that drew the pool is gone.
    before(Pass::PoolShrink);
    let shrunk = passes::converge_pools(plan, run, config, PoolPass::Shrink)
        .map_err(Pass::PoolShrink.tag())?;
    if shrunk.stops() {
        return stop(Stopped::Pools(shrunk));
    }
    // Root capacity is grow-only: the surplus these reads find stays until a reboot (ADR-0020).
    before(Pass::PoolRead);
    let pools = passes::plan_pools(plan, mc).map_err(Pass::PoolRead.tag())?;
    before(Pass::PopulationRead);
    let population =
        passes::plan_population(plan, mc, kernel).map_err(Pass::PopulationRead.tag())?;
    if let Outcome::DeadlineExceeded { .. } = outcome {
        return Ok(Ending::Late(outcome));
    }
    before(Pass::Observe);
    let observed = passes::observe(mc, kernel).map_err(Pass::Observe.tag())?;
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

// Which outcome of each pass stops the run: a refusal that names at least one reason. A deadline
// on the ports does not stop it, as the later passes still run.

impl PoolOutcome {
    fn stops(&self) -> bool {
        match self {
            Self::Converged => false,
            Self::DisruptionRefused { .. } | Self::ShrinkRefused { .. } => true,
        }
    }
}

impl Outcome {
    fn stops(&self) -> bool {
        match self {
            Self::Converged | Self::DeadlineExceeded { .. } => false,
            Self::DisruptionRefused { .. } => true,
            Self::RebuildRefused { refusals } => !refusals.is_empty(),
        }
    }
}

impl ContainerOutcome {
    fn stops(&self) -> bool {
        match self {
            Self::Converged => false,
            Self::DisruptionRefused { .. } => true,
        }
    }
}

impl PopulationOutcome {
    fn stops(&self) -> bool {
        match self {
            Self::Converged => false,
            Self::DisruptionRefused { .. }
            | Self::DriftRefused { .. }
            | Self::ShrinkRefused { .. } => true,
        }
    }
}

impl LinkOutcome {
    fn stops(&self) -> bool {
        match self {
            Self::Converged => false,
            Self::DisruptionRefused { .. } => true,
            Self::RewireRefused { refusals } => !refusals.is_empty(),
        }
    }
}

impl SwitchOutcome {
    fn stops(&self) -> bool {
        match self {
            Self::Converged => false,
            Self::DisruptionRefused { .. } => true,
        }
    }
}

impl DemuxOutcome {
    fn stops(&self) -> bool {
        match self {
            Self::Converged => false,
            Self::DisruptionRefused { .. } | Self::Refused { .. } => true,
            Self::Unobservable { labels } => !labels.is_empty(),
        }
    }
}

impl PruneOutcome {
    fn stops(&self) -> bool {
        match self {
            Self::Clean | Self::ReportOnly { .. } | Self::Pruned { .. } => false,
            Self::DisruptionRefused { .. } | Self::Refused { .. } => true,
        }
    }
}

impl FamilyPruneOutcome {
    fn stops(&self) -> bool {
        match self {
            Self::Clean { .. } | Self::ReportOnly { .. } | Self::Pruned { .. } => false,
            Self::DisruptionRefused { .. } => true,
        }
    }
}

impl RootDpniPruneOutcome {
    fn stops(&self) -> bool {
        match self {
            Self::Clean | Self::ReportOnly { .. } | Self::Pruned { .. } => false,
            Self::DisruptionRefused { .. } => true,
        }
    }
}

#[cfg(test)]
mod tests {
    use dpaa2_api::contract::fake::FakeBackend;
    use dpaa2_api::core::model::{DpmacId, MacMode};
    use dpaa2_api::core::types::ConstructName;
    use dpaa2_api::intent::{Dataplane, Isolation, Port, Tenant, TenantRef};
    use dpaa2_api::plan::Class;
    use dpaa2_api::testkit::ref_inventory;

    use super::*;

    fn board() -> FakeBackend {
        FakeBackend::new().with_inventory(ref_inventory(16))
    }

    // An isolated router tenant with two ports, as the engine's container tests declare it.
    fn router() -> Intent {
        let port = |name: ConstructName, dpmac: u32| Port {
            name,
            dpmac: DpmacId::new(dpmac),
            rate: 10_000,
            tenant: TenantRef::from_name("router".into()),
            mac: None,
            mac_mode: MacMode::Assert,
            renamed: None,
        };
        Intent {
            tenants: vec![Tenant {
                name: "router".into(),
                dataplane: Dataplane::UserspacePoll,
                max_cores: 16,
                isolation: Isolation::Isolated,
                renamed: None,
                priority: None,
            }],
            ports: vec![port("wan0".into(), 7), port("wan1".into(), 9)],
            ..Intent::empty()
        }
    }

    fn allow(allow: Class) -> ConvergeConfig {
        ConvergeConfig {
            allow,
            ..ConvergeConfig::default()
        }
    }

    fn run(mc: FakeBackend, intent: Intent, config: ConvergeConfig) -> (RunOutcome, Vec<Pass>) {
        let mut announced = Vec::new();
        let run = converge(
            Run::new(mc, board(), FakeBackend::DEFAULT_ROOT),
            intent,
            config,
            FailurePolicy::Rollback,
            |step| announced.push(step),
            |_, _, _| {},
        )
        .expect("the gate reads the board");
        (run, announced)
    }

    #[test]
    fn a_converged_run_announces_every_step_in_pass_order() {
        let (run, announced) = run(board(), router(), allow(Class::Disruptive));
        assert!(matches!(&run, RunOutcome::Converged(converged) if !converged.journal.is_empty()));
        assert_eq!(announced, Pass::ALL);
    }

    #[test]
    fn a_refused_verb_fails_the_run_in_its_step_under_the_policy() {
        let mc = board().with_dprc_create_refusal(Error::Backend("no container".to_owned()));
        let (run, announced) = run(mc, router(), allow(Class::Disruptive));
        let RunOutcome::Failed {
            step,
            error,
            disposition,
        } = run
        else {
            panic!("a refused create fails the run, got {run:?}");
        };
        assert_eq!(step, Pass::Containers);
        assert!(
            error.act.is_some(),
            "the failure names the act it attempted"
        );
        assert!(matches!(disposition, FailureDisposition::RolledBack(_)));
        // No step after the failed one runs.
        assert_eq!(announced, Pass::ALL[..3]);
    }

    #[test]
    fn a_refusing_pass_stops_the_run_with_what_stands() {
        let (run, announced) = run(board(), router(), allow(Class::Hitless));
        let RunOutcome::Stopped { by, standing } = run else {
            panic!("a disruptive container under a hitless allow stops the run, got {run:?}");
        };
        assert!(matches!(
            by,
            Stopped::Containers(ContainerOutcome::DisruptionRefused { .. })
        ));
        // The passes before it had nothing to do.
        assert_eq!(standing, []);
        assert_eq!(announced, Pass::ALL[..3]);
    }
}
