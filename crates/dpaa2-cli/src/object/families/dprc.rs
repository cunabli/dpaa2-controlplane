//! `dpaa2ctl object dprc`: the containers of the board (nested-cli task 5.1), and the verbs that
//! change them (object-mutations task 1.2).

use std::path::Path;

use dpaa2_api::contract::{KernelControl, McControl, WireRead};
use dpaa2_api::core::family::Family;
use dpaa2_api::core::model::DprcId;
use dpaa2_api::core::types::ConstructName;
use dpaa2_api::families::dprc::Options;
use dpaa2_api::intent::compiled::BindingRegime;
use dpaa2_tools::orchestration::mutation::families::dprc::{
    AssignOperands, BindOperands, ConfigOperands, Containers, CreateOperands, DestroyOperands,
    UnassignOperands, UnbindOperands,
};
use dpaa2_tools::orchestration::run::Run;

use super::super::identity::{self, Identity};
use super::super::verbs::{
    Assign, Bind, Config, Create, Destroy, List, ListArguments, ListedObject, ObjectList, ReadBack,
    Show, Unassign, Unbind, object_arguments,
};
use crate::error::mapping::OBJECT_NOT_FOUND;
use crate::error::refusal::ObjectNotFound;
use crate::error::report::{ErrorReport, Failure, Reason};
use crate::report::cell::{DprcState, Driver, Label, Maybe};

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

object_arguments!();

crate::report::report! {
    /// What the board reports of a container's options; `unknown` where it reports nothing.
    #[derive(PartialEq)]
    record ContainerOptions {
        spawn: Option<bool>,
        alloc: Option<bool>,
        obj_create: Option<bool>,
        topology_changes: Option<bool>,
    }
    /// One container: its label, state, lock, driver and options, and the objects it holds.
    /// The board reports no label, state, driver or options of the root container.
    #[derive(PartialEq)]
    show Container("dprc", 1) {
        #[serde(flatten)]
        id: Identity,
        label: Option<Maybe<Label>>,
        state: Option<DprcState>,
        locked: Option<bool>,
        driver: Option<Maybe<Driver>>,
        driver_override: Option<Maybe<String>>,
        options: ContainerOptions,
        objects: Vec<ListedObject>,
    }
}

impl Show for Objects {
    type Arguments = ObjectArguments;
    type Report = Container;

    fn show<M: McControl, K: KernelControl>(
        run: &Run<M, K>,
        arguments: &ObjectArguments,
        root: &str,
        _config: &Path,
    ) -> Result<Container, Failure> {
        let (mc, kernel) = (run.mc(), run.kernel());
        Container::read(mc, kernel, arguments.object, root)
    }
}

impl ReadBack for Objects {
    const FAMILY: Family = FAMILY;
    type Report = Container;

    fn read_back<M: McControl + WireRead, K: KernelControl>(
        run: &Run<M, K>,
        object: Identity,
        root: &str,
        _config: &Path,
    ) -> Result<Option<Container>, Failure> {
        let (mc, kernel) = (run.mc(), run.kernel());
        Container::read(mc, kernel, object, root).map(Some)
    }
}

// The arguments of `create`: where the container goes, its label, and its options, each
// defaulting to the library's. The four bools are the four permission bits of the library's
// own options.
#[allow(clippy::struct_excessive_bools)]
#[derive(clap::Args, Debug)]
pub(crate) struct CreateArguments {
    #[arg(long, value_name = "CONTAINER", value_parser = identity::of(FAMILY))]
    container: Option<Identity>,
    #[arg(long)]
    label: ConstructName,
    #[arg(long, action = clap::ArgAction::Set, default_value_t = Options::DEFAULT.spawn)]
    spawn: bool,
    #[arg(long, action = clap::ArgAction::Set, default_value_t = Options::DEFAULT.alloc)]
    alloc: bool,
    #[arg(long, action = clap::ArgAction::Set, default_value_t = Options::DEFAULT.obj_create)]
    obj_create: bool,
    #[arg(
        long,
        action = clap::ArgAction::Set,
        default_value_t = Options::DEFAULT.topology_changes
    )]
    topology_changes: bool,
}

