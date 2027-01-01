//! The online MBT driver (design D6; ADR-0003 §3).
//!
//! Operator-launched, never autonomous: the driver walks a model trace
//! against the live board with step / pause / abort in the operator's
//! hands and a full transcript of every action, expectation, and
//! observation. While a family is in learning mode every step requires
//! explicit confirmation; promotion to free-running (per-block, abort on
//! divergence) follows a family's model surviving a complete batch suite
//! and is recorded in the owning change — the driver takes promotion as
//! an input, it never decides it. Scenarios touching root-container
//! residents (dprtc, dpdbg) force per-step confirmation regardless of
//! promotion, because they cannot be scratch-contained.
//!
//! Beside model traces the driver walks [`ProbePlan`]s: hand-authored
//! step lists for the questions no trace can ask — refusals, and
//! write-only or read-only surfaces the model does not carry. Probe runs
//! are always per-step, and add a skip key because probe outcomes branch.
//!
//! The core is I/O-generic ([`BoardIo`], [`Prompt`], and the
//! [`WireControl`] port) so the walk, the confirmation flow, and the
//! transcript are testable with no board; the CLI wires the real
//! restool/sysfs/stdin implementations. Trace steps actuate through the
//! wire-primitive port, never a rendered command line; the typed outcome and
//! the backend's raw evidence land in the transcript beside the read-back
//! that alone decides the verdict (mc-portal-backend design D16).

use dpaa2_api::contract::{Actuated, Applied, Evidence, WireControl};
use dpaa2_mc::{Backend, LEDGER_PROJECTION};
use dpaa2_trace::{Attempt, Capture, CaptureSource};

use crate::board::adapter::{
    Actuation, Binding, CreateArgs, ExitEvidence, Expected, Family, MbtTrace, ModelAction, ObjRef,
    Observed, Probe, StepVerdict, SysfsWrite, actuation, dev_path, expect, readback, unbind_writes,
};
use crate::board::capture::Recorder;
use crate::board::safety::{self, RunClass, TrafficClass};

/// The operator's answer to a confirmation prompt. Pause is not a
/// decision — the prompt simply waits until the operator answers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decision {
    /// Execute this step.
    Step,
    /// Leave this step unrun and go on to the next. Offered on probe
    /// steps only (`skippable`), where an earlier answer can make a
    /// later step moot; a trace's steps depend on each other and are
    /// not skippable.
    Skip,
    /// Stop the run here; the teardown of what was created is the
    /// operator's session (the transcript lists every created object).
    Abort,
}

/// The operator's channel.
pub trait Prompt {
    /// Asks before a step (learning mode) or after a divergence.
    /// [`Decision::Skip`] is an answer only when `skippable`.
    fn confirm(&mut self, question: &str, skippable: bool) -> Decision;
    /// Shows the operator what a step declares and what the board
    /// answered. Never a question.
    fn note(&mut self, text: &str);
}

/// One read-back restool invocation's outcome. The exit flag is auxiliary
/// evidence only; stderr is where the MC status text lands.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RestoolRun {
    /// Whether the command exited zero. Auxiliary evidence, never an
    /// observation.
    pub ok: bool,
    /// Captured standard output (the created name, the `dprc show` text).
    pub stdout: String,
    /// Captured standard error — the MC status text of a refusal.
    pub stderr: String,
}

/// The board side: read-back probes, hand-authored commands, and sysfs
/// access. MC mutations never pass here: they ride the [`WireControl`] port.
pub trait BoardIo {
    /// Runs a read-back `restool` probe with `argv`; returns its
    /// [`RestoolRun`]. The exit flag is auxiliary evidence only — never an
    /// observation.
    fn restool(&mut self, argv: &[String]) -> RestoolRun;
    /// Runs a probe step's command — `argv[0]` is the binary — and
    /// returns its exit code (`None` when it never exited: signal or
    /// failed spawn) with stdout and stderr captured whole. Probes ask
    /// about refusals, so the message is the evidence and the exit
    /// status alone is never enough.
    fn exec(&mut self, argv: &[String]) -> (Option<i32>, String);
    /// Writes a sysfs attribute; returns whether the write succeeded.
    fn sysfs_write(&mut self, path: &str, value: &str) -> bool;
    /// Reads a sysfs attribute or link target; `None` when absent.
    fn sysfs_read(&mut self, path: &str) -> Option<String>;
    /// Waits for the board to take an awaited step (kernel probe etc.).
    fn settle(&mut self);
}

/// Which backend each family's wire primitives ride for one trace run: the
/// `--southbound` lever (mc-portal-backend design D8, D16). Named on every
/// transcript line; suites and plans never carry it, so one frozen suite runs
/// unedited under any forcing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Southbound {
    /// Each family rides the backend the migration ledger defaults it to.
    Ledger,
    /// Every family rides restool; the portal is never opened.
    Restool,
    /// Every ledger family rides the portal.
    Portal,
    /// The ledger default with this one family routed to the named backend: the
    /// campaign shape (mc-portal-backend design D8). Built through
    /// [`Southbound::route`], which admits ledger families only.
    Route {
        /// The family the route moves.
        family: Family,
        /// The backend it rides.
        backend: Backend,
    },
}

impl Southbound {
    /// The ledger default with `family` routed to `backend`.
    ///
    /// # Errors
    ///
    /// Fails for a family outside the migration ledger: it has no portal
    /// leg to route onto.
    pub fn route(family: Family, backend: Backend) -> Result<Self, String> {
        if LEDGER_PROJECTION.iter().any(|(f, _)| *f == family) {
            Ok(Self::Route { family, backend })
        } else {
            Err(format!(
                "{family} is not a migration-ledger family; only ledger families route"
            ))
        }
    }

    /// Parses a `<family>=<backend>` route spec into the pair [`Southbound::route`]
    /// takes, naming the half that does not parse.
    ///
    /// # Errors
    ///
    /// Fails on a missing `=` or an unknown family or backend.
    pub fn parse_route(spec: &str) -> Result<(Family, Backend), String> {
        let (family, backend) = spec
            .split_once('=')
            .ok_or_else(|| format!("route `{spec}` is not <family>=<backend>"))?;
        let family = dpaa2_api::core::family::ALL_FAMILIES
            .into_iter()
            .find(|f| f.as_str() == family)
            .ok_or_else(|| format!("unknown family `{family}` in route `{spec}`"))?;
        let backend = match backend {
            "restool" => Backend::Restool,
            "portal" => Backend::Portal,
            other => return Err(format!("unknown backend `{other}` in route `{spec}`")),
        };
        Ok((family, backend))
    }

    /// The per-family projection this forcing routes by.
    #[must_use]
    pub fn projection(self) -> Vec<(Family, Backend)> {
        LEDGER_PROJECTION
            .iter()
            .map(|&(family, ledger)| {
                let backend = match self {
                    Self::Restool => Backend::Restool,
                    Self::Portal => Backend::Portal,
                    Self::Route { family: f, backend } if f == family => backend,
                    Self::Ledger | Self::Route { .. } => ledger,
                };
                (family, backend)
            })
            .collect()
    }

    /// Whether any family rides the portal, so the portal must be opened.
    #[must_use]
    pub fn needs_portal(self) -> bool {
        self.projection().iter().any(|(_, b)| *b == Backend::Portal)
    }
}

impl std::fmt::Display for Southbound {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Ledger => f.write_str("ledger"),
            Self::Restool => f.write_str("restool"),
            Self::Portal => f.write_str("portal"),
            Self::Route { family, backend } => {
                let to = match backend {
                    Backend::Restool => "restool",
                    Backend::Portal => "portal",
                };
                write!(f, "ledger, {family} routed to {to}")
            }
        }
    }
}

/// Driver configuration for one run.
#[derive(Debug, Clone, Copy)]
pub struct DriveConfig {
    /// Declared traffic class and per-run flag (enforced per command).
    pub run: RunClass,
    /// Per-step confirmation. `false` is only honored for scenarios the
    /// owning change has promoted; root-container scenarios override it.
    pub learning: bool,
    /// The backend forcing the wire port was built with, named on every
    /// trace transcript line.
    pub southbound: Southbound,
    /// Drive to completion: read-back verdicts are recorded and never stop the walk,
    /// and a step that cannot be actuated is recorded and passed. Differential legs
    /// only (mc-portal-backend design D7); every other run keeps the stop rule.
    pub complete: bool,
    /// The most settles a boot dpmac's bus-settle re-bind is polled for: a calibration
    /// knob like livediff's settle budget (bead dpaa2-controlplane-lah.26.5).
    pub rebind_settles: u32,
}

/// The standalone dpmac driver a binding bracket releases and awaits back.
pub(crate) const DPMAC_DRIVER: &str = "fsl_dpaa2_mac";

/// The bus-settle re-bind a binding bracket awaited after a step (bead
/// dpaa2-controlplane-lah.26.5).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Rebound {
    /// The board name awaited.
    pub object: String,
    /// CONFIRM: `fsl_dpaa2_mac` holds it again.
    pub confirmed: bool,
    /// The driver link last read, if any.
    pub driver: Option<String>,
    /// The settles taken.
    pub settles: u32,
}

/// Polls `dev`'s driver link for `fsl_dpaa2_mac`, one settle before each read, at
/// most `settles` times; the settles taken and the last link read. Bounded by count
/// times the board's settle pause, not wall time: a re-bind slower than that reads as
/// unconfirmed (V-FLIP-DPMAC-1 probe rev1 saw it within one bus settle).
pub(crate) fn await_dpmac_driver(
    io: &mut dyn BoardIo,
    dev: &str,
    settles: u32,
) -> (u32, Option<String>) {
    let mut link = None;
    for taken in 1..=settles {
        io.settle();
        link = io.sysfs_read(&dev_path(dev, "driver"));
        if link.as_deref().is_some_and(|l| l.ends_with(DPMAC_DRIVER)) {
            return (taken, link);
        }
    }
    (settles, link)
}

