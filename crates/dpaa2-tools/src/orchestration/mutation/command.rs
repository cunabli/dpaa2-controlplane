//! The mutation as a typestate: an object read before the acts is the only way to issue them,
//! and issuing them answers with the verdict (object-mutations design D2;
//! object-mutations design D4).
//!
//! The acts stop at the first failure and nothing is undone; the read after says what stands.
//! The reads, checks and label set that more than one family's verbs share live here too.

use std::cell::RefCell;

use dpaa2_api::contract::{
    Act, ActError, ActVerb, Acting, Applied, CreateShape, KernelControl, McControl, Primitive,
    WireControl,
};
use dpaa2_api::core::error::Error;
use dpaa2_api::core::family::Family;
use dpaa2_api::core::model::{DpmacId, DpniId, DprcId, ObjectRef};
use dpaa2_api::core::types::ConstructName;
use dpaa2_api::families::dprc::{FSL_MC_DPRC_DRIVER, VFIO_FSL_MC_DRIVER};
use dpaa2_api::families::pool_lifecycle::{ObservedPoolObject, RawDriver};
use dpaa2_api::families::verbs::{
    self, DpbpCreate, DpciCreate, DpconCreate, DpdbgCreate, DpdceiCreate, DpdmaiCreate,
    DpdmuxCreate, DpioCreate, DpmcpCreate, DpniCreate, DprtcCreate, DpseciCreate, DpswCreate,
    Issue,
};

use super::check::{Accepted, Finding, Settled, Shown};
use super::verdict::{Expectation, Reading, Verdict, judge};
use crate::orchestration::run::Run;

/// Reads the object a mutation acts on, before its acts and after them.
pub trait Reader {
    /// What one read holds; two reads are compared by equality.
    type Value: PartialEq;
    /// Why a read could not be taken.
    type Error;

    /// Reads the object before the acts.
    ///
    /// # Errors
    /// The read could not be taken.
    fn read_before(&self) -> Result<Reading<Self::Value>, Self::Error>;

    /// Reads the object after the acts: the object the verb created when it created one.
    ///
    /// # Errors
    /// The read could not be taken.
    fn read_after(&self, created: Option<ObjectRef>) -> Result<Reading<Self::Value>, Self::Error>;
}

/// The object as read before the acts: the one state the acts can be issued from.
pub struct Observed<R: Reader> {
    reader: R,
    before: Reading<R::Value>,
}

impl<R: Reader> Observed<R> {
    /// Takes the read before through `reader`.
    ///
    /// # Errors
    /// The read before could not be taken: the mutation's own error, never a verdict.
    pub fn read(reader: R) -> Result<Self, R::Error> {
        let before = reader.read_before()?;
        Ok(Self { reader, before })
    }

    /// Issues the verb's `acts` once, in order, then reads again and judges against what the
    /// verb expects of presence. A missing object is `Absent`: no act is sent and no read is
    /// taken after.
    pub fn issue(
        self,
        expectation: Expectation,
        acts: impl FnOnce() -> Result<Option<ObjectRef>, ActError>,
    ) -> Verdict<R::Value, R::Error> {
        if self.before == Reading::Missing {
            return Verdict::Absent;
        }
        let acted = acts();
        let after = self
            .reader
            .read_after(acted.as_ref().ok().copied().flatten());
        judge(self.before, acted.map(|_| ()), after, expectation)
    }
}

/// Whether a container's listing holds an object, with no attribute: the read the library
/// ships for a caller without its own (object-mutations design D2).
pub struct Listing<'a, M: ?Sized> {
    mc: &'a M,
    container: Option<DprcId>,
    object: ObjectRef,
}

impl<'a, M: McControl + ?Sized> Listing<'a, M> {
    /// Reads whether `container`, the root when `None`, lists `object`.
    #[must_use]
    pub fn new(mc: &'a M, container: Option<DprcId>, object: ObjectRef) -> Self {
        Self {
            mc,
            container,
            object,
        }
    }

    fn holds(&self, object: ObjectRef) -> Result<Reading<()>, Error> {
        let listed = self
            .mc
            .observe_objects(self.container)?
            .iter()
            .any(|row| row.object == object);
        Ok(if listed {
            Reading::Held(())
        } else {
            Reading::Missing
        })
    }
}

impl<M: McControl + ?Sized> Reader for Listing<'_, M> {
    type Value = ();
    type Error = Error;

    fn read_before(&self) -> Result<Reading<()>, Error> {
        self.holds(self.object)
    }

    fn read_after(&self, created: Option<ObjectRef>) -> Result<Reading<()>, Error> {
        self.holds(created.unwrap_or(self.object))
    }
}

