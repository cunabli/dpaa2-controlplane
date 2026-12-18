//! `dpaa2ctl object dprc`: the containers of the board (nested-cli task 5.1).

use std::path::Path;

use dpaa2_api::contract::{KernelControl, McControl};
use dpaa2_api::core::family::Family;
use dpaa2_api::core::model::DprcId;

use super::super::identity::{self, Identity};
use super::super::verbs::{List, ListArguments, ListedObject, ObjectList, Show};
use crate::error::mapping::OBJECT_NOT_FOUND;
use crate::error::refusal::ObjectNotFound;
use crate::error::report::{ErrorReport, Failure, Reason};
use crate::report::cell::{DprcState, Label, Maybe};

/// The family this module reads.
pub(crate) const FAMILY: Family = Family::Dprc;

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
    /// The container to show.
    #[arg(
        value_name = "OBJECT",
        value_parser = identity::of(FAMILY),
        help = "The container to show, written dprc.N"
    )]
    object: Identity,
}

crate::report::report! {
    /// What the board reports of a container's options; `unknown` where it reports nothing.
    record ContainerOptions {
        spawn: Option<bool>,
        alloc: Option<bool>,
        obj_create: Option<bool>,
        topology_changes: Option<bool>,
    }
    /// One container: its label, state and options, and the objects it holds. The board
    /// reports no label, state or options of the root container.
    show Container("dprc", 1) {
        #[serde(flatten)]
        id: Identity,
        label: Option<Maybe<Label>>,
        state: Option<DprcState>,
        options: ContainerOptions,
        objects: Vec<ListedObject>,
    }
}

impl Show for Objects {
    type Arguments = ShowArguments;
    type Report = Container;

    fn show<M: McControl, K: KernelControl>(
        mc: &M,
        _kernel: &K,
        arguments: &ShowArguments,
        root: &str,
        _config: &Path,
    ) -> Result<Container, Failure> {
        let id = arguments.object;
        if id.to_string() == root {
            return Ok(Container {
                id,
                label: None,
                state: None,
                options: ContainerOptions {
                    spawn: None,
                    alloc: None,
                    obj_create: None,
                    topology_changes: None,
                },
                objects: ListedObject::all(mc.observe_objects(None)?),
            });
        }
        let container = DprcId::new(id.object.ordinal());
        let Some(observed) = mc.observe_container(container)? else {
            let absent = ObjectNotFound {
                object: id.object,
                container: root.to_owned(),
            };
            let reason = Reason::of(OBJECT_NOT_FOUND, &absent);
            return Err(Failure::refused(ErrorReport::from(reason)));
        };
        let label = observed.label.as_str();
        let options = observed.options;
        Ok(Container {
            id,
            label: Some(Maybe(
                (!label.is_empty()).then(|| Label(observed.label.clone())),
            )),
            state: Some(DprcState(observed.state)),
            options: ContainerOptions {
                spawn: Some(options.spawn),
                alloc: Some(options.alloc),
                obj_create: Some(options.obj_create),
                topology_changes: Some(options.topology_changes),
            },
            objects: ListedObject::all(mc.observe_objects(Some(container))?),
        })
    }
}
