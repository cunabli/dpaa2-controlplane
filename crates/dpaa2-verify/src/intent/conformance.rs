//! The lifecycle step relation over a lifted trace (trace-consolidation task 3.1, design D6;
//! ADR-0025 §2): each lifted step's admission verdict is re-derived from the core-machine
//! guards against the folded pre-state, never read from the trace (process rule 6). The
//! post-state is computed by applying the action, keyed by the MC-observed id the journal
//! records (the identity posture of [`crate::intent::lift`]).
//!
//! The journal is a selective witness: `plugged`, `busVisible`, and `allocatedBy` (pool
//! draws) are never journaled, and the folded view carries no container perms or lock. A
//! guard conjunct over those fields is honest-unknown unless the permissive upper bound
//! already refutes it (trace-consolidation design, Risks: under-determined fields compare as
//! honest-unknown, never defaulted). A step refuses iff some conjunct is false; it admits
//! with its unknown conjuncts named.

use std::collections::BTreeSet;
use std::fmt;

use dpaa2_api::core::model::ObjectRef;
use dpaa2_api::plan::connect::{dpsw_port_bound, legal_pair, legal_ports};
use dpaa2_api::plan::rollback::{ActuationRecord, RunJournal};

use crate::board::adapter::{
    BindView, EndpointRef, Family, MachineView, ModelAction, ObjRef, ObjView,
};
use crate::intent::lift::LiftedStep;

/// The `FamilyParams` fields the lifted guards read (`models/core/types.qnt` `FamilyParams`).
// One bool per model record field: the faithful transcription, not a modelling smell.
#[allow(clippy::struct_excessive_bools)]
#[derive(Debug, Clone, Copy)]
struct FamilyRow {
    creatable: bool,
    root_only: bool,
    singleton: bool,
    pooled: bool,
    has_kernel_driver: bool,
    hot_bind_available: bool,
    endpoint_ports: u32,
    /// The kernel-probe census draw, ordered as [`DRAW_POOLS`].
    draw: [u32; 3],
}

/// The pool families a kernel probe draws from, in `FamilyParams.draw` field order.
const DRAW_POOLS: [Family; 3] = [Family::Dpmcp, Family::Dpbp, Family::Dpcon];

const POOL_ROW: FamilyRow = FamilyRow {
    creatable: true,
    root_only: false,
    singleton: false,
    pooled: true,
    has_kernel_driver: false,
    hot_bind_available: false,
    endpoint_ports: 0,
    draw: [0, 0, 0],
};

/// The transcribed family row, `None` for a family the lifted alphabet never reaches.
const fn row(fam: Family) -> Option<FamilyRow> {
    let consumer = FamilyRow {
        creatable: true,
        root_only: false,
        singleton: false,
        pooled: false,
        has_kernel_driver: true,
        hot_bind_available: false,
        endpoint_ports: 0,
        draw: [1, 0, 0],
    };
    Some(match fam {
        // models/families/dpni.qnt dpniParams
        Family::Dpni => FamilyRow {
            hot_bind_available: true,
            endpoint_ports: 1,
            draw: [1, 1, 1],
            ..consumer
        },
        // models/families/{dpbp,dpmcp,dpcon}.qnt dpbpParams, dpmcpParams, dpconParams
        Family::Dpbp | Family::Dpmcp | Family::Dpcon => POOL_ROW,
        // models/families/dpio.qnt dpioParams; models/families/dpseci.qnt dpseciParams
        Family::Dpio | Family::Dpseci => consumer,
        // models/families/dpsw.qnt dpswParams
        Family::Dpsw => FamilyRow {
            hot_bind_available: true,
            endpoint_ports: 2,
            draw: [1, 1, 0],
            ..consumer
        },
        // models/families/dpdmux.qnt dpdmuxParams
        Family::Dpdmux => FamilyRow {
            hot_bind_available: true,
            endpoint_ports: 2,
            ..consumer
        },
        // models/families/dpmac.qnt dpmacParams
        Family::Dpmac => FamilyRow {
            creatable: false,
            root_only: true,
            hot_bind_available: true,
            endpoint_ports: 1,
            ..consumer
        },
        _ => return None,
    })
}

