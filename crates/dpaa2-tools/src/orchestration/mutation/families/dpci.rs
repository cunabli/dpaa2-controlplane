//! The communication interface family's object verbs: create, destroy and config of the `dpci`
//! (object-mutations design D1), and connect, which plugs both ends unless told not to, and
//! disconnect (object-mutations task 3.5.1; object-mutations design D3).
//!
//! The wire seam alone carries its verbs. A dpci has one endpoint, so its create labels it and
//! leaves it unplugged for its connect to plug (ADR-0030). A connect of two ends whose priority
//! counts differ is refused before any act: the board takes it, but the effective count cannot
//! be read back (`docs/baseline/dpci.md` unknown 5).

use dpaa2_api::contract::{ActVerb, CreateShape, Primitive, Probe, Readback, WireRead};
use dpaa2_api::core::error::Error;
use dpaa2_api::core::family::Family;
use dpaa2_api::core::model::{Endpoint, ObjectRef};
use dpaa2_api::families::dpci::{DpciPeer, Priorities};
use dpaa2_api::plan::connect::dpci_pair_priorities_agree;

use crate::orchestration::mutation::command::act_on_the_wire;
use crate::orchestration::mutation::edge::edges;
use crate::orchestration::mutation::lifecycle::lifecycle;

lifecycle! {
    /// The communication interface family, `dpci`.
    CommunicationInterfaces: edge Dpci(Priorities) =>
        shape |priorities| CreateShape::Dpci(*priorities);
}

/// One end of a communication interface pair, `dpci.N`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PairEnd(u32);

impl PairEnd {
    /// The communication interface number `ordinal`.
    #[must_use]
    pub const fn new(ordinal: u32) -> Self {
        Self(ordinal)
    }

    /// The object it names.
    fn object(self) -> ObjectRef {
        ObjectRef::new(Family::Dpci, self.0)
    }
}

/// The priority count `object` reads.
fn priorities<M: WireRead + ?Sized>(mc: &M, object: ObjectRef) -> Result<u8, Error> {
    match mc.read(&Probe::DpciAttributes { dpci: object })? {
        Readback::DpciAttributes(attributes) => attributes.num_priorities,
        _ => None,
    }
    .ok_or_else(|| Error::Backend(format!("{object} reads no priority count")))
}

/// Admits the pair `object` and `peer` when both ends read one priority count (DPCI-I1).
fn admits<M: WireRead + ?Sized>(mc: &M, object: PairEnd, peer: PairEnd) -> Result<(), Error> {
    let (object, peer) = (object.object(), peer.object());
    let (priorities, peer_priorities) = (priorities(mc, object)?, priorities(mc, peer)?);
    if dpci_pair_priorities_agree(priorities, peer_priorities) {
        Ok(())
    } else {
        Err(Error::PriorityCountsDiffer {
            object,
            priorities,
            peer,
            peer_priorities,
        })
    }
}

/// The communication interface `object` reads connected to, `None` when it reads none.
fn connection<M: WireRead + ?Sized>(mc: &M, object: PairEnd) -> Result<Option<ObjectRef>, Error> {
    let object = object.object();
    match mc.read(&Probe::DpciPeer { dpci: object })? {
        Readback::DpciPeer(Some(DpciPeer::Connected { id, .. })) => {
            Ok(Some(ObjectRef::new(Family::Dpci, id)))
        }
        Readback::DpciPeer(Some(DpciPeer::NoPeer)) => Ok(None),
        _ => Err(Error::Backend(format!("{object} reads no connection"))),
    }
}

// Both ends are plugged, unless told not to, and connected on the wire seam; an end never
// faces itself.
edges! {
    CommunicationInterfaces: PairEnd, PairEnd =>
        object |object| object.object(),
        peer |peer| peer.object(),
        plugged |peer| Some(peer.object()),
        pairs |object, peer| if object == *peer {
            Err(Error::ConnectedToItself { object: object.object() })
        } else {
            Ok(())
        },
        admit |mc, object, peer| admits(mc, object, *peer),
        connection |mc, object| connection(mc, object),
        connect |run, object, peer| {
            let step = Primitive::Connect {
                ancestor: run.root(),
                a: Endpoint::new(object.object(), None),
                b: Endpoint::new(peer, None),
            };
            act_on_the_wire(run.mc(), ActVerb::Connect, object.object(), Some(peer), &step)
        },
        disconnect |run, object| {
            let step = Primitive::Disconnect {
                ancestor: run.root(),
                endpoint: Endpoint::new(object.object(), None),
            };
            act_on_the_wire(run.mc(), ActVerb::Disconnect, object.object(), None, &step)
        };
}

#[cfg(test)]
mod tests {
    use dpaa2_api::contract::McControl;
    use dpaa2_api::contract::fake::{FakeBackend, FakeWire};
    use dpaa2_api::core::family::Family;
    use dpaa2_api::core::model::DprcId;
    use dpaa2_api::core::types::ConstructName;

    use super::*;

