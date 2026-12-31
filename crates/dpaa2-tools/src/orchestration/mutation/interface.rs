//! The form a family with interfaces takes: connect, disconnect and unbind, written by one macro
//! from one row per family (object-mutations task 3.3.1).
//!
//! A connect or disconnect reads the object first and refuses an interface it does not have
//! before any act; each accepted act is checked against the board before the next
//! (object-mutations design D4; object-mutations design D5). A connect's operands exist only for
//! a pair the family's law admits, and a disconnect of an edge with no disconnect is refused
//! before any act (object-mutations task 3.4; ADR-0009).

use std::fmt;
use std::marker::PhantomData;

use dpaa2_api::contract::{
    ActError, ActVerb, Acting, DpswIfFace, KernelControl, McControl, Primitive, WireControl,
};
use dpaa2_api::core::error::Error;
use dpaa2_api::core::family::Family;
use dpaa2_api::core::model::{DprcId, Endpoint, ObjectRef};
use dpaa2_api::plan::connect::{CONNECT_ANCESTOR, edge_destroy_only};

use super::check::{Accepted, Finding, Settled, Shown};
use super::command::{
    Connected, Disconnected, Peer, Plug, Released, held_for, peer_object, plug, released,
};

/// A family whose objects have interfaces: the family its marker names, and which peers its
/// interfaces take.
pub trait InterfaceFamily {
    /// The family.
    const FAMILY: Family;

    /// Admits `peer` on interface `index`, or refuses the pair.
    ///
    /// # Errors
    /// The family's refusal of a pair its connect table does not take.
    fn admits(index: u32, peer: ObjectRef) -> Result<(), Error>;
}

/// One interface of an object of family `F`, `family.N.I`.
pub struct Interface<F> {
    /// The object's number, `N`.
    pub ordinal: u32,
    /// The interface's index, `I`.
    pub index: u32,
    family: PhantomData<F>,
}

impl<F> Interface<F> {
    /// Interface `index` of object number `ordinal`.
    #[must_use]
    pub const fn new(ordinal: u32, index: u32) -> Self {
        Self {
            ordinal,
            index,
            family: PhantomData,
        }
    }
}

impl<F: InterfaceFamily> Interface<F> {
    /// The object the interface belongs to.
    pub(super) fn object(self) -> ObjectRef {
        ObjectRef::new(F::FAMILY, self.ordinal)
    }

    /// The interface as a connection end.
    pub(super) fn endpoint(self) -> Endpoint {
        Endpoint::new(self.object(), Some(self.index))
    }
}

// Written by hand: a derive would ask the family marker for the same traits.
impl<F> Clone for Interface<F> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<F> Copy for Interface<F> {}

impl<F> PartialEq for Interface<F> {
    fn eq(&self, other: &Self) -> bool {
        (self.ordinal, self.index) == (other.ordinal, other.index)
    }
}

impl<F> Eq for Interface<F> {}

impl<F> fmt::Debug for Interface<F> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Interface")
            .field("ordinal", &self.ordinal)
            .field("index", &self.index)
            .finish()
    }
}

/// What a connect of family `F` acts with: only a pair the family admits.
pub struct ConnectOperands<F> {
    interface: Interface<F>,
    peer: Peer,
    plug: bool,
}

impl<F: InterfaceFamily> ConnectOperands<F> {
    /// Connects `interface` to `peer`; `plug` says whether a network interface peer not yet
    /// plugged is plugged before the connect.
    ///
    /// # Errors
    /// The family's refusal of the pair.
    pub fn new(interface: Interface<F>, peer: Peer, plug: bool) -> Result<Self, Error> {
        F::admits(interface.index, peer_object(&peer))?;
        Ok(Self {
            interface,
            peer,
            plug,
        })
    }

    /// The interface to connect.
    #[must_use]
    pub fn interface(&self) -> Interface<F> {
        self.interface
    }
}

/// What a disconnect of family `F` acts with.
pub struct DisconnectOperands<F> {
    /// The interface whose connection is broken.
    pub interface: Interface<F>,
}

/// What an unbind acts with.
pub struct UnbindOperands {
    /// The object to take from its driver.
    pub object: ObjectRef,
}

/// The object's `num_ifs`, `None` when unread, and the face of the asked interface, `None` when
/// unread.
type InterfacesRead = (Option<u32>, Option<DpswIfFace>);

/// Reads the object of `interface` through the container that holds it with the family's
/// `read`.
fn read_interfaces<F: InterfaceFamily, M: McControl + ?Sized>(
    verb: ActVerb,
    mc: &M,
    interface: Interface<F>,
    read: &impl Fn(DprcId, ObjectRef, u32) -> Result<InterfacesRead, Error>,
) -> Result<InterfacesRead, ActError> {
    let object = interface.object();
    let (holder, _) = held_for(verb, mc, object)?;
    read(holder, object, interface.index).map_err(|cause| ActError::preparing(verb, object, cause))
}

