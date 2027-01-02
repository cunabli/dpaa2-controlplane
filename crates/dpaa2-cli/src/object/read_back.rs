//! What every mutating object verb shares: the reads of the board around its one act, as the
//! library's mutation takes them, and the exit of its verdict (object-mutations design D2;
//! object-mutations design D5).

use std::cell::Cell;
use std::fmt::Debug;
use std::path::Path;
use std::process::ExitCode;

use dpaa2_api::contract::{ActError, ActObject, KernelControl, McControl, WireControl, WireRead};
use dpaa2_api::core::error::Error;
use dpaa2_api::core::model::ObjectRef;
use dpaa2_tools::orchestration::mutation::{self, Reader, Verdict};
use dpaa2_tools::orchestration::run::Run;
use dpaa2_trace::CaptureSource;

use super::identity::Identity;
use super::verbs::{ListArguments, ObjectList, ReadBack, held, not_found};
use crate::board::{BoardProvider, BoardVisitor};
use crate::commands::Outcome;
use crate::context::Context;
use crate::error::exit::Exit;
use crate::error::mapping::{Code, Coded, OBJECT_NOT_FOUND};
use crate::error::report::{ErrorReport, Failure, Reason, Standing};
use crate::report::{self, Report};

crate::report::report! {
    /// Whether the family list holds an object: the answer of a destroy, and of every verb on a
    /// family that has no read.
    #[derive(PartialEq)]
    show ObjectPresence("object_presence", 1) {
        #[serde(flatten)]
        id: Identity,
        listed: bool,
    }
}

/// What a mutating verb reads, before its act and after it.
#[derive(Clone, Copy, Debug)]
pub(super) enum Reading {
    /// The family's objects in the container given, the root when none: what `create` reads.
    Container(Option<Identity>),
    /// The object as it stands.
    Object(Identity),
    /// Whether the family list holds the object: what `destroy` reads.
    Listing(Identity),
}

/// One read of the board, in the form the verb answers with.
#[derive(Debug, PartialEq)]
pub(crate) enum Answer<R> {
    /// The family's own report of the object.
    Shown(R),
    /// Whether the family list holds the object.
    Presence(ObjectPresence),
    /// The family's objects in one container.
    Objects(ObjectList),
}

impl<R: Report + Debug> Standing for Answer<R> {
    fn document(&self) -> serde_json::Value {
        match self {
            Self::Shown(shown) => report::document(shown),
            Self::Presence(presence) => report::document(presence),
            Self::Objects(objects) => report::document(objects),
        }
    }

    fn table(&self, color: bool, out: &mut String) {
        match self {
            Self::Shown(shown) => shown.table(color, out),
            Self::Presence(presence) => presence.table(color, out),
            Self::Objects(objects) => objects.table(color, out),
        }
    }
}

/// A mutating verb's answer and its exit, or its failure.
pub(crate) type Answered<R> = Result<(Answer<R>, Exit), Failure>;

/// An answer is written as the report it holds.
impl<R: Report> Outcome for (Answer<R>, Exit) {
    fn conclude<P>(self, context: &mut Context<'_, P>) -> Exit {
        match self {
            (Answer::Shown(shown), exit) => (shown, exit).conclude(context),
            (Answer::Presence(presence), exit) => (presence, exit).conclude(context),
            (Answer::Objects(objects), exit) => (objects, exit).conclude(context),
        }
    }
}

/// One mutating verb's library entry, as the shared flow runs it.
pub(super) trait Act {
    /// Runs the library's verb on the run `run`, between two reads through `reader`.
    ///
    /// # Errors
    /// The read before could not be taken.
    fn act<R: Reader, M: McControl + WireRead + WireControl, K: KernelControl>(
        self,
        reader: R,
        run: &Run<M, K>,
    ) -> Result<Verdict<R::Value, R::Error>, R::Error>;
}

/// Runs family `F`'s library verb `act` between two reads of the board: what `before` names,
/// then the same again, or the created object after a create; the answer and its exit.
pub(super) fn run<F: ReadBack, A: Act, P: BoardProvider>(
    before: Reading,
    act: A,
    context: &mut Context<'_, P>,
) -> Answered<F::Report> {
    let mut answer = None;
    let _ = context.seat(Mutating::<F, A> {
        before,
        act,
        root: &context.root,
        config: &context.config,
        answer: &mut answer,
    })?;
    answer.expect("a seated board is read")
}

/// The act and its reads, run once the board is seated; it leaves the answer in `answer`.
struct Mutating<'a, F: ReadBack, A> {
    before: Reading,
    act: A,
    root: &'a str,
    config: &'a Path,
    answer: &'a mut Option<Answered<F::Report>>,
}

impl<F: ReadBack, A: Act> BoardVisitor for Mutating<'_, F, A> {
    fn visit<M: McControl + WireRead + WireControl + CaptureSource, K: KernelControl>(
        self,
        run: Run<M, K>,
    ) -> Result<ExitCode, Error> {
        let reads = Reads {
            read: |reading| take::<F, _, _>(&run, reading, self.root, self.config),
            before: self.before,
            missing: Cell::new(None),
        };
        *self.answer = Some(
            self.act
                .act(&reads, &run)
                .map(|verdict| reads.created_standing(verdict))
                .and_then(|verdict| answered(verdict, reads.missing.get(), self.root)),
        );
        Ok(ExitCode::SUCCESS)
    }
}