/// The container that holds `object`, `None` for the root, and the board's row of it: the root's
/// listing first, then each child's; `None` when no container holds it.
///
/// # Errors
/// A listing could not be read.
pub fn holding<M: McControl + ?Sized>(
    mc: &M,
    object: ObjectRef,
) -> Result<Option<(Option<DprcId>, ObservedPoolObject)>, Error> {
    holding_one(mc, |row| Ok(row.object == object))
}

/// The container that holds the first row `wanted` takes, `None` for the root, and that row:
/// the root's listing first, then each child's. A failed read in `wanted` ends the walk with
/// its error.
fn holding_one<M: McControl + ?Sized>(
    mc: &M,
    wanted: impl Fn(&ObservedPoolObject) -> Result<bool, Error>,
) -> Result<Option<(Option<DprcId>, ObservedPoolObject)>, Error> {
    let find = |rows: Vec<ObservedPoolObject>| -> Result<Option<ObservedPoolObject>, Error> {
        for row in rows {
            if wanted(&row)? {
                return Ok(Some(row));
            }
        }
        Ok(None)
    };
    if let Some(row) = find(mc.observe_objects(None)?)? {
        return Ok(Some((None, row)));
    }
    for child in mc.observe_containers()?.into_keys() {
        if let Some(row) = find(mc.observe_objects(Some(child))?)? {
            return Ok(Some((Some(child), row)));
        }
    }
    Ok(None)
}

/// The child container `container` names; `None` when it is the root `run` was opened at.
pub(super) fn child<M, K>(run: &Run<M, K>, container: Option<DprcId>) -> Option<DprcId> {
    let root = run.root();
    container.filter(|container| *container != root)
}

/// Whether a plug of an object of `family` in `container`, the root when `None`, can be taken:
/// refused when the family's kernel driver serves only the objects present at boot, the
/// kernel serves the container, and a kernel driver already holds an object of the family, in
/// any container, other than `plugged`, the object plugged when it exists already
/// (object-mutations task 3.10).
///
/// # Errors
/// [`Error::DriverTakesNoNewObject`] naming the held object, or the failed read's own error.
pub(super) fn plug_admitted<M: McControl, K: KernelControl>(
    run: &Run<M, K>,
    family: Family,
    container: Option<DprcId>,
    plugged: Option<ObjectRef>,
) -> Result<(), Error> {
    let (mc, kernel) = (run.mc(), run.kernel());
    if !family.has_kernel_driver() || family.hot_bind_available() {
        return Ok(());
    }
    // The kernel serves the run's root, the one container it gives a device file (ADR-0006).
    if let Some(container) = child(run, container) {
        let driver = kernel.bound_driver(container)?;
        if driver.as_ref().map(RawDriver::as_str) != Some(FSL_MC_DPRC_DRIVER) {
            return Ok(());
        }
    }
    let held = holding_one(mc, |row| {
        if row.object.family() != family || Some(row.object) == plugged {
            return Ok(false);
        }
        let driver = kernel.driver_of(&row.object)?;
        Ok(driver.is_some_and(|driver| driver.as_str() != VFIO_FSL_MC_DRIVER))
    })?;
    match held {
        Some((_, row)) => Err(Error::DriverTakesNoNewObject { served: row.object }),
        None => Ok(()),
    }
}

/// The container that holds `object`, the root included, and the board's row of it, read for
/// a verb about to act on it or checking its act.
///
/// # Errors
/// The `verb` on `object`, beside the failed read or the missing holder.
pub(super) fn held_for<M: McControl, K>(
    verb: ActVerb,
    run: &Run<M, K>,
    object: ObjectRef,
) -> Result<(DprcId, ObservedPoolObject), ActError> {
    match holding(run.mc(), object) {
        Ok(Some((holder, row))) => Ok((holder.unwrap_or(run.root()), row)),
        Ok(None) => {
            let cause = Error::Backend(format!("no container holds {object}"));
            Err(ActError::preparing(verb, object, cause))
        }
        Err(cause) => Err(ActError::preparing(verb, object, cause)),
    }
}

/// Whether the row of `object` reads the label `label`.
pub(super) fn listed_label<M: McControl, K>(
    run: &Run<M, K>,
    object: ObjectRef,
    label: &ConstructName,
) -> Result<Finding, Error> {
    let (_, row) = held_for(ActVerb::Config, run, object).map_err(|error| error.cause)?;
    if row.label.as_str() == label.as_str() {
        return Ok(Finding::Shows);
    }
    Ok(Finding::Differs(Error::LabelNotTaken {
        object,
        asked: label.clone(),
        read: row.label,
    }))
}