    use crate::orchestration::mutation::command::plug;
    use crate::orchestration::mutation::lifecycle::tests::{
        RUN_ROOT, WireRow, act_of, failed, row, wire_row_tests,
    };
    use crate::orchestration::mutation::{
        Connect, Create, CreateOperands, Disconnect, EdgeConnectOperands, EdgeDisconnectOperands,
        Listing, Verdict, disconnect,
    };
    use crate::orchestration::run::Run;

    impl WireRow for CommunicationInterfaces {
        const FAMILY: Family = Family::Dpci;

        fn operands(
            container: Option<DprcId>,
            label: ConstructName,
            _plug: bool,
        ) -> CreateOperands<Priorities> {
            CreateOperands {
                container,
                label,
                configuration: Priorities::new(2).expect("in range"),
            }
        }
    }

    wire_row_tests!(CommunicationInterfaces);

    /// A root dpci of `priorities`, made by the family's create.
    fn end(fake: &FakeBackend, priorities: u8) -> PairEnd {
        end_on(fake, FakeBackend::DEFAULT_ROOT, priorities)
    }

    /// [`end`] on a board opened at `root`.
    fn end_on(fake: &FakeBackend, root: DprcId, priorities: u8) -> PairEnd {
        let operands = CreateOperands {
            container: None,
            label: ConstructName::from("ipc"),
            configuration: Priorities::new(priorities).expect("in range"),
        };
        let (object, _) = CommunicationInterfaces::create(&Run::new(fake, fake, root), &operands)
            .expect("the create");
        PairEnd::new(object.ordinal())
    }

    /// Two root dpcis of `priorities` and `peer_priorities`.
    fn pair(fake: &FakeBackend, priorities: u8, peer_priorities: u8) -> (PairEnd, PairEnd) {
        (end(fake, priorities), end(fake, peer_priorities))
    }

    fn operands(
        object: PairEnd,
        peer: PairEnd,
        plug: bool,
    ) -> EdgeConnectOperands<CommunicationInterfaces> {
        EdgeConnectOperands::new(object, peer, plug).expect("two ends")
    }

    fn plugged(fake: &FakeBackend, end: PairEnd) -> bool {
        row(fake, end.object()).1.plugged
    }

    fn peer_of(fake: &FakeBackend, end: PairEnd) -> Option<ObjectRef> {
        connection(fake, end).expect("the connection")
    }

    #[test]
    fn a_connect_plugs_both_ends_and_both_read_each_other() {
        let fake = FakeBackend::new();
        let (first, second) = pair(&fake, 2, 2);
        assert!(!plugged(&fake, first) && !plugged(&fake, second));
        CommunicationInterfaces::connect(
            &Run::new(&fake, &fake, FakeBackend::DEFAULT_ROOT),
            &operands(first, second, true),
        )
        .expect("the connect");
        assert!(plugged(&fake, first) && plugged(&fake, second));
        assert_eq!(peer_of(&fake, first), Some(second.object()));
        assert_eq!(peer_of(&fake, second), Some(first.object()));
    }

    #[test]
    fn a_connect_without_the_plug_leaves_both_ends_unplugged() {
        let fake = FakeBackend::new();
        let (first, second) = pair(&fake, 1, 1);
        CommunicationInterfaces::connect(
            &Run::new(&fake, &fake, FakeBackend::DEFAULT_ROOT),
            &operands(first, second, false),
        )
        .expect("the connect");
        assert!(!plugged(&fake, first) && !plugged(&fake, second));
        assert_eq!(peer_of(&fake, first), Some(second.object()));
    }

    // Once both ends read plugged, an assign would not take: the connect stands only if none
    // is sent.
    #[test]
    fn a_connect_of_plugged_ends_sends_no_assign() {
        let fake = FakeBackend::new();
        let (first, second) = pair(&fake, 2, 2);
        let run = Run::new(&fake, &fake, FakeBackend::DEFAULT_ROOT);
        plug(&run, first.object(), true).expect("the first plug");
        plug(&run, second.object(), true).expect("the second plug");
        let fake = fake.with_assign_that_does_not_take();
        CommunicationInterfaces::connect(
            &Run::new(&fake, &fake, FakeBackend::DEFAULT_ROOT),
            &operands(first, second, true),
        )
        .expect("the connect");
        assert_eq!(peer_of(&fake, first), Some(second.object()));
    }

    #[test]
    fn a_connect_of_differing_priority_counts_is_refused_before_any_act() {
        let fake = FakeBackend::new();
        let (first, second) = pair(&fake, 1, 2);
        let error = failed(CommunicationInterfaces::connect(
            &Run::new(&fake, &fake, FakeBackend::DEFAULT_ROOT),
            &operands(first, second, true),
        ));
        assert_eq!(act_of(&error).verb, ActVerb::Connect);
        assert!(matches!(
            error.cause,
            Error::PriorityCountsDiffer {
                object,
                priorities: 1,
                peer,
                peer_priorities: 2,
            } if object == first.object() && peer == second.object()
        ));
        assert!(!plugged(&fake, first) && !plugged(&fake, second));
        assert_eq!(peer_of(&fake, first), None);
        assert_eq!(peer_of(&fake, second), None);
    }