/// Family reads through `read`, as the library's mutation takes them: an object the family list
/// does not hold is missing, and `missing` keeps its identity for the answer.
struct Reads<Read> {
    read: Read,
    before: Reading,
    missing: Cell<Option<Identity>>,
}

impl<Read> Reads<Read> {
    /// Reads what `reading` names; a presence answer that is not listed is missing.
    fn take<R>(&self, reading: Reading) -> Result<mutation::Reading<Answer<R>>, Failure>
    where
        Read: Fn(Reading) -> Result<Answer<R>, Failure>,
    {
        match (self.read)(reading)? {
            Answer::Presence(presence) if !presence.listed => {
                self.missing.set(Some(presence.id));
                Ok(mutation::Reading::Missing)
            }
            answer => Ok(mutation::Reading::Held(answer)),
        }
    }
}

impl<Read> Reads<Read> {
    /// A failure after a create made its object, whose read after is the container's list, reads
    /// the object the failed act names as its own family reads it, so the answer carries it as it
    /// stands (object-mutations design D2). The list stays when that read fails.
    fn created_standing<R>(
        &self,
        verdict: Verdict<Answer<R>, Failure>,
    ) -> Verdict<Answer<R>, Failure>
    where
        Read: Fn(Reading) -> Result<Answer<R>, Failure>,
    {
        let Verdict::FailedChanged {
            error,
            before,
            after: mutation::Reading::Held(Answer::Objects(list)),
        } = verdict
        else {
            return verdict;
        };
        let listed = mutation::Reading::Held(Answer::Objects(list));
        let after = match error.act.as_ref().map(|act| &act.object) {
            Some(ActObject::Existing(object)) => self
                .take(Reading::Object(Identity::of(*object)))
                .unwrap_or(listed),
            _ => listed,
        };
        Verdict::FailedChanged {
            error,
            before,
            after,
        }
    }
}

impl<R: PartialEq, Read: Fn(Reading) -> Result<Answer<R>, Failure>> Reader for &Reads<Read> {
    type Value = Answer<R>;
    type Error = Failure;

    fn read_before(&self) -> Result<mutation::Reading<Answer<R>>, Failure> {
        self.take(self.before)
    }

    fn read_after(
        &self,
        created: Option<ObjectRef>,
    ) -> Result<mutation::Reading<Answer<R>>, Failure> {
        self.take(created.map_or(self.before, |object| Reading::Object(Identity::of(object))))
    }
}

/// The answer and exit of the library's `verdict` (object-mutations design D5): a done act
/// exits 0, a contradicted one 4; an absent object and a refusal that changed nothing exit 3;
/// a failure that changed the board, or whose read after cannot be taken, exits 4. `missing`
/// is the identity of the last read that found no object.
fn answered<R: Report + Debug + 'static>(
    verdict: Verdict<Answer<R>, Failure>,
    missing: Option<Identity>,
    root: &str,
) -> Answered<R> {
    let missing = || missing.expect("a missing read names its object");
    let shown = |reading| match reading {
        mutation::Reading::Held(answer) => answer,
        mutation::Reading::Missing => Answer::Presence(ObjectPresence {
            id: missing(),
            listed: false,
        }),
    };
    // A refused create has no object to carry; its two lists judge it.
    let standing = |error: ActError, after| match shown(after) {
        Answer::Objects(_) => ErrorReport::from(Reason::of_act(&error, root)),
        object => ErrorReport::from(Reason::of_act(&error, root)).standing(Box::new(object)),
    };
    match verdict {
        Verdict::Done { after } => Ok((shown(after), Exit::Done)),
        Verdict::Contradicted { after } => Ok((shown(after), Exit::Failed)),
        Verdict::Absent => Err(not_found(missing(), root)),
        Verdict::RefusedUnchanged { error, after } => Err(Failure::refused(standing(error, after))),
        Verdict::FailedChanged { error, after, .. } => {
            Err(Failure::while_acting(standing(error, after)))
        }
        Verdict::Unreadable { error: None, read } => Err(read.after_act()),
        Verdict::Unreadable {
            error: Some(error), ..
        } => Err(Failure::while_acting(ErrorReport::from(Reason::of_act(
            &error, root,
        )))),
    }
}

/// Reads what `reading` names for family `F`; an object is read as itself, never one of its
/// interfaces.
fn take<F: ReadBack, M: McControl + WireRead, K: KernelControl>(
    run: &Run<M, K>,
    reading: Reading,
    root: &str,
    config: &Path,
) -> Result<Answer<F::Report>, Failure> {
    let mc = run.mc();
    match reading {
        Reading::Container(container) => {
            let list = ObjectList::read(mc, F::FAMILY, &ListArguments { container })?;
            Ok(Answer::Objects(list))
        }
        Reading::Listing(object) => presence(mc, Identity::of(object.object), root),
        Reading::Object(object) => {
            let object = Identity::of(object.object);
            match F::read_back(run, object, root, config) {
                Ok(Some(shown)) => Ok(Answer::Shown(shown)),
                // A family without a read, or whose read the backend in use does not carry, is
                // answered from its list.
                Ok(None) => presence(mc, object, root),
                Err(failure) if failure.is(not_carried()) => presence(mc, object, root),
                Err(failure) => Err(failure),
            }
        }
    }
}