/// Reads the object before the `verb` on `interface`, and refuses with the family's `refuse` an
/// interface the object does not have; no act is sent. Gives the face the interface reads.
fn prepare<F: InterfaceFamily, M: McControl + ?Sized>(
    verb: ActVerb,
    mc: &M,
    interface: Interface<F>,
    read: &impl Fn(DprcId, ObjectRef, u32) -> Result<InterfacesRead, Error>,
    refuse: &impl Fn(u32, u32) -> Option<Error>,
) -> Result<Option<DpswIfFace>, ActError> {
    let object = interface.object();
    let (count, face) = read_interfaces(verb, mc, interface, read)?;
    let cause = match count {
        None => Error::Backend(format!("{object} reads no interface count")),
        Some(count) => match refuse(interface.index, count) {
            None => return Ok(face),
            Some(cause) => cause,
        },
    };
    Err(ActError::preparing(verb, object, cause))
}

/// Whether `interface` reads facing `asked`, or facing nothing when `asked` is `None`.
fn facing<F: InterfaceFamily, M: McControl + ?Sized>(
    verb: ActVerb,
    mc: &M,
    interface: Interface<F>,
    asked: Option<ObjectRef>,
    read: &impl Fn(DprcId, ObjectRef, u32) -> Result<InterfacesRead, Error>,
) -> Result<Finding, Error> {
    let (_, face) = read_interfaces(verb, mc, interface, read).map_err(|error| error.cause)?;
    let face = face.unwrap_or(DpswIfFace::Unobservable);
    let object = interface.endpoint();
    Ok(match (asked, face) {
        (None, DpswIfFace::Disconnected) => Finding::Shows,
        (None, DpswIfFace::Connected(peer)) => {
            Finding::Differs(Error::StillConnected { object, peer })
        }
        (None, DpswIfFace::Unobservable) => {
            Finding::Differs(Error::Backend(format!("{object} reads no connection")))
        }
        (Some(asked), DpswIfFace::Connected(read)) if read == asked => Finding::Shows,
        (Some(asked), _) => Finding::Differs(Error::ConnectionNotTaken { object, asked }),
    })
}

/// The connect act, which takes the plug of a network interface peer: it cannot be sent before
/// that plug is settled (models/orchestration/mutation.qnt invariant (h)).
fn connect_port<F: InterfaceFamily, M: McControl + ?Sized>(
    mc: &M,
    operands: &ConnectOperands<F>,
    _peer: Option<&Plug>,
    read: &impl Fn(DprcId, ObjectRef, u32) -> Result<InterfacesRead, Error>,
    act: impl FnOnce(Interface<F>, ObjectRef) -> Result<(), ActError>,
) -> Result<Settled, ActError> {
    let interface = operands.interface;
    let peer = peer_object(&operands.peer);
    act(interface, peer)?;
    Accepted::<Connected>::new(ActVerb::Connect, interface.object())
        .check(facing(ActVerb::Connect, mc, interface, Some(peer), read))
        .map(Shown::settled)
}

/// Connects the operands' interface with the family's `act`, after the family's `read` and
/// `refuse` take the interface. The object is never plugged here; a network interface peer is,
/// unless told not to (object-mutations design D3).
pub(super) fn connect<F: InterfaceFamily, M: McControl + ?Sized>(
    mc: &M,
    operands: &ConnectOperands<F>,
    read: impl Fn(DprcId, ObjectRef, u32) -> Result<InterfacesRead, Error>,
    refuse: impl Fn(u32, u32) -> Option<Error>,
    act: impl FnOnce(Interface<F>, ObjectRef) -> Result<(), ActError>,
) -> Result<Settled, ActError> {
    prepare(ActVerb::Connect, mc, operands.interface, &read, &refuse)?;
    let peer = match operands.peer {
        Peer::Interface(peer) => Some(plug(mc, peer, operands.plug)?),
        Peer::Port(_) => None,
    };
    connect_port(mc, operands, peer.as_ref(), &read, act)
}

