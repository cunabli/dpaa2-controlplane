//! The committed board artifacts under `models/board/` must stay
//! readable by the code that consumes them: the driver's probe-plan
//! parser and envelope, and the adapter's `--mbt` trace parser. A plan
//! or trace that stops parsing — or a plan that stops clearing the
//! safety envelope — fails here rather than on the board, in front of an
//! operator, mid-sitting.

mod board_suites;

use std::path::PathBuf;

use dpaa2_api::core::family::Family;
use dpaa2_verify::board::adapter::{
    Actuation, Binding, CreateArgs, MbtTrace, ModelAction, actuation, created_object,
    parse_mbt_trace,
};
use dpaa2_verify::board::driver::{check_plan, parse_probe_plan};
use dpaa2_verify::board::generate::{
    RecoveryGuarantee, SuiteKind, SuiteSpec, generate, generate_inline,
};
use dpaa2_verify::board::safety::{RunClass, TrafficClass};

/// Every committed artifact whose name ends in `suffix`, one per
/// scenario directory (`models/board/<id>/`).
fn board_files(suffix: &str) -> Vec<PathBuf> {
    let board = format!("{}/../../models/board", env!("CARGO_MANIFEST_DIR"));
    let mut found: Vec<PathBuf> = std::fs::read_dir(&board)
        .expect("models/board")
        .filter_map(|e| {
            let dir = e.expect("scenario dir").path();
            dir.is_dir().then_some(dir)
        })
        .flat_map(|dir| {
            std::fs::read_dir(&dir)
                .expect("scenario dir")
                .map(|e| e.expect("artifact").path())
                .filter(|p| {
                    p.file_name()
                        .and_then(|n| n.to_str())
                        .is_some_and(|n| n.ends_with(suffix))
                })
                .collect::<Vec<_>>()
        })
        .collect();
    found.sort();
    found
}

/// Every `*.mc` capture file under `models/board/`, walked recursively from
/// the board root so a suite's `corpus/` subdir is covered alongside its
/// hand-banked fixtures.
fn capture_files() -> Vec<PathBuf> {
    let board = PathBuf::from(format!("{}/../../models/board", env!("CARGO_MANIFEST_DIR")));
    let mut found = Vec::new();
    let mut stack = vec![board];
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(&dir).expect("board dir") {
            let path = entry.expect("entry").path();
            if path.is_dir() {
                stack.push(path);
            } else if path.extension().and_then(|e| e.to_str()) == Some("mc") {
                found.push(path);
            }
        }
    }
    found.sort();
    found
}

/// The dpsw-typestate D7 promise: the corpus format is asserted by a parse
/// round-trip at commit time. Every committed `*.mc` — the hand-banked fixture
/// and each banked sitting corpus — must parse to at least one CMD/RSP step, or
/// the recorder's grammar has drifted out from under the corpus (bead
/// dpaa2-controlplane-dbf.18).
#[test]
fn committed_captures_parse_with_at_least_one_step() {
    use dpaa2_verify::board::capture::Corpus;
    let captures = capture_files();
    // 1 hand-banked V-DPSW-2 fixture + the 11-file V-DPSW-2 discovery corpus
    // + the 9-file V-DPSW-5 witness corpus (bead dpaa2-controlplane-dbf.19)
    // + the 7-file V-DPDMUX-4 witness corpus (bead dpaa2-controlplane-17y.23;
    // the truncated step-0 capture stays unbanked — verbatim-only);
    // a count below that is an accidentally-empty walk passing vacuously.
    assert!(
        captures.len() >= 28,
        "expected the committed captures under models/board, found {captures:?}"
    );
    for path in captures {
        let text = std::fs::read_to_string(&path).expect("read committed capture");
        let corpus = Corpus::parse(&text).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        assert!(
            !corpus.steps.is_empty(),
            "{}: parsed no CMD/RSP step",
            path.display()
        );
    }
}

#[test]
fn committed_probe_plans_parse_and_clear_the_envelope() {
    let plans = board_files("probes.json");
    // V-DPRTC-1/2/3 (plus V-DPRTC-3's postboot half), V-DPDBG-1, the
    // task-5.9 refusal plans V-DPAIOP-1 / V-DPSECI-1 / V-DPNI-2, and the
    // task-4.1 fit-check plan V-FIT-1: a count that drops means a plan was
    // renamed out of the driver's reach, which would pass silently as an
    // empty walk.
    assert!(
        plans.len() >= 9,
        "expected the committed probe plans under models/board, found {plans:?}"
    );
    for path in plans {
        let json = std::fs::read_to_string(&path).expect("read committed plan");
        let plan = parse_probe_plan(&json).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        // The class the plan declares is the class it runs under, and
        // link/traffic classes are refused unflagged (ADR-0003 §5).
        let run = RunClass {
            class: plan.class,
            flagged: plan.class != TrafficClass::ObjectLifecycleOnly,
        };
        check_plan(run, &plan).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    }
}

/// The per-step `step-N-err.txt` and the teardown's `dmesg.txt` ride the
/// harness library every regenerated suite sources (bead
/// dpaa2-controlplane-bhd): the script sources it, the library names both.
#[test]
fn a_committed_trace_regenerates_with_stderr_and_kernel_log_capture() {
    let path = format!(
        "{}/../../models/board/V-READBACK-1/vreadback1.itf.json",
        env!("CARGO_MANIFEST_DIR")
    );
    let json = std::fs::read_to_string(&path).expect("read committed trace");
    let trace = parse_mbt_trace(&json).expect("parse trace");
    let spec = SuiteSpec {
        id: "V-READBACK-1".to_owned(),
        run: RunClass {
            class: TrafficClass::ObjectLifecycleOnly,
            flagged: false,
        },
        kind: SuiteKind::Standard,
        trace_file: path.clone(),
        hook: None,
        create_args: CreateArgs::default(),
        expected_refusals: std::collections::BTreeMap::new(),
        pool_record: false,
        face_markers: std::collections::BTreeMap::new(),
        step_notes: std::collections::BTreeMap::new(),
        references: Vec::new(),
    };
    let suite = generate(&spec, &trace, RecoveryGuarantee::Verified).expect("generate");
    assert!(suite.script.contains(". \"$LIB\""), "{}", suite.script);
    let lib = std::fs::read_to_string(board_suites::repo().join(LIB)).expect("read the library");
    assert!(lib.contains("step-$1-err.txt"), "{lib}");
    assert!(lib.contains("dmesg.txt"), "{lib}");
}