/// Stamps `label` on `object` through its holding container on the wire, and checks the label
/// on the object's listing row.
///
/// # Errors
/// The config on `object`, beside the failed read, the backend's refusal or failure, or the
/// label the row does not show.
pub(super) fn label_on_the_wire<M: McControl + WireControl, K>(
    run: &Run<M, K>,
    object: ObjectRef,
    label: &ConstructName,
) -> Result<Settled, ActError> {
    let (holder, _) = held_for(ActVerb::Config, run, object)?;
    run.label_object(holder, object, label)?;
    Accepted::<Labelled>::new(ActVerb::Config, object)
        .check(listed_label(run, object, label))
        .map(Shown::settled)
}

/// Whether `object` reads held in `to` and plugged as `plugged`, each only when asked.
pub(super) fn placement<M: McControl, K>(
    run: &Run<M, K>,
    object: ObjectRef,
    to: Option<DprcId>,
    plugged: Option<bool>,
) -> Result<Finding, Error> {
    let (holder, row) = held_for(ActVerb::Assign, run, object).map_err(|error| error.cause)?;
    if to.is_none_or(|to| to == holder) && plugged.is_none_or(|plugged| plugged == row.plugged) {
        return Ok(Finding::Shows);
    }
    Ok(Finding::Differs(Error::PlacementNotTaken {
        object,
        container: holder,
        plugged: row.plugged,
    }))
}

/// What a network interface or a switch interface can be connected to from its own verb.
///
/// A switch or demux port is not a peer here: a bare demux name is the uplink the firmware
/// cannot undo (ADR-0009).
#[derive(Debug, Clone, Copy)]
pub enum Peer {
    /// A port, `dpmac.N`.
    Port(DpmacId),
    /// A network interface, `dpni.N`.
    Interface(DpniId),
}

/// The object `peer` names.
#[must_use]
pub fn peer_object(peer: &Peer) -> ObjectRef {
    match peer {
        Peer::Port(port) => ObjectRef::new(Family::Dpmac, port.into_inner()),
        Peer::Interface(interface) => interface_object(*interface),
    }
}

/// The object of the network interface `interface`.
pub(super) fn interface_object(interface: DpniId) -> ObjectRef {
    ObjectRef::new(Family::Dpni, interface.into_inner())
}

/// What a plug leaves: the object's row plugged.
pub(super) struct Plugged;

/// How the plug of one object was settled before the act that follows it.
pub(super) enum Plug {
    /// Plugged by this connect, and the board shows it.
    Shown(Shown<Plugged>),
    /// Read plugged already; no plug was sent.
    AlreadyPlugged,
    /// The operands asked for no plug.
    NotAsked,
}

/// Whether to plug, given the caller's choice: plugged when the choice is not stated (ADR-0030).
#[must_use]
pub fn plug_by_default(choice: Option<bool>) -> bool {
    choice.unwrap_or(true)
}

/// Plugs `object` where it is held when `asked` and its row reads unplugged.
pub(super) fn plug<M: McControl, K>(
    run: &Run<M, K>,
    object: ObjectRef,
    asked: bool,
) -> Result<Plug, ActError> {
    if !asked {
        return Ok(Plug::NotAsked);
    }
    let (holder, row) = held_for(ActVerb::Assign, run, object)?;
    if row.plugged {
        return Ok(Plug::AlreadyPlugged);
    }
    run.dprc_assign(holder, object, None, Some(true))?;
    Accepted::<Plugged>::new(ActVerb::Assign, object)
        .check(placement(run, object, None, Some(true)))
        .map(Plug::Shown)
}