/// One transcript line: the action, what was driven, what the model
/// expected, and what the board's read-back observed.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct StepRecord {
    /// Step index in the trace.
    pub index: usize,
    /// Human-readable action description.
    pub title: String,
    /// The step taken — the wire primitive or the sysfs writes — empty for
    /// awaited steps.
    pub commands: Vec<String>,
    /// The wire primitive's typed outcome, auxiliary evidence only.
    #[serde(default)]
    pub outcome: Option<String>,
    /// The run's backend forcing ([`Southbound`]), as the operator chose it.
    #[serde(default)]
    pub southbound: String,
    /// The backend's raw runs for the wire primitive, verbatim.
    #[serde(default)]
    pub raw: Vec<RawRun>,
    /// Reason the step was awaited rather than driven, if so.
    pub awaited: Option<String>,
    /// The instruction the operator was shown and acked, when the await
    /// was one only a human can take (enable, disable, link change).
    pub instruction: Option<String>,
    /// Board name bound for a created object, if any.
    pub created: Option<String>,
    /// stderr of every command this step ran, driven and probe, in
    /// order — the MC status text of a refusal.
    #[serde(default)]
    pub stderr: String,
    /// The model's expectation for this step's probes.
    pub expected: Option<Expected>,
    /// What the probes read back.
    pub observed: Option<Observed>,
    /// The judgement (read-back only; exit is auxiliary inside it).
    pub verdict: Option<StepVerdict>,
    /// The portal's refusal facts for the wire primitive, rendered.
    #[serde(default)]
    pub portal: Vec<String>,
    /// The wire primitive's typed outcome and evidence, kept in memory beside their
    /// renderings; never serialized.
    #[serde(skip)]
    pub actuated: Option<std::rc::Rc<Actuated>>,
    /// The frames the wire primitive carried, every session of the step, drained
    /// from the wire's capture log; never serialized (mc-portal-backend design D10).
    #[serde(skip)]
    pub captures: Vec<Capture>,
    /// Every attempt the wire primitive sent, refused and resent ones included, in
    /// wire order; `captures` is its answered view. Never serialized
    /// (mc-portal-backend design D18).
    #[serde(skip)]
    pub attempts: Vec<Attempt>,
    /// The boot dpmac the binding bracket unbound before this step's destroy (bead
    /// dpaa2-controlplane-lah.26.5).
    #[serde(default)]
    pub unbound: Option<String>,
    /// The bus-settle re-bind the bracket awaited after this step.
    #[serde(default)]
    pub rebound: Option<Rebound>,
}

/// One raw backend run as the transcript keeps it: restool's own text, the
/// findings-grade refusal wording (mc-portal-backend design D16).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct RawRun {
    /// The argv after the binary name.
    pub argv: Vec<String>,
    /// Captured standard output.
    pub stdout: String,
    /// Captured standard error.
    pub stderr: String,
    /// The exit code, `None` on signal death.
    pub code: Option<i32>,
}

/// How a drive ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// Every step ran and conformed.
    Completed,
    /// The operator aborted at the contained step index.
    Aborted(usize),
    /// A read-back diverged at the step index and the run stopped
    /// (promoted mode, or the operator declined to continue).
    Diverged(usize),
}

/// Appends one trace step's record to the transcript as JSON.
fn transcribe_step(transcript: &mut dyn std::io::Write, record: &StepRecord) -> Result<(), String> {
    writeln!(
        transcript,
        "{}",
        serde_json::to_string(record).map_err(|e| e.to_string())?
    )
    .map_err(|e| e.to_string())
}

/// Renders a sysfs write for the transcript.
fn render(w: &SysfsWrite) -> String {
    format!("echo {} > {}", w.value, w.path)
}

/// Renders a wire primitive's typed outcome for the transcript.
pub(crate) fn render_outcome(
    outcome: &Result<Result<Applied, dpaa2_api::core::error::Error>, dpaa2_api::core::error::Error>,
) -> String {
    match outcome {
        Ok(Ok(Applied::Done)) => "applied".to_owned(),
        Ok(Ok(Applied::Created(obj))) => format!("created {obj}"),
        Ok(Err(e)) => format!("refused: {e}"),
        Err(e) => format!("transport: {e}"),
    }
}

/// Walks a model trace against the board, actuating through `wire`.
///
/// Every step passes the safety envelope immediately before it runs;
/// each step's record is appended to `transcript` (JSON lines) as it
/// completes, so an abort still leaves the full history on disk. An
/// awaited step nothing on the board takes — enable, disable, link
/// change — stops for the operator with the same instruction the batch
/// suite prints, and goes on once it is acked.
///
/// # Errors
///
/// Fails on a safety violation, an unmappable trace, or a transcript
/// write failure. Divergences and aborts are outcomes, not errors.
pub fn drive_trace(
    trace: &MbtTrace,
    cfg: DriveConfig,
    wire: &dyn WireControl,
    io: &mut dyn BoardIo,
    prompt: &mut dyn Prompt,
    transcript: &mut dyn std::io::Write,
) -> Result<Outcome, String> {
    drive_trace_with(
        trace,
        cfg,
        &CreateArgs::default(),
        wire,
        io,
        prompt,
        transcript,
    )
}

/// [`drive_trace`] with `create` carrying the run's create arguments, such as a
/// `--shaped-create` opt-in.
///
/// # Errors
///
/// As [`drive_trace`].
pub fn drive_trace_with(
    trace: &MbtTrace,
    cfg: DriveConfig,
    create: &CreateArgs,
    wire: &dyn WireControl,
    io: &mut dyn BoardIo,
    prompt: &mut dyn Prompt,
    transcript: &mut dyn std::io::Write,
) -> Result<Outcome, String> {
    let witness = Witness {
        records: &mut Vec::new(),
        captures: &NoFrames,
        recorder: None,
    };
    drive_trace_records(trace, cfg, create, wire, io, prompt, transcript, witness)
}

/// What a walk keeps beside its transcript (mc-portal-backend design D10).
pub struct Witness<'a, 'r> {
    /// Every transcribed record, appended in memory, so a walk that fails midway
    /// still leaves what it did.
    pub records: &'a mut Vec<StepRecord>,
    /// The wire's frames, drained into each wire step's record after it runs.
    pub captures: &'a dyn CaptureSource,
    /// The capture tap bracketing the whole walk once; `None` runs untapped.
    pub recorder: Option<&'r mut dyn Recorder>,
}

/// A capture source with nothing to drain: the untapped, unjournaled walk.
struct NoFrames;

impl CaptureSource for NoFrames {
    fn drain_captures(&self) -> Vec<Capture> {
        Vec::new()
    }
}

/// [`drive_trace`], keeping its records and each wire step's captures in `witness`,
/// typed outcomes included. With a recorder, its preamble gates the walk and one
/// bracket spans it; without one the walk is byte-identical.
///
/// # Errors
///
/// As [`drive_trace`], plus a dead capture tap. With [`DriveConfig::complete`] set,
/// an unmappable step is recorded and passed rather than failing the walk. `create`
/// carries the trace's own creates' restool flags, as a suite's `--create-args` does.
#[allow(clippy::too_many_arguments)] // one argument per seam the walk drives
pub fn drive_trace_records(
    trace: &MbtTrace,
    cfg: DriveConfig,
    create: &CreateArgs,
    wire: &dyn WireControl,
    io: &mut dyn BoardIo,
    prompt: &mut dyn Prompt,
    transcript: &mut dyn std::io::Write,
    witness: Witness<'_, '_>,
) -> Result<Outcome, String> {
    let Witness {
        records,
        captures,
        recorder,
    } = witness;
    let Some(recorder) = recorder else {
        return walk(
            trace, cfg, create, wire, captures, io, prompt, transcript, records,
        );
    };
    recorder.preamble()?;
    let mut walked = Err("the capture bracket never ran the walk".to_owned());
    recorder.step(&trace_tag(cfg.southbound), &mut || {
        walked = walk(
            trace, cfg, create, wire, captures, io, prompt, transcript, records,
        );
    })?;
    walked
}

/// The capture tag of a trace walk's one bracket under `southbound`.
#[must_use]
pub fn trace_tag(southbound: Southbound) -> String {
    format!("trace-{southbound}")
}

/// The binding bracket before a boot dpmac's destroy (ruling a, bead
/// dpaa2-controlplane-lah.26.5): when `fsl_dpaa2_mac` holds `dev`, its unbind is
/// written and `record` names it. Returns whether the destroy may go ahead, i.e. no
/// driver link remains. A dpmac no driver holds, or another driver holds, is left as
/// it is.
fn unbind_bracket(
    io: &mut dyn BoardIo,
    run: RunClass,
    dev: &str,
    record: &mut StepRecord,
) -> Result<bool, String> {
    let link = io.sysfs_read(&dev_path(dev, "driver"));
    if !link.as_deref().is_some_and(|l| l.ends_with(DPMAC_DRIVER)) {
        return Ok(true);
    }
    for w in unbind_writes(dev) {
        safety::check_sysfs(run, &w).map_err(|v| v.to_string())?;
        record.commands.push(render(&w));
        io.sysfs_write(&w.path, &w.value);
    }
    record.unbound = Some(dev.to_owned());
    Ok(io.sysfs_read(&dev_path(dev, "driver")).is_none())
}

