//! The act a failed verb was attempting, carried on [`ActError`] beside the unchanged cause
//! (object-mutations design D6).
//!
//! One table states every southbound verb once, classed as a read or as a mutating act. It
//! expands to [`Acting`], a facade callers wrap their backends in: its inherent methods share
//! the verbs' names, so call sites stay as written and a failure comes back named.

use std::collections::BTreeMap;
use std::fmt;

use crate::contract::{
    DpdmuxDetail, DpseciDetail, DpswDetail, KernelControl, KernelWrite, McControl,
    McFirmwareVersion, Primitive,
};
use crate::core::error::Error;
use crate::core::family::Family;
use crate::core::inventory::Inventory;
use crate::core::model::{DpmacId, DpniId, DprcId, MacAddr, ObjectRef, ObservedTopology};
use crate::core::types::ConstructName;
use crate::families::dpdmux::DpdmuxCfg;
use crate::families::dpio::{DpioCfg, Priorities};
use crate::families::dpmac::{CarrierSource, DpmacObservation};
use crate::families::dpni::{DpniCfg, LinkState};
use crate::families::dprc;
use crate::families::dpseci::DpseciCfg;
use crate::families::dpsw::DpswCfg;
use crate::families::pool_lifecycle::{ObservedPoolObject, RawDriver};
use crate::plan::dprc::ObservedContainer;

/// One board change: an MC command or a kernel write. A verb yields its acts as these values
/// and a backend carries each one alone (change typed-orchestration, bead dpaa2-controlplane-q11a).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Act {
    /// One MC command, carried by a [`WireControl`](crate::contract::WireControl).
    Command(Primitive),
    /// One kernel write, carried by a [`KernelControl`].
    Kernel(KernelWrite),
}

impl Act {
    /// The MC command this act is.
    ///
    /// # Errors
    /// [`Error::NotCarried`] for a kernel write, which no wire carries.
    pub fn as_command(&self) -> Result<&Primitive, Error> {
        match self {
            Self::Command(step) => Ok(step),
            Self::Kernel(_) => Err(Error::NotCarried {
                method: "a kernel write on the wire",
            }),
        }
    }
}

/// The object verbs an act is named in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActVerb {
    /// Creates an object.
    Create,
    /// Destroys an object.
    Destroy,
    /// Connects an object to a peer.
    Connect,
    /// Disconnects an object.
    Disconnect,
    /// Assigns or plugs an object in a container.
    Assign,
    /// Unassigns an object from a container.
    Unassign,
    /// Changes an object's settings: its MAC, label or lock.
    Config,
    /// Binds a kernel driver to an object, or sets the driver override a bind needs first.
    Bind,
    /// Unbinds a kernel driver from an object.
    Unbind,
}

impl ActVerb {
    /// The verb's lower-case word.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Create => "create",
            Self::Destroy => "destroy",
            Self::Connect => "connect",
            Self::Disconnect => "disconnect",
            Self::Assign => "assign",
            Self::Unassign => "unassign",
            Self::Config => "config",
            Self::Bind => "bind",
            Self::Unbind => "unbind",
        }
    }
}

impl fmt::Display for ActVerb {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// The object an act was acting on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ActObject {
    /// An object the board already numbers.
    Existing(ObjectRef),
    /// An object being created, which has no number yet: its family and the label it was given.
    New {
        /// The family of the object being created.
        family: Family,
        /// The label the create stamps.
        label: ConstructName,
    },
    /// An object a create verb made before a later act of the same verb failed, boxed to keep
    /// the error small.
    Created(Box<StoppedCreate>),
}

/// A create verb that stopped after its create act landed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StoppedCreate {
    /// The label the create stamps.
    pub label: ConstructName,
    /// The object as the board numbers it.
    pub object: ObjectRef,
    /// The act of the verb that failed after the create landed.
    pub failed: Act,
}

/// The act a verb was attempting when it failed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AttemptedAct {
    /// What the verb does.
    pub verb: ActVerb,
    /// The object it acts on.
    pub object: ActObject,
    /// The peer a connect wires the object to.
    pub peer: Option<ObjectRef>,
    /// The container the verb names, `None` when it names none.
    pub container: Option<DprcId>,
}

/// An error beside the act that failed, when a mutating verb failed; the cause is unchanged.
#[derive(Debug)]
pub struct ActError {
    /// The act that failed; `None` for a failed read or a planning error.
    pub act: Option<AttemptedAct>,
    /// The error as raised.
    pub cause: Error,
}