/// The hand-blessed harness library every generated suite sources.
const LIB: &str = "models/board/harness-lib.sh";

/// The library's section the generator never inlined: everything from this
/// marker on is the teardown ladder the data lines call.
const LIB_ROWS: &str = "\n# --- teardown rows (bead dpaa2-controlplane-bhd) ---\n";

/// Suites left in their committed bytes, by name and reason: they no longer
/// regenerate from their frozen trace and are not regenerated over.
const RETIRED: [(&str, &str); 1] = [(
    "V-LINK-5",
    "retired with its answer; its trace was re-frozen from the amended model, \
     which no longer reaches the unplug step the committed script drives",
)];

/// Committed plans the current generator would render differently, left
/// unregenerated: only the retired suites, whose plans stay in their committed
/// bytes (bead dpaa2-controlplane-lah.25.4). A plan that regenerates
/// byte-identical must leave this list.
const PLAN_DRIFT: [&str; 1] = ["V-LINK-5"];

/// The text between `first` (a whole line) and the end of the line opening
/// with `last`, inclusive.
fn section<'a>(text: &'a str, first: &str, last: &str) -> Option<(usize, &'a str)> {
    let start = text.find(first)?;
    let tail = &text[start..];
    let last_at = tail.find(last)?;
    let end = last_at + tail[last_at..].find('\n')? + 1;
    Some((start, &tail[..end]))
}

/// One created object's teardown as `(family, var, parent, unbind, sever)`.
type Row = (String, String, String, bool, String);

/// The rows a split script's data lines carry.
fn data_rows(teardown: &str) -> Vec<Row> {
    teardown
        .lines()
        .filter_map(|l| l.trim_start().strip_prefix("teardown_obj "))
        .map(|rest| {
            let t: Vec<&str> = rest.split_whitespace().collect();
            let unquote = |s: &str| s.trim_matches('"').replace(":-}", "}");
            (
                t[0].to_owned(),
                unquote(t[1]),
                unquote(t[2]),
                t[3] == "1",
                t[4].to_owned(),
            )
        })
        .collect()
}

/// The rows an inline teardown's per-object command lines carry.
fn inline_rows(teardown: &str) -> Vec<Row> {
    let mut rows: Vec<Row> = Vec::new();
    let mut open: Option<Row> = None;
    for line in teardown.lines() {
        let Some(rest) = line.trim_start().strip_prefix("[ -n \"") else {
            continue;
        };
        let var = rest.split(":-}").next().unwrap_or_default().to_owned() + "}";
        let row = open.get_or_insert_with(|| {
            (
                String::new(),
                var.clone(),
                "-".to_owned(),
                false,
                "-".to_owned(),
            )
        });
        let run = line.rsplit("&& ").next().unwrap_or_default();
        if let Some(r) = run.strip_prefix("restool dprc disconnect ") {
            r.split_whitespace()
                .next()
                .unwrap_or_default()
                .clone_into(&mut row.4);
        } else if line.contains("driver/unbind") {
            row.3 = true;
        } else if line.contains("--plugged=0") {
            let after = run.strip_prefix("restool dprc assign ").unwrap_or_default();
            after
                .split_whitespace()
                .next()
                .unwrap_or_default()
                .clone_into(&mut row.2);
        } else if let Some(r) = run.strip_prefix("restool ") {
            r.split_whitespace()
                .next()
                .unwrap_or_default()
                .clone_into(&mut row.0);
            rows.extend(open.take());
        }
    }
    rows
}

/// Reconstruction equality (bead dpaa2-controlplane-bhd): for every committed
/// suite, the split script with the library's moved text spliced back over its
/// source block, and its teardown rows rendered inline, is byte-identical to
/// the inline rendering — the library is literally the text the generator
/// inlined, and every data line carries exactly the facts its inline
/// scaffold did.
#[test]
fn the_harness_library_is_the_inline_plumbing_moved_verbatim() {
    let lib = std::fs::read_to_string(board_suites::repo().join(LIB)).expect("read the library");
    let moved = &lib[..lib.find(LIB_ROWS).expect("the teardown-rows marker")];
    let suites = board_suites::committed();
    assert_eq!(suites.len(), 50, "every trace-anchored committed suite");
    for c in &suites {
        let split = c.regenerate();
        let inline = generate_inline(&c.spec, &c.trace, RecoveryGuarantee::Verified)
            .unwrap_or_else(|e| panic!("{}: {e}", c.id));
        let (at, source) = section(&split.script, "# --- harness library", ". \"$LIB\"")
            .unwrap_or_else(|| panic!("{}: no source block", c.id));
        let mut spliced = format!(
            "{}{moved}{}",
            &split.script[..at],
            &split.script[at + source.len()..]
        );
        let first = "teardown() {\n";
        let last = "trap teardown EXIT";
        if let (Some((s_at, s_td)), Some((_, i_td))) = (
            section(&spliced, first, last),
            section(&inline.script, first, last),
        ) {
            assert_eq!(
                data_rows(s_td),
                inline_rows(i_td),
                "{}: teardown rows",
                c.id
            );
            let reconnects = |t: &str| {
                t.lines()
                    .filter(|l| {
                        l.contains("teardown_reconnect ") || l.starts_with("  restool dprc connect")
                    })
                    .count()
            };
            assert_eq!(reconnects(s_td), reconnects(i_td), "{}: reconnects", c.id);
            spliced = format!(
                "{}{i_td}{}",
                &spliced[..s_at],
                &spliced[s_at + s_td.len()..]
            );
        }
        assert_eq!(spliced, inline.script, "{}: reconstruction", c.id);
        assert_eq!(split.postboot, inline.postboot, "{}: postboot", c.id);
        assert_eq!(split.plan, inline.plan, "{}: plan", c.id);
    }
}

