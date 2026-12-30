//! `dpaa2ctl object dpseci`: the crypto interfaces of the board (nested-cli task 5.1;
//! nested-cli task 5.5).

use std::path::Path;

use dpaa2_api::contract::{DpseciPortalReadout, KernelControl, McControl, WireRead};
use dpaa2_api::core::family::Family;
use dpaa2_api::core::model::DprcId;

use super::super::identity::{self, Identity};
use super::super::verbs::{self, List, ListArguments, ObjectList, ReadBack, Show};
use crate::error::mapping::BOARD_NOT_ACCESSIBLE;
use crate::error::refusal::BoardNotAccessible;
use crate::error::report::{ErrorReport, Failure, Reason};
use crate::report::cell::{ApiVersion, Label, Maybe, ObjectOptions, Priorities};

/// The family this module reads.
pub(crate) const FAMILY: Family = Family::Dpseci;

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
    /// One crypto interface: where it is held, its label, whether it is plugged, its queues and
    /// what the read through its container's device gives; `unknown` where restool reports no
    /// queue count, `-` where nothing applies.
    #[derive(PartialEq)]
    show CryptoInterface("dpseci", 1) {
        #[serde(flatten)]
        id: Identity,
        container: String,
        label: Maybe<Label>,
        plugged: bool,
        num_tx_queues: Option<u8>,
        num_rx_queues: Option<u8>,
        tx_priorities: Priorities,
        options: ObjectOptions,
        api_version: ApiVersion,
    }
}

impl Show for Objects {
    type Arguments = ShowArguments;
    type Report = CryptoInterface;

    fn show<M: McControl, K: KernelControl>(
        mc: &M,
        _kernel: &K,
        arguments: &ShowArguments,
        root: &str,
        _config: &Path,
    ) -> Result<CryptoInterface, Failure> {
        CryptoInterface::read(mc, arguments.object, root)
    }
}

impl ReadBack for Objects {
    const FAMILY: Family = FAMILY;
    type Report = CryptoInterface;

    fn read_back<M: McControl + WireRead, K: KernelControl>(
        mc: &M,
        _kernel: &K,
        object: Identity,
        root: &str,
        _config: &Path,
    ) -> Result<Option<CryptoInterface>, Failure> {
        CryptoInterface::read(mc, object, root).map(Some)
    }
}

impl CryptoInterface {
    /// The crypto interface `id`, read from `mc` under the root container `root`.
    ///
    /// # Errors
    /// Propagates a backend read error, and refuses an object no container holds.
    pub(crate) fn read<M: McControl>(mc: &M, id: Identity, root: &str) -> Result<Self, Failure> {
        let (holder, row) = verbs::held(mc, id, root)?;
        let detail = mc.observe_dpseci(holder.unwrap_or(DprcId::ROOT), id.object)?;
        let (options, api_version) = match detail.portal {
            DpseciPortalReadout::Observed {
                options,
                api_major,
                api_minor,
            } => (
                ObjectOptions::dpseci(&options),
                ApiVersion {
                    major: api_major,
                    minor: api_minor,
                },
            ),
            DpseciPortalReadout::Unobservable { reason } => {
                let refused = BoardNotAccessible {
                    object: id.object.to_string(),
                    reason,
                };
                let reason = Reason::of(BOARD_NOT_ACCESSIBLE, &refused);
                return Err(Failure::refused(ErrorReport::from(reason)));
            }
        };
        let label = row.label.as_str();
        Ok(Self {
            id,
            container: verbs::container_text(holder, root),
            label: Maybe((!label.is_empty()).then(|| Label(label.into()))),
            plugged: row.plugged,
            num_tx_queues: detail.num_tx_queues,
            num_rx_queues: detail.num_rx_queues,
            tx_priorities: Priorities(detail.tx_priorities),
            options,
            api_version,
        })
    }
}