/// Whether a container under the root container `root` lists `id`.
fn presence<R, M: McControl>(mc: &M, id: Identity, root: &str) -> Result<Answer<R>, Failure> {
    let listed = match held(mc, id, root) {
        Ok(_) => true,
        Err(failure) if failure.is(OBJECT_NOT_FOUND) => false,
        Err(failure) => return Err(failure),
    };
    Ok(Answer::Presence(ObjectPresence { id, listed }))
}

/// The code of an operation the backend in use does not carry.
fn not_carried() -> Code {
    Error::NotCarried { method: "read" }.code()
}

#[cfg(test)]
mod tests {
    //! The mutating verbs' shared flow, on fake families in a table of their own, on the library's
    //! fake board (object-mutations task 1.1).

    use std::cell::Cell;
    use std::process::ExitCode;

    use clap::Parser;
    use dpaa2_api::contract::fake::FakeBackend;
    use dpaa2_api::contract::{ActError, ActVerb, Applied, Primitive, WireControl};
    use dpaa2_api::core::error::Error;
    use dpaa2_api::core::family::Family;
    use dpaa2_api::core::model::{DprcId, ObjectRef};
    use dpaa2_api::core::types::ConstructName;
    use dpaa2_api::families::pool_lifecycle::{ObservedPoolObject, RawLabel};
    use dpaa2_tools::link::Udev;
    use dpaa2_tools::orchestration::mutation::{Accepted, Expectation, Reading, Settled, judge};
    use dpaa2_tools::orchestration::run::Run;
    use dpaa2_trace::SharedExporter;

    use super::super::identity::Identity;
    use super::{Answer, ObjectPresence, answered};
    use crate::board::{BoardProvider, BoardVisitor, SeatFailure};
    use crate::cli::{BackendChoice, GlobalOptions};
    use crate::context::Context;
    use crate::error::exit::Exit;
    use crate::report::Format;
    use crate::report::color::{ColorChoice, TerminalFacts};

    thread_local! {
        /// How many steps the fake families took on the board, on this thread; an act that
        /// was never issued took none.
        static ACTS: Cell<usize> = const { Cell::new(0) };
    }

    /// Takes `step` on the fake board: what it applied, or its refusal.
    fn take<M: WireControl>(mc: &M, step: &Primitive) -> Result<Applied, Error> {
        ACTS.with(|acts| acts.set(acts.get() + 1));
        mc.actuate(step).outcome?
    }

    /// What a fake verb answers with once its act on `object` was taken: the act is left to the
    /// verdict the shared flow reads.
    fn settled(verb: ActVerb, object: Identity) -> Settled {
        Accepted::<()>::new(verb, object.object).left_to_the_verdict()
    }

    /// The refusal every fake act gives when asked to refuse.
    fn refusal() -> Error {
        Error::McStatus { status: 0x4 }
    }

    /// The container `container` names, the root when none.
    fn container(container: Option<Identity>) -> Option<DprcId> {
        container.map(|dprc| DprcId::new(dprc.object.ordinal()))
    }

    /// Creates one object of `family` in `container`, the root when none.
    fn create<M: WireControl>(
        mc: &M,
        family: Family,
        container: Option<Identity>,
    ) -> Result<Identity, Error> {
        let container = container.map_or(FakeBackend::DEFAULT_ROOT, |dprc| {
            DprcId::new(dprc.object.ordinal())
        });
        let step = Primitive::Create {
            family,
            container,
            flags: None,
            shape: None,
        };
        match take(mc, &step)? {
            Applied::Created(object) => Ok(Identity::of(object)),
            Applied::Done => Err(Error::Backend("a create named no object".to_owned())),
        }
    }

    /// Creates one object of `family` in `container`; when `lost`, the object is destroyed again
    /// and the create still reports it, as an accepted create the board does not show.
    fn create_lost<M: WireControl>(
        mc: &M,
        family: Family,
        container: Option<Identity>,
        lost: bool,
    ) -> Result<Identity, Error> {
        let created = create(mc, family, container)?;
        if lost {
            destroy(mc, created)?;
        }
        Ok(created)
    }

    /// Stamps `label` on `object` in the root container.
    fn stamp<M: WireControl>(mc: &M, object: Identity, label: &ConstructName) -> Result<(), Error> {
        let step = Primitive::SetLabel {
            container: FakeBackend::DEFAULT_ROOT,
            object: object.object,
            label: label.clone(),
        };
        take(mc, &step).map(|_| ())
    }

    /// Destroys `object`.
    fn destroy<M: WireControl>(mc: &M, object: Identity) -> Result<(), Error> {
        take(
            mc,
            &Primitive::Destroy {
                object: object.object,
            },
        )
        .map(|_| ())
    }

    mod families {
        use super::super::super::pool::PoolObject;

        crate::report::report! {
            /// What a fake family reads of a pool object.
            #[derive(PartialEq)]
            show Pooled("dpbp", 1) extends PoolObject {}
        }

        /// A family with a `show` and every verb.
        pub(crate) mod dpbp {
            use std::path::Path;