/// The board-visible command lines of a script: every restool invocation a
/// step runs or probes, and every sysfs write.
fn command_lines(script: &str) -> Vec<&str> {
    script
        .lines()
        .map(str::trim_start)
        .filter(|l| {
            let step = ["run ", "probe ", "sysfs_write "]
                .iter()
                .any(|p| l.starts_with(p))
                || l.contains("$(run_create ");
            step && (l.contains(" restool ") || l.starts_with("sysfs_write "))
        })
        .collect()
}

/// Step-body identity across the cut (bead dpaa2-controlplane-bhd): with the
/// plumbing stripped, the split and inline shapes issue the same command
/// lines, in order, for every committed suite.
#[test]
fn split_and_inline_scripts_issue_the_same_command_lines() {
    for c in board_suites::committed() {
        let split = c.regenerate();
        let inline = generate_inline(&c.spec, &c.trace, RecoveryGuarantee::Verified)
            .unwrap_or_else(|e| panic!("{}: {e}", c.id));
        assert_eq!(
            command_lines(&split.script),
            command_lines(&inline.script),
            "{}",
            c.id
        );
        assert!(!command_lines(&split.script).is_empty(), "{}", c.id);
    }
}

/// The byte pin (bead dpaa2-controlplane-bhd): every committed generated suite
/// is exactly what its frozen trace and plan regenerate, script and post-boot
/// half alike, so generator-vs-blessed drift cannot accumulate silently. The
/// retired suites are named, never skipped quietly; drifted plans are pinned
/// by an allowlist that fails when it goes stale. Regenerate the scripts and plans with
/// `WRITE_SUITES=1 cargo test -p dpaa2-verify --test board_artifacts`.
#[test]
fn every_committed_suite_regenerates_byte_for_byte() {
    let write = std::env::var("WRITE_SUITES").is_ok();
    let mut drifted = Vec::new();
    for c in board_suites::committed() {
        if RETIRED.iter().any(|(id, _)| *id == c.id) {
            assert!(PLAN_DRIFT.contains(&c.id.as_str()), "{}", c.id);
            continue;
        }
        let suite = c.regenerate();
        if write {
            std::fs::write(c.script_path(), &suite.script).expect("write script");
            if let Some(postboot) = &suite.postboot {
                std::fs::write(c.postboot_path(), postboot).expect("write post-boot");
            }
            let plan = serde_json::to_string_pretty(&suite.plan).expect("serialize plan");
            std::fs::write(c.dir.join(format!("{}.plan.json", c.id)), plan).expect("write plan");
            continue;
        }
        let committed = std::fs::read_to_string(c.script_path()).expect("read script");
        assert_eq!(
            suite.script, committed,
            "{}.sh is generated — regenerate with WRITE_SUITES=1",
            c.id
        );
        if let Some(postboot) = &suite.postboot {
            let committed = std::fs::read_to_string(c.postboot_path()).expect("read post-boot");
            assert_eq!(postboot, &committed, "{}-postboot.sh is generated", c.id);
        }
        let plan = serde_json::to_string_pretty(&suite.plan).expect("serialize plan");
        let committed_plan =
            std::fs::read_to_string(c.dir.join(format!("{}.plan.json", c.id))).expect("read plan");
        if plan != committed_plan {
            drifted.push(c.id.clone());
        }
    }
    if !write {
        let mut expected: Vec<String> = PLAN_DRIFT
            .iter()
            .filter(|id| !RETIRED.iter().any(|(r, _)| r == *id))
            .map(|id| (*id).to_owned())
            .collect();
        expected.sort();
        drifted.sort();
        assert_eq!(drifted, expected, "the plan-drift allowlist is exact");
    }
}

/// An expected-refusal probe step parses, carries the status name,
/// clears the envelope, and the parser rejects a refusal on an
/// instruction step or with an unknown status name.
#[test]
fn expected_refusal_probe_steps_parse_and_are_validated() {
    let ok = r#"{
      "suite": "V-DPRTC-1",
      "class": "lifecycle",
      "steps": [
        {
          "label": "second dprtc create refused",
          "expect": "refused with No privilege",
          "cmd": ["restool", "dprtc", "create", "--container=dprc.1"],
          "refusal": "No privilege"
        }
      ]
    }"#;
    let plan = parse_probe_plan(ok).expect("parses");
    assert_eq!(plan.steps[0].refusal.as_deref(), Some("No privilege"));
    let run = RunClass {
        class: plan.class,
        flagged: false,
    };
    check_plan(run, &plan).expect("clears the envelope");

    // A refusal on an instruction step runs no command to refuse.
    let on_instruction = r#"{"suite":"S","class":"lifecycle","steps":[{"label":"l","expect":"e","instruction":"reboot","refusal":"No privilege"}]}"#;
    assert!(
        parse_probe_plan(on_instruction)
            .unwrap_err()
            .contains("instruction")
    );

    // An unknown MC status name is rejected.
    let unknown = r#"{"suite":"S","class":"lifecycle","steps":[{"label":"l","expect":"e","cmd":["restool","x"],"refusal":"Nope"}]}"#;
    assert!(
        parse_probe_plan(unknown)
            .unwrap_err()
            .contains("MC status name")
    );
}