    #[test]
    fn a_connect_to_an_end_no_container_holds_sends_no_connect() {
        let fake = FakeBackend::new();
        let first = end(&fake, 2);
        let absent = PairEnd::new(9);
        failed(CommunicationInterfaces::connect(
            &Run::new(&fake, &fake, FakeBackend::DEFAULT_ROOT),
            &operands(first, absent, true),
        ));
        assert!(!plugged(&fake, first));
        assert_eq!(peer_of(&fake, first), None);
    }

    #[test]
    fn a_disconnect_leaves_both_ends_unconnected() {
        let fake = FakeBackend::new();
        let (first, second) = pair(&fake, 2, 2);
        CommunicationInterfaces::connect(
            &Run::new(&fake, &fake, FakeBackend::DEFAULT_ROOT),
            &operands(first, second, true),
        )
        .expect("the connect");
        let verdict = disconnect::<CommunicationInterfaces, _, _, _>(
            Listing::new(&fake, None, first.object()),
            &Run::new(&fake, &fake, FakeBackend::DEFAULT_ROOT),
            &EdgeDisconnectOperands { interface: first },
        );
        assert!(matches!(verdict, Ok(Verdict::Done { .. })), "{verdict:?}");
        assert_eq!(peer_of(&fake, first), None);
        assert_eq!(peer_of(&fake, second), None);
    }

    #[test]
    fn a_connect_that_does_not_take_fails_naming_the_connect() {
        let fake = FakeBackend::new().with_connect_that_does_not_take();
        let (first, second) = pair(&fake, 2, 2);
        let error = failed(CommunicationInterfaces::connect(
            &Run::new(&fake, &fake, FakeBackend::DEFAULT_ROOT),
            &operands(first, second, false),
        ));
        assert_eq!(act_of(&error).verb, ActVerb::Connect);
        assert!(matches!(
            error.cause,
            Error::ConnectionNotTaken { asked, .. } if asked == second.object()
        ));
        assert_eq!(peer_of(&fake, first), None);
    }

    #[test]
    fn a_refused_wire_connect_names_its_peer() {
        let (first, second) = (PairEnd::new(0).object(), PairEnd::new(1).object());
        let step = Primitive::Connect {
            ancestor: FakeBackend::DEFAULT_ROOT,
            a: Endpoint::new(first, None),
            b: Endpoint::new(second, None),
        };
        let error = failed(act_on_the_wire(
            &FakeWire::refusing(0x6),
            ActVerb::Connect,
            first,
            Some(second),
            &step,
        ));
        assert_eq!(act_of(&error).verb, ActVerb::Connect);
        assert_eq!(act_of(&error).peer, Some(second));
        assert_eq!(act_of(&error).container, Some(FakeBackend::DEFAULT_ROOT));
    }

    #[test]
    fn a_disconnect_that_does_not_take_fails_naming_the_disconnect() {
        let fake = FakeBackend::new().with_disconnect_that_does_not_take();
        let (first, second) = pair(&fake, 2, 2);
        CommunicationInterfaces::connect(
            &Run::new(&fake, &fake, FakeBackend::DEFAULT_ROOT),
            &operands(first, second, false),
        )
        .expect("the connect");
        let error = failed(CommunicationInterfaces::disconnect(
            &Run::new(&fake, &fake, FakeBackend::DEFAULT_ROOT),
            &EdgeDisconnectOperands { interface: first },
        ));
        assert_eq!(act_of(&error).verb, ActVerb::Disconnect);
        assert!(matches!(
            error.cause,
            Error::StillConnected { peer, .. } if peer == second.object()
        ));
    }

    #[test]
    fn the_other_end_is_never_the_end_itself() {
        let end = PairEnd::new(0);
        let refused = EdgeConnectOperands::<CommunicationInterfaces>::new(end, end, true);
        assert!(matches!(
            refused,
            Err(Error::ConnectedToItself { object }) if object == end.object()
        ));
        assert!(
            EdgeConnectOperands::<CommunicationInterfaces>::new(end, PairEnd::new(1), true).is_ok()
        );
    }

    #[test]
    fn a_connect_and_a_disconnect_on_another_root_are_issued_there() {
        let fake = FakeBackend::new().with_root(RUN_ROOT);
        let (first, second) = (end_on(&fake, RUN_ROOT, 2), end_on(&fake, RUN_ROOT, 2));
        CommunicationInterfaces::connect(
            &Run::new(&fake, &fake, RUN_ROOT),
            &operands(first, second, true),
        )
        .expect("the connect");
        let listed = fake.observe_objects(Some(RUN_ROOT)).expect("the listing");
        for end in [first, second] {
            assert!(
                listed
                    .iter()
                    .any(|row| row.object == end.object() && row.plugged)
            );
        }
        assert_eq!(peer_of(&fake, first), Some(second.object()));
        CommunicationInterfaces::disconnect(
            &Run::new(&fake, &fake, RUN_ROOT),
            &EdgeDisconnectOperands { interface: first },
        )
        .expect("the disconnect");
        assert_eq!(peer_of(&fake, first), None);
        assert_eq!(peer_of(&fake, second), None);
    }
}