impl ActError {
    /// The error of a read a verb needed before its act: `cause`, beside the act `verb` on
    /// `object` it was preparing.
    #[must_use]
    pub fn preparing(verb: ActVerb, object: ObjectRef, cause: Error) -> Self {
        Self::naming(verb, object, cause)
    }

    /// The error of a check a verb made after its act: the backend accepted the act and the
    /// board does not show it, or the read the check needed failed. `cause` sits beside the act
    /// `verb` on `object`.
    #[must_use]
    pub fn checking(verb: ActVerb, object: ObjectRef, cause: Error) -> Self {
        Self::naming(verb, object, cause)
    }

    /// The error of an act the backend refused or failed: `cause`, beside the act `verb` on
    /// `object`.
    #[must_use]
    pub fn acting(verb: ActVerb, object: ObjectRef, cause: Error) -> Self {
        Self::refused(verb, object, None, None, cause)
    }

    /// The error of an act the backend refused or failed: `cause`, beside the act `verb` on
    /// `object`, which a connect wires to `peer`, issued in `container`, `None` when it names
    /// none.
    #[must_use]
    pub fn refused(
        verb: ActVerb,
        object: ObjectRef,
        peer: Option<ObjectRef>,
        container: Option<DprcId>,
        cause: Error,
    ) -> Self {
        Self {
            act: Some(AttemptedAct {
                peer,
                ..on(verb, object, container)
            }),
            cause,
        }
    }

    /// The error of a create the backend refused or failed: `cause`, beside the create of a
    /// `family` object labelled `label` in `container`, `None` for the root.
    #[must_use]
    pub fn creating(
        family: Family,
        label: &ConstructName,
        container: Option<DprcId>,
        cause: Error,
    ) -> Self {
        Self {
            act: Some(created(family, label, container)),
            cause,
        }
    }

    fn naming(verb: ActVerb, object: ObjectRef, cause: Error) -> Self {
        Self {
            act: Some(on(verb, object, None)),
            cause,
        }
    }
}

/// The error of the act `act`, or, when its verb stopped after its create landed, of that create
/// verb naming the failed act and the object it left.
fn named(act: AttemptedAct, cause: Error) -> ActError {
    let Error::Stopped(failure) = cause else {
        return ActError {
            act: Some(act),
            cause,
        };
    };
    let (ActObject::New { label, .. }, Some(object)) = (&act.object, failure.created) else {
        return ActError {
            act: Some(act),
            cause: Error::Stopped(failure),
        };
    };
    let object = ActObject::Created(Box::new(StoppedCreate {
        label: label.clone(),
        object,
        failed: *failure.act,
    }));
    ActError {
        act: Some(AttemptedAct { object, ..act }),
        cause: failure.cause,
    }
}

impl From<Error> for ActError {
    fn from(cause: Error) -> Self {
        Self { act: None, cause }
    }
}

impl fmt::Display for ActError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.cause.fmt(f)
    }
}

impl std::error::Error for ActError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(&self.cause)
    }
}

/// Wraps a backend so each mutating verb's failure names its act. It is interim: it goes away
/// when the engine drives wire primitives directly.
///
/// It implements [`McControl`] and [`KernelControl`] by plain forwarding, so it can be handed to
/// anything generic over them. Its inherent methods share the mutating verbs' names and return
/// [`ActError`]; at a `facade.verb(..)` call they win over the trait methods.
pub struct Acting<'a, B: ?Sized> {
    backend: &'a B,
}

impl<'a, B: ?Sized> Acting<'a, B> {
    /// Wraps `backend`.
    #[must_use]
    pub fn new(backend: &'a B) -> Self {
        Self { backend }
    }
}

fn created(family: Family, label: &ConstructName, container: Option<DprcId>) -> AttemptedAct {
    AttemptedAct {
        verb: ActVerb::Create,
        object: ActObject::New {
            family,
            label: label.clone(),
        },
        peer: None,
        container,
    }
}

fn on(verb: ActVerb, object: ObjectRef, container: Option<DprcId>) -> AttemptedAct {
    AttemptedAct {
        verb,
        object: ActObject::Existing(object),
        peer: None,
        container,
    }
}

