//! `dpaa2-verify` CLI: batch-suite generation and offline result diffing
//! (design D6; ADR-0004). The board never runs this tool's generation side; it runs
//! the emitted, operator-reviewed scripts (ADR-0003 §1–2).

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::{SystemTime, UNIX_EPOCH};

use clap::{Parser, Subcommand, ValueEnum};
use dpaa2_api::contract::{Recording, WireControl};
use dpaa2_trace::{CaptureSource, Provenance};
use dpaa2_verify::board::driver::Southbound;
use dpaa2_verify::board::generate::{self, Hook, RecoveryGuarantee, SuiteKind, SuiteSpec};
use dpaa2_verify::board::safety::{RunClass, TrafficClass};
use dpaa2_verify::board::verdict::{self, Verdict};

/// Model-based-testing harness for the DPAA2 control plane.
#[derive(Parser)]
#[command(version, about)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

/// Declared traffic class of a run (ADR-0003 §5).
#[derive(Clone, Copy, ValueEnum)]
enum ClassArg {
    /// MC-bus mutations and queries only.
    Lifecycle,
    /// Asserts or observes link state, no frames.
    LinkSignaling,
    /// Frames emitted.
    TrafficBearing,
}

/// The harness's own `--southbound` forcing of a drive run
/// (mc-portal-backend design D8, D16). The harness drives the backends in process and
/// never hands it to dpaa2ctl; `ledger` and `restool` route as dpaa2ctl's `--backend auto`
/// and `--backend restool` do, and `portal` is the harness-only forced leg.
#[derive(Clone, Copy, PartialEq, Eq, ValueEnum)]
enum SouthboundArg {
    /// Each family rides the backend the migration ledger defaults it to.
    Ledger,
    /// Every family rides restool; the portal is never opened.
    Restool,
    /// Every ledger family rides the portal.
    Portal,
}

impl From<ClassArg> for TrafficClass {
    fn from(c: ClassArg) -> Self {
        match c {
            ClassArg::Lifecycle => Self::ObjectLifecycleOnly,
            ClassArg::LinkSignaling => Self::LinkSignaling,
            ClassArg::TrafficBearing => Self::TrafficBearing,
        }
    }
}

#[derive(Subcommand)]
enum Command {
    /// Generate a reviewable batch suite from a `quint run --mbt` trace,
    /// or a read-only fit-check sitting from a hand-authored probe plan
    /// (`--probes`, design D12; ADR-0003). Exactly one source is required.
    #[command(group = clap::ArgGroup::new("gen_source").required(true).args(["trace", "probes"]))]
    Generate {
        /// The `--mbt` ITF trace to generate from.
        #[arg(long)]
        trace: Option<PathBuf>,
        /// A hand-authored read-only probe plan to render as a fit-check
        /// sitting instead of a trace (design D12; ADR-0003). Mutually exclusive
        /// with `--trace`; the trace-only options below are ignored.
        #[arg(long)]
        probes: Option<PathBuf>,
        /// Scenario id (names the emitted files, e.g. V-DPRC-1). Required
        /// with `--trace`; with `--probes` the id is the plan's own suite
        /// name and this is ignored.
        #[arg(long, required = false)]
        id: Option<String>,
        /// Declared traffic class.
        #[arg(long, value_enum, default_value = "lifecycle")]
        class: ClassArg,
        /// Explicit per-run flag for link/traffic runs on the wired pair.
        #[arg(long)]
        flagged: bool,
        /// Generate the recovery-verification suite itself (exempt from
        /// the recovery gate; must mutate only its own scratch set).
        #[arg(long)]
        recovery_verification: bool,
        /// Generate a reboot-persistence suite (V-DPDMAI-2): V-RECOVERY-1's
        /// two-script shape used to test whether a root resident it creates
        /// outlives a reboot. Gated on the verified recovery guarantee; its
        /// post-half also asserts every created object is absent afterward.
        #[arg(long)]
        reboot_persistence: bool,
        /// Marker file whose presence records a passed recovery
        /// verification (committed by task 5.1).
        #[arg(long, default_value = "models/board/RECOVERY-VERIFIED")]
        recovery_marker: PathBuf,
        /// Hand-written shell file the suite sources after its last
        /// step, before teardown (e.g. a traffic face). Path as run from
        /// the repo root.
        #[arg(long)]
        hook: Option<PathBuf>,
        /// Per-family `restool <fam> create` arguments this suite renders
        /// instead of the adapter's default table, e.g.
        /// `dpio=--channel-mode=DPIO_NO_CHANNEL --num-priorities=8`.
        /// Recorded in the plan. Repeatable, once per family.
        #[arg(long, value_name = "FAM=ARGS")]
        create_args: Vec<String>,
        /// A step the board is expected to refuse, `<N>=<STATUS NAME>`
        /// (e.g. `1=No privilege`). That step drops its read-back
        /// expectation and is judged by its nonzero exit and the captured
        /// MC status instead. Repeatable.
        #[arg(long, value_name = "N=STATUS")]
        expect_refusal: Vec<String>,
        /// Capture `dprc show mc.global --resources` once before step 0
        /// (`pool-baseline.txt`) and after every step (`step-<N>-pool.txt`),
        /// the per-step pool instrument ADR-0011 prescribes. Read-only;
        /// `diff` reports the per-step moves and never lets them affect
        /// pass/fail. Off by default.
        #[arg(long)]
        pool_record: bool,
        /// Directory to write `<id>.sh` and `<id>.plan.json` into.
        #[arg(long)]
        out: PathBuf,
    },
    /// Diff a suite's result files against its plan, or an online
    /// transcript, offline — and record a machine-readable verdict.
    #[command(group = clap::ArgGroup::new("source").required(true).args(["plan", "transcript"]))]
    Diff {
        /// The plan file emitted beside a batch script.
        #[arg(long)]
        plan: Option<PathBuf>,
        /// An online transcript (JSON lines) to judge instead of a plan.
        #[arg(long)]
        transcript: Option<PathBuf>,
        /// The results directory the batch script populated (`--plan`).
        #[arg(long)]
        results: Option<PathBuf>,
        /// Suite id override; required when a transcript carries no suite.
        #[arg(long)]
        id: Option<String>,
        /// Suite revision; defaults to the trailing `-rev<N>` of the
        /// results dir name (`--plan`) or transcript stem (`--transcript`).
        #[arg(long)]
        revision: Option<u32>,
        /// Run date `YYYY-MM-DD`; defaults to the newest result-file mtime
        /// (`--plan`) or the transcript's mtime (`--transcript`).
        #[arg(long)]
        date: Option<String>,
        /// Evidence archive path recorded in the index; must exist on the
        /// bank machine (a leading `~/` expands against `$HOME`).
        #[arg(long)]
        archive: Option<PathBuf>,
        /// Index run-label override; defaults to the results dir name
        /// (`--plan`) or `<dir>/<stem>` (`--transcript`).
        #[arg(long)]
        label: Option<RunLabel>,
        /// The per-suite verdict index to upsert.
        #[arg(long, default_value = "models/board/VERDICTS.json")]
        index: PathBuf,
        /// Write the verdict file but leave the index untouched.
        #[arg(long)]
        no_index: bool,
    },
    /// Drive a trace or a hand-authored probe plan online against the
    /// live board (operator-supervised; ADR-0003 §3). Run this on the
    /// board, as the operator.
    #[command(group = clap::ArgGroup::new("walked").required(true).args(["trace", "probes"]))]
    Drive {
        /// The `--mbt` ITF trace to walk.
        #[arg(long)]
        trace: Option<PathBuf>,
        /// A hand-authored probe plan to walk instead of a trace, for
        /// the questions no model trace can ask. Always per-step.
        #[arg(long)]
        probes: Option<PathBuf>,
        /// Declared traffic class.
        #[arg(long, value_enum, default_value = "lifecycle")]
        class: ClassArg,
        /// Explicit per-run flag for link/traffic runs on the wired pair.
        #[arg(long)]
        flagged: bool,
        /// Skip per-step confirmation — only for a family the owning
        /// change has promoted after it survived a full batch suite.
        /// Root-container scenarios and probe plans ignore this and
        /// always confirm.
        #[arg(long)]
        promoted: bool,
        /// Transcript file (JSON lines, appended as steps complete).
        #[arg(long)]
        transcript: PathBuf,
        /// Which backend carries the trace's MC steps; named on every
        /// transcript line. Suites never name a transport.
        #[arg(long, value_enum, default_value_t = SouthboundArg::Ledger)]
        southbound: SouthboundArg,
        /// Route one ledger family to a named backend as `<family>=<backend>`,
        /// the rest on the ledger default (the migration campaign shape).
        #[arg(long, conflicts_with = "southbound")]
        southbound_route: Option<String>,
        /// Journal witness file: the trace walk runs through the recording layer and its
        /// run journal is written here at run end, early stops included (bead
        /// dpaa2-controlplane-4dy6.13). Judged offline; absent, nothing is journaled.
        #[arg(long)]
        journal: Option<PathBuf>,
        /// A tier-C family whose driven creates carry their CUE create shape
        /// (`data/dpaa2/lx2160a/operands.cue`; tier-c-families design D8, D15), e.g. `dpci`.
        /// Repeatable.
        #[arg(long, value_name = "FAM")]
        shaped_create: Vec<String>,
    },
    /// Run the live differential (mc-portal-backend design D7, D8): one trace
    /// runs over the ledger, then again with one family routed, both legs under
    /// the capture tap. Unattended; run this on the board, as the operator
    /// (ADR-0003).
    Livediff {
        /// The `--mbt` ITF trace both legs run.
        #[arg(long)]
        trace: PathBuf,
        /// The candidate leg's route, `<family>=<backend>`.
        #[arg(long)]
        route: String,
        /// Declared traffic class.
        #[arg(long, value_enum, default_value = "lifecycle")]
        class: ClassArg,
        /// Explicit per-run flag for link/traffic runs on the wired pair.
        #[arg(long)]
        flagged: bool,
        /// Transcript file (JSON lines, appended as steps complete).
        #[arg(long)]
        transcript: PathBuf,
        /// Per-family `restool <fam> create` arguments the trace's creates carry on both
        /// legs, e.g. `dpmac=--mac-id=7`. Repeatable, once per family.
        #[arg(long, value_name = "FAM=ARGS")]
        create_args: Vec<String>,
        /// A create both backends must refuse, `<fam>=<flags>` (e.g. `dpmac=--mac-id=11`),
        /// probed once at sitting start.
        #[arg(long, value_name = "FAM=FLAGS")]
        probe: Option<String>,
        /// The ruled destroyed-object probe (bead dpaa2-controlplane-teb.9, ruling R-3.3-2):
        /// after each leg's teardown both legs must refuse one open of the dead gated-family
        /// id; the tap banks the frames.
        #[arg(long)]
        dead_open: bool,
        /// The lock probe (bead dpaa2-controlplane-lah.28.1): after each leg's teardown, a
        /// scratch container is created, labelled, read back, locked, unlocked, and
        /// destroyed through the leg's own backend; the tap banks the frames. dprc only.
        #[arg(long)]
        lock_probe: bool,
        /// The recreate probe (tier-c-families task 6.1; design D5, D6: the second-create
        /// calibration the S1 sitting owes 6.3): after each leg's walk and before its
        /// teardown, one more CUE-shaped create of this tier-C family through the leg's own
        /// backend, which must refuse. The driven trace must leave the family's object
        /// alive at walk end; a leg whose walk destroyed it fails loudly.
        #[arg(long, value_name = "FAM", value_parser = dpaa2_verify::board::adapter::CreateArgs::shaped_family)]
        recreate_probe: Option<dpaa2_api::core::family::Family>,
        /// The declared refusal probes of this family (tier-c-families design D3; ruling
        /// R-7.1-1 on bead dpaa2-controlplane-lvt1.16): each probe the lx2160a export
        /// declares fires once at sitting start on the legs it names, each under its own
        /// tap bracket. A family the export declares no probe for is refused.
        #[arg(long, value_name = "FAM", value_parser = dpaa2_verify::board::adapter::probed_family)]
        refusal_probes: Option<dpaa2_api::core::family::Family>,
        /// A tier-C family whose driven creates carry their CUE create shape
        /// (`data/dpaa2/lx2160a/operands.cue`; tier-c-families design D8, D15), e.g. `dpci`.
        /// Repeatable.
        #[arg(long, value_name = "FAM")]
        shaped_create: Vec<String>,
    },
    /// Triage a journal witness offline (trace-conformance spec; ADR-0025 §3/§4, ADR-0028;
    /// bead dpaa2-controlplane-4dy6.15): an admitted run promotes into the corpus, a refusal
    /// lands as a sighting or a finding. Every triage class exits 0; only operational errors
    /// fail. No board I/O.
    Conformance {
        /// The journal witness file a drive wrote.
        #[arg(long)]
        witness: PathBuf,
        /// The frozen `.itf.json` trace whose first state is the init view.
        #[arg(long)]
        trace: PathBuf,
        /// The promotion name, the corpus file stem.
        #[arg(long)]
        name: dpaa2_verify::intent::promotion::TraceName,
        /// Directory for `triage.json` and the sighting or finding payload.
        #[arg(long)]
        out: PathBuf,
        /// The promoted-trace corpus directory.
        #[arg(long, default_value = "data/dpaa2/lx2160a/conformance")]
        corpus: PathBuf,
    },
    /// Board snapshot: render the read-only capture script, fold a
    /// capture into diffable JSON, or diff two snapshots (task 6.3).
    Snapshot {
        #[command(subcommand)]
        what: SnapshotCmd,
    },
}

