//! The batch-suite generator (design D6; ADR-0003 §2, §6, §7).
//!
//! Consumes a `--mbt` model trace and emits two artifacts:
//!
//! - a **reviewable shell script** — every restool command visible, the
//!   model's expected post-state as a comment beside each step, the
//!   pinned reference pair asserted before any action, results captured
//!   to files, and an unconditional teardown trap that destroys every
//!   object the run created (reverse order, best-effort) whether the
//!   suite passed, failed, or aborted;
//! - a **plan file** (JSON) the harness diffs offline against the result
//!   files ([`diff`]), judging each step by read-back per the adapter's
//!   law — exit status is auxiliary evidence only.
//!
//! Two gates run before anything is emitted. The safety envelope screens
//! the trace and the rendered script independently
//! ([`crate::board::safety`]). And the recovery guarantee (ADR-0003 §7) gates
//! mutating suites: while unverified, only the recovery-verification
//! suite itself may be emitted, and that suite is validated to mutate
//! nothing but objects it creates — the scratch set the reboot must
//! erase.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use crate::board::adapter::{
    AWAIT_CHILD_IRQ, AWAIT_CONSUMER_ENABLE, AWAIT_KERNEL_PROBE, AWAIT_LINK, AWAIT_NO_PREPLUG,
    AWAIT_POOL_DRAW, Binding, CreateArgs, EndpointRef, Expected, Family, Hop, MachineView, MbtStep,
    MbtTrace, ModelAction, ObjRef, ObjView, Probe, ROOT_DPRC, SCRATCH_MAC, SysfsWrite, argv,
    expect, hop, parent_of, readback, unbind_writes, vfio_bind_writes,
};
use crate::board::safety::{self, RunClass};

// --- batch renderer (mc-portal-backend design D16) -------------------
//
// A committed operator script is restool text by nature, with no
// backend-neutral form, so the batch generator keeps this argv rendering as
// its own. The online driver actuates the wire-primitive port instead and
// cannot reach these items; the dpdbg quirks below mirror the canonical
// restool leg (`dpaa2_mc::wire`).

/// One board-touching command of a batch script.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Cmd {
    /// A `restool` invocation (argv after the binary name).
    Restool(Vec<String>),
    /// A sysfs write (`echo value > path`).
    SysfsWrite {
        /// Absolute sysfs path.
        path: String,
        /// Value to write.
        value: String,
    },
}

impl From<SysfsWrite> for Cmd {
    fn from(w: SysfsWrite) -> Self {
        Self::SysfsWrite {
            path: w.path,
            value: w.value,
        }
    }
}

/// How a model action reaches the board in a batch script.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Drive {
    /// Commands to run, in order.
    Cmds(Vec<Cmd>),
    /// Not drivable from userspace; the string says why.
    Await(&'static str),
}

/// [`drive_with`] on the default create-argument table.
fn drive(action: &ModelAction, pre: &MachineView, names: &Binding) -> Result<Drive, String> {
    drive_with(action, pre, names, &CreateArgs::default())
}

/// Maps a model action to the script command(s) that drive it, rendering
/// create steps with `create`'s per-family overrides where it has them and
/// the default table elsewhere.
///
/// `pre` is the machine state the action fires from (parent containers are
/// resolved there); `names` must already bind every referenced id.
///
/// # Errors
///
/// Fails when the action references an object with no binding or not in
/// `pre` — a malformed trace, never a board condition.
fn drive_with(
    action: &ModelAction,
    pre: &MachineView,
    names: &Binding,
    create: &CreateArgs,
) -> Result<Drive, String> {
    let cmd = |parts: Vec<String>| Ok(Drive::Cmds(vec![Cmd::Restool(parts)]));
    let sysfs =
        |writes: Vec<SysfsWrite>| Ok(Drive::Cmds(writes.into_iter().map(Cmd::from).collect()));
    match action {
        ModelAction::CreateContainer { parent } => {
            // `--script` keeps the output a bare object name; batch scripts
            // reuse it verbatim as the container reference. A
            // `--create-args dprc=…` override rides here too.
            let mut v = argv(&["--script", "dprc", "create", names.name(*parent)?]);
            v.extend(create.args_for(Family::Dprc));
            cmd(v)
        }
        // restool's dpdbg create takes no arguments (`dpaa2_mc::wire`).
        ModelAction::CreateObject {
            fam: Family::Dpdbg, ..
        } => cmd(argv(&["--script", "dpdbg", "create"])),
        ModelAction::CreateObject { fam, container } => {
            let mut v = argv(&["--script", fam.as_str(), "create"]);
            v.extend(create.args_for(*fam));
            v.push(format!("--container={}", names.name(*container)?));
            cmd(v)
        }
        ModelAction::PreplugMutate { obj } if obj.fam == Family::Dpni => cmd(argv(&[
            "dpni",
            "update",
            names.name(*obj)?,
            &format!("--mac-addr={SCRATCH_MAC}"),
        ])),
        ModelAction::PreplugMutate { .. } => Ok(Drive::Await(AWAIT_NO_PREPLUG)),
        ModelAction::AssignChild { obj, dst } => match hop(pre, *obj, *dst)? {
            Hop::Down { parent } => cmd(argv(&[
                "dprc",
                "assign",
                names.name(parent)?,
                &format!("--object={}", names.name(*obj)?),
                &format!("--child={}", names.name(*dst)?),
            ])),
            Hop::Up { child } => cmd(argv(&[
                "dprc",
                "unassign",
                names.name(*dst)?,
                &format!("--object={}", names.name(*obj)?),
                &format!("--child={}", names.name(child)?),
            ])),
        },
        ModelAction::Plug { obj } | ModelAction::Unplug { obj } => {
            let parent = parent_of(pre, *obj)?;
            let plugged = if matches!(action, ModelAction::Plug { .. }) {
                "--plugged=1"
            } else {
                "--plugged=0"
            };
            cmd(argv(&[
                "dprc",
                "assign",
                names.name(parent)?,
                &format!("--object={}", names.name(*obj)?),
                plugged,
            ]))
        }
        ModelAction::KernelBind { .. } => Ok(Drive::Await(AWAIT_KERNEL_PROBE)),
        ModelAction::VfioBind { obj } => sysfs(vfio_bind_writes(names.name(*obj)?)),
        ModelAction::Unbind { obj } => sysfs(unbind_writes(names.name(*obj)?)),
        // Always the root, for the topology-change privilege
        // (`crate::board::adapter::actuation`).
        ModelAction::ConnectEdge { a, b } => cmd(argv(&[
            "dprc",
            "connect",
            names.name(ROOT_DPRC)?,
            &format!("--endpoint1={}", names.endpoint(*a)?),
            &format!("--endpoint2={}", names.endpoint(*b)?),
        ])),
        // Singular `--endpoint`: restool takes either end of the edge and
        // removes the whole link (`dprc_commands.c`, cmd_dprc_disconnect).
        ModelAction::DisconnectEdge { e } => cmd(argv(&[
            "dprc",
            "disconnect",
            names.name(ROOT_DPRC)?,
            &format!("--endpoint={}", names.endpoint(*e)?),
        ])),
        ModelAction::Rescan { .. } => cmd(argv(&["dprc", "sync"])),
        ModelAction::ChildIrqRefresh { .. } => Ok(Drive::Await(AWAIT_CHILD_IRQ)),
        ModelAction::Allocate { .. } | ModelAction::Free { .. } => {
            Ok(Drive::Await(AWAIT_POOL_DRAW))
        }
        ModelAction::Enable { .. } | ModelAction::Disable { .. } => {
            Ok(Drive::Await(AWAIT_CONSUMER_ENABLE))
        }
        ModelAction::SetLocked { container, locked } => cmd(argv(&[
            "dprc",
            "set-locked",
            names.name(*container)?,
            if *locked { "--locked=1" } else { "--locked=0" },
        ])),
        ModelAction::LinkChange { .. } => Ok(Drive::Await(AWAIT_LINK)),
        // dpdbg destroy names no object (`dpaa2_mc::wire`).
        ModelAction::Destroy { obj } if obj.fam == Family::Dpdbg => {
            cmd(argv(&["dpdbg", "destroy"]))
        }
        ModelAction::Destroy { obj } => {
            cmd(argv(&[obj.fam.as_str(), "destroy", names.name(*obj)?]))
        }
        // It follows a boot destroy, which has no trap rendering either (bead lah.26.5).
        ModelAction::RecreateBootDpmac { .. } => {
            Err("a boot dpmac recreate has no batch rendering; drive it through livediff".into())
        }
    }
}

// --- multi-trace stitch (cross-dprc-links task 6.1) ------------------

/// Remaps one model object id for a stitched face: a boot object (present in
/// the shared `init`) keeps its id; a face-created object is offset into the
/// face's disjoint id range so six faces' creates never collide in one trace.
fn remap_obj(o: ObjRef, off: u32, init: &MachineView) -> ObjRef {
    if init.objs.contains_key(&o) {
        o
    } else {
        ObjRef {
            fam: o.fam,
            num: o.num + off,
        }
    }
}

fn remap_ep(e: EndpointRef, off: u32, init: &MachineView) -> EndpointRef {
    EndpointRef {
        obj: remap_obj(e.obj, off, init),
        port: e.port,
    }
}

/// Remaps every id a model action references into the face's id range.
fn remap_action(a: &ModelAction, off: u32, init: &MachineView) -> ModelAction {
    let o = |x: ObjRef| remap_obj(x, off, init);
    let e = |x: EndpointRef| remap_ep(x, off, init);
    match a {
        ModelAction::CreateContainer { parent } => {
            ModelAction::CreateContainer { parent: o(*parent) }
        }
        ModelAction::CreateObject { fam, container } => ModelAction::CreateObject {
            fam: *fam,
            container: o(*container),
        },
        ModelAction::PreplugMutate { obj } => ModelAction::PreplugMutate { obj: o(*obj) },
        ModelAction::AssignChild { obj, dst } => ModelAction::AssignChild {
            obj: o(*obj),
            dst: o(*dst),
        },
        ModelAction::Plug { obj } => ModelAction::Plug { obj: o(*obj) },
        ModelAction::Unplug { obj } => ModelAction::Unplug { obj: o(*obj) },
        ModelAction::KernelBind { obj } => ModelAction::KernelBind { obj: o(*obj) },
        ModelAction::VfioBind { obj } => ModelAction::VfioBind { obj: o(*obj) },
        ModelAction::Unbind { obj } => ModelAction::Unbind { obj: o(*obj) },
        ModelAction::ConnectEdge { a, b } => ModelAction::ConnectEdge { a: e(*a), b: e(*b) },
        ModelAction::DisconnectEdge { e: ep } => ModelAction::DisconnectEdge { e: e(*ep) },
        ModelAction::Rescan { container } => ModelAction::Rescan {
            container: o(*container),
        },
        ModelAction::ChildIrqRefresh { container } => ModelAction::ChildIrqRefresh {
            container: o(*container),
        },
        ModelAction::Allocate { consumer, pool } => ModelAction::Allocate {
            consumer: o(*consumer),
            pool: o(*pool),
        },
        ModelAction::Free { pool } => ModelAction::Free { pool: o(*pool) },
        ModelAction::Enable { obj } => ModelAction::Enable { obj: o(*obj) },
        ModelAction::Disable { obj } => ModelAction::Disable { obj: o(*obj) },
        ModelAction::SetLocked { container, locked } => ModelAction::SetLocked {
            container: o(*container),
            locked: *locked,
        },
        ModelAction::LinkChange { obj } => ModelAction::LinkChange { obj: o(*obj) },
        ModelAction::Destroy { obj } => ModelAction::Destroy { obj: o(*obj) },
        // A boot id keeps its number across faces.
        ModelAction::RecreateBootDpmac { num } => ModelAction::RecreateBootDpmac { num: *num },
    }
}

/// Merges a face's remapped post-state into `dst` (a union: the face's objects
/// and edges add to or override the accumulated base; boot entries are
/// identical so the override is a no-op).
fn merge_remapped(dst: &mut MachineView, src: &MachineView, off: u32, init: &MachineView) {
    for (o, v) in &src.objs {
        dst.objs.insert(
            remap_obj(*o, off, init),
            ObjView {
                parent: v.parent.map(|p| remap_obj(p, off, init)),
                ..v.clone()
            },
        );
    }
    for (a, b) in &src.edges {
        let (ra, rb) = (remap_ep(*a, off, init), remap_ep(*b, off, init));
        dst.edges.insert(if ra <= rb { (ra, rb) } else { (rb, ra) });
    }
}

/// The stitched trace plus the step index each face begins at (its marker).
#[derive(Debug, Clone)]
pub struct Stitched {
    /// The single concatenated trace the generator renders as one suite.
    pub trace: MbtTrace,
    /// Step index → face label, for the per-face markers the suite renders.
    pub face_markers: BTreeMap<usize, String>,
}

/// Stitches labelled face traces into ONE trace in face order (cross-dprc-links task 6.1, design D10):
/// each face's created objects ride a disjoint id range,
/// so all six coexist and the generator's single unconditional teardown trap
/// tears every face's objects down. Each stitched step's post-state is the
/// accumulated base (boot plus every prior face's final objects) unioned with
/// this face's remapped post, so `created_object` names each create and a
/// face's own destroy still removes only its object. The shared boot `init` is
/// face 1's; a face whose boot object set differs is rejected.
///
/// # Errors
/// Returns an error when the faces are empty or disagree on their boot state.
pub fn stitch_faces(faces: &[(String, MbtTrace)]) -> Result<Stitched, String> {
    let (_, first) = faces.first().ok_or("stitch: no faces")?;
    let init = first.init.clone();
    let boot_keys: BTreeMap<_, _> = init.objs.clone().into_iter().collect();
    let mut steps: Vec<MbtStep> = Vec::new();
    let mut markers = BTreeMap::new();
    // The accumulated base: boot plus every prior face's final state.
    let mut base = init.clone();
    for (k, (label, face)) in faces.iter().enumerate() {
        if face.init.objs != boot_keys {
            return Err(format!(
                "stitch: face {} boot state differs from face 1",
                k + 1
            ));
        }
        let off = u32::try_from((k + 1) * 100).map_err(|e| e.to_string())?;
        if !face.steps.is_empty() {
            markers.insert(steps.len(), label.clone());
        }
        for step in &face.steps {
            let action = remap_action(&step.action, off, &init);
            let mut post = base.clone();
            merge_remapped(&mut post, &step.post, off, &init);
            steps.push(MbtStep { action, post });
        }
        if let Some(last) = face.steps.last() {
            merge_remapped(&mut base, &last.post, off, &init);
        }
    }
    Ok(Stitched {
        trace: MbtTrace { init, steps },
        face_markers: markers,
    })
}

/// The recovery guarantee's verification state (ADR-0003 §7): an
/// assumption until the 5.1 suite has passed on the board.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecoveryGuarantee {
    /// The recovery-verification suite has passed; mutating suites may
    /// be generated.
    Verified,
    /// Still an assumption: only the recovery-verification suite itself
    /// may be emitted.
    Unverified,
}

/// What kind of suite is being generated.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SuiteKind {
    /// A normal scenario suite; gated on the verified recovery guarantee.
    Standard,
    /// The recovery-verification suite: exempt from the gate, but every
    /// mutation must target only objects the trace itself creates.
    RecoveryVerification,
    /// A reboot-persistence suite (V-DPDMAI-2): V-RECOVERY-1's two-script
    /// shape — pre-state capture, no teardown trap, a post-boot diff — but
    /// used to test whether a *root* resident it creates outlives a reboot.
    /// Gated on the verified recovery guarantee like a standard mutating
    /// suite, and its post-half additionally asserts each created object
    /// is absent after the reboot.
    RebootPersistence,
}

/// A hand-written shell file the suite sources after its last trace
/// step: the steps a trace cannot express — frames over a scratch group
/// that has to be standing — run with the script's own variables
/// (`$RESULTS`, the `OBJ_<fam>_<n>` names of created objects, the
/// helpers) and under the same teardown trap.
#[derive(Debug, Clone)]
pub struct Hook {
    /// The path the script sources, spelled as the operator runs it from
    /// the repository root.
    pub path: String,
    /// The file's text, read at generation so the safety envelope
    /// screens it like any other board-touching step.
    pub contents: String,
}