fn connected(object: ObjectRef, peer: ObjectRef, container: Option<DprcId>) -> AttemptedAct {
    AttemptedAct {
        peer: Some(peer),
        ..on(ActVerb::Connect, object, container)
    }
}

fn dpni(id: DpniId) -> ObjectRef {
    ObjectRef::new(Family::Dpni, id.into_inner())
}

fn dprc(id: DprcId) -> ObjectRef {
    ObjectRef::new(Family::Dprc, id.into_inner())
}

/// The table: every southbound verb once, a read or an act with the expression that names it.
/// It hands the rows to `$expand`, so a second expansion reads the same rows.
macro_rules! verbs {
    ($expand:ident) => {
        $expand! {
            McControl {
                answer root() -> DprcId;
                read observe() -> ObservedTopology;
                read read_inventory() -> Inventory;
                read firmware_version() -> McFirmwareVersion;
                read observe_dpmac(dpmac: DpmacId) -> DpmacObservation;
                read observe_dpseci(container: DprcId, dpseci: ObjectRef) -> DpseciDetail;
                act create_dpni(label: &ConstructName, cfg: &DpniCfg) -> DpniId
                    => created(Family::Dpni, label, None);
                act create_dpni_in(container: DprcId, cfg: &DpniCfg, label: &ConstructName) -> DpniId
                    => created(Family::Dpni, label, Some(container));
                act connect(dpni_id: DpniId, dpmac: DpmacId) -> ()
                    => connected(dpni(dpni_id), ObjectRef::new(Family::Dpmac, dpmac.into_inner()), None);
                act dprc_connect(ancestor: DprcId, dpni_id: DpniId, peer: ObjectRef) -> ()
                    => connected(dpni(dpni_id), peer, Some(ancestor));
                read dprc_get_connection(dpni_id: DpniId) -> Option<ObjectRef>;
                read dpni_get_link_state(dpni_id: DpniId) -> LinkState;
                act set_mac(dpni_id: DpniId, mac: MacAddr) -> ()
                    => on(ActVerb::Config, dpni(dpni_id), None);
                act set_label(dpni_id: DpniId, label: &ConstructName) -> ()
                    => on(ActVerb::Config, dpni(dpni_id), None);
                act dprc_disconnect(ancestor: DprcId, dpni_id: DpniId) -> ()
                    => on(ActVerb::Disconnect, dpni(dpni_id), Some(ancestor));
                act destroy(dpni_id: DpniId) -> ()
                    => on(ActVerb::Destroy, dpni(dpni_id), None);
                read observe_containers() -> BTreeMap<DprcId, ObservedContainer>;
                read observe_container(id: DprcId) -> Option<ObservedContainer>;
                act dprc_create(parent: DprcId, options: dprc::Options, label: &ConstructName) -> DprcId
                    => created(Family::Dprc, label, Some(parent));
                act dprc_destroy(container: DprcId) -> ()
                    => on(ActVerb::Destroy, dprc(container), None);
                act dprc_assign(container: DprcId, object: ObjectRef, child: Option<DprcId>, plugged: Option<bool>) -> ()
                    => on(ActVerb::Assign, object, Some(container));
                act dprc_unassign(parent: DprcId, child: DprcId, object: ObjectRef) -> ()
                    => on(ActVerb::Unassign, object, Some(parent));
                act dprc_set_label(container: DprcId, label: &ConstructName) -> ()
                    => on(ActVerb::Config, dprc(container), None);
                act dprc_set_locked(child: DprcId, locked: bool) -> ()
                    => on(ActVerb::Config, dprc(child), None);
                act dpbp_create(container: Option<DprcId>, label: &ConstructName) -> ObjectRef
                    => created(Family::Dpbp, label, container);
                act dpmcp_create(container: Option<DprcId>, label: &ConstructName) -> ObjectRef
                    => created(Family::Dpmcp, label, container);
                act dpcon_create(container: Option<DprcId>, priorities: Priorities, label: &ConstructName) -> ObjectRef
                    => created(Family::Dpcon, label, container);
                act dpio_create(container: Option<DprcId>, cfg: DpioCfg, label: &ConstructName) -> ObjectRef
                    => created(Family::Dpio, label, container);
                act pool_destroy(object: &ObjectRef) -> ()
                    => on(ActVerb::Destroy, *object, None);
                act create_dpseci_in(container: Option<DprcId>, cfg: &DpseciCfg, label: &ConstructName) -> ObjectRef
                    => created(Family::Dpseci, label, container);
                act destroy_dpseci(container: Option<DprcId>, dpseci: &ObjectRef) -> ()
                    => on(ActVerb::Destroy, *dpseci, container);
                read observe_dpsw(container: DprcId, dpsw: ObjectRef) -> DpswDetail;
                act create_dpsw_in(container: Option<DprcId>, cfg: &DpswCfg, label: &ConstructName) -> ObjectRef
                    => created(Family::Dpsw, label, container);
                act destroy_dpsw(container: Option<DprcId>, dpsw: &ObjectRef) -> ()
                    => on(ActVerb::Destroy, *dpsw, container);
                act create_dpdmux_in(container: Option<DprcId>, cfg: &DpdmuxCfg, label: &ConstructName) -> ObjectRef
                    => created(Family::Dpdmux, label, container);
                act destroy_dpdmux(container: Option<DprcId>, dpdmux: &ObjectRef) -> ()
                    => on(ActVerb::Destroy, *dpdmux, container);
                read observe_dpdmux(container: DprcId, dpdmux: ObjectRef) -> DpdmuxDetail;
                act connect_switch_port(ancestor: DprcId, dpsw: ObjectRef, ifx: u32, peer: ObjectRef) -> ()
                    => connected(dpsw, peer, Some(ancestor));
                act connect_demux_port(ancestor: DprcId, dpdmux: ObjectRef, ifx: u32, peer: ObjectRef) -> ()
                    => connected(dpdmux, peer, Some(ancestor));
                read observe_pool(container: Option<DprcId>, family: Family) -> Vec<ObservedPoolObject>;
                read observe_objects(container: Option<DprcId>) -> Vec<ObservedPoolObject>;
            }
            KernelControl {
                act bind(dpni_id: DpniId) -> ()
                    => on(ActVerb::Bind, dpni(dpni_id), None);
                act unbind(dpni_id: DpniId) -> ()
                    => on(ActVerb::Unbind, dpni(dpni_id), None);
                read netdev_of(dpni_id: DpniId) -> Option<String>;
                read carrier(source: CarrierSource) -> Option<bool>;
                read dpni_driver(dpni_id: DpniId) -> Option<RawDriver>;
                act vfio_set_override(container: DprcId) -> ()
                    => on(ActVerb::Bind, dprc(container), None);
                act vfio_bind(container: DprcId) -> ()
                    => on(ActVerb::Bind, dprc(container), None);
                act dprc_kernel_bind(container: DprcId) -> ()
                    => on(ActVerb::Bind, dprc(container), None);
                act vfio_unbind(container: DprcId) -> ()
                    => on(ActVerb::Unbind, dprc(container), None);
                read bound_driver(container: DprcId) -> Option<RawDriver>;
                read driver_override(container: DprcId) -> Option<String>;
                read iommu_group(container: DprcId) -> Option<u32>;
                act unbind_current(object: &ObjectRef) -> ()
                    => on(ActVerb::Unbind, *object, None);
                read driver_of(object: &ObjectRef) -> Option<RawDriver>;
            }
        }
    };
}

