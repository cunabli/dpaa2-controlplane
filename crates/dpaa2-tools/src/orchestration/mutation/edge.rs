//! The form an edge family takes: connect, which plugs each unplugged end first, and disconnect,
//! written by one macro from one row per family (object-mutations design D1; ADR-0030).
//!
//! Each accepted act is checked against the board before the next (object-mutations design D4;
//! object-mutations design D5).

use dpaa2_api::contract::{ActError, ActVerb, McControl};
use dpaa2_api::core::error::Error;
use dpaa2_api::core::model::{Endpoint, ObjectRef};

use super::check::{Accepted, Finding, Settled, Shown};
use super::command::{Connected, Disconnected, Plug, plug};
use crate::orchestration::run::Run;

/// A family whose objects are connection ends themselves: how it names one of its objects, and
/// what that object connects to.
pub trait EdgeFamily {
    /// How the family names one of its objects.
    type Object: Copy;
    /// What an object of the family connects to.
    type Peer;

    /// The object `object` names.
    fn object(object: Self::Object) -> ObjectRef;

    /// The object `peer` names.
    fn peer(peer: &Self::Peer) -> ObjectRef;

    /// The peer's object when the connect plugs it too, `None` for a peer it never plugs.
    fn plugged_peer(peer: &Self::Peer) -> Option<ObjectRef>;

    /// Whether the family ever takes the pair `object` and `peer`, decided from the two names
    /// alone.
    ///
    /// # Errors
    /// The family's refusal of a pair it never takes.
    fn pairs(object: Self::Object, peer: &Self::Peer) -> Result<(), Error>;
}

/// What a connect of the edge family `F` acts with: only a pair the family takes.
pub struct EdgeConnectOperands<F: EdgeFamily> {
    interface: F::Object,
    peer: F::Peer,
    plug: bool,
}

impl<F: EdgeFamily> EdgeConnectOperands<F> {
    /// Connects `interface` to `peer`; `plug` says whether the ends not yet plugged are plugged
    /// before the connect.
    ///
    /// # Errors
    /// The family's refusal of the pair.
    pub fn new(interface: F::Object, peer: F::Peer, plug: bool) -> Result<Self, Error> {
        F::pairs(interface, &peer)?;
        Ok(Self {
            interface,
            peer,
            plug,
        })
    }

    /// The object to connect.
    #[must_use]
    pub fn interface(&self) -> F::Object {
        self.interface
    }
}

/// What a disconnect of the edge family `F` acts with.
pub struct EdgeDisconnectOperands<F: EdgeFamily> {
    /// The object whose connection is broken.
    pub interface: F::Object,
}

/// Whether `object` reads connected to `asked`, or to nothing when `asked` is `None`, by the
/// family's `read` of its connection.
fn connection<F: EdgeFamily>(
    object: F::Object,
    asked: Option<ObjectRef>,
    read: &impl Fn(F::Object) -> Result<Option<ObjectRef>, Error>,
) -> Result<Finding, Error> {
    let read = read(object)?;
    let object = Endpoint::new(F::object(object), None);
    Ok(match (asked, read) {
        (None, None) => Finding::Shows,
        (None, Some(peer)) => Finding::Differs(Error::StillConnected { object, peer }),
        (Some(asked), read) if read == Some(asked) => Finding::Shows,
        (Some(asked), _) => Finding::Differs(Error::ConnectionNotTaken { object, asked }),
    })
}

/// The connect act, which takes the plug of each end of the edge: it cannot be sent before the
/// plug is settled (models/orchestration/mutation.qnt invariant (h)).
fn connect_edge<F: EdgeFamily>(
    operands: &EdgeConnectOperands<F>,
    _object: &Plug,
    _peer: Option<&Plug>,
    read: &impl Fn(F::Object) -> Result<Option<ObjectRef>, Error>,
    act: impl FnOnce(F::Object, ObjectRef) -> Result<(), ActError>,
) -> Result<Settled, ActError> {
    let peer = F::peer(&operands.peer);
    act(operands.interface, peer)?;
    Accepted::<Connected>::new(ActVerb::Connect, F::object(operands.interface))
        .check(connection::<F>(operands.interface, Some(peer), read))
        .map(Shown::settled)
}

/// Refuses a pair the family's `admit` does not take before any act, then plugs each unplugged
/// end of the edge where it is held, connects with the family's `act` and checks the family's
/// `read`; the firmware refuses what it cannot connect (object-mutations design D3).
pub(super) fn connect<F: EdgeFamily, M: McControl, K>(
    run: &Run<M, K>,
    operands: &EdgeConnectOperands<F>,
    admit: impl FnOnce(F::Object, &F::Peer) -> Result<(), Error>,
    read: impl Fn(F::Object) -> Result<Option<ObjectRef>, Error>,
    act: impl FnOnce(F::Object, ObjectRef) -> Result<(), ActError>,
) -> Result<Settled, ActError> {
    admit(operands.interface, &operands.peer).map_err(|cause| {
        ActError::preparing(ActVerb::Connect, F::object(operands.interface), cause)
    })?;
    let object = plug(run, F::object(operands.interface), operands.plug)?;
    let peer = F::plugged_peer(&operands.peer)
        .map(|peer| plug(run, peer, operands.plug))
        .transpose()?;
    connect_edge(operands, &object, peer.as_ref(), &read, act)
}

