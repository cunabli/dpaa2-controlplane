//! One trait per object verb, and what every family's `list` shares
//! (nested-cli task 5.1; nested-cli design D4).
//!
//! A family implements a verb by calling the library on the seated board; the generic code in
//! `dispatch` does the rest.

use std::path::Path;

use dpaa2_api::contract::{KernelControl, McControl};
use dpaa2_api::core::error::Error;
use dpaa2_api::core::family::Family;
use dpaa2_api::core::model::DprcId;
use dpaa2_api::families::pool_lifecycle::ObservedPoolObject;

use super::identity::{self, Identity};
use crate::error::report::Failure;
use crate::report::Report;
use crate::report::cell::{Label, Maybe};

/// `object <family> list`: the family's objects in one container.
pub(crate) trait List {
    /// The verb's arguments.
    type Arguments: clap::Args + clap::FromArgMatches + std::fmt::Debug;
    /// What the verb reports.
    type Report: Report;

    /// Reads the objects on the seated board `mc`.
    ///
    /// # Errors
    /// Says why the objects could not be read.
    fn list<M: McControl>(mc: &M, arguments: &Self::Arguments) -> Result<Self::Report, Failure>;
}

/// `object <family> show <OBJECT>`: one object of the family, in depth.
pub(crate) trait Show {
    /// The verb's arguments.
    type Arguments: clap::Args + clap::FromArgMatches + std::fmt::Debug;
    /// What the verb reports.
    type Report: Report;

    /// Reads the object on the seated board `mc` and its host `kernel`, whose root container is
    /// `root`; `config` is the configuration file the global `--config` names.
    ///
    /// # Errors
    /// Says why the object could not be read, or that the board does not hold it.
    fn show<M: McControl, K: KernelControl>(
        mc: &M,
        kernel: &K,
        arguments: &Self::Arguments,
        root: &str,
        config: &Path,
    ) -> Result<Self::Report, Failure>;
}

/// The arguments of every family's `list`.
#[derive(clap::Args, Debug)]
pub(crate) struct ListArguments {
    /// The container whose objects are listed; the root when not given.
    #[arg(
        long,
        value_name = "CONTAINER",
        value_parser = identity::of(Family::Dprc),
        help = "The container whose objects are listed, written dprc.N; the root container when \
                not given"
    )]
    pub container: Option<Identity>,
}

crate::report::report! {
    /// One object a container holds: its identity, its label and whether it is plugged.
    record ListedObject {
        #[serde(flatten)]
        object: Identity,
        label: Maybe<Label>,
        plugged: bool,
    }
    /// The objects of one family a container holds, in the order the board lists them.
    list ObjectList("object_list", 1) of ListedObject;
}

impl ListedObject {
    /// Each object of `rows`, as the board lists them.
    pub(crate) fn all(rows: Vec<ObservedPoolObject>) -> Vec<Self> {
        rows.into_iter()
            .map(|row| Self {
                object: Identity::of(row.object),
                label: Maybe((!row.label.is_empty()).then(|| Label(row.label.as_str().into()))),
                plugged: row.plugged,
            })
            .collect()
    }
}

impl ObjectList {
    /// The objects of `family` that the container `arguments` names holds, read from `mc`.
    ///
    /// # Errors
    /// Propagates a backend read error.
    pub(crate) fn read<M: McControl>(
        mc: &M,
        family: Family,
        arguments: &ListArguments,
    ) -> Result<Self, Error> {
        let container = arguments
            .container
            .map(|container| DprcId::new(container.object.ordinal()));
        let mut items = ListedObject::all(mc.observe_objects(container)?);
        items.retain(|item| item.object.object.family() == family);
        Ok(Self { items })
    }
}
