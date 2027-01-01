//! `dpaa2ctl object dpci`: the communication interfaces of the board (nested-cli task 5.1;
//! nested-cli task 5.8), and the verbs that create, destroy and label them
//! (object-mutations task 3.5), and connect and disconnect them (object-mutations task 3.5.1).

use std::path::Path;

use dpaa2_api::contract::{KernelControl, McControl, Probe, Readback, WireRead};
use dpaa2_api::core::family::Family;
use dpaa2_api::core::model::{DprcId, ObjectRef};
use dpaa2_api::core::types::ConstructName;
use dpaa2_api::families::dpci::{DpciPeer, Priorities};
use dpaa2_api::families::dpni::LinkState;
use dpaa2_tools::orchestration::mutation::families::dpci::{
    CommunicationInterfaces, OtherEnd, PairEnd,
};
use dpaa2_tools::orchestration::mutation::{CreateOperands, EdgeConnectOperands, plug_by_default};

use super::super::identity::{self, Identity};
use super::super::verbs::{
    self, Checked, Connect, Create, CrossChecked, List, ListArguments, ObjectList, ReadBack, Show,
    edge_disconnect, lifecycle_verbs, object_arguments, ranged,
};
use crate::error::report::Failure;
use crate::help;
use crate::report::cell::{Connection, Label, Link, Maybe};

/// The family this module reads.
pub(crate) const FAMILY: Family = Family::Dpci;

/// The verbs of the family.
pub(crate) struct Objects;

impl List for Objects {
    type Arguments = ListArguments;
    type Report = ObjectList;

    fn list<M: McControl>(mc: &M, arguments: &ListArguments) -> Result<ObjectList, Failure> {
        Ok(ObjectList::read(mc, FAMILY, arguments)?)
    }
}

object_arguments!();

crate::report::report! {
    /// One communication interface: where it is held, its label, whether it is plugged, its
    /// priorities, its peer with the peer's priorities, and its link; `unknown` where the board
    /// reports none, `-` where nothing applies.
    #[derive(PartialEq)]
    show CommunicationInterface("dpci", 1) {
        #[serde(flatten)]
        id: Identity,
        container: String,
        label: Maybe<Label>,
        plugged: bool,
        num_priorities: Option<u8>,
        connection: Option<Connection>,
        peer: Option<Maybe<String>>,
        peer_num_priorities: Option<Maybe<u8>>,
        link: Option<Link>,
    }
}

impl Show for Objects {
    type Arguments = ObjectArguments;
    type Report = CommunicationInterface;

    fn show<M: McControl + WireRead, K: KernelControl>(
        mc: &M,
        _kernel: &K,
        arguments: &ObjectArguments,
        root: &str,
        _config: &Path,
    ) -> Result<CommunicationInterface, Failure> {
        CommunicationInterface::read(mc, arguments.object, root)
    }
}

impl ReadBack for Objects {
    const FAMILY: Family = FAMILY;
    type Report = CommunicationInterface;

    fn read_back<M: McControl + WireRead, K: KernelControl>(
        mc: &M,
        _kernel: &K,
        object: Identity,
        root: &str,
        _config: &Path,
    ) -> Result<Option<CommunicationInterface>, Failure> {
        CommunicationInterface::read(mc, object, root).map(Some)
    }
}

/// The catalogue path of `create`, which holds why a priority count is refused.
const CREATE_PATH: &str = "object dpci create";

// The arguments of `create`: the label of the communication interface, where it goes, and its
// priority count. It is created unplugged, for its connect to plug (ADR-0030).
#[derive(clap::Args, Debug)]
pub(crate) struct CreateArguments {
    #[arg(long)]
    label: ConstructName,
    #[arg(long, value_name = "CONTAINER", value_parser = identity::of(Family::Dprc))]
    container: Option<Identity>,
    #[arg(long, value_parser = ranged(CREATE_PATH, "num-priorities", |number| Priorities::new(u8::try_from(number).unwrap_or(u8::MAX)), u16::from(Priorities::MAX)))]
    num_priorities: Priorities,
}

impl Create for Objects {
    type Arguments = CreateArguments;
    type Library = CommunicationInterfaces;