/// Each plan points at the source it was generated from — a trace's
/// `trace_file`, a fit check's `probes_file` (task 4.1). Nothing reads the
/// field after generation, so this is the only thing that keeps it true
/// when a source moves or is renamed.
#[test]
fn committed_plan_trace_files_resolve() {
    let plans = board_files(".plan.json");
    // A count that drops means a plan was renamed out of reach, which
    // would pass silently as an empty walk.
    assert!(
        plans.len() >= 37,
        "expected the committed plans under models/board, found {plans:?}"
    );
    let root = format!("{}/../../", env!("CARGO_MANIFEST_DIR"));
    for path in plans {
        let json = std::fs::read_to_string(&path).expect("read committed plan");
        let plan: serde_json::Value = serde_json::from_str(&json).expect("parse plan");
        let source = plan["trace_file"]
            .as_str()
            .or_else(|| plan["probes_file"].as_str())
            .expect("trace_file or probes_file string");
        let resolved = PathBuf::from(&root).join(source);
        assert!(
            resolved.exists(),
            "{}: source {source} missing at {}",
            path.display(),
            resolved.display()
        );
    }
}

/// The do-not-edit invariant on the fit-check sitting: regenerating from
/// the committed `models/board/V-FIT-1/probes.json` reproduces the
/// committed `V-FIT-1.sh` byte-for-byte (task 4.1, design D12; ADR-0003). A hand
/// edit to either the script or the emitter breaks this.
#[test]
fn the_committed_fit_check_regenerates_byte_for_byte() {
    use dpaa2_verify::board::driver::parse_probe_plan;
    use dpaa2_verify::board::fitcheck::generate_fit;

    let root = format!("{}/../../", env!("CARGO_MANIFEST_DIR"));
    let probes_file = "models/board/V-FIT-1/probes.json";
    let json =
        std::fs::read_to_string(PathBuf::from(&root).join(probes_file)).expect("read probes.json");
    let plan = parse_probe_plan(&json).expect("parse probe plan");
    let suite = generate_fit(&plan, probes_file).expect("generate fit check");

    let committed =
        std::fs::read_to_string(PathBuf::from(&root).join("models/board/V-FIT-1/V-FIT-1.sh"))
            .expect("read committed V-FIT-1.sh");
    assert_eq!(
        suite.script, committed,
        "V-FIT-1.sh is generated — do not edit; regenerate with `dpaa2-verify generate --probes {probes_file} --out models/board/V-FIT-1`"
    );
}

#[test]
fn committed_board_traces_parse() {
    let traces = board_files(".itf.json");
    assert!(
        traces.len() >= 16,
        "expected the committed board traces under models/board, found {traces:?}"
    );
    for path in traces {
        let json = std::fs::read_to_string(&path).expect("read committed trace");
        parse_mbt_trace(&json).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    }
}

/// `.gitattributes` marks exactly the generated suite scripts
/// linguist-generated (bead dpaa2-controlplane-bhd): every committed suite's
/// script and post-boot half, and nothing hand-written beside them.
#[test]
fn gitattributes_marks_exactly_the_generated_scripts() {
    let attrs = std::fs::read_to_string(board_suites::repo().join(".gitattributes"))
        .expect("read .gitattributes");
    let mut marked: Vec<String> = attrs
        .lines()
        .filter_map(|l| l.strip_suffix(" linguist-generated"))
        .filter(|p| {
            std::path::Path::new(p)
                .extension()
                .is_some_and(|e| e == "sh")
        })
        .map(str::to_owned)
        .collect();
    marked.sort();
    let mut generated: Vec<String> = Vec::new();
    for c in board_suites::committed() {
        for path in [c.script_path(), c.postboot_path()] {
            if path.exists() {
                let rel = path
                    .strip_prefix(board_suites::repo())
                    .expect("in the repo");
                generated.push(rel.display().to_string());
            }
        }
    }
    generated.sort();
    assert_eq!(marked, generated);
}

/// How a script accounted for one trace step.
#[derive(Debug, Default, PartialEq, Eq)]
struct Accounted {
    /// `# step N:` headers.
    headers: usize,
    /// `run N` / `run_create N` lines.
    runs: usize,
    /// `sysfs_write N` lines.
    writes: usize,
    /// `# awaited:` lines inside the step's block.
    awaits: usize,
}

/// The step index a driving line names, and whether it is a sysfs write.
fn driving(line: &str) -> Option<(usize, bool)> {
    let l = line.trim_start();
    let (rest, sysfs) = if let Some(r) = l.strip_prefix("run ") {
        (r, false)
    } else if let Some(r) = l.strip_prefix("sysfs_write ") {
        (r, true)
    } else {
        let at = l.find("\"$(run_create ")?;
        (&l[at + "\"$(run_create ".len()..], false)
    };
    Some((rest.split_whitespace().next()?.parse().ok()?, sysfs))
}

/// Per-step accounting of a script, plus every driving line whose index
/// names no step (or sits under another step's header).
fn account(script: &str, steps: usize) -> (Vec<Accounted>, Vec<String>) {
    let mut per = (0..steps).map(|_| Accounted::default()).collect::<Vec<_>>();
    let mut orphans = Vec::new();
    let mut current: Option<usize> = None;
    for line in script.lines() {
        if let Some(rest) = line.strip_prefix("# step ") {
            let n: Option<usize> = rest.split(':').next().and_then(|n| n.parse().ok());
            current = n;
            match n.and_then(|n| per.get_mut(n)) {
                Some(a) => a.headers += 1,
                None => orphans.push(line.to_owned()),
            }
        } else if line.starts_with("# awaited:") {
            match current.and_then(|n| per.get_mut(n)) {
                Some(a) => a.awaits += 1,
                None => orphans.push(line.to_owned()),
            }
        } else if let Some((n, sysfs)) = driving(line) {
            match per.get_mut(n).filter(|_| current == Some(n)) {
                Some(a) if sysfs => a.writes += 1,
                Some(a) => a.runs += 1,
                None => orphans.push(line.to_owned()),
            }
        }
    }
    (per, orphans)
}

/// The accounting the trace demands of step `i`, re-derived from the model
/// through the adapter's own translation, never read from the script.
fn demanded(trace: &MbtTrace, i: usize, names: &Binding) -> Accounted {
    let pre = if i == 0 {
        &trace.init
    } else {
        &trace.steps[i - 1].post
    };
    let leg = actuation(&trace.steps[i].action, pre, names, &CreateArgs::default())
        .unwrap_or_else(|e| panic!("step {i}: {e}"));
    let mut a = Accounted {
        headers: 1,
        ..Accounted::default()
    };
    match leg {
        Actuation::Wire(_) => a.runs = 1,
        Actuation::Sysfs(writes) => a.writes = writes.len(),
        Actuation::Await(_) => a.awaits = 1,
    }
    a
}

