//! `dpaa2ctl object dpdmai`: the DMA interfaces of the board (nested-cli task 5.1;
//! nested-cli task 5.8), and the verbs that create, destroy and label them
//! (object-mutations task 3.5).

use std::path::Path;

use dpaa2_api::contract::{KernelControl, McControl, Probe, Readback, WireRead};
use dpaa2_api::core::family::Family;
use dpaa2_api::core::model::DprcId;
use dpaa2_api::core::types::ConstructName;
use dpaa2_api::families::dpdmai::{DpdmaiCfg, NumQueues, Priority};
use dpaa2_tools::orchestration::mutation::families::dpdmai::DmaInterfaces;
use dpaa2_tools::orchestration::mutation::{LeafCreateOperands, plug_by_default};
use dpaa2_tools::orchestration::run::Run;

use super::super::identity::{self, Identity};
use super::super::verbs::{
    self, Checked, Create, CrossChecked, List, ListArguments, ObjectList, ReadBack, Show,
    lifecycle_verbs, object_arguments, ranged,
};
use crate::error::report::Failure;
use crate::help;
use crate::report::cell::{Label, Maybe, Priorities};

/// The family this module reads.
pub(crate) const FAMILY: Family = Family::Dpdmai;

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
    /// One DMA interface: where it is held, its label, whether it is plugged, its priorities and
    /// queues, and its options as the raw value in hex, `unknown` where the board reports none,
    /// then its two queue priorities, which no backend reads back, so they are always `unknown`.
    #[derive(PartialEq)]
    show MemoryAccessInterface("dpdmai", 1) {
        #[serde(flatten)]
        id: Identity,
        container: String,
        label: Maybe<Label>,
        plugged: bool,
        num_priorities: Option<u8>,
        num_queues: Option<u8>,
        options: Option<String>,
        priorities: Option<Priorities>,
    }
}

impl Show for Objects {
    type Arguments = ObjectArguments;
    type Report = MemoryAccessInterface;

    fn show<M: McControl + WireRead, K: KernelControl>(
        run: &Run<M, K>,
        arguments: &ObjectArguments,
        root: &str,
        _config: &Path,
    ) -> Result<MemoryAccessInterface, Failure> {
        let mc = run.mc();
        MemoryAccessInterface::read(mc, arguments.object, root)
    }
}

impl ReadBack for Objects {
    const FAMILY: Family = FAMILY;
    type Report = MemoryAccessInterface;

    fn read_back<M: McControl + WireRead, K: KernelControl>(
        run: &Run<M, K>,
        object: Identity,
        root: &str,
        _config: &Path,
    ) -> Result<Option<MemoryAccessInterface>, Failure> {
        let mc = run.mc();
        MemoryAccessInterface::read(mc, object, root).map(Some)
    }
}

/// The catalogue path of `create`, which holds why a create value is refused.
const CREATE_PATH: &str = "object dpdmai create";

// The arguments of `create`: the label of the DMA interface, where it goes, its queues and their
// two priorities, and whether it is plugged, which it is unless told not to (ADR-0030).
#[derive(clap::Args, Debug)]
pub(crate) struct CreateArguments {
    #[arg(long)]
    label: ConstructName,
    #[arg(long, value_name = "CONTAINER", value_parser = identity::of(Family::Dprc))]
    container: Option<Identity>,
    #[arg(long, value_parser = ranged(CREATE_PATH, "num-queues", |number| NumQueues::new(u8::try_from(number).unwrap_or(u8::MAX)), u16::from(NumQueues::MAX)))]
    num_queues: NumQueues,
    #[arg(
        long,
        value_name = "LIST",
        required = true,
        action = clap::ArgAction::Set,
        value_delimiter = ',',
        value_parser = ranged(CREATE_PATH, "priorities", |number| Priority::new(u8::try_from(number).unwrap_or(u8::MAX)), u16::from(Priority::MAX))
    )]
    priorities: Vec<Priority>,
    #[arg(long, action = clap::ArgAction::Set, default_value_t = plug_by_default(None))]
    plug: bool,
}

impl CrossChecked for CreateArguments {
    fn check(&self) -> Result<(), String> {
        if self.priorities.len() == 2 {
            return Ok(());
        }
        let slots = [("given", self.priorities.len().to_string())];
        Err(help::invalid(CREATE_PATH, None, "count", &slots))
    }
}

impl Create for Objects {
    type Arguments = Checked<CreateArguments>;
    type Library = DmaInterfaces;

    fn operands(
        arguments: &Checked<CreateArguments>,
    ) -> Result<LeafCreateOperands<DpdmaiCfg>, Failure> {
        let Checked(arguments) = arguments;
        let priorities: [Priority; 2] = arguments.priorities[..]
            .try_into()
            .expect("the check admits two priorities");
        Ok(LeafCreateOperands {
            container: arguments
                .container
                .map(|container| DprcId::new(container.object.ordinal())),
            label: arguments.label.clone(),
            configuration: DpdmaiCfg {
                priorities,
                num_queues: arguments.num_queues,
            },
            plug: arguments.plug,
        })
    }
}

lifecycle_verbs!(DmaInterfaces);

impl MemoryAccessInterface {
    /// The DMA interface `id`, read from `mc` under the root container `root`.
    ///
    /// # Errors
    /// Propagates a backend read error, and refuses an object no container holds.
    pub(crate) fn read<M: McControl + WireRead>(
        mc: &M,
        id: Identity,
        root: &str,
    ) -> Result<Self, Failure> {
        let (holder, row) = verbs::held(mc, id, root)?;
        let Readback::DpdmaiAttributes(attributes) =
            verbs::read(mc, &Probe::DpdmaiAttributes { dpdmai: id.object })?
        else {
            return Err(verbs::another_probe());
        };
        let label = row.label.as_str();
        Ok(Self {
            id,
            container: verbs::container_text(holder, root),
            label: Maybe((!label.is_empty()).then(|| Label(label.into()))),
            plugged: row.plugged,
            num_priorities: attributes.num_priorities,
            num_queues: attributes.num_queues,
            options: attributes.options.map(|options| format!("{options:#x}")),
            priorities: None,
        })
    }
}