/// The trace walk itself.
#[allow(clippy::too_many_lines)] // one linear walk, by design
#[allow(clippy::too_many_arguments)] // one argument per seam the walk drives
fn walk(
    trace: &MbtTrace,
    cfg: DriveConfig,
    create: &CreateArgs,
    wire: &dyn WireControl,
    captures: &dyn CaptureSource,
    io: &mut dyn BoardIo,
    prompt: &mut dyn Prompt,
    transcript: &mut dyn std::io::Write,
    records: &mut Vec<StepRecord>,
) -> Result<Outcome, String> {
    let mut keep = |record: &StepRecord| -> Result<(), String> {
        transcribe_step(transcript, record)?;
        records.push(record.clone());
        Ok(())
    };
    safety::check_trace(cfg.run, trace).map_err(|v| v.to_string())?;

    // Root-container residents cannot be scratch-contained: per-step
    // confirmation is mandatory there regardless of promotion.
    let root_resident = trace.steps.iter().any(|s| {
        s.action
            .refs()
            .iter()
            .any(|r| matches!(r.fam, Family::Dprtc | Family::Dpdbg))
    });
    let per_step = cfg.learning || root_resident;

    let mut names = Binding::seed(&trace.init);
    let mut pre = trace.init.clone();
    // Boot dpmacs the binding bracket unbound, awaiting their bus-settle re-bind.
    let mut unbound: Vec<ObjRef> = Vec::new();

    for (i, step) in trace.steps.iter().enumerate() {
        let title = format!("{:?}", step.action);
        let mut record = StepRecord {
            index: i,
            title: title.clone(),
            commands: Vec::new(),
            outcome: None,
            southbound: cfg.southbound.to_string(),
            raw: Vec::new(),
            awaited: None,
            instruction: None,
            created: None,
            stderr: String::new(),
            expected: None,
            observed: None,
            verdict: None,
            portal: Vec::new(),
            actuated: None,
            captures: Vec::new(),
            attempts: Vec::new(),
            unbound: None,
            rebound: None,
        };

        if per_step && prompt.confirm(&format!("step {i}: {title}"), false) == Decision::Abort {
            keep(&record)?;
            return Ok(Outcome::Aborted(i));
        }

        let created = crate::board::adapter::created_object(&pre, &step.post);
        let mut exit_ok = true;
        // A complete walk records a step it cannot map (an object a refused create left
        // unbound) and passes it (mc-portal-backend design D7).
        let act = match actuation(&step.action, &pre, &names, create) {
            Ok(act) => act,
            Err(e) if cfg.complete => {
                record.outcome = Some(format!("not actuated: {e}"));
                keep(&record)?;
                pre = step.post.clone();
                continue;
            }
            Err(e) => return Err(format!("step {i}: {e}")),
        };
        match act {
            Actuation::Await(why) => {
                record.awaited = Some(why.to_owned());
                // A consumer-side await is nobody's work but the
                // operator's: the driver shows the same instruction the
                // batch script prints and waits for the ack, whatever
                // `per_step` says — the instruction is the step, not a
                // confirmation of it. Kernel-internal awaits only settle.
                if let Some(text) =
                    crate::board::generate::operator_instruction(&step.action, &step.post, &names)
                        .map_err(|e| format!("step {i}: {e}"))?
                {
                    record.instruction = Some(text.clone());
                    if prompt.confirm(&text, false) == Decision::Abort {
                        keep(&record)?;
                        return Ok(Outcome::Aborted(i));
                    }
                }
                io.settle();
            }
            Actuation::Sysfs(writes) => {
                for w in &writes {
                    safety::check_sysfs(cfg.run, w).map_err(|v| format!("step {i}: {v}"))?;
                    record.commands.push(render(w));
                    exit_ok &= io.sysfs_write(&w.path, &w.value);
                }
            }
            Actuation::Wire(primitive) => {
                safety::check_primitive(cfg.run, &primitive)
                    .map_err(|v| format!("step {i}: {v}"))?;
                if let ModelAction::Destroy { obj } = &step.action
                    && obj.fam == Family::Dpmac
                    && trace.init.objs.contains_key(obj)
                    && !unbind_bracket(io, cfg.run, names.name(*obj)?, &mut record)
                        .map_err(|v| format!("step {i}: {v}"))?
                {
                    unbound.push(*obj);
                    record.outcome = Some(format!(
                        "withheld: {} still driver-bound after the bracket's unbind",
                        names.name(*obj)?
                    ));
                    keep(&record)?;
                    pre = step.post.clone();
                    continue;
                }
                if record.unbound.is_some()
                    && let ModelAction::Destroy { obj } = &step.action
                {
                    unbound.push(*obj);
                }
                record.commands.push(format!("{primitive:?}"));
                let actuated = wire.actuate(&primitive);
                exit_ok = matches!(actuated.outcome, Ok(Ok(_)));
                record.outcome = Some(render_outcome(&actuated.outcome));
                for e in &actuated.evidence {
                    match e {
                        Evidence::Restool(r) => {
                            record.stderr.push_str(&r.stderr);
                            record.raw.push(RawRun {
                                argv: r.argv.clone(),
                                stdout: r.stdout.clone(),
                                stderr: r.stderr.clone(),
                                code: r.code,
                            });
                        }
                        Evidence::Portal(facts) => record.portal.push(format!("{facts:?}")),
                    }
                }
                // A refused create names nothing: the model id stays unbound
                // and the read-back judges the absence.
                if let (Some(c), Ok(Ok(Applied::Created(obj)))) = (created, &actuated.outcome) {
                    let name = names
                        .bind_created(c, &obj.to_string())
                        .map_err(|e| format!("step {i}: {e}"))?;
                    record.created = Some(name);
                }
                record.actuated = Some(std::rc::Rc::new(actuated));
                record.attempts = captures.drain_attempts();
                record.captures = record
                    .attempts
                    .iter()
                    .filter_map(Attempt::capture)
                    .collect();
            }
        }

        let judged = expect(&step.action, &pre, &step.post)
            .and_then(|e| Ok((e, readback(&step.action, &pre, &step.post, &names)?)));
        let (expected, probes) = match judged {
            Ok(judged) => judged,
            Err(e) if cfg.complete => {
                record.outcome = Some(format!("not read back: {e}"));
                keep(&record)?;
                pre = step.post.clone();
                continue;
            }
            Err(e) => return Err(format!("step {i}: {e}")),
        };
        let outputs: Vec<String> = probes
            .iter()
            .map(|p| match p {
                Probe::Restool(argv) | Probe::RestoolIface { argv, .. } => {
                    let r = io.restool(argv);
                    record.stderr.push_str(&r.stderr);
                    r.stdout
                }
                Probe::SysfsRead { path } => io.sysfs_read(path).unwrap_or_default(),
            })
            .collect();

        let mut diverged = false;
        if let Some(ref e) = expected {
            let object_name = names
                .name(e.object)
                .map_or_else(|_| e.object.to_string(), ToOwned::to_owned);
            // A bracket's unbind reaches the records even on a failed read-back, so the
            // teardown can re-bind it (bead dpaa2-controlplane-lah.26.5).
            let observed = match crate::board::adapter::observe(&probes, &outputs, &object_name) {
                Ok(observed) => observed,
                Err(e) if record.unbound.is_some() => {
                    keep(&record)?;
                    return Err(e);
                }
                Err(e) => return Err(e),
            };
            let verdict = match crate::board::adapter::judge(
                e,
                &observed,
                &names,
                ExitEvidence { ok: exit_ok },
            ) {
                Ok(verdict) => verdict,
                Err(e) if record.unbound.is_some() => {
                    keep(&record)?;
                    return Err(e);
                }
                Err(e) => return Err(e),
            };
            diverged = !verdict.pass;
            record.observed = Some(observed);
            record.verdict = Some(verdict);
        }
        record.expected = expected;
        // The bus-settle re-bind is awaited once the trace has plugged the unbound
        // dpmac back and, when a rescan follows, after that rescan (ruling a, bead
        // dpaa2-controlplane-lah.26.5).
        let rescan_next = matches!(
            trace.steps.get(i + 1).map(|s| &s.action),
            Some(ModelAction::Rescan { .. })
        );
        if !rescan_next
            && let Some(at) = unbound
                .iter()
                .position(|o| step.post.objs.get(o).is_some_and(|v| v.plugged))
        {
            let name = names.name(unbound.remove(at))?.to_owned();
            let (settles, driver) = await_dpmac_driver(io, &name, cfg.rebind_settles);
            record.rebound = Some(Rebound {
                confirmed: driver.as_deref().is_some_and(|l| l.ends_with(DPMAC_DRIVER)),
                object: name,
                driver,
                settles,
            });
        }
        keep(&record)?;

        // A complete walk records the verdict and goes on: unsettled read-backs are
        // instrumentation there, never a stop (mc-portal-backend design D7).
        if diverged && !cfg.complete {
            // A divergence is a discovery, not necessarily the end: in
            // per-step mode the operator decides whether to keep
            // probing; a promoted run stops on its own.
            if !per_step
                || prompt.confirm(
                    &format!("step {i} diverged from the model — continue?"),
                    false,
                ) == Decision::Abort
            {
                return Ok(Outcome::Diverged(i));
            }
        }
        pre = step.post.clone();
    }
    Ok(Outcome::Completed)
}

// --- hand-authored probe plans ---------------------------------------

/// What a probe step declares about its command's exit status. Probes
/// exist largely to pin refusals, where the exit status *is* part of the
/// question — but never the whole answer: the captured message is what
/// the finding quotes (DPNI-I6, DPMAC-I8).
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ExitShape {
    /// The command must succeed.
    Zero,
    /// The command must be refused.
    Nonzero,
    /// Either; the step is judged by its read-back or by the operator.
    /// Omitting `exit` says the same thing.
    Any,
}

impl ExitShape {
    /// The shape as the plan spells it.
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Zero => "zero",
            Self::Nonzero => "nonzero",
            Self::Any => "any",
        }
    }
}

/// Whether a read-back must find the object in the container.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Presence {
    /// The object is listed in the container's `dprc show`.
    Present,
    /// It is not.
    Absent,
}

impl Presence {
    /// The presence as the plan spells it.
    fn as_str(self) -> &'static str {
        match self {
            Self::Present => "present",
            Self::Absent => "absent",
        }
    }
}

/// A probe step's read-back: whether `object` shows up in `container`
/// once the command has run. Same `dprc show` observation the trace path
/// judges presence by ([`crate::board::adapter::observe`]).
#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReadbackSpec {
    /// The container to `dprc show`.
    pub container: String,
    /// The board name of the object whose row is looked for.
    pub object: String,
    /// The presence the step expects.
    pub presence: Presence,
}

/// One hand-authored probe step: either a command to run or an
/// instruction for the operator, always with prose saying what it is
/// for.
#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProbeStep {
    /// What the step probes, in a few words.
    pub label: String,
    /// What is expected of it, in prose: shown before the step and kept
    /// in the transcript, so a finding reads next to its intent.
    pub expect: String,
    /// The command to run, binary first. Exclusive with `instruction`.
    pub cmd: Option<Vec<String>>,
    /// A step the operator performs (a reboot, a cable pull): nothing is
    /// executed, the text is shown and acked. Exclusive with `cmd`.
    pub instruction: Option<String>,
    /// The exit status the command must have; omitted means unjudged.
    pub exit: Option<ExitShape>,
    /// The presence read-back the command must produce, if any.
    pub readback: Option<ReadbackSpec>,
    /// The MC status name the command must be refused with (e.g. `No
    /// privilege`). A refusal is nonzero by construction, so it may not
    /// sit beside `exit: zero`, and an instruction step runs no command
    /// to refuse. Validated against [`crate::board::mcstatus`] by the parser.
    #[serde(default)]
    pub refusal: Option<String>,
}

/// A hand-authored probe plan: the questions a model trace cannot ask.
#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProbePlan {
    /// Scenario id (e.g. `V-DPRTC-1`), recorded on every transcript line.
    pub suite: String,
    /// The declared traffic class; must be the class the run declares.
    pub class: TrafficClass,
    /// Whether the sitting carries the passive ioctl-payload capture tap
    /// (dpsw-typestate D7). Opt-in and default off, so existing plans are
    /// unaffected; when set the driver gates the capture chain in its preamble
    /// before any mutating step and brackets each step's recorder.
    #[serde(default)]
    pub capture: bool,
    /// The steps, in order.
    pub steps: Vec<ProbeStep>,
}