impl Create for Objects {
    type Arguments = CreateArguments;
    type Library = Containers;

    fn operands(arguments: &CreateArguments) -> Result<CreateOperands, Failure> {
        Ok(CreateOperands {
            parent: arguments.container.map(container),
            label: arguments.label.clone(),
            options: Options {
                spawn: arguments.spawn,
                alloc: arguments.alloc,
                obj_create: arguments.obj_create,
                topology_changes: arguments.topology_changes,
            },
        })
    }
}

impl Destroy for Objects {
    type Arguments = ObjectArguments;
    type Library = Containers;

    fn operands(arguments: &ObjectArguments) -> Result<DestroyOperands, Failure> {
        Ok(DestroyOperands {
            container: container(arguments.object),
        })
    }
}

// The arguments of `assign`: an object of any family, and where it goes, whether it is
// plugged, or both.
#[derive(clap::Args, Debug)]
pub(crate) struct AssignArguments {
    #[arg(value_name = "OBJECT", value_parser = identity::any)]
    object: Identity,
    #[arg(
        long,
        value_name = "CONTAINER",
        value_parser = identity::of(FAMILY),
        required_unless_present = "plugged"
    )]
    to: Option<Identity>,
    #[arg(long, required_unless_present = "to")]
    plugged: Option<bool>,
}

impl Assign for Objects {
    type Arguments = AssignArguments;
    type Library = Containers;

    fn operands(arguments: &AssignArguments) -> Result<AssignOperands, Failure> {
        Ok(AssignOperands {
            object: arguments.object.object,
            to: arguments.to.map(container),
            plugged: arguments.plugged,
        })
    }
}

// The arguments of `unassign`: an object of any family, and the container that holds it.
#[derive(clap::Args, Debug)]
pub(crate) struct UnassignArguments {
    #[arg(value_name = "OBJECT", value_parser = identity::any)]
    object: Identity,
    #[arg(long, value_name = "CONTAINER", value_parser = identity::of(FAMILY))]
    from: Identity,
}

impl Unassign for Objects {
    type Arguments = UnassignArguments;
    type Library = Containers;

    fn operands(arguments: &UnassignArguments) -> Result<UnassignOperands, Failure> {
        Ok(UnassignOperands {
            object: arguments.object.object,
            from: container(arguments.from),
        })
    }
}

// The arguments of `config`: the container, and at least one attribute to set.
#[derive(clap::Args, Debug)]
pub(crate) struct ConfigArguments {
    #[arg(value_name = "OBJECT", value_parser = identity::of(FAMILY))]
    object: Identity,
    #[arg(long, required_unless_present = "locked")]
    label: Option<ConstructName>,
    #[arg(long, required_unless_present = "label")]
    locked: Option<bool>,
}

impl Config for Objects {
    type Arguments = ConfigArguments;
    type Library = Containers;

    fn operands(arguments: &ConfigArguments) -> Result<ConfigOperands, Failure> {
        Ok(ConfigOperands {
            container: container(arguments.object),
            label: arguments.label.clone(),
            locked: arguments.locked,
        })
    }
}

/// The driver `bind` hands a container to. A variant's doc is for the code; its help lives in
/// the help catalogue.
#[derive(clap::ValueEnum, Clone, Copy, Debug)]
pub(crate) enum DriverChoice {
    /// The kernel's own container driver.
    #[value(help = None)]
    Kernel,
    /// The VFIO driver, for a userspace consumer.
    #[value(help = None)]
    Vfio,
}

// The arguments of `bind`: the container and the driver, which has no default.
#[derive(clap::Args, Debug)]
pub(crate) struct BindArguments {
    #[arg(value_name = "OBJECT", value_parser = identity::of(FAMILY))]
    object: Identity,
    #[arg(long, value_enum)]
    driver: DriverChoice,
}

