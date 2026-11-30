//! Trace promotion and frozen replay (trace-consolidation task 5.1, design D8; ADR-0025 §4).
//!
//! [`promote`](crate::intent::promotion::promote) freezes a run the model admits: the init
//! view, the journal rows with their wire attempts as hex frames (ADR-0027), and the verdict
//! both machines render over it. Only an admitted run promotes; an unliftable or refused run
//! comes back as the error.
//!
//! [`replay`](crate::intent::promotion::replay) rebuilds the run from the frozen file and
//! re-derives the verdict through the same lift and check (process rule 6). A refusal, a lift
//! stop, or a verdict that drifts from the recorded one fails, naming the trace and the step.
//! A once-admitted trace that refuses is a plain regression, never dispositioned
//! (ADR-0025 §4).
//!
//! The file mirrors the domain types field for field: an unknown variant or field fails the
//! parse, never a silent skip (the `raw_itf` emit-never-fix-up idiom).

use std::fmt;

use dpaa2_api::core::model::{DpniId, DprcId, ObjectRef};
use dpaa2_api::plan::rollback::{ActuationRecord, RunJournal};
use dpaa2_trace::{Attempt, Outcome, Provenance};
use serde::{Deserialize, Serialize};

use crate::board::adapter::{BindView, EndpointRef, MachineView, ObjRef, ObjView};
use crate::intent::{conformance, lift, orchestration};

/// The schema tag every promoted trace file carries.
const SCHEMA: &str = "dpaa2-verify/promoted-trace/v1";

/// A frozen trace's name, the stem of its corpus file. A newtype so the slot is not a bare
/// `String`; it is not an interface name, so it grants no `validate`.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct TraceName(String);

impl TraceName {
    /// The name as a string slice.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for TraceName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl From<&str> for TraceName {
    fn from(s: &str) -> Self {
        Self(s.to_owned())
    }
}

/// One frozen conformance trace: what [`promote`] writes and [`replay`] re-judges.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PromotedTrace {
    schema: String,
    name: TraceName,
    provenance: ProvenanceDto,
    init: Vec<ObjDto>,
    edges: Vec<(EndpointRef, EndpointRef)>,
    journal: Vec<EntryDto>,
    verdict: VerdictDto,
}

impl PromotedTrace {
    /// The trace name.
    #[must_use]
    pub fn name(&self) -> &TraceName {
        &self.name
    }

    /// The number of journal rows.
    #[must_use]
    pub fn steps(&self) -> usize {
        self.journal.len()
    }

    /// Parses a corpus file.
    ///
    /// # Errors
    ///
    /// Returns the serde error on an unknown variant, field, or bad frame, or a schema mismatch.
    pub fn parse(text: &str) -> Result<Self, String> {
        let trace: Self = serde_json::from_str(text).map_err(|e| e.to_string())?;
        if trace.schema != SCHEMA {
            return Err(format!("schema `{}`, expected `{SCHEMA}`", trace.schema));
        }
        Ok(trace)
    }

    /// The pretty JSON corpus bytes, newline-terminated, in declaration field order.
    ///
    /// # Errors
    ///
    /// Returns the serde error.
    pub fn to_json(&self) -> Result<String, String> {
        serde_json::to_string_pretty(self)
            .map(|s| s + "\n")
            .map_err(|e| e.to_string())
    }
}

/// [`Provenance`] in the file, kebab-cased (`observed-fake`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum ProvenanceDto {
    ObservedLive,
    ObservedFake,
    DecodedCorpus,
    Synthetic,
}

impl From<Provenance> for ProvenanceDto {
    fn from(p: Provenance) -> Self {
        match p {
            Provenance::ObservedLive => Self::ObservedLive,
            Provenance::ObservedFake => Self::ObservedFake,
            Provenance::DecodedCorpus => Self::DecodedCorpus,
            Provenance::Synthetic => Self::Synthetic,
        }
    }
}