/// Creates an object of `shape`'s family on the wire in `container`, the root when `None`,
/// which leaves it unlabelled and unplugged; then labels it, and plugs it when `asked`
/// (ADR-0030), in the order of the family's create row. The create is left to the verdict; the
/// label and the plug are checked.
///
/// # Errors
/// The act that failed, beside its cause: the create of the new object, the config of its label
/// or the assign of its plug. The acts before it are not undone. A family that lives in the root
/// container only is refused a child container, and a family the board holds one of is refused
/// while that one exists, before any act. So is a plug the family's kernel driver can only
/// refuse, as [`plug_admitted`] reads it.
pub(super) fn create_on_the_wire<M: McControl + WireControl, K: KernelControl>(
    run: &Run<M, K>,
    container: Option<DprcId>,
    label: &ConstructName,
    shape: CreateShape,
    asked: bool,
) -> Result<(ObjectRef, Settled), ActError> {
    let mc = run.mc();
    let family = shape.family();
    let placement = child(run, container);
    if family.root_only() && placement.is_some() {
        let cause = Error::Config(format!(
            "a {family} can be created in the root container only"
        ));
        return Err(ActError::creating(family, label, placement, cause));
    }
    if family.singleton() {
        let refused = |cause| ActError::creating(family, label, placement, cause);
        let listed = holding_one(mc, |row| Ok(row.object.family() == family)).map_err(refused)?;
        if let Some((_, row)) = listed {
            return Err(refused(Error::SingleObjectExists { object: row.object }));
        }
    }
    if asked {
        plug_admitted(run, family, container, None)
            .map_err(|cause| ActError::creating(family, label, placement, cause))?;
    }
    let refused = |cause| ActError::creating(family, label, placement, cause);
    let container = container.unwrap_or(run.root());
    macro_rules! by_row {
        ($verb:expr) => {
            create_by_row(run, $verb, label, refused)
        };
    }
    match shape {
        CreateShape::Dpni(cfg) => by_row!(DpniCreate::new(container, label, cfg, asked)),
        CreateShape::Dpsw(cfg) => by_row!(DpswCreate::new(container, label, cfg)),
        CreateShape::Dpdmux(cfg) => by_row!(DpdmuxCreate::new(container, label, cfg)),
        CreateShape::Dpseci(cfg) => by_row!(DpseciCreate::new(container, label, cfg, asked)),
        CreateShape::Dpbp => by_row!(DpbpCreate::new(container, label, asked)),
        CreateShape::Dpmcp => by_row!(DpmcpCreate::new(container, label, asked)),
        CreateShape::Dpcon(priorities) => {
            by_row!(DpconCreate::new(container, label, priorities, asked))
        }
        CreateShape::Dpio(cfg) => by_row!(DpioCreate::new(container, label, cfg, asked)),
        CreateShape::Dpci(priorities) => by_row!(DpciCreate::new(container, label, priorities)),
        CreateShape::Dpdcei(cfg) => by_row!(DpdceiCreate::new(container, label, cfg, asked)),
        CreateShape::Dpdmai(cfg) => by_row!(DpdmaiCreate::new(container, label, cfg, asked)),
        CreateShape::Dprtc => by_row!(DprtcCreate::new(container, label, asked)),
        CreateShape::Dpdbg => by_row!(DpdbgCreate::new(container, label, asked)),
    }
}

/// Issues the create row `verb` through the run, one act at a time: its label and its plug are
/// each read for, carried and checked as [`label_on_the_wire`] and [`plug`] do (the mutation
/// drives the row its own way, typed-orchestration design D5). A failed create act, or one that
/// names no object, is the `refused` create.
///
/// # Errors
/// The act that failed, beside its cause; the acts before it are not undone.
fn create_by_row<M: McControl + WireControl, K, V: Issue<Output = ObjectRef>>(
    run: &Run<M, K>,
    verb: V,
    label: &ConstructName,
    refused: impl Fn(Error) -> ActError,
) -> Result<(ObjectRef, Settled), ActError> {
    // The act a failed carry names, kept beside the cause the row hands back.
    let named = RefCell::new(None);
    let settled = RefCell::new(None);
    let carried = |act: &Act| -> Result<Applied, ActError> {
        match act {
            Act::Command(Primitive::SetLabel { object, .. }) => {
                held_for(ActVerb::Config, run, *object)?;
                run.carry(act).map_err(|cause| {
                    ActError::refused(ActVerb::Config, *object, None, None, cause)
                })?;
                let shown = Accepted::<Labelled>::new(ActVerb::Config, *object)
                    .check(listed_label(run, *object, label))?;
                settled.replace(Some(shown.settled()));
            }
            Act::Command(Primitive::SetPlugged { object, .. }) => {
                if let Plug::Shown(shown) = plug(run, *object, true)? {
                    settled.replace(Some(shown.settled()));
                }
            }
            _ => return run.carry(act).map_err(&refused),
        }
        Ok(Applied::Done)
    };
    let created = verbs::issue(verb, |act| {
        carried(act).map_err(|error| {
            named.replace(Some(error.act));
            error.cause
        })
    });
    match created {
        Ok(object) => {
            let settled = settled
                .into_inner()
                .expect("every create row labels its object");
            Ok((object, settled))
        }
        Err(failure) => Err(match named.into_inner() {
            Some(act) => ActError {
                act,
                cause: failure.cause,
            },
            None => refused(failure.cause),
        }),
    }
}

