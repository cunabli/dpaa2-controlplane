// ponytail: flat commands print directly; each is ported to the context's streams when its nested command lands, and this file goes at nested-cli task 5.9
//! The flat `dpaa2ctl` commands, removed when the nested commands replace them (nested-cli task 5.9).
//!
//! Wires the TOML config frontend, the pure reconciler, and the `restool`/sysfs
//! backend into the four operator surfaces: `scan`, `ensure`, `status`, and
//! `dry-run` (proposal). A single `ensure` invocation runs to completion.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::rc::Rc;
use std::time::Duration;

use clap::{Subcommand, ValueEnum};
use dpaa2_api::contract::{JournalHandle, KernelControl, McControl, Recording};
use dpaa2_api::core::error::Error;
use dpaa2_api::core::family::Family;
use dpaa2_api::core::model::DprcId;
use dpaa2_api::families::dpio::SeatDisposition;
use dpaa2_api::families::pool_lifecycle::PoolDisposition;
use dpaa2_api::intent::Intent;
use dpaa2_api::intent::refuse::Compiled;
use dpaa2_api::plan::Class;
use dpaa2_api::plan::reconcile::{ReconcileOptions, reconcile_with};
use dpaa2_api::plan::rollback::{FailurePolicy, RunJournal};
use dpaa2_api::plan::rollback_exec::apply_failure_policy;
use dpaa2_mc::{Backend, LEDGER_PROJECTION};
use dpaa2_tools::engine::{
    self, ContainerOutcome, ConvergeConfig, DemuxOutcome, FamilyPruneOutcome, LinkOutcome, Outcome,
    PoolOutcome, PoolPass, PopulationOutcome, PruneOutcome, RootDpniPruneOutcome, SwitchOutcome,
};
use dpaa2_tools::{Gate, StatusReport, link, status};
use dpaa2_trace::CaptureSource;

use crate::board::{BoardProvider, BoardVisitor, SeatFailure};
use crate::cli::SouthboundArg;
use crate::context::Context;
use crate::error::exit::Exit;
use crate::error::report::Failure;
use crate::render;
use crate::report::Format;

/// The `--allow` gate value (ADR-0015 decision 12): the maximum disruption class an
/// `ensure` run may actuate. A CLI-side mirror of [`Class`] so `dpaa2-api` stays free
/// of the `clap` dependency; disruptive is never implied, so the default is `hitless`.
#[derive(Clone, Copy, Debug, Default, ValueEnum)]
pub(crate) enum AllowArg {
    #[default]
    #[value(help = "Only set-label relabels and attribute asserts (the default)")]
    Hitless,
    #[value(help = "Also an externally-held name change (a netdev rename)")]
    Boundary,
    #[value(help = "Also destroy/create, link flap, disconnect, rewire")]
    Disruptive,
}

impl From<AllowArg> for Class {
    fn from(a: AllowArg) -> Self {
        match a {
            AllowArg::Hitless => Class::Hitless,
            AllowArg::Boundary => Class::Boundary,
            AllowArg::Disruptive => Class::Disruptive,
        }
    }
}

/// The `--on-failure` mid-run failure policy (plan-rollback design D6): what a run does when a verb
/// fails mid-run. A CLI-side mirror of [`FailurePolicy`] so `dpaa2-api` stays free of the `clap`
/// dependency. The value set grows with the policy enum — the deferred `continue` variant
/// (plan-rollback design D6) lands by adding an arm here.
#[derive(Clone, Copy, Debug, Default, ValueEnum)]
pub(crate) enum OnFailureArg {
    #[default]
    #[value(help = "Unwind this run's recorded actuations in reverse order (the default)")]
    Rollback,
    #[value(help = "Stop the run and leave the executed prefix standing for the next run")]
    Abort,
}

impl From<OnFailureArg> for FailurePolicy {
    fn from(a: OnFailureArg) -> Self {
        match a {
            OnFailureArg::Rollback => FailurePolicy::Rollback,
            OnFailureArg::Abort => FailurePolicy::Abort,
        }
    }
}

#[derive(Subcommand, Debug)]
pub(crate) enum Command {
    #[command(about = "Observe and print the current MC/kernel state")]
    Scan,
    #[command(about = "Reconcile the system toward the desired topology")]
    Ensure {
        #[arg(
            long,
            default_value_t = 30,
            help = "Overall convergence budget, in seconds"
        )]
        deadline: u64,
        // Tear down declared-absent ports and, behind `--allow disruptive`,
        // undeclared containers — the tool's most destructive act
        // (dprc-hardening design D8).
        #[arg(
            long,
            help = "Tear down declared-absent ports and, behind `--allow disruptive`, undeclared \
                    containers, the tool's most destructive act"
        )]
        prune: bool,
        // Maximum disruption class the run may actuate (ADR-0015 decision 12); a
        // plan whose headline exceeds it is refused, changing nothing. Disruptive is
        // never implied.
        #[arg(
            long,
            value_enum,
            default_value_t = AllowArg::Hitless,
            help = "Maximum disruption class the run may actuate; a plan whose headline exceeds \
                    it is refused, changing nothing. Disruptive is never implied"
        )]
        allow: AllowArg,
        #[arg(long, help = "Skip generating and reloading `systemd.link` files")]
        no_link: bool,
        #[arg(
            long,
            default_value = link::RUNTIME_NETWORK_DIR,
            help = "Directory to write generated `.link` files into"
        )]
        link_dir: PathBuf,
        // What a mid-run verb failure does (plan-rollback design D6): `rollback` (default) unwinds
        // this run's recorded actuations in reverse order; `abort` leaves the executed prefix
        // standing for the next run.
        #[arg(
            long,
            value_enum,
            default_value_t = OnFailureArg::Rollback,
            help = "What a mid-run verb failure does: `rollback` (default) unwinds this run's \
                    recorded actuations in reverse order; `abort` leaves the executed prefix \
                    standing for the next run"
        )]
        on_failure: OnFailureArg,
    },
    #[command(about = "Block until the MC firmware answers an MC command, or timeout")]
    WaitReady {
        #[arg(
            long,
            default_value_t = 60,
            help = "Maximum seconds to wait for the MC to become responsive"
        )]
        timeout: u64,
    },
    #[command(about = "Print each managed port's lifecycle and the delta from desired")]
    Status {
        // Also print a read-only per-port detail block: arbitration, the MAC relation,
        // the link carrier, and the vocabulary counters (provisioning-cli spec).
        // Display-only — no value shown gates convergence or changes the exit code.
        #[arg(
            long,
            help = "Also print a read-only per-port detail block: arbitration, the MAC relation, \
                    the link carrier, and the vocabulary counters. Display-only - no value \
                    shown gates convergence or changes the exit code"
        )]
        detail: bool,
    },
    #[command(about = "Print the plan reconcile would execute; change nothing")]
    DryRun {
        // Tear down declared-absent ports and, behind `--allow disruptive`,
        // undeclared containers — the tool's most destructive act
        // (dprc-hardening design D8).
        #[arg(
            long,
            help = "Tear down declared-absent ports and, behind `--allow disruptive`, undeclared \
                    containers, the tool's most destructive act"
        )]
        prune: bool,
        // The mid-run failure policy to preview beside the plan (plan-rollback design D6); a
        // dry-run actuates nothing, so this only names the disposition the run would execute under.
        #[arg(
            long,
            value_enum,
            default_value_t = OnFailureArg::Rollback,
            help = "The mid-run failure policy to preview beside the plan; a dry-run actuates \
                    nothing, so this only names the disposition the run would execute under"
        )]
        on_failure: OnFailureArg,
    },
}

