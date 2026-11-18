//! The committed generated suites, rebuilt from their frozen ITF traces
//! (bead dpaa2-controlplane-bhd): each suite's spec is read back from its
//! committed plan, so regeneration is anchored on the trace and the plan,
//! never on the committed script text.

#![allow(dead_code)] // each test binary uses its own slice of the module

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use dpaa2_verify::board::adapter::{MbtTrace, parse_mbt_trace};
use dpaa2_verify::board::generate::{
    Hook, RecoveryGuarantee, ReferenceStep, Suite, SuiteKind, SuitePlan, SuiteSpec, generate,
    stitch_faces,
};
use dpaa2_verify::board::safety::{RunClass, TrafficClass};

/// The repository root.
pub fn repo() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// One committed generated suite: its directory, plan, trace, and spec.
pub struct Committed {
    /// Scenario id (`V-DPNI-1`).
    pub id: String,
    /// The scenario directory.
    pub dir: PathBuf,
    /// The committed plan.
    pub plan: SuitePlan,
    /// The trace the suite renders (stitched for a multi-face suite).
    pub trace: MbtTrace,
    /// The spec rebuilt from the plan.
    pub spec: SuiteSpec,
}

impl Committed {
    /// The committed script path.
    pub fn script_path(&self) -> PathBuf {
        self.dir.join(format!("{}.sh", self.id))
    }

    /// The committed post-boot script path.
    pub fn postboot_path(&self) -> PathBuf {
        self.dir.join(format!("{}-postboot.sh", self.id))
    }

    /// Regenerates the suite with the current generator.
    pub fn regenerate(&self) -> Suite {
        generate(&self.spec, &self.trace, RecoveryGuarantee::Verified)
            .unwrap_or_else(|e| panic!("{}: {e}", self.id))
    }
}

fn class_of(display: &str) -> TrafficClass {
    match display {
        "object-lifecycle-only" => TrafficClass::ObjectLifecycleOnly,
        "link-signaling" => TrafficClass::LinkSignaling,
        "traffic-bearing" => TrafficClass::TrafficBearing,
        other => panic!("unknown class `{other}`"),
    }
}

fn read(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

/// The trace a plan names: one ITF file, or the stitched faces of a
/// multi-face suite (its plan steps carry the face labels in order).
fn trace_of(plan: &SuitePlan, dir: &Path) -> (MbtTrace, BTreeMap<usize, String>) {
    if Path::new(&plan.trace_file)
        .extension()
        .and_then(|e| e.to_str())
        == Some("json")
    {
        return (
            parse_mbt_trace(&read(&repo().join(&plan.trace_file))).expect("parse trace"),
            BTreeMap::new(),
        );
    }
    let stem = Path::new(&plan.trace_file)
        .file_stem()
        .and_then(|s| s.to_str())
        .expect("trace stem")
        .to_owned();
    let faces: Vec<(String, MbtTrace)> = plan
        .steps
        .iter()
        .filter_map(|s| s.face.clone())
        .enumerate()
        .map(|(i, label)| {
            let path = dir.join(format!("{stem}.face{}.itf.json", i + 1));
            (label, parse_mbt_trace(&read(&path)).expect("parse face"))
        })
        .collect();
    let stitched = stitch_faces(&faces).expect("stitch faces");
    (stitched.trace, stitched.face_markers)
}

/// Every committed generated suite: a scenario directory holding a
/// `<id>.plan.json` that names a trace, beside its `<id>.sh`.
pub fn committed() -> Vec<Committed> {
    let board = repo().join("models/board");
    let mut dirs: Vec<PathBuf> = std::fs::read_dir(&board)
        .expect("models/board")
        .map(|e| e.expect("entry").path())
        .filter(|p| p.is_dir())
        .collect();
    dirs.sort();
    let mut out = Vec::new();
    for dir in dirs {
        let id = dir
            .file_name()
            .and_then(|n| n.to_str())
            .expect("id")
            .to_owned();
        let plan_path = dir.join(format!("{id}.plan.json"));
        if !plan_path.exists() {
            continue;
        }
        let json = read(&plan_path);
        if !json.contains("\"trace_file\"") {
            continue;
        }
        let plan: SuitePlan = serde_json::from_str(&json).expect("parse plan");
        let (trace, face_markers) = trace_of(&plan, &dir);
        let traced = trace.steps.len();
        let postboot = dir.join(format!("{id}-postboot.sh"));
        let kind = if !postboot.exists() {
            SuiteKind::Standard
        } else if read(&postboot).contains("reboot-persistence") {
            SuiteKind::RebootPersistence
        } else {
            SuiteKind::RecoveryVerification
        };
        let spec = SuiteSpec {
            id: id.clone(),
            run: RunClass {
                class: class_of(&plan.class),
                flagged: plan.flagged,
            },
            kind,
            trace_file: plan.trace_file.clone(),
            hook: plan.hook.as_ref().map(|path| Hook {
                path: path.clone(),
                contents: read(&repo().join(path)),
            }),
            create_args: plan.create_args.clone(),
            expected_refusals: plan
                .steps
                .iter()
                .filter_map(|s| s.refusal.clone().map(|r| (s.index, r)))
                .collect(),
            pool_record: plan.pool_record,
            face_markers,
            step_notes: plan
                .steps
                .iter()
                .filter_map(|s| s.note.clone().map(|n| (s.index, n)))
                .collect(),
            references: plan
                .steps
                .iter()
                .filter(|s| s.index >= traced)
                .filter_map(|s| {
                    s.reference.clone().map(|cites| ReferenceStep {
                        title: s.title.clone(),
                        cites,
                    })
                })
                .collect(),
        };
        out.push(Committed {
            id,
            dir,
            plan,
            trace,
            spec,
        });
    }
    out
}
