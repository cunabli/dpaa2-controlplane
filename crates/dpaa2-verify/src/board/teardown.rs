//! Typed teardown for automated board runs (mc-portal-backend design D17).
//!
//! [`plan`](crate::board::teardown::plan) is pure: from a trace and the transcript its
//! run left, it derives the batch generator's trap order (ADR-0003 §6, ADR-0008 §8) —
//! created objects newest first, each one's ladder (sever its dpmac edge, unbind,
//! unplug, destroy), then the boot objects the run destroyed, the boot dpmacs its
//! binding bracket left unbound, and the boot edges it severed, restored last.
//! [`walk`](crate::board::teardown::walk) executes a plan over the wire-primitive port
//! and the sysfs seam, transcribing every step. A destroy is only issued with an
//! `Unbound` proof, which only a confirmed sysfs read mints (the finding-49 class,
//! mc-portal-backend design D11).

use dpaa2_api::contract::{Actuated, Applied, Primitive, RestoolCreateFlags, WireControl};
use dpaa2_api::core::model::{DprcId, Endpoint, ObjectRef};

use crate::board::adapter::{
    BindView, Binding, Family, MachineView, MbtTrace, ModelAction, ObjRef, ROOT_DPRC,
    created_object, dev_path,
};
use crate::board::driver::{BoardIo, DPMAC_DRIVER, StepRecord, await_dpmac_driver, render_outcome};

/// One created object's teardown ladder, in trap order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ladder {
    /// The board object.
    pub object: ObjectRef,
    /// Disconnect its dpmac edge from the root before the unbind (ADR-0008 §8).
    pub sever: bool,
    /// Write its driver's unbind before confirming it unbound.
    pub unbind: bool,
    /// The container to unplug it in; `None` for a container itself.
    pub unplug_in: Option<DprcId>,
}

/// A boot object the run destroyed and did not recreate itself, recreated under its
/// boot id. Only a dpmac restates its hardware id at create (`--mac-id=N`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rebuild {
    /// The boot object, by its board name.
    pub object: ObjectRef,
    /// The container it booted in.
    pub container: DprcId,
    /// Plug it back, as it booted plugged.
    pub plug: bool,
    /// Rescan the bus after, as it booted bus-visible.
    pub rescan: bool,
    /// Await it bound again: the run's binding bracket released its driver (bead
    /// dpaa2-controlplane-lah.26.5).
    pub rebind: bool,
}

/// A boot dpmac the binding bracket unbound that no rebuild covers and no record saw
/// re-bound: the run died before the destroy, or after its own recreate (bead
/// dpaa2-controlplane-lah.26.5).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rebind {
    /// The boot dpmac, by its board name.
    pub object: ObjectRef,
    /// Plug it first in this container: the run recreated it and never plugged it.
    pub plug_in: Option<DprcId>,
}

/// A run's whole teardown, in execution order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plan {
    /// The root container: severs and restores are issued on its handle.
    pub root: DprcId,
    /// One ladder per created object, newest first.
    pub ladders: Vec<Ladder>,
    /// Boot objects the run destroyed, recreated after every ladder.
    pub rebuilds: Vec<Rebuild>,
    /// Boot dpmacs left unbound, re-bound after every rebuild.
    pub rebinds: Vec<Rebind>,
    /// Boot edges the run severed, reconnected after every rebind.
    pub restores: Vec<(Endpoint, Endpoint)>,
}

/// Derives the teardown of the run `records` transcribes over `trace`.
///
/// Only creates that bound a board name are torn down, and only disconnects that
/// applied are restored. A boot object whose destroy applied is recreated, unless a
/// later create re-bound its board name: the run restored it itself, and that create is
/// no scratch object to tear down. A boot dpmac the binding bracket unbound and no
/// record saw re-bound is re-bound, by its rebuild or by a rebind of its own. The model
/// state the run reached (its last transcribed step's post-state) decides which dpni is
/// severed.
///
/// # Errors
///
/// Fails when a record names a step the trace lacks, a created name does not match its
/// model object, the trace has no root container, or an applied boot-object destroy
/// names a family whose hardware id cannot be restated at create.
pub fn plan(trace: &MbtTrace, records: &[StepRecord]) -> Result<Plan, String> {
    let pre_of = |i: usize| -> Result<&MachineView, String> {
        match i {
            0 => Ok(&trace.init),
            _ => trace
                .steps
                .get(i - 1)
                .map(|s| &s.post)
                .ok_or_else(|| format!("record names step {i}, the trace has none")),
        }
    };
    let mut names = Binding::seed(&trace.init);
    let root = names.container(ROOT_DPRC)?;
    let reached = match records.last() {
        Some(r) => pre_of(r.index + 1)?,
        None => &trace.init,
    };
    let mut created = Vec::new();
    let mut rebuilds: Vec<Rebuild> = Vec::new();
    let mut restores = Vec::new();
    for r in records {
        let (pre, post) = (pre_of(r.index)?, pre_of(r.index + 1)?);
        let applied = r
            .actuated
            .as_ref()
            .is_some_and(|a| matches!(a.outcome, Ok(Ok(_))));
        if let (Some(name), Some(c)) = (&r.created, created_object(pre, post)) {
            let bound = names.bind_created(c, name)?;
            let before = rebuilds.len();
            rebuilds.retain(|b| b.object.to_string() != bound);
            if rebuilds.len() == before {
                created.push((c, post.objs.get(&c).and_then(|o| o.parent)));
            }
        }
        if let ModelAction::Destroy { obj } = &trace.steps[r.index].action
            && applied
            && let Some(boot) = trace.init.objs.get(obj)
        {
            if obj.fam != Family::Dpmac {
                return Err(format!(
                    "{obj}: a boot {} destroy cannot be restored, its hardware id is not \
                     restated at create",
                    obj.fam.as_str()
                ));
            }
            let container = boot
                .parent
                .ok_or_else(|| format!("{obj} has no boot container"))?;
            rebuilds.push(Rebuild {
                object: names.object(*obj)?,
                container: names.container(container)?,
                plug: boot.plugged,
                rescan: boot.bus_visible,
                rebind: false,
            });
        }
        if let ModelAction::DisconnectEdge { e } = &trace.steps[r.index].action
            && applied
            && let Some(peer) = pre.peer_of(e.obj)
            && trace.init.objs.contains_key(&e.obj)
            && trace.init.objs.contains_key(&peer.obj)
        {
            restores.push((names.wire_endpoint(*e)?, names.wire_endpoint(peer)?));
        }
    }
    let rebinds = rebinds(trace, records, &names, &mut rebuilds)?;
    // The trace's own destroys need no ladder: the reached model state decides. A
    // refused in-trace destroy fails its step verdict, and the floor census is the
    // backstop (bead dpaa2-controlplane-lah.28.3).
    created.retain(|(c, _)| reached.objs.contains_key(c));
    let mut ladders = Vec::new();
    for (c, parent) in created.into_iter().rev() {
        let parent = parent.filter(|_| c.fam != Family::Dprc);
        // Child-container objects are never driver-bound (DPRC-I6); root ones may be.
        let unbind = parent == Some(ROOT_DPRC);
        let sever = unbind
            && c.fam == Family::Dpni
            && reached
                .objs
                .get(&c)
                .is_some_and(|o| o.bind == BindView::Kernel)
            && reached
                .peer_of(c)
                .is_some_and(|p| p.obj.fam == Family::Dpmac);
        ladders.push(Ladder {
            object: names.object(c)?,
            sever,
            unbind,
            // A parent whose own create was refused has no name: nothing to unplug in.
            unplug_in: parent.and_then(|p| names.container(p).ok()),
        });
    }
    Ok(Plan {
        root,
        ladders,
        rebuilds,
        rebinds,
        restores,
    })
}

