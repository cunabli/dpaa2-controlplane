//! One trait per object verb, what every family's `list` shares, the lookup every `show`
//! shares, and the `show` of the pool families (nested-cli task 5.1; nested-cli design D4;
//! nested-cli task 5.4).
//!
//! A family implements a verb by calling the library on the seated board; the generic code in
//! `dispatch` does the rest. A mutating verb's trait only issues the act; the reads around it
//! go through the family's `ReadBack` (object-mutations design D1; object-mutations design D2).

use std::fmt::Debug;
use std::path::Path;

use dpaa2_api::contract::{KernelControl, McControl, Probe, Readback, WireControl, WireRead};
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

/// How a mutating verb reads the object it acts on, before the act and after it
/// (object-mutations design D2). A family with a `show` reads its show report; a family without
/// one keeps the default, and is answered with whether the family list holds the object.
pub(crate) trait ReadBack {
    /// The family the verbs act on.
    const FAMILY: Family;
    /// The report of the object as it stands.
    type Report: Report + Debug + 'static;

    /// Reads `object` on the seated board `mc` and its host `kernel`, whose root container is
    /// `root`; `config` is the configuration file the global `--config` names. `None` when the
    /// family has no read.
    ///
    /// # Errors
    /// Says why the object could not be read, or that the board does not hold it.
    fn read_back<M: McControl + WireRead, K: KernelControl>(
        _mc: &M,
        _kernel: &K,
        _object: Identity,
        _root: &str,
        _config: &Path,
    ) -> Result<Option<Self::Report>, Failure> {
        Ok(None)
    }
}

/// `object <family> create`: one new object of the family.
pub(crate) trait Create: ReadBack {
    /// The verb's arguments.
    type Arguments: clap::Args + clap::FromArgMatches + Debug;

    /// The container the arguments create the object in; `None` for the root.
    fn container(arguments: &Self::Arguments) -> Option<Identity>;

    /// Issues the library's create on the seated board `mc` and its host `kernel`, whose root
    /// container is `root`, and gives the created object.
    ///
    /// # Errors
    /// The library's refusal or failure of the act.
    fn create<M: McControl + WireRead + WireControl, K: KernelControl>(
        mc: &M,
        kernel: &K,
        arguments: &Self::Arguments,
        root: &str,
    ) -> Result<Identity, Error>;
}

/// `object_verbs!(Trait::method; ...)` declares one trait per verb that acts on one object the
/// arguments name: the trait names the arguments, says which object they name, and issues the
/// library act (object-mutations design D1).
macro_rules! object_verbs {
    ($($(#[$attribute:meta])* $verb:ident::$method:ident;)*) => {$(
        $(#[$attribute])*
        pub(crate) trait $verb: ReadBack {
            /// The verb's arguments.
            type Arguments: clap::Args + clap::FromArgMatches + Debug;

            /// The object the verb acts on, as the arguments name it.
            fn object(arguments: &Self::Arguments) -> Identity;

            /// Issues the library act on the seated board `mc` and its host `kernel`, whose
            /// root container is `root`.
            ///
            /// # Errors
            /// The library's refusal or failure of the act.
            fn $method<M: McControl + WireRead + WireControl, K: KernelControl>(
                mc: &M,
                kernel: &K,
                arguments: &Self::Arguments,
                root: &str,
            ) -> Result<(), Error>;
        }
    )*};
}

object_verbs! {
    /// `object <family> destroy <OBJECT>`: the object is destroyed.
    Destroy::destroy;
    /// `object <family> connect <ENDPOINT> <ENDPOINT>`: two endpoints are connected; the object
    /// is the first endpoint's.
    Connect::connect;
    /// `object <family> disconnect <ENDPOINT>`: the connection the endpoint holds is broken.
    Disconnect::disconnect;
    /// `object dprc assign <OBJECT>`: an object is moved into a container, plugged, or both.
    Assign::assign;
    /// `object dprc unassign <OBJECT>`: an object is returned to the parent container.
    Unassign::unassign;
    /// `object <family> config <OBJECT>`: attributes of the object are set.
    Config::config;
    /// `object <family> bind <OBJECT>`: the object is handed to a driver.
    Bind::bind;
    /// `object <family> unbind <OBJECT>`: the object is taken from its driver.
    Unbind::unbind;
}

// The arguments of every family's `list`; the root container when none is given.
#[derive(clap::Args, Debug)]
pub(crate) struct ListArguments {
    #[arg(long, value_name = "CONTAINER", value_parser = identity::of(Family::Dprc))]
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
    Err(not_found(id, root))
}

/// The refusal of `id`, which no container under the root container `root` holds.
pub(crate) fn not_found(id: Identity, root: &str) -> Failure {
    let absent = ObjectNotFound {
        object: id.object,
        container: root.to_owned(),
    };
    let reason = Reason::of(OBJECT_NOT_FOUND, &absent);
    Failure::refused(ErrorReport::from(reason))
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