/// Sends `step` on the wire as the `verb` on `object`, which a connect wires to `peer`.
///
/// # Errors
/// The `verb` on `object`, naming `peer` and the ancestor a connect or disconnect is issued
/// against, as [`Acting`] names them, beside the backend's refusal or failure.
pub(super) fn act_on_the_wire<M: WireControl + ?Sized>(
    mc: &M,
    verb: ActVerb,
    object: ObjectRef,
    peer: Option<ObjectRef>,
    step: &Primitive,
) -> Result<(), ActError> {
    mc.actuate(step)
        .outcome
        .and_then(|refused| refused)
        .map(drop)
        .map_err(|cause| {
            let container = match step {
                Primitive::Connect { ancestor, .. } | Primitive::Disconnect { ancestor, .. } => {
                    Some(*ancestor)
                }
                _ => None,
            };
            ActError::refused(verb, object, peer, container, cause)
        })
}

/// Destroys `object` on the wire.
///
/// # Errors
/// The destroy of `object`, beside the backend's refusal or failure.
pub(super) fn destroy_on_the_wire<M: WireControl + ?Sized>(
    mc: &M,
    object: ObjectRef,
) -> Result<(), ActError> {
    act_on_the_wire(
        mc,
        ActVerb::Destroy,
        object,
        None,
        &Primitive::Destroy { object },
    )
}

/// What an unbind acts with.
pub struct UnbindOperands {
    /// The object to take from its driver.
    pub object: ObjectRef,
}

/// Takes the operands' object from its driver and checks it reads none.
pub(super) fn unbind<K: KernelControl + ?Sized>(
    kernel: &K,
    operands: &UnbindOperands,
) -> Result<Settled, ActError> {
    let object = operands.object;
    Acting::new(kernel).unbind_current(&object)?;
    Accepted::<Released>::new(ActVerb::Unbind, object)
        .check(released(object, kernel.driver_of(&object)))
        .map(Shown::settled)
}

/// `object_unbind!(Family)` writes the unbind of the marker `Family`, which takes any object of
/// the family from whatever driver holds it.
macro_rules! object_unbind {
    ($family:ident) => {
        impl $crate::orchestration::mutation::Unbind for $family {
            type Operands = $crate::orchestration::mutation::UnbindOperands;

            fn object(operands: &Self::Operands) -> ::dpaa2_api::core::model::ObjectRef {
                operands.object
            }

            fn unbind<
                M: ::dpaa2_api::contract::McControl
                    + ::dpaa2_api::contract::WireRead
                    + ::dpaa2_api::contract::WireControl,
                K: ::dpaa2_api::contract::KernelControl,
            >(
                run: &$crate::orchestration::run::Run<M, K>,
                operands: &Self::Operands,
            ) -> Result<$crate::orchestration::mutation::Settled, ::dpaa2_api::contract::ActError>
            {
                $crate::orchestration::mutation::command::unbind(run.kernel(), operands)
            }
        }
    };
}

pub(super) use object_unbind;

/// Whether `object` reads no driver after its unbind, from the driver read `read`.
pub(super) fn released(
    object: ObjectRef,
    read: Result<Option<RawDriver>, Error>,
) -> Result<Finding, Error> {
    Ok(match read? {
        None => Finding::Shows,
        Some(driver) => Finding::Differs(Error::StillBound { object, driver }),
    })
}

/// The refusal of a config that sets no attribute; no act was sent.
pub(super) fn nothing_asked(object: ObjectRef) -> ActError {
    let cause = Error::Config(format!("a config of {object} sets no attribute"));
    ActError::preparing(ActVerb::Config, object, cause)
}

