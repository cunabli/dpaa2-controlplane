//! `dpaa2ctl object dpseci`: the crypto interfaces of the board (nested-cli task 5.1;
//! nested-cli task 5.5), and the verbs that create, destroy and label them
//! (object-mutations task 3.2).

use std::path::Path;
use std::sync::LazyLock;

use clap::builder::PossibleValuesParser;
use dpaa2_api::contract::{DpseciPortalReadout, KernelControl, McControl, WireRead};
use dpaa2_api::core::error::Error;
use dpaa2_api::core::family::Family;
use dpaa2_api::core::model::DprcId;
use dpaa2_api::core::types::ConstructName;
use dpaa2_api::families::dpseci::{DpseciCfg, DpseciOpt, OptionMask, Refusal};
use dpaa2_tools::orchestration::mutation::families::dpseci::{
    ConfigOperands, CreateOperands, CryptoInterfaces, DestroyOperands,
};

use super::super::identity::{self, Identity};
use super::super::verbs::{
    self, Checked, Config, Create, CrossChecked, Destroy, List, ListArguments, ObjectList,
    ReadBack, Show, object_arguments, ranged,
};
use crate::error::mapping::BOARD_NOT_ACCESSIBLE;
use crate::error::refusal::BoardNotAccessible;
use crate::error::report::{ErrorReport, Failure, Reason};
use crate::help;
use crate::report::cell::{ApiVersion, Label, Maybe, ObjectOptions, Priorities, snake_case};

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
        mc: &M,
        _kernel: &K,
        arguments: &ObjectArguments,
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

/// The catalogue path of `create`, which holds why a create value is refused.
const CREATE_PATH: &str = "object dpseci create";

/// Each word `--options` accepts, as the report prints it.
static OPTION_WORDS: LazyLock<Vec<String>> = LazyLock::new(|| {
    DpseciOpt::MC_VOCABULARY
        .into_iter()
        .map(|flag| snake_case(flag.name()))
        .collect()
});

/// The mask of the accepted `words`.
fn option_mask(words: &[String]) -> OptionMask {
    DpseciOpt::MC_VOCABULARY
        .into_iter()
        .filter(|flag| words.contains(&snake_case(flag.name())))
        .fold(OptionMask::empty(), OptionMask::with_flag)
}

/// The queue count `number` names.
///
/// # Errors
/// Refuses a count outside the library's range.
fn queue_count(number: u16) -> Result<usize, Error> {
    let count = usize::from(number);
    if (1..=DpseciCfg::MAX_QUEUE_NUM).contains(&count) {
        Ok(count)
    } else {
        Err(Refusal::QueueCountOutOfRange.into())
    }
}

/// The priority `number` names.
///
/// # Errors
/// Refuses a priority outside the library's range.
fn priority(number: u16) -> Result<u8, Error> {
    match u8::try_from(number) {
        Ok(level) if (DpseciCfg::MIN_PRIORITY..=DpseciCfg::MAX_PRIORITY).contains(&level) => {
            Ok(level)
        }
        _ => Err(Refusal::PriorityOutOfRange.into()),
    }
}

// The arguments of `create`: the label of the crypto interface, where it goes, its queues with
// one priority each, and its options.
#[derive(clap::Args, Debug)]
pub(crate) struct CreateArguments {
    #[arg(long)]
    label: ConstructName,
    #[arg(long, value_name = "CONTAINER", value_parser = identity::of(Family::Dprc))]
    container: Option<Identity>,
    #[arg(
        long,
        value_parser = ranged(
            CREATE_PATH,
            "num-queues",
            queue_count,
            u16::try_from(DpseciCfg::MAX_QUEUE_NUM).unwrap_or(u16::MAX)
        )
    )]
    num_queues: usize,
    #[arg(
        long,
        value_name = "LIST",
        required = true,
        action = clap::ArgAction::Set,
        value_delimiter = ',',
        value_parser = ranged(CREATE_PATH, "tx-priorities", priority, u16::from(DpseciCfg::MAX_PRIORITY))
    )]
    tx_priorities: Vec<u8>,
    #[arg(
        long,
        value_name = "LIST",
        action = clap::ArgAction::Set,
        hide_possible_values = true,
        value_delimiter = ',',
        value_parser = PossibleValuesParser::new(OPTION_WORDS.iter().map(String::as_str))
    )]
    options: Vec<String>,
}

impl CrossChecked for CreateArguments {
    fn check(&self) -> Result<(), String> {
        if self.tx_priorities.len() == self.num_queues {
            return Ok(());
        }
        let slots = [
            ("queues", self.num_queues.to_string()),
            ("given", self.tx_priorities.len().to_string()),
        ];
        Err(help::invalid(CREATE_PATH, None, "count", &slots))
    }
}

impl Create for Objects {
    type Arguments = Checked<CreateArguments>;
    type Library = CryptoInterfaces;

    fn operands(arguments: &Checked<CreateArguments>) -> Result<CreateOperands, Failure> {
        let Checked(arguments) = arguments;
        let configuration = DpseciCfg::new(
            option_mask(&arguments.options),
            arguments.num_queues,
            arguments.tx_priorities.clone(),
        )
        .map_err(Error::from)?;
        Ok(CreateOperands {
            container: arguments
                .container
                .map(|container| DprcId::new(container.object.ordinal())),
            label: arguments.label.clone(),
            configuration,
        })
    }
}

impl Destroy for Objects {
    type Arguments = ObjectArguments;
    type Library = CryptoInterfaces;

    fn operands(arguments: &ObjectArguments) -> Result<DestroyOperands, Failure> {
        Ok(DestroyOperands {
            object: arguments.object.object,
        })
    }
}

// The arguments of `config`: the crypto interface and its label, the only attribute it sets.
#[derive(clap::Args, Debug)]
pub(crate) struct ConfigArguments {
    #[arg(value_name = "OBJECT", value_parser = identity::of(FAMILY))]
    object: Identity,
    #[arg(long)]
    label: ConstructName,
}

impl Config for Objects {
    type Arguments = ConfigArguments;
    type Library = CryptoInterfaces;

    fn operands(arguments: &ConfigArguments) -> Result<ConfigOperands, Failure> {
        Ok(ConfigOperands {
            object: arguments.object.object,
            label: arguments.label.clone(),
        })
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

#[cfg(test)]
mod tests {
    use super::{OPTION_WORDS, option_mask};
    use crate::report::Value;
    use crate::report::cell::ObjectOptions;

    // Each word `--options` accepts names one option, which the report prints as that word.
    #[test]
    fn every_accepted_option_word_prints_back_as_itself() {
        for word in OPTION_WORDS.iter() {
            let mask = option_mask(std::slice::from_ref(word));
            assert_eq!(ObjectOptions::dpseci(&mask).cell(), *word);
        }
    }
}