/// Expands the table into [`Acting`]: plain forwarding for both traits, and an inherent method
/// per act that names the act on a failure.
macro_rules! facade {
    ($($seam:ident { $($class:ident $name:ident($($arg:ident: $ty:ty),*) -> $ret:ty $(=> $act:expr)?;)* })*) => {
        $(
            impl<B: $seam + ?Sized> $seam for Acting<'_, B> {
                $(facade!(@forward $class $name($($arg: $ty),*) -> $ret);)*
            }

            impl<B: $seam + ?Sized> Acting<'_, B> {
                $(facade!(@inherent $seam $class $name($($arg: $ty),*) -> $ret $(=> $act)?);)*
            }
        )*
    };
    // An answer cannot fail, so it carries no `Result`.
    (@forward answer $name:ident() -> $ret:ty) => {
        fn $name(&self) -> $ret {
            self.backend.$name()
        }
    };
    (@forward $class:ident $name:ident($($arg:ident: $ty:ty),*) -> $ret:ty) => {
        fn $name(&self, $($arg: $ty),*) -> Result<$ret, Error> {
            self.backend.$name($($arg),*)
        }
    };
    (@inherent $seam:ident answer $name:ident() -> $ret:ty) => {};
    (@inherent $seam:ident read $name:ident($($arg:ident: $ty:ty),*) -> $ret:ty) => {};
    (@inherent $seam:ident act $name:ident($($arg:ident: $ty:ty),*) -> $ret:ty => $act:expr) => {
        /// Runs the verb on the wrapped backend.
        ///
        /// # Errors
        /// Returns the backend's error as the cause, beside the act that failed; a verb that
        /// stopped after its create landed gives its own cause, beside the object it left.
        pub fn $name(&self, $($arg: $ty),*) -> Result<$ret, ActError> {
            $seam::$name(self.backend, $($arg),*).map_err(|cause| named($act, cause))
        }
    };
}