/// The re-binds the binding bracket's records leave owed: every boot dpmac it unbound
/// that no record saw re-bound. One with a rebuild is flagged there; the rest become
/// [`Rebind`]s, plugged first when the run recreated them and never plugged them.
fn rebinds(
    trace: &MbtTrace,
    records: &[StepRecord],
    names: &Binding,
    rebuilds: &mut [Rebuild],
) -> Result<Vec<Rebind>, String> {
    // (model id, its board name, recreated by the run, plugged since)
    let mut owed: Vec<(ObjRef, String, bool, bool)> = Vec::new();
    for r in records {
        let action = &trace.steps[r.index].action;
        if let (Some(_), ModelAction::Destroy { obj }) = (&r.unbound, action) {
            owed.push((*obj, names.object(*obj)?.to_string(), false, false));
        }
        let applied = r
            .actuated
            .as_ref()
            .is_some_and(|a| matches!(a.outcome, Ok(Ok(_))));
        for (obj, name, recreated, plugged) in &mut owed {
            *recreated |= r.created.as_deref() == Some(name.as_str());
            *plugged |= applied && *action == (ModelAction::Plug { obj: *obj });
        }
        if let Some(seen) = r.rebound.as_ref().filter(|b| b.confirmed) {
            owed.retain(|(_, name, ..)| *name != seen.object);
        }
    }
    let mut out = Vec::new();
    for (obj, _, recreated, plugged) in owed {
        let object = names.object(obj)?;
        if let Some(b) = rebuilds.iter_mut().find(|b| b.object == object) {
            b.rebind = true;
            continue;
        }
        let plug_in = match trace.init.objs.get(&obj).and_then(|o| o.parent) {
            Some(c) if recreated && !plugged => Some(names.container(c)?),
            _ => None,
        };
        out.push(Rebind { object, plug_in });
    }
    Ok(out)
}

/// The teardown phase a transcript line records.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Phase {
    /// The dpmac edge disconnect.
    Sever,
    /// The driver unbind and its confirmation.
    Unbind,
    /// The unplug.
    Unplug,
    /// The destroy, or its refusal for want of a confirmed unbind.
    Destroy,
    /// A severed boot edge's reconnect.
    Restore,
}

/// One teardown transcript line; `kind` tells it apart from the driver's records.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct TeardownRecord {
    /// Always `"teardown"`.
    pub kind: String,
    /// The phase.
    pub phase: Phase,
    /// The object or edge the step acted on.
    pub target: String,
    /// What happened, in one line.
    pub outcome: String,
    /// Whether the step did what it set out to.
    pub ok: bool,
}

/// How a teardown walk ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// Every step succeeded.
    Clean,
    /// These steps failed; each is also on the transcript.
    Incomplete(Vec<TeardownRecord>),
}

/// Proof that an object's driver link read back absent. Private field: only
/// [`confirm_unbound`] mints it, and only [`destroy`] consumes it.
struct Unbound(());

/// Reads `object`'s driver link; `Some` only when no driver holds it.
fn confirm_unbound(io: &mut dyn BoardIo, object: ObjectRef) -> Option<Unbound> {
    io.sysfs_read(&dev_path(&object.to_string(), "driver"))
        .is_none()
        .then_some(Unbound(()))
}

/// Destroys `object`; the [`Unbound`] proof puts the mc-portal-backend design D17
/// safety law in the signature.
fn destroy(wire: &dyn WireControl, object: ObjectRef, _proof: Unbound) -> Actuated {
    wire.actuate(&Primitive::Destroy { object })
}