impl From<ProvenanceDto> for Provenance {
    fn from(p: ProvenanceDto) -> Self {
        match p {
            ProvenanceDto::ObservedLive => Self::ObservedLive,
            ProvenanceDto::ObservedFake => Self::ObservedFake,
            ProvenanceDto::DecodedCorpus => Self::DecodedCorpus,
            ProvenanceDto::Synthetic => Self::Synthetic,
        }
    }
}

/// One init-view object.
// One bool per `ObjView` field: the faithful mirror.
#[allow(clippy::struct_excessive_bools)]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ObjDto {
    obj: ObjRef,
    parent: Option<ObjRef>,
    plugged: bool,
    bus_visible: bool,
    bind: BindDto,
    link_up: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
enum BindDto {
    Unbound,
    Kernel,
    Vfio,
}

/// One journal row. Captures are not stored: [`RunJournal::append`] derives them from the
/// attempts.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct EntryDto {
    record: RecordDto,
    attempts: Vec<AttemptDto>,
}

/// [`ActuationRecord`], ids as their raw numbers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
enum RecordDto {
    DpniCreated {
        dpni: u32,
        container: Option<u32>,
    },
    DprcCreated {
        dprc: u32,
    },
    PoolObjectCreated {
        object: ObjRef,
        container: Option<u32>,
    },
    DpseciCreated {
        object: ObjRef,
        container: Option<u32>,
    },
    DpswCreated {
        object: ObjRef,
        container: Option<u32>,
    },
    DpdmuxCreated {
        object: ObjRef,
        container: Option<u32>,
    },
    Connected {
        ancestor: u32,
        dpni: u32,
        peer: ObjRef,
    },
    SwitchPortConnected {
        ancestor: u32,
        dpsw: ObjRef,
        ifx: u32,
        peer: ObjRef,
    },
    DpniBound {
        dpni: u32,
    },
    DprcBound {
        dprc: u32,
    },
}

/// [`Attempt`] with its frames as lowercase hex.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct AttemptDto {
    seq: u64,
    #[serde(with = "frame")]
    command: [u8; 64],
    outcome: OutcomeDto,
    family: String,
    verb: String,
    provenance: ProvenanceDto,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
enum OutcomeDto {
    Answered(#[serde(with = "frame")] [u8; 64]),
    Refused { errno: i32 },
}

/// The recorded verdict of both machines, one row per admitted step.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct VerdictDto {
    lifecycle: Vec<StepDto>,
    orchestration: Vec<StepDto>,
}

/// One admitted step: its journal index, its action and unknowns rendered with `Debug`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct StepDto {
    index: usize,
    action: String,
    unknowns: Vec<String>,
}

/// Serde glue holding a 64-byte frame as hex; any other length fails the parse.
mod frame {
    use crate::board::capture::hexbytes;

    // serde's `with` contract fixes the `&[u8; 64]` receiver.
    #[allow(clippy::trivially_copy_pass_by_ref)]
    pub fn serialize<S: serde::Serializer>(bytes: &[u8; 64], s: S) -> Result<S::Ok, S::Error> {
        hexbytes::serialize(bytes, s)
    }

    pub fn deserialize<'de, D: serde::Deserializer<'de>>(d: D) -> Result<[u8; 64], D::Error> {
        let bytes = hexbytes::deserialize(d)?;
        let len = bytes.len();
        bytes
            .try_into()
            .map_err(|_| serde::de::Error::custom(format!("frame of {len} bytes, expected 64")))
    }
}

fn obj_ref(o: ObjectRef) -> ObjRef {
    ObjRef {
        fam: o.family(),
        num: o.ordinal(),
    }
}

fn object_ref(o: ObjRef) -> ObjectRef {
    ObjectRef::new(o.fam, o.num)
}