/// The trace-conservation law (bead dpaa2-controlplane-bhd): a generated
/// script is the plan rendered and nothing else. For every committed suite,
/// re-derived from its frozen trace: each step owns exactly one header and
/// exactly its driving lines — one run line for an MC step, its writes for a
/// sysfs step, none but an await line for a board-side step; each create owns
/// exactly one `created.txt` record and, under a teardown trap, exactly one
/// `teardown_obj` row; each severed boot edge owns exactly one restore row;
/// and no line names a step, object, or edge the trace does not.
#[test]
fn every_trace_step_and_create_is_accounted_in_its_script() {
    let suites = board_suites::committed();
    assert_eq!(suites.len(), 50);
    for c in &suites {
        let script = c.regenerate().script;
        let trace = &c.trace;
        let mut names = Binding::seed(&trace.init);
        let mut demanded_steps = Vec::new();
        let mut creates = Vec::new();
        let mut severed = 0;
        for i in 0..trace.steps.len() {
            let pre = if i == 0 {
                &trace.init
            } else {
                &trace.steps[i - 1].post
            };
            if let ModelAction::DisconnectEdge { e } = &trace.steps[i].action
                && let Some(peer) = pre.peer_of(e.obj)
                && trace.init.objs.contains_key(&e.obj)
                && trace.init.objs.contains_key(&peer.obj)
            {
                severed += 1;
            }
            demanded_steps.push(demanded(trace, i, &names));
            if let Some(o) = created_object(pre, &trace.steps[i].post) {
                names.bind_symbolic(o, o.to_string());
                creates.push(o);
            }
        }
        let (per, orphans) = account(&script, trace.steps.len());
        assert!(
            orphans.is_empty(),
            "{}: unaccounted lines {orphans:?}",
            c.id
        );
        assert_eq!(per, demanded_steps, "{}: per-step accounting", c.id);

        let count = |needle: &str| script.matches(needle).count();
        let trap = c.spec.kind == SuiteKind::Standard;
        for o in &creates {
            let var = format!("OBJ_{}_{}", o.fam.as_str(), o.num);
            assert_eq!(
                count(&format!("{var}=\"$(run_create ")),
                1,
                "{}: {var}",
                c.id
            );
            assert_eq!(
                count(&format!("${{{var}}}\" >> \"$RESULTS/created.txt\"")),
                1,
                "{}: {var} record",
                c.id
            );
            let row = format!("  teardown_obj {} \"${{{var}:-}}\" ", o.fam.as_str());
            assert_eq!(count(&row), usize::from(trap), "{}: {var} teardown", c.id);
        }
        let rows = count("  teardown_obj ");
        assert_eq!(rows, if trap { creates.len() } else { 0 }, "{}: rows", c.id);
        assert_eq!(
            count("  teardown_reconnect "),
            severed,
            "{}: restores",
            c.id
        );
    }
}

/// V-LINK-5 stands in [`RETIRED`] because its committed script breaks the
/// conservation law against its re-frozen trace — a driving line naming a
/// step the trace no longer has — while the trace itself still renders a
/// conserved script.
#[test]
fn the_retired_suite_breaks_conservation_against_its_trace() {
    let c = board_suites::committed()
        .into_iter()
        .find(|c| c.id == "V-LINK-5")
        .expect("V-LINK-5");
    assert!(RETIRED.iter().any(|(id, _)| *id == c.id));
    let committed = std::fs::read_to_string(c.script_path()).expect("read script");
    let (_, orphans) = account(&committed, c.trace.steps.len());
    assert!(
        orphans
            .iter()
            .any(|l| l.contains("run 14 restool dprc assign")),
        "{orphans:?}"
    );
    let (_, regenerated) = account(&c.regenerate().script, c.trace.steps.len());
    assert!(regenerated.is_empty(), "{regenerated:?}");
}

/// A wire double counting the primitives it is handed.
struct Counting(std::rc::Rc<std::cell::Cell<usize>>);

impl dpaa2_api::contract::WireControl for Counting {
    fn actuate(&self, _step: &dpaa2_api::contract::Primitive) -> dpaa2_api::contract::Actuated {
        self.0.set(self.0.get() + 1);
        dpaa2_api::contract::Actuated {
            outcome: Ok(Ok(dpaa2_api::contract::Applied::Done)),
            evidence: Vec::new(),
        }
    }
}

/// The V-LIFE-DPIO-1 trace, the dpio sitting's witness.
const DPIO_TRACE: &str = "models/board/V-LIFE-DPIO-1/vlife_dpio1.itf.json";

/// The V-FLIP-DPMAC-1 trace, the dpmac sitting's destroy-recreate witness.
const DPMAC_TRACE: &str = "models/board/V-FLIP-DPMAC-1/vlife_dpmac1.itf.json";

/// The V-LIFE-DPNI-1 trace, the dpni sitting's witness.
const DPNI_TRACE: &str = "models/board/V-LIFE-DPNI-1/vlife_dpni1.itf.json";

/// The V-DPSW-1 trace, the dpsw sitting's witness.
const DPSW_TRACE: &str = "models/board/V-DPSW-1/vdpsw1.itf.json";

/// The V-DPRC-1 trace, the dprc sitting's container-lifecycle witness.
const DPRC_TRACE: &str = "models/board/V-DPRC-1/vdprc1.itf.json";

/// The V-TRAF-1 face-2 trace, the dprc sitting's connect-bearing witness.
const DPRC_LINK_TRACE: &str = "models/board/V-TRAF-1/vtraf1.face2.itf.json";

/// The V-DPDMUX-1 trace, the dpdmux sitting's witness.
const DPDMUX_TRACE: &str = "models/board/V-DPDMUX-1/vdpdmux1.itf.json";