/// The flat commands' row in the root table takes `Command` as its arguments.
pub(crate) type Arguments = Command;

/// Runs one flat command on the board the context's provider seats. It writes its own failures
/// and keeps the exits it had before the five outcomes; this goes at nested-cli task 5.9.
// The signature is the command contract; a flat command never returns a failure.
#[allow(clippy::unnecessary_wraps)]
pub(crate) fn run<P: BoardProvider>(
    command: &Command,
    context: &mut Context<'_, P>,
) -> Result<Exit, Failure> {
    // Refused until each flat command has a report; this goes at nested-cli task 5.9.
    if context.format == Format::Json {
        // A closed stderr is ignored; the exit still says it.
        let _ = writeln!(
            context.stderr,
            "error: this command has no JSON form yet.\n\
             The table form is the default; run it without `--format json`."
        );
        return Ok(Exit::Usage);
    }
    let seated = {
        let context = &*context;
        context.provider.seat(
            &context.container,
            context.southbound,
            Flat { command, context },
        )
    };
    let code = match seated {
        Ok(code) => code,
        Err(SeatFailure::NotSeated(why)) => {
            // A closed stdout is ignored; the exit still says it.
            let _ = writeln!(
                context.stdout,
                "refused: the ledger routes families to the portal, but {why}; nothing ran.\n\
                 re-run with `--southbound restool` to bypass the portal."
            );
            ExitCode::FAILURE
        }
        Err(SeatFailure::Command(error)) => {
            tracing::error!(target: "dpaa2_cli", error = %error, "fatal");
            ExitCode::FAILURE
        }
    };
    // The flat exits are 0, 1 and 2; their numbers are kept.
    Ok(if code == ExitCode::SUCCESS {
        Exit::Done
    } else if code == ExitCode::from(2) {
        Exit::Usage
    } else {
        Exit::No
    })
}

/// The flat command waiting for its seated board.
struct Flat<'a, 'b, P> {
    command: &'a Command,
    context: &'a Context<'b, P>,
}

impl<P> BoardVisitor for Flat<'_, '_, P> {
    fn visit<M: McControl + CaptureSource, K: KernelControl>(
        self,
        mc: M,
        kernel: K,
    ) -> Result<ExitCode, Error> {
        run_with(mc, kernel, self.command, self.context)
    }
}

/// Each family paired with the backend its verbs ride: the ledger's, or restool for every family
/// under the lever (mc-portal-backend task 5.5).
fn southbound_rows(forced: bool) -> Vec<(&'static str, &'static str)> {
    LEDGER_PROJECTION
        .iter()
        .map(|&(family, backend)| {
            let used = if forced || backend == Backend::Restool {
                "restool"
            } else {
                "portal"
            };
            (family.as_str(), used)
        })
        .collect()
}