            use dpaa2_api::contract::{
                ActError, ActVerb, KernelControl, McControl, WireControl, WireRead,
            };
            use dpaa2_api::core::error::Error;
            use dpaa2_api::core::family::Family;
            use dpaa2_api::core::model::{DprcId, ObjectRef};
            use dpaa2_api::core::types::ConstructName;
            use dpaa2_tools::orchestration::mutation::{self, Settled};
            use dpaa2_tools::orchestration::run::Run;

            use super::super::super::super::identity::{self, Identity};
            use super::super::super::super::pool::PoolObject;
            use super::super::super::super::verbs::{
                Assign, Bind, Config, Connect, Create, Destroy, Disconnect, List, ListArguments,
                ObjectList, ReadBack, Show, Unassign, Unbind, object_arguments,
            };
            use crate::error::report::Failure;

            pub(crate) const FAMILY: Family = Family::Dpbp;

            pub(crate) struct Objects;

            impl List for Objects {
                type Arguments = ListArguments;
                type Report = ObjectList;

                fn list<M: McControl>(
                    mc: &M,
                    arguments: &ListArguments,
                ) -> Result<ObjectList, Failure> {
                    Ok(ObjectList::read(mc, FAMILY, arguments)?)
                }
            }

            object_arguments!();

            impl Show for Objects {
                type Arguments = ObjectArguments;
                type Report = super::Pooled;

                fn show<M: McControl + WireRead, K: KernelControl>(
                    run: &Run<M, K>,
                    arguments: &ObjectArguments,
                    root: &str,
                    config: &Path,
                ) -> Result<super::Pooled, Failure> {
                    let mc = run.mc();
                    PoolObject::read(mc, arguments.object, root, config)
                        .map(|base| super::Pooled { base })
                }
            }

            impl ReadBack for Objects {
                const FAMILY: Family = FAMILY;
                type Report = super::Pooled;

                fn read_back<M: McControl + WireRead, K: KernelControl>(
                    run: &Run<M, K>,
                    object: Identity,
                    root: &str,
                    config: &Path,
                ) -> Result<Option<super::Pooled>, Failure> {
                    let mc = run.mc();
                    PoolObject::read(mc, object, root, config)
                        .map(|base| Some(super::Pooled { base }))
                }
            }

            #[derive(clap::Args, Clone, Debug)]
            pub(crate) struct CreateArguments {
                #[arg(long, value_parser = identity::of(Family::Dprc))]
                container: Option<Identity>,
                #[arg(long)]
                refuse: bool,
                #[arg(long)]
                lost: bool,
                #[arg(long)]
                part_done: bool,
            }

            impl Create for Objects {
                type Arguments = CreateArguments;
                type Library = Self;

                fn operands(arguments: &CreateArguments) -> Result<CreateArguments, Failure> {
                    Ok(arguments.clone())
                }
            }

            impl mutation::Create for Objects {
                type Operands = CreateArguments;

                fn container(operands: &CreateArguments) -> Option<DprcId> {
                    super::super::container(operands.container)
                }

                fn create<M: McControl + WireRead + WireControl, K: KernelControl>(
                    run: &Run<M, K>,
                    operands: &CreateArguments,
                ) -> Result<(ObjectRef, Settled), ActError> {
                    let mc = run.mc();
                    if operands.refuse {
                        return Err(super::super::refusal().into());
                    }
                    let created =
                        super::super::create_lost(mc, FAMILY, operands.container, operands.lost)?;
                    if operands.part_done {
                        let refusal = super::super::refusal();
                        return Err(ActError::acting(ActVerb::Config, created.object, refusal));
                    }
                    Ok((
                        created.object,
                        super::super::settled(ActVerb::Create, created),
                    ))
                }
            }

            // What every other verb of the family does: stamps the label given, destroys the
            // object when asked to vanish, then refuses when asked to. `--on` names a dpdbg as
            // the object the library verb acts on, in place of the dpbp.
            #[derive(clap::Args, Clone, Debug)]
            pub(crate) struct Acting {
                #[arg(value_name = "OBJECT", value_parser = identity::of(FAMILY))]
                object: Identity,
                #[arg(long, value_parser = identity::of(Family::Dpdbg))]
                on: Option<Identity>,
                #[arg(long)]
                label: Option<ConstructName>,
                #[arg(long)]
                vanish: bool,
                #[arg(long)]
                refuse: bool,
            }

            fn act<M: WireControl>(mc: &M, arguments: &Acting) -> Result<(), Error> {
                if let Some(label) = &arguments.label {
                    super::super::stamp(mc, arguments.object, label)?;
                }
                if arguments.vanish {
                    super::super::destroy(mc, arguments.object)?;
                }
                if arguments.refuse {
                    return Err(super::super::refusal());
                }
                Ok(())
            }