/// The three snapshot subcommands.
#[derive(Subcommand)]
enum SnapshotCmd {
    /// Render the read-only capture script the operator runs on the board.
    Render {
        /// File to write the executable script to.
        #[arg(long)]
        out: PathBuf,
    },
    /// Parse a capture directory into a diffable snapshot JSON.
    Parse {
        /// The directory the capture script populated on the board.
        dir: PathBuf,
        /// File to write the snapshot JSON to.
        #[arg(long)]
        out: PathBuf,
    },
    /// Diff two snapshot JSON files; nonzero exit when they differ.
    Diff {
        /// The baseline snapshot (e.g. the committed reference).
        a: PathBuf,
        /// The snapshot to compare against it.
        b: PathBuf,
    },
}

/// Stdin confirmation: enter = step, `p` = pause (ask again), `a` =
/// abort, and on probe steps `s` = skip.
struct StdinPrompt;

impl dpaa2_verify::board::driver::Prompt for StdinPrompt {
    fn confirm(
        &mut self,
        question: &str,
        skippable: bool,
    ) -> dpaa2_verify::board::driver::Decision {
        let keys = if skippable {
            "[enter=step, s=skip, p=pause, a=abort]"
        } else {
            "[enter=step, p=pause, a=abort]"
        };
        loop {
            eprint!("{question}  {keys} ");
            let mut line = String::new();
            if std::io::stdin().read_line(&mut line).is_err() {
                return dpaa2_verify::board::driver::Decision::Abort;
            }
            match line.trim() {
                "a" => return dpaa2_verify::board::driver::Decision::Abort,
                "s" if skippable => return dpaa2_verify::board::driver::Decision::Skip,
                "p" => {
                    eprintln!("paused — press enter to be asked again");
                    let mut resume = String::new();
                    let _ = std::io::stdin().read_line(&mut resume);
                }
                _ => return dpaa2_verify::board::driver::Decision::Step,
            }
        }
    }

    fn note(&mut self, text: &str) {
        eprintln!("{text}");
    }
}

/// The live board's read-back and sysfs side: restool probes via
/// `std::process::Command`, sysfs via `std::fs`. The probe is run directly
/// rather than through the `dpaa2_mc` runner because that runner discards
/// stderr on success, and stderr is where a refusal's MC status text lands.
struct LiveBoard;

impl dpaa2_verify::board::driver::BoardIo for LiveBoard {
    fn restool(&mut self, argv: &[String]) -> dpaa2_verify::board::driver::RestoolRun {
        match std::process::Command::new("restool").args(argv).output() {
            Ok(out) => {
                let ok = out.status.success();
                if !ok {
                    eprintln!("  (exit nonzero, auxiliary: {})", out.status);
                }
                dpaa2_verify::board::driver::RestoolRun {
                    ok,
                    stdout: String::from_utf8_lossy(&out.stdout).into_owned(),
                    stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
                }
            }
            Err(e) => dpaa2_verify::board::driver::RestoolRun {
                ok: false,
                stdout: String::new(),
                stderr: format!("failed to spawn restool: {e}"),
            },
        }
    }

    fn exec(&mut self, argv: &[String]) -> (Option<i32>, String) {
        let Some((binary, rest)) = argv.split_first() else {
            return (None, "empty command".to_owned());
        };
        match std::process::Command::new(binary).args(rest).output() {
            // Whole output, stdout then stderr: a probe's finding is the
            // message the board printed, not the status it exited with.
            Ok(out) => {
                let mut text = String::from_utf8_lossy(&out.stdout).into_owned();
                text.push_str(&String::from_utf8_lossy(&out.stderr));
                (out.status.code(), text)
            }
            Err(e) => (None, format!("failed to spawn {binary}: {e}")),
        }
    }

    fn sysfs_write(&mut self, path: &str, value: &str) -> bool {
        std::fs::write(path, value).is_ok()
    }

    fn sysfs_read(&mut self, path: &str) -> Option<String> {
        std::fs::read_link(path)
            .ok()
            .map(|p| p.display().to_string())
            .or_else(|| std::fs::read_to_string(path).ok())
    }

    fn settle(&mut self) {
        std::thread::sleep(std::time::Duration::from_secs(1));
    }
}

/// Everything the kernel log holds from the first line containing
/// `marker` onward; the whole log when the marker is absent.
fn lines_from_marker(log: &str, marker: &str) -> String {
    match log.lines().position(|l| l.contains(marker)) {
        Some(i) => {
            let mut out = log.lines().skip(i).collect::<Vec<_>>().join("\n");
            out.push('\n');
            out
        }
        None => log.to_owned(),
    }
}

/// Runs `dmesg` and keeps the window from `marker` on. Empty when dmesg
/// cannot be run (off the board, or no privilege): the marker write and
/// this capture are both best-effort.
fn kernel_log_window(marker: &str) -> String {
    let log = std::process::Command::new("dmesg")
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
        .unwrap_or_default();
    lines_from_marker(&log, marker)
}

fn main() -> ExitCode {
    match run(Cli::parse()) {
        Ok(code) => code,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}

#[allow(clippy::too_many_lines)] // one arm per subcommand, by design
fn run(cli: Cli) -> Result<ExitCode, String> {
    match cli.command {
        Command::Generate {
            trace,
            probes,
            id,
            class,
            flagged,
            recovery_verification,
            reboot_persistence,
            recovery_marker,
            hook,
            create_args,
            expect_refusal,
            pool_record,
            out,
        } => {
            // The fit-check arm: a read-only sitting from a probe plan
            // (design D12; ADR-0003). It shares the trace path's out-dir and 0o755
            // handling but renders no postboot half and takes none of the
            // trace-only options.
            if let Some(probes) = probes {
                return generate_fit_sitting(&probes, &out);
            }
            // clap's required group guarantees a trace when probes is absent.
            let trace = trace.ok_or("--trace or --probes is required")?;
            let id = id.ok_or("--id is required with --trace")?;
            let json = std::fs::read_to_string(&trace)
                .map_err(|e| format!("reading {}: {e}", trace.display()))?;
            let parsed = dpaa2_verify::board::adapter::parse_mbt_trace(&json)?;
            // The hook's text is read here, not on the board: the
            // envelope screens it before the suite can source it.
            let hook = hook
                .map(|path| {
                    std::fs::read_to_string(&path)
                        .map_err(|e| format!("reading {}: {e}", path.display()))
                        .map(|contents| Hook {
                            path: path.display().to_string(),
                            contents,
                        })
                })
                .transpose()?;
            let spec = SuiteSpec {
                id: id.clone(),
                run: RunClass {
                    class: class.into(),
                    flagged,
                },
                kind: if recovery_verification {
                    SuiteKind::RecoveryVerification
                } else if reboot_persistence {
                    SuiteKind::RebootPersistence
                } else {
                    SuiteKind::Standard
                },
                trace_file: trace.display().to_string(),
                hook,
                create_args: create_args
                    .iter()
                    .map(|f| dpaa2_verify::board::adapter::CreateArgs::parse_flag(f))
                    .collect::<Result<_, String>>()?,
                expected_refusals: expect_refusal
                    .iter()
                    .map(|s| parse_expect_refusal(s))
                    .collect::<Result<_, String>>()?,
                pool_record,
                // The stitched-suite extras (cross-dprc-links task 6.1) are set by the suite
                // assembler, not this single-trace CLI path; a plain `generate` leaves them empty.
                face_markers: std::collections::BTreeMap::new(),
                step_notes: std::collections::BTreeMap::new(),
                references: Vec::new(),
            };
            let recovery = if recovery_marker.exists() {
                RecoveryGuarantee::Verified
            } else {
                RecoveryGuarantee::Unverified
            };
            let suite = generate::generate(&spec, &parsed, recovery)?;

            std::fs::create_dir_all(&out).map_err(|e| e.to_string())?;
            let script_path = out.join(format!("{id}.sh"));
            std::fs::write(&script_path, &suite.script).map_err(|e| e.to_string())?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(&script_path, std::fs::Permissions::from_mode(0o755))
                    .map_err(|e| e.to_string())?;
            }
            let plan_path = out.join(format!("{id}.plan.json"));
            let plan = serde_json::to_string_pretty(&suite.plan).map_err(|e| e.to_string())?;
            std::fs::write(&plan_path, plan).map_err(|e| e.to_string())?;
            let mut wrote = format!(
                "wrote {} ({} steps) and {}",
                script_path.display(),
                suite.plan.steps.len(),
                plan_path.display()
            );
            if let Some(ref postboot) = suite.postboot {
                let post_path = out.join(format!("{id}-postboot.sh"));
                std::fs::write(&post_path, postboot).map_err(|e| e.to_string())?;
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    std::fs::set_permissions(&post_path, std::fs::Permissions::from_mode(0o755))
                        .map_err(|e| e.to_string())?;
                }
                let _ = write!(wrote, " and {}", post_path.display());
            }
            println!("{wrote}");
            Ok(ExitCode::SUCCESS)
        }
        Command::Diff {
            plan,
            transcript,
            results,
            id,
            revision,
            date,
            archive,
            label,
            index,
            no_index,
        } => run_diff(&DiffArgs {
            plan,
            transcript,
            results,
            id,
            revision,
            date,
            archive,
            label,
            index,
            no_index,
        }),
        Command::Drive {
            trace,
            probes,
            class,
            flagged,
            promoted,
            transcript,
            southbound,
            southbound_route,
            journal,
            shaped_create,
        } => {
            let southbound = match (southbound_route, southbound) {
                (Some(spec), _) => {
                    let (family, backend) = Southbound::parse_route(&spec)?;
                    Southbound::route(family, backend)?
                }
                (None, SouthboundArg::Ledger) => Southbound::Ledger,
                (None, SouthboundArg::Restool) => Southbound::Restool,
                (None, SouthboundArg::Portal) => Southbound::Portal,
            };
            let mut create = dpaa2_verify::board::adapter::CreateArgs::default();
            for fam in &shaped_create {
                create.shape(fam)?;
            }
            let cfg = dpaa2_verify::board::driver::DriveConfig {
                run: RunClass {
                    class: class.into(),
                    flagged,
                },
                learning: !promoted,
                southbound,
                complete: false,
                rebind_settles: dpaa2_verify::board::livediff::SettleBudget::default().max_attempts,
            };
            let mut out = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(&transcript)
                .map_err(|e| format!("opening {}: {e}", transcript.display()))?;
            let mut board = LiveBoard;
            // Stamp the kernel log so the window saved after the run
            // starts here (best-effort, like the generated suites do).
            let marker = format!("dpaa2-verify drive pid {} start", std::process::id());
            stamp_kmsg(&marker);
            let outcome = if let Some(probes) = probes {
                let json = std::fs::read_to_string(&probes)
                    .map_err(|e| format!("reading {}: {e}", probes.display()))?;
                let plan = dpaa2_verify::board::driver::parse_probe_plan(&json)?;
                // The capture tap (dpsw-typestate D7) writes per-step payload
                // files beside the transcript; off, the null recorder just
                // runs each step so the driven argv is unchanged.
                let results = transcript
                    .parent()
                    .filter(|p| !p.as_os_str().is_empty())
                    .map_or_else(|| PathBuf::from("."), Path::to_path_buf);
                let bpftrace = std::env::var_os("BPFTRACE")
                    .map_or_else(|| PathBuf::from("bpftrace"), PathBuf::from);
                let mut bpf =
                    dpaa2_verify::board::capture::BpftraceRecorder::new(bpftrace, results);
                let mut null = dpaa2_verify::board::capture::NullRecorder;
                let recorder: &mut dyn dpaa2_verify::board::capture::Recorder =
                    if plan.capture { &mut bpf } else { &mut null };
                dpaa2_verify::board::driver::drive_probes(
                    &plan,
                    cfg,
                    &mut board,
                    &mut StdinPrompt,
                    recorder,
                    &mut out,
                )?
            } else {
                // clap guarantees one of the two inputs is present.
                let trace = trace.ok_or("--trace or --probes is required")?;
                let json = std::fs::read_to_string(&trace)
                    .map_err(|e| format!("reading {}: {e}", trace.display()))?;
                let parsed = dpaa2_verify::board::adapter::parse_mbt_trace(&json)?;
                // Trace steps actuate through the wire port, routed by the
                // forcing (mc-portal-backend design D16); read-back stays on
                // `board`. The portal opens only when a family rides it.
                let restool = dpaa2_mc::RestoolMc::new();
                if southbound.needs_portal() {
                    let portal =
                        dpaa2_mc::PortalMc::open(dpaa2_mc::DEFAULT_CONTAINER).map_err(|e| {
                            format!("opening /dev/{}: {e}", dpaa2_mc::DEFAULT_CONTAINER)
                        })?;
                    let wire = dpaa2_mc::DispatchMc::with_projection(
                        restool,
                        portal,
                        dpaa2_api::core::model::DprcId::ROOT,
                        &southbound.projection(),
                        false,
                    );
                    let journal = journal.as_deref().map(|p| (p, Provenance::ObservedLive));
                    drive_wire(
                        &parsed,
                        cfg,
                        &create,
                        wire,
                        &mut board,
                        &mut StdinPrompt,
                        &mut out,
                        journal,
                    )?
                } else {
                    let journal = journal.as_deref().map(|p| (p, Provenance::ObservedLive));
                    drive_wire(
                        &parsed,
                        cfg,
                        &create,
                        restool,
                        &mut board,
                        &mut StdinPrompt,
                        &mut out,
                        journal,
                    )?
                }
            };
            // Whatever the outcome, keep the kernel log from the marker
            // on beside the transcript: the driver's rescan markers and
            // refusals become a file, not operator memory.
            let dmesg_path = transcript
                .parent()
                .filter(|p| !p.as_os_str().is_empty())
                .map_or_else(|| PathBuf::from("dmesg.txt"), |d| d.join("dmesg.txt"));
            std::fs::write(&dmesg_path, kernel_log_window(&marker))
                .map_err(|e| format!("writing {}: {e}", dmesg_path.display()))?;
            // Fold the transcript just written into a verdict beside it.
            // The board runs this, so the index is never touched here.
            let verdict_path = write_transcript_verdict(&transcript, None)?;
            println!(
                "outcome: {outcome:?}; transcript: {}; kernel log: {}; verdict: {}",
                transcript.display(),
                dmesg_path.display(),
                verdict_path.display()
            );
            Ok(match outcome {
                dpaa2_verify::board::driver::Outcome::Completed => ExitCode::SUCCESS,
                _ => ExitCode::FAILURE,
            })
        }
        Command::Livediff {
            trace,
            route,
            class,
            flagged,
            transcript,
            create_args,
            probe,
            dead_open,
            lock_probe,
            shaped_create,
            recreate_probe,
            refusal_probes,
        } => run_livediff(
            &trace,
            &route,
            RunClass {
                class: class.into(),
                flagged,
            },
            &transcript,
            &shaped_create.iter().try_fold(
                create_args
                    .iter()
                    .map(|f| dpaa2_verify::board::adapter::CreateArgs::parse_flag(f))
                    .collect::<Result<_, String>>()?,
                |mut create: dpaa2_verify::board::adapter::CreateArgs, fam| {
                    create.shape(fam).map(|()| create)
                },
            )?,
            probe
                .as_deref()
                .map(dpaa2_verify::board::adapter::CreateArgs::parse_flag)
                .transpose()?
                .as_ref()
                .map(|(family, flags)| (*family, flags.as_slice())),
            dead_open,
            lock_probe,
            recreate_probe,
            refusal_probes,
        ),
        Command::Conformance {
            witness,
            trace,
            name,
            out,
            corpus,
        } => {
            let json = std::fs::read_to_string(&trace)
                .map_err(|e| format!("reading {}: {e}", trace.display()))?;
            let init = dpaa2_verify::board::adapter::parse_mbt_trace(&json)?.init;
            let triage =
                dpaa2_verify::intent::triage::triage(&dpaa2_verify::intent::triage::Request {
                    witness: &witness,
                    init: &init,
                    name,
                    date: &verdict::civil_date(now_secs()),
                    out: &out,
                    corpus: &corpus,
                })?;
            println!("{triage}\nsummary: {}", out.join("triage.json").display());
            Ok(ExitCode::SUCCESS)
        }
        Command::Snapshot { what } => run_snapshot(what),
    }
}