#[allow(clippy::too_many_lines)] // one linear block per operator subcommand, by design
fn run_with<M: McControl + CaptureSource, K: KernelControl, P>(
    mc: M,
    kernel: K,
    command: &Command,
    context: &Context<'_, P>,
) -> Result<ExitCode, Error> {
    let forced = context.southbound == SouthboundArg::Restool;
    match command {
        Command::Scan => {
            let observed = engine::observe(&mc, &kernel)?;
            println!("{observed:#?}");
            Ok(ExitCode::SUCCESS)
        }
        Command::WaitReady { timeout } => {
            let ready = engine::wait_ready(
                &mc,
                Duration::from_secs(*timeout),
                Duration::from_millis(500),
            )?;
            Ok(if ready {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            })
        }
        Command::Status { detail } => {
            let Some((intent, compiled)) = compile_intent(&mc, &context.config)? else {
                return Ok(ExitCode::FAILURE);
            };
            let desired = compiled.desired_topology_root(&intent);
            let observed = engine::observe(&mc, &kernel)?;
            let report = StatusReport::compute(&desired, &observed);
            print!("{report}");
            // The read-only per-port detail block, computed after reconcile off read-backs
            // (provisioning-cli spec): arbitration, MAC relation, carrier, and the vocabulary
            // counters. Display-only — the exit code stays port-driven, below.
            if *detail {
                // The read-only dpdmux rows across the root and each child container
                // (dpdmux-typestate task 6.1), gathered first: their uplinks feed the port faces.
                let mut demux_rows = status::dpdmux_details(&mc, DprcId::ROOT)?;
                for id in mc.observe_containers()?.keys() {
                    demux_rows.extend(status::dpdmux_details(&mc, *id)?);
                }
                let mux_uplinks = status::mux_uplinks(&demux_rows);
                let details =
                    status::port_details(&mc, &kernel, &desired, &observed, &mux_uplinks)?;
                print!("{}", render::render_port_details(&details));
                // The read-only dpseci detail rows across the root and each observed child
                // container (dpseci-typestate task 4.1): restool-parsed queues/priorities plus
                // the privileged portal options/version, honest-unknown on an unprivileged run.
                // Display-only — the exit code stays port-driven, below.
                let mut dpseci_rows = status::dpseci_details(&mc, DprcId::ROOT)?;
                for id in mc.observe_containers()?.keys() {
                    dpseci_rows.extend(status::dpseci_details(&mc, *id)?);
                }
                print!("{}", render::render_dpseci_details(&dpseci_rows));
                // The read-only dpsw switch detail rows across the root and each observed child
                // container (dpsw-typestate task 5.1): the `dpsw info` attributes, decoded options,
                // and the per-interface endpoint/link/taildrop/counter table, honest-unknown on any
                // absent face. Display-only — the exit code stays port-driven, below.
                let mut dpsw_rows = status::dpsw_details(&mc, DprcId::ROOT)?;
                for id in mc.observe_containers()?.keys() {
                    dpsw_rows.extend(status::dpsw_details(&mc, *id)?);
                }
                print!("{}", render::render_dpsw_details(&dpsw_rows));
                // Display-only — the exit code stays port-driven, below.
                print!("{}", render::render_demux_details(&demux_rows));
                // The read-only dpni↔dpni link rows and standing obligation rows (cross-dprc-links task 5.5):
                // endpoints and connection state from dprc_get_connection, honest-unknown on an
                // unavailable read. Display-only — the exit code stays port-driven, below.
                let link_rows = engine::link_rows(&compiled.plan, &mc)?;
                let obligations = engine::link_obligations(&compiled.plan, &mc, &kernel)?;
                print!("{}", render::render_link_detail(&link_rows, &obligations));
            }
            // The root-scope pool drift per family, read-only off the board (pool-objects task
            // 3.4): observed-vs-derived counts and the disposition convergence would take.
            // Reported alongside the port lifecycle; the exit code stays port-driven.
            let pools = engine::plan_pools(&compiled.plan, &mc)?;
            print!("{}", render::render_pool_drift(&compiled.plan, &pools));
            // The child-population census the same run would drive, read-only off the board
            // (pool-objects design D11): per-child dpni arity, trio counts, dpio seats, and the
            // VFIO bind. Reported alongside the port lifecycle; the exit code stays port-driven.
            let population = engine::plan_population(&compiled.plan, &mc, &kernel)?;
            print!("{}", render::render_population(&population));
            Ok(if report.has_diverged() {
                ExitCode::FAILURE
            } else {
                ExitCode::SUCCESS
            })
        }
        Command::DryRun { prune, on_failure } => {
            print!(
                "{}",
                render::render_southbound(forced, &southbound_rows(forced))
            );
            let Some((intent, compiled)) = compile_intent(&mc, &context.config)? else {
                return Ok(ExitCode::FAILURE);
            };
            let desired = compiled.desired_topology_root(&intent);
            let observed = engine::observe(&mc, &kernel)?;
            let plan = reconcile_with(
                &desired,
                &observed,
                ReconcileOptions { prune: *prune },
                &std::collections::BTreeSet::new(),
            );
            print!(
                "{}",
                render::render_dry_run(&compiled.plan, &compiled.warnings, &plan)
            );
            // The admission verdict beside the plan (resource-aware-orchestration task 5.1): the gross draw against each observed budget, judged read-only — a dry-run never dispatches.
            let (admission, pool_drift, switch_work) = engine::plan_admission(&compiled.plan, &mc)?;
            print!("{}", render::render_admission(&admission));
            // The child-DPRC (consumer container) convergence the same run would drive,
            // re-observed off the board (design D2; ADR-0002; DPRC-I6): container-only steps and
            // per-object provenance, alongside the port families above.
            let containers = engine::plan_containers(&compiled.plan, &mc)?;
            print!(
                "{}",
                render::render_container_convergence(&compiled.plan, &containers)
            );
            // The undeclared-consumer prune report (dprc-encapsulation task 4.3),
            // classified read-only off the board — a dry-run dispatches nothing.
            let prune = engine::plan_prune_report(&compiled.plan, &mc)?;
            print!("{}", render::render_prune(&prune));
            // The root-scope pool convergence the same run would drive, censused read-only off
            // the board (pool-objects task 3.4): per-family observed-vs-derived counts, the
            // class-gated disposition, and each family's provenance — a dry-run dispatches nothing.
            print!("{}", render::render_pool_drift(&compiled.plan, &pool_drift));
            // The child-population census the same run would drive, read-only off the board
            // (pool-objects design D11): per-child dpni arity, its trio/dpio counts and the VFIO
            // bind — a dry-run dispatches nothing, so every child a converged board holds renders
            // an empty, hitless plan.
            let population = engine::plan_population(&compiled.plan, &mc, &kernel)?;
            print!("{}", render::render_population(&population));
            // The dpni↔dpni link transitions the same run would execute, planned read-only off the
            // board (cross-dprc-links task 5.5): each connect with its class and link-edge
            // provenance — the exact transition `ensure` actuates, a dry-run dispatches nothing.
            let links = engine::plan_links(&compiled.plan, &mc)?;
            print!("{}", render::render_links(&compiled.plan, &links));
            // The switch create/recreate verdicts the same run would judge, read-only off the
            // board (dpsw-hardening task 5.1): each dpsw's verdict with its class and provenance —
            // the exact set `ensure` judges, a dry-run dispatches nothing.
            print!("{}", render::render_switches(&compiled.plan, &switch_work));
            // The shared-uplink verdicts the same run would judge, read-only off the board
            // (dpdmux-typestate task 6.2; provisioning-cli delta): each demux's steps with their
            // classes, its refusal, or judges-nothing — the exact verdicts `ensure` judges, a
            // dry-run dispatches nothing.
            let demuxes = engine::plan_demuxes(&compiled.plan, &mc)?;
            print!("{}", render::render_demuxes(&compiled.plan, &demuxes));
            // The mid-run failure policy the run would execute under, previewed last; a dry-run
            // actuates nothing, so this only names the disposition (plan-rollback design D6).
            print!("{}", render::render_failure_policy((*on_failure).into()));
            Ok(ExitCode::SUCCESS)
        }
        Command::Ensure {
            deadline,
            prune,
            allow,
            no_link,
            link_dir,
            on_failure,
        } => {
            print!(
                "{}",
                render::render_southbound(forced, &southbound_rows(forced))
            );
            Ok(run_ensure(
                mc,
                kernel,
                context,
                *deadline,
                *prune,
                *allow,
                *no_link,
                link_dir,
                *on_failure,
            ))
        }
    }
}