            macro_rules! acting {
                ($($verb:ident::$method:ident),*) => {$(
                    impl $verb for Objects {
                        type Arguments = Acting;
                        type Library = Self;

                        fn operands(arguments: &Acting) -> Result<Acting, Failure> {
                            Ok(arguments.clone())
                        }
                    }

                    impl mutation::$verb for Objects {
                        type Operands = Acting;

                        fn object(operands: &Acting) -> ObjectRef {
                            operands.on.unwrap_or(operands.object).object
                        }

                        fn $method<M: McControl + WireRead + WireControl, K: KernelControl>(
                            run: &Run<M, K>,
                            operands: &Acting,
                        ) -> Result<Settled, ActError> {
                            let mc = run.mc();
                            act(mc, operands)?;
                            let object = operands.on.unwrap_or(operands.object);
                            Ok(super::super::settled(ActVerb::$verb, object))
                        }
                    }
                )*};
            }

            acting!(
                Destroy::destroy,
                Connect::connect,
                Disconnect::disconnect,
                Assign::assign,
                Unassign::unassign,
                Config::config,
                Bind::bind,
                Unbind::unbind
            );
        }

        /// A family with no read: answered from its list.
        pub(crate) mod dpdbg {
            use dpaa2_api::contract::{
                ActError, ActVerb, KernelControl, McControl, WireControl, WireRead,
            };
            use dpaa2_api::core::family::Family;
            use dpaa2_api::core::model::{DprcId, ObjectRef};
            use dpaa2_tools::orchestration::mutation::{self, Settled};
            use dpaa2_tools::orchestration::run::Run;

            use super::super::super::super::identity::{self, Identity};
            use super::super::super::super::verbs::{Create, Destroy, ReadBack};
            use super::super::super::ObjectPresence;
            use crate::error::report::Failure;

            pub(crate) const FAMILY: Family = Family::Dpdbg;

            pub(crate) struct Objects;

            impl ReadBack for Objects {
                const FAMILY: Family = FAMILY;
                type Report = ObjectPresence;
            }

            #[derive(clap::Args, Clone, Debug)]
            pub(crate) struct CreateArguments {
                #[arg(long, value_parser = identity::of(Family::Dprc))]
                container: Option<Identity>,
                #[arg(long)]
                lost: bool,
            }

            impl Create for Objects {
                type Arguments = CreateArguments;
                type Library = Self;

                fn operands(arguments: &CreateArguments) -> Result<CreateArguments, Failure> {
                    Ok(arguments.clone())
                }
            }

            impl mutation::Create for Objects {
                type Operands = CreateArguments;

                fn container(operands: &CreateArguments) -> Option<DprcId> {
                    super::super::container(operands.container)
                }

                fn create<M: McControl + WireRead + WireControl, K: KernelControl>(
                    run: &Run<M, K>,
                    operands: &CreateArguments,
                ) -> Result<(ObjectRef, Settled), ActError> {
                    let mc = run.mc();
                    let created =
                        super::super::create_lost(mc, FAMILY, operands.container, operands.lost)?;
                    Ok((
                        created.object,
                        super::super::settled(ActVerb::Create, created),
                    ))
                }
            }

            // A destroy that is accepted and destroys nothing when asked to keep the object.
            #[derive(clap::Args, Clone, Debug)]
            pub(crate) struct DestroyArguments {
                #[arg(value_name = "OBJECT", value_parser = identity::of(FAMILY))]
                object: Identity,
                #[arg(long)]
                keep: bool,
            }

            impl Destroy for Objects {
                type Arguments = DestroyArguments;
                type Library = Self;

                fn operands(arguments: &DestroyArguments) -> Result<DestroyArguments, Failure> {
                    Ok(arguments.clone())
                }
            }

            impl mutation::Destroy for Objects {
                type Operands = DestroyArguments;

                fn object(operands: &DestroyArguments) -> ObjectRef {
                    operands.object.object
                }

                fn destroy<M: McControl + WireRead + WireControl, K: KernelControl>(
                    run: &Run<M, K>,
                    operands: &DestroyArguments,
                ) -> Result<Settled, ActError> {
                    let mc = run.mc();
                    if !operands.keep {
                        super::super::destroy(mc, operands.object)?;
                    }
                    Ok(super::super::settled(ActVerb::Destroy, operands.object))
                }
            }
        }

        /// A family whose read the backend in use does not carry.
        pub(crate) mod dpcon {
            use std::path::Path;

            use dpaa2_api::contract::{
                ActError, ActVerb, KernelControl, McControl, WireControl, WireRead,
            };
            use dpaa2_api::core::error::Error;
            use dpaa2_api::core::family::Family;
            use dpaa2_api::core::model::ObjectRef;
            use dpaa2_api::core::types::ConstructName;
            use dpaa2_tools::orchestration::mutation::{self, Settled};
            use dpaa2_tools::orchestration::run::Run;

            use super::super::super::super::identity::{self, Identity};
            use super::super::super::super::verbs::{Config, ReadBack};
            use crate::error::report::Failure;

            pub(crate) const FAMILY: Family = Family::Dpcon;

            pub(crate) struct Objects;

            impl ReadBack for Objects {
                const FAMILY: Family = FAMILY;
                type Report = super::Pooled;

                fn read_back<M: McControl + WireRead, K: KernelControl>(
                    _run: &Run<M, K>,
                    _object: Identity,
                    _root: &str,
                    _config: &Path,
                ) -> Result<Option<super::Pooled>, Failure> {
                    Err(Error::NotCarried { method: "read" }.into())
                }
            }