/// One suite to generate.
#[derive(Debug, Clone)]
pub struct SuiteSpec {
    /// Scenario id (e.g. `V-DPRC-1`); names the emitted files.
    pub id: String,
    /// Declared traffic class and per-run flag.
    pub run: RunClass,
    /// Standard vs recovery-verification.
    pub kind: SuiteKind,
    /// Where the trace came from, recorded in both artifacts.
    pub trace_file: String,
    /// Hand-written steps to source after the last trace step, if any.
    pub hook: Option<Hook>,
    /// Per-family `restool <fam> create` arguments this suite renders
    /// instead of the adapter's default table. Empty renders every
    /// create on the defaults, as every committed suite was generated.
    pub create_args: CreateArgs,
    /// Steps the model drives but the board is expected to refuse, by
    /// step index → MC status name (e.g. `No privilege`). Such a step
    /// keeps its probes as evidence but drops its expected post-state —
    /// once the action is refused the model's post-state is wrong by
    /// construction. Validated against [`crate::board::mcstatus`].
    pub expected_refusals: BTreeMap<usize, String>,
    /// Whether the script captures `dprc show mc.global --resources` once
    /// before step 0 (`pool-baseline.txt`) and after every step
    /// (`step-<N>-pool.txt`), the per-step pool instrument ADR-0011
    /// prescribes for the "listing lags or uncounted reserve" question.
    /// Off by default; the capture is read-only and never touches
    /// pass/fail.
    pub pool_record: bool,
    /// Step index → face label, for a stitched multi-face suite (cross-dprc-links task 6.1).
    /// Each marked step emits a `# === face … ===` banner and records the face on its
    /// [`PlanStep`]. Empty for a single-trace suite.
    pub face_markers: BTreeMap<usize, String>,
    /// Step index → a recorded, operator-diffed observation note (cross-dprc-links design D4):
    /// the dmesg law carried on the kernel-bound face, never exit-status-judged. Empty for a
    /// suite with no such note.
    pub step_notes: BTreeMap<usize, String>,
    /// Plan-level reference steps appended after the trace steps — a banked witness cited as
    /// evidence, running no board command (cross-dprc-links design D10, the V-DPCI-1 replay).
    /// Empty for a suite that banks nothing.
    pub references: Vec<ReferenceStep>,
}

/// A banked-witness reference the suite cites instead of re-running on the board
/// (cross-dprc-links design D10): the child-issued-connect refusal replays the
/// recorded V-DPCI-1 sitting. Display/diff-only — no command, no probe.
#[derive(Debug, Clone)]
pub struct ReferenceStep {
    /// The reference's title (what it witnesses).
    pub title: String,
    /// The recorded evidence it cites (the suite/sitting and the outcome).
    pub cites: String,
}

/// One step of the offline-diffable plan; unknown keys refuse, as on the plan.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlanStep {
    /// Step index (matches the script's step numbers and result files).
    pub index: usize,
    /// Human-readable action description.
    pub title: String,
    /// Whether the step runs commands (false = awaited board-side step).
    pub driven: bool,
    /// The read-back probes, rendered with model-space names (used only
    /// to dispatch parsing; the script renders its own runtime names).
    pub probes: Vec<Probe>,
    /// The model id a create step binds from its output, if any.
    pub created: Option<ObjRef>,
    /// The model's expectation for the probes, if the step has one.
    pub expected: Option<Expected>,
    /// The MC status name this step is expected to be refused with, if
    /// any. A refusal step carries no `expected` (the model's post-state
    /// is wrong once the action is refused); [`diff`] judges it by the
    /// nonzero exit and the captured MC status instead. Absent from plans
    /// generated without a refusal, so committed plans re-serialize
    /// byte-identically.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refusal: Option<String>,
    /// The face this step opens, for a stitched multi-face suite (cross-dprc-links task 6.1).
    /// Absent on an interior step and on every single-trace plan, so committed plans
    /// re-serialize byte-identically.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub face: Option<String>,
    /// A recorded, operator-diffed observation (cross-dprc-links design D4): the
    /// dmesg law on the kernel-bound face, display-only and never judged. Absent
    /// otherwise.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    /// A banked-witness citation this step references rather than runs
    /// (cross-dprc-links design D10, the V-DPCI-1 replay): set only on a
    /// reference step, which carries no probes and no command. Absent otherwise.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reference: Option<String>,
}

/// The offline-diffable suite plan. Unknown keys refuse, so no transport or
/// backend key can ride a plan (mc-portal-backend design D16; the
/// provisioning-cli "Intent files carry no transport" pattern).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SuitePlan {
    /// Scenario id.
    pub id: String,
    /// Declared traffic class (display form).
    pub class: String,
    /// Whether the run was explicitly flagged.
    pub flagged: bool,
    /// The trace the suite was generated from.
    pub trace_file: String,
    /// The steps, in execution order.
    pub steps: Vec<PlanStep>,
    /// The hand-written file the script sources after its last step, if
    /// any. Absent from plans generated without one, so plan files
    /// written before hooks existed still parse.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hook: Option<String>,
    /// The per-family create-argument overrides the suite rendered.
    /// Absent when the suite used the default table, so every plan
    /// committed before overrides existed still parses and re-serializes
    /// byte-identically.
    #[serde(default, skip_serializing_if = "CreateArgs::is_empty")]
    pub create_args: CreateArgs,
    /// Whether the suite carries the per-step pool instrument (ADR-0011).
    /// Absent (not present-false) when off, so every plan generated
    /// without it re-serializes byte-identically.
    #[serde(default, skip_serializing_if = "is_false")]
    pub pool_record: bool,
}

/// serde predicate: skip a `bool` field when it is `false`, so a
/// default-off flag is absent from the JSON rather than present-false.
#[allow(clippy::trivially_copy_pass_by_ref)] // serde's skip_serializing_if takes &T
fn is_false(b: &bool) -> bool {
    !*b
}

/// A generated suite: the reviewable script and its plan.
#[derive(Debug, Clone)]
pub struct Suite {
    /// The shell script to review and run on the board.
    pub script: String,
    /// The plan the harness diffs offline against the result files.
    pub plan: SuitePlan,
    /// Recovery-verification suites only: the post-boot companion
    /// script that re-captures state after the operator's reboot and
    /// diffs it against the pre-state capture.
    pub postboot: Option<String>,
}

/// Shell variable holding a created object's board name.
fn shell_var(o: ObjRef) -> String {
    format!("OBJ_{}_{}", o.fam.as_str(), o.num)
}

/// Model-space spelling used inside scripts (`dpni_0`, `dpni_0.1` for
/// endpoints): deliberately distinct from board-name syntax, so the
/// total-deny text scan and the script's grep self-check only ever
/// match real board references — a model-minted `dpni.0` (symbolic,
/// board-named later) must not read as the board's management dpni.0.
fn model_key(o: ObjRef) -> String {
    format!("{}_{}", o.fam.as_str(), o.num)
}

fn model_ep_key(e: crate::board::adapter::EndpointRef) -> String {
    if e.port == 0 {
        model_key(e.obj)
    } else {
        format!("{}.{}", model_key(e.obj), e.port)
    }
}

/// Renders one command as a script line through the given helper.
fn cmd_line(step: usize, cmd: &Cmd) -> String {
    match cmd {
        Cmd::Restool(argv) => format!("run {step} restool {}", argv.join(" ")),
        Cmd::SysfsWrite { path, value } => format!("sysfs_write {step} {path} {value}"),
    }
}

/// Renders the expectation comment beside a step, in model-space
/// spelling ([`model_key`]).
fn expect_comment(e: &Expected) -> String {
    let mut s = format!("# expect: {}", model_key(e.object));
    if let Some(p) = e.present {
        let _ = write!(s, " present={p}");
    }
    if let Some(p) = e.plugged {
        let _ = write!(s, " plugged={p}");
    }
    if let Some(ref ep) = e.endpoint {
        match ep {
            Some(peer) => {
                let _ = write!(s, " endpoint={}", model_ep_key(*peer));
            }
            None => s.push_str(" endpoint=none"),
        }
    }
    if let Some(b) = e.driver_bound {
        let _ = write!(s, " driver_bound={b}");
    }
    if let Some(l) = e.link_up {
        let _ = write!(s, " link={}", if l { "up" } else { "down" });
    }
    s
}

/// The instruction an awaited step needs a human for, or `None` when the
/// board takes the step on its own (a kernel probe, a pool draw) and a
/// settle is all the script can do.
///
/// Enable, disable and link change are the ones nothing on the board can
/// take: restool enables nothing (§5 step 7) and no command moves a PHY.
/// Batch script and online driver both stop there and say exactly what to
/// do, so the read-back that follows observes the state the trace asked
/// for rather than whatever the port happened to be doing.
pub(crate) fn operator_instruction(
    action: &ModelAction,
    post: &MachineView,
    names: &Binding,
) -> Result<Option<String>, String> {
    let netdev = |o: ObjRef, dir: &str| -> Result<String, String> {
        Ok(format!(
            "bring the consumer {dir}: find the netdev under /sys/bus/fsl-mc/devices/{}/net/ and ip link set <it> {dir}",
            names.name(o)?
        ))
    };
    Ok(match action {
        ModelAction::Enable { obj } => Some(netdev(*obj, "up")?),
        ModelAction::Disable { obj } => Some(netdev(*obj, "down")?),
        ModelAction::LinkChange { obj } => {
            // The cable hangs off the peer (a dpmac), so that is the port
            // the operator is being asked about; an object with no edge
            // can only name itself.
            let wired = names.name(post.peer_of(*obj).map_or(*obj, |p| p.obj))?;
            // The instruction names both faces of the link because a bare
            // ack is not evidence: V-LINK-2's flap-down step was acked and
            // then read the link still up, and a premature ack is
            // indistinguishable from a real firmware finding. Two rev-2
            // findings shape the wording. The stimulus must be physical —
            // an admin-down of the peer interface leaves its transmitter
            // lit, so carrier never drops on this side. And the MC-visible
            // state lags the local carrier flag by longer than the probe
            // delay, so the carrier flag alone still races the read-back;
            // the operator must see restool's own `link status:` move too.
            let dev = names.name(*obj)?;
            let fam = obj.fam.as_str();
            Some(if post.objs.get(obj).is_some_and(|o| o.link_up) {
                format!(
                    "restore the link facing {wired} (reinsert the cable), then verify both faces: cat /sys/class/net/<netdev>/carrier reads 1 (the netdev is under /sys/bus/fsl-mc/devices/{dev}/net/) and restool {fam} info {dev} shows link status: 1, and only then press enter"
                )
            } else {
                format!(
                    "take the link facing {wired} down physically (on this wiring an admin-down of the peer interface does not drop light, only pulling the cable does), then verify both faces: cat /sys/class/net/<netdev>/carrier reads 0 (the netdev is under /sys/bus/fsl-mc/devices/{dev}/net/) and restool {fam} info {dev} shows link status: 0, and only then press enter"
                )
            })
        }
        _ => None,
    })
}

/// The script preamble: header, self-check, helpers, reference-pair
/// assertion (ADR-0003 §2 — asserted before any action; the bracketed
/// grep classes keep the self-check from matching its own pattern).
fn preamble(spec: &SuiteSpec, cap_steps: usize) -> String {
    // When the run issues MC commands the kernel gates on CAP_NET_ADMIN,
    // the operator must run the suite as root (IR whitelist CAP_NET_ADMIN flag, ADR-0026;
    // ADR-0004 §7); the count names how many steps need it.
    let operator = if cap_steps == 0 {
        String::new()
    } else {
        format!(
            "# operator: run as root — {cap_steps} steps issue MC commands the kernel gates on CAP_NET_ADMIN (docs/baseline/mc-ioctl-policy.md)\n"
        )
    };
    format!(
        r#"#!/bin/sh
# suite: {id}
# class: {class}{flag}
# generated by dpaa2-verify from {trace} — do not edit; regenerate instead.
{operator}# Every board-touching command is visible below; the model's expected
# post-state sits as a comment beside each step (ADR-0003 §2). Results
# are captured under the results directory for offline diffing:
#   dpaa2-verify diff --plan {id}.plan.json --results <dir>
set -u
RESULTS="${{1:?usage: $0 <results-dir>}}"
mkdir -p "$RESULTS"

# --- kernel-log window ---
# A marker stamps the sitting's start in the kernel log; the teardown
# saves everything after it to dmesg.txt, so rescan markers (ADR-0008)
# and probe refusals are files, not operator memory.
KMSG="dpaa2-verify {id} pid $$"
echo "$KMSG start" > /dev/kmsg 2>/dev/null || true
save_dmesg() {{
  dmesg 2>/dev/null | awk -v m="$KMSG start" 'w || index($0, m) {{ w = 1 }} w' > "$RESULTS/dmesg.txt"
  [ -s "$RESULTS/dmesg.txt" ] || dmesg > "$RESULTS/dmesg.txt" 2>&1 || true
}}

# --- independent safety self-check (ADR-0003 §4) ---
# The execution side refuses total-deny references even if a script was
# hand-edited after generation.
if grep -nE '{deny}' "$0" | grep -v safety-self-check; then
  echo "refusing: total-deny object referenced in this script" >&2  # safety-self-check
  exit 1
fi

# --- helpers ---
# Exit status stays auxiliary evidence only; conformance is judged on
# read-back (DPNI-I6, DPMAC-I8). stderr is where restool prints the MC
# status text (e.g. `No privilege (status 0x4)`), which until now lived
# only in ADR prose, so it is kept per step in step-N-err.txt.
# keep_err N: append the last command's stderr to step-N-err.txt and still show it
keep_err() {{ tee -a "$RESULTS/step-$1-err.txt" < "$RESULTS/.err" >&2; }}
# run N cmd...: echo, execute, append the exit code to step-N-exit.txt.
run() {{ n="$1"; shift; echo "+ $*"; "$@" 2>"$RESULTS/.err"; rc=$?; keep_err "$n"; echo $rc >> "$RESULTS/step-$n-exit.txt"; }}
# run_create N cmd...: like run, but prints the created object's name.
run_create() {{ n="$1"; shift; echo "+ $*" >&2; out="$("$@" 2>"$RESULTS/.err")"; rc=$?; keep_err "$n"; echo $rc >> "$RESULTS/step-$n-exit.txt"; echo "$out"; }}
# sysfs_write N path value
sysfs_write() {{ n="$1"; echo "+ echo $3 > $2"; sh -c "echo $3 > $2" 2>"$RESULTS/.err"; rc=$?; keep_err "$n"; echo $rc >> "$RESULTS/step-$n-exit.txt"; }}
# probe N M cmd...: capture read-back output, never fail the script.
probe() {{ n="$1"; m="$2"; shift 2; echo "+ (probe) $*"; "$@" > "$RESULTS/step-$n-probe-$m.txt" 2>"$RESULTS/.err" || true; keep_err "$n"; }}
# probe_link N M path: capture a sysfs driver link (empty = unbound).
probe_link() {{ n="$1"; m="$2"; readlink "$3" > "$RESULTS/step-$n-probe-$m.txt" 2>/dev/null || true; }}
# bind_settle path name: a kernel bind lands only on a bus event. Wait up
# to 10s, then ask the bus to attach the device (drivers_probe, which an
# admin-unbound device needs since dprc sync re-fires only deferred probes,
# wait 5s), then the softer dprc sync (wait 10s). Settling, not evidence.
bind_settle() {{ p="$1"; d="$2"; i=0; while [ "$i" -lt 10 ]; do readlink "$p" >/dev/null 2>&1 && return 0; sleep 1; i=$((i+1)); done; echo "+ (settle) bind deferred — asking the bus to probe: echo $d > drivers_probe" >&2; echo "$d" > /sys/bus/fsl-mc/drivers_probe 2>/dev/null || true; i=0; while [ "$i" -lt 5 ]; do readlink "$p" >/dev/null 2>&1 && return 0; sleep 1; i=$((i+1)); done; echo "+ (settle) still deferred — kicking the bus: restool dprc sync" >&2; restool dprc sync 1>&2 || true; i=0; while [ "$i" -lt 10 ]; do readlink "$p" >/dev/null 2>&1 && return 0; sleep 1; i=$((i+1)); done; echo "+ (settle) bind still deferred after kick" >&2; }}
{pool_helper}
{ref_pair}"#,
        id = spec.id,
        class = spec.run.class,
        flag = if spec.run.flagged {
            "  (explicitly flagged run)"
        } else {
            ""
        },
        trace = spec.trace_file,
        deny = TOTAL_DENY_GREP,
        pool_helper = if spec.pool_record { POOL_HELPER } else { "" },
        ref_pair = REF_PAIR_ASSERT,
    )
}