/// A guard conjunct the journal under-determines, admitted as honest-unknown
/// (trace-consolidation design, Risks; ADR-0025 §2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum UnknownConjunct {
    /// `perms.contains(ObjCreate)` on the container (`canCreate`): the view carries no perms.
    ContainerPerms,
    /// `not(lockedAnywhere(c))` (`canCreate`): the view carries no lock bit.
    ContainerLock,
    /// `plugged` (`kernelBindAt`): plug is never journaled.
    Plugged,
    /// `busVisible` (`kernelBindAt`): rescan is never journaled.
    BusVisible,
    /// The census draw from `fam`'s free pool (`kernelBindAt`): the upper bound covers it, but
    /// draws are never journaled.
    Draw(Family),
}

impl fmt::Display for UnknownConjunct {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ContainerPerms => write!(f, "container ObjCreate permission"),
            Self::ContainerLock => write!(f, "container lock"),
            Self::Plugged => write!(f, "plugged"),
            Self::BusVisible => write!(f, "bus visibility"),
            Self::Draw(fam) => write!(f, "{} draw", fam.as_str()),
        }
    }
}

/// Why the step relation refuses a step: the false guard conjunct, or a trace the journal
/// does not back (trace-consolidation design D6; ADR-0025 §2).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RefusalReason {
    /// The step has no journal record at its index, or a create's record names no object of
    /// the created family.
    Misaligned,
    /// A family outside the transcribed `FamilyParams` rows.
    NoFamilyRow(Family),
    /// `fam != Dprc` (`createObjectAt`): containers are not created through this action.
    ContainerFamily,
    /// The operand is not an object present in the folded view.
    NoSuchObject(ObjRef),
    /// `c.fam == Dprc` and present (`canCreate`): the create target is no container.
    NoSuchContainer(ObjRef),
    /// `creatable` (`canCreate`).
    NotCreatable(Family),
    /// `RootOnly ⇒ isLinuxRoot(c)` (`canCreate`).
    NotLinuxRoot(ObjRef),
    /// `singleton` (`canCreate`): an object of the family already exists.
    SingletonTaken(Family),
    /// The recorded created id already names an object in the view.
    IdCollision(ObjRef),
    /// `validEndpoint` port range (`canConnect`).
    PortOutOfRange(EndpointRef),
    /// `legalPair` (`canConnect`).
    IllegalPair(Family, Family),
    /// `legalPorts` (`canConnect`).
    IllegalPorts(EndpointRef, EndpointRef),
    /// `dpswPortBound` (`canConnect`; DPSW-I10).
    SwitchPortBound(EndpointRef),
    /// `not(connected(e))` (`canConnect`): the endpoint already has a peer.
    EndpointOccupied(EndpointRef),
    /// `bind == Unbound` (`kernelBindAt`).
    AlreadyBound(ObjRef),
    /// `hasKernelDriver` (`kernelBindAt`).
    NoKernelDriver(Family),
    /// `not(pooled)` (`kernelBindAt`).
    PooledFamily(Family),
    /// The parent is `None` (`kernelBindAt`).
    NoParent(ObjRef),
    /// The draw's upper bound is below the census count (`kernelBindAt`).
    DrawShort {
        /// The pool family drawn from.
        pool: Family,
        /// The pool objects the view could possibly offer.
        bound: u32,
        /// The census count the family draws.
        need: u32,
    },
    /// An action outside the lifted alphabet.
    Unlifted,
}

