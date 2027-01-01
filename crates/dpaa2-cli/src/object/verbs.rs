//! One trait per object verb, what every family's `list` shares, and the lookup every `show`
//! shares (nested-cli task 5.1; nested-cli design D4).
//!
//! A family implements a verb by calling the library on the seated board; the generic code in
//! `dispatch` does the rest. A mutating verb's trait only turns its arguments into the library
//! verb's operands; the library issues the acts, and the reads around them go through the
//! family's `ReadBack` (object-mutations design D1; object-mutations design D2).

use std::fmt::Debug;
use std::path::Path;

use dpaa2_api::contract::{KernelControl, McControl, Probe, Readback, WireRead};
use dpaa2_api::core::error::Error;
use dpaa2_api::core::family::Family;
use dpaa2_api::core::model::{DpmacId, DpniId, DprcId};
use dpaa2_api::families::pool_lifecycle::ObservedPoolObject;
use dpaa2_tools::orchestration::mutation;

use super::identity::{self, Identity};
use crate::error::mapping::{Coded, OBJECT_NOT_FOUND};
use crate::error::refusal::{ObjectNotFound, ReadNotSupported};
use crate::error::report::{ErrorReport, Failure, Reason};
use crate::help;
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
    type Report: Report + Debug + PartialEq + 'static;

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