verbs!(facade);

#[cfg(test)]
mod tests {
    use crate::contract::fake::FakeBackend;
    use std::collections::BTreeSet;

    use crate::families::dpio::ChannelMode;
    use crate::families::dpseci::OptionMask;
    use crate::families::dpsw::{
        BroadcastCfg, ComponentType, DpswCreate, FdbAgingTime, FloodingCfg, MaxFdbEntries,
        MaxFdbMcGroups, MaxFdbs, MaxVlans, NumIfs,
    };

    use super::*;

    /// A backend on which every verb fails.
    struct Failing;

    macro_rules! failing {
        ($($seam:ident { $($class:ident $name:ident($($arg:ident: $ty:ty),*) -> $ret:ty $(=> $act:expr)?;)* })*) => {
            $(
                #[allow(unused_variables)]
                impl $seam for Failing {
                    $(failing!(@fail $class $name($($arg: $ty),*) -> $ret);)*
                }
            )*
        };
        // The one answer is the root, which the backend opened at the fake's default.
        (@fail answer $name:ident() -> $ret:ty) => {
            fn $name(&self) -> $ret {
                crate::contract::fake::FakeBackend::DEFAULT_ROOT
            }
        };
        (@fail $class:ident $name:ident($($arg:ident: $ty:ty),*) -> $ret:ty) => {
            fn $name(&self, $($arg: $ty),*) -> Result<$ret, Error> {
                Err(Error::Backend(stringify!($name).to_owned()))
            }
        };
    }

    verbs!(failing);

    fn act<T: fmt::Debug>(result: Result<T, ActError>) -> AttemptedAct {
        result
            .unwrap_err()
            .act
            .expect("a failed mutating verb names its act")
    }

    fn expected(
        verb: ActVerb,
        object: ActObject,
        peer: Option<ObjectRef>,
        container: Option<DprcId>,
    ) -> AttemptedAct {
        AttemptedAct {
            verb,
            object,
            peer,
            container,
        }
    }

    fn new(family: Family, label: &ConstructName) -> ActObject {
        ActObject::New {
            family,
            label: label.clone(),
        }
    }

    fn existing(family: Family, ordinal: u32) -> ActObject {
        ActObject::Existing(ObjectRef::new(family, ordinal))
    }

    fn switch_cfg() -> DpswCfg {
        DpswCfg::new(DpswCreate {
            num_ifs: NumIfs::new(2).unwrap(),
            options: BTreeSet::new(),
            max_vlans: MaxVlans::new(16).unwrap(),
            max_fdbs: MaxFdbs::new(2).unwrap(),
            max_fdb_entries: MaxFdbEntries::new(1024).unwrap(),
            fdb_aging_time: FdbAgingTime::new(300).unwrap(),
            max_fdb_mc_groups: MaxFdbMcGroups::new(32).unwrap(),
            mem_size: 0,
            component_type: ComponentType::CVlan,
            flooding_cfg: FloodingCfg::PerFdb,
            broadcast_cfg: BroadcastCfg::PerFdb,
            max_meters_per_if: 0,
        })
        .unwrap()
    }