impl fmt::Display for RefusalReason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Misaligned => write!(f, "the journal record does not back the step"),
            Self::NoFamilyRow(fam) => write!(f, "{} has no family row", fam.as_str()),
            Self::ContainerFamily => write!(f, "a dprc is not created through CreateObject"),
            Self::NoSuchObject(o) => write!(f, "{o} does not exist"),
            Self::NoSuchContainer(c) => write!(f, "{c} is not an existing container"),
            Self::NotCreatable(fam) => write!(f, "{} is not creatable", fam.as_str()),
            Self::NotLinuxRoot(c) => write!(f, "{c} is not a root container"),
            Self::SingletonTaken(fam) => write!(f, "singleton {} already exists", fam.as_str()),
            Self::IdCollision(o) => write!(f, "created id {o} already exists"),
            Self::PortOutOfRange(e) => write!(f, "endpoint {e} is out of port range"),
            Self::IllegalPair(a, b) => {
                write!(f, "{}-{} is no legal edge", a.as_str(), b.as_str())
            }
            Self::IllegalPorts(a, b) => write!(f, "ports {a}-{b} break the port-kind law"),
            Self::SwitchPortBound(e) => write!(f, "{e} exceeds the switch's interfaces"),
            Self::EndpointOccupied(e) => write!(f, "endpoint {e} is already connected"),
            Self::AlreadyBound(o) => write!(f, "{o} is already bound"),
            Self::NoKernelDriver(fam) => write!(f, "{} has no kernel driver", fam.as_str()),
            Self::PooledFamily(fam) => write!(f, "{} is pooled", fam.as_str()),
            Self::NoParent(o) => write!(f, "{o} has no parent"),
            Self::DrawShort { pool, bound, need } => write!(
                f,
                "at most {bound} free {} for a draw of {need}",
                pool.as_str()
            ),
            Self::Unlifted => write!(f, "the action is outside the lifted alphabet"),
        }
    }
}

/// One admitted step: enabled against the folded pre-state, its post-state matching the
/// journal's observed id, and the conjuncts the journal left unknown (ADR-0025 §2).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StepVerdict {
    /// The step's position in the trace and the journal.
    pub index: usize,
    /// The admitted action.
    pub action: ModelAction,
    /// The honest-unknown conjuncts, in guard order.
    pub unknowns: Vec<UnknownConjunct>,
}

/// The admitted whole-trace verdict: every step admitted, and the folded final state
/// (trace-consolidation design D6).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Admission {
    /// One verdict per step, in order.
    pub steps: Vec<StepVerdict>,
    /// The state after the last step.
    pub post: MachineView,
}

impl Admission {
    /// The union of every step's honest-unknown conjuncts.
    #[must_use]
    pub fn unknowns(&self) -> BTreeSet<UnknownConjunct> {
        self.steps
            .iter()
            .flat_map(|s| s.unknowns.iter().copied())
            .collect()
    }
}

/// The refused verdict: the refusing step, its action, the false conjunct, and the steps
/// admitted before it (trace-consolidation design D6; ADR-0025 §3 disposes of it).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refusal {
    /// The admitted prefix.
    pub admitted: Vec<StepVerdict>,
    /// The refusing step's position.
    pub index: usize,
    /// The refused action.
    pub action: ModelAction,
    /// The false conjunct.
    pub reason: RefusalReason,
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "step {} ({:?}) refused: {}",
            self.index, self.action, self.reason
        )
    }
}

/// Re-runs the step relation over `steps` from `init`, each step paired with the journal
/// record at its index (trace-consolidation design D6; ADR-0025 §2; rule 6). A journal longer
/// than `steps` checks the lifted prefix a [`crate::intent::lift::LiftFinding`] carries.
///
/// # Errors
///
/// Returns the first step whose re-derived verdict is refused as a [`Refusal`].
pub fn check(
    init: &MachineView,
    journal: &RunJournal,
    steps: &[LiftedStep],
) -> Result<Admission, Refusal> {
    let mut view = init.clone();
    let mut records = journal.iter();
    let mut admitted = Vec::with_capacity(steps.len());
    for (index, step) in steps.iter().enumerate() {
        let verdict = records
            .next()
            .ok_or(RefusalReason::Misaligned)
            .and_then(|record| apply(&mut view, &step.action, record));
        match verdict {
            Ok(unknowns) => admitted.push(StepVerdict {
                index,
                action: step.action.clone(),
                unknowns,
            }),
            Err(reason) => {
                return Err(Refusal {
                    admitted,
                    index,
                    action: step.action.clone(),
                    reason,
                });
            }
        }
    }
    Ok(Admission {
        steps: admitted,
        post: view,
    })
}

/// Evaluates the action's guard over `view` and, when enabled, applies its transform.
fn apply(
    view: &mut MachineView,
    action: &ModelAction,
    record: &ActuationRecord,
) -> Result<Vec<UnknownConjunct>, RefusalReason> {
    match *action {
        ModelAction::CreateObject { fam, container } => {
            create(view, fam, container, created_id(record))
        }
        ModelAction::ConnectEdge { a, b } => connect(view, a, b),
        ModelAction::KernelBind { obj } => kernel_bind(view, obj),
        _ => Err(RefusalReason::Unlifted),
    }
}