/// Disconnects the operands' object with the family's `act` and checks the family's `read`.
pub(super) fn disconnect<F: EdgeFamily>(
    operands: &EdgeDisconnectOperands<F>,
    read: impl Fn(F::Object) -> Result<Option<ObjectRef>, Error>,
    act: impl FnOnce(F::Object) -> Result<(), ActError>,
) -> Result<Settled, ActError> {
    let object = operands.interface;
    act(object)?;
    Accepted::<Disconnected>::new(ActVerb::Disconnect, F::object(object))
        .check(connection::<F>(object, None, &read))
        .map(Shown::settled)
}

/// `edges!(Family: Object, Peer => object |object| expr, peer |peer| expr, plugged |peer| expr,
/// pairs |object, peer| expr, admit |mc, object, peer| expr, connection |mc, object| expr,
/// connect |run, object, peer| expr, disconnect |run, object| expr; ...)` writes each family's
/// connect and disconnect onto the marker `Family`, which names its objects by `Object` and
/// connects them to a `Peer`; the reads take the MC backend, the acts the run. The plugged peer is the peer's object when the connect plugs it
/// too; the pair law refuses from the two names alone a pair the family never takes; the
/// admission refuses a pair before any act, the plugs included; the connection is the peer the
/// object reads connected to; the connect and disconnect are the family's acts.
macro_rules! edges {
    ($(
        $family:ident: $object:ty, $peer:ty =>
            object |$named:ident| $object_of:expr,
            peer |$offered:ident| $peer_of:expr,
            plugged |$plugged:ident| $plugged_of:expr,
            pairs |$paired:ident, $paired_peer:ident| $pairs:expr,
            admit |$admit_mc:ident, $admitted:ident, $admitted_peer:ident| $admit:expr,
            connection |$read_mc:ident, $read:ident| $connection:expr,
            connect |$connect_run:ident, $connected:ident, $to:ident| $connect:expr,
            disconnect |$disconnect_run:ident, $disconnected:ident| $disconnect:expr;
    )*) => {$(
        impl $crate::orchestration::mutation::EdgeFamily for $family {
            type Object = $object;
            type Peer = $peer;

            fn object($named: $object) -> ::dpaa2_api::core::model::ObjectRef {
                $object_of
            }

            fn peer($offered: &$peer) -> ::dpaa2_api::core::model::ObjectRef {
                $peer_of
            }

            fn plugged_peer($plugged: &$peer) -> Option<::dpaa2_api::core::model::ObjectRef> {
                $plugged_of
            }

            fn pairs(
                $paired: $object,
                $paired_peer: &$peer,
            ) -> Result<(), ::dpaa2_api::core::error::Error> {
                $pairs
            }
        }

        impl $crate::orchestration::mutation::Connect for $family {
            type Operands = $crate::orchestration::mutation::EdgeConnectOperands<$family>;

            fn object(operands: &Self::Operands) -> ::dpaa2_api::core::model::ObjectRef {
                <$family as $crate::orchestration::mutation::EdgeFamily>::object(
                    operands.interface(),
                )
            }

            fn connect<
                M: ::dpaa2_api::contract::McControl
                    + ::dpaa2_api::contract::WireRead
                    + ::dpaa2_api::contract::WireControl,
                K: ::dpaa2_api::contract::KernelControl,
            >(
                run: &$crate::orchestration::run::Run<M, K>,
                operands: &Self::Operands,
            ) -> Result<$crate::orchestration::mutation::Settled, ::dpaa2_api::contract::ActError>
            {
                $crate::orchestration::mutation::edge::connect(
                    run,
                    operands,
                    |$admitted, $admitted_peer| {
                        let $admit_mc = run.mc();
                        $admit
                    },
                    |$read| {
                        let $read_mc = run.mc();
                        $connection
                    },
                    |$connected, $to| {
                        let $connect_run = run;
                        $connect
                    },
                )
            }
        }

        impl $crate::orchestration::mutation::Disconnect for $family {
            type Operands = $crate::orchestration::mutation::EdgeDisconnectOperands<$family>;

            fn object(operands: &Self::Operands) -> ::dpaa2_api::core::model::ObjectRef {
                <$family as $crate::orchestration::mutation::EdgeFamily>::object(
                    operands.interface,
                )
            }

            fn disconnect<
                M: ::dpaa2_api::contract::McControl
                    + ::dpaa2_api::contract::WireRead
                    + ::dpaa2_api::contract::WireControl,
                K: ::dpaa2_api::contract::KernelControl,
            >(
                run: &$crate::orchestration::run::Run<M, K>,
                operands: &Self::Operands,
            ) -> Result<$crate::orchestration::mutation::Settled, ::dpaa2_api::contract::ActError>
            {
                $crate::orchestration::mutation::edge::disconnect(
                    operands,
                    |$read| {
                        let $read_mc = run.mc();
                        $connection
                    },
                    |$disconnected| {
                        let $disconnect_run = run;
                        $disconnect
                    },
                )
            }
        }
    )*};
}

pub(super) use edges;
