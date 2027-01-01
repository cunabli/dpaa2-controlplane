//! The lift round-trip fixture (trace-consolidation design D7; ADR-0025 §1/§2): every frozen lifecycle MBT trace renders the journal a `Recording` run of it
//! would write, and that journal lifts back to the trace's own actions. Rows of the known
//! under-determined classes stop the lift with exactly their typed cause; any other stop is drift.
//!
//! The render follows `dpaa2_api::contract::Recording` and the engine's verb choice per edge
//! shape, never the lift's own mapping.

use dpaa2_api::core::model::{DpniId, DprcId, ObjectRef};
use dpaa2_api::plan::rollback::{ActuationRecord, RunJournal};
use dpaa2_verify::board::adapter::{
    EndpointRef, Family, MbtTrace, ModelAction, ObjRef, ROOT_CONTAINER, ROOT_DPRC, created_object,
    parse_mbt_trace,
};
use dpaa2_verify::intent::lift::{LiftCause, lift};

/// One rendered journal row beside the trace action it came from and the stop it must cause.
struct Row {
    record: ActuationRecord,
    action: ModelAction,
    stop: Option<LiftCause>,
}

fn frozen_traces() -> Vec<(String, MbtTrace)> {
    let board = format!("{}/../../models/board", env!("CARGO_MANIFEST_DIR"));
    let mut found = Vec::new();
    for dir in std::fs::read_dir(&board).expect("models/board").flatten() {
        if !dir.file_name().to_string_lossy().starts_with("V-") {
            continue;
        }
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

fn object(o: ObjRef) -> ObjectRef {
    ObjectRef::new(o.fam, o.num)
}

fn dprc(o: ObjRef) -> DprcId {
    DprcId::new(o.num)
}

/// A plain `create_dpni`/`*_create(None, ..)` is the root call; a child placement passes its container.
fn home(container: ObjRef) -> Option<DprcId> {
    (container != ROOT_DPRC).then(|| dprc(container))
}

/// The row `Recording` appends for an edge, picking the verb the engine issues for its shape:
/// `connect`/`dprc_connect` for a dpni end, `connect_switch_port` for a dpsw end, and the
/// unrecorded `connect_demux_port` for a dpdmux end.
fn edge(a: EndpointRef, b: EndpointRef) -> Option<(ActuationRecord, Option<LiftCause>)> {
    let is = |e: EndpointRef, f| e.obj.fam == f;
    let any = |f| is(a, f) || is(b, f);
    if any(Family::Dpdmux) && !any(Family::Dpsw) {
        return None;
    }
    let (sw, peer) = if is(a, Family::Dpsw) {
        (Some(a), b)
    } else if is(b, Family::Dpsw) {
        (Some(b), a)
    } else {
        (None, b)
    };
    if let Some(sw) = sw {
        let peer = object(peer.obj);
        let stop = matches!(peer.family(), Family::Dpsw | Family::Dpdmux)
            .then_some(LiftCause::PortlessPeer { peer });
        let record = ActuationRecord::SwitchPortConnected {
            ancestor: ROOT_CONTAINER,
            dpsw: object(sw.obj),
            ifx: sw.port,
            peer,
        };
        return Some((record, stop));
    }
    let (dpni, peer) = if is(a, Family::Dpni) {
        (a, peer)
    } else if is(b, Family::Dpni) {
        (b, a)
    } else {
        return None;
    };
    let record = ActuationRecord::Connected {
        ancestor: ROOT_CONTAINER,
        dpni: DpniId::new(dpni.obj.num),
        peer: object(peer.obj),
    };
    Some((record, None))
}

/// The journal a `Recording`-wrapped run of `trace` writes: one row per Ok mutating verb that
/// layer journals; assigns, plugs, set-locked, unbinds, disconnects, destroys, and every step the
/// board takes by itself append nothing.
fn render(trace: &MbtTrace) -> Vec<Row> {
    let mut rows = Vec::new();
    let mut pre = &trace.init;
    for step in &trace.steps {
        let created = || created_object(pre, &step.post).expect("a create step adds an object");
        let row = match step.action {
            ModelAction::CreateContainer { .. } => {
                let dprc = dprc(created());
                Some((
                    ActuationRecord::DprcCreated { dprc },
                    Some(LiftCause::UnjournaledParent { dprc }),
                ))
            }
            ModelAction::CreateObject { fam, container } => {
                let o = object(created());
                let container = home(container);
                match fam {
                    Family::Dpni => Some(ActuationRecord::DpniCreated {
                        dpni: DpniId::new(o.ordinal()),
                        container,
                    }),
                    Family::Dpbp | Family::Dpmcp | Family::Dpcon | Family::Dpio => {
                        Some(ActuationRecord::PoolObjectCreated {
                            object: o,
                            container,
                        })
                    }
                    Family::Dpseci => Some(ActuationRecord::DpseciCreated {
                        object: o,
                        container,
                    }),
                    Family::Dpsw => Some(ActuationRecord::DpswCreated {
                        object: o,
                        container,
                    }),
                    Family::Dpdmux => Some(ActuationRecord::DpdmuxCreated {
                        object: o,
                        container,
                    }),
                    // No McControl create verb carries the other families.
                    _ => None,
                }
                .map(|r| (r, None))
            }
            ModelAction::KernelBind { obj } if obj.fam == Family::Dpni => Some((
                ActuationRecord::DpniBound {
                    dpni: DpniId::new(obj.num),
                },
                None,
            )),
            // `dprc_kernel_bind` and `vfio_bind` both journal `DprcBound`.
            ModelAction::KernelBind { obj } | ModelAction::VfioBind { obj }
                if obj.fam == Family::Dprc =>
            {
                let dprc = dprc(obj);
                Some((
                    ActuationRecord::DprcBound { dprc },
                    Some(LiftCause::UnjournaledBindFlavor { dprc }),
                ))
            }
            ModelAction::ConnectEdge { a, b } => edge(a, b),
            _ => None,
        };
        if let Some((record, stop)) = row {
            rows.push(Row {
                record,
                action: step.action.clone(),
                stop,
            });
        }
        pre = &step.post;
    }
    rows
}

fn journal(rows: &[Row]) -> RunJournal {
    let mut j = RunJournal::new();
    for r in rows {
        j.append(r.record, Vec::new());
    }
    j
}

/// Lifts `rows` segment by segment, re-lifting the tail after each expected stop. Returns the
/// liftable and expected-unliftable counts, or the first divergence.
fn round_trip(rows: &[Row]) -> Result<(usize, usize), String> {
    let (mut lifted, mut stopped, mut start) = (0, 0, 0);
    while start < rows.len() {
        let tail = &rows[start..];
        let stop = tail.iter().position(|r| r.stop.is_some());
        let want = &tail[..stop.unwrap_or(tail.len())];
        let (steps, got_stop) = match lift(&journal(tail)) {
            Ok(steps) => (steps, None),
            Err(f) => (f.steps, Some((f.index, f.cause))),
        };
        if let Some(i) =
            (0..want.len().min(steps.len())).find(|&i| steps[i].action != want[i].action)
        {
            return Err(format!(
                "row {}: lifted {:?}, the trace took {:?}",
                start + i,
                steps[i].action,
                want[i].action
            ));
        }
        let want_stop = stop.map(|i| (i, tail[i].stop.clone().expect("position found it")));
        if got_stop != want_stop || steps.len() != want.len() {
            return Err(format!(
                "row {}: expected stop {want_stop:?}, the lift stopped at {got_stop:?}",
                start + steps.len()
            ));
        }
        lifted += want.len();
        match stop {
            Some(i) => {
                stopped += 1;
                start += i + 1;
            }
            None => break,
        }
    }
    Ok((lifted, stopped))
}

#[test]
fn every_frozen_trace_journal_lifts_back_to_its_actions() {
    let traces = frozen_traces();
    assert!(traces.len() >= 50, "the frozen traces were found");
    let mut failures = Vec::new();
    let mut total_lifted = 0;
    for (path, trace) in &traces {
        let rows = render(trace);
        match round_trip(&rows) {
            Ok((lifted, stopped)) => {
                assert_eq!(lifted + stopped, rows.len(), "{path}: every row is judged");
                eprintln!(
                    "{path}: {lifted} liftable / {stopped} expected-unliftable / {} unjournaled",
                    trace.steps.len() - rows.len()
                );
                total_lifted += lifted;
            }
            Err(e) => failures.push(format!("{path}: {e}")),
        }
    }
    assert!(failures.is_empty(), "lift drift:\n{}", failures.join("\n"));
    assert!(total_lifted > 0, "at least one liftable row was exercised");
}
