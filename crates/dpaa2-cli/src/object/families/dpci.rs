//! `dpaa2ctl object dpci`: the communication interfaces of the board (nested-cli task 5.1;
//! nested-cli task 5.8).

use std::path::Path;

use dpaa2_api::contract::{KernelControl, McControl, Probe, Readback, WireRead};
use dpaa2_api::core::family::Family;
use dpaa2_api::core::model::ObjectRef;
use dpaa2_api::families::dpci::DpciPeer;
use dpaa2_api::families::dpni::LinkState;

use super::super::identity::{self, Identity};
use super::super::verbs::{self, List, ListArguments, ObjectList, ReadBack, Show};
use crate::error::report::Failure;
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

#[derive(clap::Args, Debug)]
pub(crate) struct ShowArguments {
    #[arg(value_name = "OBJECT", value_parser = identity::of(FAMILY))]
    object: Identity,
}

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
    type Arguments = ShowArguments;
    type Report = CommunicationInterface;

    fn show<M: McControl + WireRead, K: KernelControl>(
        mc: &M,
        _kernel: &K,
        arguments: &ShowArguments,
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