/// The V-LIFE-DPSECI-1 trace, the dpseci sitting's witness.
const DPSECI_TRACE: &str = "models/board/V-LIFE-DPSECI-1/vlife_dpseci1.itf.json";

/// How many of the wire primitives of the trace at `itf` (repo-relative) ride the
/// portal under `projection`, routed by the dispatcher's owning-family rule.
fn trace_portal_steps(itf: &str, projection: &[(Family, dpaa2_mc::Backend)]) -> usize {
    let path = board_suites::repo().join(itf);
    let trace =
        parse_mbt_trace(&std::fs::read_to_string(path).expect("read trace")).expect("parse trace");
    let portal = std::rc::Rc::new(std::cell::Cell::new(0));
    let wire = dpaa2_mc::DispatchMc::with_projection(
        Counting(std::rc::Rc::default()),
        Counting(std::rc::Rc::clone(&portal)),
        dpaa2_api::core::model::DprcId::ROOT,
        projection,
        false,
    );
    let mut names = Binding::seed(&trace.init);
    for (i, step) in trace.steps.iter().enumerate() {
        let pre = if i == 0 {
            &trace.init
        } else {
            &trace.steps[i - 1].post
        };
        let leg = actuation(&step.action, pre, &names, &CreateArgs::default())
            .unwrap_or_else(|e| panic!("step {i}: {e}"));
        if let Actuation::Wire(primitive) = leg {
            dpaa2_api::contract::WireControl::actuate(&wire, &primitive);
        }
        if let Some(o) = created_object(pre, &step.post) {
            names.bind_symbolic(o, o.to_string());
        }
    }
    portal.get()
}

/// The V-FLIP-DPIO-1 non-vacuity law (mc-portal-backend design D8; ruling
/// R-7.1-1). While the ledger still routes dpio to restool, the
/// `dpio=portal` route moves at least one V-LIFE-DPIO-1 wire primitive onto the
/// portal beyond the ledger baseline. Once the ledger routes dpio to the portal
/// the route is a fixpoint: its projection is the ledger's, and the ledger
/// itself carries at least one of the trace's primitives on the portal.
#[test]
fn the_dpio_lifecycle_trace_gives_a_dpio_route_a_portal_step() {
    use dpaa2_mc::Backend;
    use dpaa2_verify::board::driver::Southbound;

    let route = Southbound::route(Family::Dpio, Backend::Portal).expect("dpio is a ledger family");
    let ledger = Southbound::Ledger.projection();
    let sealed = ledger.contains(&(Family::Dpio, Backend::Portal));
    let on_ledger = trace_portal_steps(DPIO_TRACE, &ledger);
    if sealed {
        assert_eq!(route.projection(), ledger, "a sealed route is a fixpoint");
        assert!(
            on_ledger >= 1,
            "no V-LIFE-DPIO-1 step rides the portal under the ledger"
        );
    } else {
        assert!(
            trace_portal_steps(DPIO_TRACE, &route.projection()) > on_ledger,
            "the dpio=portal route adds no V-LIFE-DPIO-1 portal step over the ledger"
        );
    }
}

/// The V-FLIP-DPMAC-1 non-vacuity law (mc-portal-backend design D8; bead
/// dpaa2-controlplane-lah.26.5): the `dpmac=portal` route moves at least one
/// destroy-recreate wire primitive onto the portal beyond the ledger baseline, and a
/// sealed route is the ledger's fixpoint, as for dpio.
#[test]
fn the_dpmac_lifecycle_trace_gives_a_dpmac_route_a_portal_step() {
    use dpaa2_mc::Backend;
    use dpaa2_verify::board::driver::Southbound;

    let route =
        Southbound::route(Family::Dpmac, Backend::Portal).expect("dpmac is a ledger family");
    let ledger = Southbound::Ledger.projection();
    let sealed = ledger.contains(&(Family::Dpmac, Backend::Portal));
    let on_ledger = trace_portal_steps(DPMAC_TRACE, &ledger);
    if sealed {
        assert_eq!(route.projection(), ledger, "a sealed route is a fixpoint");
        assert!(
            on_ledger >= 1,
            "no V-FLIP-DPMAC-1 step rides the portal under the ledger"
        );
    } else {
        assert!(
            trace_portal_steps(DPMAC_TRACE, &route.projection()) > on_ledger,
            "the dpmac=portal route adds no V-FLIP-DPMAC-1 portal step over the ledger"
        );
    }
}

/// The V-FLIP-DPNI-1 non-vacuity law (mc-portal-backend design D8; bead
/// dpaa2-controlplane-lah.27.2): the `dpni=portal` route moves at least one V-LIFE-DPNI-1
/// wire primitive onto the portal beyond the ledger baseline, and a sealed route is the
/// ledger's fixpoint, as for dpio.
#[test]
fn the_dpni_lifecycle_trace_gives_a_dpni_route_a_portal_step() {
    use dpaa2_mc::Backend;
    use dpaa2_verify::board::driver::Southbound;

    let route = Southbound::route(Family::Dpni, Backend::Portal).expect("dpni is a ledger family");
    let ledger = Southbound::Ledger.projection();
    let sealed = ledger.contains(&(Family::Dpni, Backend::Portal));
    let on_ledger = trace_portal_steps(DPNI_TRACE, &ledger);
    if sealed {
        assert_eq!(route.projection(), ledger, "a sealed route is a fixpoint");
        assert!(
            on_ledger >= 1,
            "no V-LIFE-DPNI-1 step rides the portal under the ledger"
        );
    } else {
        assert!(
            trace_portal_steps(DPNI_TRACE, &route.projection()) > on_ledger,
            "the dpni=portal route adds no V-LIFE-DPNI-1 portal step over the ledger"
        );
    }
}