    #[test]
    #[allow(clippy::too_many_lines)] // one call per mutating verb
    fn every_mutating_verb_names_its_act() {
        use ActVerb::{
            Assign, Bind, Config, Connect, Create, Destroy, Disconnect, Unassign, Unbind,
        };
        use Family::{Dpbp, Dpcon, Dpdmux, Dpio, Dpmac, Dpmcp, Dpni, Dprc, Dpseci, Dpsw};

        let facade = Acting::new(&Failing);
        let label = ConstructName::from("tenant");
        let dpni = DpniId::new(3);
        let child = DprcId::new(2);
        let root = Some(FakeBackend::DEFAULT_ROOT);
        let object = ObjectRef::new(Dpbp, 4);
        let peer = ObjectRef::new(Dpni, 5);
        let dpsw = ObjectRef::new(Dpsw, 6);
        let mux = ObjectRef::new(Dpdmux, 7);
        let seci = DpseciCfg::new(OptionMask::empty(), 1, vec![1]).unwrap();
        let dpio_cfg = DpioCfg {
            mode: ChannelMode::LocalChannel,
            priorities: Priorities::new(8).unwrap(),
        };

        let rows = [
            (
                act(facade.create_dpni(&label, &DpniCfg::defaults())),
                expected(Create, new(Dpni, &label), None, None),
            ),
            (
                act(facade.create_dpni_in(child, &DpniCfg::defaults(), &label)),
                expected(Create, new(Dpni, &label), None, Some(child)),
            ),
            (
                act(facade.connect(dpni, DpmacId::new(1))),
                expected(
                    Connect,
                    existing(Dpni, 3),
                    Some(ObjectRef::new(Dpmac, 1)),
                    None,
                ),
            ),
            (
                act(facade.dprc_connect(FakeBackend::DEFAULT_ROOT, dpni, peer)),
                expected(Connect, existing(Dpni, 3), Some(peer), root),
            ),
            (
                act(facade.set_mac(dpni, MacAddr::new([0; 6]))),
                expected(Config, existing(Dpni, 3), None, None),
            ),
            (
                act(facade.set_label(dpni, &label)),
                expected(Config, existing(Dpni, 3), None, None),
            ),
            (
                act(facade.dprc_disconnect(FakeBackend::DEFAULT_ROOT, dpni)),
                expected(Disconnect, existing(Dpni, 3), None, root),
            ),
            (
                act(facade.destroy(dpni)),
                expected(Destroy, existing(Dpni, 3), None, None),
            ),
            (
                act(facade.dprc_create(FakeBackend::DEFAULT_ROOT, dprc::Options::DEFAULT, &label)),
                expected(Create, new(Dprc, &label), None, root),
            ),
            (
                act(facade.dprc_destroy(child)),
                expected(Destroy, existing(Dprc, 2), None, None),
            ),
            (
                act(facade.dprc_assign(FakeBackend::DEFAULT_ROOT, object, None, Some(true))),
                expected(Assign, existing(Dpbp, 4), None, root),
            ),
            (
                act(facade.dprc_unassign(FakeBackend::DEFAULT_ROOT, child, object)),
                expected(Unassign, existing(Dpbp, 4), None, root),
            ),
            (
                act(facade.dprc_set_label(child, &label)),
                expected(Config, existing(Dprc, 2), None, None),
            ),
            (
                act(facade.dprc_set_locked(child, true)),
                expected(Config, existing(Dprc, 2), None, None),
            ),
            (
                act(facade.dpbp_create(Some(child), &label)),
                expected(Create, new(Dpbp, &label), None, Some(child)),
            ),
            (
                act(facade.dpmcp_create(None, &label)),
                expected(Create, new(Dpmcp, &label), None, None),
            ),
            (
                act(facade.dpcon_create(None, Priorities::new(2).unwrap(), &label)),
                expected(Create, new(Dpcon, &label), None, None),
            ),
            (
                act(facade.dpio_create(None, dpio_cfg, &label)),
                expected(Create, new(Dpio, &label), None, None),
            ),
            (
                act(facade.pool_destroy(&object)),
                expected(Destroy, existing(Dpbp, 4), None, None),
            ),
            (
                act(facade.create_dpseci_in(Some(child), &seci, &label)),
                expected(Create, new(Dpseci, &label), None, Some(child)),
            ),
            (
                act(facade.destroy_dpseci(Some(child), &ObjectRef::new(Dpseci, 8))),
                expected(Destroy, existing(Dpseci, 8), None, Some(child)),
            ),
            (
                act(facade.create_dpsw_in(None, &switch_cfg(), &label)),
                expected(Create, new(Dpsw, &label), None, None),
            ),
            (
                act(facade.destroy_dpsw(None, &dpsw)),
                expected(Destroy, existing(Dpsw, 6), None, None),
            ),
            (
                act(facade.create_dpdmux_in(
                    Some(child),
                    &crate::families::dpdmux::KERNEL_CFG,
                    &label,
                )),
                expected(Create, new(Dpdmux, &label), None, Some(child)),
            ),
            (
                act(facade.destroy_dpdmux(Some(child), &mux)),
                expected(Destroy, existing(Dpdmux, 7), None, Some(child)),
            ),
            (
                act(facade.connect_switch_port(FakeBackend::DEFAULT_ROOT, dpsw, 1, peer)),
                expected(Connect, existing(Dpsw, 6), Some(peer), root),
            ),
            (
                act(facade.connect_demux_port(FakeBackend::DEFAULT_ROOT, mux, 1, peer)),
                expected(Connect, existing(Dpdmux, 7), Some(peer), root),
            ),
            (
                act(facade.bind(dpni)),
                expected(Bind, existing(Dpni, 3), None, None),
            ),
            (
                act(facade.unbind(dpni)),
                expected(Unbind, existing(Dpni, 3), None, None),
            ),
            (
                act(facade.vfio_set_override(child)),
                expected(Bind, existing(Dprc, 2), None, None),
            ),
            (
                act(facade.vfio_bind(child)),
                expected(Bind, existing(Dprc, 2), None, None),
            ),
            (
                act(facade.dprc_kernel_bind(child)),
                expected(Bind, existing(Dprc, 2), None, None),
            ),
            (
                act(facade.vfio_unbind(child)),
                expected(Unbind, existing(Dprc, 2), None, None),
            ),
            (
                act(facade.unbind_current(&dpsw)),
                expected(Unbind, existing(Dpsw, 6), None, None),
            ),
        ];
        for (got, want) in rows {
            assert_eq!(got, want);
        }
    }