/// Runs one `ensure` under the recording layer and the run's mid-run failure policy
/// (plan-rollback design D3/D6). It wraps both composed backends in one [`Recording`] so the
/// run journals its actuations, then runs `ensure`; a mid-run verb error — the one seam every
/// converge phase's `?` bubbles to — applies the planning-time policy over the journal here,
/// not per phase. The policy is the `--on-failure` flag's value, threaded from the `ensure` arm.
#[allow(clippy::too_many_arguments)]
fn run_ensure<M: McControl + CaptureSource, K: KernelControl, P>(
    mc: M,
    kernel: K,
    context: &Context<'_, P>,
    deadline: u64,
    prune: bool,
    allow: AllowArg,
    no_link: bool,
    link_dir: &Path,
    on_failure: OnFailureArg,
) -> ExitCode {
    let journal: JournalHandle = Rc::new(RefCell::new(RunJournal::new()));
    let policy: FailurePolicy = on_failure.into();
    let mc = Recording::new(mc, Rc::clone(&journal));
    let kernel = Recording::new(kernel, Rc::clone(&journal));
    match ensure(
        &mc, &kernel, context, deadline, prune, allow, no_link, link_dir,
    ) {
        Ok(code) => code,
        // The next level-triggered loop re-observes and re-judges (plan-rollback design D6).
        Err(failure) => {
            // Snapshot the journal so the executor's undo dispatch never aliases the live handle.
            let recorded = journal.borrow().clone();
            let disposition = apply_failure_policy(policy, &recorded, &mc, &kernel);
            print!(
                "{}",
                render::render_failure_disposition(&failure, &disposition)
            );
            ExitCode::FAILURE
        }
    }
}