impl From<&ActuationRecord> for RecordDto {
    fn from(r: &ActuationRecord) -> Self {
        let c = |c: Option<DprcId>| c.map(DprcId::into_inner);
        match *r {
            ActuationRecord::DpniCreated { dpni, container } => Self::DpniCreated {
                dpni: dpni.into_inner(),
                container: c(container),
            },
            ActuationRecord::DprcCreated { dprc } => Self::DprcCreated {
                dprc: dprc.into_inner(),
            },
            ActuationRecord::PoolObjectCreated { object, container } => Self::PoolObjectCreated {
                object: obj_ref(object),
                container: c(container),
            },
            ActuationRecord::DpseciCreated { object, container } => Self::DpseciCreated {
                object: obj_ref(object),
                container: c(container),
            },
            ActuationRecord::DpswCreated { object, container } => Self::DpswCreated {
                object: obj_ref(object),
                container: c(container),
            },
            ActuationRecord::DpdmuxCreated { object, container } => Self::DpdmuxCreated {
                object: obj_ref(object),
                container: c(container),
            },
            ActuationRecord::Connected {
                ancestor,
                dpni,
                peer,
            } => Self::Connected {
                ancestor: ancestor.into_inner(),
                dpni: dpni.into_inner(),
                peer: obj_ref(peer),
            },
            ActuationRecord::SwitchPortConnected {
                ancestor,
                dpsw,
                ifx,
                peer,
            } => Self::SwitchPortConnected {
                ancestor: ancestor.into_inner(),
                dpsw: obj_ref(dpsw),
                ifx,
                peer: obj_ref(peer),
            },
            ActuationRecord::DpniBound { dpni } => Self::DpniBound {
                dpni: dpni.into_inner(),
            },
            ActuationRecord::DprcBound { dprc } => Self::DprcBound {
                dprc: dprc.into_inner(),
            },
        }
    }
}

impl From<RecordDto> for ActuationRecord {
    fn from(r: RecordDto) -> Self {
        let c = |c: Option<u32>| c.map(DprcId::new);
        match r {
            RecordDto::DpniCreated { dpni, container } => Self::DpniCreated {
                dpni: DpniId::new(dpni),
                container: c(container),
            },
            RecordDto::DprcCreated { dprc } => Self::DprcCreated {
                dprc: DprcId::new(dprc),
            },
            RecordDto::PoolObjectCreated { object, container } => Self::PoolObjectCreated {
                object: object_ref(object),
                container: c(container),
            },
            RecordDto::DpseciCreated { object, container } => Self::DpseciCreated {
                object: object_ref(object),
                container: c(container),
            },
            RecordDto::DpswCreated { object, container } => Self::DpswCreated {
                object: object_ref(object),
                container: c(container),
            },
            RecordDto::DpdmuxCreated { object, container } => Self::DpdmuxCreated {
                object: object_ref(object),
                container: c(container),
            },
            RecordDto::Connected {
                ancestor,
                dpni,
                peer,
            } => Self::Connected {
                ancestor: DprcId::new(ancestor),
                dpni: DpniId::new(dpni),
                peer: object_ref(peer),
            },
            RecordDto::SwitchPortConnected {
                ancestor,
                dpsw,
                ifx,
                peer,
            } => Self::SwitchPortConnected {
                ancestor: DprcId::new(ancestor),
                dpsw: object_ref(dpsw),
                ifx,
                peer: object_ref(peer),
            },
            RecordDto::DpniBound { dpni } => Self::DpniBound {
                dpni: DpniId::new(dpni),
            },
            RecordDto::DprcBound { dprc } => Self::DprcBound {
                dprc: DprcId::new(dprc),
            },
        }
    }
}

impl From<&Attempt> for AttemptDto {
    fn from(a: &Attempt) -> Self {
        Self {
            seq: a.seq,
            command: a.command,
            outcome: match a.outcome {
                Outcome::Answered(response) => OutcomeDto::Answered(response),
                Outcome::Refused { errno } => OutcomeDto::Refused { errno },
            },
            family: a.family.to_owned(),
            verb: a.verb.to_owned(),
            provenance: a.provenance.into(),
        }
    }
}

