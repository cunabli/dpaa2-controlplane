//! `dpaa2ctl object dpseci`: the crypto interfaces of the board (nested-cli task 5.1;
//! nested-cli task 5.5), and the verbs that create, destroy and label them
//! (object-mutations task 3.2).

use std::path::Path;

use clap::builder::PossibleValuesParser;
use dpaa2_api::contract::{DpseciPortalReadout, KernelControl, McControl, WireRead};
use dpaa2_api::core::error::Error;
use dpaa2_api::core::family::Family;
use dpaa2_api::core::model::DprcId;
use dpaa2_api::core::types::ConstructName;
use dpaa2_api::families::dpseci::{DpseciCfg, OptionMask};
use dpaa2_tools::orchestration::mutation::families::dpseci::{
    CryptoInterfaces, Priority, QueueCount,
};
use dpaa2_tools::orchestration::mutation::{LeafCreateOperands, plug_by_default};
use dpaa2_tools::orchestration::run::Run;

use super::super::identity::{self, Identity};
use super::super::options::{OptionWords, mask};
use super::super::verbs::{
    self, Checked, Create, CrossChecked, List, ListArguments, ObjectList, ReadBack, Show,
    lifecycle_verbs, object_arguments, ranged,
};
use crate::error::mapping::BOARD_NOT_ACCESSIBLE;
use crate::error::refusal::BoardNotAccessible;
use crate::error::report::{ErrorReport, Failure, Reason};
use crate::help;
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

object_arguments!();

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
    type Arguments = ObjectArguments;
    type Report = CryptoInterface;

    fn show<M: McControl, K: KernelControl>(
        run: &Run<M, K>,
        arguments: &ObjectArguments,
        root: &str,
        _config: &Path,
    ) -> Result<CryptoInterface, Failure> {
        CryptoInterface::read(run, arguments.object, root)
    }
}

impl ReadBack for Objects {
    const FAMILY: Family = FAMILY;
    type Report = CryptoInterface;

    fn read_back<M: McControl + WireRead, K: KernelControl>(
        run: &Run<M, K>,
        object: Identity,
        root: &str,
        _config: &Path,
    ) -> Result<Option<CryptoInterface>, Failure> {
        CryptoInterface::read(run, object, root).map(Some)
    }
}

/// The catalogue path of `create`, which holds why a create value is refused.
const CREATE_PATH: &str = "object dpseci create";

// The arguments of `create`: the label of the crypto interface, where it goes, its queues with
// one priority each, its options, and whether to plug it (ADR-0030).
#[derive(clap::Args, Debug)]
pub(crate) struct CreateArguments {
    #[arg(long)]
    label: ConstructName,
    #[arg(long, value_name = "CONTAINER", value_parser = identity::of(Family::Dprc))]
    container: Option<Identity>,
    #[arg(
        long,
        value_parser = ranged(CREATE_PATH, "num-queues", QueueCount::new, QueueCount::HI)
    )]
    num_queues: QueueCount,
    #[arg(
        long,
        value_name = "LIST",
        required = true,
        action = clap::ArgAction::Set,
        value_delimiter = ',',
        value_parser = ranged(CREATE_PATH, "tx-priorities", Priority::new, Priority::HI)
    )]
    tx_priorities: Vec<Priority>,
    #[arg(
        long,
        value_name = "LIST",
        action = clap::ArgAction::Set,
        hide_possible_values = true,
        value_delimiter = ',',
        value_parser = PossibleValuesParser::new(OptionMask::words().iter().map(String::as_str))
    )]
    options: Vec<String>,
    #[arg(long, action = clap::ArgAction::Set, default_value_t = plug_by_default(None))]
    plug: bool,
}

impl CrossChecked for CreateArguments {
    fn check(&self) -> Result<(), String> {
        if self.tx_priorities.len() == self.num_queues.get() {
            return Ok(());
        }
        let slots = [
            ("queues", self.num_queues.get().to_string()),
            ("given", self.tx_priorities.len().to_string()),
        ];
        Err(help::invalid(CREATE_PATH, None, "count", &slots))
    }
}

impl Create for Objects {
    type Arguments = Checked<CreateArguments>;
    type Library = CryptoInterfaces;

    fn operands(
        arguments: &Checked<CreateArguments>,
    ) -> Result<LeafCreateOperands<DpseciCfg>, Failure> {
        let Checked(arguments) = arguments;
        let configuration = DpseciCfg::new(
            mask::<OptionMask>(&arguments.options),
            arguments.num_queues.get(),
            arguments
                .tx_priorities
                .iter()
                .map(|priority| priority.get())
                .collect(),
        )
        .map_err(Error::from)?;
        Ok(LeafCreateOperands {
            container: arguments
                .container
                .map(|container| DprcId::new(container.object.ordinal())),
            label: arguments.label.clone(),
            configuration,
            plug: arguments.plug,
        })
    }
}

lifecycle_verbs!(CryptoInterfaces);

impl CryptoInterface {
    /// The crypto interface `id`, read on the run `run` under the root container `root`.
    ///
    /// # Errors
    /// Propagates a backend read error, and refuses an object no container holds.
    pub(crate) fn read<M: McControl, K>(
        run: &Run<M, K>,
        id: Identity,
        root: &str,
    ) -> Result<Self, Failure> {
        let mc = run.mc();
        let (holder, row) = verbs::held(mc, id, root)?;
        let detail = mc.observe_dpseci(holder.unwrap_or(run.root()), id.object)?;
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