fn row_of(fam: Family) -> Result<FamilyRow, RefusalReason> {
    row(fam).ok_or(RefusalReason::NoFamilyRow(fam))
}

fn created_id(record: &ActuationRecord) -> Option<ObjRef> {
    let o = match *record {
        ActuationRecord::DpniCreated { dpni, .. } => {
            ObjectRef::new(Family::Dpni, dpni.into_inner())
        }
        ActuationRecord::PoolObjectCreated { object, .. }
        | ActuationRecord::DpseciCreated { object, .. }
        | ActuationRecord::DpswCreated { object, .. }
        | ActuationRecord::DpdmuxCreated { object, .. } => object,
        _ => return None,
    };
    Some(ObjRef {
        fam: o.family(),
        num: o.ordinal(),
    })
}

/// `isLinuxRoot` (`models/core/containment.qnt`): a dprc whose parent is mc.global.
fn is_linux_root(view: &MachineView, c: ObjRef) -> bool {
    view.objs
        .get(&c)
        .and_then(|o| o.parent)
        .and_then(|p| view.objs.get(&p))
        .is_some_and(|p| p.parent.is_none())
}

/// `createObjectAt` → `canCreate` (`models/core/machine.qnt`; `models/core/create_allocate.qnt`),
/// then `createT` keyed by the recorded id.
fn create(
    view: &mut MachineView,
    fam: Family,
    c: ObjRef,
    id: Option<ObjRef>,
) -> Result<Vec<UnknownConjunct>, RefusalReason> {
    if fam == Family::Dprc {
        return Err(RefusalReason::ContainerFamily);
    }
    let id = id
        .filter(|o| o.fam == fam)
        .ok_or(RefusalReason::Misaligned)?;
    let r = row_of(fam)?;
    if c.fam != Family::Dprc || !view.objs.contains_key(&c) {
        return Err(RefusalReason::NoSuchContainer(c));
    }
    if !r.creatable {
        return Err(RefusalReason::NotCreatable(fam));
    }
    if r.root_only && !is_linux_root(view, c) {
        return Err(RefusalReason::NotLinuxRoot(c));
    }
    if r.singleton && view.objs.keys().any(|o| o.fam == fam) {
        return Err(RefusalReason::SingletonTaken(fam));
    }
    if view.objs.contains_key(&id) {
        return Err(RefusalReason::IdCollision(id));
    }
    // createT → newObj defaults; plugged and bus_visible are written but never read back.
    view.objs.insert(
        id,
        ObjView {
            parent: Some(c),
            plugged: false,
            bus_visible: false,
            bind: BindView::Unbound,
            link_up: false,
        },
    );
    Ok(vec![
        UnknownConjunct::ContainerPerms,
        UnknownConjunct::ContainerLock,
    ])
}

/// `connectEdgeAt` → `canConnect` (`models/core/machine.qnt`; `models/core/connect.qnt`), then
/// `connectT`. Every conjunct is view-determined.
fn connect(
    view: &mut MachineView,
    a: EndpointRef,
    b: EndpointRef,
) -> Result<Vec<UnknownConjunct>, RefusalReason> {
    for e in [a, b] {
        if !view.objs.contains_key(&e.obj) {
            return Err(RefusalReason::NoSuchObject(e.obj));
        }
        if e.port >= row_of(e.obj.fam)?.endpoint_ports {
            return Err(RefusalReason::PortOutOfRange(e));
        }
    }
    if !legal_pair(a.obj.fam, b.obj.fam) {
        return Err(RefusalReason::IllegalPair(a.obj.fam, b.obj.fam));
    }
    if !legal_ports(a.obj.fam, a.port, b.obj.fam, b.port) {
        return Err(RefusalReason::IllegalPorts(a, b));
    }
    let num_ifs = row_of(Family::Dpsw)?.endpoint_ports;
    for e in [a, b] {
        if !dpsw_port_bound(e.obj.fam, e.port, num_ifs) {
            return Err(RefusalReason::SwitchPortBound(e));
        }
    }
    for e in [a, b] {
        if view.edges.iter().any(|(x, y)| *x == e || *y == e) {
            return Err(RefusalReason::EndpointOccupied(e));
        }
    }
    view.edges.insert((a.min(b), a.max(b)));
    Ok(Vec::new())
}