/// `object_verbs!(Trait; ...)` declares one trait per mutating verb: the trait names the
/// arguments and the library family that carries the verb, and turns the arguments into the
/// library verb's operands; the library issues the acts (object-mutations design D1).
macro_rules! object_verbs {
    ($($(#[$attribute:meta])* $verb:ident;)*) => {$(
        $(#[$attribute])*
        pub(crate) trait $verb: ReadBack {
            /// The verb's arguments.
            type Arguments: clap::Args + clap::FromArgMatches + Debug;
            /// The library family that carries the verb.
            type Library: mutation::$verb;

            /// The library verb's operands, as the arguments name them.
            ///
            /// # Errors
            /// The arguments name no operand the library verb takes.
            fn operands(
                arguments: &Self::Arguments,
            ) -> Result<<Self::Library as mutation::$verb>::Operands, Failure>;
        }
    )*};
}

object_verbs! {
    /// `object <family> create`: one new object of the family.
    Create;
    /// `object <family> destroy <OBJECT>`: the object is destroyed.
    Destroy;
    /// `object <family> connect <ENDPOINT> <ENDPOINT>`: two endpoints are connected; the object
    /// is the first endpoint's.
    Connect;
    /// `object <family> disconnect <ENDPOINT>`: the connection the endpoint holds is broken.
    Disconnect;
    /// `object dprc assign <OBJECT>`: an object is moved into a container, plugged, or both.
    Assign;
    /// `object dprc unassign <OBJECT>`: an object is returned to the parent container.
    Unassign;
    /// `object <family> config <OBJECT>`: attributes of the object are set.
    Config;
    /// `object <family> bind <OBJECT>`: the object is handed to a driver.
    Bind;
    /// `object <family> unbind <OBJECT>`: the object is taken from its driver.
    Unbind;
}

/// `object_arguments!()`, written in a family's module, declares `ObjectArguments`: the one
/// object a verb acts on, of the module's `FAMILY`.
macro_rules! object_arguments {
    () => {
        #[derive(clap::Args, Debug)]
        pub(crate) struct ObjectArguments {
            #[arg(value_name = "OBJECT", value_parser = $crate::object::identity::of(FAMILY))]
            object: $crate::object::identity::Identity,
        }
    };
}

pub(crate) use object_arguments;

/// `lifecycle_verbs!(Library)`, written in a family's module, declares the family's `destroy`
/// and label-only `config` onto the library family `Library`; the module's `FAMILY`, `Objects`
/// and `ObjectArguments` are the family, its verbs and its one object (object-mutations task
/// 3.2.1).
macro_rules! lifecycle_verbs {
    ($library:ty) => {
        impl $crate::object::verbs::Destroy for Objects {
            type Arguments = ObjectArguments;
            type Library = $library;

            fn operands(
                arguments: &ObjectArguments,
            ) -> Result<
                dpaa2_tools::orchestration::mutation::DestroyOperands,
                $crate::error::report::Failure,
            > {
                Ok(dpaa2_tools::orchestration::mutation::DestroyOperands {
                    object: arguments.object.object,
                })
            }
        }

        $crate::object::verbs::label_config!($library);
    };
}

pub(crate) use lifecycle_verbs;

/// `label_config!(Library)`, written in a family's module, declares the arguments of `config`
/// and the family's label-only `config` onto the library family `Library`; the module's
/// `FAMILY` and `Objects` are the family and its verbs (object-mutations task 3.5).
macro_rules! label_config {
    ($library:ty) => {
        // The arguments of `config`: the object and its label, the only attribute it sets.
        #[derive(clap::Args, Debug)]
        pub(crate) struct ConfigArguments {
            #[arg(value_name = "OBJECT", value_parser = $crate::object::identity::of(FAMILY))]
            object: $crate::object::identity::Identity,
            #[arg(long)]
            label: dpaa2_api::core::types::ConstructName,
        }

        impl $crate::object::verbs::Config for Objects {
            type Arguments = ConfigArguments;
            type Library = $library;

            fn operands(
                arguments: &ConfigArguments,
            ) -> Result<
                dpaa2_tools::orchestration::mutation::LabelOperands,
                $crate::error::report::Failure,
            > {
                Ok(dpaa2_tools::orchestration::mutation::LabelOperands {
                    object: arguments.object.object,
                    label: arguments.label.clone(),
                })
            }
        }
    };
}

pub(crate) use label_config;

/// `interface_verbs!(Library: "connect path", "disconnect path")`, written in a family's module,
/// declares the arguments of `connect` and `disconnect`, and the family's `connect`,
/// `disconnect` and `unbind` onto the library family `Library`; each path is the catalogue path
/// that holds why its verb's arguments are refused. A pair the library family does not admit is
/// refused as a usage error with the connect path's reason `pair`. The module's `FAMILY`,
/// `Objects` and `ObjectArguments` are the family, its verbs and its one object (object-mutations
/// task 3.3.1; object-mutations task 3.4).
macro_rules! interface_verbs {
    ($library:ty: $connect:literal, $disconnect:literal) => {
        // The arguments of `connect`: the interface, the interface or port it connects to, and
        // whether a network interface peer is plugged first.
        #[derive(clap::Args, Debug)]
        pub(crate) struct ConnectArguments {
            #[arg(
                        value_name = "INTERFACE",
                        value_parser = $crate::object::verbs::interface::<$library>($connect)
                    )]
            interface: dpaa2_tools::orchestration::mutation::Interface<$library>,
            #[arg(value_name = "PEER", value_parser = $crate::object::verbs::peer($connect))]
            peer: $crate::object::identity::Identity,
            #[arg(
                long,
                action = clap::ArgAction::Set,
                default_value_t = dpaa2_tools::orchestration::mutation::plug_by_default(None)
            )]
            plug: bool,
        }

        impl $crate::object::verbs::CrossChecked for ConnectArguments {
            fn check(&self) -> Result<(), String> {
                <$library as dpaa2_tools::orchestration::mutation::InterfaceFamily>::admits(
                    self.interface.index,
                    self.peer.object,
                )
                .map_err(|_| {
                    let interface = dpaa2_api::core::model::ObjectRef::new(
                        FAMILY,
                        self.interface.ordinal,
                    );
                    let slots = [
                        ("interface", format!("{interface}.{}", self.interface.index)),
                        ("peer", self.peer.to_string()),
                    ];
                    $crate::help::invalid($connect, None, "pair", &slots)
                })
            }
        }

        impl $crate::object::verbs::Connect for Objects {
            type Arguments = $crate::object::verbs::Checked<ConnectArguments>;
            type Library = $library;

            fn operands(
                arguments: &$crate::object::verbs::Checked<ConnectArguments>,
            ) -> Result<
                dpaa2_tools::orchestration::mutation::ConnectOperands<$library>,
                $crate::error::report::Failure,
            > {
                let $crate::object::verbs::Checked(arguments) = arguments;
                Ok(dpaa2_tools::orchestration::mutation::ConnectOperands::new(
                    arguments.interface,
                    $crate::object::verbs::peer_of(arguments.peer),
                    arguments.plug,
                )?)
            }
        }

        // The arguments of `disconnect`: the interface whose connection is broken.
        #[derive(clap::Args, Debug)]
        pub(crate) struct DisconnectArguments {
            #[arg(
                        value_name = "INTERFACE",
                        value_parser = $crate::object::verbs::interface::<$library>($disconnect)
                    )]
            interface: dpaa2_tools::orchestration::mutation::Interface<$library>,
        }

        impl $crate::object::verbs::Disconnect for Objects {
            type Arguments = DisconnectArguments;
            type Library = $library;

            fn operands(
                arguments: &DisconnectArguments,
            ) -> Result<
                dpaa2_tools::orchestration::mutation::DisconnectOperands<$library>,
                $crate::error::report::Failure,
            > {
                Ok(dpaa2_tools::orchestration::mutation::DisconnectOperands {
                    interface: arguments.interface,
                })
            }
        }

        $crate::object::verbs::object_unbind!($library);
    };
}

pub(crate) use interface_verbs;

