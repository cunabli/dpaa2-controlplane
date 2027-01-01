//! The live differential (mc-portal-backend design D7, D8): one plan runs twice, the
//! ledger baseline first and the caller's candidate forcing second, and the two
//! settled censuses and refusal surfaces are diffed.
//!
//! The walk is fully automated: no operator prompt is ever answered but with abort,
//! so a plan needing a human ends its leg as a named
//! [`Incomplete`](crate::board::livediff::Incomplete). Each leg drives to completion,
//! settles, observes, tears down through the typed choreography
//! (mc-portal-backend design D17), and passes the floor gate: the board must settle
//! back to the census anchored before the first leg. Every observation attempt lands in
//! the transcript; wall-clock is instrumentation only and never takes part in equality.
//!
//! Once the anchor settles, the observe differential (mc-portal-backend design D19)
//! reads the root census and the gated family's carried observes once through restool
//! and once through the portal, each under the tap, and compares the typed readings.

use std::collections::{BTreeMap, BTreeSet};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::time::{Duration, Instant};

use dpaa2_api::contract::{Applied, Primitive, RestoolCreateFlags, WireControl};
use dpaa2_api::core::model::{DprcId, ObservedTopology};
use dpaa2_api::plan::dprc::ObservedContainer;
use dpaa2_mc::ProbeAct;
use dpaa2_mc::equivalence::{Equivalence, Leg, classify};
use dpaa2_trace::{Attempt, CaptureSource};

use crate::board::adapter::{
    CreateArgs, ExpectedStatus, Family, MachineView, MbtTrace, ModelAction, ROOT_CONTAINER,
    ROOT_DPRC, created_object, refusal_probes, tier_c_shape,
};
use crate::board::capture::{Corpus, Recorder};
use crate::board::differential::{Summary, diff};
use crate::board::driver::{
    BoardIo, Decision, DriveConfig, Outcome, Prompt, Southbound, StepRecord, Witness,
    drive_trace_records, render_outcome,
};
use crate::board::safety::RunClass;
use crate::board::teardown::{self, TeardownRecord};

/// One observation through the fixed instrument, restool's census walk for both legs:
/// the root container's dpnis and dpmacs and every child container.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Census {
    /// The root container's dpnis and dpmacs.
    pub topology: ObservedTopology,
    /// Every child container of the root, with its residents.
    pub containers: BTreeMap<DprcId, ObservedContainer>,
}

/// A census as canonical rows, `(object, field)` to value, ordered by key.
pub type Rows = BTreeMap<(String, &'static str), String>;

/// The canonical rows of `census`. Values that name an object are its bare name, so
/// renaming reaches them.
#[must_use]
pub fn rows(census: &Census) -> Rows {
    let mut rows = Rows::new();
    let mut put = |object: String, field, value: String| {
        rows.insert((object, field), value);
    };
    for d in &census.topology.dpnis {
        let id = d.id.to_string();
        put(id.clone(), "label", format!("{:?}", d.label));
        put(
            id.clone(),
            "connected_to",
            d.connected_to.map_or_else(String::new, |m| m.to_string()),
        );
        put(id.clone(), "mac", format!("{:?}", d.mac));
        put(id.clone(), "netdev", format!("{:?}", d.netdev));
        put(id.clone(), "attributes", format!("{:?}", d.attributes));
        put(id, "cfg", format!("{:?}", d.cfg_observation));
    }
    for m in &census.topology.dpmacs {
        put(m.id.to_string(), "link_type", format!("{:?}", m.link_type));
        put(m.id.to_string(), "mac", format!("{:?}", m.mac));
    }
    for (id, c) in &census.containers {
        let name = id.to_string();
        put(name.clone(), "state", format!("{:?}", c.state));
        put(name.clone(), "options", format!("{:?}", c.options));
        put(name.clone(), "label", format!("{:?}", c.label));
        put(name.clone(), "placement", format!("{:?}", c.placement));
        for (resident, r) in &c.residents {
            put(resident.to_string(), "container", name.clone());
            put(resident.to_string(), "plugged", r.plugged.to_string());
        }
    }
    rows
}

/// The census canonicalized through one run's own witness: every object the run
/// created is renamed to its model id, in keys and in values that name it; boot
/// objects keep their literal names.
fn canonical(rows: &Rows, renames: &BTreeMap<String, String>) -> Rows {
    let rename = |name: &String| renames.get(name).unwrap_or(name).clone();
    rows.iter()
        .map(|((object, field), value)| {
            // dpaa2-eth randomizes a zero-MAC dpni at every probe, so a run-created
            // dpni's MAC value is per leg; its presence is what still compares. Only
            // this column of created dpnis (bead dpaa2-controlplane-lah.27.3).
            let value =
                if *field == "mac" && object.starts_with("dpni.") && renames.contains_key(object) {
                    if value == "None" { "None" } else { "Some" }.to_owned()
                } else {
                    rename(value)
                };
            ((rename(object), *field), value)
        })
        .collect()
}

/// Board name to `<model id>@model` for every create the run's records bound.
fn renames(trace: &MbtTrace, records: &[StepRecord]) -> BTreeMap<String, String> {
    records
        .iter()
        .filter_map(|r| {
            let (pre, post) = states(trace, r.index)?;
            Some((
                r.created.clone()?,
                format!("{}@model", created_object(pre, post)?),
            ))
        })
        .collect()
}

/// The states around trace step `index`.
fn states(trace: &MbtTrace, index: usize) -> Option<(&MachineView, &MachineView)> {
    let post = &trace.steps.get(index)?.post;
    let pre = match index {
        0 => &trace.init,
        _ => &trace.steps[index - 1].post,
    };
    Some((pre, post))
}

/// The settle budget: calibration knobs tuned at the board sittings, never constants.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SettleBudget {
    /// The most observations one settle takes.
    pub max_attempts: u32,
    /// No observation starts once this much time has passed since the first.
    pub deadline: Duration,
    /// The pause between observations.
    pub pause: Duration,
}

impl Default for SettleBudget {
    fn default() -> Self {
        Self {
            max_attempts: 10,
            deadline: Duration::from_secs(30),
            pause: Duration::from_secs(1),
        }
    }
}

/// One observation attempt as the transcript keeps it.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct ObserveRecord {
    /// Always `"observe"`.
    pub kind: String,
    /// The observation point (`anchor`, `baseline`, `floor after baseline`, ...).
    pub point: String,
    /// The attempt index, from 1.
    pub attempt: u32,
    /// Milliseconds since the settle's first attempt began.
    pub elapsed_ms: u64,
    /// The canonical rows' hash, when the census was read.
    pub hash: Option<String>,
    /// The canonical row count, when the census was read.
    pub rows: Option<usize>,
    /// The observation error, when it was not.
    pub error: Option<String>,
    /// Whether this attempt equalled the one before it.
    pub settled: bool,
}

/// One settled observation point: its first snapshot and its last, settled one.
#[derive(Debug, Clone)]
struct Settled {
    point: String,
    first: Rows,
    last: Rows,
}

/// Polls `observe` until two consecutive censuses are equal or `budget` runs out.
fn settle(
    point: &str,
    observe: &mut dyn FnMut() -> Result<Census, String>,
    budget: SettleBudget,
    transcript: &mut dyn std::io::Write,
) -> Result<Result<Settled, Incomplete>, String> {
    let start = Instant::now();
    let mut first = None;
    let mut last: Option<Rows> = None;
    let mut attempts = 0;
    while attempts < budget.max_attempts {
        if attempts > 0 {
            if start.elapsed() >= budget.deadline {
                break;
            }
            std::thread::sleep(budget.pause);
        }
        attempts += 1;
        let (read, error) = match observe() {
            Ok(census) => (Some(rows(&census)), None),
            Err(e) => (None, Some(e)),
        };
        let settled = read.is_some() && read == last;
        write_line(
            transcript,
            &ObserveRecord {
                kind: "observe".to_owned(),
                point: point.to_owned(),
                attempt: attempts,
                elapsed_ms: u64::try_from(start.elapsed().as_millis()).unwrap_or(u64::MAX),
                hash: read.as_ref().map(|r| {
                    let mut h = DefaultHasher::new();
                    r.hash(&mut h);
                    format!("{:016x}", h.finish())
                }),
                rows: read.as_ref().map(BTreeMap::len),
                error,
                settled,
            },
        )?;
        if settled {
            return Ok(Ok(Settled {
                point: point.to_owned(),
                first: first.unwrap_or_default(),
                last: read.unwrap_or_default(),
            }));
        }
        if first.is_none() {
            first.clone_from(&read);
        }
        last = read;
    }
    Ok(Err(Incomplete::Unsettled {
        point: point.to_owned(),
        attempts,
    }))
}

fn write_line(
    transcript: &mut dyn std::io::Write,
    line: &impl serde::Serialize,
) -> Result<(), String> {
    writeln!(
        transcript,
        "{}",
        serde_json::to_string(line).map_err(|e| e.to_string())?
    )
    .map_err(|e| e.to_string())
}

/// The settle-window finding of one observation point, if its first snapshot moved.
fn finding(s: &Settled) -> Option<Finding> {
    first_delta(&s.first, &s.last).map(|delta| Finding {
        point: s.point.clone(),
        delta,
    })
}

/// The first row where two row sets differ, if any.
fn first_delta(a: &Rows, b: &Rows) -> Option<RowDelta> {
    let keys: BTreeSet<_> = a.keys().chain(b.keys()).collect();
    keys.into_iter().find_map(|key| {
        let (x, y) = (a.get(key), b.get(key));
        (x != y).then(|| RowDelta {
            object: key.0.clone(),
            field: key.1,
            baseline: x.cloned(),
            candidate: y.cloned(),
        })
    })
}

/// Which leg of the differential.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Run {
    /// The ledger baseline, always first.
    Baseline,
    /// The caller's candidate forcing, always second.
    Candidate,
}

impl Run {
    fn as_str(self) -> &'static str {
        match self {
            Self::Baseline => "baseline",
            Self::Candidate => "candidate",
        }
    }
}

/// One differing canonical row. For a floor, `baseline` is the anchor and
/// `candidate` the floor; for a settle-window finding, the first snapshot and the
/// settled one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RowDelta {
    /// The object, its model id when the run created it.
    pub object: String,
    /// The field.
    pub field: &'static str,
    /// The left side's value; `None` when the row is absent there.
    pub baseline: Option<String>,
    /// The right side's value; `None` when the row is absent there.
    pub candidate: Option<String>,
}

/// The first divergence between the two legs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Divergence {
    /// The settled canonical censuses differ at this row.
    Census(RowDelta),
    /// The restool and portal readings of the observe differential differ at this row:
    /// the baseline side is restool's, the candidate side the portal's.
    Observe(RowDelta),
    /// The refusal surfaces differ at this step, and no equivalence class explains it.
    Refusal {
        /// The step's run-scoped sequence number.
        seq: usize,
        /// The step's family.
        family: &'static str,
        /// The step's verb, the model action's name.
        verb: String,
        /// The baseline leg as read from its evidence.
        baseline: String,
        /// The candidate leg as read from its evidence.
        candidate: String,
    },
}

/// Why the differential could not render a comparison.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Incomplete {
    /// An observation point never settled within its budget.
    Unsettled {
        /// The observation point.
        point: String,
        /// The attempts taken.
        attempts: u32,
    },
    /// A leg stopped before its last step (an operator step, aborted unanswered).
    Stopped {
        /// The leg.
        run: Run,
        /// How the walk ended.
        outcome: Outcome,
    },
    /// A leg could not be built or failed outright.
    Failed {
        /// The leg.
        run: Run,
        /// The error.
        error: String,
    },
    /// A leg's teardown left failed steps; they are also on the transcript.
    Teardown {
        /// The leg.
        run: Run,
        /// The failed steps.
        failed: Vec<TeardownRecord>,
    },
}

/// The differential's verdict: a total partition, one variant per run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Verdict {
    /// Settled censuses and refusal surfaces agree, and every first snapshot already
    /// was settled.
    Equal,
    /// They agree once settled, and some first snapshot was not: the report's findings
    /// name the settle window, never a divergence.
    SettleWindow,
    /// The legs diverge.
    Diverged(Divergence),
    /// The board did not settle back to the anchor after a leg's teardown.
    DirtyFloor {
        /// The leg whose teardown left the floor dirty.
        after: Run,
        /// The first row where the floor differs from the anchor.
        first: RowDelta,
    },
    /// The plan creates an object class the census cannot see and the uncounted
    /// allowlist does not name: residue.
    Uncounted(String),
    /// A refusal probe's create was accepted where it must be refused; the object was
    /// destroyed again through the same backend.
    ProbeAccepted {
        /// The first side that accepted it.
        run: Run,
        /// What the create answered.
        created: String,
        /// The same-backend destroy's outcome.
        cleanup: String,
    },
    /// A recreate probe's second create was accepted while the leg's own object of the
    /// family was alive; the extra object was destroyed again through the same backend.
    RecreateAccepted {
        /// The first leg that accepted it.
        run: Run,
        /// What the create answered.
        created: String,
        /// The same-backend destroy's outcome.
        cleanup: String,
    },
    /// No comparison was possible.
    Incomplete(Incomplete),
}

impl Verdict {
    /// Whether the candidate passed.
    #[must_use]
    pub fn pass(&self) -> bool {
        matches!(self, Self::Equal | Self::SettleWindow)
    }
}

/// A settle-window finding: an observation point whose first snapshot differs from
/// its settled one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Finding {
    /// The observation point.
    pub point: String,
    /// The first row that moved between the first snapshot and the settled one.
    pub delta: RowDelta,
}