/// Walks `trace` through `wire`. With a journal path, the walk runs through the recording
/// layer and the run's journal witness lands there at run end, early stops included; a
/// failed write is an error (trace-conformance spec; ADR-0027; bead
/// dpaa2-controlplane-4dy6.13). Without one, `wire` is walked bare.
#[allow(clippy::too_many_arguments)] // one argument per seam the walk drives
fn drive_wire<W: WireControl + CaptureSource>(
    trace: &dpaa2_verify::board::adapter::MbtTrace,
    cfg: dpaa2_verify::board::driver::DriveConfig,
    create: &dpaa2_verify::board::adapter::CreateArgs,
    wire: W,
    board: &mut dyn dpaa2_verify::board::driver::BoardIo,
    prompt: &mut dyn dpaa2_verify::board::driver::Prompt,
    out: &mut dyn std::io::Write,
    journal: Option<(&Path, Provenance)>,
) -> Result<dpaa2_verify::board::driver::Outcome, String> {
    use dpaa2_verify::board::driver::drive_trace_with;
    let Some((path, provenance)) = journal else {
        return drive_trace_with(trace, cfg, create, &wire, board, prompt, out);
    };
    let handle = dpaa2_api::contract::JournalHandle::default();
    let recorded = Recording::new(wire, std::rc::Rc::clone(&handle));
    let outcome = drive_trace_with(trace, cfg, create, &recorded, board, prompt, out);
    let written =
        dpaa2_verify::intent::witness::to_json(provenance, &handle.borrow()).and_then(|t| {
            std::fs::write(path, t).map_err(|e| format!("writing {}: {e}", path.display()))
        });
    match (outcome, written) {
        (outcome, Ok(())) => outcome,
        (Ok(_), Err(e)) => Err(e),
        (Err(walk), Err(e)) => Err(format!("{walk}; {e}")),
    }
}

/// Stamps the kernel log so the dmesg window saved after the run starts here. A failed
/// write warns by name and the run goes on (mc-portal-backend task 7.1).
fn stamp_kmsg(marker: &str) {
    if let Err(e) = std::fs::OpenOptions::new()
        .write(true)
        .open("/dev/kmsg")
        .and_then(|mut kmsg| std::io::Write::write_all(&mut kmsg, marker.as_bytes()))
    {
        eprintln!(
            "run marker not written to /dev/kmsg: {e}; the dmesg window will span the whole log"
        );
    }
}

/// Runs the live differential with `route` moving one family on the
/// candidate leg, writes the report and the kernel log window beside the
/// transcript, and exits nonzero unless the candidate passed.
#[allow(clippy::too_many_arguments, clippy::too_many_lines)] // one argument per livediff flag
fn run_livediff(
    trace: &Path,
    route: &str,
    run: RunClass,
    transcript: &Path,
    create_args: &dpaa2_verify::board::adapter::CreateArgs,
    probe: Option<(dpaa2_api::core::family::Family, &[String])>,
    dead_open: bool,
    lock_probe: bool,
    recreate_probe: Option<dpaa2_api::core::family::Family>,
    refusal_probes: Option<dpaa2_api::core::family::Family>,
) -> Result<ExitCode, String> {
    use dpaa2_api::core::family::Family;
    use dpaa2_verify::board::livediff;

    let (gated, backend) = Southbound::parse_route(route)?;
    // A refused open is the probe's pass, so an unwired family refuses before the board.
    if dead_open && gated != Family::Dpsw {
        return Err(format!("dead-open is not wired for {gated}"));
    }
    if lock_probe && gated != Family::Dprc {
        return Err(format!("lock-probe is not wired for {gated}"));
    }
    let candidate = Southbound::route(gated, backend)?;
    let json =
        std::fs::read_to_string(trace).map_err(|e| format!("reading {}: {e}", trace.display()))?;
    let parsed = dpaa2_verify::board::adapter::parse_mbt_trace(&json)?;
    let mut out = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(transcript)
        .map_err(|e| format!("opening {}: {e}", transcript.display()))?;
    let marker = format!("dpaa2-verify livediff pid {} start", std::process::id());
    stamp_kmsg(&marker);
    let results = transcript
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .map_or_else(|| PathBuf::from("."), Path::to_path_buf);
    let bpftrace =
        std::env::var_os("BPFTRACE").map_or_else(|| PathBuf::from("bpftrace"), PathBuf::from);
    let mut recorder = dpaa2_verify::board::capture::BpftraceRecorder::new(bpftrace, &results);
    // The census instrument is restool on both legs (mc-portal-backend design D8).
    let instrument = dpaa2_mc::RestoolMc::new();
    let mut observe = || read_census(&instrument);
    // The observe differential reads through the portal directly (mc-portal-backend design D19).
    let portal = dpaa2_mc::PortalMc::open(dpaa2_mc::DEFAULT_CONTAINER)
        .map_err(|e| format!("opening /dev/{}: {e}", dpaa2_mc::DEFAULT_CONTAINER))?;
    let mut census = |run: livediff::Run| match run {
        livediff::Run::Baseline => read_census(&instrument),
        livediff::Run::Candidate => read_census(&portal),
    };
    let mut family = |run| family_reads(gated, run, &instrument, &portal);
    let mut dead = |run, id| dead_read(run, id, &instrument, &portal);
    let mut lock = |run, step| lock_step(run, step, &instrument, &portal);
    let mut fire = |act| portal.fire_probe(act).map_err(|e| e.to_string());
    let report = livediff::run(
        &livediff::Differential {
            trace: &parsed,
            run,
            candidate,
            budget: livediff::SettleBudget::default(),
            uncounted: &livediff::UNCOUNTED,
            create_args,
            probe,
            dead_open,
            lock_probe,
            recreate_probe,
            refusal_probes,
        },
        &mut livediff::Seams {
            build: &mut leg_wire,
            observe: &mut observe,
            census: &mut census,
            family: &mut family,
            dead_open: &mut dead,
            lock_probe: &mut lock,
            fire_probe: &mut fire,
            io: &mut LiveBoard,
            transcript: &mut out,
            recorder: Some(&mut recorder),
        },
    )?;
    let line = serde_json::json!({
        "kind": "livediff",
        "candidate": candidate.to_string(),
        "pass": report.verdict.pass(),
        "verdict": format!("{:?}", report.verdict),
        "findings": format!("{:?}", report.findings),
        "refusals": format!("{:?}", report.refusals),
        "uncounted": report.uncounted,
        "observe": report.observe.as_ref().map(|o| serde_json::json!({
            "family": o.family,
            "gaps": o.gaps,
        })),
    });
    std::io::Write::write_all(&mut out, format!("{line}\n").as_bytes())
        .map_err(|e| format!("writing {}: {e}", transcript.display()))?;
    // Each completed leg's tap corpus is refereed against the attempts its wire
    // journaled; restool frames are foreign-writer (mc-portal-backend design D10).
    let mut refereed = true;
    for (forcing, attempts) in [Southbound::Ledger, candidate]
        .into_iter()
        .zip(&report.attempts)
    {
        refereed &= write_leg(&mut out, transcript, &results, forcing, attempts)?;
    }
    // The portal's observe frames re-render byte-identical (mc-portal-backend design D15, D19).
    if report.observe.is_some() {
        let line = observe_bytes(&results);
        refereed &= line["error"].is_null();
        std::io::Write::write_all(&mut out, format!("{line}\n").as_bytes())
            .map_err(|e| format!("writing {}: {e}", transcript.display()))?;
    }
    let dmesg_path = results.join("dmesg.txt");
    std::fs::write(&dmesg_path, kernel_log_window(&marker))
        .map_err(|e| format!("writing {}: {e}", dmesg_path.display()))?;
    let verdict_path = write_transcript_verdict(transcript, None)?;
    println!(
        "verdict: {:?}; referee: {}; transcript: {}; kernel log: {}; verdict: {}",
        report.verdict,
        if refereed { "clean" } else { "FAIL" },
        transcript.display(),
        dmesg_path.display(),
        verdict_path.display()
    );
    Ok(if report.verdict.pass() && refereed {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    })
}