/// The first line of the shared plumbing the harness library carries.
const LIB_FIRST: &str = "echo \"$KMSG start\" > /dev/kmsg 2>/dev/null || true\n";

/// The opening of the last line the harness library carries.
const LIB_LAST: &str = "\nbind_settle() {";

/// What the script runs in place of the plumbing the library carries:
/// locate it beside the suite directory, refuse by name when it is missing,
/// and source it (bead dpaa2-controlplane-bhd).
const LIB_SOURCE: &str = r#"# --- harness library (bead dpaa2-controlplane-bhd) ---
# The kernel-log window, the safety self-check and the step helpers live in
# models/board/harness-lib.sh; a sitting copies the suite directory and the
# library together, keeping the library one level above the suite.
LIB="$(dirname "$0")/../harness-lib.sh"
[ -r "$LIB" ] || { echo "refusing: harness library missing: $LIB (copy models/board/harness-lib.sh with the suite)" >&2; exit 1; }
. "$LIB"
"#;

/// Cuts the library's text out of an inline preamble and puts the source
/// block in its place: from the kernel-log marker line through the
/// `bind_settle` helper line, the plumbing every suite shares verbatim.
fn split_preamble(inline: &str) -> Result<String, String> {
    let missing = || "internal: preamble lost the harness-library cut markers".to_owned();
    let start = inline.find(LIB_FIRST).ok_or_else(missing)?;
    let last = inline[start..].find(LIB_LAST).ok_or_else(missing)? + start + 1;
    let end = inline[last..].find('\n').ok_or_else(missing)? + last + 1;
    Ok(format!(
        "{}{LIB_SOURCE}{}",
        &inline[..start],
        &inline[end..]
    ))
}

/// The `pool_capture` helper, emitted only for a `--pool-record` suite
/// (ADR-0011's per-step pool instrument): snapshot the MC-global resource
/// pools to a file, best-effort, never failing the script. The pool
/// families named in the output (`mcp`, `bp`, …) never match the total-deny
/// grep, so the self-check is untouched.
const POOL_HELPER: &str = "\
# pool_capture FILE: snapshot MC-global resource pools (ADR-0011), best-effort.
pool_capture() { restool dprc show mc.global --resources > \"$RESULTS/$1\" 2>/dev/null || true; }\n";

/// The total-deny pattern the emitted self-checks grep for, shared by
/// the preamble (which scans the script itself) and the suite hook's
/// gate (which scans the file it is about to source). The bracketed
/// classes keep a self-check from matching its own pattern.
pub(crate) const TOTAL_DENY_GREP: &str =
    "dpmac[.]3([^0-9]|$)|dpmac[.]17([^0-9]|$)|dpni[.]0([^0-9]|$)";

/// The suite hook block: a total-deny gate over the file, then the
/// source. Emitted after the last trace step and before the footer, so
/// the hook sees every object the run created and still runs under the
/// teardown trap.
fn hook_block(hook: &Hook) -> String {
    format!(
        r#"
# --- suite hook: {path} ---
# Hand-written steps that need the created objects standing; sourced so
# they see this script's variables and run under the teardown trap.
if grep -nE '{deny}' "{path}" | grep -v safety-self-check; then
  echo "refusing: total-deny object referenced in the hook" >&2  # safety-self-check
  exit 1
fi
. "{path}"
"#,
        path = hook.path,
        deny = TOTAL_DENY_GREP,
    )
}

/// The reference-pair assertion (ADR-0003 §2): evidence is only valid
/// against the stamped pair; refuse anything else. Shared by every
/// emitted script, asserted before any action.
pub(crate) const REF_PAIR_ASSERT: &str = r#"# --- reference pair assertion (ADR-0003 §2) ---
# Evidence is only valid against the stamped pair; refuse anything else.
mc="$(restool -m 2>/dev/null || true)"
case "$mc" in *10.39.0*) ;; *) echo "refusing: MC firmware is not 10.39.0: $mc" >&2; exit 1 ;; esac
kernel="$(uname -r)"
case "$kernel" in 6.6.52*) ;; *) echo "refusing: kernel is not 6.6.52: $kernel" >&2; exit 1 ;; esac
"#;

/// The pre-state capture a recovery-verification suite takes before any
/// mutation (mbt-harness spec, "Recovery check runs first"): the state
/// the reboot must restore. `generate-dpl` is a read-only query walk of
/// live MC state (the same probe the reference capture uses); its output
/// stays in the results directory — operator material, never committed.
const PRE_STATE_CAPTURE: &str = r#"
# --- pre-state capture (recovery check runs first) ---
# Take this suite from a fresh boot with no MC-mutating services
# started: the pre-state is the recovery-diff reference, so it must
# itself be the boot state.
restool dprc list                > "$RESULTS/pre-dprc-list.txt"
restool dprc show dprc.1         > "$RESULTS/pre-dprc1-show.txt"
restool dprc generate-dpl dprc.1 > "$RESULTS/pre-dpl.dts"
"#;

/// The no-teardown footer of a recovery-verification suite: the reboot
/// is the teardown (ADR-0003 §7) — destroying the scratch set here
/// would leave the reboot nothing to erase and the diff vacuous.
fn recovery_footer(id: &str) -> String {
    format!(
        "\n# --- no teardown: the reboot is the teardown (ADR-0003 \u{a7}7) ---\n\
         # The scratch set above is deliberately left in place. Now:\n\
         #   1. reboot the board\n\
         #   2. run {id}-postboot.sh with the same results directory\n\
         save_dmesg\n\
         echo \"suite {id} mutations complete - scratch set left in place; reboot now\"\n"
    )
}

/// The post-boot companion of a recovery-verification suite: re-capture
/// the same views after the operator's reboot and diff against the
/// pre-state capture. A clean diff is what marks the recovery guarantee
/// verified (the operator then commits the marker file); any difference
/// stops the board program (design D7; ADR-0005 step 1).
fn postboot_script(id: &str, absence: bool) -> String {
    let ref_pair = REF_PAIR_ASSERT;
    // A reboot-persistence suite additionally asserts every object the
    // pre-half created is gone after the reboot: the recovery guarantee
    // (ADR-0003 §7) erases every runtime object not in the DPL, so
    // `restool <fam> info` on each must say it does not exist. The family
    // is the created.txt model key's prefix (`dpdmai_0` → `dpdmai`).
    let absence_block = if absence {
        "\n# --- created-object persistence check (reboot-persistence) ---\n\
         if [ -r \"$RESULTS/created.txt\" ]; then\n  \
         while read -r model board _; do\n    \
         [ -n \"$board\" ] || continue\n    \
         fam=\"${model%%_*}\"\n    \
         if restool \"$fam\" info \"$board\" > /dev/null 2>&1; then\n      \
         echo \"FAIL persistence: $board ($fam) survived the reboot\" >&2; status=1\n    \
         else\n      \
         echo \"PASS persistence: $board ($fam) absent after reboot (does not exist)\"\n    \
         fi\n  \
         done < \"$RESULTS/created.txt\"\nfi\n"
    } else {
        ""
    };
    let clean_msg = if absence {
        "reboot-persistence diff clean: the reboot restored the pre-mutation state"
    } else {
        "recovery diff clean: the reboot restored the pre-mutation state\"\n  \
         echo \"guarantee verified - commit models/board/RECOVERY-VERIFIED to unblock mutating suites"
    };
    format!(
        r#"#!/bin/sh
# suite: {id} post-boot diff
# Run AFTER the reboot that follows {id}.sh, with the same results
# directory. Diffs post-boot state against the pre-mutation capture: the
# reboot must have erased the scratch set and restored the DPL boot
# state. Whether the change-#1 DPL baseline capture also matches
# pre-dpl.dts settles the design's open question on the diff reference;
# if that capture is at hand, compare it too.
set -u
RESULTS="${{1:?usage: $0 <results-dir>}}"
[ -r "$RESULTS/pre-dpl.dts" ] || {{ echo "refusing: no pre-state capture in $RESULTS" >&2; exit 1; }}

{ref_pair}
restool dprc list                > "$RESULTS/post-dprc-list.txt"
restool dprc show dprc.1         > "$RESULTS/post-dprc1-show.txt"
restool dprc generate-dpl dprc.1 > "$RESULTS/post-dpl.dts"

status=0
diff -u "$RESULTS/pre-dpl.dts" "$RESULTS/post-dpl.dts"               > "$RESULTS/recovery-diff.txt" || status=1
diff -u "$RESULTS/pre-dprc-list.txt" "$RESULTS/post-dprc-list.txt"  >> "$RESULTS/recovery-diff.txt" || status=1
diff -u "$RESULTS/pre-dprc1-show.txt" "$RESULTS/post-dprc1-show.txt" >> "$RESULTS/recovery-diff.txt" || status=1
{absence_block}if [ "$status" = 0 ]; then
  echo "{clean_msg}"
else
  echo "RECOVERY DIFF NOT CLEAN - board program stops here (design D7); see $RESULTS/recovery-diff.txt" >&2
fi
exit "$status"
"#
    )
}

/// Validates that a recovery-verification trace mutates only what it
/// creates: containers may be created anywhere, objects only inside
/// created containers, and every other driven action may reference
/// created objects only (the scratch set the reboot must erase).
fn check_scratch_only(trace: &MbtTrace) -> Result<(), String> {
    let mut created: Vec<ObjRef> = Vec::new();
    let mut pre = trace.init.clone();
    for (i, step) in trace.steps.iter().enumerate() {
        match &step.action {
            ModelAction::CreateContainer { .. } | ModelAction::CreateObject { .. } => {
                if let ModelAction::CreateObject { container, .. } = &step.action
                    && !created.contains(container)
                {
                    return Err(format!(
                        "step {i}: recovery verification creates an object in {container}, outside the scratch set"
                    ));
                }
                if let Some(c) = crate::board::adapter::created_object(&pre, &step.post) {
                    created.push(c);
                }
            }
            other => {
                // Awaited steps mutate nothing from userspace.
                let is_driven = !matches!(
                    other,
                    ModelAction::KernelBind { .. }
                        | ModelAction::ChildIrqRefresh { .. }
                        | ModelAction::Allocate { .. }
                        | ModelAction::Free { .. }
                        | ModelAction::Enable { .. }
                        | ModelAction::Disable { .. }
                        | ModelAction::LinkChange { .. }
                );
                if is_driven
                    && let Some(outside) = other.refs().iter().find(|r| !created.contains(r))
                {
                    return Err(format!(
                        "step {i}: recovery verification mutates {outside}, outside the scratch set it created"
                    ));
                }
            }
        }
        pre = step.post.clone();
    }
    Ok(())
}

/// Validates a reboot-persistence trace: it may create objects and
/// containers anywhere — the reboot erases every runtime object, the root
/// included, so a bare root create is exactly the resident whose
/// persistence is under test — but it must not mutate a pre-existing boot
/// object. No teardown runs (the reboot is the teardown), so a stray
/// mutation of a boot object would outlive the pre-half with nothing to
/// undo it. This is `check_scratch_only` minus the created-container
/// restriction (a root create is the point here, not a violation).
fn check_reboot_persistence(trace: &MbtTrace) -> Result<(), String> {
    let mut created: Vec<ObjRef> = Vec::new();
    let mut pre = trace.init.clone();
    for (i, step) in trace.steps.iter().enumerate() {
        match &step.action {
            ModelAction::CreateContainer { .. } | ModelAction::CreateObject { .. } => {
                if let Some(c) = crate::board::adapter::created_object(&pre, &step.post) {
                    created.push(c);
                }
            }
            other => {
                let is_driven = !matches!(
                    other,
                    ModelAction::KernelBind { .. }
                        | ModelAction::ChildIrqRefresh { .. }
                        | ModelAction::Allocate { .. }
                        | ModelAction::Free { .. }
                        | ModelAction::Enable { .. }
                        | ModelAction::Disable { .. }
                        | ModelAction::LinkChange { .. }
                );
                if is_driven
                    && let Some(outside) = other.refs().iter().find(|r| !created.contains(r))
                {
                    return Err(format!(
                        "step {i}: reboot-persistence suite mutates {outside}, which it did not create"
                    ));
                }
            }
        }
        pre = step.post.clone();
    }
    Ok(())
}

/// How a script carries its shared plumbing (bead dpaa2-controlplane-bhd).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Shape {
    /// Every helper and teardown scaffold inlined: the shape suites had
    /// before the harness library, kept so its equality to the split shape
    /// spliced with the library stays provable.
    Inline,
    /// The helpers sourced from `models/board/harness-lib.sh`, teardown as
    /// one data line per created object.
    Split,
}

/// Generates one suite from a model trace. The script sources the shared
/// harness library (`models/board/harness-lib.sh`; bead
/// dpaa2-controlplane-bhd) and carries only the suite's own lines.
///
/// # Errors
///
/// Refuses (with the reason named) on a safety-envelope violation in
/// the trace or in a suite hook's text, on a hook asked of a
/// recovery-verification suite, on a mutating suite while the recovery
/// guarantee is unverified, on a recovery-verification trace that
/// mutates outside its scratch set, and on traces the adapter cannot
/// map (e.g. actions in containers restool cannot reach).
pub fn generate(
    spec: &SuiteSpec,
    trace: &MbtTrace,
    recovery: RecoveryGuarantee,
) -> Result<Suite, String> {
    generate_shaped(spec, trace, recovery, Shape::Split)
}

/// [`generate`] in the pre-library inline shape: the reference the
/// reconstruction-equality test splices the library back against
/// (bead dpaa2-controlplane-bhd). Not for emitting suites.
///
/// # Errors
///
/// As [`generate`].
#[doc(hidden)]
pub fn generate_inline(
    spec: &SuiteSpec,
    trace: &MbtTrace,
    recovery: RecoveryGuarantee,
) -> Result<Suite, String> {
    generate_shaped(spec, trace, recovery, Shape::Inline)
}

