//! The frontend side of a run: the intent file, the options as the library's configuration, and
//! each step's catalogue words (nested-cli task 3.3; object-mutations task 1.1.2).
//!
//! The library runs the passes; the host `.link` step is left to `systemd service apply`
//! (nested-cli design D13).

use std::path::Path;
use std::time::Duration;

use dpaa2_api::contract::{KernelControl, McControl};
use dpaa2_tools::orchestration::passes::ConvergeConfig;
pub(crate) use dpaa2_tools::orchestration::pipeline::{Converged, Pass, RunOutcome};
use dpaa2_tools::orchestration::run::Run;
use dpaa2_trace::CaptureSource;

use super::super::Convergence;
use crate::configuration::load;
use crate::error::catalogue;
use crate::error::report::Failure;

/// A step's catalogue key and words, the frontend's contract over the library's steps.
pub(crate) trait Catalogued {
    /// The step's key in the catalogue, permanent once shipped.
    fn key(self) -> &'static str;

    /// What the step does, in the catalogue's plain words.
    ///
    /// # Panics
    /// Never: a unit test proves every step is catalogued.
    fn words(self) -> &'static str;
}

impl Catalogued for Pass {
    fn key(self) -> &'static str {
        match self {
            Self::PoolGrow => "pool-grow",
            Self::Ports => "ports",
            Self::Containers => "containers",
            Self::Population => "population",
            Self::Links => "links",
            Self::Switches => "switches",
            Self::Demuxes => "demuxes",
            Self::ContainerPrune => "container-prune",
            Self::DemuxPrune => "demux-prune",
            Self::SwitchPrune => "switch-prune",
            Self::RootDpniPrune => "root-dpni-prune",
            Self::PoolShrink => "pool-shrink",
            Self::PoolRead => "pool-read",
            Self::PopulationRead => "population-read",
            Self::Observe => "observe",
        }
    }

    fn words(self) -> &'static str {
        catalogue::step(self.key()).expect("every step is catalogued")
    }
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

/// Loads the intent and runs the library's passes on the board under the selected options, then
/// `after` on a converged run; a load or gate read failure is a refusal before any command.
pub(crate) fn converge<M: McControl + CaptureSource, K: KernelControl>(
    run: Run<M, K>,
    file: &Path,
    options: &Convergence,
    #[cfg(feature = "board-witness")] hold: Option<Duration>,
    after: &mut impl AfterConverged,
) -> Result<RunOutcome, Failure> {
    let intent = load(file)?;
    let config = ConvergeConfig {
        deadline: Duration::from_secs(options.deadline),
        prune: options.execution.prune,
        allow: options.allow.into(),
        ..ConvergeConfig::default()
    };
    // The witness build holds before the population, after the root grow and the kernel bind
    // (R23; ADR-0024).
    #[cfg(feature = "board-witness")]
    let before = |step| {
        if let (Pass::Population, Some(hold)) = (step, hold) {
            crate::witness::pause(hold);
        }
    };
    #[cfg(not(feature = "board-witness"))]
    let before = |_| {};
    let run = dpaa2_tools::orchestration::pipeline::converge(
        run,
        intent,
        config,
        options.execution.on_failure.into(),
        before,
        |converged, mc, kernel| after.after(converged, mc, kernel),
    )?;
    Ok(run)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::{Catalogued, Pass};
    use crate::error::catalogue;

    #[test]
    fn every_step_has_catalogue_words_and_every_catalogue_step_is_a_step() {
        for step in Pass::ALL {
            assert!(!step.words().is_empty(), "{step:?}");
        }
        let keys: BTreeSet<&str> = Pass::ALL.iter().map(|step| step.key()).collect();
        assert_eq!(keys, catalogue::steps().collect());
    }
}