/// One differential leg's wire, built as Drive builds it: restool alone, or the
/// dispatcher over restool and the portal when the forcing puts a family on the
/// portal (mc-portal-backend design D16).
fn leg_wire(
    forcing: Southbound,
) -> Result<Box<dyn dpaa2_verify::board::livediff::LegWire>, String> {
    let restool = dpaa2_mc::RestoolMc::new();
    if !forcing.needs_portal() {
        return Ok(Box::new(restool));
    }
    let portal = dpaa2_mc::PortalMc::open(dpaa2_mc::DEFAULT_CONTAINER)
        .map_err(|e| format!("opening /dev/{}: {e}", dpaa2_mc::DEFAULT_CONTAINER))?;
    Ok(Box::new(dpaa2_mc::DispatchMc::with_projection(
        restool,
        portal,
        dpaa2_api::core::model::DprcId::ROOT,
        &forcing.projection(),
        false,
    )))
}

/// One census through `mc`: the root's dpnis and dpmacs and every child container, which
/// both backends carry (portal-carried-surface task 3.7).
fn read_census(
    mc: &dyn dpaa2_api::contract::McControl,
) -> Result<dpaa2_verify::board::livediff::Census, String> {
    Ok(dpaa2_verify::board::livediff::Census {
        topology: mc.observe().map_err(|e| e.to_string())?,
        containers: mc.observe_containers().map_err(|e| e.to_string())?,
    })
}

/// The dead-open probe's observe of the destroyed dpsw `id` through `run`'s backend (bead
/// dpaa2-controlplane-teb.9, ruling R-3.3-2): `Ok` renders an accepted observe, `Err` the
/// refusal. Only dpsw is wired; `run_livediff` refuses any other family up front.
fn dead_read(
    run: dpaa2_verify::board::livediff::Run,
    id: u32,
    restool: &dyn dpaa2_api::contract::McControl,
    portal: &dyn dpaa2_api::contract::McControl,
) -> Result<String, String> {
    let mc = match run {
        dpaa2_verify::board::livediff::Run::Baseline => restool,
        dpaa2_verify::board::livediff::Run::Candidate => portal,
    };
    let object = dpaa2_api::core::model::ObjectRef::new(dpaa2_api::core::family::Family::Dpsw, id);
    mc.observe_dpsw(dpaa2_api::core::model::DprcId::ROOT, object)
        .map(|d| format!("{d:?}"))
        .map_err(|e| e.to_string())
}

/// One lock-probe step through `run`'s backend (bead dpaa2-controlplane-lah.28.1), by
/// the intent verbs production drives containers with.
fn lock_step(
    run: dpaa2_verify::board::livediff::Run,
    step: dpaa2_verify::board::livediff::LockStep,
    restool: &dyn dpaa2_api::contract::McControl,
    portal: &dyn dpaa2_api::contract::McControl,
) -> Result<String, String> {
    use dpaa2_api::core::model::DprcId;
    use dpaa2_api::core::types::ConstructName;
    use dpaa2_verify::board::livediff::{LOCK_PROBE_CREATE_LABEL, LOCK_PROBE_LABEL, LockStep};
    let mc = match run {
        dpaa2_verify::board::livediff::Run::Baseline => restool,
        dpaa2_verify::board::livediff::Run::Candidate => portal,
    };
    let done = |()| String::new();
    match step {
        LockStep::Create => mc
            .dprc_create(
                DprcId::ROOT,
                dpaa2_api::families::dprc::Options::DEFAULT,
                &ConstructName::from(LOCK_PROBE_CREATE_LABEL),
            )
            .map(|id| id.into_inner().to_string()),
        LockStep::Label(id) => mc
            .dprc_set_label(id, &ConstructName::from(LOCK_PROBE_LABEL))
            .map(done),
        LockStep::ReadLabel(id) => mc.observe_container(id).and_then(|c| {
            c.map(|c| c.label.as_str().to_owned())
                .ok_or_else(|| dpaa2_api::core::error::Error::Backend(format!("{id} not found")))
        }),
        LockStep::Lock(id) => mc.dprc_set_locked(id, true).map(done),
        LockStep::Unlock(id) => mc.dprc_set_locked(id, false).map(done),
        LockStep::Destroy(id) => mc.dprc_destroy(id).map(done),
    }
    .map_err(|e| e.to_string())
}

/// The families production reads with `observe_pool`: the pool families (pool.rs), the
/// typestate families' status reads (dpaa2-tools status.rs), and dpni (populate.rs).
const POOL_READS: [dpaa2_api::core::family::Family; 8] = {
    use dpaa2_api::core::family::Family::{Dpbp, Dpcon, Dpdmux, Dpio, Dpmcp, Dpni, Dpseci, Dpsw};
    [Dpbp, Dpcon, Dpio, Dpmcp, Dpni, Dpseci, Dpsw, Dpdmux]
};

/// The gated family's carried observes through `run`'s backend for the observe differential. dpio's
/// readbacks have no production consumer (K1), so its leg is the recorded absence; dprc's
/// are the reads production makes beyond the census: the inventory, each root dpni's far
/// end, and the root rows `observe_pool` reads. dpmac's are each census dpmac's
/// `observe_dpmac` over its stable fields, its counters a named gap. dpni's are each
/// census dpni's link state, the one read production makes beyond the census (bead
/// dpaa2-controlplane-teb.8; dpaa2-tools status.rs). dpsw's are each root pool dpsw's
/// `observe_dpsw` over its stable fields, its interfaces a named gap. dpdmux's are each
/// root pool dpdmux's `observe_dpdmux` with its ports, its counters a named gap. dpseci's
/// are each root pool dpseci's `observe_dpseci` whole, no gap named. dpbp's, dpcon's, and
/// dpmcp's are their root pool rows, no gap named. The tier-C families' are their root
/// pool rows, no gap named, their detail reads witnessed in the driven trace steps; dprtc's
/// add the DPL-born dprtc.0's attributes and API version, read in one session.
/// The match is exhaustive over `Family`, so an unwired family fails to compile.
#[allow(clippy::too_many_lines)] // one arm per gated family, as the flips grow
fn family_reads(
    gated: dpaa2_api::core::family::Family,
    run: dpaa2_verify::board::livediff::Run,
    restool: &dyn ObserveMc,
    portal: &dyn ObserveMc,
) -> Result<dpaa2_verify::board::livediff::FamilyReads, String> {
    use dpaa2_api::core::family::Family;
    let mc = match run {
        dpaa2_verify::board::livediff::Run::Baseline => restool,
        dpaa2_verify::board::livediff::Run::Candidate => portal,
    };
    let read =
        |reading: Result<String, dpaa2_api::core::error::Error>| reading.map_err(|e| e.to_string());
    match gated {
        Family::Dpio => Ok((Vec::new(), Vec::new())),
        Family::Dprc => {
            let inventory = mc.read_inventory().map(|i| format!("{i:?}"));
            let mut reads = vec![("read_inventory".to_owned(), read(inventory)?)];
            for dpni in mc.observe().map_err(|e| e.to_string())?.dpnis {
                let peer = mc.dprc_get_connection(dpni.id).map(|p| format!("{p:?}"));
                reads.push((format!("dprc_get_connection({})", dpni.id), read(peer)?));
            }
            for family in POOL_READS {
                let rows = mc.observe_pool(None, family).map(|r| format!("{r:?}"));
                reads.push((format!("observe_pool({family})"), read(rows)?));
            }
            Ok((reads, Vec::new()))
        }
        // Counters flap between the two legs' reads, so only the stable fields compare;
        // the banked V-DPMAC counter-vocabulary evidence covers their decode (bead
        // dpaa2-controlplane-lah.26 ruling 2026-11-21).
        Family::Dpmac => {
            let mut reads = Vec::new();
            for dpmac in mc.observe().map_err(|e| e.to_string())?.dpmacs {
                let stable = mc
                    .observe_dpmac(dpmac.id)
                    .map(|o| format!("{:?} {:?} {} {}", o.eth_if, o.link_type, o.mac, o.max_rate));
                reads.push((format!("observe_dpmac({})", dpmac.id), read(stable)?));
            }
            Ok((reads, vec!["dpmac counters".to_owned()]))
        }
        Family::Dpni => {
            let mut reads = Vec::new();
            for dpni in mc.observe().map_err(|e| e.to_string())?.dpnis {
                let state = mc.dpni_get_link_state(dpni.id).map(|s| format!("{s:?}"));
                reads.push((format!("dpni_get_link_state({})", dpni.id), read(state)?));
            }
            Ok((reads, Vec::new()))
        }
        // The portal reads no per-interface block (ruling R-3.3-1 on bead
        // dpaa2-controlplane-teb.9), so only the attributes compare, the dpmac arm's idiom.
        // mem_size compares although `docs/baseline/dpsw.md` says `info` never prints it:
        // the V-DPSW-4 capture shows this firmware's restool does.
        Family::Dpsw => {
            let mut reads = Vec::new();
            let rows = mc.observe_pool(None, Family::Dpsw);
            for row in rows.map_err(|e| e.to_string())? {
                let stable = mc
                    .observe_dpsw(dpaa2_api::core::model::DprcId::ROOT, row.object)
                    .map(|d| {
                        format!(
                            "{:?} {:?} {:?} {:?} {:?} {:?} {:?} {:?} {:?} {:?} {:?}",
                            d.num_ifs,
                            d.max_vlans,
                            d.max_fdbs,
                            d.max_fdb_entries,
                            d.max_fdb_mc_groups,
                            d.fdb_aging_time,
                            d.component_type,
                            d.flooding_cfg,
                            d.broadcast_cfg,
                            d.options,
                            d.mem_size
                        )
                    });
                reads.push((format!("observe_dpsw({})", row.object), read(stable)?));
            }
            Ok((reads, vec!["dpsw ifaces".to_owned()]))
        }
        // Faces and link ride dprc's backend, each port's frame length dpdmux's (the teb.10
        // composition, bead dpaa2-controlplane-teb.10), so the ports compare; counters flap.
        Family::Dpdmux => {
            let mut reads = Vec::new();
            let rows = mc.observe_pool(None, Family::Dpdmux);
            for row in rows.map_err(|e| e.to_string())? {
                let stable = mc
                    .observe_dpdmux(dpaa2_api::core::model::DprcId::ROOT, row.object)
                    .map(|d| {
                        let ports: Vec<_> = d
                            .ifaces
                            .iter()
                            .map(|(k, i)| (k, &i.face, &i.link, i.max_frame_length))
                            .collect();
                        format!(
                            "{:?} {:?} {:?} {:?} {:?} {:?} {:?} {:?} {:?} {:?} {:?} {:?} {ports:?}",
                            d.id,
                            d.plugged,
                            d.options,
                            d.method,
                            d.manip,
                            d.num_ifs,
                            d.default_if,
                            d.mem_size,
                            d.max_dmat_entries,
                            d.max_mc_groups,
                            d.max_vlan_ids,
                            d.custom_key_size
                        )
                    });
                reads.push((format!("observe_dpdmux({})", row.object), read(stable)?));
            }
            Ok((reads, vec!["dpdmux counters".to_owned()]))
        }
        // dpseci.0 is boot-resident (`docs/baseline/reference-environment.md`:41), so this
        // compares live state before any leg runs. No gap is named: the detail carries no
        // flapping reads (bead dpaa2-controlplane-lah.27.18).
        Family::Dpseci => {
            let mut reads = Vec::new();
            let rows = mc.observe_pool(None, Family::Dpseci);
            for row in rows.map_err(|e| e.to_string())? {
                let stable = mc
                    .observe_dpseci(dpaa2_api::core::model::DprcId::ROOT, row.object)
                    .map(|d| {
                        format!(
                            "{:?} {:?} {:?} {:?}",
                            d.num_tx_queues, d.num_rx_queues, d.tx_priorities, d.portal
                        )
                    });
                reads.push((format!("observe_dpseci({})", row.object), read(stable)?));
            }
            Ok((reads, Vec::new()))
        }
        // These families boot resident (`docs/baseline/reference-environment.md`:40-42) and
        // have no detail read, so the root rows compare without the discovery-side `drawn`.
        // No gap is named (beads dpaa2-controlplane-lah.27.23, dpaa2-controlplane-lah.27.24).
        // Tier-C compares the same, its detail reads riding the driven trace steps.
        Family::Dpbp
        | Family::Dpcon
        | Family::Dpmcp
        | Family::Dpaiop
        | Family::Dpci
        | Family::Dpdcei
        | Family::Dpdmai
        | Family::Dpdbg => Ok((vec![pool_rows(mc, gated)?], Vec::new())),
        // dprtc.0 is DPL-born and no create can mint another, so no driven step exists for
        // its detail reads to ride (tier-c-families design D15); they live here (ruling
        // R-7.1-4 on bead dpaa2-controlplane-lvt1.16).
        Family::Dprtc => {
            let dprtc = dpaa2_api::core::model::ObjectRef::new(Family::Dprtc, 0);
            let detail = mc
                .read(&dpaa2_api::contract::Probe::DprtcAttributes { dprtc })
                .map(|r| format!("{r:?}"));
            let reads = vec![
                pool_rows(mc, gated)?,
                (format!("read(DprtcAttributes {dprtc})"), read(detail)?),
            ];
            Ok((reads, Vec::new()))
        }
    }
}