/// The V-FLIP-DPSW non-vacuity law (mc-portal-backend design D8; bead
/// dpaa2-controlplane-lah.27.7): the `dpsw=portal` route moves at least one V-DPSW-1
/// wire primitive onto the portal beyond the ledger baseline, and a sealed route is the
/// ledger's fixpoint, as for dpio.
#[test]
fn the_dpsw_lifecycle_trace_gives_a_dpsw_route_a_portal_step() {
    use dpaa2_mc::Backend;
    use dpaa2_verify::board::driver::Southbound;

    let route = Southbound::route(Family::Dpsw, Backend::Portal).expect("dpsw is a ledger family");
    let ledger = Southbound::Ledger.projection();
    let sealed = ledger.contains(&(Family::Dpsw, Backend::Portal));
    let on_ledger = trace_portal_steps(DPSW_TRACE, &ledger);
    if sealed {
        assert_eq!(route.projection(), ledger, "a sealed route is a fixpoint");
        assert!(
            on_ledger >= 1,
            "no V-DPSW-1 step rides the portal under the ledger"
        );
    } else {
        assert!(
            trace_portal_steps(DPSW_TRACE, &route.projection()) > on_ledger,
            "the dpsw=portal route adds no V-DPSW-1 portal step over the ledger"
        );
    }
}

/// The V-FLIP-DPDMUX non-vacuity law (mc-portal-backend design D8; bead
/// dpaa2-controlplane-lah.27.14), the dpsw law over V-DPDMUX-1.
#[test]
fn the_dpdmux_trace_gives_a_dpdmux_route_a_portal_step() {
    use dpaa2_mc::Backend;
    use dpaa2_verify::board::driver::Southbound;

    let route =
        Southbound::route(Family::Dpdmux, Backend::Portal).expect("dpdmux is a ledger family");
    let ledger = Southbound::Ledger.projection();
    let sealed = ledger.contains(&(Family::Dpdmux, Backend::Portal));
    let on_ledger = trace_portal_steps(DPDMUX_TRACE, &ledger);
    if sealed {
        assert_eq!(route.projection(), ledger, "a sealed route is a fixpoint");
        assert!(
            on_ledger >= 1,
            "no V-DPDMUX-1 step rides the portal under the ledger"
        );
    } else {
        assert!(
            trace_portal_steps(DPDMUX_TRACE, &route.projection()) > on_ledger,
            "the dpdmux=portal route adds no V-DPDMUX-1 portal step over the ledger"
        );
    }
}

/// The V-FLIP-DPSECI non-vacuity law (mc-portal-backend design D8; bead
/// dpaa2-controlplane-lah.27.19), the dpsw law over V-LIFE-DPSECI-1, landed after the rev1 run.
#[test]
fn the_dpseci_trace_gives_a_dpseci_route_a_portal_step() {
    use dpaa2_mc::Backend;
    use dpaa2_verify::board::driver::Southbound;

    let route =
        Southbound::route(Family::Dpseci, Backend::Portal).expect("dpseci is a ledger family");
    let ledger = Southbound::Ledger.projection();
    let sealed = ledger.contains(&(Family::Dpseci, Backend::Portal));
    let on_ledger = trace_portal_steps(DPSECI_TRACE, &ledger);
    if sealed {
        assert_eq!(route.projection(), ledger, "a sealed route is a fixpoint");
        assert!(
            on_ledger >= 1,
            "no V-LIFE-DPSECI-1 step rides the portal under the ledger"
        );
    } else {
        assert!(
            trace_portal_steps(DPSECI_TRACE, &route.projection()) > on_ledger,
            "the dpseci=portal route adds no V-LIFE-DPSECI-1 portal step over the ledger"
        );
    }
}

/// The dpcon non-vacuity law (mc-portal-backend design D8; bead dpaa2-controlplane-lah.27.25),
/// the dpsw law over V-LIFE-DPNI-1, which carries the dpcon creates under the three-leaf batch
/// ruling (dpmcp, dpbp, dpcon).
#[test]
fn the_dpni_lifecycle_trace_gives_a_dpcon_route_a_portal_step() {
    use dpaa2_mc::Backend;
    use dpaa2_verify::board::driver::Southbound;

    let route =
        Southbound::route(Family::Dpcon, Backend::Portal).expect("dpcon is a ledger family");
    let ledger = Southbound::Ledger.projection();
    let sealed = ledger.contains(&(Family::Dpcon, Backend::Portal));
    let on_ledger = trace_portal_steps(DPNI_TRACE, &ledger);
    if sealed {
        assert_eq!(route.projection(), ledger, "a sealed route is a fixpoint");
        assert!(
            on_ledger >= 1,
            "no V-LIFE-DPNI-1 step rides the portal under the ledger"
        );
    } else {
        assert!(
            trace_portal_steps(DPNI_TRACE, &route.projection()) > on_ledger,
            "the dpcon=portal route adds no V-LIFE-DPNI-1 portal step over the ledger"
        );
    }
}

/// The dpmcp non-vacuity law (mc-portal-backend design D8; bead dpaa2-controlplane-lah.27.25),
/// the dpsw law over V-LIFE-DPNI-1, which carries the dpmcp creates under the three-leaf batch
/// ruling (dpmcp, dpbp, dpcon).
#[test]
fn the_dpni_lifecycle_trace_gives_a_dpmcp_route_a_portal_step() {
    use dpaa2_mc::Backend;
    use dpaa2_verify::board::driver::Southbound;

    let route =
        Southbound::route(Family::Dpmcp, Backend::Portal).expect("dpmcp is a ledger family");
    let ledger = Southbound::Ledger.projection();
    let sealed = ledger.contains(&(Family::Dpmcp, Backend::Portal));
    let on_ledger = trace_portal_steps(DPNI_TRACE, &ledger);
    if sealed {
        assert_eq!(route.projection(), ledger, "a sealed route is a fixpoint");
        assert!(
            on_ledger >= 1,
            "no V-LIFE-DPNI-1 step rides the portal under the ledger"
        );
    } else {
        assert!(
            trace_portal_steps(DPNI_TRACE, &route.projection()) > on_ledger,
            "the dpmcp=portal route adds no V-LIFE-DPNI-1 portal step over the ledger"
        );
    }
}