#[allow(clippy::too_many_arguments)]
#[allow(clippy::too_many_lines)] // one linear stage per convergence phase, by design
fn ensure<M: McControl, K: KernelControl, P>(
    mc: &M,
    kernel: &K,
    context: &Context<'_, P>,
    deadline: u64,
    prune: bool,
    allow: AllowArg,
    no_link: bool,
    link_dir: &Path,
) -> Result<ExitCode, Error> {
    // The test-only pre-child-population hold is parsed at startup so a malformed value refuses before any verb (bead dpaa2-controlplane-lah.30).
    let test_hold = match engine::test_hold_from_env() {
        Ok(hold) => hold,
        Err(refusal) => {
            println!("refused: {refusal}");
            return Ok(ExitCode::FAILURE);
        }
    };
    // Compile, the completeness guard (ADR-0023 "no dead family": a construct no pass reifies
    // is refused, never dropped), then admission (ADR-0023 design D5) — all before any verb.
    // Admission is advisory: the firmware's dispatch-time budget stays the truth (ADR-0023 design D7).
    let intent = dpaa2_config::load(&context.config)?;
    let (intent, compiled) = match dpaa2_tools::ensure_gate(mc, intent)? {
        Gate::Admitted(intent, compiled) => (intent, compiled),
        Gate::Refused(refusal) => {
            print!("{}", render::render_gate_refusal(&refusal));
            return Ok(ExitCode::FAILURE);
        }
    };
    // Warnings are named on stderr so the executed plan on stdout stays clean; the
    // dry-run text carries the same set inline (design D2/D3; ADR-0002).
    let warnings = render::render_warnings(&compiled.warnings);
    if !warnings.is_empty() {
        eprint!("{warnings}");
    }
    // The root slice feeds the port loop: only root-planned dpnis actuate here, and a child
    // tenant's dpni is left for the population pass, never created in dprc.1 (pool-objects
    // design D11; bead dpaa2-controlplane-960.24 routed dry-run/status, this closes ensure).
    let desired = compiled.desired_topology_root(&intent);

    let cfg = ConvergeConfig {
        deadline: Duration::from_secs(deadline),
        prune,
        allow: allow.into(),
        ..ConvergeConfig::default()
    };

    // Grow the root's shared pool capacity FIRST (pool-objects design D3/D10, the grow half):
    // the kernel interface's dpaa2-eth bind draws dpbp/dpio/dpcon and a dpmcp from the root pool,
    // so the companions must exist before the port loop binds. The shrink half runs LAST, after
    // consumer teardown — grow-first, shrink-last (the teardown walk). A refusal exits non-zero.
    if let Some(code) = report_pool_outcome(
        &engine::converge_pools(&compiled.plan, mc, cfg, PoolPass::Grow)?,
        "grow",
    ) {
        return Ok(code);
    }

    let outcome = engine::ensure(&desired, mc, kernel, cfg)?;

    // A refused run changed nothing, so write no `.link` files either.
    if let Outcome::DisruptionRefused { headline, allowed } = &outcome {
        println!(
            "{}",
            gate_refusal_message("this plan's headline is", *headline, *allowed, false)
        );
        return Ok(ExitCode::FAILURE);
    }

    if let Outcome::RebuildRefused { refusals } = &outcome {
        print_rebuild_refusals(refusals);
        return Ok(ExitCode::FAILURE);
    }

    // Converge the child-DPRC containers declared consumers own (design D2 (ADR-0002); reconciler
    // delta). Container-only: this creates each consumer's DPRC, no companion/dpni
    // steps. A refusal exits non-zero with the discriminated cause, changing nothing.
    match engine::converge_containers(&compiled.plan, mc, cfg)? {
        ContainerOutcome::Converged => {}
        ContainerOutcome::DisruptionRefused { headline, allowed } => {
            println!(
                "{}",
                gate_refusal_message(
                    "a consumer container plan's headline is",
                    headline,
                    allowed,
                    false
                )
            );
            return Ok(ExitCode::FAILURE);
        }
    }

    // Populate each declared child container after it exists (pool-objects design D11;
    // system-integration req 1): per-port child dpnis with plan-derived arity, their dpmac
    // connect, the derived companions and dpio seats, then the VFIO handoff. A drift inside a
    // bound child or an over-allow headline exits non-zero, changing nothing.
    // The ADR-0024 witness's ordering hook holds here, after the root grow and kernel bind (bead dpaa2-controlplane-lah.30).
    if let Some(hold) = test_hold {
        engine::run_test_hold(hold);
    }
    if let Some(code) = run_population(mc, kernel, &compiled.plan, cfg)? {
        return Ok(code);
    }

    // Wire every declared dpni↔dpni link after both ends' containers are populated (cross-dprc-links task 5.2;
    // reconciler delta): resolve each end, create absent root ends, connect at the common ancestor, then plug
    // the root ends. A rewire or over-allow refusal exits non-zero, changing nothing.
    if let Some(code) = run_links(mc, &compiled.plan, cfg)? {
        return Ok(code);
    }

    // Converge each kernel-forwarded switched domain after the links (dpsw-typestate task 6.4):
    // the member dpnis exist by now, so each root dpsw is created (or destroy-and-recreated on
    // cfg drift) in the baseline recipe order — sever-first on interposition, then create →
    // connect ports → plug last. A create/recreate over-allow refusal exits non-zero.
    if let Some(code) = run_switches(mc, kernel, &compiled.plan, cfg)? {
        return Ok(code);
    }

    // Converge each shared uplink after the switched domains (dpdmux-typestate task 4.2): the
    // consumer dpnis exist by now, so the typed plan's steps run in its own order. A drift or
    // illegal-edge refusal, an over-allow headline, or an unobservable demux exits non-zero.
    if let Some(code) = run_demuxes(mc, kernel, &compiled.plan, cfg)? {
        return Ok(code);
    }

    // Prune undeclared consumer containers under the double gate (dprc-encapsulation task 4.3).
    // A separate pass so an empty intent still prunes; the report is printed before the
    // outcome, and a below-disruptive refusal exits non-zero, changing nothing.
    match engine::prune_containers(&compiled.plan, mc, kernel, cfg)? {
        PruneOutcome::Clean => {}
        PruneOutcome::ReportOnly { items } | PruneOutcome::Pruned { items } => {
            print!("{}", render::render_prune(&items));
        }
        PruneOutcome::DisruptionRefused {
            headline,
            allowed,
            items,
        } => {
            print!("{}", render::render_prune(&items));
            println!(
                "{}",
                gate_refusal_message(
                    "pruning an undeclared container is",
                    headline,
                    allowed,
                    true
                )
            );
            return Ok(ExitCode::FAILURE);
        }
        // A locked or still-plugged candidate could not be torn down; it survives (docs/baseline/dprc.md DPRC-I11 lock face / DPRC-I2).
        PruneOutcome::Refused { id, attribution } => {
            println!("refused: undeclared container {id} could not be pruned: {attribution}");
            return Ok(ExitCode::FAILURE);
        }
    }

    // Prune undeclared managed-labelled root dpdmuxes first: teardown reverses create, and the demux converged last, its downlinks facing root dpnis (bead dpaa2-controlplane-17y.28).
    // Root only: a child-container destroy exits 0 while the object survives (DPDMUX-I7), and an
    // undeclared container takes its demux with it; the companion dpmcp stays as grow-only residue (ADR-0020).
    if let Some(code) = report_family_prune(&engine::prune_family(
        &compiled.plan,
        mc,
        kernel,
        cfg,
        Family::Dpdmux,
        |mc, o| mc.destroy_dpdmux(None, o),
    )?) {
        return Ok(code);
    }

    // Prune undeclared managed-labelled root dpsws under the double gate, BEFORE the root-dpni
    // prune (dpsw-typestate task 6.4): each is unbound then destroyed; its pool companions return
    // to the free pool as grow-only residue, never unplugged here (ADR-0020). A survivor or
    // over-allow refusal exits non-zero. No port disconnects: connected endpoints are no obstacle
    // to destroy (baseline).
    if let Some(code) = report_family_prune(&engine::prune_family(
        &compiled.plan,
        mc,
        kernel,
        cfg,
        Family::Dpsw,
        |mc, o| mc.destroy_dpsw(None, o),
    )?) {
        return Ok(code);
    }

    // Prune undeclared managed-labelled root dpnis under the same double gate (pool-objects design D10/D11).
    // A root kernel interface is a consumer that draws the pool, so it is torn down here — after
    // containers, before the pool shrink — so the shrink reclaims the capacity it drew.
    if let Some(code) =
        report_root_dpni_prune(&engine::prune_root_dpnis(&compiled.plan, mc, kernel, cfg)?)
    {
        return Ok(code);
    }

    // Shrink/prune the root pool LAST (pool-objects design D3/D10, the shrink half): every
    // consumer that drew it has been torn down above, so a free-only shrink reclaims the surplus
    // and prunes the foreign objects — the teardown walk reaches the pool it could not before.
    if let Some(code) = report_pool_outcome(
        &engine::converge_pools(&compiled.plan, mc, cfg, PoolPass::Shrink)?,
        "shrink",
    ) {
        return Ok(code);
    }

    // Grow-only capacity renders as typed reboot-required residue on ensure too: each root family's managed surplus and the dpio seats (ADR-0020; ADR-0003 §7).
    let residue_drift = engine::plan_pools(&compiled.plan, mc)?;
    for f in &residue_drift.families {
        if let PoolDisposition::RebootRequired(residue) = f.residue() {
            println!("residue: {residue}");
        }
    }
    if let SeatDisposition::RebootRequired(residue) = residue_drift.dpio_disposition() {
        println!("residue: {residue}");
    }
    // The child half: each VFIO child's seat surplus is the same grow-only residue (pool-objects design D4/D10).
    for cp in engine::plan_population(&compiled.plan, mc, kernel)? {
        if let SeatDisposition::RebootRequired(residue) = cp.dpio_disposition() {
            println!("residue: {residue}");
        }
    }

    // Apply stable names *after* convergence: the matchable MAC lives on the DPNI,
    // which does not exist until provisioning creates it. `link::apply` writes the
    // `.link` files from the now-known DPNI MACs and re-triggers udev so the rename
    // takes effect this boot (system-integration spec).
    if !no_link {
        let observed = engine::observe(mc, kernel)?;
        link::apply(&desired, &observed, link_dir)?;
    }

    match outcome {
        Outcome::Converged => Ok(ExitCode::SUCCESS),
        Outcome::DeadlineExceeded { unconverged } => {
            tracing::error!(?unconverged, "did not converge before deadline");
            Ok(ExitCode::FAILURE)
        }
        // Handled above (returns before link application); listed for exhaustiveness.
        Outcome::DisruptionRefused { .. } | Outcome::RebuildRefused { .. } => Ok(ExitCode::FAILURE),
    }
}