/// The judgement of one declared probe expectation.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ProbeVerdict {
    /// The board did what the step declared.
    pub pass: bool,
    /// What was declared and what happened, in one line.
    pub detail: String,
}

/// One transcript line of a probe run. A probe asserts prose, an exit
/// shape and a presence rather than a model post-state, so it records a
/// different shape from a trace's [`StepRecord`]; `kind` tells the two
/// apart in a transcript that holds both.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct ProbeRecord {
    /// Always `"probe"`.
    pub kind: String,
    /// The plan's scenario id.
    pub suite: String,
    /// Step index in the plan.
    pub index: usize,
    /// The step's label.
    pub label: String,
    /// The prose expectation the operator was shown.
    pub expect: String,
    /// The command run, if the step had one.
    pub cmd: Option<Vec<String>>,
    /// The operator instruction, if the step was one.
    pub instruction: Option<String>,
    /// The operator skipped the step; nothing ran.
    pub skipped: bool,
    /// stdout and stderr of the command, whole and verbatim.
    pub output: Option<String>,
    /// The command's exit code; `None` when it never exited.
    pub exit_code: Option<i32>,
    /// Judgement of the declared exit shape, if the step declared one.
    pub exit_verdict: Option<ProbeVerdict>,
    /// What the read-back observed, if the step asked for one.
    pub observed: Option<Observed>,
    /// Judgement of the read-back.
    pub readback_verdict: Option<ProbeVerdict>,
    /// The MC status name the step declared the command must be refused
    /// with, copied from the plan so a verdict built from the transcript
    /// alone still knows what was expected.
    #[serde(default)]
    pub refusal: Option<String>,
    /// Judgement of the declared refusal, if the step declared one.
    #[serde(default)]
    pub refusal_verdict: Option<ProbeVerdict>,
}

impl ProbeRecord {
    /// The record of a step before it runs: everything the plan declared,
    /// nothing observed yet.
    fn of(suite: &str, index: usize, step: &ProbeStep) -> Self {
        Self {
            kind: "probe".to_owned(),
            suite: suite.to_owned(),
            index,
            label: step.label.clone(),
            expect: step.expect.clone(),
            cmd: step.cmd.clone(),
            instruction: step.instruction.clone(),
            skipped: false,
            output: None,
            exit_code: None,
            exit_verdict: None,
            observed: None,
            readback_verdict: None,
            refusal: step.refusal.clone(),
            refusal_verdict: None,
        }
    }
}

/// Parses a hand-authored probe plan.
///
/// # Errors
///
/// Returns the JSON error, or the first structural breach: a step must
/// carry exactly one of `cmd` (non-empty) and `instruction`, and `exit` /
/// `readback` judge a command, so they may not sit on an instruction.
pub fn parse_probe_plan(json: &str) -> Result<ProbePlan, String> {
    let plan: ProbePlan = serde_json::from_str(json).map_err(|e| e.to_string())?;
    for (i, step) in plan.steps.iter().enumerate() {
        let at = format!("probe step {i} ({})", step.label);
        match (&step.cmd, &step.instruction) {
            (Some(_), Some(_)) => {
                return Err(format!(
                    "{at}: carries both `cmd` and `instruction`; a step is one or the other"
                ));
            }
            (None, None) => {
                return Err(format!("{at}: carries neither `cmd` nor `instruction`"));
            }
            (Some(cmd), None) if cmd.is_empty() => return Err(format!("{at}: `cmd` is empty")),
            (None, Some(_)) if step.exit.is_some() || step.readback.is_some() => {
                return Err(format!(
                    "{at}: `exit` and `readback` judge a command, and an instruction step runs none"
                ));
            }
            (None, Some(_)) if step.refusal.is_some() => {
                return Err(format!(
                    "{at}: `refusal` judges a command, and an instruction step runs none"
                ));
            }
            _ => {}
        }
        if let Some(name) = &step.refusal {
            if crate::board::mcstatus::by_name(name).is_none() {
                return Err(format!("{at}: refusal {name:?} is not an MC status name"));
            }
            if step.exit == Some(ExitShape::Zero) {
                return Err(format!(
                    "{at}: `refusal` implies a nonzero exit, so it cannot sit beside `exit: zero`"
                ));
            }
        }
    }
    Ok(plan)
}

/// Every board-touching command line of a probe step: the step's own
/// (binary included — a probe plan is hand-authored argv, not a rendered
/// [`Cmd`]) and the `dprc show` its read-back needs. The safety envelope
/// sees this list twice — once for the whole plan before step 1, once
/// per step immediately before it runs.
fn step_texts(step: &ProbeStep) -> Vec<String> {
    let mut texts = Vec::new();
    if let Some(argv) = &step.cmd {
        texts.push(argv.join(" "));
    }
    if let Some(rb) = &step.readback {
        texts.push(show_argv(&rb.container).join(" "));
    }
    texts
}

/// The read-back probe's argv (after the binary name).
fn show_argv(container: &str) -> Vec<String> {
    vec!["dprc".to_owned(), "show".to_owned(), container.to_owned()]
}

/// Judges an exit status against the shape the step declared.
pub(crate) fn judge_exit(shape: ExitShape, code: Option<i32>) -> ProbeVerdict {
    let got = code.map_or_else(|| "no exit code".to_owned(), |c| format!("exit {c}"));
    let pass = match (shape, code) {
        (ExitShape::Any, _) => true,
        (ExitShape::Zero, Some(c)) => c == 0,
        (ExitShape::Nonzero, Some(c)) => c != 0,
        (ExitShape::Zero | ExitShape::Nonzero, None) => false,
    };
    ProbeVerdict {
        pass,
        detail: format!("expected {} exit, got {got}", shape.as_str()),
    }
}

/// Judges a presence read-back against what `dprc show` reported.
fn judge_presence(rb: &ReadbackSpec, observed: Option<bool>) -> ProbeVerdict {
    let want = rb.presence == Presence::Present;
    let got = match observed {
        Some(true) => "present",
        Some(false) => "absent",
        None => "not observed",
    };
    ProbeVerdict {
        pass: observed == Some(want),
        detail: format!(
            "expected {} {} in {}, read back {got}",
            rb.object,
            rb.presence.as_str(),
            rb.container
        ),
    }
}

/// Judges a refusal against the MC status the command actually printed:
/// pass iff the output carries an MC status whose name is the one the
/// step declared. The captured message is the finding, so the detail
/// quotes both the expected name and what was found.
fn judge_refusal(expected: &str, output: &str) -> ProbeVerdict {
    match crate::board::verdict::mc_status(output) {
        Some(status) => {
            let name = status_name(&status);
            ProbeVerdict {
                pass: name == expected,
                detail: format!("expected refusal {expected:?}, found {status:?}"),
            }
        }
        None => ProbeVerdict {
            pass: false,
            detail: format!("expected refusal {expected:?}, no MC status in output"),
        },
    }
}

/// The name half of a `<name> (status 0x<hex>)` MC status string.
pub(crate) fn status_name(status: &str) -> &str {
    status
        .split_once(" (status")
        .map_or(status, |(name, _)| name)
}

/// Screens every command a plan would run — the steps' own and the
/// `dprc show` of their read-backs — against the safety envelope, before
/// step 1 executes. A forbidden command refuses the whole plan rather
/// than the step that carries it, so a hand-authored plan is checkable
/// (and is checked in CI) without a board.
///
/// # Errors
///
/// Returns the first breach, naming the suite, the step, and the
/// violation.
pub fn check_plan(run: RunClass, plan: &ProbePlan) -> Result<(), String> {
    for (i, step) in plan.steps.iter().enumerate() {
        for text in step_texts(step) {
            safety::check_text(run, &text)
                .map_err(|v| format!("{} step {i} ({}): {v}", plan.suite, step.label))?;
        }
    }
    Ok(())
}

/// Appends one record to the transcript as JSON.
fn transcribe(transcript: &mut dyn std::io::Write, record: &ProbeRecord) -> Result<(), String> {
    writeln!(
        transcript,
        "{}",
        serde_json::to_string(record).map_err(|e| e.to_string())?
    )
    .map_err(|e| e.to_string())
}

/// Walks a hand-authored probe plan against the board.
///
/// Always per-step, whatever `cfg.learning` says: a probe plan exists
/// because the model cannot predict the answer, which is the same reason
/// the Dprtc/Dpdbg latch forces confirmation on trace runs. Each step may
/// also be skipped, since one probe's answer can make a later one moot.
///
/// Every command of the plan passes the safety envelope before step 1
/// runs — a forbidden command refuses the plan rather than the step that
/// carries it — and again immediately before it executes. A divergence
/// asks the operator whether to continue; nothing here aborts by itself.
///
/// When the plan opts into the capture tap (dpsw-typestate D7), the
/// `recorder`'s preamble gate runs before any step — a dead tap fails here,
/// loud, with no step run — and every step's command is bracketed by the
/// recorder. The tap never changes a step: the driven argv is byte-identical
/// with capture on or off (pass a [`crate::board::capture::NullRecorder`] when
/// off).
///
/// # Errors
///
/// Fails on a safety violation, a plan whose declared class is not the
/// run's, a dead capture tap, or a transcript write failure. Divergences and
/// aborts are outcomes, not errors.
pub fn drive_probes(
    plan: &ProbePlan,
    cfg: DriveConfig,
    io: &mut dyn BoardIo,
    prompt: &mut dyn Prompt,
    recorder: &mut dyn Recorder,
    transcript: &mut dyn std::io::Write,
) -> Result<Outcome, String> {
    if plan.class != cfg.run.class {
        return Err(format!(
            "{} declares {} but the run declares {}: the class a plan is written for is the class it runs under (ADR-0003 §5)",
            plan.suite, plan.class, cfg.run.class
        ));
    }
    check_plan(cfg.run, plan)?;
    if plan.capture {
        recorder.preamble()?;
    }

    for (i, step) in plan.steps.iter().enumerate() {
        let mut record = ProbeRecord::of(&plan.suite, i, step);
        let doing = match (&step.cmd, &step.instruction) {
            (Some(argv), _) => format!("cmd: {}", argv.join(" ")),
            (None, Some(text)) => format!("operator: {text}"),
            (None, None) => String::new(),
        };
        prompt.note(&format!(
            "step {i}: {}\n  expect: {}\n  {doing}",
            step.label, step.expect
        ));
        match prompt.confirm(&format!("step {i}"), true) {
            Decision::Abort => {
                transcribe(transcript, &record)?;
                return Ok(Outcome::Aborted(i));
            }
            Decision::Skip => {
                record.skipped = true;
                transcribe(transcript, &record)?;
                continue;
            }
            Decision::Step => {}
        }

        let mut diverged = false;
        if let Some(argv) = &step.cmd {
            for text in step_texts(step) {
                safety::check_text(cfg.run, &text).map_err(|v| format!("step {i}: {v}"))?;
            }
            // The recorder brackets the step's unchanged argv: it starts, the
            // step runs verbatim, it stops. Off (NullRecorder) it just runs,
            // so the driven argv is identical capture on or off (dpsw-typestate D7).
            let mut result = (None, String::new());
            recorder
                .step(&format!("{i:02}-{}", step.label), &mut || {
                    result = io.exec(argv);
                })
                .map_err(|e| format!("step {i}: {e}"))?;
            let (code, output) = result;
            prompt.note(&output);
            record.exit_code = code;
            record.output = Some(output);
            if let Some(shape) = step.exit {
                let verdict = judge_exit(shape, code);
                diverged |= !verdict.pass;
                record.exit_verdict = Some(verdict);
            }

            if let Some(name) = &step.refusal {
                let verdict = judge_refusal(name, record.output.as_deref().unwrap_or_default());
                prompt.note(&verdict.detail);
                diverged |= !verdict.pass;
                record.refusal_verdict = Some(verdict);
            }

            if let Some(rb) = &step.readback {
                let probes = [Probe::Restool(show_argv(&rb.container))];
                let outputs = [io.restool(&show_argv(&rb.container)).stdout];
                let observed = crate::board::adapter::observe(&probes, &outputs, &rb.object)?;
                let verdict = judge_presence(rb, observed.present);
                prompt.note(&verdict.detail);
                diverged |= !verdict.pass;
                record.observed = Some(observed);
                record.readback_verdict = Some(verdict);
            }
        }
        transcribe(transcript, &record)?;

        if diverged
            && prompt.confirm(
                &format!("step {i} diverged from its expectation — continue?"),
                false,
            ) == Decision::Abort
        {
            return Ok(Outcome::Diverged(i));
        }
    }
    Ok(Outcome::Completed)
}