/// The root pool rows of `family` through `mc`, without the discovery-side `drawn`.
fn pool_rows(
    mc: &dyn ObserveMc,
    family: dpaa2_api::core::family::Family,
) -> Result<(String, String), String> {
    let rows = mc
        .observe_pool(None, family)
        .map_err(|e| e.to_string())?
        .iter()
        .map(|o| (o.object, o.label.clone(), o.plugged))
        .collect::<Vec<_>>();
    Ok((format!("observe_pool({family})"), format!("{rows:?}")))
}

/// A backend the observe differential reads through: the census port and the wire reads.
trait ObserveMc: dpaa2_api::contract::McControl + dpaa2_api::contract::WireRead {}

impl<T: dpaa2_api::contract::McControl + dpaa2_api::contract::WireRead> ObserveMc for T {}

/// The live byte-differential of the portal's observe capture beside the transcript, as
/// one transcript line whose `error` names a broken law or a missing capture.
fn observe_bytes(results: &Path) -> serde_json::Value {
    let tag =
        dpaa2_verify::board::livediff::observe_tag(dpaa2_verify::board::livediff::Run::Candidate);
    let path = results.join(dpaa2_verify::board::capture::capture_file(&tag, "mc"));
    let judged = std::fs::read_to_string(&path)
        .map_err(|e| format!("reading {}: {e}", path.display()))
        .and_then(|text| dpaa2_verify::board::capture::Corpus::parse(&text))
        .and_then(|tap| dpaa2_verify::board::livediff::rerender(&tap));
    match judged {
        Ok(s) => serde_json::json!({
            "kind": "observe-bytes",
            "clean": s.clean,
            "chatter": s.chatter,
            "undecodable": s.undecodable,
            "error": null,
        }),
        Err(e) => serde_json::json!({"kind": "observe-bytes", "error": e}),
    }
}

/// Writes one completed leg's referee line, then its journaled attempts beside it so a
/// verdict re-judges offline; true when the referee is clean.
fn write_leg(
    out: &mut std::fs::File,
    transcript: &Path,
    results: &Path,
    forcing: Southbound,
    attempts: &[dpaa2_trace::Attempt],
) -> Result<bool, String> {
    let referee = referee_leg(results, forcing, attempts);
    let clean = referee["error"].is_null();
    if let Some(e) = referee["error"].as_str() {
        eprintln!("referee ({forcing}): {e}");
    }
    let lines = std::iter::once(referee).chain(attempts.iter().map(|a| attempt_line(forcing, a)));
    for line in lines {
        std::io::Write::write_all(out, format!("{line}\n").as_bytes())
            .map_err(|e| format!("writing {}: {e}", transcript.display()))?;
    }
    Ok(clean)
}

/// One journaled attempt of a leg as a transcript line: its frame and outcome as
/// lowercase hex.
fn attempt_line(forcing: Southbound, a: &dpaa2_trace::Attempt) -> serde_json::Value {
    let hex = |f: &[u8; 64]| {
        f.iter().fold(String::with_capacity(128), |mut s, b| {
            let _ = write!(s, "{b:02x}");
            s
        })
    };
    let (response, errno) = match &a.outcome {
        dpaa2_trace::Outcome::Answered(rsp) => (Some(hex(rsp)), None),
        dpaa2_trace::Outcome::Refused { errno } => (None, Some(*errno)),
    };
    serde_json::json!({
        "kind": "attempt",
        "southbound": forcing.to_string(),
        "seq": a.seq,
        "family": a.family,
        "verb": a.verb,
        "command": hex(&a.command),
        "response": response,
        "errno": errno,
    })
}

/// Referees one completed leg: its tap capture beside the transcript against the
/// attempts its wire journaled, as one transcript line whose `error` names a
/// failed law, a missing capture, or an unparsable one (mc-portal-backend design D10).
fn referee_leg(
    results: &Path,
    forcing: Southbound,
    attempts: &[dpaa2_trace::Attempt],
) -> serde_json::Value {
    let tag = dpaa2_verify::board::driver::trace_tag(forcing);
    let path = results.join(dpaa2_verify::board::capture::capture_file(&tag, "mc"));
    let judged = std::fs::read_to_string(&path)
        .map_err(|e| format!("reading {}: {e}", path.display()))
        .and_then(|text| dpaa2_verify::board::capture::Corpus::parse(&text))
        .and_then(|tap| {
            let r =
                dpaa2_verify::board::referee::referee(&tap, attempts, Some(std::process::id()))?;
            Ok((r.sums(), r.check(tap.steps.len())))
        });
    match judged {
        Ok((s, check)) => serde_json::json!({
            "kind": "referee",
            "southbound": forcing.to_string(),
            "agreed": s.agreed,
            "mismatched": s.mismatched,
            "chatter": s.chatter,
            "refused": s.refused,
            "residue": s.residue,
            "foreign": s.foreign,
            "error": check.err(),
        }),
        Err(e) => serde_json::json!({
            "kind": "referee",
            "southbound": forcing.to_string(),
            "error": e,
        }),
    }
}

/// Renders a read-only fit-check sitting from a probe plan (design D12; ADR-0003):
/// `<id>.sh` (executable) and `<id>.plan.json`, into `out`. The id is the
/// plan's own suite name, and the recorded source is the probes path as
/// the operator spells it from the repository root, so regeneration is
/// byte-for-byte reproducible.
fn generate_fit_sitting(probes: &Path, out: &Path) -> Result<ExitCode, String> {
    let json = std::fs::read_to_string(probes)
        .map_err(|e| format!("reading {}: {e}", probes.display()))?;
    let plan = dpaa2_verify::board::driver::parse_probe_plan(&json)?;
    let suite = dpaa2_verify::board::fitcheck::generate_fit(&plan, &probes.display().to_string())?;

    std::fs::create_dir_all(out).map_err(|e| e.to_string())?;
    let script_path = out.join(format!("{}.sh", suite.plan.id));
    std::fs::write(&script_path, &suite.script).map_err(|e| e.to_string())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&script_path, std::fs::Permissions::from_mode(0o755))
            .map_err(|e| e.to_string())?;
    }
    let plan_path = out.join(format!("{}.plan.json", suite.plan.id));
    let plan_json = serde_json::to_string_pretty(&suite.plan).map_err(|e| e.to_string())?;
    std::fs::write(&plan_path, plan_json).map_err(|e| e.to_string())?;
    println!(
        "wrote {} ({} steps) and {}",
        script_path.display(),
        suite.plan.steps.len(),
        plan_path.display()
    );
    Ok(ExitCode::SUCCESS)
}

/// Parses a `--expect-refusal <N>=<STATUS NAME>` flag into a step index
/// and a status name. The name itself is validated against the MC status
/// table by `generate`, which also knows the trace length to reject an
/// out-of-range index.
fn parse_expect_refusal(spec: &str) -> Result<(usize, String), String> {
    let (n, name) = spec
        .split_once('=')
        .ok_or_else(|| format!("--expect-refusal expects `<N>=<STATUS NAME>`, got {spec:?}"))?;
    let idx = n
        .trim()
        .parse::<usize>()
        .map_err(|_| format!("--expect-refusal step index {n:?} is not a number"))?;
    Ok((idx, name.to_owned()))
}

/// A verdict-index run-label: the key `verdict::upsert` files a run under
/// within its suite (`--label`, defaulting to the results dir / transcript
/// stem). A newtype so the run-label slot is not a bare `String`; it is not an
/// interface name, so it grants no `validate`.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
struct RunLabel(String);

impl RunLabel {
    /// The label as a string slice, for the `verdict::upsert(&str)` boundary.
    fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Display for RunLabel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl AsRef<str> for RunLabel {
    fn as_ref(&self) -> &str {
        &self.0
    }
}

impl From<String> for RunLabel {
    fn from(s: String) -> Self {
        Self(s)
    }
}

impl From<&str> for RunLabel {
    fn from(s: &str) -> Self {
        Self(s.to_owned())
    }
}

impl std::str::FromStr for RunLabel {
    type Err = std::convert::Infallible;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Ok(Self::from(s))
    }
}

/// The parsed `diff` arguments, shared by its plan and transcript arms.
struct DiffArgs {
    plan: Option<PathBuf>,
    transcript: Option<PathBuf>,
    results: Option<PathBuf>,
    id: Option<String>,
    revision: Option<u32>,
    date: Option<String>,
    archive: Option<PathBuf>,
    label: Option<RunLabel>,
    index: PathBuf,
    no_index: bool,
}

/// The last path component as a `String`, empty when there is none.
fn base_name(path: &Path) -> String {
    path.file_name()
        .and_then(|s| s.to_str())
        .unwrap_or_default()
        .to_owned()
}

/// The file stem as a `String`, `transcript` when there is none.
fn stem_of(path: &Path) -> String {
    path.file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("transcript")
        .to_owned()
}

/// Seconds since the Unix epoch, now.
fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// A file's mtime in seconds since the epoch, 0 when unavailable.
fn mtime_secs(path: &Path) -> u64 {
    std::fs::metadata(path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_secs())
}

/// The newest mtime among a directory's files, 0 when empty/unavailable.
fn newest_mtime(dir: &Path) -> u64 {
    std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| e.metadata().ok())
        .filter_map(|m| m.modified().ok())
        .filter_map(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .max()
        .unwrap_or(0)
}

/// Writes a verdict to `path` as pretty JSON.
fn write_verdict_file(path: &Path, v: &Verdict) -> Result<(), String> {
    let json = serde_json::to_string_pretty(v).map_err(|e| e.to_string())?;
    std::fs::write(path, json).map_err(|e| format!("writing {}: {e}", path.display()))
}

/// Upserts `v` into the index unless `--no-index`; returns the index note
/// for the summary line.
fn maybe_upsert(args: &DiffArgs, v: &Verdict, label: &str) -> Result<String, String> {
    if args.no_index {
        return Ok("index untouched".to_owned());
    }
    let existing = std::fs::read_to_string(&args.index).unwrap_or_default();
    let mut index = verdict::parse_index(&existing)?;
    let archive = args.archive.as_ref().map(|p| p.display().to_string());
    if let Some(stamp) = &archive {
        // Only the new stamp is existence-checked: the bank machine holds the
        // archive, while clones lack the evidence dir (bead dpaa2-controlplane-ova.4).
        let path = match (stamp.strip_prefix("~/"), std::env::var_os("HOME")) {
            (Some(rest), Some(home)) => Path::new(&home).join(rest),
            _ => PathBuf::from(stamp),
        };
        if !path.is_file() {
            return Err(format!(
                "refusing to bank: --archive {stamp} does not exist ({})",
                path.display()
            ));
        }
    }
    verdict::upsert(&mut index, &v.suite, label, v, archive);
    let missing = verdict::unstamped(&index);
    if !missing.is_empty() {
        return Err(format!(
            "refusing to bank: no archive stamp on {} (dated on or after {}; pass --archive)",
            missing.join(", "),
            verdict::ARCHIVE_STAMP_FLOOR
        ));
    }
    if let Some(parent) = args.index.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    std::fs::write(&args.index, verdict::render_index(&index))
        .map_err(|e| format!("writing {}: {e}", args.index.display()))?;
    Ok(format!(
        "index {} [{} rev {}]",
        args.index.display(),
        v.suite,
        v.revision
    ))
}

/// Prints the one-line verdict summary.
fn print_verdict_line(v: &Verdict, verdict_path: &Path, idx_note: &str) {
    println!(
        "verdict: {} {}/{} → {}; {idx_note}",
        if v.pass { "pass" } else { "FAIL" },
        v.passed,
        v.judged,
        verdict_path.display()
    );
}

/// Runs `diff`, dispatching on `--plan` vs `--transcript`.
fn run_diff(args: &DiffArgs) -> Result<ExitCode, String> {
    match (&args.plan, &args.transcript) {
        (Some(plan), _) => run_diff_plan(&plan.clone(), args),
        (_, Some(transcript)) => run_diff_transcript(&transcript.clone(), args),
        // clap's required ArgGroup guarantees one of the two.
        _ => Err("--plan or --transcript is required".to_owned()),
    }
}