/// The one ADR-0015 decision-12 gate refusal message every convergence/teardown stage shares:
/// the plan's `what` exceeds the run's `--allow` ceiling, so nothing actuates until a wider
/// re-run. `needs_prune` prefixes `--prune ` on the pruning stages. Only this law's text is
/// shared — the six outcome enums stay distinct, since each carries a different refusal payload.
fn gate_refusal_message(what: &str, headline: Class, allowed: Class, needs_prune: bool) -> String {
    let flag = if needs_prune { "--prune " } else { "" };
    format!(
        "refused: {what} `{headline}`, but the run allows only up to `{allowed}`.\nre-run with \
         `{flag}--allow={headline}` to actuate it (disruptive is never implied)."
    )
}

/// Prints each refused same-run rebuild — port, dpni, and the diverging projection fields with desired vs observed (pool-objects design D12; ADR-0008 §9).
fn print_rebuild_refusals(refusals: &[dpaa2_api::plan::RebuildRefusal]) {
    for r in refusals {
        println!(
            "refused: {} on {} read back divergent, so a rebuild would churn live \
             hardware; not actuated.",
            r.dpni, r.port
        );
        for d in &r.diff {
            println!(
                "  {}: desired {}, observed {}",
                d.field, d.desired, d.observed
            );
        }
    }
}

/// Converges the child-container populations, mapping each refusal to its operator message
/// and a non-zero exit (pool-objects design D11). Returns `Some(exit)` on a refusal (nothing
/// further should run), `None` when every child converged.
///
/// # Errors
/// Propagates a backend/kernel read/dispatch error.
fn run_population<M: McControl, K: KernelControl>(
    mc: &M,
    kernel: &K,
    plan: &dpaa2_api::intent::compiled::CompiledPlan,
    cfg: ConvergeConfig,
) -> Result<Option<ExitCode>, Error> {
    match engine::converge_population(plan, mc, kernel, cfg)? {
        PopulationOutcome::Converged => Ok(None),
        PopulationOutcome::DisruptionRefused { headline, allowed } => {
            println!(
                "{}",
                gate_refusal_message("a child population's headline is", headline, allowed, false)
            );
            Ok(Some(ExitCode::FAILURE))
        }
        PopulationOutcome::DriftRefused { residue, .. } => {
            // The --allow flag IS the consent machinery (ADR-0015 decision 12): the residue plus the
            // actionable re-run hint, never a silent rebind.
            print!("{}", render::render_drift_refusal(&residue, cfg.allow));
            Ok(Some(ExitCode::FAILURE))
        }
        PopulationOutcome::ShrinkRefused { label, refusal } => {
            println!("refused: child `{label}`: {refusal}");
            Ok(Some(ExitCode::FAILURE))
        }
    }
}

/// Converges the dpni↔dpni links, mapping each refusal to its operator message and a non-zero
/// exit (cross-dprc-links task 5.2). Returns `Some(exit)` on a refusal (nothing further should
/// run), `None` when every link converged.
///
/// # Errors
/// Propagates a backend read/dispatch error.
fn run_links<M: McControl>(
    mc: &M,
    plan: &dpaa2_api::intent::compiled::CompiledPlan,
    cfg: ConvergeConfig,
) -> Result<Option<ExitCode>, Error> {
    match engine::converge_links(plan, mc, cfg)? {
        LinkOutcome::Converged => Ok(None),
        LinkOutcome::DisruptionRefused { headline, allowed } => {
            println!(
                "{}",
                gate_refusal_message("a link connect's headline is", headline, allowed, false)
            );
            Ok(Some(ExitCode::FAILURE))
        }
        LinkOutcome::RewireRefused { refusals } => {
            for r in &refusals {
                println!("refused: {r}");
            }
            Ok(Some(ExitCode::FAILURE))
        }
    }
}