/// Everything the differential found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Report {
    /// The verdict.
    pub verdict: Verdict,
    /// Settle-window findings, every observation point's.
    pub findings: Vec<Finding>,
    /// Steps whose refusal legs differ in an explained equivalence class.
    pub refusals: Vec<(usize, Equivalence)>,
    /// The object classes the plan creates that the census cannot see, by name.
    pub uncounted: Vec<String>,
    /// Every attempt each completed leg's wire sent, baseline first, for the capture
    /// referee (mc-portal-backend design D10).
    pub attempts: Vec<Vec<Attempt>>,
    /// The observe differential's gate evidence (mc-portal-backend design D19); `None`
    /// when it did not complete.
    pub observe: Option<ObserveEvidence>,
}

/// What the observe differential compared and what it could not.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ObserveEvidence {
    /// The gated family's carried observes compared; empty records that the family's
    /// production path consumes no observation.
    pub family: Vec<String>,
    /// The census columns, as `<kind> <field>`, that restool populates and the portal
    /// leaves empty: gaps until their carry slices land, never compared. The gated
    /// family's named projected-out readings follow them.
    pub gaps: Vec<String>,
}

/// The tap tag of a refusal-probe create through `run`'s backend.
#[must_use]
pub fn probe_tag(run: Run) -> String {
    match run {
        Run::Baseline => "probe-restool".to_owned(),
        Run::Candidate => "probe-portal".to_owned(),
    }
}

/// The tap tag of a recreate-probe create through `run`'s backend.
#[must_use]
pub fn recreate_probe_tag(run: Run) -> String {
    match run {
        Run::Baseline => "recreate-probe-restool".to_owned(),
        Run::Candidate => "recreate-probe-portal".to_owned(),
    }
}

/// The tap tag of declared refusal probe `probe` through `run`'s backend; one bracket per
/// probe, so each lands in a capture file of its own.
#[must_use]
pub fn refusal_probes_tag(run: Run, probe: &str) -> String {
    match run {
        Run::Baseline => format!("refusal-probes-restool-{probe}"),
        Run::Candidate => format!("refusal-probes-portal-{probe}"),
    }
}

/// The tap tag of a dead-open observe through `run`'s backend.
#[must_use]
pub fn dead_open_tag(run: Run) -> String {
    match run {
        Run::Baseline => "deadopen-restool".to_owned(),
        Run::Candidate => "deadopen-portal".to_owned(),
    }
}

/// The tap tag of a lock-probe choreography through `run`'s backend.
#[must_use]
pub fn lock_probe_tag(run: Run) -> String {
    match run {
        Run::Baseline => "lockprobe-restool".to_owned(),
        Run::Candidate => "lockprobe-portal".to_owned(),
    }
}

/// The label the lock probe stamps on its scratch container.
pub const LOCK_PROBE_LABEL: &str = "vlock";

/// The label the lock probe creates its scratch container with, other than
/// [`LOCK_PROBE_LABEL`] so the read-back witnesses the stamp, not the create.
pub const LOCK_PROBE_CREATE_LABEL: &str = "vlock-new";

/// One step of the lock probe's choreography on a scratch child of the root (bead
/// dpaa2-controlplane-lah.28.1), in the order the probe runs them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LockStep {
    /// Creates the scratch container labelled [`LOCK_PROBE_CREATE_LABEL`]; `Ok` carries
    /// its ordinal.
    Create,
    /// Stamps [`LOCK_PROBE_LABEL`] on the scratch container.
    Label(DprcId),
    /// Reads the scratch container's label back; `Ok` carries the label read.
    ReadLabel(DprcId),
    /// Locks the scratch container.
    Lock(DprcId),
    /// Unlocks the scratch container.
    Unlock(DprcId),
    /// Destroys the scratch container.
    Destroy(DprcId),
}

/// The tap tag of an observe-differential read through `run`'s backend.
#[must_use]
pub fn observe_tag(run: Run) -> String {
    match run {
        Run::Baseline => "observe-restool".to_owned(),
        Run::Candidate => "observe-portal".to_owned(),
    }
}

/// A census row's column: the object's kind and the field.
fn column(key: &(String, &'static str)) -> (String, &'static str) {
    let kind = key.0.split('.').next().unwrap_or_default();
    (kind.to_owned(), key.1)
}

/// Whether a canonical value carries no reading.
fn empty(value: &str) -> bool {
    matches!(value, "" | "None" | "{}")
}

/// The two readings over the columns the portal populates, and the gaps: the columns
/// restool populates that the portal leaves empty everywhere. The projection widens on
/// its own as the portal census gains fields.
// ponytail: a portal regression that empties a whole column reads as a gap, not a
// divergence; the named gaps in the gate evidence are where it shows.
fn shared(restool: &Rows, portal: &Rows) -> (Rows, Rows, Vec<String>) {
    let populated = |rows: &Rows| -> BTreeSet<(String, &'static str)> {
        rows.iter()
            .filter(|(_, value)| !empty(value))
            .map(|(key, _)| column(key))
            .collect()
    };
    let (r, p) = (populated(restool), populated(portal));
    let gaps: BTreeSet<_> = r.difference(&p).cloned().collect();
    let keep = |rows: &Rows| -> Rows {
        rows.iter()
            .filter(|(key, _)| !gaps.contains(&column(key)))
            .map(|(key, value)| (key.clone(), value.clone()))
            .collect()
    };
    let named = gaps.iter().map(|(kind, field)| format!("{kind} {field}"));
    (keep(restool), keep(portal), named.collect())
}

/// The live byte-differential of one tapped capture (mc-portal-backend design D15): every
/// frame re-renders byte-identical, and the bucket laws hold.
///
/// # Errors
///
/// Names an incoherent corpus or the first broken law.
pub fn rerender(tap: &Corpus) -> Result<Summary, String> {
    let mut summary = Summary::default();
    summary.add(&diff(tap)?);
    summary.check(tap.steps.len())?;
    Ok(summary)
}

/// The object classes the census cannot see, as `(family, created in the root)`: the
/// root container's residents beyond dpnis, dpmacs, and child containers, and
/// grandchild containers. Kept equal to the census's actual blind spots by
/// [`check_uncounted`].
pub const UNCOUNTED: [(Family, bool); 14] = [
    (Family::Dpbp, true),
    (Family::Dpcon, true),
    (Family::Dpio, true),
    (Family::Dpmcp, true),
    (Family::Dpsw, true),
    (Family::Dpdmux, true),
    (Family::Dpseci, true),
    (Family::Dpaiop, true),
    (Family::Dpci, true),
    (Family::Dpdmai, true),
    (Family::Dpdcei, true),
    (Family::Dprtc, true),
    (Family::Dpdbg, true),
    (Family::Dprc, false),
];

/// Whether the census sees objects of `family` created in the root (`in_root`) or in
/// a child container.
fn counted(family: Family, in_root: bool) -> bool {
    match (family, in_root) {
        (Family::Dpni | Family::Dpmac | Family::Dprc, true) => true,
        (Family::Dprc, false) => false,
        (_, root) => !root,
    }
}

fn class_name((family, in_root): (Family, bool)) -> String {
    let place = if in_root {
        "the root container"
    } else {
        "a child container"
    };
    format!("{family} in {place}")
}

/// The allowlist law, both ways (the 6.1 uncovered law): every class the census
/// cannot see is named in `allowlist`, and every entry is one it cannot see.
///
/// # Errors
///
/// Names an unnamed blind spot or a stale entry.
pub fn check_uncounted(allowlist: &[(Family, bool)]) -> Result<(), String> {
    for class in dpaa2_api::core::family::ALL_FAMILIES
        .into_iter()
        .flat_map(|f| [(f, true), (f, false)])
    {
        let blind = !counted(class.0, class.1);
        if blind && !allowlist.contains(&class) {
            return Err(format!(
                "the census cannot see {} and the allowlist does not name it",
                class_name(class)
            ));
        }
        if !blind && allowlist.contains(&class) {
            return Err(format!(
                "allowlist entry {} is stale: the census sees it",
                class_name(class)
            ));
        }
    }
    Ok(())
}

/// The classes `trace` creates that the census cannot see, by name.
fn uncounted(trace: &MbtTrace, allowlist: &[(Family, bool)]) -> Result<Vec<String>, String> {
    let mut named = BTreeSet::new();
    for index in 0..trace.steps.len() {
        let Some((pre, post)) = states(trace, index) else {
            continue;
        };
        let Some(c) = created_object(pre, post) else {
            continue;
        };
        let in_root = post.objs.get(&c).and_then(|o| o.parent) == Some(ROOT_DPRC);
        if counted(c.fam, in_root) {
            continue;
        }
        if !allowlist.contains(&(c.fam, in_root)) {
            return Err(class_name((c.fam, in_root)));
        }
        named.insert(class_name((c.fam, in_root)));
    }
    Ok(named.into_iter().collect())
}

/// The prompt of an automated walk: nobody answers, so every question aborts.
struct Unattended;

impl Prompt for Unattended {
    fn confirm(&mut self, _question: &str, _skippable: bool) -> Decision {
        Decision::Abort
    }

    fn note(&mut self, _text: &str) {}
}

/// One leg's marker line on the transcript.
#[derive(serde::Serialize)]
struct LegRecord<'a> {
    kind: &'a str,
    run: &'a str,
    southbound: String,
}

/// A leg's wire port: the primitives it actuates and the frames it carried.
pub trait LegWire: WireControl + CaptureSource {}

impl<T: WireControl + CaptureSource> LegWire for T {}

/// A family leg's carried observes, each named with its typed reading rendered, and
/// its named projected-out gaps.
pub type FamilyReads = (Vec<(String, String)>, Vec<String>);

/// The board seams one differential drives.
pub struct Seams<'a> {
    /// Builds the wire port for a forcing.
    pub build: &'a mut dyn FnMut(Southbound) -> Result<Box<dyn LegWire>, String>,
    /// The fixed instrument: restool's census walk, for both legs.
    pub observe: &'a mut dyn FnMut() -> Result<Census, String>,
    /// The observe differential's root census through restool (`Run::Baseline`) or the
    /// portal (`Run::Candidate`).
    pub census: &'a mut dyn FnMut(Run) -> Result<Census, String>,
    /// The gated family's carried observes through either backend, each named with its
    /// typed reading rendered (empty when the family's production path consumes none),
    /// and the family's named projected-out gaps: readings its production path consumes
    /// but the differential never compares, named in the evidence.
    pub family: &'a mut dyn FnMut(Run) -> Result<FamilyReads, String>,
    /// One observe of the gated family's object with this board id through `run`'s
    /// backend: `Ok` renders an accepted observe, `Err` the refusal, verbatim.
    pub dead_open: &'a mut dyn FnMut(Run, u32) -> Result<String, String>,
    /// One lock-probe step through `run`'s backend: `Ok` carries the step's reading (see
    /// [`LockStep`]), `Err` the refusal, verbatim.
    pub lock_probe: &'a mut dyn FnMut(Run, LockStep) -> Result<String, String>,
    /// One declared refusal probe's portal frame: `Ok` renders an answer, `Err` the
    /// refusal, verbatim.
    pub fire_probe: &'a mut dyn FnMut(ProbeAct) -> Result<String, String>,
    /// Read-backs and sysfs; a declared probe's restool leg runs through `exec`.
    pub io: &'a mut dyn BoardIo,
    /// The JSON-lines transcript every step and observation lands in.
    pub transcript: &'a mut dyn std::io::Write,
    /// The capture tap, one bracket per leg; `None` runs untapped.
    pub recorder: Option<&'a mut dyn Recorder>,
}

/// One differential's inputs.
#[derive(Debug, Clone, Copy)]
pub struct Differential<'a> {
    /// The plan both legs run.
    pub trace: &'a MbtTrace,
    /// The run's declared traffic class.
    pub run: RunClass,
    /// The candidate leg's forcing (`Route { family, backend }` for a campaign step).
    pub candidate: Southbound,
    /// The settle budget for every observation point.
    pub budget: SettleBudget,
    /// The uncounted allowlist; [`UNCOUNTED`] on the board.
    pub uncounted: &'a [(Family, bool)],
    /// The trace's own creates' restool flags, the same for both legs (mc-portal-backend design D8).
    pub create_args: &'a CreateArgs,
    /// A create both backends must refuse, `(family, flags)`, probed at sitting start.
    pub probe: Option<(Family, &'a [String])>,
    /// The ruled destroyed-object probe (bead dpaa2-controlplane-teb.9, ruling R-3.3-2):
    /// after each leg's teardown, one observe of the dead gated-family id through that
    /// leg's own backend, which must refuse; the tap bracket banks the MC status frames.
    pub dead_open: bool,
    /// The lock probe (bead dpaa2-controlplane-lah.28.1): after each leg's teardown, a
    /// scratch container created, labelled, read back, locked, unlocked, and destroyed
    /// through that leg's own backend; the tap bracket banks the frames.
    pub lock_probe: bool,
    /// The recreate probe (tier-c-families design D5, D6): after each leg's walk and before
    /// its teardown, one more CUE-shaped create of this family through the leg's own
    /// backend, which must refuse while the walk's object is alive.
    pub recreate_probe: Option<Family>,
    /// The declared refusal probes of this family (tier-c-families design D3; ruling R-7.1-1
    /// on bead dpaa2-controlplane-lvt1.16), fired once at sitting start.
    pub refusal_probes: Option<Family>,
}

/// What one completed leg left.
struct LegResult {
    records: Vec<StepRecord>,
    observed: Settled,
    floor: Settled,
    recreate: Option<Recreated>,
}

/// One leg's recreate-probe create.
#[derive(Clone)]
struct Recreated {
    /// The create's outcome, verbatim.
    outcome: String,
    /// `(created, cleanup)` when the create was accepted.
    accepted: Option<(String, String)>,
}