/// Recreates one boot object under `--mac-id=<its id>`, then plugs it and rescans as it
/// booted; each step's outcome text and success, stopping after a failed recreate. A
/// rebuild rides the leg's own wire: under a dpmac=portal candidate the create goes to
/// the portal and the rescan rides the kernel bus write; only the verify-oracle
/// shim leg still spawns restool (`dprc sync`).
fn rebuild_steps(wire: &dyn WireControl, rebuild: &Rebuild) -> Vec<(String, bool)> {
    let outcome = wire
        .actuate(&Primitive::Create {
            family: rebuild.object.family(),
            container: rebuild.container,
            flags: Some(RestoolCreateFlags::new(vec![format!(
                "--mac-id={}",
                rebuild.object.ordinal()
            )])),
            shape: None,
        })
        .outcome;
    let ok = matches!(&outcome, Ok(Ok(Applied::Created(o))) if *o == rebuild.object);
    let mut steps = vec![(format!("recreate: {}", render_outcome(&outcome)), ok)];
    if !ok {
        return steps;
    }
    let mut wired = |what: &str, step: Primitive| {
        let outcome = wire.actuate(&step).outcome;
        steps.push((
            format!("{what}: {}", render_outcome(&outcome)),
            matches!(outcome, Ok(Ok(_))),
        ));
    };
    if rebuild.plug {
        wired(
            "plug",
            Primitive::SetPlugged {
                container: rebuild.container,
                object: rebuild.object,
                plugged: true,
            },
        );
    }
    if rebuild.rescan {
        wired("rescan", Primitive::Rescan);
    }
    steps
}

/// Brings `fsl_dpaa2_mac` back onto `object`: already bound, or bound by bus settle
/// within `settles`, or by a bind write and a second settle. V-FLIP-DPMAC-1 probe rev1
/// saw the direct bind write fail while bus settle re-bound the dpmac, so a settled
/// driver link is success whatever the write said.
fn rebind_steps(io: &mut dyn BoardIo, object: ObjectRef, settles: u32) -> (String, bool) {
    let name = object.to_string();
    let bound = |link: &Option<String>| link.as_deref().is_some_and(|l| l.ends_with(DPMAC_DRIVER));
    if bound(&io.sysfs_read(&dev_path(&name, "driver"))) {
        return ("rebind: already bound".to_owned(), true);
    }
    if bound(&await_dpmac_driver(io, &name, settles).1) {
        return ("rebind: re-bound by bus settle".to_owned(), true);
    }
    let accepted = io.sysfs_write(
        &format!("/sys/bus/fsl-mc/drivers/{DPMAC_DRIVER}/bind"),
        &name,
    );
    let ok = bound(&await_dpmac_driver(io, &name, settles).1);
    let said = if accepted { "ok" } else { "failed" };
    let end = if ok { "re-bound" } else { "still unbound" };
    (format!("rebind: bind write {said}; {end}"), ok)
}

