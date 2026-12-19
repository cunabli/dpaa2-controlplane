//! One trait per object verb, what every family's `list` shares, the lookup every `show`
//! shares, and the `show` of the pool families (nested-cli task 5.1; nested-cli design D4;
//! nested-cli task 5.4).
//!
//! A family implements a verb by calling the library on the seated board; the generic code in
//! `dispatch` does the rest.

use std::path::Path;

use dpaa2_api::contract::{KernelControl, McControl, Probe, Readback, WireRead};
use dpaa2_api::core::error::Error;
use dpaa2_api::core::family::Family;
use dpaa2_api::core::model::DprcId;
use dpaa2_api::families::pool_lifecycle::{ObservedPoolObject, label_membership};

use super::identity::{self, Identity};
use crate::configuration;
use crate::error::mapping::{Coded, OBJECT_NOT_FOUND};
use crate::error::refusal::{ObjectNotFound, ReadNotSupported};
use crate::error::report::{ErrorReport, Failure, Reason};
use crate::report::Report;
use crate::report::cell::{Custody, Label, Maybe};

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
    fn show<M: McControl + WireRead, K: KernelControl>(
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
    /// One counter of an interface, under the board's own name for it.
    record Counter {
        counter: String,
        value: Option<u64>,
    }
    /// One counter of one interface, a row of the table form only.
    record InterfaceCounter {
        interface: String,
        counter: String,
        value: Option<u64>,
    }
    /// The objects of one family a container holds, in the order the board lists them.
    list ObjectList("object_list", 1) of ListedObject;
    /// One object of a pool family: where it is held, its label, whether it is plugged, and its
    /// custody as the library judges the label against the names the intent declares; custody
    /// is `unknown` when the configuration file is absent.
    show PoolObject("pool_object", 1) {
        #[serde(flatten)]
        id: Identity,
        container: String,
        label: Maybe<Label>,
        plugged: bool,
        custody: Option<Custody>,
    }
}

/// Finds `id` in the root container `root`, then in each of the root's children: the holding
/// container, `None` for the root, and the board's row of the object.
///
/// # Errors
/// Propagates a backend read error, and refuses an object no container holds.
pub(crate) fn held<M: McControl>(
    mc: &M,
    id: Identity,
    root: &str,
) -> Result<(Option<DprcId>, ObservedPoolObject), Failure> {
    if let Some(row) = mc
        .observe_objects(None)?
        .into_iter()
        .find(|row| row.object == id.object)
    {
        return Ok((None, row));
    }
    for child in mc.observe_containers()?.into_keys() {
        let rows = mc.observe_objects(Some(child))?;
        if let Some(row) = rows.into_iter().find(|row| row.object == id.object) {
            return Ok((Some(child), row));
        }
    }
    let absent = ObjectNotFound {
        object: id.object,
        container: root.to_owned(),
    };
    let reason = Reason::of(OBJECT_NOT_FOUND, &absent);
    Err(Failure::refused(ErrorReport::from(reason)))
}

/// The holder `held` found, as the report writes it: the root as `root` names it.
pub(crate) fn container_text(holder: Option<DprcId>, root: &str) -> String {
    holder.map_or_else(|| root.to_owned(), |child| child.to_string())
}

/// The board's answer to `probe`; a read the backend does not support yet names the family.
///
/// # Errors
/// Propagates a backend read error.
pub(crate) fn read<M: WireRead>(mc: &M, probe: &Probe) -> Result<Readback, Failure> {
    mc.read(probe).map_err(|error| match error {
        Error::NotCarried { .. } => {
            let unsupported = ReadNotSupported {
                family: probe.family(),
            };
            Failure::refused(Reason::of(error.code(), &unsupported).into())
        }
        other => other.into(),
    })
}

/// The failure of a wire read that answered another probe than the one asked.
pub(crate) fn another_probe() -> Failure {
    Error::Backend("a read answered another probe".to_owned()).into()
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

impl PoolObject {
    /// The pool object `id`, read from `mc` under the root container `root`; `config` is the
    /// configuration file whose declared names judge the object's custody.
    ///
    /// # Errors
    /// Propagates a backend read error, and refuses an object no container holds.
    pub(crate) fn read<M: McControl>(
        mc: &M,
        id: Identity,
        root: &str,
        config: &Path,
    ) -> Result<Self, Failure> {
        let (holder, row) = held(mc, id, root)?;
        // An absent file leaves custody unknown.
        let declared =
            configuration::load_if_present(config)?.map(|intent| intent.declared_names());
        let label = row.label.as_str();
        Ok(Self {
            id,
            container: container_text(holder, root),
            label: Maybe((!label.is_empty()).then(|| Label(label.into()))),
            plugged: row.plugged,
            custody: declared.map(|names| Custody(label_membership(&row.label, &names))),
        })
    }
}

#[cfg(test)]
mod tests {
    use crate::error::exit::Exit;
    use crate::report::Format;

    #[test]
    fn a_read_that_answered_another_probe_is_a_coded_refusal() {
        let mut out = Vec::new();
        let exit = super::another_probe().write(Format::Json, false, &mut out, &mut Vec::new());
        assert_eq!(exit, Exit::Refused);
        assert!(String::from_utf8(out).unwrap().contains("\"E0003\""));
    }
}