/// Runs the differential.
///
/// # Errors
///
/// Fails only on a transcript write failure; every board outcome is a [`Verdict`].
pub fn run(d: &Differential<'_>, seams: &mut Seams<'_>) -> Result<Report, String> {
    let mut report = Report {
        verdict: Verdict::Equal,
        findings: Vec::new(),
        refusals: Vec::new(),
        uncounted: Vec::new(),
        attempts: Vec::new(),
        observe: None,
    };
    // A blind spot is known before the board is touched.
    match uncounted(d.trace, d.uncounted) {
        Ok(named) => report.uncounted = named,
        Err(class) => {
            report.verdict = Verdict::Uncounted(class);
            return Ok(report);
        }
    }
    let anchor = match settle("anchor", seams.observe, d.budget, seams.transcript)? {
        Ok(anchor) => anchor,
        Err(why) => {
            report.verdict = Verdict::Incomplete(why);
            return Ok(report);
        }
    };
    report.findings.extend(finding(&anchor));
    let mut probed = match d.probe {
        Some(probe) => refusal_probe(seams, d.candidate, probe)?,
        None => Ok(None),
    };
    if let (Ok(None), Some(family)) = (&probed, d.refusal_probes) {
        probed = declared_probes(seams, family)?;
    }
    match probed {
        Ok(None) => {}
        Ok(Some(accepted)) => {
            report.verdict = accepted;
            return Ok(report);
        }
        Err(why) => {
            report.verdict = Verdict::Incomplete(why);
            return Ok(report);
        }
    }
    let observed = match observe_differential(d, seams, &mut report.observe)? {
        Ok(observed) => observed,
        Err(why) => {
            report.verdict = Verdict::Incomplete(why);
            return Ok(report);
        }
    };
    let mut legs = Vec::new();
    let mut recreated = Vec::new();
    for (run, forcing) in [
        (Run::Baseline, Southbound::Ledger),
        (Run::Candidate, d.candidate),
    ] {
        let leg = match leg(d, seams, run, forcing)? {
            Ok(leg) => leg,
            Err(why) => {
                report.verdict = Verdict::Incomplete(why);
                return Ok(report);
            }
        };
        if let Some(accepted) = recreate_verdict(d, seams, &mut recreated, run, &leg)? {
            report.verdict = accepted;
            return Ok(report);
        }
        report
            .findings
            .extend([&leg.observed, &leg.floor].into_iter().filter_map(finding));
        if let Some(first) = first_delta(&anchor.last, &leg.floor.last) {
            report.verdict = Verdict::DirtyFloor { after: run, first };
            return Ok(report);
        }
        report.attempts.push(
            leg.records
                .iter()
                .flat_map(|r| r.attempts.clone())
                .collect(),
        );
        legs.push(leg);
    }
    let (b, c) = (&legs[0], &legs[1]);
    let divergence = refusal_divergence(d.trace, &b.records, &c.records, &mut report.refusals)
        .or_else(|| {
            first_delta(
                &canonical(&b.observed.last, &renames(d.trace, &b.records)),
                &canonical(&c.observed.last, &renames(d.trace, &c.records)),
            )
            .map(Divergence::Census)
        })
        .or(observed);
    report.verdict = match divergence {
        Some(divergence) => Verdict::Diverged(divergence),
        None if report.findings.is_empty() => Verdict::Equal,
        None => Verdict::SettleWindow,
    };
    Ok(report)
}

/// The refusal probe: one create through restool and through the candidate, each under
/// its own tap bracket, both of which must refuse. One `refusal-probe` transcript line
/// keeps both refusals verbatim, the DPC-boundary evidence; they differ in text by
/// construction (restool's stderr against the portal's typed status), so they are never
/// equated. A side that accepts fails the run, its object destroyed at once through the
/// same backend; a transport failure is no refusal and leaves the run incomplete. The
/// probe's portal attempts are not journaled; the tap brackets carry its frames.
fn refusal_probe(
    seams: &mut Seams<'_>,
    candidate: Southbound,
    (family, flags): (Family, &[String]),
) -> Result<Result<Option<Verdict>, Incomplete>, String> {
    let step = Primitive::Create {
        family,
        container: ROOT_CONTAINER,
        flags: Some(RestoolCreateFlags::new(flags.to_vec())),
        shape: None,
    };
    let mut sides = Vec::new();
    let mut accepted = None;
    let mut cleanup = Vec::new();
    for (run, forcing) in [
        (Run::Baseline, Southbound::Ledger),
        (Run::Candidate, candidate),
    ] {
        let wire = match (seams.build)(forcing) {
            Ok(wire) => wire,
            Err(error) => return Ok(Err(Incomplete::Failed { run, error })),
        };
        let mut out = None;
        let mut bracket = || out = Some(wire.actuate(&step).outcome);
        match seams.recorder.as_mut() {
            Some(recorder) => {
                if let Err(error) = recorder.step(&probe_tag(run), &mut bracket) {
                    return Ok(Err(Incomplete::Failed { run, error }));
                }
            }
            None => bracket(),
        }
        let outcome = out.expect("the bracket ran the probe");
        if let Err(e) = &outcome {
            let error = format!("probe transport: {e}");
            return Ok(Err(Incomplete::Failed { run, error }));
        }
        if let Ok(Ok(applied)) = &outcome {
            let undone = match applied {
                Applied::Created(object) => render_outcome(
                    &wire
                        .actuate(&Primitive::Destroy { object: *object })
                        .outcome,
                ),
                Applied::Done => "nothing created to destroy".to_owned(),
            };
            cleanup.push(format!("{}: {undone}", run.as_str()));
            accepted.get_or_insert((run, render_outcome(&outcome), undone));
        }
        sides.push(render_outcome(&outcome));
    }
    write_line(
        seams.transcript,
        &serde_json::json!({
            "kind": "refusal-probe",
            "primitive": format!("{step:?}"),
            "restool": sides[0],
            "portal": sides[1],
            "pass": accepted.is_none(),
            "cleanup": cleanup,
            "attempts": "untracked; the probe tap brackets carry the frames",
        }),
    )?;
    Ok(Ok(accepted.map(|(run, created, cleanup)| {
        Verdict::ProbeAccepted {
            run,
            created,
            cleanup,
        }
    })))
}

/// The declared refusal probes of `family` (tier-c-families design D3; ruling R-7.1-1 on
/// bead dpaa2-controlplane-lvt1.16): each fires on the legs its declaration names, each leg
/// under its own tap bracket, and one `declared-refusal-probe` line per probe keeps each
/// leg's outcome verbatim. A declared leg that accepts fails the run; an unknown-expected
/// probe banks either outcome. The status verdict is refereed at the tap over the banked
/// brackets ([`crate::board::refusal::referee_probe`]).
fn declared_probes(
    seams: &mut Seams<'_>,
    family: Family,
) -> Result<Result<Option<Verdict>, Incomplete>, String> {
    let probes = match refusal_probes(family) {
        Ok(probes) => probes,
        Err(error) => {
            let run = Run::Candidate;
            return Ok(Err(Incomplete::Failed { run, error }));
        }
    };
    for probe in &probes {
        let mut sides = Vec::new();
        for run in [Run::Baseline, Run::Candidate] {
            let argv = probe.restool.as_ref();
            if run == Run::Baseline && argv.is_none() {
                continue;
            }
            let (io, fire) = (&mut *seams.io, &mut *seams.fire_probe);
            let mut out = None;
            let mut bracket = || {
                out = Some(match argv {
                    Some(argv) if run == Run::Baseline => match io.exec(argv) {
                        (Some(0), text) => Ok(Ok(text)),
                        (Some(code), text) => Ok(Err(format!("exit {code}: {text}"))),
                        (None, text) => Err(format!("restool never exited: {text}")),
                    },
                    _ => Ok(fire(probe.act)),
                });
            };
            match seams.recorder.as_mut() {
                Some(recorder) => {
                    let tag = refusal_probes_tag(run, &probe.id);
                    if let Err(error) = recorder.step(&tag, &mut bracket) {
                        return Ok(Err(Incomplete::Failed { run, error }));
                    }
                }
                None => bracket(),
            }
            match out.expect("the bracket ran the probe") {
                Ok(outcome) => sides.push((run, outcome)),
                Err(e) => {
                    let error = format!("refusal probe {} transport: {e}", probe.id);
                    return Ok(Err(Incomplete::Failed { run, error }));
                }
            }
        }
        let side = |run| {
            sides
                .iter()
                .find(|(r, _)| *r == run)
                .map(|(_, Ok(text) | Err(text))| text.clone())
        };
        let accepted = (probe.expected != ExpectedStatus::Unknown)
            .then(|| sides.iter().find(|(_, outcome)| outcome.is_ok()))
            .flatten();
        let expected = match probe.expected {
            ExpectedStatus::Status(status) => format!("{:#x}", status.code()),
            ExpectedStatus::Unknown => "unknown".to_owned(),
        };
        write_line(
            seams.transcript,
            &serde_json::json!({
                "kind": "declared-refusal-probe",
                "family": family.as_str(),
                "probe": probe.id,
                "verb": probe.verb,
                "expected": expected,
                "restool": side(Run::Baseline),
                "portal": side(Run::Candidate),
                "pass": accepted.is_none(),
                "attempts": "untracked; the probe tap brackets carry the frames",
            }),
        )?;
        // No automatic cleanup: S2 is attended (ruling R-7.1-2 on bead
        // dpaa2-controlplane-lvt1.16), the operator removes the stray named here.
        if let Some((run, Ok(created))) = accepted {
            return Ok(Ok(Some(Verdict::ProbeAccepted {
                run: *run,
                created: created.clone(),
                cleanup: format!("none; probe {} left it for the operator", probe.id),
            })));
        }
    }
    Ok(Ok(None))
}

/// The observe differential (mc-portal-backend design D19): the root census and the gated
/// family's carried observes, read through restool and through the portal, each under
/// the tap. Returns the first divergence over the shared projection.
fn observe_differential(
    d: &Differential<'_>,
    seams: &mut Seams<'_>,
    evidence: &mut Option<ObserveEvidence>,
) -> Result<Result<Option<Divergence>, Incomplete>, String> {
    // The tap proves itself before the first bracket, as before each leg.
    if let Some(recorder) = seams.recorder.as_mut()
        && let Err(error) = recorder.preamble()
    {
        let run = Run::Baseline;
        return Ok(Err(Incomplete::Failed { run, error }));
    }
    let mut reads = Vec::new();
    for run in [Run::Baseline, Run::Candidate] {
        let point = observe_tag(run);
        let (census, family) = (&mut *seams.census, &mut *seams.family);
        let transcript = &mut *seams.transcript;
        let mut read = || -> Result<_, String> {
            let settled = settle(&point, &mut || census(run), d.budget, transcript)?;
            Ok((settled, family(run)))
        };
        let mut out = None;
        let mut bracket = || out = Some(read());
        match seams.recorder.as_mut() {
            Some(recorder) => {
                if let Err(error) = recorder.step(&point, &mut bracket) {
                    return Ok(Err(Incomplete::Failed { run, error }));
                }
            }
            None => bracket(),
        }
        let (settled, family) = out.expect("the bracket ran the read")?;
        let census = match settled {
            Ok(settled) => settled.last,
            Err(why) => return Ok(Err(why)),
        };
        let family = match family {
            Ok(family) => family,
            Err(error) => return Ok(Err(Incomplete::Failed { run, error })),
        };
        reads.push((census, family));
    }
    let (restool, portal) = (&reads[0], &reads[1]);
    let (r, p, mut gaps) = shared(&restool.0, &portal.0);
    gaps.extend(restool.1.1.iter().cloned());
    let family = restool.1.0.iter().map(|(name, _)| name.clone()).collect();
    let recorded = evidence.insert(ObserveEvidence { family, gaps });
    write_line(
        seams.transcript,
        &serde_json::json!({
            "kind": "observe-differential",
            "family": recorded.family,
            "gaps": recorded.gaps,
        }),
    )?;
    let named = |reads: &[(String, String)]| -> Rows {
        reads
            .iter()
            .map(|(name, reading)| ((name.clone(), "reading"), reading.clone()))
            .collect()
    };
    Ok(Ok(first_delta(&r, &p)
        .or_else(|| first_delta(&named(&restool.1.0), &named(&portal.1.0)))
        .map(Divergence::Observe)))
}