impl From<&AttemptDto> for Attempt {
    fn from(a: &AttemptDto) -> Self {
        // ponytail: leaks the two names per attempt to meet the `&'static str` fields of
        // `dpaa2_trace::Attempt`; resolve against the IR verb table if replay ever runs hot.
        let leak = |s: &str| -> &'static str { Box::leak(s.to_owned().into_boxed_str()) };
        Self {
            seq: a.seq,
            command: a.command,
            outcome: match a.outcome {
                OutcomeDto::Answered(response) => Outcome::Answered(response),
                OutcomeDto::Refused { errno } => Outcome::Refused { errno },
            },
            family: leak(&a.family),
            verb: leak(&a.verb),
            provenance: a.provenance.into(),
        }
    }
}

/// Why a run does not promote: the lift stopped or either machine refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PromotionError {
    /// The lifecycle lift stopped at an entry.
    Unliftable(lift::LiftFinding),
    /// The lifecycle machine refused a step.
    Lifecycle(conformance::Refusal),
    /// The orchestration machine refused a step.
    Orchestration(orchestration::Refusal),
}

impl PromotionError {
    /// The journal index of the stopping or refusing step.
    #[must_use]
    pub fn step(&self) -> usize {
        match self {
            Self::Unliftable(f) => f.index,
            Self::Lifecycle(r) => r.index,
            Self::Orchestration(r) => r.index,
        }
    }
}

impl fmt::Display for PromotionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unliftable(l) => write!(f, "lift stopped at step {}: {}", l.index, l.cause),
            Self::Lifecycle(r) => write!(f, "lifecycle {r}"),
            Self::Orchestration(r) => write!(f, "orchestration {r}"),
        }
    }
}

/// A frozen trace that fails replay, naming the trace and the step.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReplayFailure {
    /// The trace name.
    pub trace: TraceName,
    /// The journal index of the failing step.
    pub step: usize,
    /// What failed: the refusal, the lift stop, or the drifting verdict rows.
    pub what: String,
}

impl fmt::Display for ReplayFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "frozen trace `{}` fails replay at step {}: {}",
            self.trace, self.step, self.what
        )
    }
}

/// The journal's rows as file rows; the trace witness shares them (ADR-0027).
pub(crate) fn entries(journal: &RunJournal) -> Vec<EntryDto> {
    journal
        .entries()
        .map(|e| EntryDto {
            record: (&e.record).into(),
            attempts: e.attempts.iter().map(Into::into).collect(),
        })
        .collect()
}

/// The journal file rows rebuild; captures re-derive from the attempts.
pub(crate) fn rebuild(rows: &[EntryDto]) -> RunJournal {
    let mut journal = RunJournal::new();
    for e in rows {
        journal.append(e.record.into(), e.attempts.iter().map(Into::into).collect());
    }
    journal
}

/// Lifts and checks `journal` on both machines and renders the admitted verdict.
fn derive(init: &MachineView, journal: &RunJournal) -> Result<VerdictDto, PromotionError> {
    let steps = lift::lift(journal).map_err(PromotionError::Unliftable)?;
    let life = conformance::check(init, journal, &steps).map_err(PromotionError::Lifecycle)?;
    let orch = orchestration::check(&orchestration::lift(journal).steps)
        .map_err(PromotionError::Orchestration)?;
    Ok(VerdictDto {
        lifecycle: life
            .steps
            .iter()
            .map(|s| row(s.index, &s.action, &s.unknowns))
            .collect(),
        orchestration: orch
            .steps
            .iter()
            .map(|s| row(s.index, &s.action, &s.unknowns))
            .collect(),
    })
}

fn row(index: usize, action: &impl fmt::Debug, unknowns: &[impl fmt::Debug]) -> StepDto {
    StepDto {
        index,
        action: format!("{action:?}"),
        unknowns: unknowns.iter().map(|u| format!("{u:?}")).collect(),
    }
}

