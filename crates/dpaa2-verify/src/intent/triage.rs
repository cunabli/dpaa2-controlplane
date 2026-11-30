//! Offline conformance triage of a journal witness (trace-conformance spec "A refused step is
//! dispositioned, never a CI gate" and "Admitted traces promote into the gating replay corpus";
//! ADR-0025 §3/§4, ADR-0028; bead dpaa2-controlplane-4dy6.15).
//!
//! [`triage`] lifts and checks the witnessed run on both machines. A lift stop or a refusal is
//! dispositioned against the indicator catalog into a sighting or a finding; an admitted run
//! promotes into the corpus. Every class is a triage outcome, never an error: only unreadable
//! inputs, failed writes, and a corpus name collision come back as `Err`.

use std::fmt;
use std::fs;
use std::io::Write as _;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::board::adapter::MachineView;
use crate::board::verdict::REFERENCE_PAIR;
use crate::intent::catalog::Catalog;
use crate::intent::disposition::{self, Disposition, Finding, SightingRecord};
use crate::intent::promotion::{self, TraceName};
use crate::intent::{conformance, lift, orchestration, witness};

/// The schema tag every `triage.json` carries.
const SCHEMA: &str = "dpaa2-verify/triage/v1";

/// One triage run's inputs.
pub struct Request<'a> {
    /// The journal witness file.
    pub witness: &'a Path,
    /// The init view: the frozen trace's first state.
    pub init: &'a MachineView,
    /// The promotion name, the corpus file stem.
    pub name: TraceName,
    /// The triage date `YYYY-MM-DD`, stamped into a sighting snippet.
    pub date: &'a str,
    /// The triage artifacts directory.
    pub out: &'a Path,
    /// The promoted-trace corpus directory.
    pub corpus: &'a Path,
}

/// The triage outcome class; none of them fails a build.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Class {
    /// Both machines admit; the run promoted.
    Admitted,
    /// A refusal the catalog explains.
    Sighting,
    /// A refusal no catalog row explains.
    Finding,
}

/// The `triage.json` summary.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Triage {
    /// The schema tag.
    pub schema: String,
    /// The outcome class.
    pub class: Class,
    /// The promotion name.
    pub trace: TraceName,
    /// The witness file judged, as given.
    pub witness: PathBuf,
    /// The witness's journal rows.
    pub steps: usize,
    /// The refusing or stopping step's journal position; absent when admitted.
    pub refusing_step: Option<usize>,
    /// The matched indicator, on a sighting.
    pub indicator: Option<String>,
    /// The class payload: the corpus file, `sighting.cue`, or `finding.json`.
    pub artifact: PathBuf,
}

impl fmt::Display for Triage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let class = match self.class {
            Class::Admitted => "admitted",
            Class::Sighting => "sighting",
            Class::Finding => "finding",
        };
        writeln!(f, "triage: {class} ({} journal steps)", self.steps)?;
        if let Some(step) = self.refusing_step {
            writeln!(f, "refusing step: {step}")?;
        }
        if let Some(id) = &self.indicator {
            writeln!(f, "indicator: {id}")?;
        }
        write!(f, "artifact: {}", self.artifact.display())
    }
}

/// `finding.json`: the finding with the witness path as its evidence citation.
#[derive(Serialize)]
struct FindingFile<'a> {
    witness: &'a Path,
    #[serde(flatten)]
    finding: &'a Finding,
}