/// Executes `plan`, appending one [`TeardownRecord`] per step to `transcript` (JSON
/// lines). A failed unbind stops that object's ladder short of unplug and destroy; every
/// other failure is recorded and the walk goes on.
///
/// # Errors
///
/// Fails only on a transcript write failure; board failures are [`Outcome`]s.
#[allow(clippy::too_many_lines)] // one linear walk, by design
pub fn walk(
    plan: &Plan,
    wire: &dyn WireControl,
    io: &mut dyn BoardIo,
    rebind_settles: u32,
    transcript: &mut dyn std::io::Write,
) -> Result<Outcome, String> {
    let mut failed = Vec::new();
    let mut note = |phase, target: String, outcome: String, ok| -> Result<(), String> {
        let record = TeardownRecord {
            kind: "teardown".to_owned(),
            phase,
            target,
            outcome,
            ok,
        };
        writeln!(
            transcript,
            "{}",
            serde_json::to_string(&record).map_err(|e| e.to_string())?
        )
        .map_err(|e| e.to_string())?;
        if !ok {
            failed.push(record);
        }
        Ok(())
    };
    let wired = |step: Primitive| {
        let outcome = wire.actuate(&step).outcome;
        (matches!(outcome, Ok(Ok(_))), render_outcome(&outcome))
    };

    for ladder in &plan.ladders {
        let name = ladder.object.to_string();
        if ladder.sever {
            let (ok, text) = wired(Primitive::Disconnect {
                ancestor: plan.root,
                endpoint: Endpoint::new(ladder.object, None),
            });
            note(Phase::Sever, name.clone(), text, ok)?;
        }
        let mut wrote = String::new();
        if ladder.unbind && io.sysfs_read(&dev_path(&name, "driver")).is_some() {
            let ok = io.sysfs_write(&dev_path(&name, "driver/unbind"), &name);
            wrote = format!("unbind write {}; ", if ok { "ok" } else { "failed" });
        }
        let Some(proof) = confirm_unbound(io, ladder.object) else {
            note(
                Phase::Unbind,
                name.clone(),
                format!("{wrote}driver still bound"),
                false,
            )?;
            note(
                Phase::Destroy,
                name,
                "skipped: unbound state not confirmed, unplug and destroy withheld \
                 (mc-portal-backend design D17)"
                    .to_owned(),
                false,
            )?;
            continue;
        };
        note(
            Phase::Unbind,
            name.clone(),
            format!("{wrote}unbound confirmed"),
            true,
        )?;
        if let Some(container) = ladder.unplug_in {
            let (ok, text) = wired(Primitive::SetPlugged {
                container,
                object: ladder.object,
                plugged: false,
            });
            note(Phase::Unplug, name.clone(), text, ok)?;
        }
        let outcome = destroy(wire, ladder.object, proof).outcome;
        note(
            Phase::Destroy,
            name,
            render_outcome(&outcome),
            matches!(outcome, Ok(Ok(_))),
        )?;
        // Each destroy re-walks the container in the bus's irq thread; a second one
        // mid-walk detaches bystanders (ADR-0008 §4).
        io.settle();
    }
    for rebuild in &plan.rebuilds {
        let steps = rebuild_steps(wire, rebuild);
        let rebuilt = steps.iter().all(|(_, ok)| *ok);
        for (text, ok) in steps {
            note(Phase::Restore, rebuild.object.to_string(), text, ok)?;
        }
        io.settle();
        if rebuild.rebind && rebuilt {
            let (text, ok) = rebind_steps(io, rebuild.object, rebind_settles);
            note(Phase::Restore, rebuild.object.to_string(), text, ok)?;
        }
    }
    for rebind in &plan.rebinds {
        if let Some(container) = rebind.plug_in {
            let (ok, text) = wired(Primitive::SetPlugged {
                container,
                object: rebind.object,
                plugged: true,
            });
            note(
                Phase::Restore,
                rebind.object.to_string(),
                format!("plug: {text}"),
                ok,
            )?;
        }
        let (text, ok) = rebind_steps(io, rebind.object, rebind_settles);
        note(Phase::Restore, rebind.object.to_string(), text, ok)?;
    }
    for (a, b) in &plan.restores {
        let (ok, text) = wired(Primitive::Connect {
            ancestor: plan.root,
            a: *a,
            b: *b,
        });
        note(Phase::Restore, format!("{a} <-> {b}"), text, ok)?;
        io.settle();
    }
    Ok(if failed.is_empty() {
        Outcome::Clean
    } else {
        Outcome::Incomplete(failed)
    })
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, BTreeSet};

    use dpaa2_api::contract::fake::FakeWire;

    use super::*;
    use crate::board::adapter::{CreateArgs, EndpointRef, MbtStep, ObjRef, ObjView};
    use crate::board::driver::RestoolRun;
    use crate::board::generate::{RecoveryGuarantee, SuiteKind, SuiteSpec, generate_inline};
    use crate::board::safety::{RunClass, TrafficClass};

    fn o(fam: Family, num: u32) -> ObjRef {
        ObjRef { fam, num }
    }

    fn ep(obj: ObjRef) -> EndpointRef {
        EndpointRef { obj, port: 0 }
    }

    fn view(parent: Option<ObjRef>) -> ObjView {
        ObjView {
            parent,
            plugged: true,
            bus_visible: true,
            bind: BindView::Unbound,
            link_up: false,
        }
    }

    /// A transcript line for step `index`, naming `created` and the typed outcome.
    fn rec(index: usize, created: Option<&str>, outcome: &str) -> StepRecord {
        StepRecord {
            index,
            title: String::new(),
            commands: Vec::new(),
            outcome: Some(outcome.to_owned()),
            southbound: "restool".to_owned(),
            raw: Vec::new(),
            awaited: None,
            instruction: None,
            created: created.map(str::to_owned),
            stderr: String::new(),
            expected: None,
            observed: None,
            verdict: None,
            portal: Vec::new(),
            actuated: Some(std::rc::Rc::new(Actuated {
                outcome: Ok(if outcome.starts_with("refused") {
                    Err(dpaa2_api::core::error::Error::McStatus { status: 0x4 })
                } else {
                    Ok(dpaa2_api::contract::Applied::Done)
                }),
                evidence: Vec::new(),
            })),
            captures: Vec::new(),
            attempts: Vec::new(),
            unbound: None,
            rebound: None,
        }
    }

    const DPNI: ObjRef = ObjRef {
        fam: Family::Dpni,
        num: 102,
    };

    /// Boot: dprc.1 holding the edge dpni.1–dpmac.7. The run severs that
    /// boot edge, creates dprc.100 with dpbp.101 inside it, then creates dpni.102 in
    /// the root, connects it to the freed dpmac.7, and kernel-binds it.
    fn representative() -> (MbtTrace, Vec<StepRecord>) {
        let mut init = MachineView::default();
        for obj in [o(Family::Dpni, 1), o(Family::Dpmac, 7)] {
            init.objs.insert(obj, view(Some(ROOT_DPRC)));
        }
        init.objs.insert(ROOT_DPRC, view(None));
        init.edges
            .insert((ep(o(Family::Dpni, 1)), ep(o(Family::Dpmac, 7))));
        let mut steps = Vec::new();
        let mut post = init.clone();
        let mut push = |action, post: &MachineView| {
            steps.push(MbtStep {
                action,
                post: post.clone(),
            });
        };
        post.edges.clear();
        push(
            ModelAction::DisconnectEdge {
                e: ep(o(Family::Dpni, 1)),
            },
            &post,
        );
        let scratch = o(Family::Dprc, 100);
        post.objs.insert(scratch, view(Some(ROOT_DPRC)));
        push(ModelAction::CreateContainer { parent: ROOT_DPRC }, &post);
        post.objs.insert(o(Family::Dpbp, 101), view(Some(scratch)));
        push(
            ModelAction::CreateObject {
                fam: Family::Dpbp,
                container: scratch,
            },
            &post,
        );
        post.objs.insert(DPNI, view(Some(ROOT_DPRC)));
        push(
            ModelAction::CreateObject {
                fam: Family::Dpni,
                container: ROOT_DPRC,
            },
            &post,
        );
        post.edges.insert((ep(o(Family::Dpmac, 7)), ep(DPNI)));
        push(
            ModelAction::ConnectEdge {
                a: ep(DPNI),
                b: ep(o(Family::Dpmac, 7)),
            },
            &post,
        );
        post.objs.get_mut(&DPNI).unwrap().bind = BindView::Kernel;
        push(ModelAction::KernelBind { obj: DPNI }, &post);
        let records = vec![
            rec(0, None, "applied"),
            rec(1, Some("dprc.100"), "created dprc.100"),
            rec(2, Some("dpbp.101"), "created dpbp.101"),
            rec(3, Some("dpni.102"), "created dpni.102"),
            rec(4, None, "applied"),
            rec(5, None, "applied"),
        ];
        (MbtTrace { init, steps }, records)
    }

    /// The plan flattened to `(phase, target)` as the trap would issue it.
    fn flatten(plan: &Plan) -> Vec<(Phase, String)> {
        let mut out = Vec::new();
        for l in &plan.ladders {
            let name = l.object.to_string();
            if l.sever {
                out.push((Phase::Sever, name.clone()));
            }
            if l.unbind {
                out.push((Phase::Unbind, name.clone()));
            }
            if l.unplug_in.is_some() {
                out.push((Phase::Unplug, name.clone()));
            }
            out.push((Phase::Destroy, name));
        }
        for (a, b) in &plan.restores {
            out.push((Phase::Restore, format!("{a} <-> {b}")));
        }
        out
    }

    /// The generator's trap for the same trace, read back as `(phase, target)`: the
    /// shell variable `OBJ_<fam>_<num>` names the model object, which the records bound
    /// to the same board name.
    fn trap_order(trace: &MbtTrace) -> Vec<(Phase, String)> {
        let spec = SuiteSpec {
            id: "V-TEST-1".to_owned(),
            run: RunClass {
                class: TrafficClass::LinkSignaling,
                flagged: true,
            },
            kind: SuiteKind::Standard,
            trace_file: "test.itf.json".to_owned(),
            hook: None,
            create_args: CreateArgs::default(),
            expected_refusals: BTreeMap::new(),
            pool_record: false,
            face_markers: BTreeMap::new(),
            step_notes: BTreeMap::new(),
            references: Vec::new(),
        };
        let script = generate_inline(&spec, trace, RecoveryGuarantee::Verified)
            .unwrap()
            .script;
        let trap = script.split("teardown() {").nth(1).unwrap();
        let mut out = Vec::new();
        for line in trap
            .lines()
            .filter(|l| l.contains("&& restool") || l.contains("> \"/sys"))
        {
            let var = line.split("${").nth(1).unwrap().split(':').next().unwrap();
            let target = var.strip_prefix("OBJ_").unwrap().replacen('_', ".", 1);
            let phase = if line.contains("dprc disconnect") {
                Phase::Sever
            } else if line.contains("driver/unbind") {
                Phase::Unbind
            } else if line.contains("--plugged=0") {
                Phase::Unplug
            } else {
                Phase::Destroy
            };
            out.push((phase, target));
        }
        if let Some(line) = trap
            .lines()
            .find(|l| l.trim_start().starts_with("restool dprc connect"))
        {
            let end = |k: &str| {
                line.split(k)
                    .nth(1)
                    .unwrap()
                    .split(' ')
                    .next()
                    .unwrap()
                    .to_owned()
            };
            out.push((
                Phase::Restore,
                format!("{} <-> {}", end("--endpoint1="), end("--endpoint2=")),
            ));
        }
        out
    }

    /// The planner issues exactly the generator trap's steps in the trap's order: newest
    /// create first, each ladder sever, unbind, unplug, destroy, the boot edge last
    /// (ADR-0003 §6, ADR-0008 §8; mc-portal-backend design D17).
    #[test]
    fn the_plan_agrees_with_the_generator_trap_order() {
        let (trace, records) = representative();
        let plan = plan(&trace, &records).unwrap();
        let ours = flatten(&plan);
        assert_eq!(ours, trap_order(&trace));
        // Pin the shape, so a drift on both sides still fails.
        let phases: Vec<Phase> = ours.iter().map(|(p, _)| *p).collect();
        assert_eq!(
            phases,
            [
                Phase::Sever,
                Phase::Unbind,
                Phase::Unplug,
                Phase::Destroy,
                Phase::Unplug,
                Phase::Destroy,
                Phase::Destroy,
                Phase::Restore,
            ]
        );
        assert_eq!(ours[0].1, "dpni.102");
        assert_eq!(ours[6].1, "dprc.100");
    }

    /// Only what the run did is undone: a refused create binds no name and an
    /// unapplied disconnect leaves no edge to restore.
    #[test]
    fn a_refused_step_leaves_nothing_to_tear_down() {
        let (trace, mut records) = representative();
        records[0] = rec(0, None, "refused: MC command refused with status 0x04");
        records[3] = rec(3, None, "refused: MC command refused with status 0x04");
        let plan = plan(&trace, &records).unwrap();
        assert_eq!(plan.restores, []);
        assert!(
            plan.ladders
                .iter()
                .all(|l| l.object.family() != Family::Dpni)
        );
    }

    const DPMAC: ObjRef = ObjRef {
        fam: Family::Dpmac,
        num: 7,
    };

    /// Boot: dprc.1 holding dpmac.7. The run destroys the boot dpmac, recreates a
    /// dpmac in the root, then creates scratch dpbp.101 there.
    fn boot_destroy() -> MbtTrace {
        let mut init = MachineView::default();
        init.objs.insert(ROOT_DPRC, view(None));
        init.objs.insert(DPMAC, view(Some(ROOT_DPRC)));
        let mut steps = Vec::new();
        let mut post = init.clone();
        post.objs.remove(&DPMAC);
        steps.push(MbtStep {
            action: ModelAction::Destroy { obj: DPMAC },
            post: post.clone(),
        });
        post.objs
            .insert(o(Family::Dpmac, 100), view(Some(ROOT_DPRC)));
        steps.push(MbtStep {
            action: ModelAction::CreateObject {
                fam: Family::Dpmac,
                container: ROOT_DPRC,
            },
            post: post.clone(),
        });
        post.objs
            .insert(o(Family::Dpbp, 101), view(Some(ROOT_DPRC)));
        steps.push(MbtStep {
            action: ModelAction::CreateObject {
                fam: Family::Dpbp,
                container: ROOT_DPRC,
            },
            post,
        });
        MbtTrace { init, steps }
    }

    /// A boot object the run destroyed and recreated under its own name is neither
    /// rebuilt nor laddered: the run restored it itself.
    #[test]
    fn a_recreated_boot_object_is_neither_rebuilt_nor_laddered() {
        let records = [
            rec(0, None, "applied"),
            rec(1, Some("dpmac.7"), "created dpmac.7"),
        ];
        let plan = plan(&boot_destroy(), &records).unwrap();
        assert_eq!(plan.ladders, []);
        assert_eq!(plan.rebuilds, []);
    }

    /// A boot dpmac the run destroyed and never recreated comes back last, after the
    /// ladders: created under `--mac-id=<its id>` in its boot container, plugged, and
    /// rescanned, as it booted.
    #[test]
    fn a_destroyed_boot_dpmac_is_rebuilt_after_the_ladders() {
        let mut records = vec![rec(0, None, "applied"), rec(1, None, "refused: 0x04")];
        records.push(rec(2, Some("dpbp.101"), "created dpbp.101"));
        let plan = plan(&boot_destroy(), &records).unwrap();
        let dpmac = ObjectRef::new(Family::Dpmac, 7);
        assert_eq!(
            plan.rebuilds,
            [Rebuild {
                object: dpmac,
                container: DprcId::new(1),
                plug: true,
                rescan: true,
                rebind: false,
            }]
        );
        let wire = FakeWire::new(7);
        let mut board = Board {
            bound: BTreeSet::new(),
            refuse: BTreeSet::new(),
            stuck: BTreeSet::new(),
            settles: 0,
        };
        let mut transcript = Vec::new();
        let outcome = walk(&plan, &wire, &mut board, 1, &mut transcript).unwrap();
        assert_eq!(outcome, Outcome::Clean);
        let dpbp = ObjectRef::new(Family::Dpbp, 101);
        assert_eq!(
            wire.steps(),
            [
                Primitive::SetPlugged {
                    container: DprcId::new(1),
                    object: dpbp,
                    plugged: false,
                },
                Primitive::Destroy { object: dpbp },
                Primitive::Create {
                    family: Family::Dpmac,
                    container: DprcId::new(1),
                    flags: Some(RestoolCreateFlags::new(vec!["--mac-id=7".to_owned()])),
                    shape: None,
                },
                Primitive::SetPlugged {
                    container: DprcId::new(1),
                    object: dpmac,
                    plugged: true,
                },
                Primitive::Rescan,
            ]
        );
        assert!(
            lines_of(&transcript)
                .iter()
                .rev()
                .take(3)
                .all(|r| r.phase == Phase::Restore)
        );
    }

    /// Boot: dprc.1 alone. The run creates scratch dpbp.100 in the root, then destroys it.
    fn scratch_round_trip() -> MbtTrace {
        let mut init = MachineView::default();
        init.objs.insert(ROOT_DPRC, view(None));
        let scratch = o(Family::Dpbp, 100);
        let mut post = init.clone();
        post.objs.insert(scratch, view(Some(ROOT_DPRC)));
        let mut steps = vec![MbtStep {
            action: ModelAction::CreateObject {
                fam: Family::Dpbp,
                container: ROOT_DPRC,
            },
            post: post.clone(),
        }];
        post.objs.remove(&scratch);
        steps.push(MbtStep {
            action: ModelAction::Destroy { obj: scratch },
            post,
        });
        MbtTrace { init, steps }
    }

    /// A scratch object the run created and destroyed itself leaves no rebuild and no
    /// ladder: the reached model state no longer holds it (bead
    /// dpaa2-controlplane-lah.28.3).
    #[test]
    fn a_created_then_destroyed_scratch_object_leaves_nothing() {
        let records = [
            rec(0, Some("dpbp.100"), "created dpbp.100"),
            rec(1, None, "applied"),
        ];
        let plan = plan(&scratch_round_trip(), &records).unwrap();
        assert_eq!(plan.rebuilds, []);
        assert_eq!(plan.restores, []);
        assert_eq!(plan.ladders, []);
    }

    /// A run whose records stop before the in-trace destroy still ladders the scratch
    /// object it created.
    #[test]
    fn a_run_stopped_before_its_destroy_keeps_the_ladder() {
        let records = [rec(0, Some("dpbp.100"), "created dpbp.100")];
        let plan = plan(&scratch_round_trip(), &records).unwrap();
        assert_eq!(plan.ladders, [root_ladder(Family::Dpbp, 100)]);
    }

    /// Board double for the re-bind: dpmac.7's `fsl_dpaa2_mac` link is `bound`; a settle
    /// binds it once `settle_binds`; the bind write answers `write_ok` and arms the
    /// settle, the V-FLIP-DPMAC-1 probe rev1 shape (write failed, bus settle bound it).
    struct MacBoard {
        bound: bool,
        settle_binds: bool,
        write_ok: bool,
        writes: Vec<String>,
    }

    impl BoardIo for MacBoard {
        fn restool(&mut self, _argv: &[String]) -> RestoolRun {
            unreachable!("teardown reads no restool output")
        }

        fn exec(&mut self, _argv: &[String]) -> (Option<i32>, String) {
            unreachable!("teardown runs no hand-authored command")
        }

        fn sysfs_write(&mut self, path: &str, value: &str) -> bool {
            self.writes.push(format!("{value} > {path}"));
            self.settle_binds = true;
            self.write_ok
        }

        fn sysfs_read(&mut self, path: &str) -> Option<String> {
            (self.bound && path == dev_path("dpmac.7", "driver"))
                .then(|| format!("../../../../bus/fsl-mc/drivers/{DPMAC_DRIVER}"))
        }

        fn settle(&mut self) {
            self.bound |= self.settle_binds;
        }
    }

    /// A leg that died after the bracket's unbind and before its destroy applied leaves
    /// a rebind entry, and the teardown re-binds: a failed bind write followed by a
    /// settled driver link is success (bead dpaa2-controlplane-lah.26.5).
    #[test]
    fn a_leg_dead_after_the_unbind_is_rebound_by_the_teardown() {
        let mut died = rec(0, None, "refused: 0x04");
        died.unbound = Some("dpmac.7".to_owned());
        let plan = plan(&boot_destroy(), &[died]).unwrap();
        let dpmac = ObjectRef::new(Family::Dpmac, 7);
        assert_eq!(plan.rebuilds, []);
        assert_eq!(
            plan.rebinds,
            [Rebind {
                object: dpmac,
                plug_in: None
            }]
        );
        let mut board = MacBoard {
            bound: false,
            settle_binds: false,
            write_ok: false,
            writes: Vec::new(),
        };
        let mut transcript = Vec::new();
        let outcome = walk(&plan, &FakeWire::new(0), &mut board, 2, &mut transcript).unwrap();
        assert_eq!(outcome, Outcome::Clean);
        assert_eq!(
            board.writes,
            ["dpmac.7 > /sys/bus/fsl-mc/drivers/fsl_dpaa2_mac/bind"]
        );
        let last = lines_of(&transcript).pop().unwrap();
        assert_eq!(
            (last.phase, last.outcome.as_str()),
            (Phase::Restore, "rebind: bind write failed; re-bound")
        );
    }

    /// An applied destroy of a bracket-unbound boot dpmac is rebuilt and then ends bound;
    /// a re-bind the walk already confirmed leaves nothing to restore.
    #[test]
    fn an_applied_destroy_rebuilds_then_rebinds() {
        let mut destroyed = rec(0, None, "applied");
        destroyed.unbound = Some("dpmac.7".to_owned());
        let plan = plan(&boot_destroy(), std::slice::from_ref(&destroyed)).unwrap();
        assert!(plan.rebuilds[0].rebind);
        assert_eq!(plan.rebinds, []);
        let wire = FakeWire::new(7);
        let mut board = MacBoard {
            bound: false,
            settle_binds: true,
            write_ok: true,
            writes: Vec::new(),
        };
        let mut transcript = Vec::new();
        let outcome = walk(&plan, &wire, &mut board, 2, &mut transcript).unwrap();
        assert_eq!(outcome, Outcome::Clean);
        assert_eq!(wire.steps().last(), Some(&Primitive::Rescan));
        let last = lines_of(&transcript).pop().unwrap();
        assert_eq!(
            (last.phase, last.target.as_str()),
            (Phase::Restore, "dpmac.7")
        );
        assert!(last.outcome.starts_with("rebind:"), "{}", last.outcome);
        assert!(board.writes.is_empty(), "the bus settle bound it");

        let mut recreated = rec(1, Some("dpmac.7"), "created dpmac.7");
        recreated.rebound = Some(crate::board::driver::Rebound {
            object: "dpmac.7".to_owned(),
            confirmed: true,
            driver: None,
            settles: 1,
        });
        let settled = super::plan(&boot_destroy(), &[destroyed, recreated]).unwrap();
        assert_eq!((settled.rebuilds, settled.rebinds), (vec![], vec![]));
    }

    /// The V-FLIP-DPMAC-1 self-restoring law (bead dpaa2-controlplane-lah.26.5): the
    /// committed destroy-recreate trace, every step applied and the bracket's re-bind
    /// confirmed where the walk awaits it (after the trailing rescan), owes no teardown.
    #[test]
    fn the_dpmac_flip_trace_applied_cleanly_owes_no_teardown() {
        let trace = crate::board::adapter::parse_mbt_trace(include_str!(
            "../../../../models/board/V-FLIP-DPMAC-1/vlife_dpmac1.itf.json"
        ))
        .unwrap();
        assert_eq!(trace.steps.len(), 4);
        let mut destroyed = rec(0, None, "applied");
        destroyed.unbound = Some("dpmac.5".to_owned());
        let mut rescanned = rec(3, None, "applied");
        rescanned.rebound = Some(crate::board::driver::Rebound {
            object: "dpmac.5".to_owned(),
            confirmed: true,
            driver: None,
            settles: 1,
        });
        let records = [
            destroyed,
            rec(1, Some("dpmac.5"), "created dpmac.5"),
            rec(2, None, "applied"),
            rescanned,
        ];
        let plan = plan(&trace, &records).unwrap();
        assert_eq!(plan.ladders, []);
        assert_eq!(plan.rebuilds, []);
        assert_eq!(plan.rebinds, []);
        assert_eq!(plan.restores, []);
    }

    /// A boot object whose hardware id no create restates fails the plan loudly.
    #[test]
    fn a_destroyed_boot_dpni_fails_the_plan() {
        let mut init = MachineView::default();
        init.objs.insert(ROOT_DPRC, view(None));
        let dpni = o(Family::Dpni, 1);
        init.objs.insert(dpni, view(Some(ROOT_DPRC)));
        let mut post = init.clone();
        post.objs.remove(&dpni);
        let steps = vec![MbtStep {
            action: ModelAction::Destroy { obj: dpni },
            post,
        }];
        let err = plan(&MbtTrace { init, steps }, &[rec(0, None, "applied")]).unwrap_err();
        assert!(
            err.contains("boot dpni destroy cannot be restored"),
            "{err}"
        );
    }

    /// Board double: each name in `bound` holds a driver link until a successful
    /// unbind write; writes for names in `refuse` fail, names in `stuck` stay bound.
    struct Board {
        bound: BTreeSet<String>,
        refuse: BTreeSet<String>,
        stuck: BTreeSet<String>,
        settles: usize,
    }

    impl BoardIo for Board {
        fn restool(&mut self, _argv: &[String]) -> RestoolRun {
            unreachable!("teardown reads no restool output")
        }

        fn exec(&mut self, _argv: &[String]) -> (Option<i32>, String) {
            unreachable!("teardown runs no hand-authored command")
        }

        fn sysfs_write(&mut self, path: &str, value: &str) -> bool {
            assert_eq!(path, dev_path(value, "driver/unbind"));
            if self.refuse.contains(value) {
                return false;
            }
            if !self.stuck.contains(value) {
                self.bound.remove(value);
            }
            true
        }

        fn sysfs_read(&mut self, path: &str) -> Option<String> {
            self.bound
                .iter()
                .any(|n| path == dev_path(n, "driver"))
                .then(|| "../../../../bus/fsl-mc/drivers/fsl_dpaa2_eth".to_owned())
        }

        fn settle(&mut self) {
            self.settles += 1;
        }
    }

    fn set(names: &[&str]) -> BTreeSet<String> {
        names.iter().map(|n| (*n).to_owned()).collect()
    }

    fn root_ladder(fam: Family, num: u32) -> Ladder {
        Ladder {
            object: ObjectRef::new(fam, num),
            sever: false,
            unbind: true,
            unplug_in: Some(DprcId::new(1)),
        }
    }

    fn lines_of(transcript: &[u8]) -> Vec<TeardownRecord> {
        std::str::from_utf8(transcript)
            .unwrap()
            .lines()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect()
    }

    /// The mc-portal-backend design D17 safety law: an object whose unbind does not
    /// confirm — the write refused, or accepted while the driver stays — never sees
    /// unplug or destroy, the failure is named, and the objects whose ladders are intact
    /// still tear down.
    #[test]
    fn an_unconfirmed_unbind_never_reaches_destroy() {
        let plan = Plan {
            root: DprcId::new(1),
            ladders: vec![
                root_ladder(Family::Dpni, 9),
                root_ladder(Family::Dpcon, 8),
                root_ladder(Family::Dpbp, 7),
            ],
            rebuilds: Vec::new(),
            rebinds: Vec::new(),
            restores: Vec::new(),
        };
        let wire = FakeWire::new(0);
        let mut board = Board {
            bound: set(&["dpni.9", "dpcon.8", "dpbp.7"]),
            refuse: set(&["dpni.9"]),
            stuck: set(&["dpcon.8"]),
            settles: 0,
        };
        let mut transcript = Vec::new();
        let outcome = walk(&plan, &wire, &mut board, 1, &mut transcript).unwrap();

        let dpbp = ObjectRef::new(Family::Dpbp, 7);
        assert_eq!(
            wire.steps(),
            [
                Primitive::SetPlugged {
                    container: DprcId::new(1),
                    object: dpbp,
                    plugged: false,
                },
                Primitive::Destroy { object: dpbp },
            ],
            "only the confirmed-unbound object is unplugged and destroyed"
        );
        let Outcome::Incomplete(failed) = outcome else {
            panic!("an unconfirmed unbind is a named failure");
        };
        let named: Vec<(Phase, &str)> = failed
            .iter()
            .map(|r| (r.phase, r.target.as_str()))
            .collect();
        assert_eq!(
            named,
            [
                (Phase::Unbind, "dpni.9"),
                (Phase::Destroy, "dpni.9"),
                (Phase::Unbind, "dpcon.8"),
                (Phase::Destroy, "dpcon.8"),
            ]
        );
        assert!(failed[0].outcome.contains("unbind write failed"));
        assert!(
            failed[2]
                .outcome
                .contains("unbind write ok; driver still bound")
        );
        assert!(failed[1].outcome.starts_with("skipped"));
        // Every step is on the transcript, the clean ones too.
        let lines = lines_of(&transcript);
        assert_eq!(lines.len(), 7);
        assert!(lines.iter().all(|r| r.kind == "teardown"));
        assert_eq!(
            board.settles, 1,
            "a settle follows each issued destroy only"
        );
    }

    /// The severed boot edge is reconnected last, after every destroy has released the
    /// port; the dpmac-connected bound dpni is severed before anything else touches it.
    #[test]
    fn a_severed_boot_edge_is_restored_last() {
        let (trace, records) = representative();
        let plan = plan(&trace, &records).unwrap();
        let wire = FakeWire::new(0);
        let mut board = Board {
            bound: set(&["dpni.102"]),
            refuse: BTreeSet::new(),
            stuck: BTreeSet::new(),
            settles: 0,
        };
        let mut transcript = Vec::new();
        let outcome = walk(&plan, &wire, &mut board, 1, &mut transcript).unwrap();
        assert_eq!(outcome, Outcome::Clean);

        let steps = wire.steps();
        assert!(
            matches!(steps[0], Primitive::Disconnect { .. }),
            "{steps:?}"
        );
        let last_destroy = steps
            .iter()
            .rposition(|s| matches!(s, Primitive::Destroy { .. }))
            .unwrap();
        assert_eq!(last_destroy, steps.len() - 2);
        let Primitive::Connect { ancestor, a, b } = steps.last().unwrap() else {
            panic!("the last step reconnects the boot edge: {steps:?}");
        };
        assert_eq!(*ancestor, DprcId::new(1));
        assert_eq!(
            (a.to_string(), b.to_string()),
            ("dpni.1".to_owned(), "dpmac.7".to_owned())
        );
        let last = lines_of(&transcript).pop().unwrap();
        assert_eq!(last.phase, Phase::Restore);
    }
}