/// `ranged!(Name: Type, low, high, refusal)` mints a number of one create field that takes only
/// the library's range `low..=high`, refused with the library's own `refusal`.
macro_rules! ranged {
    ($(#[$attribute:meta])* $name:ident: $type:ty, $low:expr, $high:expr, $refusal:expr;) => {
        $(#[$attribute])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub struct $name($type);

        impl $name {
            /// The highest number the library takes; the bound tests pin that it fits.
            #[allow(clippy::cast_possible_truncation, reason = "a library bound fits a create number")]
            pub const HI: u16 = $high as u16;

            /// The number `number` names.
            ///
            /// # Errors
            /// Refuses a number outside the library's range.
            pub fn new(number: u16) -> Result<Self, ::dpaa2_api::core::error::Error> {
                <$type>::try_from(number)
                    .ok()
                    .filter(|value| ($low..=$high).contains(value))
                    .map(Self)
                    .ok_or_else(|| $refusal.into())
            }

            /// The number in the library's type.
            #[must_use]
            pub const fn get(self) -> $type {
                self.0
            }
        }

        // The number as the operator types it, so a parser can print it as its default.
        impl ::std::fmt::Display for $name {
            fn fmt(&self, f: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
                self.0.fmt(f)
            }
        }
    };
}

pub(super) use ranged;

/// What a create leaves: a new object, left to the verdict.
pub(super) struct Created;
/// What a destroy leaves: no object, left to the verdict.
pub(super) struct Destroyed;
/// What a label set leaves: the label read back.
pub(super) struct Labelled;
/// What a connect leaves: the object facing the peer.
pub(super) struct Connected;
/// What a disconnect leaves: the object facing nothing.
pub(super) struct Disconnected;
/// What an unbind leaves: no driver.
pub(super) struct Released;

/// The objects of one family a container lists, in listing order: the read the library ships
/// for a create, whose object has no number before it (object-mutations design D2).
pub struct ContainerListing<'a, M: ?Sized> {
    mc: &'a M,
    container: Option<DprcId>,
    family: Family,
}

impl<'a, M: McControl + ?Sized> ContainerListing<'a, M> {
    /// Reads the objects of `family` that `container`, the root when `None`, lists.
    #[must_use]
    pub fn new(mc: &'a M, container: Option<DprcId>, family: Family) -> Self {
        Self {
            mc,
            container,
            family,
        }
    }

    fn listed(&self) -> Result<Vec<ObjectRef>, Error> {
        Ok(self
            .mc
            .observe_objects(self.container)?
            .into_iter()
            .map(|row| row.object)
            .filter(|object| object.family() == self.family)
            .collect())
    }
}

impl<M: McControl + ?Sized> Reader for ContainerListing<'_, M> {
    type Value = Vec<ObjectRef>;
    type Error = Error;

    fn read_before(&self) -> Result<Reading<Vec<ObjectRef>>, Error> {
        self.listed().map(Reading::Held)
    }

    // A created object the list does not hold reads missing, so an accepted create is
    // contradicted; with no created object the list is compared as it stands.
    fn read_after(&self, created: Option<ObjectRef>) -> Result<Reading<Vec<ObjectRef>>, Error> {
        let listed = self.listed()?;
        Ok(match created {
            Some(created) if !listed.contains(&created) => Reading::Missing,
            _ => Reading::Held(listed),
        })
    }
}

#[cfg(test)]
mod tests {
    use std::cell::{Cell, RefCell};

    use dpaa2_api::contract::Acting;
    use dpaa2_api::contract::fake::FakeBackend;
    use dpaa2_api::families::dprc::Options;
    use dpaa2_api::families::pool_lifecycle::RawLabel;

    use super::*;

    /// One object whose value the acts change; `None` is not listed.
    #[derive(Default)]
    struct Board {
        value: Cell<Option<u32>>,
        reads: Cell<u32>,
        before_fails: bool,
        after_fails: bool,
        created: RefCell<Vec<Option<ObjectRef>>>,
    }

    impl Board {
        fn holding(value: u32) -> Self {
            Self {
                value: Cell::new(Some(value)),
                ..Self::default()
            }
        }