/// Triages one witnessed run and writes its artifacts (see the module doc).
///
/// # Errors
///
/// Returns an unreadable or invalid witness, a bad name, a failed write, a corpus file that
/// already exists, or a promotion that refuses a run the checks just admitted.
pub fn triage(req: &Request<'_>) -> Result<Triage, String> {
    if req.name.as_str().is_empty()
        || !req
            .name
            .as_str()
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return Err(format!(
            "trace name `{}` is not a plain file stem ([A-Za-z0-9_-]+)",
            req.name
        ));
    }
    let text = fs::read_to_string(req.witness)
        .map_err(|e| format!("reading {}: {e}", req.witness.display()))?;
    let (journal, provenance) = witness::parse(&text)?;

    let catalog = Catalog::load();
    let fw = &*REFERENCE_PAIR.mc_firmware;
    let disposed = match lift::lift(&journal) {
        Err(stop) => Some(disposition::of_lift(&catalog, fw, &journal, &stop)),
        Ok(steps) => match conformance::check(req.init, &journal, &steps) {
            Err(r) => Some(disposition::of_lifecycle(&catalog, fw, &journal, &r)),
            Ok(_) => orchestration::check(&orchestration::lift(&journal).steps)
                .err()
                .map(|r| disposition::of_orchestration(&catalog, fw, &journal, &r)),
        },
    };

    fs::create_dir_all(req.out).map_err(|e| format!("creating {}: {e}", req.out.display()))?;
    let (class, refusing_step, indicator, artifact) = match disposed {
        None => {
            let trace = promotion::promote(req.name.clone(), provenance, req.init, &journal)
                .map_err(|e| {
                    format!("internal: both machines admitted but promotion refused: {e}")
                })?;
            let path = req.corpus.join(format!("{}.json", req.name));
            write_new(&path, &trace.to_json()?)?;
            (Class::Admitted, None, None, path)
        }
        Some(Disposition::Sighting(s)) => {
            let path = req.out.join("sighting.cue");
            write(&path, &sighting_cue(&s, req))?;
            (Class::Sighting, Some(s.step), Some(s.indicator), path)
        }
        Some(Disposition::Finding(f)) => {
            let path = req.out.join("finding.json");
            let file = FindingFile {
                witness: req.witness,
                finding: &f,
            };
            write(&path, &pretty(&file)?)?;
            (Class::Finding, Some(f.step), None, path)
        }
    };
    let triage = Triage {
        schema: SCHEMA.to_owned(),
        class,
        trace: req.name.clone(),
        witness: req.witness.to_path_buf(),
        steps: journal.entries().count(),
        refusing_step,
        indicator,
        artifact,
    };
    write(&req.out.join("triage.json"), &pretty(&triage)?)?;
    Ok(triage)
}

/// The `#Sighting` element for human merge into `indicators.cue`. The evidence anchors the
/// matched verb in the witness file itself; nothing is minted (ADR-0028).
fn sighting_cue(s: &SightingRecord, req: &Request<'_>) -> String {
    let q = |v: &str| serde_json::Value::from(v).to_string();
    let file = req.witness.display().to_string();
    let dir = req
        .witness
        .parent()
        .and_then(Path::file_name)
        .map_or_else(|| ".".into(), |d| d.to_string_lossy());
    let stem = req
        .witness
        .file_stem()
        .map_or_else(|| "witness".into(), |s| s.to_string_lossy());
    let (family, verb) = &s.witness;
    format!(
        "// Sighting of indicator `{id}` on fw {fw}, triaged {date} (trace `{trace}`).\n\
         // Witness: {family}.{verb} at journal step {step} of {file}.\n\
         // Append to indicators.{qid}.sightings in data/dpaa2/lx2160a/indicators.cue after review.\n\
         {{\n\
         \tobserved: dpaa2.#Evidence & {{\n\
         \t\tid:         {eid}\n\
         \t\tfile:       {qfile}\n\
         \t\tanchor:     {anchor}\n\
         \t\tprovenance: _pin\n\
         \t}}\n\
         \tfw: {qfw}\n\
         }}\n",
        id = s.indicator,
        fw = s.fw,
        date = req.date,
        trace = req.name,
        step = s.step,
        qid = q(&s.indicator),
        eid = q(&format!("{dir}/{stem}@A0")),
        qfile = q(&file),
        anchor = q(&format!("\"verb\": \"{verb}\"")),
        qfw = q(&s.fw),
    )
}

fn pretty(v: &impl Serialize) -> Result<String, String> {
    serde_json::to_string_pretty(v)
        .map(|s| s + "\n")
        .map_err(|e| e.to_string())
}

fn write(path: &Path, text: &str) -> Result<(), String> {
    fs::write(path, text).map_err(|e| format!("writing {}: {e}", path.display()))
}

/// Writes a corpus file, refusing to replace one already frozen.
fn write_new(path: &Path, text: &str) -> Result<(), String> {
    fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .and_then(|mut f| f.write_all(text.as_bytes()))
        .map_err(|e| format!("writing {}: {e}", path.display()))
}