#[cfg(test)]
mod tests {
    use dpaa2_api::contract::fake::FakeWire;
    use dpaa2_trace::{CaptureLog, Provenance};

    use super::*;
    use crate::board::adapter::{
        BindView, MachineView, MbtStep, ModelAction, ObjRef, ObjView, ROOT_DPRC,
    };
    use crate::board::capture::{BpftraceRecorder, NullRecorder};
    use crate::board::safety::TrafficClass;

    /// A capture-recorder double: the preamble passes, each step runs
    /// verbatim, and the bracketed tags are kept — bpftrace with no board.
    struct FakeRecorder {
        tags: Vec<String>,
    }

    impl Recorder for FakeRecorder {
        fn preamble(&mut self) -> Result<(), String> {
            Ok(())
        }

        fn step(&mut self, tag: &str, run: &mut dyn FnMut()) -> Result<(), String> {
            self.tags.push(tag.to_owned());
            run();
            Ok(())
        }
    }

    const LIFECYCLE: DriveConfig = DriveConfig {
        run: RunClass {
            class: TrafficClass::ObjectLifecycleOnly,
            flagged: false,
        },
        learning: true,
        southbound: Southbound::Restool,
        complete: false,
        rebind_settles: 3,
    };

    /// Prompt double: scripted decisions, keeps every question asked and
    /// everything the operator was shown.
    struct Scripted {
        decisions: Vec<Decision>,
        asked: usize,
        questions: Vec<String>,
        notes: Vec<String>,
    }

    impl Scripted {
        fn new(decisions: Vec<Decision>) -> Self {
            Self {
                decisions,
                asked: 0,
                questions: Vec::new(),
                notes: Vec::new(),
            }
        }
    }

    impl Prompt for Scripted {
        fn confirm(&mut self, q: &str, _skippable: bool) -> Decision {
            let d = self
                .decisions
                .get(self.asked)
                .copied()
                .unwrap_or(Decision::Step);
            self.asked += 1;
            self.questions.push(q.to_owned());
            d
        }

        fn note(&mut self, text: &str) {
            self.notes.push(text.to_owned());
        }
    }

    /// Board double: answers `dprc show` probes with one canned listing.
    /// Creates never reach it — they ride the wire port.
    struct FakeBoard {
        show: String,
    }

    impl BoardIo for FakeBoard {
        fn restool(&mut self, argv: &[String]) -> RestoolRun {
            let stdout = if argv.get(1).map(String::as_str) == Some("show") {
                self.show.clone()
            } else {
                String::new()
            };
            RestoolRun {
                ok: true,
                stdout,
                stderr: String::new(),
            }
        }

        fn exec(&mut self, _argv: &[String]) -> (Option<i32>, String) {
            unreachable!("a trace-driven run executes no hand-authored command")
        }

        fn sysfs_write(&mut self, _path: &str, _value: &str) -> bool {
            true
        }

        fn sysfs_read(&mut self, _path: &str) -> Option<String> {
            None
        }

        fn settle(&mut self) {}
    }

    /// A restool runner that refuses every invocation with an MC status on
    /// stderr — the board's own refusal wording, reaching the driver only
    /// through the wire port's evidence.
    struct RefusingRunner;

    impl dpaa2_mc::Runner for RefusingRunner {
        fn run(&self, _args: &[&str]) -> Result<String, dpaa2_api::core::error::Error> {
            unreachable!("the shim captures every run")
        }

        fn run_capture(
            &self,
            _args: &[&str],
        ) -> Result<dpaa2_mc::RunOutcome, dpaa2_api::core::error::Error> {
            Ok(dpaa2_mc::RunOutcome {
                stdout: String::new(),
                stderr: "MC error: No privilege (status 0x4)\n".to_owned(),
                code: Some(1),
            })
        }
    }

    fn dprc(num: u32) -> ObjRef {
        ObjRef {
            fam: Family::Dprc,
            num,
        }
    }

    fn dpni(num: u32) -> ObjRef {
        ObjRef {
            fam: Family::Dpni,
            num,
        }
    }

    fn obj(parent: Option<ObjRef>, plugged: bool) -> ObjView {
        ObjView {
            parent,
            plugged,
            bus_visible: true,
            bind: BindView::Unbound,
            link_up: false,
        }
    }

    /// init: dprc.1; one step: create a scratch container.
    fn one_create() -> MbtTrace {
        let mut init = MachineView::default();
        init.objs.insert(dprc(1), obj(None, true));
        let mut post = init.clone();
        post.objs.insert(dprc(100), obj(Some(dprc(1)), false));
        MbtTrace {
            init,
            steps: vec![MbtStep {
                action: crate::board::adapter::ModelAction::CreateContainer { parent: dprc(1) },
                post,
            }],
        }
    }

    /// init: the root container holding a plugged dpni.100 in `bind`; one
    /// awaited step on it. An await drives nothing, so the post-state is
    /// the init state.
    fn one_await(action: ModelAction, bind: BindView) -> MbtTrace {
        let mut init = MachineView::default();
        init.objs.insert(ROOT_DPRC, obj(None, true));
        let mut consumer = obj(Some(ROOT_DPRC), true);
        consumer.bind = bind;
        init.objs.insert(dpni(100), consumer);
        let post = init.clone();
        MbtTrace {
            init,
            steps: vec![MbtStep { action, post }],
        }
    }

    /// The first transcript line of a trace run.
    fn first_record(transcript: &[u8]) -> StepRecord {
        serde_json::from_str(
            std::str::from_utf8(transcript)
                .unwrap()
                .lines()
                .next()
                .unwrap(),
        )
        .unwrap()
    }

    #[test]
    fn learning_mode_confirms_every_step_and_transcribes() {
        let mut prompt = Scripted::new(vec![Decision::Step]);
        let mut board = FakeBoard {
            show: "dprc.2   unplugged\n".to_owned(),
        };
        let mut transcript = Vec::new();
        let outcome = drive_trace(
            &one_create(),
            LIFECYCLE,
            &FakeWire::new(2),
            &mut board,
            &mut prompt,
            &mut transcript,
        )
        .unwrap();
        assert_eq!(outcome, Outcome::Completed);
        assert_eq!(prompt.asked, 1);

        let line = first_record(&transcript);
        assert_eq!(
            line.commands,
            vec!["CreateContainer { parent: dprc.1, flags: None }"]
        );
        assert_eq!(line.outcome.as_deref(), Some("created dprc.2"));
        assert_eq!(line.created.as_deref(), Some("dprc.2"));
        assert!(line.verdict.unwrap().pass);
    }

    /// A refusal's MC status text is the finding, and the typed outcome is
    /// only auxiliary — so restool's raw stderr surfaces through the wire
    /// port's evidence onto the transcript line, beside the typed outcome
    /// (mc-portal-backend design D16).
    #[test]
    fn raw_restool_output_lands_beside_the_typed_outcome() {
        let promoted = DriveConfig {
            learning: false,
            ..LIFECYCLE
        };
        let wire = dpaa2_mc::RestoolMc::with_runner(
            RefusingRunner,
            dpaa2_api::core::model::DprcId::new(1),
        );
        let mut prompt = Scripted::new(vec![]);
        let mut board = FakeBoard {
            show: String::new(),
        };
        let mut transcript = Vec::new();
        // Promoted runs stop on the divergence a refused create causes,
        // but the record is transcribed before the run stops.
        let _ = drive_trace(
            &one_create(),
            promoted,
            &wire,
            &mut board,
            &mut prompt,
            &mut transcript,
        )
        .unwrap();
        let rec = first_record(&transcript);
        assert!(rec.stderr.contains("status 0x4"), "{}", rec.stderr);
        assert_eq!(rec.raw.len(), 1);
        assert_eq!(rec.raw[0].argv, ["--script", "dprc", "create", "dprc.1"]);
        assert!(rec.raw[0].stderr.contains("No privilege (status 0x4)"));
        assert_eq!(rec.raw[0].code, Some(1));
        assert!(
            rec.outcome
                .as_deref()
                .is_some_and(|o| o.starts_with("refused")),
            "{:?}",
            rec.outcome
        );
        assert!(rec.created.is_none(), "a refused create binds nothing");
    }