/// Converges the switched domains, mapping a create/recreate over-allow refusal to its operator
/// message and a non-zero exit (dpsw-typestate task 6.4). Returns `Some(exit)` on a refusal,
/// `None` when every switched domain converged.
///
/// # Errors
/// Propagates a backend/kernel read/dispatch error.
fn run_switches<M: McControl, K: KernelControl>(
    mc: &M,
    kernel: &K,
    plan: &dpaa2_api::intent::compiled::CompiledPlan,
    cfg: ConvergeConfig,
) -> Result<Option<ExitCode>, Error> {
    match engine::converge_switches(plan, mc, kernel, cfg)? {
        SwitchOutcome::Converged => Ok(None),
        SwitchOutcome::DisruptionRefused { headline, allowed } => {
            println!(
                "{}",
                gate_refusal_message("converging a switched domain is", headline, allowed, false)
            );
            Ok(Some(ExitCode::FAILURE))
        }
    }
}

/// Converges the shared uplinks, mapping each refusal or unjudged demux to its operator message
/// and a non-zero exit (dpdmux-typestate task 4.2). Returns `None` when every demux converged.
///
/// # Errors
/// Propagates a backend/kernel read/dispatch error.
fn run_demuxes<M: McControl, K: KernelControl>(
    mc: &M,
    kernel: &K,
    plan: &dpaa2_api::intent::compiled::CompiledPlan,
    cfg: ConvergeConfig,
) -> Result<Option<ExitCode>, Error> {
    match engine::converge_demuxes(plan, mc, kernel, cfg)? {
        DemuxOutcome::Converged => Ok(None),
        DemuxOutcome::DisruptionRefused { headline, allowed } => {
            println!(
                "{}",
                gate_refusal_message("converging a shared uplink is", headline, allowed, false)
            );
            Ok(Some(ExitCode::FAILURE))
        }
        DemuxOutcome::Refused { label, refusal } => {
            println!("refused: shared uplink `{label}`: {refusal}");
            Ok(Some(ExitCode::FAILURE))
        }
        DemuxOutcome::Unobservable { labels } => {
            println!(
                "unjudged: shared uplink(s) {labels:?} read back unobservable; nothing changed for them this run."
            );
            Ok(Some(ExitCode::FAILURE))
        }
    }
}

/// Maps a root-family prune outcome to its operator message and a non-zero exit, or `None` when
/// nothing blocked (dpsw-typestate task 6.4; bead dpaa2-controlplane-17y.28), mirroring
/// [`report_root_dpni_prune`].
fn report_family_prune(outcome: &FamilyPruneOutcome) -> Option<ExitCode> {
    match outcome {
        FamilyPruneOutcome::Clean { .. } | FamilyPruneOutcome::Pruned { .. } => None,
        FamilyPruneOutcome::ReportOnly { family, candidates } => {
            println!(
                "report-only: {} undeclared managed-labelled root {family}(s) {candidates:?} — \
                 re-run with `--prune --allow disruptive` to tear them down.",
                candidates.len()
            );
            None
        }
        FamilyPruneOutcome::DisruptionRefused {
            family,
            headline,
            allowed,
            candidates,
        } => {
            println!(
                "{}",
                gate_refusal_message(
                    &format!(
                        "pruning {} undeclared root {family}(s) {candidates:?} is",
                        candidates.len()
                    ),
                    *headline,
                    *allowed,
                    true
                )
            );
            Some(ExitCode::FAILURE)
        }
    }
}

/// Maps a pool-convergence outcome to its operator message and a non-zero exit, or `None` when
/// the pass converged (pool-objects design D3/D10). `stage` names the half (grow/shrink) in the
/// refusal so the operator sees which one exceeded the gate.
fn report_pool_outcome(outcome: &PoolOutcome, stage: &str) -> Option<ExitCode> {
    match outcome {
        PoolOutcome::Converged => None,
        PoolOutcome::DisruptionRefused { headline, allowed } => {
            println!(
                "{}",
                gate_refusal_message(&format!("root pool {stage} is"), *headline, *allowed, false)
            );
            Some(ExitCode::FAILURE)
        }
        PoolOutcome::ShrinkRefused { refusal } => {
            println!("refused: {refusal}");
            Some(ExitCode::FAILURE)
        }
    }
}

/// Maps a root-dpni prune outcome to its operator message and a non-zero exit, or `None` when
/// nothing blocked (pool-objects design D10/D11). A report-only or refused outcome names the
/// candidates and the missing gate; a clean or pruned outcome proceeds.
fn report_root_dpni_prune(outcome: &RootDpniPruneOutcome) -> Option<ExitCode> {
    match outcome {
        RootDpniPruneOutcome::Clean | RootDpniPruneOutcome::Pruned { .. } => None,
        RootDpniPruneOutcome::ReportOnly { candidates } => {
            println!(
                "report-only: {} undeclared managed-labelled root dpni(s) {candidates:?} — \
                 re-run with `--prune --allow disruptive` to tear them down.",
                candidates.len()
            );
            None
        }
        RootDpniPruneOutcome::DisruptionRefused {
            headline,
            allowed,
            candidates,
        } => {
            println!(
                "{}",
                gate_refusal_message(
                    &format!(
                        "pruning {} undeclared root dpni(s) {candidates:?} is",
                        candidates.len()
                    ),
                    *headline,
                    *allowed,
                    true
                )
            );
            Some(ExitCode::FAILURE)
        }
    }
}