/// The `diff --plan` arm: diff result files, print the report, write the
/// verdict, upsert the index.
fn run_diff_plan(plan_path: &Path, args: &DiffArgs) -> Result<ExitCode, String> {
    let results = args.results.as_deref().ok_or("--plan requires --results")?;
    let plan_text = std::fs::read_to_string(plan_path)
        .map_err(|e| format!("reading {}: {e}", plan_path.display()))?;
    // A read-only fit-check plan carries `probes_file` where a batch plan
    // carries `trace_file`; route it to the fit judge (design D12; ADR-0003) so the
    // sitting's `diff --plan` header instruction actually works.
    let value: serde_json::Value = serde_json::from_str(&plan_text).map_err(|e| e.to_string())?;
    if value.get("probes_file").is_some() {
        return run_diff_fit(&plan_text, results, args);
    }
    let plan: generate::SuitePlan = serde_json::from_str(&plan_text).map_err(|e| e.to_string())?;
    let reports = generate::diff(&plan, |name| {
        std::fs::read_to_string(results.join(name)).ok()
    })?;

    let mut failed = 0usize;
    for r in &reports {
        match &r.verdict {
            None => println!("step {:>3}  -     {}", r.index, r.title),
            Some(v) if v.pass => {
                let exit = if v.exit.ok {
                    ""
                } else {
                    "  (exit nonzero, auxiliary)"
                };
                println!("step {:>3}  pass  {}{exit}", r.index, r.title);
            }
            Some(v) => {
                failed += 1;
                println!("step {:>3}  FAIL  {}", r.index, r.title);
                for m in &v.mismatches {
                    println!("            {m}");
                }
                if v.exit.ok {
                    println!("            (command exited clean; read-back is the observation)");
                }
            }
        }
    }
    println!("{}: {} steps, {} failed", plan.id, reports.len(), failed);

    let revision = args
        .revision
        .unwrap_or_else(|| verdict::revision_of(&base_name(results)));
    let date = args
        .date
        .clone()
        .unwrap_or_else(|| verdict::civil_date(newest_mtime(results)));
    let v = verdict::from_batch(
        &plan,
        &plan_text,
        &reports,
        |name| std::fs::read_to_string(results.join(name)).ok(),
        || {
            std::fs::read_dir(results)
                .into_iter()
                .flatten()
                .flatten()
                .filter_map(|e| e.file_name().into_string().ok())
                .collect()
        },
        revision,
        date,
    );
    // Per-step pool movement (the --pool-record instrument, ADR-0011):
    // recorded data, printed as RECORD lines and never touching pass/fail.
    // Silent when the suite carried no pool captures.
    for s in &v.steps {
        for mv in &s.pool_moves {
            println!("step {:>3}  RECORD  pool {mv}", s.index);
        }
    }
    let verdict_path = results.join("verdict.json");
    write_verdict_file(&verdict_path, &v)?;
    let label = args
        .label
        .clone()
        .unwrap_or_else(|| RunLabel::from(base_name(results)));
    let idx_note = maybe_upsert(args, &v, label.as_str())?;
    print_verdict_line(&v, &verdict_path, &idx_note);

    // Exit follows the verdict's overall pass, so a hook FAIL (which the
    // step report does not count) still fails the process; the printed
    // report above is unchanged.
    Ok(if v.pass {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    })
}

/// The `diff --plan` arm for a read-only fit-check plan (design D12; ADR-0003):
/// judge each step's captured exit against its declared shape, print the
/// same per-step report the batch arm does, write `verdict.json` and
/// upsert the index. An `any` step (the `intent status` drift report) prints as
/// unjudged — its nonzero exit is evidence for dispositioning, not a
/// failure.
fn run_diff_fit(plan_text: &str, results: &Path, args: &DiffArgs) -> Result<ExitCode, String> {
    use dpaa2_verify::board::fitcheck::{self, FitPlan};

    let plan: FitPlan = serde_json::from_str(plan_text).map_err(|e| e.to_string())?;
    let reports = fitcheck::fit_diff(&plan, |name| {
        std::fs::read_to_string(results.join(name)).ok()
    });

    let mut failed = 0usize;
    for (step, r) in plan.steps.iter().zip(&reports) {
        if step.exit == dpaa2_verify::board::driver::ExitShape::Any {
            println!("step {:>3}  -     {} (exit is evidence)", r.index, r.label);
        } else if r.verdict.pass {
            println!("step {:>3}  pass  {}", r.index, r.label);
        } else {
            failed += 1;
            println!("step {:>3}  FAIL  {}", r.index, r.label);
            println!("            {}", r.verdict.detail);
        }
    }
    println!("{}: {} steps, {} failed", plan.id, reports.len(), failed);

    let revision = args
        .revision
        .unwrap_or_else(|| verdict::revision_of(&base_name(results)));
    let date = args
        .date
        .clone()
        .unwrap_or_else(|| verdict::civil_date(newest_mtime(results)));
    let v = verdict::from_fit(
        &plan,
        plan_text,
        &reports,
        |name| std::fs::read_to_string(results.join(name)).ok(),
        revision,
        date,
    );
    let verdict_path = results.join("verdict.json");
    write_verdict_file(&verdict_path, &v)?;
    let label = args
        .label
        .clone()
        .unwrap_or_else(|| RunLabel::from(base_name(results)));
    let idx_note = maybe_upsert(args, &v, label.as_str())?;
    print_verdict_line(&v, &verdict_path, &idx_note);

    Ok(if v.pass {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    })
}

/// The `diff --transcript` arm: judge a transcript, print a per-step
/// table, write the verdict, upsert the index.
fn run_diff_transcript(transcript: &Path, args: &DiffArgs) -> Result<ExitCode, String> {
    let text = std::fs::read_to_string(transcript)
        .map_err(|e| format!("reading {}: {e}", transcript.display()))?;
    let stem = stem_of(transcript);
    let revision = args.revision.unwrap_or_else(|| verdict::revision_of(&stem));
    let date = args
        .date
        .clone()
        .unwrap_or_else(|| verdict::civil_date(mtime_secs(transcript)));
    let v = verdict::from_transcript(
        args.id.as_deref(),
        &base_name(transcript),
        &text,
        revision,
        date,
    )?;

    for s in &v.steps {
        let mark = match s.conform {
            Some(true) => "pass",
            Some(false) => "FAIL",
            None => "-",
        };
        println!("step {:>3}  {mark:<4}  {}", s.index, s.title);
        for m in &s.mismatches {
            println!("            {m}");
        }
    }
    println!("{}: {} steps, {} judged", v.suite, v.steps.len(), v.judged);

    let verdict_path = transcript.with_file_name(format!("{stem}.verdict.json"));
    write_verdict_file(&verdict_path, &v)?;
    let label = args.label.clone().unwrap_or_else(|| {
        let dir = transcript.parent().map(base_name).unwrap_or_default();
        RunLabel::from(if dir.is_empty() {
            stem.clone()
        } else {
            format!("{dir}/{stem}")
        })
    });
    let idx_note = maybe_upsert(args, &v, label.as_str())?;
    print_verdict_line(&v, &verdict_path, &idx_note);

    Ok(if v.pass {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    })
}

/// Folds a transcript into a verdict written beside it (the `drive`
/// path); a suite-less trace transcript falls back to its stem so a
/// verdict is still emitted. The index is never touched here.
fn write_transcript_verdict(
    transcript: &Path,
    suite_override: Option<&str>,
) -> Result<PathBuf, String> {
    let text = std::fs::read_to_string(transcript)
        .map_err(|e| format!("reading {}: {e}", transcript.display()))?;
    let name = base_name(transcript);
    let stem = stem_of(transcript);
    let revision = verdict::revision_of(&stem);
    let date = verdict::civil_date(now_secs());
    let v = verdict::from_transcript(suite_override, &name, &text, revision, date.clone())
        .or_else(|_| verdict::from_transcript(Some(&stem), &name, &text, revision, date))?;
    let path = transcript.with_file_name(format!("{stem}.verdict.json"));
    write_verdict_file(&path, &v)?;
    Ok(path)
}