    /// The DPNI-I6/DPMAC-I8 law through the port: a refused step whose
    /// read-back conforms passes, and a carried step whose read-back
    /// diverges fails — the typed outcome rides beside the verdict only.
    #[test]
    fn verdicts_are_decided_on_the_readback_alone() {
        let promoted = DriveConfig {
            learning: false,
            ..LIFECYCLE
        };
        // The created container would be named dprc.2; the board lists it.
        let conforming = || FakeBoard {
            show: "dprc.2   unplugged\n".to_owned(),
        };
        let mut transcript = Vec::new();
        let outcome = drive_trace(
            &one_create(),
            promoted,
            &FakeWire::new(2),
            &mut conforming(),
            &mut Scripted::new(vec![]),
            &mut transcript,
        )
        .unwrap();
        assert_eq!(outcome, Outcome::Completed);
        let v = first_record(&transcript).verdict.unwrap();
        assert!(v.pass && v.exit.ok);

        // Refused, yet the read-back conforms: the step passes, the refusal
        // is auxiliary. The unbound model id is judged by its model name.
        let mut board = FakeBoard {
            show: "dprc.100   unplugged\n".to_owned(),
        };
        let mut transcript = Vec::new();
        let outcome = drive_trace(
            &one_create(),
            promoted,
            &FakeWire::refusing(0x4),
            &mut board,
            &mut Scripted::new(vec![]),
            &mut transcript,
        )
        .unwrap();
        assert_eq!(outcome, Outcome::Completed);
        let rec = first_record(&transcript);
        let v = rec.verdict.unwrap();
        assert!(v.pass && !v.exit.ok, "{v:?}");

        // Carried, yet the read-back diverges: the step fails.
        let mut board = FakeBoard {
            show: String::new(),
        };
        let mut transcript = Vec::new();
        let outcome = drive_trace(
            &one_create(),
            promoted,
            &FakeWire::new(2),
            &mut board,
            &mut Scripted::new(vec![]),
            &mut transcript,
        )
        .unwrap();
        assert_eq!(outcome, Outcome::Diverged(0));
        let v = first_record(&transcript).verdict.unwrap();
        assert!(!v.pass && v.exit.ok);
    }

    /// The reshaped driver walks a frozen board suite end to end against
    /// the fake backend: every drivable step reaches the wire port, awaits
    /// and sysfs writes stay off it, and every step leaves a transcript line.
    #[test]
    fn walks_a_frozen_suite_against_the_fake_backend() {
        let trace = crate::board::adapter::parse_mbt_trace(include_str!(
            "../../../../models/board/V-DPNI-1/vdpni1.itf.json"
        ))
        .unwrap();
        let wire = FakeWire::new(500);
        let mut board = FakeBoard {
            show: String::new(),
        };
        let mut prompt = Scripted::new(vec![]);
        let mut transcript = Vec::new();
        let outcome = drive_trace(
            &trace,
            LIFECYCLE,
            &wire,
            &mut board,
            &mut prompt,
            &mut transcript,
        )
        .unwrap();
        assert_eq!(outcome, Outcome::Completed);
        let lines: Vec<StepRecord> = std::str::from_utf8(&transcript)
            .unwrap()
            .lines()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect();
        assert_eq!(lines.len(), trace.steps.len());
        let wired = lines.iter().filter(|r| r.outcome.is_some()).count();
        assert_eq!(wire.steps().len(), wired);
        assert!(wired > 0, "the suite drives at least one MC step");
    }

    /// A wire that carries every step and leaves one frame per step in its log.
    struct Journaled(FakeWire);

    impl WireControl for Journaled {
        fn actuate(&self, step: &dpaa2_api::contract::Primitive) -> Actuated {
            self.0.actuate(step)
        }
    }

    impl CaptureSource for Journaled {
        fn drain_captures(&self) -> Vec<Capture> {
            let mut log = CaptureLog::new(Provenance::ObservedFake);
            log.append([1; 64], [0; 64], "dprc", "create_cont");
            log.drain()
        }
    }

    /// The tap brackets a whole walk once, after its preamble; each wire step's
    /// record keeps the frames drained after it; and a tapped walk transcribes
    /// exactly what an untapped one does (mc-portal-backend design D10).
    #[test]
    fn a_tapped_walk_is_one_bracket_and_keeps_each_steps_frames() {
        let walk = |recorder: Option<&mut dyn Recorder>| {
            let wire = Journaled(FakeWire::new(2));
            let mut board = FakeBoard {
                show: "dprc.2   unplugged\n".to_owned(),
            };
            let (mut transcript, mut records) = (Vec::new(), Vec::new());
            let outcome = drive_trace_records(
                &one_create(),
                LIFECYCLE,
                &CreateArgs::default(),
                &wire,
                &mut board,
                &mut Scripted::new(vec![]),
                &mut transcript,
                Witness {
                    records: &mut records,
                    captures: &wire,
                    recorder,
                },
            )
            .unwrap();
            assert_eq!(outcome, Outcome::Completed);
            (transcript, records)
        };
        let mut tap = FakeRecorder { tags: Vec::new() };
        let (tapped, records) = walk(Some(&mut tap));
        let (untapped, _) = walk(None);
        assert_eq!(tap.tags, ["trace-restool"]);
        assert_eq!(tapped, untapped);
        assert_eq!(records[0].captures.len(), 1);
        assert_eq!(records[0].captures[0].verb, "create_cont");
    }

    /// A wire whose step drew one busy refusal before its answer.
    struct Retried(FakeWire);

    impl WireControl for Retried {
        fn actuate(&self, step: &dpaa2_api::contract::Primitive) -> Actuated {
            self.0.actuate(step)
        }
    }

    impl CaptureSource for Retried {
        fn drain_captures(&self) -> Vec<Capture> {
            unreachable!("the walk drains attempts")
        }

        fn drain_attempts(&self) -> Vec<Attempt> {
            let mut log = CaptureLog::new(Provenance::ObservedFake);
            log.refuse([1; 64], 16, "dprc", "create_cont");
            log.append([1; 64], [0; 64], "dprc", "create_cont");
            log.drain_attempts()
        }
    }

    /// A wire step's record keeps every attempt and their answered view (mc-portal-backend design D18).
    #[test]
    fn a_wire_step_keeps_its_refused_attempts_beside_the_captures() {
        let wire = Retried(FakeWire::new(2));
        let mut board = FakeBoard {
            show: "dprc.2   unplugged\n".to_owned(),
        };
        let (mut transcript, mut records) = (Vec::new(), Vec::new());
        drive_trace_records(
            &one_create(),
            LIFECYCLE,
            &CreateArgs::default(),
            &wire,
            &mut board,
            &mut Scripted::new(vec![]),
            &mut transcript,
            Witness {
                records: &mut records,
                captures: &wire,
                recorder: None,
            },
        )
        .unwrap();
        assert_eq!(records[0].attempts, wire.drain_attempts());
        let seqs: Vec<u64> = records[0].captures.iter().map(|c| c.seq).collect();
        assert_eq!(seqs, [1]);
    }

    #[test]
    fn abort_stops_the_run_and_keeps_the_transcript() {
        let mut prompt = Scripted::new(vec![Decision::Abort]);
        let mut board = FakeBoard {
            show: String::new(),
        };
        let mut transcript = Vec::new();
        let outcome = drive_trace(
            &one_create(),
            LIFECYCLE,
            &FakeWire::new(2),
            &mut board,
            &mut prompt,
            &mut transcript,
        )
        .unwrap();
        assert_eq!(outcome, Outcome::Aborted(0));
        // The aborted step is still on record, with nothing executed.
        assert_eq!(
            first_record(&transcript).commands,
            [] as [std::string::String; 0]
        );
    }

    #[test]
    fn promoted_runs_stop_on_divergence_learning_may_continue() {
        // The board lies: the created container never shows up.
        let mut board = FakeBoard {
            show: String::new(),
        };
        let promoted = DriveConfig {
            learning: false,
            ..LIFECYCLE
        };
        let mut prompt = Scripted::new(vec![]);
        let mut transcript = Vec::new();
        let outcome = drive_trace(
            &one_create(),
            promoted,
            &FakeWire::new(2),
            &mut board,
            &mut prompt,
            &mut transcript,
        )
        .unwrap();
        assert_eq!(outcome, Outcome::Diverged(0));
        assert_eq!(prompt.asked, 0, "promoted runs do not prompt");

        // Learning mode: the operator chooses to continue past it.
        let mut board = FakeBoard {
            show: String::new(),
        };
        let mut prompt = Scripted::new(vec![Decision::Step, Decision::Step]);
        let mut transcript = Vec::new();
        let outcome = drive_trace(
            &one_create(),
            LIFECYCLE,
            &FakeWire::new(2),
            &mut board,
            &mut prompt,
            &mut transcript,
        )
        .unwrap();
        assert_eq!(outcome, Outcome::Completed);
        assert_eq!(prompt.asked, 2, "step confirm + divergence confirm");
    }

    #[test]
    fn root_container_scenarios_force_per_step_confirmation() {
        // A dprtc-touching step under a promoted config still prompts.
        let mut init = MachineView::default();
        init.objs.insert(dprc(1), obj(None, true));
        let rtc = ObjRef {
            fam: Family::Dprtc,
            num: 0,
        };
        init.objs.insert(rtc, obj(Some(dprc(1)), true));
        let mut post = init.clone();
        post.objs.get_mut(&rtc).unwrap().plugged = false;
        let trace = MbtTrace {
            init,
            steps: vec![MbtStep {
                action: crate::board::adapter::ModelAction::Unplug { obj: rtc },
                post,
            }],
        };
        let promoted = DriveConfig {
            learning: false,
            ..LIFECYCLE
        };
        let mut prompt = Scripted::new(vec![Decision::Abort]);
        let mut board = FakeBoard {
            show: String::new(),
        };
        let mut transcript = Vec::new();
        let outcome = drive_trace(
            &trace,
            promoted,
            &FakeWire::new(2),
            &mut board,
            &mut prompt,
            &mut transcript,
        )
        .unwrap();
        assert_eq!(outcome, Outcome::Aborted(0));
        assert_eq!(prompt.asked, 1);
    }