            #[derive(clap::Args, Clone, Debug)]
            pub(crate) struct ConfigArguments {
                #[arg(value_name = "OBJECT", value_parser = identity::of(FAMILY))]
                object: Identity,
                #[arg(long)]
                label: ConstructName,
            }

            impl Config for Objects {
                type Arguments = ConfigArguments;
                type Library = Self;

                fn operands(arguments: &ConfigArguments) -> Result<ConfigArguments, Failure> {
                    Ok(arguments.clone())
                }
            }

            impl mutation::Config for Objects {
                type Operands = ConfigArguments;

                fn object(operands: &ConfigArguments) -> ObjectRef {
                    operands.object.object
                }

                fn config<M: McControl + WireRead + WireControl, K: KernelControl>(
                    run: &Run<M, K>,
                    operands: &ConfigArguments,
                ) -> Result<Settled, ActError> {
                    let mc = run.mc();
                    super::super::stamp(mc, operands.object, &operands.label)?;
                    Ok(super::super::settled(ActVerb::Config, operands.object))
                }
            }
        }
    }

    /// The fake families' own `object` parent, every verb word in one row. Its `assign` and
    /// `unassign` read the object through the product table, so a fake dpbp is read as the
    /// real one is, into the same report.
    mod table {
        use dpaa2_api::core::family::Family;

        use super::super::super::dispatch;
        use super::families;
        use crate::board::BoardProvider;
        use crate::commands::{CommandResult, Outcome};
        use crate::context::Context;

        super::super::super::table::family_table! {
            dpbp: [
                list, show, create, destroy, connect, disconnect, assign, unassign, config, bind,
                unbind,
            ],
            dpcon: [config],
            dpdbg: [create, destroy],
        }
    }

    crate::commands::commands!(Object => table);

    #[derive(Parser, Debug)]
    struct Root {
        #[command(subcommand)]
        command: Command,
    }

    /// A udev no mutating verb reaches.
    struct NoUdev;

    impl Udev for NoUdev {
        fn reload(&self) -> Result<(), Error> {
            panic!("udev was asked to reload");
        }

        fn trigger(&self, _interface: &str, _target: &str) -> Result<(), Error> {
            panic!("udev was asked to trigger");
        }
    }

    /// The fake board: dpbp.4 unlabelled, dpcon.5 and dpdbg.6, all in the root container. The
    /// board holds one debug object, so one without it, on which a dpdbg can be created, holds
    /// dpbp.6 in its place.
    struct Board {
        debug_object: bool,
    }

    impl BoardProvider for Board {
        type Udev = NoUdev;

        fn udev(&self) -> NoUdev {
            NoUdev
        }

        fn seat<V: BoardVisitor>(
            &self,
            root: DprcId,
            _backend: BackendChoice,
            _exporter: Option<SharedExporter>,
            visitor: V,
        ) -> Result<ExitCode, SeatFailure> {
            let row = |family, ordinal| ObservedPoolObject {
                object: ObjectRef::new(family, ordinal),
                label: RawLabel::from(""),
                plugged: true,
                drawn: false,
            };
            let sixth = if self.debug_object {
                Family::Dpdbg
            } else {
                Family::Dpbp
            };
            let board = FakeBackend::new()
                .with_pool_object(FakeBackend::DEFAULT_ROOT, row(Family::Dpbp, 4))
                .with_pool_object(FakeBackend::DEFAULT_ROOT, row(Family::Dpcon, 5))
                .with_pool_object(FakeBackend::DEFAULT_ROOT, row(sixth, 6));
            visitor
                .visit(Run::new(board, FakeBackend::new(), root))
                .map_err(SeatFailure::Command)
        }
    }

    /// What one run gives: its exit, its stdout, its stderr, and how many steps its act took.
    struct Ran {
        exit: Exit,
        stdout: String,
        stderr: String,
        acts: usize,
    }

    /// Runs `object <words>` on the fake board in `format`.
    fn run(format: Format, words: &str) -> Ran {
        run_on(Board { debug_object: true }, format, words)
    }

    /// Runs `object <words>` on `board` in `format`.
    fn run_on(board: Board, format: Format, words: &str) -> Ran {
        let mut arguments = vec!["test", "object"];
        arguments.extend(words.split_whitespace());
        let root = Root::try_parse_from(arguments).unwrap();
        let options = GlobalOptions {
            config: "/no/such/directory/topology.toml".into(),
            root: DprcId::new(1),
            backend: BackendChoice::Auto,
            format,
            color: ColorChoice::Never,
            verbose: 0,
            quiet: false,
            explain: None,
            trace: None,
        };
        let (mut stdout, mut stderr) = (Vec::new(), Vec::new());
        let mut context = Context::new(
            options,
            &TerminalFacts::default(),
            board,
            &mut stdout,
            &mut stderr,
        );
        ACTS.with(|acts| acts.set(0));
        let exit = match root.command.run(&mut context) {
            Ok(exit) => exit,
            Err(failure) => failure.write(format, false, context.stdout, context.stderr),
        };
        Ran {
            exit,
            stdout: String::from_utf8(stdout).unwrap(),
            stderr: String::from_utf8(stderr).unwrap(),
            acts: ACTS.with(Cell::get),
        }
    }