/// Runs one snapshot subcommand.
fn run_snapshot(what: SnapshotCmd) -> Result<ExitCode, String> {
    use dpaa2_verify::board::snapshot;
    match what {
        SnapshotCmd::Render { out } => {
            let script = snapshot::render();
            std::fs::write(&out, &script).map_err(|e| format!("writing {}: {e}", out.display()))?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(&out, std::fs::Permissions::from_mode(0o755))
                    .map_err(|e| e.to_string())?;
            }
            println!("wrote {}", out.display());
            Ok(ExitCode::SUCCESS)
        }
        SnapshotCmd::Parse { dir, out } => {
            let snap = snapshot::parse(|name| std::fs::read_to_string(dir.join(name)).ok())?;
            let json = serde_json::to_string_pretty(&snap).map_err(|e| e.to_string())?;
            std::fs::write(&out, json).map_err(|e| format!("writing {}: {e}", out.display()))?;
            println!("wrote {}", out.display());
            Ok(ExitCode::SUCCESS)
        }
        SnapshotCmd::Diff { a, b } => {
            let read = |p: &PathBuf| -> Result<snapshot::Snapshot, String> {
                let text = std::fs::read_to_string(p)
                    .map_err(|e| format!("reading {}: {e}", p.display()))?;
                serde_json::from_str(&text).map_err(|e| format!("parsing {}: {e}", p.display()))
            };
            let (sa, sb) = (read(&a)?, read(&b)?);
            // Report the one-sided --resources case once (the committed
            // reference predates the capture; ADR-0011) rather than
            // flagging every pool. `diff` skips the comparison there.
            if !snapshot::resources_comparable(&sa, &sb)
                && (!sa.resources.is_empty() || !sb.resources.is_empty())
            {
                eprintln!(
                    "note: mc.global --resources present on only one side; skipping the pool comparison"
                );
            }
            let deltas = snapshot::diff(&sa, &sb);
            for line in &deltas {
                println!("{line}");
            }
            println!("{} deltas", deltas.len());
            Ok(if deltas.is_empty() {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A generate run takes exactly one source: a `--mbt` trace (with an
    /// id) or a read-only probe plan (which names its own suite), never
    /// both and never neither.
    #[test]
    fn generate_takes_a_trace_or_a_probe_plan_not_both() {
        assert!(
            Cli::try_parse_from([
                "v", "generate", "--trace", "t.json", "--id", "V-X-1", "--out", "o"
            ])
            .is_ok()
        );
        // A probe plan names its own suite, so --id is not required.
        assert!(Cli::try_parse_from(["v", "generate", "--probes", "p.json", "--out", "o"]).is_ok());
        assert!(
            Cli::try_parse_from([
                "v", "generate", "--trace", "t.json", "--probes", "p.json", "--out", "o",
            ])
            .is_err()
        );
        assert!(Cli::try_parse_from(["v", "generate", "--out", "o"]).is_err());
    }

    /// A drive run walks exactly one input: a model trace or a probe
    /// plan, never both and never neither.
    #[test]
    fn drive_takes_a_trace_or_a_probe_plan_not_both() {
        assert!(
            Cli::try_parse_from(["v", "drive", "--trace", "t.json", "--transcript", "r"]).is_ok()
        );
        assert!(
            Cli::try_parse_from(["v", "drive", "--probes", "p.json", "--transcript", "r"]).is_ok()
        );
        assert!(
            Cli::try_parse_from([
                "v",
                "drive",
                "--trace",
                "t.json",
                "--probes",
                "p.json",
                "--transcript",
                "r",
            ])
            .is_err()
        );
        assert!(Cli::try_parse_from(["v", "drive", "--transcript", "r"]).is_err());
    }

    /// `--recreate-probe` takes only a family with a CUE create shape, and only on livediff.
    #[test]
    fn recreate_probe_takes_a_shaped_family_on_livediff_only() {
        let livediff = |fam| {
            Cli::try_parse_from([
                "v",
                "livediff",
                "--trace",
                "t.json",
                "--route",
                "dpdbg=portal",
                "--transcript",
                "r",
                "--recreate-probe",
                fam,
            ])
        };
        assert!(livediff("dpdbg").is_ok());
        assert!(livediff("dpni").is_err());
        assert!(
            Cli::try_parse_from([
                "v",
                "drive",
                "--trace",
                "t.json",
                "--transcript",
                "r",
                "--recreate-probe",
                "dpdbg",
            ])
            .is_err()
        );
    }

    /// A livediff run names its trace, its route, and its transcript; none is
    /// optional.
    #[test]
    fn livediff_requires_a_trace_a_route_and_a_transcript() {
        let full = [
            "v",
            "livediff",
            "--trace",
            "t.json",
            "--route",
            "dpio=portal",
            "--transcript",
            "r",
        ];
        assert!(Cli::try_parse_from(full).is_ok());
        for drop in [2, 4, 6] {
            let partial: Vec<_> = full
                .iter()
                .enumerate()
                .filter(|(i, _)| *i != drop && *i != drop + 1)
                .map(|(_, a)| *a)
                .collect();
            assert!(Cli::try_parse_from(partial).is_err());
        }
    }

    /// `--lock-probe` refuses any route but dprc before the board is touched (bead
    /// dpaa2-controlplane-lah.28.1).
    #[test]
    fn livediff_lock_probe_refuses_a_non_dprc_route() {
        let run = RunClass {
            class: TrafficClass::ObjectLifecycleOnly,
            flagged: false,
        };
        let refused = run_livediff(
            Path::new("unread.json"),
            "dpni=portal",
            run,
            Path::new("unwritten"),
            &dpaa2_verify::board::adapter::CreateArgs::default(),
            None,
            false,
            true,
            None,
            None,
        );
        assert_eq!(refused, Err("lock-probe is not wired for dpni".to_owned()));
        assert!(
            Cli::try_parse_from([
                "v",
                "livediff",
                "--trace",
                "t.json",
                "--route",
                "dprc=portal",
                "--transcript",
                "r",
                "--lock-probe",
            ])
            .is_ok()
        );
    }

    /// `--refusal-probes` admits a family only when the export declares probes for it
    /// (ruling R-7.1-1 on bead dpaa2-controlplane-lvt1.16).
    #[test]
    fn livediff_refusal_probes_admits_declared_families_only() {
        let parse = |fam| {
            Cli::try_parse_from([
                "v",
                "livediff",
                "--trace",
                "t.json",
                "--route",
                "dpni=portal",
                "--transcript",
                "r",
                "--refusal-probes",
                fam,
            ])
        };
        assert!(parse("dpaiop").is_ok());
        assert!(parse("dprtc").is_ok());
        let refused = parse("dpni").err().unwrap().to_string();
        assert!(
            refused.contains("no declared refusal probes for dpni"),
            "{refused}"
        );
    }

    /// dprc's observe-differential leg names the inventory, each root dpni's far end, and
    /// each production `observe_pool` family.
    #[test]
    fn dprc_family_reads_name_the_production_reads() {
        struct Empty;
        impl dpaa2_mc::runner::Runner for Empty {
            fn run(&self, _: &[&str]) -> Result<String, dpaa2_api::core::error::Error> {
                Ok(String::new())
            }
        }
        let mc = dpaa2_mc::RestoolMc::with_runner(Empty, "dprc.1");
        let run = dpaa2_verify::board::livediff::Run::Baseline;
        let reads = |family| family_reads(family, run, &mc, &mc);
        let names: Vec<String> = reads(dpaa2_api::core::family::Family::Dprc)
            .unwrap()
            .0
            .into_iter()
            .map(|(name, _)| name)
            .collect();
        let mut expected = vec!["read_inventory".to_owned()];
        expected.extend(POOL_READS.iter().map(|f| format!("observe_pool({f})")));
        assert_eq!(names, expected);
        assert_eq!(
            reads(dpaa2_api::core::family::Family::Dpdmux).unwrap(),
            (Vec::new(), vec!["dpdmux counters".to_owned()])
        );
        assert_eq!(
            reads(dpaa2_api::core::family::Family::Dpseci).unwrap(),
            (Vec::new(), Vec::new())
        );
        assert_eq!(
            reads(dpaa2_api::core::family::Family::Dpio).unwrap(),
            (Vec::new(), Vec::new())
        );
    }

    /// The dpmac leg reads every census dpmac's stable fields; its counters never reach
    /// a reading and are named as the one gap (bead dpaa2-controlplane-lah.26 ruling).
    #[test]
    fn dpmac_family_reads_compare_stable_fields_and_name_the_counters() {
        use dpaa2_api::core::model::{DpmacId, LinkType, MacAddr};
        use dpaa2_api::families::dpmac::{CounterRead, CounterReadout};
        let mac = MacAddr::new([2, 0, 0, 0, 0, 5]);
        let mc = dpaa2_api::contract::fake::FakeBackend::new()
            .with_dpmac(DpmacId::new(5), LinkType::Phy, mac)
            .with_dpmac(DpmacId::new(11), LinkType::Fixed, mac);
        mc.set_counters(
            DpmacId::new(5),
            CounterReadout::Vocabulary(vec![("rx".to_owned(), CounterRead::Known(987_654))]),
        );
        let run = dpaa2_verify::board::livediff::Run::Candidate;
        let (reads, gaps) =
            family_reads(dpaa2_api::core::family::Family::Dpmac, run, &mc, &mc).unwrap();
        // One reading per census dpmac, in the census order.
        let mut names: Vec<&str> = reads.iter().map(|(name, _)| name.as_str()).collect();
        names.sort_unstable();
        assert_eq!(names, ["observe_dpmac(dpmac.11)", "observe_dpmac(dpmac.5)"]);
        let five = reads
            .iter()
            .find(|(n, _)| n == "observe_dpmac(dpmac.5)")
            .unwrap();
        assert_eq!(
            five.1,
            format!("OtherSerdesProtocol PhyManaged {mac} 10000")
        );
        assert!(reads.iter().all(|(_, r)| !r.contains("987654")));
        assert_eq!(gaps, ["dpmac counters"]);
    }

    /// The dpsw leg reads every root pool dpsw's attributes; its interface block never
    /// reaches a reading and is named as the one gap (ruling R-3.3-1).
    #[test]
    fn dpsw_family_reads_compare_stable_fields_and_name_the_ifaces() {
        use dpaa2_api::contract::{DpswDetail, DpswIfDetail, DpswIfFace};
        use dpaa2_api::core::model::{DprcId, ObjectRef};
        use dpaa2_api::families::dpsw::{
            ComponentType, CounterReadout, DpswCounterRead, IfLinkState, NumIfs, ObservedOpts,
        };
        use dpaa2_api::families::pool_lifecycle::{ObservedPoolObject, RawLabel};
        let dpsw = ObjectRef::new(dpaa2_api::core::family::Family::Dpsw, 3);
        let counters =
            CounterReadout::new(vec![("rx".to_owned(), DpswCounterRead::Known(987_654))]);
        let detail = DpswDetail {
            num_ifs: NumIfs::new(2).ok(),
            max_vlans: None,
            max_fdbs: None,
            max_fdb_entries: None,
            fdb_aging_time: None,
            max_fdb_mc_groups: None,
            component_type: Some(ComponentType::CVlan),
            flooding_cfg: None,
            broadcast_cfg: None,
            mem_size: Some(32),
            options: Some(ObservedOpts::empty()),
            ifaces: std::collections::BTreeMap::from([(
                0,
                DpswIfDetail {
                    face: DpswIfFace::Disconnected,
                    link: Some(IfLinkState::Up),
                    taildrop: None,
                    max_frame_length: Some(1536),
                    counters,
                },
            )]),
        };
        let mc = dpaa2_api::contract::fake::FakeBackend::new()
            .with_pool_object(
                DprcId::ROOT,
                ObservedPoolObject {
                    object: dpsw,
                    label: RawLabel::from(""),
                    plugged: true,
                    drawn: false,
                },
            )
            .with_dpsw_detail(dpsw, detail);
        let run = dpaa2_verify::board::livediff::Run::Candidate;
        let (reads, gaps) =
            family_reads(dpaa2_api::core::family::Family::Dpsw, run, &mc, &mc).unwrap();
        let [(name, reading)] = &reads[..] else {
            panic!("one reading per pool dpsw: {reads:?}");
        };
        assert_eq!(name, "observe_dpsw(dpsw.3)");
        assert!(reading.contains("Some(32)"), "mem_size compares: {reading}");
        assert!(
            !reading.contains("987654") && !reading.contains("1536") && !reading.contains("Up")
        );
        assert_eq!(gaps, ["dpsw ifaces"]);
    }

    #[test]
    fn dpdmux_family_reads_compare_attributes_and_ports_and_name_the_counters() {
        use dpaa2_api::contract::{DpdmuxDetail, DpdmuxIfDetail, DpswIfFace};
        use dpaa2_api::core::model::{DprcId, ObjectRef};
        use dpaa2_api::families::dpdmux::{Method, ObservedOpts};
        use dpaa2_api::families::dpsw::{CounterReadout, DpswCounterRead, IfLinkState};
        use dpaa2_api::families::pool_lifecycle::{ObservedPoolObject, RawLabel};
        let dpdmux = ObjectRef::new(dpaa2_api::core::family::Family::Dpdmux, 0);
        let dpmac = ObjectRef::new(dpaa2_api::core::family::Family::Dpmac, 17);
        let counters =
            CounterReadout::new(vec![("rx".to_owned(), DpswCounterRead::Known(987_654))]);
        let detail = DpdmuxDetail {
            id: Some(0),
            plugged: Some(true),
            options: Some(ObservedOpts::empty()),
            method: Some(Method::Mac),
            manip: None,
            num_ifs: Some(1),
            default_if: Some(1),
            mem_size: Some(0),
            max_dmat_entries: None,
            max_mc_groups: None,
            max_vlan_ids: None,
            custom_key_size: None,
            ifaces: std::collections::BTreeMap::from([(
                0,
                DpdmuxIfDetail {
                    face: DpswIfFace::Connected(dpmac),
                    link: Some(IfLinkState::Up),
                    max_frame_length: Some(1536),
                    counters,
                },
            )]),
        };
        let mc = dpaa2_api::contract::fake::FakeBackend::new()
            .with_pool_object(
                DprcId::ROOT,
                ObservedPoolObject {
                    object: dpdmux,
                    label: RawLabel::from(""),
                    plugged: true,
                    drawn: false,
                },
            )
            .with_dpdmux_detail(dpdmux, detail);
        let run = dpaa2_verify::board::livediff::Run::Candidate;
        let (reads, gaps) =
            family_reads(dpaa2_api::core::family::Family::Dpdmux, run, &mc, &mc).unwrap();
        let [(name, reading)] = &reads[..] else {
            panic!("one reading per pool dpdmux: {reads:?}");
        };
        assert_eq!(name, "observe_dpdmux(dpdmux.0)");
        assert!(
            reading.contains("dpmac.17") && reading.contains("Up") && reading.contains("1536"),
            "ports compare: {reading}"
        );
        assert!(!reading.contains("987654"), "counters stay out: {reading}");
        assert_eq!(gaps, ["dpdmux counters"]);
    }

    /// The dpseci leg reads every root pool dpseci's detail whole, the portal readout
    /// included, and names no gap (bead dpaa2-controlplane-lah.27.18).
    #[test]
    fn dpseci_family_reads_compare_the_whole_detail_and_name_no_gap() {
        use dpaa2_api::contract::{DpseciDetail, DpseciPortalReadout};
        use dpaa2_api::core::model::{DprcId, ObjectRef};
        use dpaa2_api::families::dpseci::{DpseciOpt, OptionMask};
        use dpaa2_api::families::pool_lifecycle::{ObservedPoolObject, RawLabel};
        let dpseci = ObjectRef::new(dpaa2_api::core::family::Family::Dpseci, 0);
        let detail = DpseciDetail {
            num_tx_queues: Some(2),
            num_rx_queues: Some(2),
            tx_priorities: vec![2, 4],
            portal: DpseciPortalReadout::Observed {
                options: OptionMask::empty().with_flag(DpseciOpt::HasCg),
                api_major: 5,
                api_minor: 3,
            },
        };
        let mc = dpaa2_api::contract::fake::FakeBackend::new()
            .with_pool_object(
                DprcId::ROOT,
                ObservedPoolObject {
                    object: dpseci,
                    label: RawLabel::from(""),
                    plugged: true,
                    drawn: false,
                },
            )
            .with_dpseci_detail(dpseci, detail);
        let run = dpaa2_verify::board::livediff::Run::Candidate;
        let (reads, gaps) =
            family_reads(dpaa2_api::core::family::Family::Dpseci, run, &mc, &mc).unwrap();
        let [(name, reading)] = &reads[..] else {
            panic!("one reading per pool dpseci: {reads:?}");
        };
        assert_eq!(name, "observe_dpseci(dpseci.0)");
        assert!(
            reading.starts_with("Some(2) Some(2) [2, 4] Observed")
                && reading.contains("HasCg")
                && reading.contains("api_major: 5")
                && reading.contains("api_minor: 3"),
            "the whole detail compares: {reading}"
        );
        assert_eq!(gaps, Vec::<String>::new());
    }

    /// The dpcon leg reads the root pool rows without `drawn` and names no gap (bead
    /// dpaa2-controlplane-lah.27.23).
    #[test]
    fn dpcon_family_reads_compare_the_root_rows_and_name_no_gap() {
        use dpaa2_api::core::model::{DprcId, ObjectRef};
        use dpaa2_api::families::pool_lifecycle::{ObservedPoolObject, RawLabel};
        let row = |id, drawn| ObservedPoolObject {
            object: ObjectRef::new(dpaa2_api::core::family::Family::Dpcon, id),
            label: RawLabel::from(""),
            plugged: true,
            drawn,
        };
        let mc = dpaa2_api::contract::fake::FakeBackend::new()
            .with_pool_object(DprcId::ROOT, row(0, false))
            .with_pool_object(DprcId::ROOT, row(1, true));
        let run = dpaa2_verify::board::livediff::Run::Candidate;
        let (reads, gaps) =
            family_reads(dpaa2_api::core::family::Family::Dpcon, run, &mc, &mc).unwrap();
        let [(name, reading)] = &reads[..] else {
            panic!("one reading of the root rows: {reads:?}");
        };
        assert_eq!(name, "observe_pool(dpcon)");
        assert!(
            reading.contains("dpcon.0") && reading.contains("dpcon.1"),
            "{reading}"
        );
        assert!(!reading.contains("false"), "drawn stays out: {reading}");
        assert_eq!(gaps, Vec::<String>::new());
    }

    /// Every family has an observe differential, so no routed family refuses the Baseline run.
    #[test]
    fn every_family_reads_without_refusal() {
        let mc = dpaa2_api::contract::fake::FakeBackend::new();
        let run = dpaa2_verify::board::livediff::Run::Baseline;
        for family in dpaa2_api::core::family::ALL_FAMILIES {
            let reads = family_reads(family, run, &mc, &mc);
            assert!(reads.is_ok(), "{family}: {reads:?}");
        }
        // dprtc's arm reads the DPL-born dprtc.0's session (ruling R-7.1-4 on bead
        // dpaa2-controlplane-lvt1.16).
        let (reads, gaps) =
            family_reads(dpaa2_api::core::family::Family::Dprtc, run, &mc, &mc).unwrap();
        assert_eq!(
            reads,
            [
                ("observe_pool(dprtc)".to_owned(), "[]".to_owned()),
                (
                    "read(DprtcAttributes dprtc.0)".to_owned(),
                    "DprtcAttributes(DprtcAttributes { id: Some(0), version: Some((2, 0)) })"
                        .to_owned()
                ),
            ]
        );
        assert_eq!(gaps, Vec::<String>::new());
    }

    /// The dpni leg reads every census dpni's link state and names no gap.
    #[test]
    fn dpni_family_reads_name_each_census_link_state() {
        use dpaa2_api::core::model::{DpniId, ObservedDpni};
        let dpni = |id| ObservedDpni {
            id: DpniId::new(id),
            label: None,
            connected_to: None,
            mac: None,
            netdev: None,
            attributes: std::collections::BTreeMap::new(),
            cfg_observation: None,
        };
        let mc = dpaa2_api::contract::fake::FakeBackend::new()
            .with_dpni(dpni(0))
            .with_dpni(dpni(7));
        let run = dpaa2_verify::board::livediff::Run::Candidate;
        let (mut reads, gaps) =
            family_reads(dpaa2_api::core::family::Family::Dpni, run, &mc, &mc).unwrap();
        reads.sort_unstable();
        assert_eq!(
            reads,
            [
                ("dpni_get_link_state(dpni.0)".to_owned(), "Down".to_owned()),
                ("dpni_get_link_state(dpni.7)".to_owned(), "Down".to_owned()),
            ]
        );
        assert_eq!(gaps, Vec::<String>::new());
    }

    /// The kernel-log window keeps everything from the marker on when it
    /// is present, and the whole log when it is absent.
    #[test]
    fn kernel_log_window_keeps_the_suffix_from_the_marker() {
        let log = "a\nb MARK here\nc\n";
        assert_eq!(lines_from_marker(log, "MARK"), "b MARK here\nc\n");
        // Marker absent → whole log unchanged.
        assert_eq!(lines_from_marker("x\ny\n", "MARK"), "x\ny\n");
    }

    /// A `diff` run judges exactly one input: a plan or a transcript,
    /// never both and never neither.
    #[test]
    fn diff_takes_a_plan_or_a_transcript_not_both() {
        assert!(Cli::try_parse_from(["v", "diff", "--plan", "p.json", "--results", "r"]).is_ok());
        assert!(Cli::try_parse_from(["v", "diff", "--transcript", "t.jsonl"]).is_ok());
        assert!(
            Cli::try_parse_from([
                "v",
                "diff",
                "--plan",
                "p.json",
                "--transcript",
                "t.jsonl",
                "--results",
                "r",
            ])
            .is_err()
        );
        assert!(Cli::try_parse_from(["v", "diff"]).is_err());
    }

    /// The snapshot subcommand parses its three forms: `render --out`,
    /// `parse <dir> --out`, and `diff <a> <b>`.
    #[test]
    fn snapshot_parses_render_parse_and_diff() {
        assert!(Cli::try_parse_from(["v", "snapshot", "render", "--out", "s.sh"]).is_ok());
        assert!(Cli::try_parse_from(["v", "snapshot", "parse", "cap", "--out", "s.json"]).is_ok());
        assert!(Cli::try_parse_from(["v", "snapshot", "diff", "a.json", "b.json"]).is_ok());
        // --out is required for render; diff needs both files.
        assert!(Cli::try_parse_from(["v", "snapshot", "render"]).is_err());
        assert!(Cli::try_parse_from(["v", "snapshot", "diff", "a.json"]).is_err());
    }

    /// The conformance subcommand needs a witness, a trace, a name, and an out dir; the
    /// corpus defaults.
    #[test]
    fn conformance_parses_its_inputs() {
        let base = [
            "v",
            "conformance",
            "--witness",
            "w.json",
            "--trace",
            "t.itf.json",
            "--name",
            "run1",
        ];
        let Ok(cli) = Cli::try_parse_from(base.iter().chain(&["--out", "o"])) else {
            panic!("the full form parses");
        };
        let Command::Conformance { corpus, .. } = cli.command else {
            panic!("parses as conformance");
        };
        assert_eq!(corpus, PathBuf::from("data/dpaa2/lx2160a/conformance"));
        assert!(Cli::try_parse_from(base).is_err());
    }

    /// A fake wire that logs one frame per carried step into a log the test also holds.
    struct TapWire(
        dpaa2_api::contract::fake::FakeWire,
        std::rc::Rc<std::cell::RefCell<dpaa2_trace::CaptureLog>>,
    );

    impl WireControl for TapWire {
        fn actuate(&self, step: &dpaa2_api::contract::Primitive) -> dpaa2_api::contract::Actuated {
            self.1
                .borrow_mut()
                .append([1; 64], [0; 64], "dprc", "create_cont");
            self.0.actuate(step)
        }
    }

    impl CaptureSource for TapWire {
        fn drain_captures(&self) -> Vec<dpaa2_trace::Capture> {
            self.1.borrow_mut().drain()
        }
    }

    /// Answers every `dprc show` with the two containers the fake wire mints.
    struct ShowBoard;

    impl dpaa2_verify::board::driver::BoardIo for ShowBoard {
        fn restool(&mut self, _: &[String]) -> dpaa2_verify::board::driver::RestoolRun {
            dpaa2_verify::board::driver::RestoolRun {
                ok: true,
                stdout: "dprc.2   unplugged\ndprc.3   unplugged\n".to_owned(),
                stderr: String::new(),
            }
        }
        fn exec(&mut self, _: &[String]) -> (Option<i32>, String) {
            unreachable!("a trace walk runs no hand-authored command")
        }
        fn sysfs_write(&mut self, _: &str, _: &str) -> bool {
            true
        }
        fn sysfs_read(&mut self, _: &str) -> Option<String> {
            None
        }
        fn settle(&mut self) {}
    }

    /// Scripted operator: answers each confirmation in turn, then steps.
    struct Answers(Vec<dpaa2_verify::board::driver::Decision>);

    impl dpaa2_verify::board::driver::Prompt for Answers {
        fn confirm(&mut self, _: &str, _: bool) -> dpaa2_verify::board::driver::Decision {
            if self.0.is_empty() {
                dpaa2_verify::board::driver::Decision::Step
            } else {
                self.0.remove(0)
            }
        }
        fn note(&mut self, _: &str) {}
    }

    /// init: dprc.1; two steps, each creating a child container.
    fn two_creates() -> dpaa2_verify::board::adapter::MbtTrace {
        use dpaa2_verify::board::adapter::{
            BindView, MachineView, MbtStep, MbtTrace, ModelAction, ObjRef, ObjView,
        };
        let dprc = |num| ObjRef {
            fam: dpaa2_api::core::family::Family::Dprc,
            num,
        };
        let view = |parent, plugged| ObjView {
            parent,
            plugged,
            bus_visible: true,
            bind: BindView::Unbound,
            link_up: false,
        };
        let mut init = MachineView::default();
        init.objs.insert(dprc(1), view(None, true));
        let mut first = init.clone();
        first.objs.insert(dprc(100), view(Some(dprc(1)), false));
        let mut second = first.clone();
        second.objs.insert(dprc(101), view(Some(dprc(1)), false));
        let step = |post| MbtStep {
            action: ModelAction::CreateContainer { parent: dprc(1) },
            post,
        };
        MbtTrace {
            init,
            steps: vec![step(first), step(second)],
        }
    }

    /// One `drive_wire` run over a fresh fake: its outcome and the frames left undrained.
    fn drive_fake(
        journal: Option<&Path>,
        answers: Vec<dpaa2_verify::board::driver::Decision>,
    ) -> (dpaa2_verify::board::driver::Outcome, usize) {
        let log = std::rc::Rc::new(std::cell::RefCell::new(dpaa2_trace::CaptureLog::new(
            Provenance::ObservedFake,
        )));
        let wire = TapWire(
            dpaa2_api::contract::fake::FakeWire::new(2),
            std::rc::Rc::clone(&log),
        );
        let cfg = dpaa2_verify::board::driver::DriveConfig {
            run: RunClass {
                class: TrafficClass::ObjectLifecycleOnly,
                flagged: false,
            },
            learning: true,
            southbound: Southbound::Restool,
            complete: false,
            rebind_settles: 3,
        };
        let outcome = drive_wire(
            &two_creates(),
            cfg,
            &dpaa2_verify::board::adapter::CreateArgs::default(),
            wire,
            &mut ShowBoard,
            &mut Answers(answers),
            &mut Vec::new(),
            journal.map(|p| (p, Provenance::ObservedFake)),
        )
        .unwrap();
        let undrained = log.borrow_mut().drain_attempts().len();
        (outcome, undrained)
    }

    /// `--journal` writes a witness of every journaled step that parses back to the live
    /// journal; an early stop writes what ran; absent, nothing is written and nothing drains
    /// the wire (bead dpaa2-controlplane-4dy6.13).
    #[test]
    fn drive_journal_writes_a_witness_only_when_asked() {
        use dpaa2_api::core::model::DprcId;
        use dpaa2_api::plan::rollback::{ActuationRecord, RunJournal};
        use dpaa2_verify::board::driver::{Decision, Outcome};
        let dir = std::env::temp_dir().join(format!("dpaa2-verify-journal-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("run.json");

        let (outcome, undrained) = drive_fake(Some(&path), Vec::new());
        assert_eq!(outcome, Outcome::Completed);
        assert_eq!(undrained, 0, "the recording layer drained every frame");
        let text = std::fs::read_to_string(&path).unwrap();
        let (journal, provenance) = dpaa2_verify::intent::witness::parse(&text).unwrap();
        assert_eq!(provenance, Provenance::ObservedFake);
        // The live run journals one row per create, each with the one frame its step left.
        let mut live = RunJournal::new();
        for (seq, n) in [(0, 2), (1, 3)] {
            let attempt = dpaa2_trace::Attempt {
                seq,
                command: [1; 64],
                outcome: dpaa2_trace::Outcome::Answered([0; 64]),
                family: "dprc",
                verb: "create_cont",
                provenance: Provenance::ObservedFake,
            };
            let record = ActuationRecord::DprcCreated {
                dprc: DprcId::new(n),
            };
            live.append(record, vec![attempt]);
        }
        assert!(journal.entries().eq(live.entries()));

        let (outcome, _) = drive_fake(Some(&path), vec![Decision::Step, Decision::Abort]);
        assert_eq!(outcome, Outcome::Aborted(1));
        let (journal, _) =
            dpaa2_verify::intent::witness::parse(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(journal.len(), 1, "an early stop keeps what ran");

        std::fs::remove_file(&path).unwrap();
        let (outcome, undrained) = drive_fake(None, Vec::new());
        assert_eq!(outcome, Outcome::Completed);
        assert_eq!(undrained, 2, "no recording layer drained the wire");
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