#[allow(clippy::too_many_lines)] // one linear emission walk, by design
fn generate_shaped(
    spec: &SuiteSpec,
    trace: &MbtTrace,
    recovery: RecoveryGuarantee,
    shape: Shape,
) -> Result<Suite, String> {
    safety::check_trace(spec.run, trace).map_err(|v| v.to_string())?;
    for (&idx, name) in &spec.expected_refusals {
        if crate::board::mcstatus::by_name(name).is_none() {
            return Err(format!(
                "expected refusal {name:?} is not an MC status name"
            ));
        }
        if idx >= trace.steps.len() {
            return Err(format!(
                "expected refusal on step {idx}, past the trace's {} steps",
                trace.steps.len()
            ));
        }
    }
    if spec.kind != SuiteKind::Standard && spec.hook.is_some() {
        return Err(
            "refusing: a recovery or reboot-persistence suite takes no hook — the reboot is \
             its teardown, so hook steps would land in the post-boot diff as state nothing \
             explains"
                .to_owned(),
        );
    }
    // A boot object's restore depends on run-time facts (did the destroy apply, did
    // the trace recreate it) no render-time trap can know; livediff's records-based
    // teardown carries it instead.
    if let Some(i) = trace.steps.iter().position(
        |s| matches!(&s.action, ModelAction::Destroy { obj } if trace.init.objs.contains_key(obj)),
    ) {
        return Err(format!(
            "step {i}: a boot-object destroy has no batch trap rendering; drive it through livediff"
        ));
    }
    // The hook is board-touching text like any step, so it is screened
    // before it can be sourced.
    if let Some(ref hook) = spec.hook {
        safety::check_text(spec.run, &hook.contents)
            .map_err(|v| format!("suite hook {}: {v}", hook.path))?;
    }

    let mutating = trace.steps.iter().any(|s| {
        !matches!(
            drive(&s.action, &MachineView::default(), &Binding::default()),
            Ok(Drive::Await(_))
        )
    });
    match (spec.kind, recovery) {
        (SuiteKind::Standard | SuiteKind::RebootPersistence, RecoveryGuarantee::Unverified)
            if mutating =>
        {
            return Err(
                "refusing to emit a mutating suite: the recovery guarantee (ADR-0003 §7) is \
                 unverified — run the recovery-verification suite first"
                    .to_owned(),
            );
        }
        (SuiteKind::RecoveryVerification, _) => check_scratch_only(trace)?,
        (SuiteKind::RebootPersistence, _) => check_reboot_persistence(trace)?,
        _ => {}
    }

    // Two bindings over one walk: symbolic names render the script
    // (created objects are shell variables until the board names them);
    // model-space names render the plan's probes for offline dispatch.
    let mut sym = Binding::seed(&trace.init);
    let mut model_names = Binding::seed(&trace.init);
    let mut pre = trace.init.clone();
    let mut body = String::new();
    // The pool baseline is taken once before step 0 (ADR-0011 instrument);
    // each step then captures its own post-state pool below.
    if spec.pool_record {
        body.push_str(
            "\n# --- pool baseline (--pool-record, ADR-0011) ---\npool_capture pool-baseline.txt\n",
        );
    }
    // (model id, shell var, parent's rendered name) per created object;
    // the parent is needed for the trap's best-effort unplug.
    let mut teardown: Vec<(ObjRef, String, Option<String>)> = Vec::new();
    // Boot edges the suite tears down: both ends were there at boot, so
    // nothing this run destroys will restore them and the trap must.
    let mut severed: Vec<(
        crate::board::adapter::EndpointRef,
        crate::board::adapter::EndpointRef,
    )> = Vec::new();
    let mut steps = Vec::new();
    // Steps issuing at least one MC command the kernel gates on
    // CAP_NET_ADMIN; drives the suite header's operator note.
    let mut cap_steps = 0usize;

    for (i, step) in trace.steps.iter().enumerate() {
        let title = format!("{:?}", step.action);
        // A stitched multi-face suite opens each face with a banner (cross-dprc-links task 6.1).
        let face = spec.face_markers.get(&i).cloned();
        if let Some(label) = &face {
            let _ = write!(body, "\n# ===== face: {label} =====\n");
        }
        let _ = write!(body, "\n# step {i}: {title}\n");

        if let ModelAction::DisconnectEdge { e } = &step.action
            && let Some(peer) = pre.peer_of(e.obj)
            && trace.init.objs.contains_key(&e.obj)
            && trace.init.objs.contains_key(&peer.obj)
        {
            severed.push((*e, peer));
        }

        let created = crate::board::adapter::created_object(&pre, &step.post);
        let d = drive_with(&step.action, &pre, &sym, &spec.create_args)
            .map_err(|e| format!("step {i}: {e}"))?;
        if let Drive::Cmds(cmds) = &d
            && cmds.iter().any(|c| {
                matches!(c, Cmd::Restool(argv)
                    if crate::board::ioctlpolicy::verb_key(argv)
                        .is_some_and(|k| crate::board::ioctlpolicy::verb_needs_cap_net_admin(&k)))
            })
        {
            cap_steps += 1;
        }
        let driven = match &d {
            Drive::Await(why) => {
                let _ = writeln!(body, "# awaited: {why}");
                match operator_instruction(&step.action, &step.post, &sym)
                    .map_err(|e| format!("step {i}: {e}"))?
                {
                    // The instruction is double-quoted so a created
                    // object's runtime name expands into it.
                    Some(what) => {
                        let _ = writeln!(body, "printf '>> operator action: %s\\n' \"{what}\"");
                        let _ = writeln!(body, "printf '   press enter when done: '");
                        let _ = writeln!(body, "read -r _ack");
                    }
                    // Give the kernel a moment before probing its work.
                    None => match &step.action {
                        ModelAction::KernelBind { obj } => {
                            let name = sym.name(*obj).map_err(|e| format!("step {i}: {e}"))?;
                            let _ = writeln!(
                                body,
                                "bind_settle /sys/bus/fsl-mc/devices/{name}/driver {name}"
                            );
                        }
                        _ => {
                            let _ = writeln!(body, "sleep 1");
                        }
                    },
                }
                false
            }
            Drive::Cmds(cmds) => {
                if let (Some(c), Some(Cmd::Restool(argv))) = (created, cmds.first()) {
                    let var = shell_var(c);
                    let _ = writeln!(
                        body,
                        "{var}=\"$(run_create {i} restool {})\"",
                        argv.join(" ")
                    );
                    let _ = writeln!(
                        body,
                        "echo \"{} ${{{var}}}\" >> \"$RESULTS/created.txt\"",
                        model_key(c)
                    );
                    let parent = match step.post.objs.get(&c).and_then(|o| o.parent) {
                        Some(p) => Some(
                            sym.name(p)
                                .map_err(|e| format!("step {i}: {e}"))?
                                .to_owned(),
                        ),
                        None => None,
                    };
                    sym.bind_symbolic(c, format!("${{{var}}}"));
                    model_names.bind_symbolic(c, c.to_string());
                    teardown.push((c, var, parent));
                    for extra in &cmds[1..] {
                        let _ = writeln!(body, "{}", cmd_line(i, extra));
                    }
                } else {
                    for cmd in cmds {
                        let _ = writeln!(body, "{}", cmd_line(i, cmd));
                    }
                }
                true
            }
        };

        let expected =
            expect(&step.action, &pre, &step.post).map_err(|e| format!("step {i}: {e}"))?;
        // A step the board is expected to refuse drops its post-state
        // expectation — refused, the model's post-state is wrong — but
        // keeps its probes below as read-back evidence.
        let refusal = spec.expected_refusals.get(&i).cloned();
        let expected = if refusal.is_some() { None } else { expected };
        if let Some(name) = &refusal {
            let _ = writeln!(body, "# expect: refused with {name}");
        } else if let Some(ref e) = expected {
            let _ = writeln!(body, "{}", expect_comment(e));
        }
        // A recorded, operator-diffed observation (cross-dprc-links design D4): never judged.
        let note = spec.step_notes.get(&i).cloned();
        if let Some(text) = &note {
            let _ = writeln!(body, "# record (operator-diffed, not judged): {text}");
        }
        let sym_probes =
            readback(&step.action, &pre, &step.post, &sym).map_err(|e| format!("step {i}: {e}"))?;
        for (m, probe) in sym_probes.iter().enumerate() {
            match probe {
                Probe::Restool(argv) | Probe::RestoolIface { argv, .. } => {
                    let _ = writeln!(body, "probe {i} {m} restool {}", argv.join(" "));
                }
                Probe::SysfsRead { path } => {
                    let _ = writeln!(body, "probe_link {i} {m} {path}");
                }
            }
        }
        // The step's post-state pool reading (ADR-0011 instrument), after
        // the read-back probes; the diff pairs it against the prior step's.
        if spec.pool_record {
            let _ = writeln!(body, "pool_capture step-{i}-pool.txt");
        }
        let plan_probes = readback(&step.action, &pre, &step.post, &model_names)
            .map_err(|e| format!("step {i}: {e}"))?;

        steps.push(PlanStep {
            index: i,
            title,
            driven,
            probes: plan_probes,
            created,
            expected,
            refusal,
            face,
            note,
            reference: None,
        });
        pre = step.post.clone();
    }

    // Banked-witness references (cross-dprc-links design D10): cited, not run — a
    // comment block in the script and a command-less step in the plan.
    if !spec.references.is_empty() {
        let _ = write!(body, "\n# ----- banked witnesses (cited, not run) -----\n");
        for (r, reference) in spec.references.iter().enumerate() {
            let index = trace.steps.len() + r;
            let _ = writeln!(
                body,
                "# reference {index}: {} — {}",
                reference.title, reference.cites
            );
            steps.push(PlanStep {
                index,
                title: reference.title.clone(),
                driven: false,
                probes: Vec::new(),
                created: None,
                expected: None,
                refusal: None,
                face: None,
                note: None,
                reference: Some(reference.cites.clone()),
            });
        }
    }

    // The recovery-verification suite keeps its scratch set: the reboot
    // is the teardown, and the pre-state capture is the diff reference.
    // Every other suite tears down unconditionally (ADR-0003 §6):
    // destroy everything this run created, newest first, best-effort —
    // pass, fail, or abort alike.
    let (capture, trap, footer, postboot) = if matches!(
        spec.kind,
        SuiteKind::RecoveryVerification | SuiteKind::RebootPersistence
    ) {
        (
            PRE_STATE_CAPTURE.to_owned(),
            String::new(),
            recovery_footer(&spec.id),
            Some(postboot_script(
                &spec.id,
                spec.kind == SuiteKind::RebootPersistence,
            )),
        )
    } else {
        // Teardown stderr is evidence, not noise: a refused unplug is
        // exactly how a leaked object goes unnoticed, so it lands in a
        // log instead of /dev/null. stdout stays on the console.
        let log = "2>>\"$RESULTS/teardown.log\"";
        let root = sym
            .name(crate::board::adapter::ROOT_DPRC)
            .ok()
            .map(str::to_owned);
        let mut trap =
            String::from("\n# --- unconditional teardown (ADR-0003 §6) ---\nteardown() {\n");
        for (obj, var, parent) in teardown.iter().rev() {
            // `:-` defaults keep the trap alive under `set -u` when the
            // run aborted before this object was ever created. Non-dprc
            // objects are unplugged first, best-effort: a root-container
            // object still holding a kernel driver refuses destroy, and
            // the unplug is what triggers its unbind.
            let unplug_in = parent
                .as_ref()
                .filter(|_| obj.fam != crate::board::adapter::Family::Dprc);
            // A root-container object may be driver-bound by teardown
            // time — after `dprc sync` the kernel's fsl_mc_allocator
            // claims free pool companions — and restool refuses
            // `--plugged=0` on anything holding a driver. Unbind it
            // first if it is bound; child-container objects never are
            // (DPRC-I6), so they skip this.
            let unbind = unplug_in.is_some_and(|p| root.as_deref() == Some(p.as_str()));
            // A dpni the trace both connected to a dpmac and kernel-bound
            // must have its edge severed *before* the unbind (ADR-0008 §8):
            // an unbind-then-destroy leaves the standalone MAC driver's
            // deferred re-attach with the edge still there, and the port
            // stays driverless until a reboot. A disconnect while still
            // bound runs the re-attach with the edge gone, and the
            // standalone driver binds at once.
            let sever = (unbind
                && obj.fam == crate::board::adapter::Family::Dpni
                && pre
                    .objs
                    .get(obj)
                    .is_some_and(|o| o.bind == crate::board::adapter::BindView::Kernel)
                && pre
                    .peer_of(*obj)
                    .is_some_and(|p| p.obj.fam == crate::board::adapter::Family::Dpmac))
            .then_some(root.as_ref())
            .flatten();
            if shape == Shape::Split {
                // One data line per created object; `teardown_obj` in the
                // harness library runs the ladder above (bead
                // dpaa2-controlplane-bhd).
                let unset_safe = |container: &str| {
                    container
                        .strip_suffix('}')
                        .map_or_else(|| container.to_owned(), |c| format!("{c}:-}}"))
                };
                let _ = writeln!(
                    trap,
                    "  teardown_obj {} \"${{{var}:-}}\" \"{}\" {} {}",
                    obj.fam.as_str(),
                    unplug_in.map_or_else(|| "-".to_owned(), |p| unset_safe(p)),
                    u8::from(unbind),
                    sever.map_or("-", String::as_str),
                );
                continue;
            }
            if let Some(root) = sever {
                let _ = writeln!(
                    trap,
                    "  # sever the dpmac edge before unbinding (ADR-0008 §8)\n  [ -n \"${{{var}:-}}\" ] && echo '+ restool dprc disconnect {root} --endpoint=\"${{{var}}}\"' >> \"$RESULTS/teardown.log\" && restool dprc disconnect {root} --endpoint=\"${{{var}}}\" {log} || true"
                );
            }
            if unbind {
                let dev = format!("/sys/bus/fsl-mc/devices/${{{var}}}");
                let _ = writeln!(
                    trap,
                    "  [ -n \"${{{var}:-}}\" ] && [ -e \"{dev}/driver\" ] && echo '+ echo \"${{{var}}}\" > \"{dev}/driver/unbind\"' >> \"$RESULTS/teardown.log\" && echo \"${{{var}}}\" > \"{dev}/driver/unbind\" {log} || true"
                );
            }
            if let Some(parent) = unplug_in {
                let _ = writeln!(
                    trap,
                    "  [ -n \"${{{var}:-}}\" ] && echo '+ restool dprc assign {parent} --object=\"${{{var}}}\" --plugged=0' >> \"$RESULTS/teardown.log\" && restool dprc assign {parent} --object=\"${{{var}}}\" --plugged=0 {log} || true"
                );
            }
            // The trap renders its own destroys rather than going
            // through `drive`, so restool's dpdbg exception lands here
            // too: `dpdbg destroy` names no object (restool destroys id
            // 0 by definition and rejects an argument). The guard still
            // keys off the create having happened.
            let target = if obj.fam == crate::board::adapter::Family::Dpdbg {
                String::new()
            } else {
                format!(" \"${{{var}}}\"")
            };
            let _ = writeln!(
                trap,
                "  [ -n \"${{{var}:-}}\" ] && echo '+ restool {0} destroy{target}' >> \"$RESULTS/teardown.log\" && restool {0} destroy{target} {log} || true",
                obj.fam.as_str()
            );
            // Settle after every destroy, and only after a destroy. A
            // destroy is what makes the firmware raise an object event,
            // and the bus answers that by re-walking the container in
            // its interrupt thread. A second destroy arriving mid-walk
            // makes the walk read a stale descriptor and silently detach
            // an unrelated resident's driver (ADR-0008 §4) — observed on
            // the board, three bystanders at once. Waiting lets each
            // walk finish over a container nobody is still changing.
            trap.push_str("  sleep 2\n");
        }
        // Last, once the scratch objects that took the port are gone:
        // put the boot wiring back. A severed reference-environment edge
        // outlives the run otherwise, and the next boot is not a
        // teardown the suite is allowed to assume.
        for (a, b) in &severed {
            let (Some(root), Ok(a), Ok(b)) = (root.as_ref(), sym.endpoint(*a), sym.endpoint(*b))
            else {
                return Err("cannot restore a severed boot edge: unresolved endpoint".to_owned());
            };
            if shape == Shape::Split {
                let _ = writeln!(trap, "  teardown_reconnect {root} {a} {b}");
                continue;
            }
            let _ = writeln!(
                trap,
                "  # restore boot wiring severed by this suite (reference-environment edge)\n  \
                 echo '+ restool dprc connect {root} --endpoint1={a} --endpoint2={b}' >> \"$RESULTS/teardown.log\"\n  \
                 restool dprc connect {root} --endpoint1={a} --endpoint2={b} {log}\n  sleep 2"
            );
        }
        // The rescans the destroys and the severed-edge restore trigger
        // are the window's point, so the kernel log is saved last.
        trap.push_str("  save_dmesg\n}\ntrap teardown EXIT\n");
        let footer = format!("\necho \"suite {} complete\"\n", spec.id);
        (String::new(), trap, footer, None)
    };

    let hook = spec.hook.as_ref().map_or_else(String::new, hook_block);
    let preamble = match shape {
        Shape::Inline => preamble(spec, cap_steps),
        Shape::Split => split_preamble(&preamble(spec, cap_steps))?,
    };
    let script = format!("{preamble}{capture}{trap}{body}{hook}{footer}");
    safety::check_text(spec.run, &script).map_err(|v| v.to_string())?;
    if let Some(ref p) = postboot {
        safety::check_text(spec.run, p).map_err(|v| v.to_string())?;
    }

    Ok(Suite {
        script,
        postboot,
        plan: SuitePlan {
            id: spec.id.clone(),
            class: spec.run.class.to_string(),
            flagged: spec.run.flagged,
            trace_file: spec.trace_file.clone(),
            steps,
            hook: spec.hook.as_ref().map(|h| h.path.clone()),
            create_args: spec.create_args.clone(),
            pool_record: spec.pool_record,
        },
    })
}

/// One step's offline-diff outcome.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StepReport {
    /// Step index.
    pub index: usize,
    /// Human-readable action description.
    pub title: String,
    /// The judgement, or `None` for steps with nothing to observe.
    pub verdict: Option<crate::board::adapter::StepVerdict>,
    /// What the read-back probes observed, when the step had an
    /// expectation to observe against (task 6.2's verdict builder reads
    /// it from here rather than re-running [`crate::board::adapter::observe`]).
    pub observed: Option<crate::board::adapter::Observed>,
}