/// Drives one leg, observes it settled, tears it down, and settles the floor.
fn leg(
    d: &Differential<'_>,
    seams: &mut Seams<'_>,
    run: Run,
    forcing: Southbound,
) -> Result<Result<LegResult, Incomplete>, String> {
    write_line(
        seams.transcript,
        &LegRecord {
            kind: "leg",
            run: run.as_str(),
            southbound: forcing.to_string(),
        },
    )?;
    let wire = match (seams.build)(forcing) {
        Ok(wire) => wire,
        Err(error) => return Ok(Err(Incomplete::Failed { run, error })),
    };
    let cfg = DriveConfig {
        run: d.run,
        learning: false,
        southbound: forcing,
        complete: true,
        rebind_settles: d.budget.max_attempts,
    };
    let mut records = Vec::new();
    let walked = drive_trace_records(
        d.trace,
        cfg,
        d.create_args,
        &*wire,
        seams.io,
        &mut Unattended,
        seams.transcript,
        Witness {
            records: &mut records,
            captures: &*wire,
            recorder: seams
                .recorder
                .as_mut()
                .map(|r| &mut **r as &mut dyn Recorder),
        },
    );
    let mut stop = match walked {
        Ok(Outcome::Completed) => None,
        Ok(outcome) => Some(Incomplete::Stopped { run, outcome }),
        Err(error) => Some(Incomplete::Failed { run, error }),
    };
    let observed = if stop.is_none() {
        match settle(run.as_str(), seams.observe, d.budget, seams.transcript)? {
            Ok(settled) => Some(settled),
            Err(why) => {
                stop = Some(why);
                None
            }
        }
    } else {
        None
    };
    // Teardown always runs, whatever the walk left.
    let plan = match teardown::plan(d.trace, &records) {
        Ok(plan) => plan,
        Err(error) => {
            return Ok(Err(stop.unwrap_or(Incomplete::Failed { run, error })));
        }
    };
    // The walk's objects are still alive here; teardown then removes them as residue.
    let mut recreate = None;
    if let (Some(family), None) = (d.recreate_probe, &stop) {
        match recreate_probe(seams, run, family, &plan, &*wire) {
            Ok(side) => recreate = Some(side),
            Err(why) => stop = Some(why),
        }
    }
    let torn = teardown::walk(
        &plan,
        &*wire,
        seams.io,
        d.budget.max_attempts,
        seams.transcript,
    )?;
    if let Some(why) = stop {
        return Ok(Err(why));
    }
    if let teardown::Outcome::Incomplete(failed) = torn {
        return Ok(Err(Incomplete::Teardown { run, failed }));
    }
    let point = format!("floor after {}", run.as_str());
    let floor = match settle(&point, seams.observe, d.budget, seams.transcript)? {
        Ok(floor) => floor,
        Err(why) => return Ok(Err(why)),
    };
    if d.dead_open
        && let Err(why) = dead_open(seams, d.candidate, run, &plan)?
    {
        return Ok(Err(why));
    }
    if d.lock_probe
        && let Err(why) = lock_probe(seams, run)?
    {
        return Ok(Err(why));
    }
    Ok(Ok(LegResult {
        records,
        observed: observed.unwrap_or_else(|| floor.clone()),
        floor,
        recreate,
    }))
}

/// Banks a leg's recreate-probe side, writes the one `recreate-probe` line once both legs
/// are in or one accepted, and returns the verdict of an accepted create.
fn recreate_verdict(
    d: &Differential<'_>,
    seams: &mut Seams<'_>,
    recreated: &mut Vec<(Run, Recreated)>,
    run: Run,
    leg: &LegResult,
) -> Result<Option<Verdict>, String> {
    let (Some(family), Some(side)) = (d.recreate_probe, &leg.recreate) else {
        return Ok(None);
    };
    recreated.push((run, side.clone()));
    if side.accepted.is_some() || run == Run::Candidate {
        recreate_line(seams.transcript, family, recreated)?;
    }
    Ok(side
        .accepted
        .clone()
        .map(|(created, cleanup)| Verdict::RecreateAccepted {
            run,
            created,
            cleanup,
        }))
}

/// The recreate probe (tier-c-families design D5, D6): one more create of `family`, shaped
/// from the CUE create operands, through the leg's own backend under its own tap bracket,
/// while the walk's object of that family is still alive. The MC status it refuses with is
/// banked, never pinned. An accepted create is destroyed at once through the same backend;
/// a transport failure is no refusal and leaves the run incomplete.
fn recreate_probe(
    seams: &mut Seams<'_>,
    run: Run,
    family: Family,
    plan: &teardown::Plan,
    wire: &dyn LegWire,
) -> Result<Recreated, Incomplete> {
    // A second create on a board without the first would pass falsely.
    if !plan.ladders.iter().any(|l| l.object.family() == family) {
        let error = format!("recreate-probe: the walk left no live {family} to recreate");
        return Err(Incomplete::Failed { run, error });
    }
    let shape = match tier_c_shape(family) {
        Ok(Some(shape)) => shape,
        Ok(None) => {
            let error = format!("recreate-probe: no CUE create shape for {family}");
            return Err(Incomplete::Failed { run, error });
        }
        Err(error) => return Err(Incomplete::Failed { run, error }),
    };
    let step = Primitive::Create {
        family,
        container: ROOT_CONTAINER,
        flags: None,
        shape: Some(shape),
    };
    let mut out = None;
    let mut bracket = || out = Some(wire.actuate(&step).outcome);
    match seams.recorder.as_mut() {
        Some(recorder) => {
            if let Err(error) = recorder.step(&recreate_probe_tag(run), &mut bracket) {
                return Err(Incomplete::Failed { run, error });
            }
        }
        None => bracket(),
    }
    let outcome = out.expect("the bracket ran the probe");
    if let Err(e) = &outcome {
        let error = format!("recreate probe transport: {e}");
        return Err(Incomplete::Failed { run, error });
    }
    let accepted = match &outcome {
        Ok(Ok(Applied::Created(object))) => Some(render_outcome(
            &wire
                .actuate(&Primitive::Destroy { object: *object })
                .outcome,
        )),
        Ok(Ok(Applied::Done)) => Some("nothing created to destroy".to_owned()),
        _ => None,
    };
    Ok(Recreated {
        outcome: render_outcome(&outcome),
        accepted: accepted.map(|cleanup| (render_outcome(&outcome), cleanup)),
    })
}

/// The one `recreate-probe` transcript line: each probed leg's outcome verbatim, never
/// equated (restool's stderr against the portal's typed status).
fn recreate_line(
    transcript: &mut dyn std::io::Write,
    family: Family,
    sides: &[(Run, Recreated)],
) -> Result<(), String> {
    let side = |run| {
        sides
            .iter()
            .find(|(r, _)| *r == run)
            .map(|(_, s)| s.outcome.clone())
    };
    let cleanup: Vec<_> = sides
        .iter()
        .filter_map(|(run, s)| {
            s.accepted
                .as_ref()
                .map(|(_, c)| format!("{}: {c}", run.as_str()))
        })
        .collect();
    write_line(
        transcript,
        &serde_json::json!({
            "kind": "recreate-probe",
            "family": family.as_str(),
            "restool": side(Run::Baseline),
            "portal": side(Run::Candidate),
            "pass": cleanup.is_empty(),
            "cleanup": cleanup,
            "attempts": "untracked; the probe tap brackets carry the frames",
        }),
    )
}

/// The destroyed-object probe (bead dpaa2-controlplane-teb.9, ruling R-3.3-2): one observe
/// of the leg's torn-down gated-family object through the leg's own backend, under its own
/// tap bracket, which must refuse. One `dead-open` transcript line keeps the outcome
/// verbatim. An accepted observe fails the leg, as does a trace that created no object of
/// the gated family.
fn dead_open(
    seams: &mut Seams<'_>,
    candidate: Southbound,
    run: Run,
    plan: &teardown::Plan,
) -> Result<Result<(), Incomplete>, String> {
    let Southbound::Route { family, .. } = candidate else {
        let error = format!("dead-open needs a routed candidate, not {candidate}");
        return Ok(Err(Incomplete::Failed { run, error }));
    };
    // Ladders run newest first, so this is the trace's last create of the family.
    let Some(object) = plan
        .ladders
        .iter()
        .map(|l| l.object)
        .find(|o| o.family() == family)
    else {
        let error = format!("dead-open: the trace created no {family} to open after teardown");
        return Ok(Err(Incomplete::Failed { run, error }));
    };
    let mut out = None;
    let mut bracket = || out = Some((seams.dead_open)(run, object.ordinal()));
    match seams.recorder.as_mut() {
        Some(recorder) => {
            if let Err(error) = recorder.step(&dead_open_tag(run), &mut bracket) {
                return Ok(Err(Incomplete::Failed { run, error }));
            }
        }
        None => bracket(),
    }
    let outcome = out.expect("the bracket ran the dead open");
    let (Ok(text) | Err(text)) = &outcome;
    write_line(
        seams.transcript,
        &serde_json::json!({
            "kind": "dead-open",
            "run": run.as_str(),
            "object": object.to_string(),
            "outcome": text,
        }),
    )?;
    Ok(match outcome {
        Ok(detail) => Err(Incomplete::Failed {
            run,
            error: format!("dead open of {object} accepted: {detail}"),
        }),
        Err(_) => Ok(()),
    })
}

/// The lock probe (bead dpaa2-controlplane-lah.28.1): the six [`LockStep`]s on a scratch
/// child of the root through the leg's own backend, under one tap bracket, and one
/// `lock-probe` transcript line keeping every step's outcome verbatim. Unlike the dead
/// open, no step outcome fails the leg: parity between the legs' lines is judged at
/// banking, not here. A failed create skips the rest. A scratch container the probe
/// could not destroy lands a `lock-probe-stranded` line naming it for the operator.
fn lock_probe(seams: &mut Seams<'_>, run: Run) -> Result<Result<(), Incomplete>, String> {
    let mut out = None;
    let probe = &mut *seams.lock_probe;
    let mut bracket = || out = Some(lock_choreography(&mut |step| probe(run, step)));
    match seams.recorder.as_mut() {
        Some(recorder) => {
            if let Err(error) = recorder.step(&lock_probe_tag(run), &mut bracket) {
                return Ok(Err(Incomplete::Failed { run, error }));
            }
        }
        None => bracket(),
    }
    let probed = out.expect("the bracket ran the lock probe");
    let scratch = probed.scratch.map(|id| id.to_string());
    write_line(
        seams.transcript,
        &serde_json::json!({
            "kind": "lock-probe",
            "run": run.as_str(),
            "scratch": scratch,
            "steps": probed.steps,
            "label_readback": probed.readback,
        }),
    )?;
    if let (Some(scratch), Some(locked)) = (scratch, probed.stranded) {
        let unlock = if locked {
            format!("restool dprc set-locked {scratch} --locked=0; ")
        } else {
            String::new()
        };
        write_line(
            seams.transcript,
            &serde_json::json!({
                "kind": "lock-probe-stranded",
                "run": run.as_str(),
                "scratch": scratch,
                "locked": locked,
                "cleanup": format!("{unlock}restool dprc destroy {scratch}"),
            }),
        )?;
    }
    Ok(Ok(()))
}

/// What one leg's lock probe left.
struct LockProbed {
    /// The scratch container, when the create took.
    scratch: Option<DprcId>,
    /// Each [`LockStep`]'s outcome in order: `ok`, the refusal, a label `mismatch`, or
    /// `skipped`.
    steps: Vec<String>,
    /// The label the read-back returned.
    readback: Option<String>,
    /// `Some(locked)` when the scratch container survives the probe.
    stranded: Option<bool>,
}

/// Runs the six [`LockStep`]s through `step`.
fn lock_choreography(step: &mut dyn FnMut(LockStep) -> Result<String, String>) -> LockProbed {
    let created = step(LockStep::Create).and_then(|ordinal| {
        ordinal
            .parse()
            .map(DprcId::new)
            .map_err(|e| format!("scratch ordinal `{ordinal}`: {e}"))
    });
    let id = match created {
        Ok(id) => id,
        Err(error) => {
            let mut steps = vec![error];
            steps.resize(6, "skipped".to_owned());
            return LockProbed {
                scratch: None,
                steps,
                readback: None,
                stranded: None,
            };
        }
    };
    let render = |r: &Result<String, String>| match r {
        Ok(_) => "ok".to_owned(),
        Err(e) => e.clone(),
    };
    let label = step(LockStep::Label(id));
    let read = step(LockStep::ReadLabel(id));
    let lock = step(LockStep::Lock(id));
    let unlock = step(LockStep::Unlock(id));
    let destroy = step(LockStep::Destroy(id));
    let read_outcome = match &read {
        Ok(text) if text != LOCK_PROBE_LABEL => {
            format!("mismatch: read `{text}`, stamped `{LOCK_PROBE_LABEL}`")
        }
        _ => render(&read),
    };
    let locked = lock.is_ok() && unlock.is_err();
    LockProbed {
        scratch: Some(id),
        steps: vec![
            "ok".to_owned(),
            render(&label),
            read_outcome,
            render(&lock),
            render(&unlock),
            render(&destroy),
        ],
        readback: read.ok(),
        stranded: (locked || destroy.is_err()).then_some(locked),
    }
}

/// The first step whose refusal legs no equivalence class explains; explained
/// non-equal classes are collected into `explained`.
fn refusal_divergence(
    trace: &MbtTrace,
    baseline: &[StepRecord],
    candidate: &[StepRecord],
    explained: &mut Vec<(usize, Equivalence)>,
) -> Option<Divergence> {
    for (b, c) in baseline.iter().zip(candidate) {
        let read = |r: &StepRecord| r.actuated.as_deref().map(Leg::of);
        let (lb, lc) = (read(b), read(c));
        let verdict = match (&lb, &lc) {
            (Some(x), Some(y)) => classify(x, y),
            (None, None) => Some(Equivalence::Equal),
            _ => None,
        };
        match verdict {
            Some(Equivalence::Equal) => {}
            Some(other) => explained.push((b.index, other)),
            None => {
                let (family, verb) = shape(&trace.steps[b.index].action);
                return Some(Divergence::Refusal {
                    seq: b.index,
                    family,
                    verb,
                    baseline: format!("{lb:?}"),
                    candidate: format!("{lc:?}"),
                });
            }
        }
    }
    None
}