    #[test]
    fn a_failed_read_names_no_act_and_keeps_the_cause() {
        let wrapped = Acting::new(&Failing);
        let error = ActError::from(McControl::observe(&wrapped).unwrap_err());
        assert_eq!(error.act, None);
        assert!(matches!(&error.cause, Error::Backend(detail) if detail == "observe"));
        assert_eq!(error.to_string(), error.cause.to_string());
    }

    #[test]
    fn a_failed_preparation_names_the_act_it_prepared() {
        let object = ObjectRef::new(Family::Dpbp, 4);
        let error = ActError::preparing(ActVerb::Assign, object, Error::Backend("read".to_owned()));
        assert_eq!(
            error.act,
            Some(expected(
                ActVerb::Assign,
                existing(Family::Dpbp, 4),
                None,
                None
            ))
        );
        assert!(matches!(&error.cause, Error::Backend(detail) if detail == "read"));
    }

    #[test]
    fn a_failed_check_names_the_act_it_checked() {
        let object = ObjectRef::new(Family::Dpni, 3);
        let error = ActError::checking(ActVerb::Bind, object, Error::Backend("read".to_owned()));
        assert_eq!(
            error.act,
            Some(expected(
                ActVerb::Bind,
                existing(Family::Dpni, 3),
                None,
                None
            ))
        );
        assert!(matches!(&error.cause, Error::Backend(detail) if detail == "read"));
    }

    #[test]
    fn a_refused_act_names_the_act() {
        let object = ObjectRef::new(Family::Dpio, 2);
        let error = ActError::acting(
            ActVerb::Config,
            object,
            Error::Backend("refused".to_owned()),
        );
        assert_eq!(
            error.act,
            Some(expected(
                ActVerb::Config,
                existing(Family::Dpio, 2),
                None,
                None
            ))
        );
        assert!(matches!(&error.cause, Error::Backend(detail) if detail == "refused"));
    }

    #[test]
    fn a_refused_create_names_the_new_object() {
        let label = ConstructName::from("clock0");
        let child = Some(DprcId::new(2));
        let error = ActError::creating(
            Family::Dprtc,
            &label,
            child,
            Error::McStatus { status: 0x8 },
        );
        assert_eq!(
            error.act,
            Some(expected(
                ActVerb::Create,
                new(Family::Dprtc, &label),
                None,
                child
            ))
        );
        assert!(matches!(error.cause, Error::McStatus { status: 0x8 }));
    }

    #[test]
    fn a_wrapped_facade_keeps_the_act() {
        let inner = Acting::new(&Failing);
        let outer = Acting::new(&inner);
        assert_eq!(
            act(outer.destroy(DpniId::new(3))),
            expected(ActVerb::Destroy, existing(Family::Dpni, 3), None, None)
        );
    }
}