/// The dpbp non-vacuity law (mc-portal-backend design D8; bead dpaa2-controlplane-lah.27.25),
/// the dpsw law over V-LIFE-DPNI-1, which carries the dpbp creates under the three-leaf batch
/// ruling (dpmcp, dpbp, dpcon).
#[test]
fn the_dpni_lifecycle_trace_gives_a_dpbp_route_a_portal_step() {
    use dpaa2_mc::Backend;
    use dpaa2_verify::board::driver::Southbound;

    let route = Southbound::route(Family::Dpbp, Backend::Portal).expect("dpbp is a ledger family");
    let ledger = Southbound::Ledger.projection();
    let sealed = ledger.contains(&(Family::Dpbp, Backend::Portal));
    let on_ledger = trace_portal_steps(DPNI_TRACE, &ledger);
    if sealed {
        assert_eq!(route.projection(), ledger, "a sealed route is a fixpoint");
        assert!(
            on_ledger >= 1,
            "no V-LIFE-DPNI-1 step rides the portal under the ledger"
        );
    } else {
        assert!(
            trace_portal_steps(DPNI_TRACE, &route.projection()) > on_ledger,
            "the dpbp=portal route adds no V-LIFE-DPNI-1 portal step over the ledger"
        );
    }
}

/// The dprc non-vacuity law (mc-portal-backend design D8; bead dpaa2-controlplane-lah.28.2),
/// the dpsw law over V-DPRC-1, which carries the dprc container creates, assigns and destroys the dprc flip sitting routes to the
/// portal.
#[test]
fn the_dprc_lifecycle_trace_gives_a_dprc_route_a_portal_step() {
    use dpaa2_mc::Backend;
    use dpaa2_verify::board::driver::Southbound;

    let route = Southbound::route(Family::Dprc, Backend::Portal).expect("dprc is a ledger family");
    let ledger = Southbound::Ledger.projection();
    let sealed = ledger.contains(&(Family::Dprc, Backend::Portal));
    let on_ledger = trace_portal_steps(DPRC_TRACE, &ledger);
    if sealed {
        assert_eq!(route.projection(), ledger, "a sealed route is a fixpoint");
        assert!(
            on_ledger >= 1,
            "no V-DPRC-1 step rides the portal under the ledger"
        );
    } else {
        assert!(
            trace_portal_steps(DPRC_TRACE, &route.projection()) > on_ledger,
            "the dprc=portal route adds no V-DPRC-1 portal step over the ledger"
        );
    }
}

/// The dprc non-vacuity law (mc-portal-backend design D8; bead dpaa2-controlplane-lah.28.2),
/// the dpsw law over V-TRAF-1 face 2, which carries the dprc creates, assigns and connects the dprc flip sitting routes to the
/// portal.
#[test]
fn the_dprc_link_trace_gives_a_dprc_route_a_portal_step() {
    use dpaa2_mc::Backend;
    use dpaa2_verify::board::driver::Southbound;

    let route = Southbound::route(Family::Dprc, Backend::Portal).expect("dprc is a ledger family");
    let ledger = Southbound::Ledger.projection();
    let sealed = ledger.contains(&(Family::Dprc, Backend::Portal));
    let on_ledger = trace_portal_steps(DPRC_LINK_TRACE, &ledger);
    if sealed {
        assert_eq!(route.projection(), ledger, "a sealed route is a fixpoint");
        assert!(
            on_ledger >= 1,
            "no V-TRAF-1 face 2 step rides the portal under the ledger"
        );
    } else {
        assert!(
            trace_portal_steps(DPRC_LINK_TRACE, &route.projection()) > on_ledger,
            "the dprc=portal route adds no V-TRAF-1 face 2 portal step over the ledger"
        );
    }
}

/// The one-family-delta law (mc-portal-backend design D8): a route's projection
/// differs from the ledger's on exactly the routed family when the route names
/// the other backend, and on none when it names the ledger's own.
#[test]
fn a_route_differs_from_the_ledger_on_exactly_the_routed_family() {
    use dpaa2_mc::{Backend, LEDGER_PROJECTION};
    use dpaa2_verify::board::driver::Southbound;

    let ledger = Southbound::Ledger.projection();
    for &(family, own) in &LEDGER_PROJECTION {
        for backend in [Backend::Restool, Backend::Portal] {
            let route = Southbound::route(family, backend).expect("a ledger family");
            let moved: Vec<Family> = route
                .projection()
                .iter()
                .zip(&ledger)
                .filter(|(r, l)| r != l)
                .map(|(r, _)| r.0)
                .collect();
            let want = if backend == own { vec![] } else { vec![family] };
            assert_eq!(moved, want, "{route}");
        }
    }
}

/// A committed suite route, livediff's `--route` or drive's `--southbound-route`, the
/// driver would refuse fails here, not mid-sitting.
#[test]
fn every_committed_suite_route_is_admissible() {
    use dpaa2_verify::board::driver::Southbound;

    let mut admitted = Vec::new();
    for script in board_files(".sh") {
        let text = std::fs::read_to_string(&script).expect("suite script");
        for line in text.lines() {
            let tokens: Vec<&str> = line.split_whitespace().collect();
            for pair in tokens
                .windows(2)
                .filter(|pair| matches!(pair[0], "--route" | "--southbound-route"))
            {
                let spec = pair[1];
                let (family, backend) = Southbound::parse_route(spec)
                    .unwrap_or_else(|e| panic!("{}: `{spec}`: {e}", script.display()));
                if let Err(e) = Southbound::route(family, backend) {
                    panic!("{}: `{spec}`: {e}", script.display());
                }
                admitted.push((script.clone(), pair[0].to_owned(), spec.to_owned()));
            }
        }
    }
    assert!(
        admitted.iter().any(|(script, flag, spec)| {
            script.ends_with("V-TIERC-S2-1/V-TIERC-S2-1.sh")
                && *flag == "--southbound-route"
                && *spec == "dprtc=portal"
        }),
        "the S2 destroy route is swept"
    );
}
