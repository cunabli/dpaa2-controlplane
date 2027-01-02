//! `dpaa2ctl object dpdbg`: the debug objects of the board (nested-cli task 5.1), and the verbs
//! that show, create, destroy and label them (object-mutations task 3.5).

use std::path::Path;

use dpaa2_api::contract::{KernelControl, McControl, WireRead};
use dpaa2_api::core::family::Family;
use dpaa2_api::core::types::ConstructName;
use dpaa2_tools::orchestration::mutation::families::dpdbg::DebugObjects;
use dpaa2_tools::orchestration::mutation::{LeafCreateOperands, plug_by_default};
use dpaa2_tools::orchestration::run::Run;

use super::super::identity::Identity;
use super::super::verbs::{
    self, Create, List, ListArguments, ObjectList, ReadBack, Show, lifecycle_verbs,
    object_arguments,
};
use crate::error::report::Failure;
use crate::report::cell::{Label, Maybe};

/// The family this module reads.
pub(crate) const FAMILY: Family = Family::Dpdbg;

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
    /// One debug object: where it is held, its label and whether it is plugged, as its
    /// container lists it; no backend reads its attributes.
    #[derive(PartialEq)]
    show DebugObject("dpdbg", 1) {
        #[serde(flatten)]
        id: Identity,
        container: String,
        label: Maybe<Label>,
        plugged: bool,
    }
}

impl Show for Objects {
    type Arguments = ObjectArguments;
    type Report = DebugObject;

    fn show<M: McControl + WireRead, K: KernelControl>(
        run: &Run<M, K>,
        arguments: &ObjectArguments,
        root: &str,
        _config: &Path,
    ) -> Result<DebugObject, Failure> {
        let mc = run.mc();
        DebugObject::read(mc, arguments.object, root)
    }
}

impl ReadBack for Objects {
    const FAMILY: Family = FAMILY;
    type Report = DebugObject;

    fn read_back<M: McControl + WireRead, K: KernelControl>(
        run: &Run<M, K>,
        object: Identity,
        root: &str,
        _config: &Path,
    ) -> Result<Option<DebugObject>, Failure> {
        let mc = run.mc();
        DebugObject::read(mc, object, root).map(Some)
    }
}

impl DebugObject {
    /// The debug object `id`, read from its container's listing under the root container
    /// `root`.
    ///
    /// # Errors
    /// Propagates a backend read error, and refuses an object no container holds.
    pub(crate) fn read<M: McControl>(mc: &M, id: Identity, root: &str) -> Result<Self, Failure> {
        let (holder, row) = verbs::held(mc, id, root)?;
        let label = row.label.as_str();
        Ok(Self {
            id,
            container: verbs::container_text(holder, root),
            label: Maybe((!label.is_empty()).then(|| Label(label.into()))),
            plugged: row.plugged,
        })
    }
}

// The arguments of `create`: the label of the debug object and whether it is plugged, which it
// is unless told not to (ADR-0030). The board holds one, in the root container only.
#[derive(clap::Args, Debug)]
pub(crate) struct CreateArguments {
    #[arg(long)]
    label: ConstructName,
    #[arg(long, action = clap::ArgAction::Set, default_value_t = plug_by_default(None))]
    plug: bool,
}

impl Create for Objects {
    type Arguments = CreateArguments;
    type Library = DebugObjects;

    fn operands(arguments: &CreateArguments) -> Result<LeafCreateOperands<()>, Failure> {
        Ok(LeafCreateOperands {
            container: None,
            label: arguments.label.clone(),
            configuration: (),
            plug: arguments.plug,
        })
    }
}

lifecycle_verbs!(DebugObjects);