impl Bind for Objects {
    type Arguments = BindArguments;
    type Library = Containers;

    fn operands(arguments: &BindArguments) -> Result<BindOperands, Failure> {
        Ok(BindOperands {
            container: container(arguments.object),
            driver: match arguments.driver {
                DriverChoice::Kernel => BindingRegime::KernelDriven,
                DriverChoice::Vfio => BindingRegime::VfioConsumer,
            },
        })
    }
}

impl Unbind for Objects {
    type Arguments = ObjectArguments;
    type Library = Containers;

    fn operands(arguments: &ObjectArguments) -> Result<UnbindOperands, Failure> {
        Ok(UnbindOperands {
            container: container(arguments.object),
        })
    }
}

/// The container `identity` names.
fn container(identity: Identity) -> DprcId {
    DprcId::new(identity.object.ordinal())
}

impl Container {
    /// The container `id`, read from `mc` and its host `kernel` under the root container
    /// `root`.
    ///
    /// # Errors
    /// Propagates a backend read error, and refuses a container the board does not hold.
    pub(crate) fn read<M: McControl, K: KernelControl>(
        mc: &M,
        kernel: &K,
        id: Identity,
        root: &str,
    ) -> Result<Self, Failure> {
        if id.to_string() == root {
            return Ok(Self {
                id,
                label: None,
                state: None,
                locked: None,
                driver: None,
                driver_override: None,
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
        Ok(Self {
            id,
            label: Some(Maybe(
                (!label.is_empty()).then(|| Label(observed.label.clone())),
            )),
            state: Some(DprcState(observed.state)),
            // No backend reads the lock back, so it is always unknown.
            locked: None,
            driver: Some(Maybe(kernel.bound_driver(container)?.map(Driver))),
            driver_override: Some(Maybe(kernel.driver_override(container)?)),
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

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::path::Path;

    use dpaa2_api::contract::fake::FakeBackend;
    use dpaa2_api::core::family::Family;
    use dpaa2_api::core::model::{DprcId, ObjectRef};
    use dpaa2_api::families::dprc::{ContainerState, Options};
    use dpaa2_api::families::pool_lifecycle::{ObservedPoolObject, RawLabel};
    use dpaa2_api::intent::compiled::Container;
    use dpaa2_api::plan::dprc::ObservedContainer;
    use dpaa2_tools::orchestration::run::Run;

    use super::super::super::identity::Identity;
    use super::super::super::verbs::ReadBack;
    use super::{FAMILY, Objects};

    // The read of an unchanged board, taken twice, is the same report, the root's and a
    // child's alike.
    #[test]
    fn a_container_read_twice_is_unchanged() {
        let child = DprcId::new(2);
        let board = FakeBackend::new()
            .with_pool_object(
                child,
                ObservedPoolObject {
                    object: ObjectRef::new(Family::Dpbp, 4),
                    label: RawLabel::from("pool0"),
                    plugged: true,
                    drawn: false,
                },
            )
            .with_container(
                child,
                ObservedContainer {
                    state: ContainerState::Populated,
                    options: Options {
                        spawn: false,
                        alloc: true,
                        obj_create: true,
                        topology_changes: false,
                    },
                    label: "neta".into(),
                    placement: Container::Root,
                    residents: BTreeMap::new(),
                },
            );
        let kernel = FakeBackend::new();
        for ordinal in [1, 2] {
            let read = || {
                let object = Identity::of(ObjectRef::new(FAMILY, ordinal));
                Objects::read_back(
                    &Run::new(&board, &kernel, FakeBackend::DEFAULT_ROOT),
                    object,
                    "dprc.1",
                    Path::new("/no/such/file"),
                )
                .unwrap()
                .unwrap()
            };
            assert_eq!(read(), read(), "dprc.{ordinal}");
        }
    }
}