    /// The JSON document a run wrote on stdout.
    fn document(ran: &Ran) -> serde_json::Value {
        serde_json::from_str(&ran.stdout).unwrap()
    }

    /// Asserts a snapshot kept beside the `object` command snapshots, so the floor vets its JSON.
    macro_rules! snapshot {
        ($name:expr, $value:expr) => {
            insta::with_settings!({
                snapshot_path => "../../tests/object/snapshots",
                prepend_module_to_snapshot => false,
            }, {
                insta::assert_snapshot!(concat!("object__read_back__", $name), $value);
            })
        };
    }

    #[test]
    fn every_verb_word_has_a_row_of_its_own() {
        let words: Vec<&str> = table::ROWS
            .iter()
            .flat_map(|(_, verbs)| verbs.iter().copied())
            .collect();
        assert_eq!(
            words,
            [
                "list",
                "show",
                "create",
                "destroy",
                "connect",
                "disconnect",
                "assign",
                "unassign",
                "config",
                "bind",
                "unbind",
                "config",
                "create",
                "destroy",
            ]
        );
    }

    #[test]
    fn a_done_act_answers_with_the_read_after_it() {
        let json = run(Format::Json, "dpbp config dpbp.4 --label spare");
        assert_eq!(
            (json.exit, json.acts, json.stderr.as_str()),
            (Exit::Done, 1, "")
        );
        assert_eq!(document(&json)["label"], "spare");
        snapshot!("done__json", json.stdout);
        let table = run(Format::Table, "dpbp config dpbp.4 --label spare");
        assert_eq!((table.exit, table.stderr.as_str()), (Exit::Done, ""));
        snapshot!("done__table", table.stdout);
    }

    #[test]
    fn every_object_verb_issues_its_act_once_and_reads_back() {
        for verb in [
            "connect",
            "disconnect",
            "assign",
            "unassign",
            "config",
            "bind",
            "unbind",
        ] {
            let ran = run(Format::Json, &format!("dpbp {verb} dpbp.4 --label {verb}"));
            assert_eq!((ran.exit, ran.acts), (Exit::Done, 1), "{verb}");
            assert_eq!(document(&ran)["label"], verb, "{verb}");
        }
    }

    // The object an assign or unassign acts on is read as its own family reads it, here a
    // dpdbg, under a dpbp verb.
    #[test]
    fn an_object_of_another_family_answers_with_its_own_report() {
        for verb in ["assign", "unassign"] {
            let ran = run(Format::Json, &format!("dpbp {verb} dpbp.4 --on dpdbg.6"));
            assert_eq!((ran.exit, ran.stderr.as_str()), (Exit::Done, ""), "{verb}");
            let document = document(&ran);
            assert_eq!(document["kind"], "dpdbg", "{verb}");
            assert_eq!(document["id"], "dpdbg.6", "{verb}");
        }
    }

    #[test]
    fn a_created_object_is_read_as_it_stands() {
        let ran = run(Format::Json, "dpbp create");
        assert_eq!(
            (ran.exit, ran.acts, ran.stderr.as_str()),
            (Exit::Done, 1, "")
        );
        assert_eq!(document(&ran)["kind"], "dpbp");
        snapshot!("create__json", ran.stdout);
    }

    #[test]
    fn a_refused_create_compares_the_lists_and_carries_no_object() {
        let ran = run(Format::Json, "dpbp create --refuse");
        assert_eq!(ran.exit, Exit::Refused);
        let document = document(&ran);
        assert_eq!(document["errors"][0]["code"], "E0400");
        assert!(document.get("standing").is_none(), "{document}");
    }

    #[test]
    fn a_refusal_that_left_the_board_as_it_was_exits_3_with_the_object() {
        let json = run(Format::Json, "dpbp config dpbp.4 --refuse");
        assert_eq!((json.exit, json.acts), (Exit::Refused, 0));
        let document = document(&json);
        assert_eq!(document["errors"][0]["code"], "E0400");
        assert_eq!(document["standing"]["kind"], "dpbp");
        assert_eq!(document["standing"]["label"], serde_json::Value::Null);
        snapshot!("refused_unchanged__json", json.stdout);
        let table = run(Format::Table, "dpbp config dpbp.4 --refuse");
        assert_eq!((table.exit, table.stdout.as_str()), (Exit::Refused, ""));
        snapshot!("refused_unchanged__table", table.stderr);
    }

    #[test]
    fn a_refusal_that_changed_the_board_exits_4_with_the_change() {
        let json = run(Format::Json, "dpbp config dpbp.4 --label spare --refuse");
        assert_eq!((json.exit, json.acts), (Exit::Failed, 1));
        let document = document(&json);
        assert_eq!(document["errors"][0]["code"], "E0400");
        assert_eq!(document["standing"]["label"], "spare");
        snapshot!("refused_changed__json", json.stdout);
        let table = run(Format::Table, "dpbp config dpbp.4 --label spare --refuse");
        assert_eq!((table.exit, table.stdout.as_str()), (Exit::Failed, ""));
        snapshot!("refused_changed__table", table.stderr);
    }