/// A step's family and verb, as the trace vocabulary names them.
fn shape(action: &ModelAction) -> (&'static str, String) {
    let family = match action {
        ModelAction::CreateObject { fam, .. } => *fam,
        ModelAction::CreateContainer { .. } => Family::Dprc,
        _ => action.refs().first().map_or(Family::Dprc, |r| r.fam),
    };
    let title = format!("{action:?}");
    let verb = title
        .split([' ', '{'])
        .next()
        .unwrap_or_default()
        .to_owned();
    (family.as_str(), verb)
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::rc::Rc;

    use dpaa2_api::contract::{Actuated, Applied, Primitive};
    use dpaa2_api::core::model::{
        DpmacId, DpniId, LinkType, MacAddr, ObjectRef, ObservedDpmac, ObservedDpni,
    };
    use dpaa2_api::core::types::ConstructName;
    use dpaa2_mc::Backend;

    use super::*;
    use crate::board::adapter::{BindView, MbtStep, ObjRef, ObjView};
    use crate::board::driver::RestoolRun;
    use crate::board::safety::TrafficClass;

    /// What the fake MC seeds into the candidate leg.
    #[derive(Clone, Copy, PartialEq, Eq)]
    enum Seed {
        /// Nothing: the candidate behaves as the baseline.
        None,
        /// Created objects show only after this many observations.
        Latency(u32),
        /// Created dpnis read back a MAC the baseline's do not.
        Mac,
        /// Created dpnis' netdev changes on every observation.
        Churn,
        /// Destroys report success and leave the object.
        Leak,
        /// Creates are refused with an MC status.
        Refuse,
        /// The probe create is refused as the portal's errno-only answer.
        Ambiguous,
        /// A shaped second create of a live family is accepted, not refused.
        RecreateAccepted,
        /// A shaped create fails in transport.
        RecreateTransport,
    }

    /// The fake board both wires and the observer share.
    #[derive(Default)]
    struct World {
        /// Created object -> (observation count it shows from, seeded MAC, churns).
        objects: BTreeMap<ObjectRef, (u32, bool, bool)>,
        observations: u32,
        next: u32,
        /// Each shaped create's family and whether one of that family was alive then.
        recreates: Vec<(Family, bool)>,
        /// Each destroy, with the seed of the wire that sent it.
        destroyed: Vec<(Seed, ObjectRef)>,
    }

    /// A wire over the shared world; `seed` applies when it was built for the
    /// candidate forcing.
    struct FakeMc {
        world: Rc<RefCell<World>>,
        seed: Seed,
    }

    impl WireControl for FakeMc {
        fn actuate(&self, step: &Primitive) -> Actuated {
            let mut w = self.world.borrow_mut();
            let outcome = match step {
                // The fake DPC defines no dpmac 11: both backends refuse it.
                Primitive::Create {
                    flags: Some(flags), ..
                } if flags.as_slice() == ["--mac-id=11"] => {
                    let refusal = if self.seed == Seed::Ambiguous {
                        dpaa2_api::core::error::Error::PortalAmbiguous {
                            errno: 19,
                            status: Some(0x0c),
                        }
                    } else {
                        dpaa2_api::core::error::Error::McStatus { status: 0x8 }
                    };
                    return Actuated {
                        outcome: Ok(Err(refusal)),
                        evidence: Vec::new(),
                    };
                }
                // Shaped creates are the recreate probe's: the fake refuses a second
                // object of a live family, as a singleton would.
                Primitive::Create {
                    family,
                    shape: Some(_),
                    ..
                } => {
                    let alive = w.objects.keys().any(|o| o.family() == *family);
                    w.recreates.push((*family, alive));
                    if self.seed == Seed::RecreateTransport {
                        return Actuated {
                            outcome: Err(dpaa2_api::core::error::Error::Backend(
                                "portal gone".to_owned(),
                            )),
                            evidence: Vec::new(),
                        };
                    }
                    if alive && self.seed != Seed::RecreateAccepted {
                        return Actuated {
                            outcome: Ok(Err(dpaa2_api::core::error::Error::McStatus {
                                status: 0x4,
                            })),
                            evidence: Vec::new(),
                        };
                    }
                    w.next += 1;
                    let obj = ObjectRef::new(*family, w.next);
                    w.objects.insert(obj, (0, false, false));
                    Applied::Created(obj)
                }
                Primitive::Create { .. } if self.seed == Seed::Refuse => {
                    return Actuated {
                        outcome: Ok(Err(dpaa2_api::core::error::Error::McStatus { status: 0x4 })),
                        evidence: Vec::new(),
                    };
                }
                Primitive::Create { family, .. } => {
                    w.next += 1;
                    let obj = ObjectRef::new(*family, w.next);
                    let shows = w.observations
                        + match self.seed {
                            Seed::Latency(k) => k,
                            _ => 0,
                        };
                    w.objects.insert(
                        obj,
                        (shows, self.seed == Seed::Mac, self.seed == Seed::Churn),
                    );
                    Applied::Created(obj)
                }
                Primitive::Destroy { object } => {
                    w.destroyed.push((self.seed, *object));
                    if self.seed != Seed::Leak {
                        w.objects.remove(object);
                    }
                    Applied::Done
                }
                _ => Applied::Done,
            };
            Actuated {
                outcome: Ok(Ok(outcome)),
                evidence: Vec::new(),
            }
        }
    }

    fn observe(world: &Rc<RefCell<World>>) -> Census {
        let mut w = world.borrow_mut();
        w.observations += 1;
        let now = w.observations;
        let dpnis = w
            .objects
            .iter()
            .filter(|(o, (shows, ..))| o.family() == Family::Dpni && *shows < now)
            .map(|(o, &(_, mac, churn))| ObservedDpni {
                id: DpniId::new(o.ordinal()),
                label: None,
                connected_to: None,
                mac: mac.then(|| dpaa2_api::core::model::MacAddr::new([2, 0, 0, 0, 0, 9])),
                netdev: churn.then(|| format!("eth{now}")),
                attributes: BTreeMap::new(),
                cfg_observation: None,
            })
            .collect();
        Census {
            topology: ObservedTopology {
                dpnis,
                dpmacs: Vec::new(),
            },
            containers: BTreeMap::new(),
        }
    }

    impl CaptureSource for FakeMc {
        fn drain_captures(&self) -> Vec<dpaa2_trace::Capture> {
            Vec::new()
        }
    }

    /// Board double: empty read-backs, no driver bound anywhere.
    struct Quiet;

    impl BoardIo for Quiet {
        fn restool(&mut self, _argv: &[String]) -> RestoolRun {
            RestoolRun::default()
        }

        fn exec(&mut self, _argv: &[String]) -> (Option<i32>, String) {
            unreachable!("a trace walk runs no hand-authored command")
        }

        fn sysfs_write(&mut self, _path: &str, _value: &str) -> bool {
            true
        }

        fn sysfs_read(&mut self, _path: &str) -> Option<String> {
            None
        }

        fn settle(&mut self) {}
    }

    /// init: the root container; one step creates `fam` in it.
    fn create(fam: Family) -> MbtTrace {
        let mut init = MachineView::default();
        let view = |parent| ObjView {
            parent,
            plugged: false,
            bus_visible: true,
            bind: BindView::Unbound,
            link_up: false,
        };
        init.objs.insert(ROOT_DPRC, view(None));
        let mut post = init.clone();
        post.objs
            .insert(ObjRef { fam, num: 100 }, view(Some(ROOT_DPRC)));
        MbtTrace {
            init,
            steps: vec![MbtStep {
                action: ModelAction::CreateObject {
                    fam,
                    container: ROOT_DPRC,
                },
                post,
            }],
        }
    }

    const BUDGET: SettleBudget = SettleBudget {
        max_attempts: 6,
        deadline: Duration::from_secs(10),
        pause: Duration::ZERO,
    };

    /// What the portal's observe-differential reading carries.
    #[derive(Clone, Copy, PartialEq, Eq)]
    enum Look {
        /// Every field restool reads.
        Full,
        /// The portal's census today: no dpni MAC or attribute block.
        Partial,
        /// [`Look::Partial`], with a dpni label restool does not read.
        Relabelled,
        /// [`Look::Full`], with the child container's resident unplugged.
        Unplugged,
    }

    /// The boot root census as `run`'s backend reads it under `look`.
    fn boot(run: Run, look: Look) -> Census {
        let portal = run == Run::Candidate;
        let label = if portal && look == Look::Relabelled {
            "eth1"
        } else {
            "eth0"
        };
        let mac = |last| Some(MacAddr::new([0, 0, 0, 0, 0, last]));
        Census {
            topology: ObservedTopology {
                dpnis: vec![ObservedDpni {
                    id: DpniId::new(0),
                    label: Some(ConstructName::from(label)),
                    connected_to: Some(DpmacId::new(7)),
                    mac: if portal && look != Look::Full {
                        None
                    } else {
                        mac(1)
                    },
                    netdev: None,
                    attributes: BTreeMap::new(),
                    cfg_observation: None,
                }],
                dpmacs: vec![ObservedDpmac {
                    id: DpmacId::new(7),
                    link_type: LinkType::Phy,
                    mac: mac(9),
                }],
            },
            containers: BTreeMap::from([(
                DprcId::new(2),
                child(!(portal && look == Look::Unplugged)),
            )]),
        }
    }

    /// The boot child container dprc.2, its one resident dpbp.4 plugged or not.
    fn child(plugged: bool) -> ObservedContainer {
        use dpaa2_api::families::dprc::{ContainerState, ObservedResident, Options};
        let resident = ObservedResident {
            origin: None,
            plugged,
        };
        ObservedContainer {
            state: ContainerState::Populated,
            options: Options::DEFAULT,
            label: ConstructName::from("vpp"),
            placement: dpaa2_api::intent::compiled::Container::Root,
            residents: BTreeMap::from([(ObjectRef::new(Family::Dpbp, 4), resident)]),
        }
    }

    /// Runs the differential over `trace` with the candidate seeded `seed`, and
    /// returns the report and the transcript lines.
    fn differential(
        trace: &MbtTrace,
        seed: Seed,
        allowlist: &[(Family, bool)],
    ) -> (Report, Vec<serde_json::Value>) {
        differential_looking(trace, seed, allowlist, Look::Full)
    }

    /// [`differential`], with the portal's observe-differential reading under `look`.
    fn differential_looking(
        trace: &MbtTrace,
        seed: Seed,
        allowlist: &[(Family, bool)],
        look: Look,
    ) -> (Report, Vec<serde_json::Value>) {
        differential_reading(
            trace,
            seed,
            allowlist,
            look,
            &mut |_| Ok((Vec::new(), Vec::new())),
            &CreateArgs::default(),
            None,
            None,
        )
    }

    /// The post-teardown probe a differential runs.
    enum Probe<'a> {
        /// The dead-open seam.
        DeadOpen(&'a mut dyn FnMut(Run, u32) -> Result<String, String>),
        /// The lock-probe seam.
        Lock(&'a mut dyn FnMut(Run, LockStep) -> Result<String, String>),
        /// The recreate probe of this family.
        Recreate(Family),
        /// The declared refusal probes of this family, the portal frame seam, and the
        /// board the restool leg execs on.
        Declared(
            Family,
            &'a mut dyn FnMut(ProbeAct) -> Result<String, String>,
            &'a mut dyn BoardIo,
        ),
    }

    /// A post-teardown probe and the tap that brackets it, when one runs.
    type Tapped<'a> = (Probe<'a>, &'a mut dyn Recorder);

    /// [`differential_looking`], with the gated family's leg read through `family`.
    #[allow(clippy::too_many_arguments)] // one argument per seam the differential drives
    fn differential_reading(
        trace: &MbtTrace,
        seed: Seed,
        allowlist: &[(Family, bool)],
        look: Look,
        family: &mut dyn FnMut(Run) -> Result<FamilyReads, String>,
        create_args: &CreateArgs,
        probe: Option<(Family, &[String])>,
        tapped: Option<Tapped<'_>>,
    ) -> (Report, Vec<serde_json::Value>) {
        let (report, lines, _) = differential_world(
            trace,
            seed,
            allowlist,
            look,
            family,
            create_args,
            probe,
            tapped,
        );
        (report, lines)
    }

    /// [`differential_reading`], also returning the fake board as the run left it.
    #[allow(clippy::too_many_arguments)] // one argument per seam the differential drives
    fn differential_world(
        trace: &MbtTrace,
        seed: Seed,
        allowlist: &[(Family, bool)],
        look: Look,
        family: &mut dyn FnMut(Run) -> Result<FamilyReads, String>,
        create_args: &CreateArgs,
        probe: Option<(Family, &[String])>,
        tapped: Option<Tapped<'_>>,
    ) -> (Report, Vec<serde_json::Value>, World) {
        let world = Rc::new(RefCell::new(World::default()));
        let candidate = Southbound::route(Family::Dpni, Backend::Portal).unwrap();
        let w = Rc::clone(&world);
        let mut build = move |forcing: Southbound| -> Result<Box<dyn LegWire>, String> {
            Ok(Box::new(FakeMc {
                world: Rc::clone(&w),
                seed: if forcing == candidate {
                    seed
                } else {
                    Seed::None
                },
            }))
        };
        let w = Rc::clone(&world);
        let mut observe_world = move || Ok(observe(&w));
        let mut census = move |run| Ok(boot(run, look));
        let mut transcript = Vec::new();
        let mut off = |_, _| -> Result<String, String> { unreachable!("dead-open is off") };
        let mut no_lock = |_, _| -> Result<String, String> { unreachable!("lock-probe is off") };
        let mut no_fire = |_| -> Result<String, String> { unreachable!("refusal probes are off") };
        let mut quiet = Quiet;
        let mut declared = None;
        let (dead, locking, recreate, recorder) = match tapped {
            Some((Probe::DeadOpen(seam), recorder)) => (Some(seam), None, None, Some(recorder)),
            Some((Probe::Lock(seam), recorder)) => (None, Some(seam), None, Some(recorder)),
            Some((Probe::Recreate(fam), recorder)) => (None, None, Some(fam), Some(recorder)),
            Some((Probe::Declared(fam, fire, io), recorder)) => {
                declared = Some((fam, fire, io));
                (None, None, None, Some(recorder))
            }
            None => (None, None, None, None),
        };
        let (refusal_probes, fire_probe, io): (_, &mut dyn FnMut(ProbeAct) -> _, &mut dyn BoardIo) =
            match declared {
                Some((fam, fire, io)) => (Some(fam), fire, io),
                None => (None, &mut no_fire, &mut quiet),
            };
        let d = Differential {
            trace,
            run: RunClass {
                class: TrafficClass::ObjectLifecycleOnly,
                flagged: false,
            },
            candidate,
            budget: BUDGET,
            uncounted: allowlist,
            create_args,
            probe,
            dead_open: dead.is_some(),
            lock_probe: locking.is_some(),
            recreate_probe: recreate,
            refusal_probes,
        };
        let report = run(
            &d,
            &mut Seams {
                build: &mut build,
                observe: &mut observe_world,
                census: &mut census,
                family,
                dead_open: match dead {
                    Some(seam) => seam,
                    None => &mut off,
                },
                lock_probe: match locking {
                    Some(seam) => seam,
                    None => &mut no_lock,
                },
                fire_probe,
                io,
                transcript: &mut transcript,
                recorder: recorder.map(|r| r as &mut dyn Recorder),
            },
        )
        .unwrap();
        let lines = std::str::from_utf8(&transcript)
            .unwrap()
            .lines()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect();
        (report, lines, world.take())
    }

    /// Spec "Identical settled state passes the family": the MC ids differ between
    /// legs (the fake never reuses one) and canonicalize to the same model id.
    #[test]
    fn identical_settled_state_is_equal() {
        let (report, lines) = differential(&create(Family::Dpni), Seed::None, &UNCOUNTED);
        assert_eq!(report.verdict, Verdict::Equal, "{report:?}");
        assert_eq!(report.findings, []);
        // Both completed legs hand their journals to the referee, baseline first.
        assert_eq!(report.attempts.len(), 2);
        // Every observation attempt is on the transcript with its instrumentation.
        let observes: Vec<_> = lines.iter().filter(|l| l["kind"] == "observe").collect();
        assert!(observes.len() >= 10, "{observes:?}");
        assert!(
            observes
                .iter()
                .all(|l| l["hash"].is_string() && l["elapsed_ms"].is_u64())
        );
    }

    /// One dpni row set with `mac`, created by the run when `created`, canonicalized
    /// through that run's renames.
    fn dpni_rows(board: u32, mac: Option<u8>, created: bool) -> Rows {
        let census = Census {
            topology: ObservedTopology {
                dpnis: vec![ObservedDpni {
                    id: DpniId::new(board),
                    label: None,
                    connected_to: None,
                    mac: mac.map(|last| MacAddr::new([2, 0, 0, 0, 0, last])),
                    netdev: None,
                    attributes: BTreeMap::new(),
                    cfg_observation: None,
                }],
                dpmacs: Vec::new(),
            },
            containers: BTreeMap::new(),
        };
        let renames = if created {
            BTreeMap::from([(format!("dpni.{board}"), "dpni.100@model".to_owned())])
        } else {
            BTreeMap::new()
        };
        canonical(&rows(&census), &renames)
    }

    /// A run-created dpni's MAC is randomized per probe, so two legs' different MACs on
    /// the model row agree (bead dpaa2-controlplane-lah.27.3).
    #[test]
    fn a_created_dpni_mac_value_is_not_compared() {
        assert_eq!(
            first_delta(&dpni_rows(1, Some(9), true), &dpni_rows(2, Some(7), true)),
            None
        );
    }

    /// The created dpni's MAC presence still compares.
    #[test]
    fn a_created_dpni_mac_presence_is_compared() {
        let delta = first_delta(&dpni_rows(1, Some(9), true), &dpni_rows(2, None, true))
            .expect("presence differs");
        assert_eq!(
            (delta.object.as_str(), delta.field),
            ("dpni.100@model", "mac")
        );
    }

    /// A boot-resident dpni's MAC keeps its full value compare.
    #[test]
    fn a_resident_dpni_mac_value_is_compared() {
        let delta = first_delta(&dpni_rows(1, Some(9), false), &dpni_rows(1, Some(7), false))
            .expect("values differ");
        assert_eq!((delta.object.as_str(), delta.field), ("dpni.1", "mac"));
    }

    /// Positive control: a backend-dependent difference fails, naming the object and
    /// the field.
    #[test]
    fn a_seeded_divergence_fails_naming_it() {
        let (report, _) = differential(&create(Family::Dpni), Seed::Mac, &UNCOUNTED);
        let Verdict::Diverged(Divergence::Census(delta)) = &report.verdict else {
            panic!("{report:?}");
        };
        assert_eq!(delta.object, "dpni.100@model");
        assert_eq!(delta.field, "mac");
        assert!(!report.verdict.pass());
    }

    /// A refusal only the candidate meets is a refusal-surface divergence naming the
    /// step's sequence number, family, and verb.
    #[test]
    fn an_unexplained_refusal_diverges_naming_the_step() {
        let (report, _) = differential(&create(Family::Dpni), Seed::Refuse, &UNCOUNTED);
        let Verdict::Diverged(Divergence::Refusal {
            seq, family, verb, ..
        }) = &report.verdict
        else {
            panic!("{report:?}");
        };
        assert_eq!((*seq, *family, verb.as_str()), (0, "dpni", "CreateObject"));
    }

    /// Spec "A timing-only divergence is not a verdict": the candidate's create shows
    /// late, the settled censuses agree, and the delta is a settle-window finding.
    #[test]
    fn a_timing_only_delta_is_a_settle_window_finding() {
        let (report, _) = differential(&create(Family::Dpni), Seed::Latency(1), &UNCOUNTED);
        assert_eq!(report.verdict, Verdict::SettleWindow, "{report:?}");
        assert!(report.verdict.pass());
        let finding = &report.findings[0];
        assert_eq!(finding.point, "candidate");
        assert_eq!(finding.delta.baseline, None, "absent in the first snapshot");
        assert!(finding.delta.object.starts_with("dpni."));
    }

    /// A leg that never settles is a named Incomplete within its budget, not a hang.
    #[test]
    fn a_never_settling_leg_is_incomplete() {
        let (report, lines) = differential(&create(Family::Dpni), Seed::Churn, &UNCOUNTED);
        assert_eq!(
            report.verdict,
            Verdict::Incomplete(Incomplete::Unsettled {
                point: "candidate".to_owned(),
                attempts: BUDGET.max_attempts,
            })
        );
        // The leg still tore down what it created.
        assert!(
            lines
                .iter()
                .any(|l| l["kind"] == "teardown" && l["phase"] == "destroy")
        );
    }

    /// A teardown that leaves the board dirty is `DirtyFloor`, never a divergence.
    #[test]
    fn a_dirty_floor_is_named_apart_from_divergence() {
        let (report, _) = differential(&create(Family::Dpni), Seed::Leak, &UNCOUNTED);
        let Verdict::DirtyFloor { after, first } = &report.verdict else {
            panic!("{report:?}");
        };
        assert_eq!(*after, Run::Candidate);
        assert_eq!(first.baseline, None, "the anchor lacks the leaked object");
        assert!(first.object.starts_with("dpni."));
    }

    /// The census cannot see a root dpbp: an allowlisted class is a named uncounted
    /// row, an unnamed one fails before the board is touched, and the allowlist law
    /// holds both ways.
    #[test]
    fn an_uncounted_class_is_named_or_fails() {
        let trace = create(Family::Dpbp);
        let (report, _) = differential(&trace, Seed::None, &UNCOUNTED);
        assert_eq!(report.verdict, Verdict::Equal);
        assert_eq!(report.uncounted, ["dpbp in the root container"]);

        let unnamed: Vec<_> = UNCOUNTED
            .into_iter()
            .filter(|c| *c != (Family::Dpbp, true))
            .collect();
        let (report, lines) = differential(&trace, Seed::None, &unnamed);
        assert_eq!(
            report.verdict,
            Verdict::Uncounted("dpbp in the root container".to_owned())
        );
        assert!(lines.is_empty(), "nothing touched the board");

        check_uncounted(&UNCOUNTED).unwrap();
        assert!(check_uncounted(&unnamed).unwrap_err().contains("dpbp"));
        let mut stale = UNCOUNTED.to_vec();
        stale.push((Family::Dpni, true));
        assert!(check_uncounted(&stale).unwrap_err().contains("stale"));
    }

    /// Spec "Both backends observe the same family state" over the shared projection:
    /// identical readings pass with no gaps, and a dpio-shaped family leg records its
    /// absence.
    #[test]
    fn identical_readings_pass_the_observe_differential() {
        let (report, lines) = differential(&create(Family::Dpni), Seed::None, &UNCOUNTED);
        assert_eq!(report.verdict, Verdict::Equal, "{report:?}");
        let evidence = report.observe.expect("the observe differential completed");
        assert_eq!(evidence.family, Vec::<String>::new());
        assert_eq!(evidence.gaps, Vec::<String>::new());
        assert!(lines.iter().any(|l| l["kind"] == "observe-differential"));
        assert!(lines.iter().any(|l| l["point"] == "observe-portal"));
    }

    /// Positive control: a divergence inside the shared projection fails, naming the row.
    #[test]
    fn a_shared_field_divergence_fails_the_observe_differential() {
        let trace = create(Family::Dpni);
        let (report, _) = differential_looking(&trace, Seed::None, &UNCOUNTED, Look::Relabelled);
        let Verdict::Diverged(Divergence::Observe(delta)) = &report.verdict else {
            panic!("{report:?}");
        };
        assert_eq!((delta.object.as_str(), delta.field), ("dpni.0", "label"));
        assert!(!report.verdict.pass());
    }

    /// The child-container columns compare once the portal carries the census walk
    /// (portal-carried-surface task 3.7): a resident's plug state diverging fails, naming it.
    #[test]
    fn a_child_container_divergence_fails_the_observe_differential() {
        let trace = create(Family::Dpni);
        let (report, _) = differential_looking(&trace, Seed::None, &UNCOUNTED, Look::Unplugged);
        let Verdict::Diverged(Divergence::Observe(delta)) = &report.verdict else {
            panic!("{report:?}");
        };
        assert_eq!((delta.object.as_str(), delta.field), ("dpbp.4", "plugged"));
    }

    /// A field only restool reads is a named gap, never a divergence.
    #[test]
    fn an_excluded_field_is_a_named_gap() {
        let trace = create(Family::Dpni);
        let (report, _) = differential_looking(&trace, Seed::None, &UNCOUNTED, Look::Partial);
        assert_eq!(report.verdict, Verdict::Equal, "{report:?}");
        assert_eq!(report.observe.unwrap().gaps, ["dpni mac"]);
    }

    /// The dpmac leg's counters are projected out (bead dpaa2-controlplane-lah.26 ruling):
    /// legs whose readings differ only in counters pass with the gap named after the census
    /// gaps; a stable field differing fails as an observe divergence.
    #[test]
    fn dpmac_counters_are_a_named_gap_and_stable_fields_diverge() {
        let trace = create(Family::Dpni);
        let gaps = || vec!["dpmac counters".to_owned()];
        // The family seam renders stable fields only, so counter-only drift reads equal.
        let mut equal = |_| {
            Ok((
                vec![("observe_dpmac(dpmac.5)".to_owned(), "Phy".to_owned())],
                gaps(),
            ))
        };
        let (report, _) = differential_reading(
            &trace,
            Seed::None,
            &UNCOUNTED,
            Look::Partial,
            &mut equal,
            &CreateArgs::default(),
            None,
            None,
        );
        assert_eq!(report.verdict, Verdict::Equal, "{report:?}");
        let evidence = report.observe.unwrap();
        assert_eq!(evidence.family, ["observe_dpmac(dpmac.5)"]);
        assert_eq!(evidence.gaps, ["dpni mac", "dpmac counters"]);

        let mut drifted = |run| {
            let link = if run == Run::Baseline { "Phy" } else { "Fixed" };
            Ok((
                vec![("observe_dpmac(dpmac.5)".to_owned(), link.to_owned())],
                gaps(),
            ))
        };
        let (report, _) = differential_reading(
            &trace,
            Seed::None,
            &UNCOUNTED,
            Look::Full,
            &mut drifted,
            &CreateArgs::default(),
            None,
            None,
        );
        let Verdict::Diverged(Divergence::Observe(delta)) = &report.verdict else {
            panic!("{report:?}");
        };
        assert_eq!(
            (delta.object.as_str(), delta.field),
            ("observe_dpmac(dpmac.5)", "reading")
        );
    }

    /// [`differential`] with a refusal probe and the legs' create flags.
    fn probed(
        seed: Seed,
        probe: Option<(Family, &[String])>,
        create_args: &CreateArgs,
    ) -> (Report, Vec<serde_json::Value>) {
        differential_reading(
            &create(Family::Dpni),
            seed,
            &UNCOUNTED,
            Look::Full,
            &mut |_| Ok((Vec::new(), Vec::new())),
            create_args,
            probe,
            None,
        )
    }

    /// A create both backends refuse passes the probe, and the run goes on to its legs;
    /// the one probe line keeps both refusals verbatim, never equated.
    #[test]
    fn a_probe_both_backends_refuse_passes_and_records_both_refusals() {
        let flags = ["--mac-id=11".to_owned()];
        let (report, lines) = probed(
            Seed::None,
            Some((Family::Dpmac, &flags)),
            &CreateArgs::default(),
        );
        assert_eq!(report.verdict, Verdict::Equal, "{report:?}");
        let probe: Vec<_> = lines
            .iter()
            .filter(|l| l["kind"] == "refusal-probe")
            .collect();
        assert_eq!(probe.len(), 1);
        assert_eq!(probe[0]["pass"], true);
        for side in ["restool", "portal"] {
            let text = probe[0][side].as_str().unwrap();
            assert!(text.starts_with("refused"), "{side}: {text}");
        }
        assert!(
            probe[0]["primitive"]
                .as_str()
                .unwrap()
                .contains("--mac-id=11")
        );
        assert_eq!(probe[0]["cleanup"], serde_json::json!([]));
        assert!(lines.iter().any(|l| l["kind"] == "leg"), "the legs ran");
    }

    /// The V-FLIP-DPMAC-1 rev1 kill, offline: the portal's errno-only refusal is a
    /// decided refusal, so the probe records both sides verbatim and passes, and the run
    /// goes on (mc-portal-backend design D9).
    #[test]
    fn a_probe_the_portal_refuses_ambiguously_passes() {
        let flags = ["--mac-id=11".to_owned()];
        let (report, lines) = probed(
            Seed::Ambiguous,
            Some((Family::Dpmac, &flags)),
            &CreateArgs::default(),
        );
        assert_eq!(report.verdict, Verdict::Equal, "{report:?}");
        let probe = lines.iter().find(|l| l["kind"] == "refusal-probe").unwrap();
        assert_eq!(probe["pass"], true);
        assert_eq!(
            probe["restool"],
            "refused: MC command refused with status 0x08"
        );
        assert_eq!(
            probe["portal"],
            "refused: MC portal refused with errno 19 and no status copied back"
        );
        assert!(lines.iter().any(|l| l["kind"] == "leg"), "the legs ran");
    }

    /// A create a backend accepts fails the run loudly before any leg, and the object
    /// it made is destroyed at once through the same backend.
    #[test]
    fn an_accepted_probe_fails_the_run_and_destroys_what_it_made() {
        let flags = ["--mac-id=5".to_owned()];
        let (report, lines) = probed(
            Seed::None,
            Some((Family::Dpmac, &flags)),
            &CreateArgs::default(),
        );
        let Verdict::ProbeAccepted {
            run,
            created,
            cleanup,
        } = &report.verdict
        else {
            panic!("{report:?}");
        };
        assert_eq!(*run, Run::Baseline);
        assert!(created.starts_with("created dpmac."), "{created}");
        assert_eq!(cleanup, "applied");
        assert!(!report.verdict.pass());
        let probe = lines.iter().find(|l| l["kind"] == "refusal-probe").unwrap();
        assert_eq!(probe["pass"], false);
        assert_eq!(
            probe["cleanup"],
            serde_json::json!(["baseline: applied", "candidate: applied"])
        );
        assert!(!lines.iter().any(|l| l["kind"] == "leg"), "no leg ran");
    }

    /// Both legs carry the same create flags: the trace's create states them on each.
    #[test]
    fn both_legs_carry_the_same_create_args() {
        let create_args: CreateArgs = [(Family::Dpni, vec!["--num-queues=2".to_owned()])]
            .into_iter()
            .collect();
        let (report, lines) = probed(Seed::None, None, &create_args);
        assert_eq!(report.verdict, Verdict::Equal, "{report:?}");
        let carried = lines
            .iter()
            .filter(|l| l["commands"].to_string().contains("--num-queues=2"))
            .count();
        assert_eq!(carried, 2, "one create per leg");
    }

    /// A tap that banks nothing and keeps every bracket's tag.
    #[derive(Default)]
    struct Tags(Vec<String>);

    impl Recorder for Tags {
        fn preamble(&mut self) -> Result<(), String> {
            Ok(())
        }

        fn step(&mut self, tag: &str, run: &mut dyn FnMut()) -> Result<(), String> {
            self.0.push(tag.to_owned());
            run();
            Ok(())
        }
    }

    /// A board whose `exec` answers `answer` and keeps every argv.
    struct Execs {
        answer: (Option<i32>, String),
        argv: Vec<Vec<String>>,
    }

    impl BoardIo for Execs {
        fn restool(&mut self, _argv: &[String]) -> RestoolRun {
            RestoolRun::default()
        }

        fn exec(&mut self, argv: &[String]) -> (Option<i32>, String) {
            self.argv.push(argv.to_vec());
            self.answer.clone()
        }

        fn sysfs_write(&mut self, _path: &str, _value: &str) -> bool {
            true
        }

        fn sysfs_read(&mut self, _path: &str) -> Option<String> {
            None
        }

        fn settle(&mut self) {}
    }

    /// What [`declared`] returns: the report, the `declared-refusal-probe` lines, the
    /// tap's tags, the restool argvs, and the portal acts.
    type Declared = (
        Report,
        Vec<serde_json::Value>,
        Vec<String>,
        Vec<Vec<String>>,
        Vec<ProbeAct>,
    );

    /// The differential with `family`'s declared refusal probes fired: restool's exec
    /// answers `restool`, the portal frame seam `fire`.
    fn declared(
        family: Family,
        restool: (Option<i32>, &str),
        fire: &dyn Fn(ProbeAct) -> Result<String, String>,
    ) -> Declared {
        let mut tags = Tags::default();
        let mut io = Execs {
            answer: (restool.0, restool.1.to_owned()),
            argv: Vec::new(),
        };
        let mut acts = Vec::new();
        let mut seam = |act| {
            acts.push(act);
            fire(act)
        };
        let (report, lines) = differential_reading(
            &create(Family::Dpni),
            Seed::None,
            &UNCOUNTED,
            Look::Full,
            &mut |_| Ok((Vec::new(), Vec::new())),
            &CreateArgs::default(),
            None,
            Some((Probe::Declared(family, &mut seam, &mut io), &mut tags)),
        );
        let lines = lines
            .into_iter()
            .filter(|l| l["kind"] == "declared-refusal-probe")
            .collect();
        (report, lines, tags.0, io.argv, acts)
    }

    /// Spec "Refusal-differential verdicts are refereed at the tap": every dpaiop probe the
    /// export declares fires on its declared legs only, each under its own bracket, and
    /// the run goes on once every declared leg refused.
    #[test]
    fn declared_dpaiop_probes_fire_on_their_declared_legs() {
        let (report, lines, tags, argv, acts) = declared(
            Family::Dpaiop,
            (Some(1), "MC error: Configuration error (status 0x6)"),
            &|act| Err(format!("refused {act:?}")),
        );
        assert_eq!(report.verdict, Verdict::Equal, "{report:?}");
        let probes: Vec<_> = lines.iter().map(|l| l["probe"].as_str().unwrap()).collect();
        assert_eq!(
            probes,
            [
                "dpaiop-api-version-token0",
                "dpaiop-create",
                "dpaiop-destroy-absent",
                "dpaiop-open-absent"
            ]
        );
        assert_eq!(
            argv,
            [["restool", "dpaiop", "create", "--aiop-container-id=dprc.1"]],
            "only the both-leg create reaches restool"
        );
        assert_eq!(acts.len(), 4, "every probe fires its portal frame");
        let probe_tags: Vec<_> = tags
            .iter()
            .filter(|t| t.starts_with("refusal-probes-"))
            .collect();
        assert_eq!(
            probe_tags,
            [
                "refusal-probes-portal-dpaiop-api-version-token0",
                "refusal-probes-restool-dpaiop-create",
                "refusal-probes-portal-dpaiop-create",
                "refusal-probes-portal-dpaiop-destroy-absent",
                "refusal-probes-portal-dpaiop-open-absent",
            ]
        );
        for line in &lines {
            assert_eq!(line["pass"], true, "{line}");
            let both = line["probe"] == "dpaiop-create";
            assert_eq!(line["restool"].is_string(), both, "{line}");
        }
        let create = &lines[1];
        assert_eq!(create["expected"], "0x6");
        assert_eq!(
            create["restool"],
            "exit 1: MC error: Configuration error (status 0x6)"
        );
        assert_eq!(lines[0]["expected"], "unknown");
    }

    /// The module-linked unknown banks an answered `get_api_version` as a pass of the run.
    #[test]
    fn an_answered_unknown_probe_banks_and_the_run_goes_on() {
        let (report, lines, ..) = declared(Family::Dpaiop, (Some(1), "refused"), &|act| {
            if act == ProbeAct::DpaiopApiVersion {
                Ok("api version 1.0".to_owned())
            } else {
                Err("refused".to_owned())
            }
        });
        assert_eq!(report.verdict, Verdict::Equal, "{report:?}");
        assert_eq!(lines[0]["portal"], "api version 1.0");
        assert_eq!(lines[0]["pass"], true);
    }

    /// The S2 probe pass offline (ruling F5 on bead dpaa2-controlplane-lvt1.16): over the
    /// committed init-only trace both legs walk zero steps under their trace brackets,
    /// teardown destroys nothing, the probe line lands, and the run completes Equal.
    #[test]
    fn the_init_only_s2_trace_runs_the_declared_probes_to_completion() {
        let path = format!(
            "{}/../../models/board/V-TIERC-S2-1/vtiercs2_probes.itf.json",
            env!("CARGO_MANIFEST_DIR")
        );
        let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}"));
        let trace = crate::board::adapter::parse_mbt_trace(&text).unwrap();
        assert_eq!(trace.steps.len(), 0);
        let mut tags = Tags::default();
        let mut io = Execs {
            answer: (Some(1), "MC error: No resources (status 0x8)".to_owned()),
            argv: Vec::new(),
        };
        let mut acts = Vec::new();
        let mut fire = |act| {
            acts.push(act);
            Err("refused: MC portal refused with errno 119".to_owned())
        };
        let (report, lines, world) = differential_world(
            &trace,
            Seed::None,
            &UNCOUNTED,
            Look::Full,
            &mut |_| Ok((Vec::new(), Vec::new())),
            &CreateArgs::default(),
            None,
            Some((
                Probe::Declared(Family::Dprtc, &mut fire, &mut io),
                &mut tags,
            )),
        );
        assert_eq!(report.verdict, Verdict::Equal, "{report:?}");
        assert_eq!(report.attempts, [Vec::new(), Vec::new()], "zero-step legs");
        assert_eq!((world.destroyed.len(), world.objects.len()), (0, 0));
        assert_eq!(lines.iter().filter(|l| l["kind"] == "leg").count(), 2);
        let probes: Vec<_> = lines
            .iter()
            .filter(|l| l["kind"] == "declared-refusal-probe")
            .collect();
        assert_eq!(probes.len(), 1);
        assert_eq!(probes[0]["probe"], "dprtc-create-second");
        assert_eq!(probes[0]["pass"], true);
        assert_eq!(acts, [ProbeAct::CreateDprtc]);
        assert_eq!(io.argv.len(), 1);
        assert!(
            tags.0
                .contains(&"refusal-probes-restool-dprtc-create-second".to_owned())
        );
        assert!(
            tags.0
                .contains(&"refusal-probes-portal-dprtc-create-second".to_owned())
        );
        let walks = tags.0.iter().filter(|t| t.starts_with("trace-")).count();
        assert_eq!(walks, 2, "each leg's walk bracket ran: {:?}", tags.0);
    }

    /// A declared leg that accepts fails the run, naming the stray for the operator; no
    /// probe after it fires.
    #[test]
    fn an_accepted_declared_probe_fails_the_run_naming_the_stray() {
        let (report, lines, ..) = declared(Family::Dprtc, (Some(0), "dprtc.1 is created"), &|_| {
            Err("refused".to_owned())
        });
        let Verdict::ProbeAccepted { run, created, .. } = &report.verdict else {
            panic!("{report:?}");
        };
        assert_eq!(*run, Run::Baseline);
        assert_eq!(created, "dprtc.1 is created");
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0]["pass"], false);
        assert_eq!(lines[0]["portal"], "refused");
    }

    /// A restool leg that never exits is no refusal: the run is incomplete.
    #[test]
    fn a_restool_leg_that_never_exits_leaves_the_run_incomplete() {
        let (report, ..) = declared(Family::Dprtc, (None, "killed"), &|_| {
            Err("refused".to_owned())
        });
        assert!(
            matches!(&report.verdict, Verdict::Incomplete(Incomplete::Failed { run: Run::Baseline, error }) if error.contains("never exited")),
            "{report:?}"
        );
    }

    /// [`differential`] over `trace` with the dead-open probe answered by `seam`; returns
    /// the tap's tags too.
    fn dead_opened(
        trace: &MbtTrace,
        seam: &mut dyn FnMut(Run, u32) -> Result<String, String>,
    ) -> (Report, Vec<serde_json::Value>, Vec<String>) {
        let mut tags = Tags::default();
        let (report, lines) = differential_reading(
            trace,
            Seed::None,
            &UNCOUNTED,
            Look::Full,
            &mut |_| Ok((Vec::new(), Vec::new())),
            &CreateArgs::default(),
            None,
            Some((Probe::DeadOpen(seam), &mut tags)),
        );
        (report, lines, tags.0)
    }

    /// The dead-open probe is opt-in: off, no `dead-open` line lands.
    #[test]
    fn dead_open_off_journals_nothing() {
        let (report, lines) = differential(&create(Family::Dpni), Seed::None, &UNCOUNTED);
        assert_eq!(report.verdict, Verdict::Equal, "{report:?}");
        assert!(!lines.iter().any(|l| l["kind"] == "dead-open"));
    }

    /// Both legs refuse the dead open: the run passes, each leg journals its refusal
    /// verbatim under its own tap bracket, after its teardown.
    #[test]
    fn a_dead_open_both_legs_refuse_passes_and_journals_both() {
        let mut seen = Vec::new();
        let mut seam = |run, id| {
            seen.push((run, id));
            Err(format!("refused: MC status 0x8 ({run:?})"))
        };
        let (report, lines, tags) = dead_opened(&create(Family::Dpni), &mut seam);
        assert_eq!(report.verdict, Verdict::Equal, "{report:?}");
        let dead: Vec<_> = lines.iter().filter(|l| l["kind"] == "dead-open").collect();
        assert_eq!(dead.len(), 2);
        for (line, run) in dead.iter().zip(["baseline", "candidate"]) {
            assert_eq!(line["run"], run);
            assert!(line["object"].as_str().unwrap().starts_with("dpni."));
            assert!(line["outcome"].as_str().unwrap().starts_with("refused"));
        }
        // The probe opens the very id each leg created and tore down.
        assert_eq!(seen.len(), 2);
        assert_eq!(dead[0]["object"], format!("dpni.{}", seen[0].1));
        let at = |tag: &str| tags.iter().position(|t| t == tag).unwrap();
        assert!(at("deadopen-restool") < at("deadopen-portal"), "{tags:?}");
        assert_eq!(tags.last().unwrap(), "deadopen-portal");
    }

    /// A leg whose backend accepts the dead open fails, naming the object.
    #[test]
    fn an_accepted_dead_open_fails_the_leg() {
        let mut seam = |run, _| match run {
            Run::Baseline => Err("refused".to_owned()),
            Run::Candidate => Ok("DpswDetail { .. }".to_owned()),
        };
        let (report, lines, _) = dead_opened(&create(Family::Dpni), &mut seam);
        let Verdict::Incomplete(Incomplete::Failed { run, error }) = &report.verdict else {
            panic!("{report:?}");
        };
        assert_eq!(*run, Run::Candidate);
        assert!(error.contains("accepted"), "{error}");
        assert!(!report.verdict.pass());
        let dead = lines.iter().rfind(|l| l["kind"] == "dead-open").unwrap();
        assert_eq!(dead["outcome"], "DpswDetail { .. }");
    }

    /// `--dead-open` over a trace that creates no gated-family object is operator error.
    #[test]
    fn a_dead_open_without_a_gated_create_fails_loudly() {
        let mut seam = |_, _| -> Result<String, String> { unreachable!("nothing to open") };
        let (report, _, _) = dead_opened(&create(Family::Dpbp), &mut seam);
        let Verdict::Incomplete(Incomplete::Failed { run, error }) = &report.verdict else {
            panic!("{report:?}");
        };
        assert_eq!(*run, Run::Baseline);
        assert!(error.contains("created no dpni"), "{error}");
    }

    /// [`differential`] over a dpni create with the lock probe answered by `seam`; returns
    /// the tap's tags too.
    fn lock_probed(
        seam: &mut dyn FnMut(Run, LockStep) -> Result<String, String>,
    ) -> (Report, Vec<serde_json::Value>, Vec<String>) {
        let mut tags = Tags::default();
        let (report, lines) = differential_reading(
            &create(Family::Dpni),
            Seed::None,
            &UNCOUNTED,
            Look::Full,
            &mut |_| Ok((Vec::new(), Vec::new())),
            &CreateArgs::default(),
            None,
            Some((Probe::Lock(seam), &mut tags)),
        );
        (report, lines, tags.0)
    }

    /// A lock-probe answer that takes every step, with `dprc.5` as the scratch.
    fn lock_ok(step: LockStep) -> String {
        match step {
            LockStep::Create => "5".to_owned(),
            LockStep::ReadLabel(_) => LOCK_PROBE_LABEL.to_owned(),
            _ => String::new(),
        }
    }

    /// Every step taken on both legs: each leg journals six `ok` outcomes and the
    /// read-back under its own tap bracket, after its teardown, and the run passes.
    #[test]
    fn a_lock_probe_journals_six_outcomes_per_leg() {
        let mut seen = Vec::new();
        let mut seam = |run, step| {
            seen.push((run, step));
            Ok(lock_ok(step))
        };
        let (report, lines, tags) = lock_probed(&mut seam);
        assert_eq!(report.verdict, Verdict::Equal, "{report:?}");
        let probes: Vec<_> = lines.iter().filter(|l| l["kind"] == "lock-probe").collect();
        assert_eq!(probes.len(), 2);
        for (line, run) in probes.iter().zip(["baseline", "candidate"]) {
            assert_eq!(line["run"], run);
            assert_eq!(line["scratch"], "dprc.5");
            assert_eq!(
                line["steps"],
                serde_json::json!(["ok", "ok", "ok", "ok", "ok", "ok"])
            );
            assert_eq!(line["label_readback"], LOCK_PROBE_LABEL);
        }
        assert!(!lines.iter().any(|l| l["kind"] == "lock-probe-stranded"));
        let id = DprcId::new(5);
        let order = [
            LockStep::Create,
            LockStep::Label(id),
            LockStep::ReadLabel(id),
            LockStep::Lock(id),
            LockStep::Unlock(id),
            LockStep::Destroy(id),
        ];
        let expected: Vec<_> = [Run::Baseline, Run::Candidate]
            .into_iter()
            .flat_map(|run| order.map(|step| (run, step)))
            .collect();
        assert_eq!(seen, expected);
        let at = |tag: &str| tags.iter().position(|t| t == tag).unwrap();
        assert!(at("lockprobe-restool") < at("lockprobe-portal"), "{tags:?}");
        assert_eq!(tags.last().unwrap(), "lockprobe-portal");
    }

    /// A refused create skips the remaining steps, and the leg still passes: parity is
    /// judged at banking.
    #[test]
    fn a_refused_lock_probe_create_skips_the_rest() {
        let mut calls = 0;
        let mut seam = |run, step| match (run, step) {
            (Run::Candidate, LockStep::Create) => Err("MC status 0x6".to_owned()),
            (Run::Candidate, _) => {
                calls += 1;
                Ok(String::new())
            }
            (Run::Baseline, step) => Ok(lock_ok(step)),
        };
        let (report, lines, _) = lock_probed(&mut seam);
        assert_eq!(report.verdict, Verdict::Equal, "{report:?}");
        assert_eq!(calls, 0);
        let line = lines.iter().rfind(|l| l["kind"] == "lock-probe").unwrap();
        assert_eq!(line["run"], "candidate");
        assert!(line["scratch"].is_null());
        assert!(line["label_readback"].is_null());
        let mut steps = vec!["MC status 0x6"];
        steps.extend(["skipped"; 5]);
        assert_eq!(line["steps"], serde_json::json!(steps));
    }

    /// A label read back other than the stamp is a mismatch, not an error; a refused
    /// unlock after a lock strands the scratch, and a loud line names its cleanup.
    #[test]
    fn a_stranded_lock_probe_names_its_cleanup() {
        let mut seam = |run, step| match (run, step) {
            (Run::Baseline, LockStep::ReadLabel(_)) => Ok(LOCK_PROBE_CREATE_LABEL.to_owned()),
            (Run::Candidate, LockStep::Unlock(_) | LockStep::Destroy(_)) => {
                Err("MC status 0x4".to_owned())
            }
            (_, step) => Ok(lock_ok(step)),
        };
        let (report, lines, _) = lock_probed(&mut seam);
        assert_eq!(report.verdict, Verdict::Equal, "{report:?}");
        let probes: Vec<_> = lines.iter().filter(|l| l["kind"] == "lock-probe").collect();
        let read = probes[0]["steps"][2].as_str().unwrap();
        assert!(read.starts_with("mismatch"), "{read}");
        assert_eq!(probes[0]["label_readback"], LOCK_PROBE_CREATE_LABEL);
        assert_eq!(probes[1]["steps"][4], "MC status 0x4");
        let stranded: Vec<_> = lines
            .iter()
            .filter(|l| l["kind"] == "lock-probe-stranded")
            .collect();
        assert_eq!(stranded.len(), 1);
        assert_eq!(stranded[0]["run"], "candidate");
        assert_eq!(stranded[0]["scratch"], "dprc.5");
        assert_eq!(stranded[0]["locked"], true);
        assert_eq!(
            stranded[0]["cleanup"],
            "restool dprc set-locked dprc.5 --locked=0; restool dprc destroy dprc.5"
        );
    }

    /// [`differential`] over `trace` with the recreate probe of the family `trace` creates
    /// and the candidate seeded `seed`; returns the tap's tags and the fake board too.
    fn recreated(
        trace: &MbtTrace,
        seed: Seed,
    ) -> (Report, Vec<serde_json::Value>, Vec<String>, World) {
        let ModelAction::CreateObject { fam, .. } = trace.steps[0].action else {
            unreachable!("the trace opens with a create");
        };
        let mut tags = Tags::default();
        let (report, lines, world) = differential_world(
            trace,
            seed,
            &UNCOUNTED,
            Look::Full,
            &mut |_| Ok((Vec::new(), Vec::new())),
            &CreateArgs::default(),
            None,
            Some((Probe::Recreate(fam), &mut tags)),
        );
        (report, lines, tags.0, world)
    }

    /// Both legs refuse the second create: the run's verdict is the probe-free one, and
    /// one line keeps both refusals verbatim, each under its own tap bracket.
    #[test]
    fn a_recreate_both_legs_refuse_passes_and_records_both() {
        let (report, lines, tags, _) = recreated(&create(Family::Dpdbg), Seed::None);
        assert_eq!(report.verdict, Verdict::Equal, "{report:?}");
        let probe: Vec<_> = lines
            .iter()
            .filter(|l| l["kind"] == "recreate-probe")
            .collect();
        assert_eq!(probe.len(), 1);
        assert_eq!(probe[0]["family"], "dpdbg");
        assert_eq!(probe[0]["pass"], true);
        for side in ["restool", "portal"] {
            let text = probe[0][side].as_str().unwrap();
            assert!(text.starts_with("refused"), "{side}: {text}");
        }
        let at = |tag: &str| tags.iter().position(|t| t == tag).unwrap();
        assert!(
            at("recreate-probe-restool") < at("recreate-probe-portal"),
            "{tags:?}"
        );
    }

    /// The probe fires while the walk's object is alive, and teardown still leaves the
    /// board clean after it.
    #[test]
    fn a_recreate_fires_while_the_object_lives_and_teardown_cleans_up() {
        let (report, _, _, world) = recreated(&create(Family::Dpdbg), Seed::None);
        assert_eq!(report.verdict, Verdict::Equal, "{report:?}");
        assert_eq!(
            world.recreates,
            [(Family::Dpdbg, true), (Family::Dpdbg, true)]
        );
        assert!(world.objects.is_empty(), "{:?}", world.objects);
    }

    /// A trace whose walk destroyed the family's object refuses loudly, before any probe
    /// create reaches the board. dpci stands in: an unattended walk cannot take a dpdbg
    /// destroy, which forces per-step confirmation.
    #[test]
    fn a_recreate_after_the_walk_destroyed_the_object_fails_loudly() {
        let mut trace = create(Family::Dpci);
        let obj = ObjRef {
            fam: Family::Dpci,
            num: 100,
        };
        let post = trace.init.clone();
        trace.steps.push(MbtStep {
            action: ModelAction::Destroy { obj },
            post,
        });
        let (report, _, _, world) = recreated(&trace, Seed::None);
        let Verdict::Incomplete(Incomplete::Failed { run, error }) = &report.verdict else {
            panic!("{report:?}");
        };
        assert_eq!(*run, Run::Baseline);
        assert!(error.contains("left no live dpci"), "{error}");
        assert_eq!(world.recreates, []);
    }

    /// A leg that accepts the second create fails the run, and the extra object is
    /// destroyed through that leg's own backend.
    #[test]
    fn an_accepted_recreate_fails_the_run_and_destroys_what_it_made() {
        let (report, lines, _, world) = recreated(&create(Family::Dpdbg), Seed::RecreateAccepted);
        let Verdict::RecreateAccepted {
            run,
            created,
            cleanup,
        } = &report.verdict
        else {
            panic!("{report:?}");
        };
        assert_eq!(*run, Run::Candidate);
        assert_eq!(cleanup, "applied");
        assert!(!report.verdict.pass());
        let extra = created.strip_prefix("created ").unwrap();
        assert!(
            world
                .destroyed
                .iter()
                .any(|(seed, o)| *seed == Seed::RecreateAccepted && o.to_string() == extra),
            "{created}"
        );
        assert!(world.objects.is_empty(), "{:?}", world.objects);
        let probe = lines
            .iter()
            .find(|l| l["kind"] == "recreate-probe")
            .unwrap();
        assert_eq!(probe["pass"], false);
        assert!(probe["restool"].as_str().unwrap().starts_with("refused"));
        assert_eq!(probe["cleanup"], serde_json::json!(["candidate: applied"]));
    }

    /// A transport failure is no refusal: the run is incomplete, and teardown still ran.
    #[test]
    fn a_recreate_transport_failure_is_incomplete() {
        let (report, _, _, world) = recreated(&create(Family::Dpdbg), Seed::RecreateTransport);
        let Verdict::Incomplete(Incomplete::Failed { run, error }) = &report.verdict else {
            panic!("{report:?}");
        };
        assert_eq!(*run, Run::Candidate);
        assert!(error.contains("recreate probe transport"), "{error}");
        assert!(world.objects.is_empty(), "{:?}", world.objects);
    }

    /// The live byte-differential: a banked capture re-renders clean, and a flipped
    /// operand byte fails the law.
    #[test]
    fn a_tapped_capture_rerenders_or_fails() {
        let text = include_str!("../../../../models/board/V-DPSW-2/capture-dprc-list.mc");
        let mut tap = Corpus::parse(text).unwrap();
        let clean = rerender(&tap).unwrap();
        assert!(clean.clean > 0, "{clean:?}");
        let at = tap
            .steps
            .iter()
            .position(|s| s.cmd_id >> 4 == 0x159)
            .expect("a get_obj_count frame");
        tap.steps[at].cmd[20] ^= 0xff;
        assert!(rerender(&tap).unwrap_err().contains("diverged"));
    }
}