    fn operands(arguments: &CreateArguments) -> Result<CreateOperands<Priorities>, Failure> {
        Ok(CreateOperands {
            container: arguments
                .container
                .map(|container| DprcId::new(container.object.ordinal())),
            label: arguments.label.clone(),
            configuration: arguments.num_priorities,
        })
    }
}

lifecycle_verbs!(CommunicationInterfaces);

/// The catalogue path of `connect`, which holds why one interface named twice is refused.
const CONNECT_PATH: &str = "object dpci connect";

// The arguments of `connect`: the communication interface, the one it faces, and whether both
// are plugged first.
#[derive(clap::Args, Debug)]
pub(crate) struct ConnectArguments {
    #[arg(value_name = "OBJECT", value_parser = identity::of(FAMILY))]
    object: Identity,
    #[arg(value_name = "OTHER", value_parser = identity::of(FAMILY))]
    other: Identity,
    #[arg(long, action = clap::ArgAction::Set, default_value_t = plug_by_default(None))]
    plug: bool,
}

impl ConnectArguments {
    /// The interface to connect, and the other end, `None` when both name the same interface.
    fn ends(&self) -> (PairEnd, Option<OtherEnd>) {
        let interface = PairEnd::new(self.object.object.ordinal());
        let other = PairEnd::new(self.other.object.ordinal());
        (interface, OtherEnd::new(interface, other))
    }
}

impl CrossChecked for ConnectArguments {
    fn check(&self) -> Result<(), String> {
        self.ends().1.map(drop).ok_or_else(|| {
            let slots = [("object", self.object.to_string())];
            help::invalid(CONNECT_PATH, None, "same", &slots)
        })
    }
}

impl Connect for Objects {
    type Arguments = Checked<ConnectArguments>;
    type Library = CommunicationInterfaces;

    fn operands(
        arguments: &Checked<ConnectArguments>,
    ) -> Result<EdgeConnectOperands<CommunicationInterfaces>, Failure> {
        let Checked(arguments) = arguments;
        let (interface, peer) = arguments.ends();
        Ok(EdgeConnectOperands {
            interface,
            peer: peer.expect("the cross-check refuses one interface named twice"),
            plug: arguments.plug,
        })
    }
}

edge_disconnect!(CommunicationInterfaces, |ordinal| { PairEnd::new(ordinal) });

impl CommunicationInterface {
    /// The communication interface `id`, read from `mc` under the root container `root`.
    ///
    /// # Errors
    /// Propagates a backend read error, and refuses an object no container holds.
    pub(crate) fn read<M: McControl + WireRead>(
        mc: &M,
        id: Identity,
        root: &str,
    ) -> Result<Self, Failure> {
        let dpci = id.object;
        let (holder, row) = verbs::held(mc, id, root)?;
        let Readback::DpciAttributes(attributes) =
            verbs::read(mc, &Probe::DpciAttributes { dpci })?
        else {
            return Err(verbs::another_probe());
        };
        let Readback::DpciPeer(peer) = verbs::read(mc, &Probe::DpciPeer { dpci })? else {
            return Err(verbs::another_probe());
        };
        let Readback::DpciLinkState(up) = verbs::read(mc, &Probe::DpciLinkState { dpci })? else {
            return Err(verbs::another_probe());
        };
        let (connection, peer, peer_num_priorities) = match peer {
            Some(DpciPeer::Connected { id, num_priorities }) => (
                Some(Connection::Connected),
                Some(Maybe(Some(ObjectRef::new(FAMILY, id).to_string()))),
                num_priorities.map(|count| Maybe(Some(count))),
            ),
            Some(DpciPeer::NoPeer) => (
                Some(Connection::Disconnected),
                Some(Maybe(None)),
                Some(Maybe(None)),
            ),
            None => (None, None, None),
        };
        let label = row.label.as_str();
        Ok(Self {
            id,
            container: verbs::container_text(holder, root),
            label: Maybe((!label.is_empty()).then(|| Label(label.into()))),
            plugged: row.plugged,
            num_priorities: attributes.num_priorities,
            connection,
            peer,
            peer_num_priorities,
            link: up.map(|up| Link(if up { LinkState::Up } else { LinkState::Down })),
        })
    }
}