/// `edge_disconnect!(Library, |ordinal| interface)`, written in a family's module, declares the
/// family's `disconnect` onto the edge library family `Library`; `interface` is the library's
/// interface of the object numbered `ordinal`. The module's `Objects` and `ObjectArguments` are
/// the family's verbs and its one object (object-mutations task 3.5.1).
macro_rules! edge_disconnect {
    ($library:ty, |$ordinal:ident| $interface:expr) => {
        impl $crate::object::verbs::Disconnect for Objects {
            type Arguments = ObjectArguments;
            type Library = $library;

            fn operands(
                arguments: &ObjectArguments,
            ) -> Result<
                dpaa2_tools::orchestration::mutation::EdgeDisconnectOperands<$library>,
                $crate::error::report::Failure,
            > {
                let $ordinal = arguments.object.object.ordinal();
                Ok(
                    dpaa2_tools::orchestration::mutation::EdgeDisconnectOperands {
                        interface: $interface,
                    },
                )
            }
        }
    };
}

pub(crate) use edge_disconnect;

/// `object_unbind!(Library)`, written in a family's module, declares the family's `unbind` onto
/// the library family `Library`, which takes the object from whatever driver holds it; the
/// module's `Objects` and `ObjectArguments` are the family's verbs and its one object
/// (object-mutations task 3.5).
macro_rules! object_unbind {
    ($library:ty) => {
        impl $crate::object::verbs::Unbind for Objects {
            type Arguments = ObjectArguments;
            type Library = $library;

            fn operands(
                arguments: &ObjectArguments,
            ) -> Result<
                dpaa2_tools::orchestration::mutation::UnbindOperands,
                $crate::error::report::Failure,
            > {
                Ok(dpaa2_tools::orchestration::mutation::UnbindOperands {
                    object: arguments.object.object,
                })
            }
        }
    };
}

pub(crate) use object_unbind;

/// The arguments of a verb whose values must agree with one another, a mistake the command line
/// alone shows.
pub(crate) trait CrossChecked {
    /// Checks the parsed values against one another.
    ///
    /// # Errors
    /// The help-catalogue sentence that says why the values disagree.
    fn check(&self) -> Result<(), String>;
}

/// The arguments `A`, checked against one another once clap has parsed each; a disagreement is
/// a usage error, as a value clap refuses is.
#[derive(Debug)]
pub(crate) struct Checked<A>(pub(crate) A);

impl<A: clap::FromArgMatches + CrossChecked> clap::FromArgMatches for Checked<A> {
    fn from_arg_matches(matches: &clap::ArgMatches) -> Result<Self, clap::Error> {
        let arguments = A::from_arg_matches(matches)?;
        arguments.check().map_err(disagreement)?;
        Ok(Self(arguments))
    }

    fn update_from_arg_matches(&mut self, matches: &clap::ArgMatches) -> Result<(), clap::Error> {
        self.0.update_from_arg_matches(matches)?;
        self.0.check().map_err(disagreement)
    }
}

impl<A: clap::Args + CrossChecked> clap::Args for Checked<A> {
    fn augment_args(command: clap::Command) -> clap::Command {
        A::augment_args(command)
    }

    fn augment_args_for_update(command: clap::Command) -> clap::Command {
        A::augment_args_for_update(command)
    }

    fn group_id() -> Option<clap::Id> {
        A::group_id()
    }
}

/// The usage error of values that disagree, saying `sentence`.
fn disagreement(sentence: String) -> clap::Error {
    clap::Error::raw(clap::error::ErrorKind::ValueValidation, sentence)
}

/// The parser of the create number `option` of the command at catalogue path `path`, which
/// takes only what the library's range type `new` takes; `high` is the type's upper bound. Each
/// refusal is a catalogue sentence.
pub(crate) fn ranged<T>(
    path: &'static str,
    option: &'static str,
    new: fn(u16) -> Result<T, Error>,
    high: u16,
) -> impl Fn(&str) -> Result<T, String> + Clone {
    move |text: &str| {
        let Ok(number) = text.parse::<u16>() else {
            return Err(help::invalid(
                help::ROOT,
                None,
                "number",
                &[("value", text.to_owned())],
            ));
        };
        new(number).map_err(|_| {
            let slots = [("value", number.to_string()), ("high", high.to_string())];
            help::invalid(path, Some(option), "range", &slots)
        })
    }
}

/// The library's default `number` in the range type `new` builds, for the parser to print as
/// the option's default.
///
/// # Panics
/// Never: a library default lies in its own range, and every help test builds the tree.
pub(crate) fn library_default<T>(new: fn(u16) -> Result<T, Error>, number: impl Into<u32>) -> T {
    let number = u16::try_from(number.into()).expect("a library default fits a create number");
    new(number).expect("a library default lies in its own range")
}