    #[test]
    fn a_consumer_side_await_instructs_the_operator_and_records_it() {
        // Nothing on the board enables a consumer, so the driver stops
        // and says what to do — otherwise the read-back that follows
        // judges a state nobody was asked to produce.
        let trace = one_await(ModelAction::Enable { obj: dpni(100) }, BindView::Kernel);
        let mut prompt = Scripted::new(vec![Decision::Step, Decision::Step]);
        let mut board = FakeBoard {
            show: String::new(),
        };
        let mut transcript = Vec::new();
        let outcome = drive_trace(
            &trace,
            LIFECYCLE,
            &FakeWire::new(2),
            &mut board,
            &mut prompt,
            &mut transcript,
        )
        .unwrap();
        assert_eq!(outcome, Outcome::Completed);
        assert_eq!(prompt.asked, 2, "step confirmation, then the instruction");
        assert!(
            prompt.questions[1].contains("ip link set") && prompt.questions[1].contains("dpni.100"),
            "{}",
            prompt.questions[1]
        );

        let line = first_record(&transcript);
        assert!(line.commands.is_empty(), "an await drives nothing");
        assert_eq!(
            line.instruction.as_deref(),
            Some(prompt.questions[1].as_str())
        );

        // A promoted run asks nothing per step, but the instruction is
        // the step itself and is still shown.
        let promoted = DriveConfig {
            learning: false,
            ..LIFECYCLE
        };
        let mut prompt = Scripted::new(vec![Decision::Step]);
        let mut transcript = Vec::new();
        let outcome = drive_trace(
            &trace,
            promoted,
            &FakeWire::new(2),
            &mut board,
            &mut prompt,
            &mut transcript,
        )
        .unwrap();
        assert_eq!(outcome, Outcome::Completed);
        assert_eq!(prompt.asked, 1);
        assert!(prompt.questions[0].contains("ip link set"));
    }

    #[test]
    fn declining_an_operator_instruction_ends_the_run() {
        let trace = one_await(ModelAction::Enable { obj: dpni(100) }, BindView::Kernel);
        let mut prompt = Scripted::new(vec![Decision::Step, Decision::Abort]);
        let mut board = FakeBoard {
            show: String::new(),
        };
        let mut transcript = Vec::new();
        let outcome = drive_trace(
            &trace,
            LIFECYCLE,
            &FakeWire::new(2),
            &mut board,
            &mut prompt,
            &mut transcript,
        )
        .unwrap();
        assert_eq!(outcome, Outcome::Aborted(0));
        // What the operator was told is on record even when they stop.
        assert!(first_record(&transcript).instruction.is_some());
    }

    #[test]
    fn a_kernel_internal_await_only_settles() {
        // The kernel probes on its own: there is nothing to ask a human
        // for, so the step carries the ordinary confirmation and no more.
        let trace = one_await(
            ModelAction::KernelBind { obj: dpni(100) },
            BindView::Unbound,
        );
        let mut prompt = Scripted::new(vec![Decision::Step]);
        let mut board = FakeBoard {
            show: String::new(),
        };
        let mut transcript = Vec::new();
        let outcome = drive_trace(
            &trace,
            LIFECYCLE,
            &FakeWire::new(2),
            &mut board,
            &mut prompt,
            &mut transcript,
        )
        .unwrap();
        assert_eq!(outcome, Outcome::Completed);
        assert_eq!(prompt.asked, 1, "the per-step confirmation, nothing else");

        let line = first_record(&transcript);
        assert!(line.awaited.is_some());
        assert!(line.instruction.is_none());
    }

    // --- probe plans -------------------------------------------------

    /// Board double for probe runs: canned answers per exec, in order,
    /// and a record of what actually ran.
    struct ProbeBoard {
        answers: Vec<(Option<i32>, String)>,
        ran: Vec<Vec<String>>,
        show: String,
    }

    impl ProbeBoard {
        fn new(answers: Vec<(Option<i32>, String)>, show: &str) -> Self {
            Self {
                answers,
                ran: Vec::new(),
                show: show.to_owned(),
            }
        }
    }

    impl BoardIo for ProbeBoard {
        fn restool(&mut self, _argv: &[String]) -> RestoolRun {
            RestoolRun {
                ok: true,
                stdout: self.show.clone(),
                stderr: String::new(),
            }
        }

        fn exec(&mut self, argv: &[String]) -> (Option<i32>, String) {
            let answer = self
                .answers
                .get(self.ran.len())
                .cloned()
                .unwrap_or((Some(0), String::new()));
            self.ran.push(argv.to_vec());
            answer
        }

        fn sysfs_write(&mut self, _path: &str, _value: &str) -> bool {
            true
        }

        fn sysfs_read(&mut self, _path: &str) -> Option<String> {
            None
        }

        fn settle(&mut self) {}
    }