/// Judges a refusal step from its result files: it passes iff every
/// recorded exit was nonzero (the command was refused) and
/// `step-N-err.txt` carries an MC status whose name is the one the step
/// declared. The verdict is built directly — a refused step has no
/// post-state to read back — with exit kept as auxiliary evidence.
fn refusal_report(
    step: &PlanStep,
    name: &str,
    read: &impl Fn(&str) -> Option<String>,
) -> StepReport {
    let exit_text = read(&format!("step-{}-exit.txt", step.index)).unwrap_or_default();
    let codes: Vec<i32> = exit_text
        .lines()
        .filter_map(|l| l.trim().parse::<i32>().ok())
        .collect();
    let all_nonzero = !codes.is_empty() && codes.iter().all(|c| *c != 0);
    let exit_ok = exit_text
        .lines()
        .all(|l| l.trim() == "0" || l.trim().is_empty());
    let err_text = read(&format!("step-{}-err.txt", step.index)).unwrap_or_default();
    let status = crate::board::verdict::mc_status(&err_text);
    let name_matches = status.as_deref().map(crate::board::driver::status_name) == Some(name);

    let mut mismatches = Vec::new();
    if !all_nonzero {
        mismatches.push(format!(
            "expected the command to be refused (nonzero exit), exits were {codes:?}"
        ));
    }
    if !name_matches {
        let found = status.as_deref().unwrap_or("no MC status in output");
        mismatches.push(format!("expected refusal {name:?}, found {found:?}"));
    }
    StepReport {
        index: step.index,
        title: step.title.clone(),
        verdict: Some(crate::board::adapter::StepVerdict {
            pass: mismatches.is_empty(),
            mismatches,
            exit: crate::board::adapter::ExitEvidence { ok: exit_ok },
        }),
        observed: None,
    }
}