/// `kernelBindAt` (`models/core/machine.qnt`), then `kernelBindT` where the family hot-binds.
/// The draw refutes only when the permissive bound (same parent, draw family, any plug or
/// allocation state) is short; the picks themselves are never journaled.
fn kernel_bind(view: &mut MachineView, o: ObjRef) -> Result<Vec<UnknownConjunct>, RefusalReason> {
    let st = view.objs.get(&o).ok_or(RefusalReason::NoSuchObject(o))?;
    let mut unknowns = vec![UnknownConjunct::Plugged, UnknownConjunct::BusVisible];
    if st.bind != BindView::Unbound {
        return Err(RefusalReason::AlreadyBound(o));
    }
    let r = row_of(o.fam)?;
    if !r.has_kernel_driver {
        return Err(RefusalReason::NoKernelDriver(o.fam));
    }
    if r.pooled {
        return Err(RefusalReason::PooledFamily(o.fam));
    }
    let parent = st.parent.ok_or(RefusalReason::NoParent(o))?;
    for (pool, need) in DRAW_POOLS.into_iter().zip(r.draw) {
        if need == 0 {
            continue;
        }
        let bound = view
            .objs
            .iter()
            .filter(|(k, v)| k.fam == pool && v.parent == Some(parent))
            .count();
        let bound = u32::try_from(bound).unwrap_or(u32::MAX);
        if bound < need {
            return Err(RefusalReason::DrawShort { pool, bound, need });
        }
        unknowns.push(UnknownConjunct::Draw(pool));
    }
    if r.hot_bind_available
        && let Some(st) = view.objs.get_mut(&o)
    {
        st.bind = BindView::Kernel;
    }
    Ok(unknowns)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::board::adapter::ROOT_CONTAINER;
    use dpaa2_api::core::model::DpniId;

    fn r(fam: Family, num: u32) -> ObjRef {
        ObjRef { fam, num }
    }

    fn ep(obj: ObjRef) -> EndpointRef {
        EndpointRef { obj, port: 0 }
    }

    // The row's port count is the guards' numeric copy; its role agrees with the library's (ADR-0030).
    #[test]
    fn every_row_endpoint_ports_give_the_library_role() {
        use dpaa2_api::core::family::{ALL_FAMILIES, EndpointRole};
        for family in ALL_FAMILIES {
            let Some(row) = row(family) else { continue };
            let role = match row.endpoint_ports {
                0 => EndpointRole::Leaf,
                1 => EndpointRole::Edge,
                _ => EndpointRole::Hub,
            };
            assert_eq!(family.endpoint_role(), role, "{family}");
        }
    }

    fn obj(parent: Option<ObjRef>) -> ObjView {
        ObjView {
            parent,
            plugged: true,
            bus_visible: true,
            bind: BindView::Unbound,
            link_up: false,
        }
    }

    const ROOT: ObjRef = ObjRef {
        fam: Family::Dprc,
        num: 1,
    };

    /// mc.global, the root container, dpmac.3, and one of each pool family under the root.
    fn boot() -> MachineView {
        let mut v = MachineView::default();
        v.objs.insert(r(Family::Dprc, 0), obj(None));
        v.objs.insert(ROOT, obj(Some(r(Family::Dprc, 0))));
        for fam in [Family::Dpmac, Family::Dpmcp, Family::Dpbp, Family::Dpcon] {
            v.objs.insert(r(fam, 3), obj(Some(ROOT)));
        }
        v
    }

    fn one(
        view: &MachineView,
        action: ModelAction,
        record: ActuationRecord,
    ) -> Result<Admission, Refusal> {
        let mut j = RunJournal::new();
        j.append(record, Vec::new());
        check(
            view,
            &j,
            &[LiftedStep {
                action,
                verbs: Vec::new(),
            }],
        )
    }

    fn dpni_created(n: u32) -> ActuationRecord {
        ActuationRecord::DpniCreated {
            dpni: DpniId::new(n),
            container: None,
        }
    }

    fn bound(n: u32) -> ActuationRecord {
        ActuationRecord::DpniBound {
            dpni: DpniId::new(n),
        }
    }

    fn create_dpni(container: ObjRef) -> ModelAction {
        ModelAction::CreateObject {
            fam: Family::Dpni,
            container,
        }
    }

    fn refused(res: Result<Admission, Refusal>) -> RefusalReason {
        res.expect_err("the step must refuse").reason
    }

    #[test]
    fn a_create_admits_with_the_container_unknowns() {
        let adm = one(&boot(), create_dpni(ROOT), dpni_created(7)).unwrap();
        assert_eq!(
            adm.steps[0].unknowns,
            vec![
                UnknownConjunct::ContainerPerms,
                UnknownConjunct::ContainerLock
            ]
        );
        assert_eq!(adm.post.objs[&r(Family::Dpni, 7)].parent, Some(ROOT));
    }

    #[test]
    fn a_create_under_a_missing_container_refuses() {
        let c = r(Family::Dprc, 9);
        assert_eq!(
            refused(one(&boot(), create_dpni(c), dpni_created(7))),
            RefusalReason::NoSuchContainer(c)
        );
    }

    #[test]
    fn a_create_colliding_with_an_existing_id_refuses() {
        let mut v = boot();
        v.objs.insert(r(Family::Dpni, 7), obj(Some(ROOT)));
        assert_eq!(
            refused(one(&v, create_dpni(ROOT), dpni_created(7))),
            RefusalReason::IdCollision(r(Family::Dpni, 7))
        );
    }

    #[test]
    fn a_dpmac_create_is_not_creatable() {
        let record = ActuationRecord::PoolObjectCreated {
            object: ObjectRef::new(Family::Dpmac, 8),
            container: Some(ROOT_CONTAINER),
        };
        let action = ModelAction::CreateObject {
            fam: Family::Dpmac,
            container: ROOT,
        };
        assert_eq!(
            refused(one(&boot(), action, record)),
            RefusalReason::NotCreatable(Family::Dpmac)
        );
    }

    #[test]
    fn a_create_whose_record_names_another_family_is_misaligned() {
        assert_eq!(
            refused(one(&boot(), create_dpni(ROOT), bound(7))),
            RefusalReason::Misaligned
        );
    }

    #[test]
    fn a_step_past_the_journal_end_is_misaligned() {
        let res = check(
            &boot(),
            &RunJournal::new(),
            &[LiftedStep {
                action: create_dpni(ROOT),
                verbs: Vec::new(),
            }],
        );
        assert_eq!(refused(res), RefusalReason::Misaligned);
    }

    fn connect_action(a: ObjRef, b: ObjRef) -> ModelAction {
        ModelAction::ConnectEdge { a: ep(a), b: ep(b) }
    }

    fn connected(n: u32) -> ActuationRecord {
        ActuationRecord::Connected {
            ancestor: ROOT_CONTAINER,
            dpni: DpniId::new(n),
            peer: ObjectRef::new(Family::Dpmac, 3),
        }
    }

    #[test]
    fn a_connect_to_an_occupied_endpoint_refuses() {
        let mut v = boot();
        let mac = r(Family::Dpmac, 3);
        v.objs.insert(r(Family::Dpni, 1), obj(Some(ROOT)));
        v.objs.insert(r(Family::Dpni, 2), obj(Some(ROOT)));
        v.edges.insert((ep(mac), ep(r(Family::Dpni, 1))));
        assert_eq!(
            refused(one(
                &v,
                connect_action(r(Family::Dpni, 2), mac),
                connected(2)
            )),
            RefusalReason::EndpointOccupied(ep(mac))
        );
    }

    #[test]
    fn a_connect_to_a_missing_object_refuses() {
        let dpni = r(Family::Dpni, 2);
        assert_eq!(
            refused(one(
                &boot(),
                connect_action(dpni, r(Family::Dpmac, 3)),
                connected(2)
            )),
            RefusalReason::NoSuchObject(dpni)
        );
    }

    #[test]
    fn a_portless_endpoint_or_an_illegal_pair_refuses() {
        let res = one(
            &boot(),
            connect_action(r(Family::Dpmac, 3), r(Family::Dpmcp, 3)),
            connected(2),
        );
        assert_eq!(
            refused(res),
            RefusalReason::PortOutOfRange(ep(r(Family::Dpmcp, 3)))
        );
        let mut v = boot();
        v.objs.insert(r(Family::Dpmac, 4), obj(Some(ROOT)));
        let res = one(
            &v,
            connect_action(r(Family::Dpmac, 3), r(Family::Dpmac, 4)),
            connected(2),
        );
        assert_eq!(
            refused(res),
            RefusalReason::IllegalPair(Family::Dpmac, Family::Dpmac)
        );
    }

    #[test]
    fn a_bind_of_a_bound_object_refuses() {
        let mut v = boot();
        let mut st = obj(Some(ROOT));
        st.bind = BindView::Kernel;
        v.objs.insert(r(Family::Dpni, 1), st);
        let res = one(
            &v,
            ModelAction::KernelBind {
                obj: r(Family::Dpni, 1),
            },
            bound(1),
        );
        assert_eq!(
            refused(res),
            RefusalReason::AlreadyBound(r(Family::Dpni, 1))
        );
    }

    #[test]
    fn a_bind_of_a_pooled_object_refuses() {
        let res = one(
            &boot(),
            ModelAction::KernelBind {
                obj: r(Family::Dpbp, 3),
            },
            bound(1),
        );
        assert_eq!(refused(res), RefusalReason::NoKernelDriver(Family::Dpbp));
    }

    #[test]
    fn a_bind_short_of_its_draw_bound_refuses() {
        let mut v = boot();
        v.objs.remove(&r(Family::Dpcon, 3));
        v.objs.insert(r(Family::Dpni, 1), obj(Some(ROOT)));
        let res = one(
            &v,
            ModelAction::KernelBind {
                obj: r(Family::Dpni, 1),
            },
            bound(1),
        );
        assert_eq!(
            refused(res),
            RefusalReason::DrawShort {
                pool: Family::Dpcon,
                bound: 0,
                need: 1
            }
        );
    }

    #[test]
    fn an_admitted_bind_names_its_unknowns_and_binds() {
        let mut v = boot();
        v.objs.insert(r(Family::Dpni, 1), obj(Some(ROOT)));
        let adm = one(
            &v,
            ModelAction::KernelBind {
                obj: r(Family::Dpni, 1),
            },
            bound(1),
        )
        .unwrap();
        assert_eq!(
            adm.steps[0].unknowns,
            vec![
                UnknownConjunct::Plugged,
                UnknownConjunct::BusVisible,
                UnknownConjunct::Draw(Family::Dpmcp),
                UnknownConjunct::Draw(Family::Dpbp),
                UnknownConjunct::Draw(Family::Dpcon),
            ]
        );
        assert_eq!(adm.post.objs[&r(Family::Dpni, 1)].bind, BindView::Kernel);
    }

    /// Rule 6: a structurally well-formed trace whose second step re-derives as disabled is
    /// refused at that step, with the admitted prefix intact.
    #[test]
    fn a_seeded_verdict_flip_refuses_at_its_step() {
        let mut j = RunJournal::new();
        j.append(dpni_created(1), Vec::new());
        j.append(connected(1), Vec::new());
        j.append(dpni_created(2), Vec::new());
        j.append(connected(2), Vec::new());
        let mac = r(Family::Dpmac, 3);
        let steps: Vec<_> = [
            create_dpni(ROOT),
            connect_action(r(Family::Dpni, 1), mac),
            create_dpni(ROOT),
            connect_action(r(Family::Dpni, 2), mac),
        ]
        .into_iter()
        .map(|action| LiftedStep {
            action,
            verbs: Vec::new(),
        })
        .collect();
        let refusal = check(&boot(), &j, &steps).unwrap_err();
        assert_eq!(refusal.index, 3);
        assert_eq!(refusal.reason, RefusalReason::EndpointOccupied(ep(mac)));
        assert_eq!(refusal.admitted.len(), 3);
        assert!(refusal.to_string().starts_with("step 3 "));
    }
}