        fn read(&self, fails: bool) -> Result<Reading<u32>, &'static str> {
            self.reads.set(self.reads.get() + 1);
            if fails {
                return Err("unreadable");
            }
            Ok(self.value.get().map_or(Reading::Missing, Reading::Held))
        }
    }

    impl Reader for &Board {
        type Value = u32;
        type Error = &'static str;

        fn read_before(&self) -> Result<Reading<u32>, &'static str> {
            self.read(self.before_fails)
        }

        fn read_after(&self, created: Option<ObjectRef>) -> Result<Reading<u32>, &'static str> {
            self.created.borrow_mut().push(created);
            self.read(self.after_fails)
        }
    }

    fn refused() -> ActError {
        ActError::from(Error::Backend("refused".to_owned()))
    }

    fn issue(
        board: &Board,
        expectation: Expectation,
        acts: impl FnOnce() -> Result<Option<ObjectRef>, ActError>,
    ) -> Verdict<u32, &'static str> {
        Observed::read(board)
            .expect("the read before is taken")
            .issue(expectation, acts)
    }

    #[test]
    fn a_missing_object_is_absent_and_nothing_is_sent_or_read_after() {
        let board = Board::default();
        let sent = Cell::new(false);
        let verdict = issue(&board, Expectation::ShowsEither, || {
            sent.set(true);
            Ok(None)
        });
        assert!(matches!(verdict, Verdict::Absent));
        assert!(!sent.get());
        assert_eq!(board.reads.get(), 1);
    }

    #[test]
    fn a_failed_read_before_is_the_readers_error() {
        let board = Board {
            before_fails: true,
            ..Board::holding(1)
        };
        assert!(matches!(Observed::read(&board), Err("unreadable")));
    }

    #[test]
    fn accepted_acts_the_read_after_agrees_with_are_done() {
        let board = Board::default();
        let created = ObjectRef::new(Family::Dpbp, 7);
        board.value.set(Some(1));
        let verdict = issue(&board, Expectation::ShowsHeld, || {
            board.value.set(Some(2));
            Ok(Some(created))
        });
        assert!(matches!(
            verdict,
            Verdict::Done {
                after: Reading::Held(2)
            }
        ));
        assert_eq!(*board.created.borrow(), [Some(created)]);
    }

    #[test]
    fn an_accepted_destroy_that_still_lists_the_object_is_contradicted() {
        let board = Board::holding(1);
        let verdict = issue(&board, Expectation::ShowsMissing, || Ok(None));
        assert!(matches!(
            verdict,
            Verdict::Contradicted {
                after: Reading::Held(1)
            }
        ));
    }

    #[test]
    fn a_refused_act_that_changed_nothing_is_refused_unchanged() {
        let board = Board::holding(1);
        let verdict = issue(&board, Expectation::ShowsEither, || Err(refused()));
        assert!(matches!(verdict, Verdict::RefusedUnchanged { .. }));
        assert_eq!(*board.created.borrow(), [None]);
    }

    #[test]
    fn a_refused_act_that_changed_the_object_is_failed_changed() {
        let board = Board::holding(1);
        let verdict = issue(&board, Expectation::ShowsEither, || {
            board.value.set(Some(2));
            Err(refused())
        });
        assert!(matches!(
            verdict,
            Verdict::FailedChanged {
                before: Reading::Held(1),
                after: Reading::Held(2),
                ..
            }
        ));
    }

    #[test]
    fn a_read_after_that_cannot_be_taken_is_unreadable() {
        let accepted = Board {
            after_fails: true,
            ..Board::holding(1)
        };
        let verdict = issue(&accepted, Expectation::ShowsEither, || Ok(None));
        assert!(matches!(
            verdict,
            Verdict::Unreadable {
                error: None,
                read: "unreadable"
            }
        ));
        let failed = Board {
            after_fails: true,
            ..Board::holding(1)
        };
        let verdict = issue(&failed, Expectation::ShowsEither, || Err(refused()));
        assert!(matches!(
            verdict,
            Verdict::Unreadable {
                error: Some(_),
                read: "unreadable"
            }
        ));
    }

    #[test]
    fn a_failed_second_act_never_undoes_the_first() {
        let board = Board::holding(1);
        let calls = RefCell::new(Vec::new());
        let first = || {
            calls.borrow_mut().push("config");
            board.value.set(Some(2));
            Ok::<_, ActError>(())
        };
        let second = || {
            calls.borrow_mut().push("bind");
            Err::<(), _>(refused())
        };
        let verdict = issue(&board, Expectation::ShowsEither, || {
            first()?;
            second()?;
            Ok(None)
        });
        assert_eq!(*calls.borrow(), ["config", "bind"]);
        assert!(matches!(
            verdict,
            Verdict::FailedChanged {
                before: Reading::Held(1),
                after: Reading::Held(2),
                ..
            }
        ));
    }

    fn pool_object(ordinal: u32) -> ObservedPoolObject {
        ObservedPoolObject {
            object: ObjectRef::new(Family::Dpbp, ordinal),
            label: RawLabel::from(""),
            plugged: true,
            drawn: false,
        }
    }

    #[test]
    fn a_listed_pool_object_destroyed_on_the_fake_is_done() {
        let fake = FakeBackend::new().with_pool_object(FakeBackend::DEFAULT_ROOT, pool_object(3));
        let object = ObjectRef::new(Family::Dpbp, 3);
        let acting = Acting::new(&fake);
        let verdict = Observed::read(Listing::new(&fake, None, object))
            .expect("the listing is read")
            .issue(Expectation::ShowsMissing, || {
                acting.pool_destroy(&object)?;
                Ok(None)
            });
        assert!(matches!(
            verdict,
            Verdict::Done {
                after: Reading::Missing
            }
        ));
    }

    #[test]
    fn destroying_an_unlisted_object_on_the_fake_is_absent() {
        let fake = FakeBackend::new().with_pool_object(FakeBackend::DEFAULT_ROOT, pool_object(3));
        let object = ObjectRef::new(Family::Dpbp, 4);
        let acting = Acting::new(&fake);
        let listed = fake.observe_objects(None).expect("listing");
        let verdict = Observed::read(Listing::new(&fake, None, object))
            .expect("the listing is read")
            .issue(Expectation::ShowsMissing, || {
                acting.pool_destroy(&object)?;
                Ok(None)
            });
        assert!(matches!(verdict, Verdict::Absent));
        assert_eq!(fake.observe_objects(None).expect("listing"), listed);
    }

    #[test]
    fn a_refused_unplug_on_the_fake_is_refused_unchanged_and_names_its_act() {
        let fake =
            FakeBackend::new().with_in_use_pool_object(FakeBackend::DEFAULT_ROOT, pool_object(3));
        let object = ObjectRef::new(Family::Dpbp, 3);
        let acting = Acting::new(&fake);
        let verdict = Observed::read(Listing::new(&fake, None, object))
            .expect("the listing is read")
            .issue(Expectation::ShowsEither, || {
                acting.dprc_assign(FakeBackend::DEFAULT_ROOT, object, None, Some(false))?;
                Ok(None)
            });
        let Verdict::RefusedUnchanged { error, after } = verdict else {
            panic!("expected a refused, unchanged verdict, got {verdict:?}");
        };
        assert_eq!(after, Reading::Held(()));
        assert!(error.act.is_some());
    }

    #[test]
    fn holding_finds_the_root_first_then_each_child() {
        let fake = FakeBackend::new();
        let child = fake
            .dprc_create(FakeBackend::DEFAULT_ROOT, Options::DEFAULT, &"neta".into())
            .expect("the child is created");
        let fake = fake
            .with_pool_object(FakeBackend::DEFAULT_ROOT, pool_object(3))
            .with_pool_object(child, pool_object(4));
        let holder = |ordinal| {
            holding(&fake, ObjectRef::new(Family::Dpbp, ordinal))
                .expect("the listings are read")
                .map(|(holder, row)| (holder, row.object.ordinal()))
        };
        assert_eq!(holder(3), Some((None, 3)));
        assert_eq!(holder(4), Some((Some(child), 4)));
        assert_eq!(holder(5), None);
    }

    #[test]
    fn a_container_listing_reads_one_family_in_listing_order() {
        let fake = FakeBackend::new()
            .with_pool_object(FakeBackend::DEFAULT_ROOT, pool_object(5))
            .with_pool_object(FakeBackend::DEFAULT_ROOT, pool_object(2));
        let listing = ContainerListing::new(&fake, None, Family::Dpbp);
        let listed = vec![
            ObjectRef::new(Family::Dpbp, 5),
            ObjectRef::new(Family::Dpbp, 2),
        ];
        assert_eq!(
            listing.read_before().expect("read"),
            Reading::Held(listed.clone())
        );
        assert_eq!(
            listing.read_after(None).expect("read"),
            Reading::Held(listed.clone())
        );
        assert_eq!(
            listing
                .read_after(Some(ObjectRef::new(Family::Dpbp, 2)))
                .expect("read"),
            Reading::Held(listed)
        );
        assert_eq!(
            listing
                .read_after(Some(ObjectRef::new(Family::Dpbp, 9)))
                .expect("read"),
            Reading::Missing
        );
    }

    #[test]
    fn a_pool_create_read_through_a_container_listing_is_done() {
        let fake = FakeBackend::new();
        let acting = Acting::new(&fake);
        let verdict = Observed::read(ContainerListing::new(&fake, None, Family::Dpbp))
            .expect("the listing is read")
            .issue(Expectation::ShowsHeld, || {
                acting
                    .dpbp_create(None, &dpaa2_api::core::types::ConstructName::from("spare"))
                    .map(Some)
            });
        let Verdict::Done {
            after: Reading::Held(listed),
        } = verdict
        else {
            panic!("expected done, got {verdict:?}");
        };
        assert_eq!(listed.len(), 1);
    }
}