/// The read → complete → compile pipeline `ensure`, `dry-run`, and `status` share
/// (design D2/D10; ADR-0002, restool-baseline; bead gqf.19): loads the declared [`Intent`], reads the board's
/// hardware offer, completes the reserved kernel, then compiles.
///
/// On refusal it prints every rule with its offending construct and returns `Ok(None)`
/// so the caller exits non-zero having changed nothing — no reconcile, no link files
/// (design D9/D10; ADR-0006, restool-baseline). On success it returns the completed intent beside its [`Compiled`]
/// plan, from which the caller projects the [`dpaa2_api::core::model::DesiredTopology`] the
/// reconciler drives. Every intent now goes through `compile`; a kernel-owned,
/// port-only file behaves as before by construction (design D10; restool-baseline).
///
/// # Errors
///
/// Returns an [`Error`] only when the config is unreadable or the board cannot be
/// queried; a *refused* compile is not an error but the printed `Ok(None)` verdict.
fn compile_intent<M: McControl>(
    mc: &M,
    path: &std::path::Path,
) -> Result<Option<(Intent, Compiled)>, Error> {
    match dpaa2_tools::compile_on_board(mc, dpaa2_config::load(path)?)? {
        Gate::Admitted(intent, compiled) => Ok(Some((intent, compiled))),
        Gate::Refused(refusal) => {
            print!("{}", render::render_gate_refusal(&refusal));
            Ok(None)
        }
    }
}

#[cfg(test)]
mod tests {
    use clap::Parser;
    use dpaa2_api::core::model::{DpmacId, MacMode};
    use dpaa2_api::intent::{Intent, Port, TenantRef, kernel_tenant};

    use dpaa2_tools::complete_kernel;

    use super::{Command, OnFailureArg, southbound_rows};
    use crate::cli::{Cli, SouthboundArg};

    /// No flag rides the ledger; `--southbound restool` forces restool on every family row
    /// (mc-portal-backend task 5.5; design D6).
    #[test]
    fn southbound_defaults_to_ledger_and_the_lever_forces_restool() {
        let cli = Cli::try_parse_from(["dpaa2ctl", "dry-run"]).expect("dry-run parses");
        assert_eq!(cli.global.southbound, SouthboundArg::Ledger);
        let cli = Cli::try_parse_from(["dpaa2ctl", "ensure", "--southbound", "restool"])
            .expect("ensure --southbound restool parses");
        assert_eq!(cli.global.southbound, SouthboundArg::Restool);
        assert!(southbound_rows(true).iter().all(|(_, b)| *b == "restool"));
    }

    /// The `--on-failure` flag defaults to rollback on `ensure` (plan-rollback design D6).
    #[test]
    fn ensure_defaults_to_rollback_on_failure() {
        let cli = Cli::try_parse_from(["dpaa2ctl", "ensure"]).expect("ensure parses");
        let Some(crate::cli::Command::Flat(Command::Ensure { on_failure, .. })) = cli.command
        else {
            panic!("expected the ensure subcommand");
        };
        assert!(matches!(on_failure, OnFailureArg::Rollback));
    }

    /// The `--on-failure` flag defaults to rollback on `dry-run` (plan-rollback design D6).
    #[test]
    fn dry_run_defaults_to_rollback_on_failure() {
        let cli = Cli::try_parse_from(["dpaa2ctl", "dry-run"]).expect("dry-run parses");
        let Some(crate::cli::Command::Flat(Command::DryRun { on_failure, .. })) = cli.command
        else {
            panic!("expected the dry-run subcommand");
        };
        assert!(matches!(on_failure, OnFailureArg::Rollback));
    }

    /// `--on-failure=abort` parses on `ensure` (plan-rollback design D6).
    #[test]
    fn ensure_accepts_abort_on_failure() {
        let cli = Cli::try_parse_from(["dpaa2ctl", "ensure", "--on-failure=abort"])
            .expect("ensure --on-failure=abort parses");
        let Some(crate::cli::Command::Flat(Command::Ensure { on_failure, .. })) = cli.command
        else {
            panic!("expected the ensure subcommand");
        };
        assert!(matches!(on_failure, OnFailureArg::Abort));
    }

    /// `--on-failure=abort` parses on `dry-run` (plan-rollback design D6).
    #[test]
    fn dry_run_accepts_abort_on_failure() {
        let cli = Cli::try_parse_from(["dpaa2ctl", "dry-run", "--on-failure=abort"])
            .expect("dry-run --on-failure=abort parses");
        let Some(crate::cli::Command::Flat(Command::DryRun { on_failure, .. })) = cli.command
        else {
            panic!("expected the dry-run subcommand");
        };
        assert!(matches!(on_failure, OnFailureArg::Abort));
    }

    fn port(tenant: &str) -> Port {
        Port {
            name: "wan0".into(),
            dpmac: DpmacId::new(7),
            rate: 10_000,
            tenant: TenantRef::from_name(tenant.into()),
            mac: None,
            mac_mode: MacMode::Assert,
            renamed: None,
        }
    }

    #[test]
    fn injects_kernel_tenant_at_index_zero_when_a_port_owns_it() {
        let mut intent = Intent {
            tenants: vec![],
            ports: vec![port("kernel")],
            ..Intent::empty()
        };
        complete_kernel(&mut intent, 16);
        assert_eq!(intent.tenants, vec![kernel_tenant(16)]);
    }

    #[test]
    fn does_nothing_when_the_kernel_is_already_declared() {
        // No duplicate, and the declared cpus budget is never overwritten.
        let mut intent = Intent {
            tenants: vec![kernel_tenant(16)],
            ports: vec![port("kernel")],
            ..Intent::empty()
        };
        complete_kernel(&mut intent, 8);
        assert_eq!(intent.tenants, vec![kernel_tenant(16)]);
    }

    #[test]
    fn does_nothing_when_no_port_names_the_kernel() {
        let mut intent = Intent {
            tenants: vec![],
            ports: vec![port("app")],
            ..Intent::empty()
        };
        complete_kernel(&mut intent, 16);
        assert_eq!(intent.tenants, [] as [dpaa2_api::intent::Tenant; 0]);
    }
}
