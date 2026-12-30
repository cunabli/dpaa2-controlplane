//! `dpaa2ctl object dpdmai`: the DMA interfaces of the board (nested-cli task 5.1;
//! nested-cli task 5.8).

use std::path::Path;

use dpaa2_api::contract::{KernelControl, McControl, Probe, Readback, WireRead};
use dpaa2_api::core::family::Family;

use super::super::identity::{self, Identity};
use super::super::verbs::{self, List, ListArguments, ObjectList, ReadBack, Show};
use crate::error::report::Failure;
use crate::report::cell::{Label, Maybe};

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

#[derive(clap::Args, Debug)]
pub(crate) struct ShowArguments {
    #[arg(value_name = "OBJECT", value_parser = identity::of(FAMILY))]
    object: Identity,
}

crate::report::report! {
    /// One DMA interface: where it is held, its label, whether it is plugged, its priorities and
    /// queues, and its options as the raw value in hex; `unknown` where the board reports none.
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
    }
}

impl Show for Objects {
    type Arguments = ShowArguments;
    type Report = MemoryAccessInterface;

    fn show<M: McControl + WireRead, K: KernelControl>(
        mc: &M,
        _kernel: &K,
        arguments: &ShowArguments,
        root: &str,
        _config: &Path,
    ) -> Result<MemoryAccessInterface, Failure> {
        MemoryAccessInterface::read(mc, arguments.object, root)
    }
}

impl ReadBack for Objects {
    const FAMILY: Family = FAMILY;
    type Report = MemoryAccessInterface;

    fn read_back<M: McControl + WireRead, K: KernelControl>(
        mc: &M,
        _kernel: &K,
        object: Identity,
        root: &str,
        _config: &Path,
    ) -> Result<Option<MemoryAccessInterface>, Failure> {
        MemoryAccessInterface::read(mc, object, root).map(Some)
    }
}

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
        })
    }
}