    #[test]
    fn an_absent_object_is_refused_before_any_act() {
        for words in ["dpbp config dpbp.9 --label spare", "dpdbg destroy dpdbg.9"] {
            let ran = run(Format::Json, words);
            assert_eq!((ran.exit, ran.acts), (Exit::Refused, 0), "{words}");
            let document = document(&ran);
            assert_eq!(document["errors"][0]["code"], "E0415", "{words}");
            assert!(document.get("standing").is_none(), "{document}");
        }
        let json = run(Format::Json, "dpbp config dpbp.9 --label spare");
        snapshot!("absent__json", json.stdout);
        let table = run(Format::Table, "dpbp config dpbp.9 --label spare");
        assert_eq!((table.exit, table.acts), (Exit::Refused, 0));
        snapshot!("absent__table", table.stderr);
    }

    #[test]
    fn a_done_act_whose_read_after_fails_exits_4() {
        let json = run(Format::Json, "dpbp config dpbp.4 --vanish");
        assert_eq!((json.exit, json.acts), (Exit::Failed, 1));
        assert_eq!(document(&json)["errors"][0]["code"], "E0415");
        snapshot!("unread__json", json.stdout);
        let table = run(Format::Table, "dpbp config dpbp.4 --vanish");
        assert_eq!((table.exit, table.stdout.as_str()), (Exit::Failed, ""));
        snapshot!("unread__table", table.stderr);
    }

    #[test]
    fn a_family_without_a_read_answers_from_its_list() {
        let without = || Board {
            debug_object: false,
        };
        let created = run_on(without(), Format::Json, "dpdbg create");
        assert_eq!((created.exit, created.acts), (Exit::Done, 1));
        assert_eq!(document(&created)["listed"], true);
        snapshot!("presence_create__json", created.stdout);
        let table = run_on(without(), Format::Table, "dpdbg create");
        snapshot!("presence_create__table", table.stdout);
        let destroyed = run(Format::Json, "dpdbg destroy dpdbg.6");
        assert_eq!((destroyed.exit, destroyed.acts), (Exit::Done, 1));
        assert_eq!(document(&destroyed)["listed"], false);
        snapshot!("presence_destroy__json", destroyed.stdout);
    }

    #[test]
    fn a_destroy_that_still_lists_its_object_exits_4() {
        let ran = run(Format::Json, "dpdbg destroy dpdbg.6 --keep");
        assert_eq!((ran.exit, ran.stderr.as_str()), (Exit::Failed, ""));
        assert_eq!(document(&ran)["listed"], true);
        snapshot!("presence_kept__json", ran.stdout);
        let destroyed = run(Format::Json, "dpbp destroy dpbp.4 --vanish");
        assert_eq!((destroyed.exit, destroyed.acts), (Exit::Done, 1));
        assert_eq!(document(&destroyed)["kind"], "object_presence");
    }

    #[test]
    fn a_read_the_backend_does_not_carry_answers_from_the_list() {
        let ran = run(Format::Json, "dpcon config dpcon.5 --label spare");
        assert_eq!((ran.exit, ran.acts), (Exit::Done, 1));
        let document = document(&ran);
        assert_eq!(document["kind"], "object_presence");
        assert_eq!(document["listed"], true);
    }

    // An answer compared with itself is equal, a changed one is not, and a refused act whose two
    // reads are the same answer exits 3.
    #[test]
    fn a_read_compared_with_itself_is_unchanged() {
        let object = Identity::of(ObjectRef::new(Family::Dpdbg, 6));
        let answer =
            |listed| Answer::<ObjectPresence>::Presence(ObjectPresence { id: object, listed });
        assert_eq!(answer(true), answer(true));
        assert_ne!(answer(true), answer(false));
        let verdict = judge(
            Reading::Held(answer(true)),
            Err(ActError::from(refusal())),
            Ok(Reading::Held(answer(true))),
            Expectation::ShowsEither,
        );
        let failure = answered(verdict, None, "dprc.1").expect_err("a refused act fails");
        let exit = failure.write(Format::Json, false, &mut Vec::new(), &mut Vec::new());
        assert_eq!(exit, Exit::Refused);
    }

    #[test]
    fn an_accepted_create_the_list_does_not_hold_exits_4() {
        let without = Board {
            debug_object: false,
        };
        let ran = run_on(without, Format::Json, "dpdbg create --lost");
        assert_eq!((ran.exit, ran.stderr.as_str()), (Exit::Failed, ""));
        let document = document(&ran);
        assert_eq!(document["kind"], "object_presence");
        assert_eq!(document["listed"], false);
        snapshot!("presence_lost__json", ran.stdout);
    }

    #[test]
    fn a_failure_after_a_create_made_its_object_carries_it_as_it_stands() {
        let ran = run(Format::Json, "dpbp create --part-done");
        assert_eq!((ran.exit, ran.stderr.as_str()), (Exit::Failed, ""));
        let document = document(&ran);
        assert_eq!(document["errors"][0]["act"]["action"], "config");
        assert_eq!(document["standing"]["kind"], "dpbp");
        assert_eq!(document["standing"]["id"], "dpbp.7");
    }

    #[test]
    fn an_accepted_create_whose_object_cannot_be_read_exits_4() {
        let ran = run(Format::Json, "dpbp create --lost");
        assert_eq!(ran.exit, Exit::Failed);
        assert_eq!(document(&ran)["errors"][0]["code"], "E0415");
    }
}