/// The parser of an interface of the library family `F`, `family.N.I`, for the positional of
/// the command at catalogue path `path`, which holds why one is refused; clap reports its
/// refusal as a usage error.
pub(crate) fn interface<F: mutation::InterfaceFamily>(
    path: &'static str,
) -> impl Fn(&str) -> Result<mutation::Interface<F>, String> + Clone {
    move |text: &str| {
        let identity = Identity::parse(text)?;
        let own = identity.object.family();
        if own != F::FAMILY {
            let slots = [
                ("object", identity.object.to_string()),
                ("own", own.to_string()),
            ];
            return Err(help::invalid(path, Some("interface"), "family", &slots));
        }
        let Some(index) = identity.interface else {
            let slots = [("value", text.to_owned())];
            return Err(help::invalid(path, Some("interface"), "index", &slots));
        };
        Ok(mutation::Interface::new(identity.object.ordinal(), index))
    }
}

/// The parser of what a network interface or an interface of another object connects to, a
/// `dpmac.N` or a `dpni.N`, for the `connect` at catalogue path `path`, which holds why a peer is
/// refused; clap reports its refusal as a usage error.
pub(crate) fn peer(path: &'static str) -> impl Fn(&str) -> Result<Identity, String> + Clone {
    move |text: &str| {
        let identity = Identity::parse(text)?;
        let own = identity.object.family();
        if identity.interface.is_some() {
            if matches!(own, Family::Dpsw | Family::Dpdmux) {
                let slots = [("value", text.to_owned()), ("family", own.to_string())];
                return Err(help::invalid(path, None, "interface", &slots));
            }
            let slots = [("family", own.to_string())];
            return Err(help::invalid("object", None, "no_interfaces", &slots));
        }
        if !matches!(own, Family::Dpmac | Family::Dpni) {
            let slots = [
                ("object", identity.object.to_string()),
                ("own", own.to_string()),
            ];
            return Err(help::invalid(path, None, "family", &slots));
        }
        Ok(identity)
    }
}

/// The library peer `identity` names; the peer parser takes only a dpmac or a dpni.
pub(crate) fn peer_of(identity: Identity) -> mutation::Peer {
    let ordinal = identity.object.ordinal();
    match identity.object.family() {
        Family::Dpmac => mutation::Peer::Port(DpmacId::new(ordinal)),
        _ => mutation::Peer::Interface(DpniId::new(ordinal)),
    }
}

// The arguments of every family's `list`; the root container when none is given.
#[derive(clap::Args, Debug)]
pub(crate) struct ListArguments {
    #[arg(long, value_name = "CONTAINER", value_parser = identity::of(Family::Dprc))]
    pub container: Option<Identity>,
}

crate::report::report! {
    /// One object a container holds: its identity, its label and whether it is plugged.
    #[derive(PartialEq)]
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
    #[derive(PartialEq)]
    list ObjectList("object_list", 1) of ListedObject;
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
    mutation::holding(mc, id.object)?.ok_or_else(|| not_found(id, root))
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

#[cfg(test)]
mod tests {
    use clap::{Args, FromArgMatches};

    use super::{Checked, CrossChecked};
    use crate::error::exit::Exit;
    use crate::report::Format;

    // Two numbers that must be equal.
    #[derive(clap::Args, Debug)]
    struct Pair {
        #[arg(long)]
        left: u8,
        #[arg(long)]
        right: u8,
    }

    impl CrossChecked for Pair {
        fn check(&self) -> Result<(), String> {
            if self.left == self.right {
                Ok(())
            } else {
                Err("the numbers differ".to_owned())
            }
        }
    }

    fn checked(words: &[&str]) -> Result<Checked<Pair>, clap::Error> {
        let command = Checked::<Pair>::augment_args(clap::Command::new("pair"));
        let matches = command.try_get_matches_from(words)?;
        Checked::<Pair>::from_arg_matches(&matches)
    }

    #[test]
    fn values_that_disagree_are_a_usage_error_with_the_check_sentence() {
        let error = checked(&["pair", "--left", "1", "--right", "2"]).unwrap_err();
        assert_eq!(error.kind(), clap::error::ErrorKind::ValueValidation);
        assert!(error.to_string().contains("the numbers differ"), "{error}");
        let agreed = checked(&["pair", "--left", "3", "--right", "3"]).unwrap();
        assert_eq!((agreed.0.left, agreed.0.right), (3, 3));
    }

    #[test]
    fn a_read_that_answered_another_probe_is_a_coded_refusal() {
        let mut out = Vec::new();
        let exit = super::another_probe().write(Format::Json, false, &mut out, &mut Vec::new());
        assert_eq!(exit, Exit::Refused);
        assert!(String::from_utf8(out).unwrap().contains("\"E0003\""));
    }
}