/// Promotes an admitted run into a frozen trace with its verdict recorded (ADR-0025 §4).
///
/// # Errors
///
/// Returns the lift stop or the refusal of either machine; a refused run never promotes.
pub fn promote(
    name: TraceName,
    provenance: Provenance,
    init: &MachineView,
    journal: &RunJournal,
) -> Result<PromotedTrace, PromotionError> {
    let verdict = derive(init, journal)?;
    Ok(PromotedTrace {
        schema: SCHEMA.to_owned(),
        name,
        provenance: provenance.into(),
        init: init
            .objs
            .iter()
            .map(|(obj, v)| ObjDto {
                obj: *obj,
                parent: v.parent,
                plugged: v.plugged,
                bus_visible: v.bus_visible,
                bind: match v.bind {
                    BindView::Unbound => BindDto::Unbound,
                    BindView::Kernel => BindDto::Kernel,
                    BindView::Vfio => BindDto::Vfio,
                },
                link_up: v.link_up,
            })
            .collect(),
        edges: init.edges.iter().copied().collect(),
        journal: entries(journal),
        verdict,
    })
}

/// Re-derives a frozen trace's verdict and compares it with the recorded one (rule 6).
///
/// # Errors
///
/// Returns a [`ReplayFailure`] on a lift stop, a refusal, or a verdict drift.
pub fn replay(trace: &PromotedTrace) -> Result<(), ReplayFailure> {
    let fail = |step, what| ReplayFailure {
        trace: trace.name.clone(),
        step,
        what,
    };
    let init = MachineView {
        objs: trace
            .init
            .iter()
            .map(|o| {
                let view = ObjView {
                    parent: o.parent,
                    plugged: o.plugged,
                    bus_visible: o.bus_visible,
                    bind: match o.bind {
                        BindDto::Unbound => BindView::Unbound,
                        BindDto::Kernel => BindView::Kernel,
                        BindDto::Vfio => BindView::Vfio,
                    },
                    link_up: o.link_up,
                };
                (o.obj, view)
            })
            .collect(),
        edges: trace.edges.iter().copied().collect(),
    };
    let journal = rebuild(&trace.journal);
    let derived = derive(&init, &journal).map_err(|e| fail(e.step(), e.to_string()))?;
    for (machine, recorded, derived) in [
        ("lifecycle", &trace.verdict.lifecycle, &derived.lifecycle),
        (
            "orchestration",
            &trace.verdict.orchestration,
            &derived.orchestration,
        ),
    ] {
        let len = recorded.len().max(derived.len());
        if let Some(i) = (0..len).find(|&i| recorded.get(i) != derived.get(i)) {
            let step = recorded.get(i).or(derived.get(i)).map_or(i, |s| s.index);
            return Err(fail(
                step,
                format!(
                    "{machine} verdict drifts: recorded {:?}, re-derived {:?}",
                    recorded.get(i),
                    derived.get(i)
                ),
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Answered and refused attempts survive the file as hex frames (ADR-0027).
    #[test]
    fn attempts_round_trip_through_the_file() {
        let mut command = [0u8; 64];
        command[0] = 0xab;
        let answered = Attempt {
            seq: 7,
            command,
            outcome: Outcome::Answered([0x5c; 64]),
            family: "dpni",
            verb: "create",
            provenance: Provenance::ObservedLive,
        };
        let refused = Attempt {
            outcome: Outcome::Refused { errno: 16 },
            seq: 8,
            ..answered
        };
        for a in [answered, refused] {
            let text = serde_json::to_string(&AttemptDto::from(&a)).unwrap();
            let back: AttemptDto = serde_json::from_str(&text).unwrap();
            assert_eq!(Attempt::from(&back), a);
        }
        let short = r#"{"seq":0,"command":"ab","outcome":{"Refused":{"errno":1}},"family":"dpni","verb":"create","provenance":"synthetic"}"#;
        assert!(serde_json::from_str::<AttemptDto>(short).is_err());
    }
}