    /// The V-DPRTC-1 shape: a refusal probe with a presence read-back,
    /// then an operator-only step.
    const DPRTC_PLAN: &str = r#"{
      "suite": "V-DPRTC-1",
      "class": "lifecycle",
      "steps": [
        {
          "label": "second dprtc create refused",
          "cmd": ["restool", "dprtc", "create", "--container=dprc.1"],
          "expect": "nonzero exit; capture the exact MC status string",
          "exit": "nonzero",
          "readback": { "container": "dprc.1", "object": "dprtc.1", "presence": "absent" }
        },
        {
          "label": "reboot the board",
          "instruction": "Reboot now; after boot run the postboot plan.",
          "expect": "operator reboots after acking"
        }
      ]
    }"#;

    fn records(transcript: &[u8]) -> Vec<ProbeRecord> {
        std::str::from_utf8(transcript)
            .unwrap()
            .lines()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect()
    }

    #[test]
    fn a_probe_step_is_a_command_or_an_instruction_never_both() {
        let plan = parse_probe_plan(DPRTC_PLAN).unwrap();
        assert_eq!(plan.suite, "V-DPRTC-1");
        assert_eq!(plan.class, TrafficClass::ObjectLifecycleOnly);
        assert_eq!(plan.steps[0].exit, Some(ExitShape::Nonzero));
        assert_eq!(plan.steps[1].exit, None, "unjudged exit is the default");

        let step = |body: &str| format!(r#"{{"suite":"S","class":"lifecycle","steps":[{body}]}}"#);
        let err = |body: &str| parse_probe_plan(&step(body)).unwrap_err();

        assert!(
            err(r#"{"expect":"e","cmd":["restool","dprc","info","dprc.1"]}"#).contains("label"),
            "a step must say what it probes"
        );
        assert!(
            err(r#"{"label":"l","expect":"e","cmd":["restool"],"instruction":"do it"}"#)
                .contains("one or the other")
        );
        assert!(err(r#"{"label":"l","expect":"e"}"#).contains("neither"));
        assert!(err(r#"{"label":"l","expect":"e","cmd":[]}"#).contains("empty"));
        assert!(
            err(r#"{"label":"l","expect":"e","instruction":"reboot","exit":"zero"}"#)
                .contains("judge a command")
        );
        // A mistyped field is a silent wrong expectation otherwise.
        assert!(err(r#"{"label":"l","expects":"e","cmd":["restool"]}"#).contains("unknown field"));
    }

    #[test]
    fn exit_shapes_judge_the_status_the_step_declared() {
        assert!(judge_exit(ExitShape::Nonzero, Some(1)).pass);
        assert!(!judge_exit(ExitShape::Nonzero, Some(0)).pass);
        assert!(judge_exit(ExitShape::Zero, Some(0)).pass);
        assert!(!judge_exit(ExitShape::Zero, Some(3)).pass);
        assert!(judge_exit(ExitShape::Any, Some(3)).pass);
        assert!(judge_exit(ExitShape::Any, None).pass);
        // A command that never exited answered neither shape.
        assert!(!judge_exit(ExitShape::Nonzero, None).pass);
        assert_eq!(
            judge_exit(ExitShape::Nonzero, Some(1)).detail,
            "expected nonzero exit, got exit 1"
        );
    }

    #[test]
    fn probe_runs_confirm_every_step_capture_output_and_may_skip() {
        // Promoted config: a probe plan confirms every step anyway.
        let promoted = DriveConfig {
            learning: false,
            ..LIFECYCLE
        };
        let mut prompt = Scripted::new(vec![Decision::Step, Decision::Skip]);
        let mut board = ProbeBoard::new(
            vec![(
                Some(1),
                "error: dprtc create failed (status 0x1a)\n".to_owned(),
            )],
            "dprtc.0   plugged\n",
        );
        let mut transcript = Vec::new();
        let outcome = drive_probes(
            &parse_probe_plan(DPRTC_PLAN).unwrap(),
            promoted,
            &mut board,
            &mut prompt,
            &mut NullRecorder,
            &mut transcript,
        )
        .unwrap();

        assert_eq!(outcome, Outcome::Completed);
        assert_eq!(prompt.asked, 2, "one confirmation per step, no divergence");
        assert_eq!(
            board.ran,
            vec![vec![
                "restool".to_owned(),
                "dprtc".to_owned(),
                "create".to_owned(),
                "--container=dprc.1".to_owned(),
            ]],
            "the skipped step runs nothing"
        );

        let lines = records(&transcript);
        assert_eq!(lines[0].kind, "probe");
        assert_eq!(lines[0].suite, "V-DPRTC-1");
        assert_eq!(lines[0].exit_code, Some(1));
        assert!(
            lines[0].output.as_ref().unwrap().contains("status 0x1a"),
            "the refusal message is the finding, not the exit status"
        );
        assert!(lines[0].exit_verdict.as_ref().unwrap().pass);
        assert!(lines[0].readback_verdict.as_ref().unwrap().pass);
        assert_eq!(lines[0].observed.as_ref().unwrap().present, Some(false));
        assert!(!lines[0].skipped);
        assert!(lines[1].skipped);
        assert!(lines[1].instruction.is_some());
        assert!(lines[1].output.is_none());
        // The operator saw the prose expectation before answering.
        assert!(prompt.notes[0].contains("nonzero exit; capture the exact MC status string"));
    }

    #[test]
    fn a_probe_divergence_asks_rather_than_aborting() {
        // The step declares a clean exit; the board refuses the command.
        let plan = parse_probe_plan(&DPRTC_PLAN.replace(r#""nonzero""#, r#""zero""#)).unwrap();
        let answers = vec![(Some(1), "error: refused\n".to_owned())];

        let mut prompt = Scripted::new(vec![Decision::Step, Decision::Step, Decision::Step]);
        let mut board = ProbeBoard::new(answers.clone(), "dprtc.0   plugged\n");
        let mut transcript = Vec::new();
        let outcome = drive_probes(
            &plan,
            LIFECYCLE,
            &mut board,
            &mut prompt,
            &mut NullRecorder,
            &mut transcript,
        )
        .unwrap();
        assert_eq!(outcome, Outcome::Completed, "the operator kept probing");
        assert_eq!(prompt.asked, 3, "step, divergence, step");
        assert!(!records(&transcript)[0].exit_verdict.as_ref().unwrap().pass);

        let mut prompt = Scripted::new(vec![Decision::Step, Decision::Abort]);
        let mut board = ProbeBoard::new(answers, "dprtc.0   plugged\n");
        let mut transcript = Vec::new();
        let outcome = drive_probes(
            &plan,
            LIFECYCLE,
            &mut board,
            &mut prompt,
            &mut NullRecorder,
            &mut transcript,
        )
        .unwrap();
        assert_eq!(outcome, Outcome::Diverged(0));
    }

    #[test]
    fn a_forbidden_command_refuses_the_plan_before_step_one() {
        let plan = parse_probe_plan(
            r#"{
              "suite": "V-DPDBG-1",
              "class": "lifecycle",
              "steps": [
                {"label":"dpdbg info","expect":"prints the object","cmd":["restool","dpdbg","info","dpdbg.0"]},
                {"label":"console reroute","expect":"never runs","cmd":["restool","dpdbg","set","dpdbg.0","--uart=1"]}
              ]
            }"#,
        )
        .unwrap();
        let mut prompt = Scripted::new(vec![]);
        let mut board = ProbeBoard::new(vec![], "");
        let mut transcript = Vec::new();
        let err = drive_probes(
            &plan,
            LIFECYCLE,
            &mut board,
            &mut prompt,
            &mut NullRecorder,
            &mut transcript,
        )
        .unwrap_err();
        assert!(err.contains("--uart"), "{err}");
        assert!(board.ran.is_empty(), "the safe step 0 never ran either");
        assert_eq!(prompt.asked, 0);
    }

    #[test]
    fn a_plan_runs_under_the_class_it_was_written_for() {
        let plan =
            parse_probe_plan(&DPRTC_PLAN.replace(r#""lifecycle""#, r#""link-signaling""#)).unwrap();
        let mut prompt = Scripted::new(vec![]);
        let mut board = ProbeBoard::new(vec![], "");
        let mut transcript = Vec::new();
        let err = drive_probes(
            &plan,
            LIFECYCLE,
            &mut board,
            &mut prompt,
            &mut NullRecorder,
            &mut transcript,
        )
        .unwrap_err();
        assert!(err.contains("link-signaling"), "{err}");
    }

    // --- capture tap (dpsw-typestate D7) -----------------------------

    /// A one-command plan driven twice — capture off, then on — must run the
    /// identical argv; the recorder brackets the step, it never alters it. The
    /// label carries a `/` (the board's `DPSW-I3/I9` shape) and the recorder
    /// receives the index-prefixed tag, pinning the call-site contract that
    /// keeps the committed corpus names unique and ordered (ADR-0004 §6).
    #[test]
    fn a_tapped_render_drives_the_identical_steps_as_an_untapped_one() {
        let base = r#"{"suite":"V-DPSW-X","class":"lifecycle","steps":[
            {"label":"DPSW-I3/I9 probe","expect":"e","cmd":["restool","dpsw","info","dpsw.9"],"exit":"any"}
        ]}"#;
        let untapped = parse_probe_plan(base).unwrap();
        let tapped =
            parse_probe_plan(&base.replace(r#""steps""#, r#""capture":true,"steps""#)).unwrap();
        assert!(tapped.capture && !untapped.capture);

        let drive = |plan: &ProbePlan, rec: &mut dyn Recorder| {
            let mut board = ProbeBoard::new(vec![(Some(0), "ok\n".to_owned())], "");
            let mut prompt = Scripted::new(vec![Decision::Step]);
            let mut transcript = Vec::new();
            drive_probes(
                plan,
                LIFECYCLE,
                &mut board,
                &mut prompt,
                rec,
                &mut transcript,
            )
            .unwrap();
            board.ran
        };

        let off = drive(&untapped, &mut NullRecorder);
        let mut fake = FakeRecorder { tags: Vec::new() };
        let on = drive(&tapped, &mut fake);
        assert_eq!(off, on, "capture must not change the driven argv");
        assert_eq!(
            fake.tags,
            vec!["00-DPSW-I3/I9 probe".to_owned()],
            "the call site index-prefixes the raw label; sanitizing the slash is the recorder's job"
        );
    }

    /// Capture requested but the recorder is unavailable (a nonexistent
    /// bpftrace path): the preamble refuses with a named error before any
    /// mutating step runs.
    #[test]
    fn a_dead_tap_refuses_before_any_step_runs() {
        let plan = parse_probe_plan(
            r#"{"suite":"V-DPSW-X","class":"lifecycle","capture":true,"steps":[
                {"label":"mutate","expect":"e","cmd":["restool","dpsw","create","--num-ifs=2"],"exit":"any"}
            ]}"#,
        )
        .unwrap();
        let mut board = ProbeBoard::new(vec![], "");
        let mut prompt = Scripted::new(vec![]);
        let mut rec = BpftraceRecorder::new("/nonexistent/bpftrace-xyz", std::env::temp_dir());
        let mut transcript = Vec::new();
        let err = drive_probes(
            &plan,
            LIFECYCLE,
            &mut board,
            &mut prompt,
            &mut rec,
            &mut transcript,
        )
        .unwrap_err();
        assert!(err.contains("bpftrace"), "{err}");
        assert!(board.ran.is_empty(), "no step runs when the tap is dead");
        assert_eq!(prompt.asked, 0);
    }

    /// Board double for the binding bracket: dpmac.5 starts held by `fsl_dpaa2_mac`;
    /// an unbind write releases it unless `stuck`, and the next settle re-binds it the
    /// way the bus settle did in V-FLIP-DPMAC-1 probe rev1.
    struct MacBoard {
        bound: bool,
        stuck: bool,
        writes: Vec<String>,
        settles: u32,
    }

    impl BoardIo for MacBoard {
        fn restool(&mut self, _argv: &[String]) -> RestoolRun {
            RestoolRun::default()
        }

        fn exec(&mut self, _argv: &[String]) -> (Option<i32>, String) {
            unreachable!("a trace-driven run executes no hand-authored command")
        }

        fn sysfs_write(&mut self, path: &str, value: &str) -> bool {
            self.writes.push(format!("{value} > {path}"));
            self.bound &= self.stuck;
            true
        }

        fn sysfs_read(&mut self, path: &str) -> Option<String> {
            (self.bound && path == dev_path("dpmac.5", "driver"))
                .then(|| format!("../../../../bus/fsl-mc/drivers/{DPMAC_DRIVER}"))
        }

        fn settle(&mut self) {
            self.settles += 1;
            self.bound = true;
        }
    }

    /// init: the root holding plugged boot dpmac.5; the witness destroys it,
    /// recreates it unplugged, and plugs it back (ruling a: no bind steps in-trace).
    fn destroy_recreate_plug() -> MbtTrace {
        let mac = ObjRef {
            fam: Family::Dpmac,
            num: 5,
        };
        let mut init = MachineView::default();
        init.objs.insert(ROOT_DPRC, obj(None, true));
        init.objs.insert(mac, obj(Some(ROOT_DPRC), true));
        let mut gone = init.clone();
        gone.objs.remove(&mac);
        let mut back = init.clone();
        back.objs.insert(
            mac,
            ObjView {
                bus_visible: false,
                ..obj(Some(ROOT_DPRC), false)
            },
        );
        let plugged = init.clone();
        MbtTrace {
            init,
            steps: vec![
                MbtStep {
                    action: ModelAction::Destroy { obj: mac },
                    post: gone,
                },
                MbtStep {
                    action: ModelAction::RecreateBootDpmac { num: 5 },
                    post: back,
                },
                MbtStep {
                    action: ModelAction::Plug { obj: mac },
                    post: plugged,
                },
            ],
        }
    }

    const LEG: DriveConfig = DriveConfig {
        learning: false,
        complete: true,
        ..LIFECYCLE
    };

    /// The bracket unbinds a driver-held boot dpmac before its destroy and, after the
    /// trace's plug, awaits and confirms the bus-settle re-bind (bead
    /// dpaa2-controlplane-lah.26.5).
    #[test]
    fn the_bracket_unbinds_before_destroy_and_awaits_the_rebind_after_plug() {
        let wire = dpaa2_api::contract::fake::FakeWire::new(5);
        let mut board = MacBoard {
            bound: true,
            stuck: false,
            writes: Vec::new(),
            settles: 0,
        };
        let mut records = Vec::new();
        let outcome = drive_trace_records(
            &destroy_recreate_plug(),
            LEG,
            &CreateArgs::default(),
            &wire,
            &mut board,
            &mut Scripted::new(vec![]),
            &mut Vec::new(),
            Witness {
                records: &mut records,
                captures: &NoFrames,
                recorder: None,
            },
        )
        .unwrap();
        assert_eq!(outcome, Outcome::Completed);
        assert_eq!(
            board.writes,
            ["dpmac.5 > /sys/bus/fsl-mc/devices/dpmac.5/driver/unbind"]
        );
        assert_eq!(records[0].unbound.as_deref(), Some("dpmac.5"));
        assert!(records[0].commands[0].ends_with("driver/unbind"));
        assert!(records[0].commands[1].starts_with("Destroy"));
        assert_eq!(records[1].rebound, None, "the recreate lands unplugged");
        let rebound = records[2].rebound.as_ref().expect("awaited after the plug");
        assert!(rebound.confirmed);
        assert_eq!((rebound.object.as_str(), rebound.settles), ("dpmac.5", 1));
        assert!(matches!(
            wire.steps()[0],
            dpaa2_api::contract::Primitive::Destroy { .. }
        ));
    }

    /// A driver that stays after the unbind write withholds the destroy: the safety law
    /// of the typed teardown holds in the trace walk too.
    #[test]
    fn a_driver_that_stays_withholds_the_destroy() {
        let wire = dpaa2_api::contract::fake::FakeWire::new(5);
        let mut board = MacBoard {
            bound: true,
            stuck: true,
            writes: Vec::new(),
            settles: 0,
        };
        let mut records = Vec::new();
        drive_trace_records(
            &destroy_recreate_plug(),
            LEG,
            &CreateArgs::default(),
            &wire,
            &mut board,
            &mut Scripted::new(vec![]),
            &mut Vec::new(),
            Witness {
                records: &mut records,
                captures: &NoFrames,
                recorder: None,
            },
        )
        .unwrap();
        assert!(
            records[0]
                .outcome
                .as_deref()
                .unwrap()
                .starts_with("withheld")
        );
        assert_eq!(records[0].unbound.as_deref(), Some("dpmac.5"));
        assert!(
            !wire
                .steps()
                .iter()
                .any(|p| matches!(p, dpaa2_api::contract::Primitive::Destroy { .. }))
        );
    }
}