/// Disconnects the operands' interface on the wire, after the family's `read` and `refuse` take
/// the interface. The management port disconnects only by a network interface end
/// (object-mutations design D1). An edge with no disconnect is refused before any act
/// (object-mutations task 3.4; ADR-0009).
pub(super) fn disconnect<F: InterfaceFamily, M: McControl + WireControl + ?Sized>(
    mc: &M,
    operands: &DisconnectOperands<F>,
    read: impl Fn(DprcId, ObjectRef, u32) -> Result<InterfacesRead, Error>,
    refuse: impl Fn(u32, u32) -> Option<Error>,
) -> Result<Settled, ActError> {
    let interface = operands.interface;
    let face = prepare(ActVerb::Disconnect, mc, interface, &read, &refuse)?;
    if let Some(DpswIfFace::Connected(peer)) = face
        && edge_destroy_only(F::FAMILY, peer.family())
    {
        let cause = Error::EdgeDestroyOnly {
            object: interface.endpoint(),
            peer,
        };
        return Err(ActError::preparing(
            ActVerb::Disconnect,
            interface.object(),
            cause,
        ));
    }
    let step = Primitive::Disconnect {
        ancestor: CONNECT_ANCESTOR,
        endpoint: interface.endpoint(),
    };
    mc.actuate(&step)
        .outcome
        .and_then(|refused| refused)
        .map_err(|cause| ActError::acting(ActVerb::Disconnect, interface.object(), cause))?;
    Accepted::<Disconnected>::new(ActVerb::Disconnect, interface.object())
        .check(facing(ActVerb::Disconnect, mc, interface, None, &read))
        .map(Shown::settled)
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

/// `interfaces!(Family: kind => read |mc, holder, object, index| expr, refuse |index, count|
/// expr, admit |index, peer| expr, connect |acting, interface, peer| expr; ...)` writes each
/// family's connect, disconnect and unbind onto the marker `Family`, whose objects are of the
/// family `kind`. The read gives the object's `num_ifs` and the face of interface `index`; the
/// refusal gives the error of an interface the object does not have, `None` when it has it; the
/// admission is the family's pair law; the connect is the family's act.
macro_rules! interfaces {
    ($(
        $family:ident: $kind:expr =>
            read |$mc:ident, $holder:ident, $object:ident, $index:ident| $read:expr,
            refuse |$refused:ident, $count:ident| $refuse:expr,
            admit |$admitted:ident, $offered:ident| $admit:expr,
            connect |$acting:ident, $interface:ident, $peer:ident| $connect:expr;
    )*) => {$(
        impl $crate::orchestration::mutation::InterfaceFamily for $family {
            const FAMILY: ::dpaa2_api::core::family::Family = $kind;

            fn admits(
                $admitted: u32,
                $offered: ::dpaa2_api::core::model::ObjectRef,
            ) -> Result<(), ::dpaa2_api::core::error::Error> {
                $admit
            }
        }

        impl $crate::orchestration::mutation::Connect for $family {
            type Operands = $crate::orchestration::mutation::ConnectOperands<$family>;

            fn object(operands: &Self::Operands) -> ::dpaa2_api::core::model::ObjectRef {
                operands.interface().object()
            }

            fn connect<
                M: ::dpaa2_api::contract::McControl
                    + ::dpaa2_api::contract::WireRead
                    + ::dpaa2_api::contract::WireControl,
                K: ::dpaa2_api::contract::KernelControl,
            >(
                mc: &M,
                _kernel: &K,
                operands: &Self::Operands,
            ) -> Result<$crate::orchestration::mutation::Settled, ::dpaa2_api::contract::ActError>
            {
                $crate::orchestration::mutation::interface::connect(
                    mc,
                    operands,
                    |$holder, $object, $index| {
                        let $mc = mc;
                        $read
                    },
                    |$refused, $count| $refuse,
                    |$interface, $peer| {
                        let $acting = ::dpaa2_api::contract::Acting::new(mc);
                        $connect
                    },
                )
            }
        }

        impl $crate::orchestration::mutation::Disconnect for $family {
            type Operands = $crate::orchestration::mutation::DisconnectOperands<$family>;

            fn object(operands: &Self::Operands) -> ::dpaa2_api::core::model::ObjectRef {
                operands.interface.object()
            }

            fn disconnect<
                M: ::dpaa2_api::contract::McControl
                    + ::dpaa2_api::contract::WireRead
                    + ::dpaa2_api::contract::WireControl,
                K: ::dpaa2_api::contract::KernelControl,
            >(
                mc: &M,
                _kernel: &K,
                operands: &Self::Operands,
            ) -> Result<$crate::orchestration::mutation::Settled, ::dpaa2_api::contract::ActError>
            {
                $crate::orchestration::mutation::interface::disconnect(
                    mc,
                    operands,
                    |$holder, $object, $index| {
                        let $mc = mc;
                        $read
                    },
                    |$refused, $count| $refuse,
                )
            }
        }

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
                _mc: &M,
                kernel: &K,
                operands: &Self::Operands,
            ) -> Result<$crate::orchestration::mutation::Settled, ::dpaa2_api::contract::ActError>
            {
                $crate::orchestration::mutation::interface::unbind(kernel, operands)
            }
        }
    )*};
}

pub(super) use interfaces;