/// Diffs a suite's result files against its plan. `read` maps a result
/// file name (e.g. `step-3-probe-0.txt`, `created.txt`) to its content,
/// or `None` when the file does not exist.
///
/// A `created.txt` line that is not a binding (a refused create's refusal
/// text) records no binding; the step's own read-back judges it
/// ([`crate::board::verdict::parse_created`]).
///
/// # Errors
///
/// Fails on an expectation whose object cannot be resolved — result files
/// from a different suite or a truncated run.
pub fn diff(
    plan: &SuitePlan,
    read: impl Fn(&str) -> Option<String>,
) -> Result<Vec<StepReport>, String> {
    // Board names of created objects, recorded by the run.
    let mut names = Binding::default();
    if let Some(created) = read("created.txt") {
        for (model, board) in crate::board::verdict::parse_created(&created) {
            // Model ids appear in scripts in their model-space spelling
            // (`dpni_0`, [`model_key`]); family names carry no underscore,
            // so the first one is the separator. `parse_created` already
            // enforced the `<fam>_<n>` shape, so the parse cannot fail.
            names.bind_symbolic(model.replacen('_', ".", 1).parse::<ObjRef>()?, &board);
        }
    }

    let mut reports = Vec::new();
    for step in &plan.steps {
        if let Some(name) = &step.refusal {
            reports.push(refusal_report(step, name, &read));
            continue;
        }
        let Some(ref expected) = step.expected else {
            reports.push(StepReport {
                index: step.index,
                title: step.title.clone(),
                verdict: None,
                observed: None,
            });
            continue;
        };
        // Boot-born objects keep their literal names; anything else must
        // have been recorded by its create step.
        let resolve = |o: ObjRef| -> String {
            names
                .name(o)
                .map_or_else(|_| o.to_string(), ToOwned::to_owned)
        };
        let object_name = resolve(expected.object);
        if let Some(Some(peer)) = expected.endpoint {
            let n = resolve(peer.obj);
            names.bind_symbolic(peer.obj, n);
        }
        names.bind_symbolic(expected.object, object_name.clone());

        let outputs: Vec<String> = (0..step.probes.len())
            .map(|m| read(&format!("step-{}-probe-{m}.txt", step.index)).unwrap_or_default())
            .collect();
        let observed = crate::board::adapter::observe(&step.probes, &outputs, &object_name)?;
        // Exit codes are auxiliary; a step that recorded none (awaited)
        // reports ok.
        let exit_ok = read(&format!("step-{}-exit.txt", step.index))
            .is_none_or(|s| s.lines().all(|l| l.trim() == "0" || l.trim().is_empty()));
        let verdict = crate::board::adapter::judge(
            expected,
            &observed,
            &names,
            crate::board::adapter::ExitEvidence { ok: exit_ok },
        )?;
        reports.push(StepReport {
            index: step.index,
            title: step.title.clone(),
            verdict: Some(verdict),
            observed: Some(observed),
        });
    }
    Ok(reports)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::board::adapter::{BindView, Family, MbtStep, ObjView};
    use crate::board::safety::TrafficClass;

    const LIFECYCLE: RunClass = RunClass {
        class: TrafficClass::ObjectLifecycleOnly,
        flagged: false,
    };

    fn spec(kind: SuiteKind) -> SuiteSpec {
        SuiteSpec {
            id: "V-TEST-1".to_owned(),
            run: LIFECYCLE,
            kind,
            trace_file: "test.itf.json".to_owned(),
            hook: None,
            create_args: CreateArgs::default(),
            expected_refusals: BTreeMap::new(),
            pool_record: false,
            face_markers: BTreeMap::new(),
            step_notes: BTreeMap::new(),
            references: Vec::new(),
        }
    }

    fn dprc(num: u32) -> ObjRef {
        ObjRef {
            fam: Family::Dprc,
            num,
        }
    }

    fn dpbp(num: u32) -> ObjRef {
        ObjRef {
            fam: Family::Dpbp,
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

    /// init: dprc.1. Steps: create dprc.100 in dprc.1, create dpbp.101
    /// inside it, plug dpbp.101, destroy dpbp.101.
    fn scratch_trace() -> MbtTrace {
        let mut init = MachineView::default();
        init.objs.insert(dprc(1), obj(None, true));
        let mut s1 = init.clone();
        s1.objs.insert(dprc(100), obj(Some(dprc(1)), false));
        let mut s2 = s1.clone();
        s2.objs.insert(dpbp(101), obj(Some(dprc(100)), false));
        let mut s3 = s2.clone();
        s3.objs.get_mut(&dpbp(101)).unwrap().plugged = true;
        let mut s4 = s3.clone();
        s4.objs.remove(&dpbp(101));
        MbtTrace {
            init,
            steps: vec![
                MbtStep {
                    action: ModelAction::CreateContainer { parent: dprc(1) },
                    post: s1,
                },
                MbtStep {
                    action: ModelAction::CreateObject {
                        fam: Family::Dpbp,
                        container: dprc(100),
                    },
                    post: s2,
                },
                MbtStep {
                    action: ModelAction::Plug { obj: dpbp(101) },
                    post: s3,
                },
                MbtStep {
                    action: ModelAction::Destroy { obj: dpbp(101) },
                    post: s4,
                },
            ],
        }
    }

    #[test]
    fn mutating_suites_are_gated_on_the_recovery_guarantee() {
        let err = generate(
            &spec(SuiteKind::Standard),
            &scratch_trace(),
            RecoveryGuarantee::Unverified,
        )
        .unwrap_err();
        assert!(err.contains("recovery guarantee"), "{err}");

        // Verified: the same suite generates.
        assert!(
            generate(
                &spec(SuiteKind::Standard),
                &scratch_trace(),
                RecoveryGuarantee::Verified
            )
            .is_ok()
        );
        // The recovery-verification suite itself passes the gate — it is
        // scratch-only by construction here.
        assert!(
            generate(
                &spec(SuiteKind::RecoveryVerification),
                &scratch_trace(),
                RecoveryGuarantee::Unverified
            )
            .is_ok()
        );
    }

    #[test]
    fn recovery_verification_must_stay_inside_its_scratch_set() {
        // Plugging a boot-born object is outside the scratch set.
        let mut init = MachineView::default();
        init.objs.insert(dprc(1), obj(None, true));
        init.objs.insert(dpbp(0), obj(Some(dprc(1)), false));
        let mut post = init.clone();
        post.objs.get_mut(&dpbp(0)).unwrap().plugged = true;
        let trace = MbtTrace {
            init,
            steps: vec![MbtStep {
                action: ModelAction::Plug { obj: dpbp(0) },
                post,
            }],
        };
        let err = generate(
            &spec(SuiteKind::RecoveryVerification),
            &trace,
            RecoveryGuarantee::Unverified,
        )
        .unwrap_err();
        assert!(err.contains("outside the scratch set"), "{err}");
    }

    #[test]
    fn teardown_destroys_a_dpdbg_without_naming_it() {
        // The trap renders its own destroys rather than going through
        // `drive`, so restool's dpdbg law — no object name, ever — has
        // to hold here too or the teardown leaks the object.
        let dpdbg = ObjRef {
            fam: Family::Dpdbg,
            num: 0,
        };
        let mut init = MachineView::default();
        init.objs.insert(dprc(1), obj(None, true));
        let mut post = init.clone();
        post.objs.insert(dpdbg, obj(Some(dprc(1)), false));
        let trace = MbtTrace {
            init,
            steps: vec![MbtStep {
                action: ModelAction::CreateObject {
                    fam: Family::Dpdbg,
                    container: dprc(1),
                },
                post,
            }],
        };
        let s = generate_inline(
            &spec(SuiteKind::Standard),
            &trace,
            RecoveryGuarantee::Verified,
        )
        .unwrap()
        .script;

        // Nothing between the verb and the end of the command: no
        // --container, no object name.
        assert!(
            s.contains("run_create 0 restool --script dpdbg create)"),
            "{s}"
        );
        let teardown = s.split("teardown() {").nth(1).unwrap();
        assert!(teardown.contains("restool dpdbg destroy 2>>"), "{teardown}");
        sh_parses(&s);
    }

    /// A root-resident object may be driver-bound when the trap runs, and
    /// restool refuses to unplug anything holding a driver — so teardown
    /// unbinds first, and its stderr is kept rather than discarded.
    #[test]
    fn teardown_unbinds_root_residents_before_unplugging_and_keeps_stderr() {
        let mut init = MachineView::default();
        init.objs.insert(dprc(1), obj(None, true));
        let mut s1 = init.clone();
        s1.objs.insert(dpbp(101), obj(Some(dprc(1)), false));
        let mut s2 = s1.clone();
        s2.objs.get_mut(&dpbp(101)).unwrap().plugged = true;
        let trace = MbtTrace {
            init,
            steps: vec![
                MbtStep {
                    action: ModelAction::CreateObject {
                        fam: Family::Dpbp,
                        container: dprc(1),
                    },
                    post: s1,
                },
                MbtStep {
                    action: ModelAction::Plug { obj: dpbp(101) },
                    post: s2,
                },
            ],
        };
        let s = generate_inline(
            &spec(SuiteKind::Standard),
            &trace,
            RecoveryGuarantee::Verified,
        )
        .unwrap()
        .script;

        let unbind = s.find("/driver/unbind").unwrap();
        let unplug = s.find("--plugged=0").unwrap();
        assert!(unbind < unplug, "unbind must precede the unplug");
        assert!(!s.contains("--plugged=0 2>/dev/null"));
        assert!(s.contains("2>>\"$RESULTS/teardown.log\""));

        // Every destroy is followed by a settle, and nothing else is:
        // the wait exists to keep the bus's own rescan from overlapping
        // the next destroy (ADR-0008 §4).
        let teardown = s.split("teardown() {").nth(1).unwrap();
        let teardown = teardown.split("}\ntrap").next().unwrap();
        let settled: Vec<_> = teardown
            .lines()
            .zip(teardown.lines().skip(1))
            .filter(|(_, next)| next.trim() == "sleep 2")
            .map(|(line, _)| line)
            .collect();
        let destroys: Vec<_> = teardown
            .lines()
            .filter(|l| l.contains(" destroy "))
            .collect();
        assert_ne!(destroys, [] as [&str; 0]);
        assert_eq!(settled, destroys, "settle follows destroys, and only those");
        assert_eq!(teardown.matches("sleep 2").count(), destroys.len());

        sh_parses(&s);
    }

    /// A dpni the trace both connected to a dpmac and kernel-bound must be
    /// disconnected before its sysfs unbind in teardown (ADR-0008 §8): an
    /// unbind-then-destroy leaves the standalone MAC driver's deferred
    /// re-attach with the edge still there, and the port stays driverless.
    #[test]
    fn teardown_severs_a_connected_bound_dpni_before_unbinding() {
        let dpni = ObjRef {
            fam: Family::Dpni,
            num: 101,
        };
        // dpmac.5 is a lifecycle-only port (ADR-0003), so the connect needs
        // no traffic flag.
        let dpmac = ObjRef {
            fam: Family::Dpmac,
            num: 5,
        };
        let ep = |o| crate::board::adapter::EndpointRef { obj: o, port: 0 };

        let mut init = MachineView::default();
        init.objs.insert(dprc(1), obj(None, true));
        init.objs.insert(dpmac, obj(Some(dprc(1)), true));

        // create dpni.101 → connect to dpmac.5 → plug → kernel-bind.
        let mut s1 = init.clone();
        s1.objs.insert(dpni, obj(Some(dprc(1)), false));
        let mut s2 = s1.clone();
        s2.edges.insert((ep(dpni), ep(dpmac)));
        let mut s3 = s2.clone();
        s3.objs.get_mut(&dpni).unwrap().plugged = true;
        let mut s4 = s3.clone();
        s4.objs.get_mut(&dpni).unwrap().bind = BindView::Kernel;

        let trace = MbtTrace {
            init,
            steps: vec![
                MbtStep {
                    action: ModelAction::CreateObject {
                        fam: Family::Dpni,
                        container: dprc(1),
                    },
                    post: s1,
                },
                MbtStep {
                    action: ModelAction::ConnectEdge {
                        a: ep(dpni),
                        b: ep(dpmac),
                    },
                    post: s2,
                },
                MbtStep {
                    action: ModelAction::Plug { obj: dpni },
                    post: s3,
                },
                MbtStep {
                    action: ModelAction::KernelBind { obj: dpni },
                    post: s4,
                },
            ],
        };
        let s = generate_inline(
            &spec(SuiteKind::Standard),
            &trace,
            RecoveryGuarantee::Verified,
        )
        .unwrap()
        .script;

        let teardown = s.split("teardown() {").nth(1).unwrap();
        let disconnect = teardown
            .find("dprc disconnect")
            .expect("teardown disconnects the bound dpni");
        let unbind = teardown.find("/driver/unbind").expect("teardown unbinds");
        let unplug = teardown.find("--plugged=0").expect("teardown unplugs");
        assert!(disconnect < unbind, "disconnect must precede the unbind");
        assert!(unbind < unplug, "unbind must precede the unplug");
        sh_parses(&s);

        // The split shape carries the same ladder as one data line: root
        // parent, unbind on, sever at the root (bead dpaa2-controlplane-bhd).
        let split = generate(
            &spec(SuiteKind::Standard),
            &trace,
            RecoveryGuarantee::Verified,
        )
        .unwrap()
        .script;
        assert!(
            split.contains("  teardown_obj dpni \"${OBJ_dpni_101:-}\" \"dprc.1\" 1 dprc.1\n"),
            "{split}"
        );
        assert!(!split.contains("dprc disconnect"), "{split}");
        sh_parses(&split);
    }

    /// A created dpni with no dpmac peer is not disconnected in teardown —
    /// there is no edge to sever, and naming a non-existent one would fail.
    #[test]
    fn teardown_does_not_disconnect_an_unconnected_dpni() {
        let dpni = ObjRef {
            fam: Family::Dpni,
            num: 101,
        };
        let mut init = MachineView::default();
        init.objs.insert(dprc(1), obj(None, true));
        let mut s1 = init.clone();
        s1.objs.insert(dpni, obj(Some(dprc(1)), false));
        let mut s2 = s1.clone();
        s2.objs.get_mut(&dpni).unwrap().plugged = true;
        let mut s3 = s2.clone();
        s3.objs.get_mut(&dpni).unwrap().bind = BindView::Kernel;
        let trace = MbtTrace {
            init,
            steps: vec![
                MbtStep {
                    action: ModelAction::CreateObject {
                        fam: Family::Dpni,
                        container: dprc(1),
                    },
                    post: s1,
                },
                MbtStep {
                    action: ModelAction::Plug { obj: dpni },
                    post: s2,
                },
                MbtStep {
                    action: ModelAction::KernelBind { obj: dpni },
                    post: s3,
                },
            ],
        };
        let s = generate(
            &spec(SuiteKind::Standard),
            &trace,
            RecoveryGuarantee::Verified,
        )
        .unwrap()
        .script;
        let teardown = s.split("teardown() {").nth(1).unwrap();
        assert!(
            !teardown.contains("dprc disconnect"),
            "no edge to sever: {teardown}"
        );
    }

    /// A kernel bind is deferred until a bus event, so the emitted step
    /// settles-and-kicks (`bind_settle`: `drivers_probe` then the softer
    /// `restool dprc sync`) before the driver read-back, not a bare sleep
    /// (cross-dprc-links task 7.2).
    #[test]
    fn kernel_bind_settles_and_kicks_before_the_read_back() {
        let dpni = ObjRef {
            fam: Family::Dpni,
            num: 101,
        };
        let mut init = MachineView::default();
        init.objs.insert(dprc(1), obj(None, true));
        let mut s1 = init.clone();
        s1.objs.insert(dpni, obj(Some(dprc(1)), false));
        let mut s2 = s1.clone();
        s2.objs.get_mut(&dpni).unwrap().plugged = true;
        let mut s3 = s2.clone();
        s3.objs.get_mut(&dpni).unwrap().bind = BindView::Kernel;
        let trace = MbtTrace {
            init,
            steps: vec![
                MbtStep {
                    action: ModelAction::CreateObject {
                        fam: Family::Dpni,
                        container: dprc(1),
                    },
                    post: s1,
                },
                MbtStep {
                    action: ModelAction::Plug { obj: dpni },
                    post: s2,
                },
                MbtStep {
                    action: ModelAction::KernelBind { obj: dpni },
                    post: s3,
                },
            ],
        };
        let s = generate_inline(
            &spec(SuiteKind::Standard),
            &trace,
            RecoveryGuarantee::Verified,
        )
        .unwrap()
        .script;
        let settle = s
            .find("bind_settle /sys/bus/fsl-mc/devices/${OBJ_dpni_101}/driver ${OBJ_dpni_101}")
            .expect("bind step settles on the object's driver link, named for drivers_probe");
        let probe = s
            .find("probe_link 2 0 /sys/bus/fsl-mc/devices/${OBJ_dpni_101}/driver")
            .expect("bind step reads back the driver link");
        assert!(settle < probe, "settle must precede the read-back probe");
        let drivers_probe = s
            .find("drivers_probe")
            .expect("helper asks the bus to probe");
        let sync = s
            .find("restool dprc sync")
            .expect("helper falls back to a sync kick");
        assert!(
            drivers_probe < sync,
            "the admin-unbind recovery (drivers_probe) must precede the softer dprc sync"
        );
        sh_parses(&s);
    }

    /// A flap prompt must ask for evidence, not an ack: V-LINK-2's
    /// flap-down step was acked and then read the link still up, and a
    /// premature ack is indistinguishable from a real firmware finding.
    /// Both directions name the carrier file under the object's own
    /// netdev *and* the restool read-back, because the MC-visible state
    /// lags the carrier flag; the down direction also says the stimulus
    /// has to be physical. The emitted script still parses as sh — the
    /// prompt is interpolated into a double-quoted printf argument.
    #[test]
    fn link_flap_prompts_demand_a_local_carrier_read() {
        let dpni = ObjRef {
            fam: Family::Dpni,
            num: 2,
        };
        let dpmac = ObjRef {
            fam: Family::Dpmac,
            num: 7,
        };
        let ep = |o| crate::board::adapter::EndpointRef { obj: o, port: 0 };

        let mut init = MachineView::default();
        init.objs.insert(dprc(1), obj(None, true));
        init.objs.insert(dpni, obj(Some(dprc(1)), true));
        init.objs.insert(dpmac, obj(Some(dprc(1)), true));
        init.edges.insert((ep(dpni), ep(dpmac)));
        // One scratch create, so the trap the emitter always writes has a
        // body: a flap-only trace is not a shape any suite has.
        let mut made = init.clone();
        made.objs.insert(dpbp(101), obj(Some(dprc(1)), false));
        let mut up = made.clone();
        up.objs.get_mut(&dpni).unwrap().link_up = true;
        let mut down = up.clone();
        down.objs.get_mut(&dpni).unwrap().link_up = false;

        let mut spec = spec(SuiteKind::Standard);
        spec.run = RunClass {
            class: TrafficClass::LinkSignaling,
            flagged: true,
        };
        let trace = MbtTrace {
            init,
            steps: vec![
                MbtStep {
                    action: ModelAction::CreateObject {
                        fam: Family::Dpbp,
                        container: dprc(1),
                    },
                    post: made,
                },
                MbtStep {
                    action: ModelAction::LinkChange { obj: dpni },
                    post: up,
                },
                MbtStep {
                    action: ModelAction::LinkChange { obj: dpni },
                    post: down,
                },
            ],
        };
        let s = generate(&spec, &trace, RecoveryGuarantee::Verified)
            .unwrap()
            .script;

        assert!(s.contains(
            "restore the link facing dpmac.7 (reinsert the cable), then verify both faces: \
             cat /sys/class/net/<netdev>/carrier reads 1 \
             (the netdev is under /sys/bus/fsl-mc/devices/dpni.2/net/) \
             and restool dpni info dpni.2 shows link status: 1, and only then press enter"
        ));
        assert!(s.contains(
            "take the link facing dpmac.7 down physically (on this wiring an admin-down of the \
             peer interface does not drop light, only pulling the cable does), then verify both \
             faces: cat /sys/class/net/<netdev>/carrier reads 0 \
             (the netdev is under /sys/bus/fsl-mc/devices/dpni.2/net/) \
             and restool dpni info dpni.2 shows link status: 0, and only then press enter"
        ));

        sh_parses(&s);
    }

    #[test]
    fn scripts_are_reviewable_and_guarded() {
        let suite = generate_inline(
            &spec(SuiteKind::Standard),
            &scratch_trace(),
            RecoveryGuarantee::Verified,
        )
        .unwrap();
        let s = &suite.script;
        // Reference pair asserted before any step.
        let assert_pos = s.find("10.39.0").unwrap();
        let first_step = s.find("# step 0").unwrap();
        assert!(assert_pos < first_step);
        assert!(s.contains("6.6.52"));
        // Every command visible; expectations beside steps.
        assert!(s.contains("run_create 0 restool --script dprc create dprc.1"));
        assert!(s.contains("--plugged=1"));
        assert!(s.contains("# expect: dpbp_101 present=true plugged=true"));
        // Created objects recorded for the offline diff, then torn down
        // unconditionally in reverse order.
        assert!(s.contains("created.txt"));
        let bp = s.find("restool dpbp destroy").unwrap();
        let rc = s.find("restool dprc destroy").unwrap();
        assert!(bp < rc, "teardown must be newest-first");
        assert!(s.contains("trap teardown EXIT"));
        // The independent total-deny self-check is present.
        assert!(s.contains("dpmac[.]3"));
        // Standard suites have no post-boot companion.
        assert!(suite.postboot.is_none());

        sh_parses(s);
    }

    /// Every step keeps its stderr in a per-step file and the teardown
    /// saves the kernel-log window: the MC status text of a refusal and
    /// the ADR-0008 rescan markers become files, not operator memory.
    /// The recovery suite has no trap, so its footer saves the log.
    #[test]
    fn steps_keep_stderr_and_the_trap_saves_the_kernel_log() {
        let s = generate_inline(
            &spec(SuiteKind::Standard),
            &scratch_trace(),
            RecoveryGuarantee::Verified,
        )
        .unwrap()
        .script;
        assert!(s.contains("step-$1-err.txt"), "{s}");
        assert!(s.contains("/dev/kmsg"), "{s}");
        let trap = s.find("teardown() {").unwrap();
        let trap_end = s.find("}\ntrap teardown EXIT").unwrap();
        let save = s.find("save_dmesg\n}").unwrap();
        assert!(
            trap < save && save < trap_end,
            "save_dmesg is the trap's last line"
        );
        sh_parses(&s);

        // The recovery-verification suite has no trap; its footer saves
        // the kernel log before the reboot that is its teardown.
        let mut scratch = scratch_trace();
        scratch.steps.pop();
        let rec = generate_inline(
            &spec(SuiteKind::RecoveryVerification),
            &scratch,
            RecoveryGuarantee::Unverified,
        )
        .unwrap()
        .script;
        assert!(rec.contains("save_dmesg"), "{rec}");
        sh_parses(&rec);
    }

    /// A hook carries the steps a trace cannot express (V-TRAF-0's
    /// frames), so it must run where the created objects are still
    /// standing and the trap still owns their destruction: after the
    /// last step, before the footer, inside the trap's reach.
    #[test]
    fn a_hook_is_sourced_after_the_last_step_and_under_the_trap() {
        const FACE: &str = "models/board/V-TEST-1/face.sh";
        let mut hooked = spec(SuiteKind::Standard);
        hooked.hook = Some(Hook {
            path: FACE.to_owned(),
            contents: "echo \"face over ${OBJ_dpbp_101}\" > \"$RESULTS/face.txt\"\n".to_owned(),
        });
        let suite = generate(&hooked, &scratch_trace(), RecoveryGuarantee::Verified).unwrap();
        let s = &suite.script;

        let trap = s.find("trap teardown EXIT").unwrap();
        let last_step = s.find("# step 3").unwrap();
        let source = s.find(&format!(". \"{FACE}\"")).unwrap();
        let footer = s.find("suite V-TEST-1 complete").unwrap();
        assert!(trap < source, "the hook runs under the teardown trap");
        assert!(last_step < source, "the hook runs after the last step");
        assert!(source < footer, "the hook runs before the footer");
        // The sourced file is gated the same way the script gates itself.
        assert!(s.contains("refusing: total-deny object referenced in the hook"));
        assert_eq!(suite.plan.hook.as_deref(), Some(FACE));
        sh_parses(s);

        // Without a hook the script is what it always was.
        let plain = generate(
            &spec(SuiteKind::Standard),
            &scratch_trace(),
            RecoveryGuarantee::Verified,
        )
        .unwrap();
        assert!(!plain.script.contains("suite hook"));
        assert!(plain.plan.hook.is_none());
    }

    /// The hook is board-touching text like any step, so the envelope
    /// screens it at generation — and the recovery-verification suite,
    /// whose teardown is the reboot, takes none at all.
    #[test]
    fn a_hook_is_screened_and_refused_on_a_recovery_suite() {
        let mut hooked = spec(SuiteKind::Standard);
        hooked.hook = Some(Hook {
            path: "models/board/V-TEST-1/face.sh".to_owned(),
            contents: "restool dpni info dpni.5 # peer of dpmac.3\n".to_owned(),
        });
        let err = generate(&hooked, &scratch_trace(), RecoveryGuarantee::Verified).unwrap_err();
        assert!(err.contains("dpmac.3"), "{err}");

        hooked.kind = SuiteKind::RecoveryVerification;
        let err = generate(&hooked, &scratch_trace(), RecoveryGuarantee::Unverified).unwrap_err();
        assert!(err.contains("takes no hook"), "{err}");
    }

    /// Asserts a script is valid shell (`sh -n` parses, no exec).
    fn sh_parses(script: &str) {
        let path = std::env::temp_dir().join(format!(
            "dpaa2-verify-test-{:x}.sh",
            std::hash::BuildHasher::hash_one(&std::hash::RandomState::new(), script)
        ));
        std::fs::write(&path, script).unwrap();
        let ok = std::process::Command::new("sh")
            .arg("-n")
            .arg(&path)
            .status()
            .unwrap()
            .success();
        std::fs::remove_file(&path).ok();
        assert!(ok, "emitted script does not parse as sh");
    }

    /// Severing a boot edge is the one mutation destroying the scratch
    /// set cannot undo, so the trap reconnects it — last, after every
    /// destroy has released the port, and rendered from the endpoints the
    /// trace actually cut.
    #[test]
    fn teardown_restores_a_severed_boot_edge() {
        let dpni = ObjRef {
            fam: Family::Dpni,
            num: 1,
        };
        let dpmac = ObjRef {
            fam: Family::Dpmac,
            num: 7,
        };
        let ep = |o| crate::board::adapter::EndpointRef { obj: o, port: 0 };

        let mut init = MachineView::default();
        init.objs.insert(dprc(1), obj(None, true));
        init.objs.insert(dpni, obj(Some(dprc(1)), true));
        init.objs.insert(dpmac, obj(Some(dprc(1)), true));
        init.edges.insert((ep(dpni), ep(dpmac)));
        let mut s1 = init.clone();
        s1.edges.clear();
        let mut s2 = s1.clone();
        s2.objs.insert(dpbp(101), obj(Some(dprc(1)), false));

        let trace = MbtTrace {
            init,
            steps: vec![
                MbtStep {
                    action: ModelAction::DisconnectEdge { e: ep(dpni) },
                    post: s1,
                },
                MbtStep {
                    action: ModelAction::CreateObject {
                        fam: Family::Dpbp,
                        container: dprc(1),
                    },
                    post: s2,
                },
            ],
        };
        let mut spec = spec(SuiteKind::Standard);
        spec.run = RunClass {
            class: TrafficClass::LinkSignaling,
            flagged: true,
        };
        let s = generate_inline(&spec, &trace, RecoveryGuarantee::Verified)
            .unwrap()
            .script;

        let restore = s
            .find("restool dprc connect dprc.1 --endpoint1=dpni.1 --endpoint2=dpmac.7")
            .expect("trap must reconnect the severed boot edge");
        let destroy = s.find("restool dpbp destroy").unwrap();
        let trap_end = s.find("}\ntrap teardown EXIT").unwrap();
        assert!(destroy < restore, "restore comes after the destroys");
        assert!(restore < trap_end, "restore stays inside the trap");
        // Only a boot edge is restored: the disconnect is driven with
        // restool's own singular option.
        assert!(s.contains("restool dprc disconnect dprc.1 --endpoint=dpni.1"));

        sh_parses(&s);

        // Split, the restore is one library call after the object rows
        // (bead dpaa2-controlplane-bhd).
        let split = generate(&spec, &trace, RecoveryGuarantee::Verified)
            .unwrap()
            .script;
        let row = split.find("  teardown_obj dpbp ").expect("the dpbp row");
        let restore = split
            .find("  teardown_reconnect dprc.1 dpni.1 dpmac.7\n")
            .expect("the restore row");
        assert!(row < restore, "{split}");
        sh_parses(&split);
    }

    #[test]
    fn recovery_suite_keeps_its_scratch_set_for_the_reboot() {
        // The real recovery scenario mutates without destroying: the
        // reboot erases the scratch set. Drop the fixture's destroy.
        let mut trace = scratch_trace();
        trace.steps.pop();
        let suite = generate(
            &spec(SuiteKind::RecoveryVerification),
            &trace,
            RecoveryGuarantee::Unverified,
        )
        .unwrap();
        let s = &suite.script;
        // Pre-state capture comes before any mutation.
        let capture = s.find("pre-dpl.dts").unwrap();
        let first_step = s.find("# step 0").unwrap();
        assert!(capture < first_step);
        // No teardown: the reboot is the teardown; the operator is told so.
        assert!(!s.contains("trap teardown"));
        assert!(!s.contains("destroy"));
        assert!(s.contains("reboot"));

        // The post-boot companion re-captures, diffs against the
        // pre-state, and still asserts the reference pair.
        let post = suite.postboot.as_deref().unwrap();
        assert!(post.contains("10.39.0"));
        assert!(post.contains("post-dpl.dts"));
        assert!(post.contains("recovery-diff.txt"));

        sh_parses(s);
        sh_parses(post);
    }

    /// A reboot-persistence suite creates a bare *root* resident (which
    /// `check_scratch_only` would refuse), keeps V-RECOVERY-1's no-trap
    /// two-script shape, and its post-half asserts the created object is
    /// absent after the reboot. It is gated on the recovery guarantee like
    /// any mutating suite, and takes no hook.
    #[test]
    fn reboot_persistence_allows_a_root_create_and_checks_absence() {
        let dpdmai = ObjRef {
            fam: Family::Dpdmai,
            num: 0,
        };
        let mut init = MachineView::default();
        init.objs.insert(dprc(1), obj(None, true));
        let mut post = init.clone();
        post.objs.insert(dpdmai, obj(Some(dprc(1)), false));
        let trace = MbtTrace {
            init,
            steps: vec![MbtStep {
                action: ModelAction::CreateObject {
                    fam: Family::Dpdmai,
                    container: dprc(1),
                },
                post,
            }],
        };
        let mut over_spec = spec(SuiteKind::RebootPersistence);

        // Gated on the recovery guarantee like any mutating suite.
        let err = generate(&over_spec, &trace, RecoveryGuarantee::Unverified).unwrap_err();
        assert!(err.contains("recovery guarantee"), "{err}");

        // Verified: the bare root create generates, no trap, with a
        // post-boot half that also asserts absence.
        let suite = generate(&over_spec, &trace, RecoveryGuarantee::Verified).unwrap();
        assert!(!suite.script.contains("trap teardown"));
        assert!(suite.script.contains("pre-dpl.dts"));
        assert!(!suite.script.contains("destroy"));
        let postboot = suite.postboot.as_deref().unwrap();
        assert!(postboot.contains("persistence:"), "{postboot}");
        assert!(
            postboot.contains("reboot-persistence diff clean"),
            "{postboot}"
        );
        sh_parses(&suite.script);
        sh_parses(postboot);

        // A hook is refused — the reboot is the teardown.
        over_spec.hook = Some(Hook {
            path: "models/board/V-DPDMAI-2/x.sh".to_owned(),
            contents: "echo hi\n".to_owned(),
        });
        let err = generate(&over_spec, &trace, RecoveryGuarantee::Verified).unwrap_err();
        assert!(err.contains("takes no hook"), "{err}");
    }

    #[test]
    fn offline_diff_judges_by_readback() {
        let suite = generate(
            &spec(SuiteKind::Standard),
            &scratch_trace(),
            RecoveryGuarantee::Verified,
        )
        .unwrap();
        // Fabricated result files: the board named dprc.100 -> dprc.2
        // and dpbp.101 -> dpbp.5; every read-back conforms.
        let results = |name: &str| -> Option<String> {
            match name {
                "created.txt" => Some("dprc_100 dprc.2\ndpbp_101 dpbp.5\n".to_owned()),
                "step-0-probe-0.txt" => Some("dprc.2    unplugged\n".to_owned()),
                "step-1-probe-0.txt" | "step-2-probe-0.txt" => {
                    let plugged = if name.starts_with("step-1") {
                        "unplugged"
                    } else {
                        "plugged"
                    };
                    Some(format!("dpbp.5    {plugged}\n"))
                }
                // Post-destroy show: the dpbp is gone.
                "step-3-probe-0.txt" => Some("dprc.2    plugged\n".to_owned()),
                n if n.ends_with("-exit.txt") => Some("0\n".to_owned()),
                _ => None,
            }
        };
        let reports = diff(&suite.plan, results).unwrap();
        assert_eq!(reports.len(), 4);
        for r in &reports {
            let v = r.verdict.as_ref().unwrap();
            assert!(v.pass, "step {} failed: {:?}", r.index, v.mismatches);
        }

        // A clean exit cannot rescue a diverging read-back: report the
        // dpbp still present after its destroy.
        let lying = |name: &str| -> Option<String> {
            if name == "step-3-probe-0.txt" {
                Some("dprc.2    plugged\ndpbp.5    plugged\n".to_owned())
            } else {
                results(name)
            }
        };
        let reports = diff(&suite.plan, lying).unwrap();
        let v = reports[3].verdict.as_ref().unwrap();
        assert!(!v.pass);
        assert!(v.exit.ok, "exit stays auxiliary evidence");
    }

    /// A refused create prints an empty board name (`dpdcei_0 `). The
    /// diff must record no binding and let the step's read-back judge it,
    /// rather than rejecting the whole run as malformed: the step then
    /// fails on the object's absence, which is the truth.
    #[test]
    fn an_empty_created_name_judges_the_step_rather_than_erroring() {
        let suite = generate(
            &spec(SuiteKind::Standard),
            &scratch_trace(),
            RecoveryGuarantee::Verified,
        )
        .unwrap();
        // The dprc create was refused: its name column is blank, and its
        // read-back shows the object absent.
        let results = |name: &str| -> Option<String> {
            match name {
                "created.txt" => Some("dprc_100 \n".to_owned()),
                n if n.ends_with("-exit.txt") => Some("0\n".to_owned()),
                _ => None,
            }
        };
        let reports = diff(&suite.plan, results).expect("empty name is judged, not an error");
        let v = reports[0].verdict.as_ref().expect("step 0 has a verdict");
        assert!(!v.pass, "an absent object fails its presence check");
        assert!(
            v.mismatches.iter().any(|m| m.contains("present")),
            "{:?}",
            v.mismatches
        );
    }

    /// A boot-object destroy has no batch trap rendering: its restore depends on run-time
    /// facts, so the generator refuses it and names livediff. No committed suite destroys
    /// a boot object (all 56 frozen `models/board/*/*.itf.json` traces scanned at bead
    /// dpaa2-controlplane-lah.26.4), so the refusal fires for nothing that exists.
    #[test]
    fn a_boot_object_destroy_has_no_batch_rendering() {
        let dpmac = ObjRef {
            fam: Family::Dpmac,
            num: 4,
        };
        let mut init = MachineView::default();
        init.objs.insert(dprc(1), obj(None, true));
        init.objs.insert(dpmac, obj(Some(dprc(1)), true));
        let mut post = init.clone();
        post.objs.remove(&dpmac);
        let trace = MbtTrace {
            init,
            steps: vec![MbtStep {
                action: ModelAction::Destroy { obj: dpmac },
                post,
            }],
        };
        let err = generate(
            &spec(SuiteKind::Standard),
            &trace,
            RecoveryGuarantee::Verified,
        )
        .unwrap_err();
        assert_eq!(
            err,
            "step 0: a boot-object destroy has no batch trap rendering; drive it through livediff"
        );
    }

    /// A create-argument override reaches both artifacts — the rendered
    /// create line and the recorded plan — while a suite without one
    /// serializes no `create_args` key, so committed plans stay
    /// byte-identical.
    #[test]
    fn create_args_override_reaches_script_and_plan() {
        let dpio = |num| ObjRef {
            fam: Family::Dpio,
            num,
        };
        let mut init = MachineView::default();
        init.objs.insert(dprc(1), obj(None, true));
        let mut post = init.clone();
        post.objs.insert(dpio(101), obj(Some(dprc(1)), false));
        let trace = MbtTrace {
            init,
            steps: vec![MbtStep {
                action: ModelAction::CreateObject {
                    fam: Family::Dpio,
                    container: dprc(1),
                },
                post,
            }],
        };

        let mut over_spec = spec(SuiteKind::Standard);
        over_spec.create_args = [(
            Family::Dpio,
            vec![
                "--channel-mode=DPIO_NO_CHANNEL".to_owned(),
                "--num-priorities=8".to_owned(),
            ],
        )]
        .into_iter()
        .collect();
        let suite = generate(&over_spec, &trace, RecoveryGuarantee::Verified).unwrap();

        // The override renders the create line.
        assert!(
            suite.script.contains(
                "restool --script dpio create --channel-mode=DPIO_NO_CHANNEL --num-priorities=8 --container=dprc.1"
            ),
            "{}",
            suite.script
        );
        // And it is recorded in the plan, round-tripping through JSON.
        let json = serde_json::to_string(&suite.plan).unwrap();
        assert!(json.contains("create_args"), "{json}");
        let back: SuitePlan = serde_json::from_str(&json).unwrap();
        assert_eq!(back, suite.plan);

        // A suite without overrides serializes no key at all, so plans
        // written before overrides existed stay byte-identical.
        let plain = generate(
            &spec(SuiteKind::Standard),
            &scratch_trace(),
            RecoveryGuarantee::Verified,
        )
        .unwrap();
        let json = serde_json::to_string(&plain.plan).unwrap();
        assert!(!json.contains("create_args"), "{json}");
        assert!(plain.plan.create_args.is_empty());
    }

    /// An expected refusal drops that step's read-back expectation (the
    /// model's post-state is wrong once the action is refused) but keeps
    /// its probes as evidence; `diff` then judges the step by its nonzero
    /// exit and the captured MC status, not by a read-back.
    #[test]
    fn an_expected_refusal_drops_read_back_and_is_judged_by_exit_and_status() {
        let mut over_spec = spec(SuiteKind::Standard);
        over_spec.expected_refusals = [(1usize, "No privilege".to_owned())].into_iter().collect();
        let suite = generate(&over_spec, &scratch_trace(), RecoveryGuarantee::Verified).unwrap();

        let step1 = suite.plan.steps.iter().find(|s| s.index == 1).unwrap();
        assert_eq!(step1.refusal.as_deref(), Some("No privilege"));
        assert!(
            step1.expected.is_none(),
            "a refused step drops its expectation"
        );
        assert!(!step1.probes.is_empty(), "probes stay as evidence");
        assert!(suite.script.contains("# expect: refused with No privilege"));
        sh_parses(&suite.script);

        // Common result files (self-contained per closure so each can be
        // passed by value); only step 1's exit/err differ per case.
        let common = |name: &str| -> Option<String> {
            match name {
                "created.txt" => Some("dprc_100 dprc.2\n".to_owned()),
                "step-0-probe-0.txt" => Some("dprc.2    unplugged\n".to_owned()),
                _ => None,
            }
        };
        // A nonzero exit and a matching MC status pass the refusal step.
        let pass = |name: &str| -> Option<String> {
            match name {
                "step-1-exit.txt" => Some("1\n".to_owned()),
                "step-1-err.txt" => {
                    Some("restool: MC error: No privilege (status 0x4)\n".to_owned())
                }
                n if n.ends_with("-exit.txt") => Some("0\n".to_owned()),
                other => common(other),
            }
        };
        let reports = diff(&suite.plan, pass).unwrap();
        assert!(
            reports[1].verdict.as_ref().unwrap().pass,
            "{:?}",
            reports[1]
        );

        // A clean exit fails — the command was not refused.
        let clean = |name: &str| -> Option<String> {
            match name {
                "step-1-err.txt" => {
                    Some("restool: MC error: No privilege (status 0x4)\n".to_owned())
                }
                n if n.ends_with("-exit.txt") => Some("0\n".to_owned()),
                other => common(other),
            }
        };
        let reports = diff(&suite.plan, clean).unwrap();
        assert!(!reports[1].verdict.as_ref().unwrap().pass);

        // A different MC status fails, naming the expected one.
        let other = |name: &str| -> Option<String> {
            match name {
                "step-1-exit.txt" => Some("1\n".to_owned()),
                "step-1-err.txt" => {
                    Some("restool: MC error: Device is busy (status 0xa)\n".to_owned())
                }
                n if n.ends_with("-exit.txt") => Some("0\n".to_owned()),
                other => common(other),
            }
        };
        let reports = diff(&suite.plan, other).unwrap();
        let v = reports[1].verdict.as_ref().unwrap();
        assert!(!v.pass);
        assert!(
            v.mismatches.iter().any(|m| m.contains("No privilege")),
            "{:?}",
            v.mismatches
        );
    }

    /// An unknown status name, or an index past the trace, is refused at
    /// generation.
    #[test]
    fn generate_rejects_a_bad_expected_refusal() {
        let mut bad_name = spec(SuiteKind::Standard);
        bad_name.expected_refusals = [(1usize, "Nope".to_owned())].into_iter().collect();
        let err = generate(&bad_name, &scratch_trace(), RecoveryGuarantee::Verified).unwrap_err();
        assert!(err.contains("MC status name"), "{err}");

        let mut past_end = spec(SuiteKind::Standard);
        past_end.expected_refusals = [(99usize, "No privilege".to_owned())].into_iter().collect();
        let err = generate(&past_end, &scratch_trace(), RecoveryGuarantee::Verified).unwrap_err();
        assert!(err.contains("past the trace"), "{err}");
    }

    /// The batch renderer's argv, pinned: committed scripts regenerate from it
    /// byte for byte (mc-portal-backend design D16).
    mod batch_render {
        use super::super::{Cmd, Drive, drive, drive_with};
        use crate::board::adapter::{
            BindView, Binding, CreateArgs, EndpointRef, Family, MachineView, ModelAction, ObjRef,
            ObjView, argv,
        };

        fn dprc1() -> ObjRef {
            ObjRef {
                fam: Family::Dprc,
                num: 1,
            }
        }

        fn dpni(num: u32) -> ObjRef {
            ObjRef {
                fam: Family::Dpni,
                num,
            }
        }

        fn obj(parent: Option<ObjRef>, plugged: bool, bind: BindView) -> ObjView {
            ObjView {
                parent,
                plugged,
                bus_visible: true,
                bind,
                link_up: false,
            }
        }

        /// A state with dprc.1 holding a dpmac.7 and, optionally, a dpni.
        fn state(with_dpni: Option<(u32, bool)>) -> MachineView {
            let mut v = MachineView::default();
            v.objs.insert(dprc1(), obj(None, true, BindView::Unbound));
            v.objs.insert(
                ObjRef {
                    fam: Family::Dpmac,
                    num: 7,
                },
                obj(Some(dprc1()), true, BindView::Unbound),
            );
            if let Some((num, plugged)) = with_dpni {
                v.objs
                    .insert(dpni(num), obj(Some(dprc1()), plugged, BindView::Unbound));
            }
            v
        }

        #[test]
        fn drive_renders_dpseci_create_with_mandatory_flags() {
            let pre = state(None);
            let names = Binding::seed(&pre);

            let create = ModelAction::CreateObject {
                fam: Family::Dpseci,
                container: dprc1(),
            };
            assert_eq!(
                drive(&create, &pre, &names).unwrap(),
                Drive::Cmds(vec![Cmd::Restool(argv(&[
                    "--script",
                    "dpseci",
                    "create",
                    "--num-queues=2",
                    "--priorities=2,4",
                    "--container=dprc.1",
                ]))])
            );
        }

        /// A create-argument override renders in place of the default table
        /// for that family only, and the default `drive` still renders the
        /// table (byte-compatible with every committed suite).
        #[test]
        fn drive_with_renders_create_argument_overrides() {
            let pre = state(None);
            let names = Binding::seed(&pre);
            let create = ModelAction::CreateObject {
                fam: Family::Dpio,
                container: dprc1(),
            };

            let overrides: CreateArgs = [(
                Family::Dpio,
                vec![
                    "--channel-mode=DPIO_NO_CHANNEL".to_owned(),
                    "--num-priorities=8".to_owned(),
                ],
            )]
            .into_iter()
            .collect();
            assert_eq!(
                drive_with(&create, &pre, &names, &overrides).unwrap(),
                Drive::Cmds(vec![Cmd::Restool(argv(&[
                    "--script",
                    "dpio",
                    "create",
                    "--channel-mode=DPIO_NO_CHANNEL",
                    "--num-priorities=8",
                    "--container=dprc.1",
                ]))])
            );

            // The default table is untouched: the plain wrapper renders the
            // local-channel dpio every existing suite was generated with.
            assert_eq!(
                drive(&create, &pre, &names).unwrap(),
                Drive::Cmds(vec![Cmd::Restool(argv(&[
                    "--script",
                    "dpio",
                    "create",
                    "--channel-mode=DPIO_LOCAL_CHANNEL",
                    "--num-priorities=8",
                    "--container=dprc.1",
                ]))])
            );
        }

        /// A `--create-args dprc=…` override rides on the container create,
        /// the same way it rides on an object create — the option mask lands
        /// after the parent reference. The V-DPRC-2 option-bit suites depend
        /// on this to set the container's permission mask.
        #[test]
        fn drive_with_renders_container_create_argument_overrides() {
            let pre = state(None);
            let names = Binding::seed(&pre);
            let create = ModelAction::CreateContainer { parent: dprc1() };

            let overrides: CreateArgs = [(
                Family::Dprc,
                vec!["--options=DPRC_CFG_OPT_SPAWN_ALLOWED".to_owned()],
            )]
            .into_iter()
            .collect();
            assert_eq!(
                drive_with(&create, &pre, &names, &overrides).unwrap(),
                Drive::Cmds(vec![Cmd::Restool(argv(&[
                    "--script",
                    "dprc",
                    "create",
                    "dprc.1",
                    "--options=DPRC_CFG_OPT_SPAWN_ALLOWED",
                ]))])
            );

            // The default table is empty for dprc, so the plain wrapper
            // renders the bare container create every committed suite uses.
            assert_eq!(
                drive(&create, &pre, &names).unwrap(),
                Drive::Cmds(vec![Cmd::Restool(argv(&[
                    "--script", "dprc", "create", "dprc.1",
                ]))])
            );
        }

        /// The endpoints sit in a scratch container, but the connect must
        /// still run on the root: a default-created container's handle has
        /// no topology-change privilege and the MC refuses it there.
        #[test]
        fn drive_connects_child_container_objects_through_the_root() {
            let scratch = ObjRef {
                fam: Family::Dprc,
                num: 2,
            };
            let dpci = |num| ObjRef {
                fam: Family::Dpci,
                num,
            };

            let mut pre = state(None);
            pre.objs
                .insert(scratch, obj(Some(dprc1()), true, BindView::Unbound));
            pre.objs
                .insert(dpci(0), obj(Some(scratch), true, BindView::Unbound));
            pre.objs
                .insert(dpci(1), obj(Some(scratch), true, BindView::Unbound));
            let names = Binding::seed(&pre);

            let connect = ModelAction::ConnectEdge {
                a: EndpointRef {
                    obj: dpci(0),
                    port: 0,
                },
                b: EndpointRef {
                    obj: dpci(1),
                    port: 0,
                },
            };
            assert_eq!(
                drive(&connect, &pre, &names).unwrap(),
                Drive::Cmds(vec![Cmd::Restool(argv(&[
                    "dprc",
                    "connect",
                    "dprc.1",
                    "--endpoint1=dpci.0",
                    "--endpoint2=dpci.1",
                ]))])
            );

            // Disconnect is the same privilege, so the same container — and
            // one `--endpoint`, since either end names the whole edge.
            let disconnect = ModelAction::DisconnectEdge {
                e: EndpointRef {
                    obj: dpci(0),
                    port: 0,
                },
            };
            assert_eq!(
                drive(&disconnect, &pre, &names).unwrap(),
                Drive::Cmds(vec![Cmd::Restool(argv(&[
                    "dprc",
                    "disconnect",
                    "dprc.1",
                    "--endpoint=dpci.0",
                ]))])
            );
        }

        #[test]
        fn drive_renders_dpdcei_create_with_mandatory_flags() {
            let pre = state(None);
            let names = Binding::seed(&pre);

            let create = ModelAction::CreateObject {
                fam: Family::Dpdcei,
                container: dprc1(),
            };
            assert_eq!(
                drive(&create, &pre, &names).unwrap(),
                Drive::Cmds(vec![Cmd::Restool(argv(&[
                    "--script",
                    "dpdcei",
                    "create",
                    "--engine=DPDCEI_ENGINE_DECOMPRESSION",
                    "--priority=1",
                    "--container=dprc.1",
                ]))])
            );
        }

        #[test]
        fn drive_renders_dpdbg_create_and_destroy_bare() {
            // restool's dpdbg verbs take no arguments: create pins the
            // container to the root and the id to 0 itself (--container is
            // an unrecognized option), and destroy refuses an object name
            // outright ("Unexpected argument") because it always destroys
            // id 0. dpdbg needs no binding here for the same reason.
            let mut pre = state(None);
            let rtc = ObjRef {
                fam: Family::Dprtc,
                num: 0,
            };
            pre.objs
                .insert(rtc, obj(Some(dprc1()), true, BindView::Unbound));
            let names = Binding::seed(&pre);

            assert_eq!(
                drive(
                    &ModelAction::CreateObject {
                        fam: Family::Dpdbg,
                        container: dprc1(),
                    },
                    &pre,
                    &names
                )
                .unwrap(),
                Drive::Cmds(vec![Cmd::Restool(argv(&["--script", "dpdbg", "create"]))])
            );
            assert_eq!(
                drive(
                    &ModelAction::Destroy {
                        obj: ObjRef {
                            fam: Family::Dpdbg,
                            num: 0,
                        },
                    },
                    &pre,
                    &names
                )
                .unwrap(),
                Drive::Cmds(vec![Cmd::Restool(argv(&["dpdbg", "destroy"]))])
            );

            // The exception is dpdbg's alone: the other root-container
            // singleton keeps both arguments (`dprtc create --container`,
            // `dprtc destroy <object>`).
            assert_eq!(
                drive(
                    &ModelAction::CreateObject {
                        fam: Family::Dprtc,
                        container: dprc1(),
                    },
                    &pre,
                    &names
                )
                .unwrap(),
                Drive::Cmds(vec![Cmd::Restool(argv(&[
                    "--script",
                    "dprtc",
                    "create",
                    "--container=dprc.1",
                ]))])
            );
            assert_eq!(
                drive(&ModelAction::Destroy { obj: rtc }, &pre, &names).unwrap(),
                Drive::Cmds(vec![Cmd::Restool(argv(&["dprtc", "destroy", "dprtc.0"]))])
            );
        }

        #[test]
        fn drive_renders_create_plug_connect_destroy() {
            let pre = state(Some((100, false)));
            let mut names = Binding::seed(&state(None));
            names.bind_created(dpni(100), "dpni.5\n").unwrap();

            let create = ModelAction::CreateObject {
                fam: Family::Dpio,
                container: dprc1(),
            };
            assert_eq!(
                drive(&create, &pre, &names).unwrap(),
                Drive::Cmds(vec![Cmd::Restool(argv(&[
                    "--script",
                    "dpio",
                    "create",
                    "--channel-mode=DPIO_LOCAL_CHANNEL",
                    "--num-priorities=8",
                    "--container=dprc.1",
                ]))])
            );

            let plug = ModelAction::Plug { obj: dpni(100) };
            assert_eq!(
                drive(&plug, &pre, &names).unwrap(),
                Drive::Cmds(vec![Cmd::Restool(argv(&[
                    "dprc",
                    "assign",
                    "dprc.1",
                    "--object=dpni.5",
                    "--plugged=1",
                ]))])
            );

            let connect = ModelAction::ConnectEdge {
                a: EndpointRef {
                    obj: dpni(100),
                    port: 0,
                },
                b: EndpointRef {
                    obj: ObjRef {
                        fam: Family::Dpmac,
                        num: 7,
                    },
                    port: 0,
                },
            };
            assert_eq!(
                drive(&connect, &pre, &names).unwrap(),
                Drive::Cmds(vec![Cmd::Restool(argv(&[
                    "dprc",
                    "connect",
                    "dprc.1",
                    "--endpoint1=dpni.5",
                    "--endpoint2=dpmac.7",
                ]))])
            );

            let destroy = ModelAction::Destroy { obj: dpni(100) };
            assert_eq!(
                drive(&destroy, &pre, &names).unwrap(),
                Drive::Cmds(vec![Cmd::Restool(argv(&["dpni", "destroy", "dpni.5"]))])
            );
        }

        #[test]
        fn moves_render_one_hop_as_assign_or_unassign_and_refuse_the_rest() {
            // dprc.1 ─┬─ dprc.2 ── dpni.100
            //         └─ dprc.3
            let dprc = |num| ObjRef {
                fam: Family::Dprc,
                num,
            };
            let mut pre = MachineView::default();
            pre.objs.insert(dprc(1), obj(None, true, BindView::Unbound));
            pre.objs
                .insert(dprc(2), obj(Some(dprc(1)), false, BindView::Unbound));
            pre.objs
                .insert(dprc(3), obj(Some(dprc(1)), false, BindView::Unbound));
            pre.objs
                .insert(dpni(100), obj(Some(dprc(2)), false, BindView::Unbound));
            let names = Binding::seed(&pre);

            // up-hop: child → its container's parent renders unassign on the
            // destination, --child naming the current holder.
            let up = ModelAction::AssignChild {
                obj: dpni(100),
                dst: dprc(1),
            };
            assert_eq!(
                drive(&up, &pre, &names).unwrap(),
                Drive::Cmds(vec![Cmd::Restool(argv(&[
                    "dprc",
                    "unassign",
                    "dprc.1",
                    "--object=dpni.100",
                    "--child=dprc.2",
                ]))])
            );

            // sibling: not a tree edge — refused as a malformed trace, the
            // board refused the equivalent command outright (V-DPRC-1).
            let sibling = ModelAction::AssignChild {
                obj: dpni(100),
                dst: dprc(3),
            };
            drive(&sibling, &pre, &names).unwrap_err();

            // down-hop: container → direct child renders assign on the holder.
            let mut pre_down = pre.clone();
            pre_down
                .objs
                .insert(dpni(100), obj(Some(dprc(1)), false, BindView::Unbound));
            let down = ModelAction::AssignChild {
                obj: dpni(100),
                dst: dprc(3),
            };
            assert_eq!(
                drive(&down, &pre_down, &names).unwrap(),
                Drive::Cmds(vec![Cmd::Restool(argv(&[
                    "dprc",
                    "assign",
                    "dprc.1",
                    "--object=dpni.100",
                    "--child=dprc.3",
                ]))])
            );
        }

        #[test]
        fn board_side_transitions_are_awaited_not_driven() {
            let pre = state(Some((100, true)));
            let names = Binding::seed(&pre);
            for action in [
                ModelAction::KernelBind { obj: dpni(100) },
                ModelAction::Enable { obj: dpni(100) },
                ModelAction::LinkChange { obj: dpni(100) },
                ModelAction::ChildIrqRefresh { container: dprc1() },
            ] {
                assert!(
                    matches!(drive(&action, &pre, &names).unwrap(), Drive::Await(_)),
                    "{action:?} must be awaited"
                );
            }
        }
    }

    /// Cross-rendering equivalence (bead dpaa2-controlplane-bhd): the batch
    /// renderer kept beside the wire port must say what the canonical
    /// translation says. Every frozen trace under `models/board/` walks both
    /// ways, step by step, forward from the model only.
    mod cross_rendering {
        use std::cell::RefCell;

        use dpaa2_api::contract::fake::FakeWire;
        use dpaa2_api::contract::{Applied, WireControl};
        use dpaa2_api::core::error::Error;
        use dpaa2_hal::{Carrier, Dpni, Dprc, Family as _, Frame, ResponseFrame, TransportRefusal};

        use super::super::{Cmd, Drive, drive};
        use crate::board::adapter::{
            Actuation, Binding, CreateArgs, MbtTrace, ModelAction, actuation, created_object,
            parse_mbt_trace,
        };

        /// Answers every invocation with exit 0 and keeps each argv: the
        /// canonical restool rendering of a primitive.
        #[derive(Default)]
        struct Recorder(RefCell<Vec<Vec<String>>>);

        impl dpaa2_mc::Runner for Recorder {
            fn run(&self, args: &[&str]) -> Result<String, Error> {
                Ok(self.run_capture(args)?.stdout)
            }

            fn run_capture(&self, args: &[&str]) -> Result<dpaa2_mc::RunOutcome, Error> {
                self.0
                    .borrow_mut()
                    .push(args.iter().map(|a| (*a).to_owned()).collect());
                let stdout = if args.first() == Some(&"--script") {
                    format!("{}.1\n", args[1])
                } else {
                    String::new()
                };
                Ok(dpaa2_mc::RunOutcome {
                    stdout,
                    stderr: String::new(),
                    code: Some(0),
                })
            }
        }

        /// An echo-seeding portal carrier: answers start from the request's
        /// params and every session open mints one token.
        struct Echo;

        impl Carrier for Echo {
            fn carry(&mut self, frame: Frame) -> Result<ResponseFrame, TransportRefusal> {
                let word = frame.command_id();
                if word == Dprc::OPEN || word == Dpni::OPEN {
                    return Ok(ResponseFrame::new(0, 0x0042));
                }
                let mut answer = ResponseFrame::new(0, frame.token());
                for at in 0..56 {
                    answer.set_param_u8(at, frame.param_u8(at));
                }
                Ok(answer)
            }
        }

        /// family, verb, then the remaining arguments order-free: restool
        /// takes its options in any order, and the two renderings order
        /// `unassign`'s `--child`/`--object` differently.
        fn normal(argv: &[String]) -> (Vec<String>, Vec<String>) {
            let argv: Vec<String> = argv
                .iter()
                .filter(|a| a.as_str() != "--script")
                .cloned()
                .collect();
            let (head, rest) = argv.split_at(argv.len().min(2));
            let mut rest = rest.to_vec();
            rest.sort();
            (head.to_vec(), rest)
        }

        fn frozen_traces() -> Vec<(String, MbtTrace)> {
            let board = format!("{}/../../models/board", env!("CARGO_MANIFEST_DIR"));
            let mut found = Vec::new();
            for dir in std::fs::read_dir(&board).expect("models/board").flatten() {
                for file in std::fs::read_dir(dir.path())
                    .into_iter()
                    .flatten()
                    .flatten()
                {
                    let path = file.path();
                    if path.to_string_lossy().ends_with(".itf.json") {
                        let json = std::fs::read_to_string(&path).expect("read trace");
                        if let Ok(trace) = parse_mbt_trace(&json) {
                            found.push((path.display().to_string(), trace));
                        }
                    }
                }
            }
            found.sort_by(|a, b| a.0.cmp(&b.0));
            found
        }

        #[test]
        fn the_batch_renderer_corresponds_to_the_wire_translation() {
            let traces = frozen_traces();
            assert!(traces.len() >= 50, "the frozen traces were found");
            let (mut wired, mut refused, mut carried) = (0, 0, 0);
            // The rescan is a carried bus write (tier-c-families 5.1): never touch real sysfs.
            let bus_root = std::env::temp_dir().join("dpaa2-verify-cross-rendering-bus");
            let _ = std::fs::remove_dir_all(&bus_root);
            std::fs::create_dir_all(&bus_root).unwrap();
            for (path, trace) in &traces {
                let mut names = Binding::seed(&trace.init);
                for (i, step) in trace.steps.iter().enumerate() {
                    let at = format!("{path} step {i} {:?}", step.action);
                    let pre = if i == 0 {
                        &trace.init
                    } else {
                        &trace.steps[i - 1].post
                    };
                    let batch = drive(&step.action, pre, &names);
                    let wire = actuation(&step.action, pre, &names, &CreateArgs::default());
                    match (batch, wire) {
                        (Ok(Drive::Await(a)), Ok(Actuation::Await(b))) => assert_eq!(a, b, "{at}"),
                        (Ok(Drive::Cmds(cmds)), Ok(Actuation::Sysfs(writes))) => {
                            let writes: Vec<Cmd> = writes.into_iter().map(Cmd::from).collect();
                            assert_eq!(cmds, writes, "{at}");
                        }
                        (Ok(Drive::Cmds(cmds)), Ok(Actuation::Wire(p))) => {
                            let [Cmd::Restool(argv)] = cmds.as_slice() else {
                                panic!("{at}: an MC step renders one restool line: {cmds:?}");
                            };
                            let restool = dpaa2_mc::RestoolMc::with_runner(
                                Recorder::default(),
                                dpaa2_api::core::model::DprcId::new(1),
                            );
                            let a = restool.actuate(&p);
                            assert!(matches!(a.outcome, Ok(Ok(_))), "{at}: {:?}", a.outcome);
                            let canonical = restool.runner().0.borrow().clone();
                            assert_eq!(canonical.len(), 1, "{at}");
                            assert_eq!(normal(argv), normal(&canonical[0]), "{at}");

                            let fake = FakeWire::new(1).actuate(&p);
                            assert!(matches!(fake.outcome, Ok(Ok(_))), "{at}");
                            let portal = dpaa2_mc::PortalMc::new(
                                Echo,
                                dpaa2_mc::portal_judgment::HeldCapabilities {
                                    effective: dpaa2_hal::Capabilities::NET_ADMIN,
                                },
                                1,
                                dpaa2_hal::FslMcSysfs::new("dprc.1").with_bus_root(&bus_root),
                                dpaa2_trace::Provenance::ObservedFake,
                            );
                            match portal.actuate(&p).outcome {
                                Ok(Ok(Applied::Done | Applied::Created(_))) => carried += 1,
                                Ok(Err(Error::NotCarried { .. })) => refused += 1,
                                Ok(Err(_)) => {}
                                Err(e) => panic!("{at}: portal transport {e:?}"),
                            }
                            wired += 1;
                        }
                        (Err(_), Err(_)) => {}
                        // A boot dpmac recreate is livediff-only (ruling R-7.2-1).
                        (Err(_), Ok(Actuation::Wire(_)))
                            if matches!(step.action, ModelAction::RecreateBootDpmac { .. }) => {}
                        (batch, wire) => panic!("{at}: batch {batch:?} vs wire {wire:?}"),
                    }
                    if let Some(o) = created_object(pre, &step.post) {
                        names.bind_symbolic(o, o.to_string());
                    }
                }
            }
            let _ = std::fs::remove_dir_all(&bus_root);
            assert!(wired > 100, "MC steps compared: {wired}");
            assert!(
                carried > 0 && refused > 0,
                "carried {carried}, refused {refused}"
            );
        }
    }
}
