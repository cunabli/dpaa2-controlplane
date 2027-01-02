//! The verb table: for one family and one action, the typed order of its acts, stated once
//! (ADR-0018 places a family's verb surface here; change typed-orchestration).
//!
//! A verb is a pure typestate value. Each stage names one act and leads to exactly one next
//! stage, so a row admits no other order. A conditional act is an operand the caller passes:
//! its stage stays in the row and is skipped when the operand is off. A verb performs no IO;
//! [`issue`] hands each act to the carrier the caller supplies, and a flow that checks the
//! board between acts drives the [`Stage`]s itself.
//!
//! Until the reconciler labels before it plugs, a pool family has two rows: the ruled one
//! (create, label, then plug when asked) and a legacy one in the reconciler's order today
//! (create, plug, label). The legacy rows go with that flip.
//!
//! The create leads to the label, so a flow cannot take the plug first:
//!
//! ```
//! use dpaa2_api::contract::Applied;
//! use dpaa2_api::core::family::Family;
//! use dpaa2_api::core::model::{DprcId, ObjectRef};
//! use dpaa2_api::core::types::ConstructName;
//! use dpaa2_api::families::verbs::{DpbpCreate, DpbpLabel, Stage};
//! let verb = DpbpCreate::new(DprcId::new(2), &ConstructName::from("pool"), true);
//! let object = ObjectRef::new(Family::Dpbp, 4);
//! let _label: DpbpLabel = verb.landed(Applied::Created(object)).unwrap();
//! ```
//!
//! ```compile_fail
//! use dpaa2_api::contract::Applied;
//! use dpaa2_api::core::family::Family;
//! use dpaa2_api::core::model::{DprcId, ObjectRef};
//! use dpaa2_api::core::types::ConstructName;
//! use dpaa2_api::families::verbs::{DpbpCreate, DpbpPlug, Stage};
//! let verb = DpbpCreate::new(DprcId::new(2), &ConstructName::from("pool"), true);
//! let object = ObjectRef::new(Family::Dpbp, 4);
//! // A plug before the label leaves an object the next read cannot tell as ours (ADR-0010).
//! let _plug: DpbpPlug = verb.landed(Applied::Created(object)).unwrap();
//! ```

use crate::contract::{Act, Applied, CreateShape, Primitive};
use crate::core::error::Error;
use crate::core::model::{DprcId, Endpoint, ObjectRef};
use crate::core::types::ConstructName;
use crate::families::dpdcei::DpdceiCfg;
use crate::families::dpdmai::DpdmaiCfg;
use crate::families::dpdmux::DpdmuxCfg;
use crate::families::dpio::{DpioCfg, Priorities};
use crate::families::dpni::DpniCfg;
use crate::families::dpseci::DpseciCfg;
use crate::families::dpsw::DpswCfg;

/// A create verb before its create act lands: its operands.
#[derive(Debug, Clone)]
struct Asked {
    container: DprcId,
    shape: CreateShape,
    label: ConstructName,
    plug: bool,
}

/// A create verb after its create act landed: the created object and the operands left.
#[derive(Debug, Clone)]
struct Created {
    container: DprcId,
    object: ObjectRef,
    label: ConstructName,
    plug: bool,
}

/// An act that follows a create, on the created object in its container.
#[derive(Debug, Clone, Copy)]
enum Leg {
    Label,
    Plug,
}

impl Created {
    fn act(&self, leg: Leg) -> Act {
        Act::Command(match leg {
            Leg::Label => Primitive::SetLabel {
                container: self.container,
                object: self.object,
                label: self.label.clone(),
            },
            Leg::Plug => Primitive::SetPlugged {
                container: self.container,
                object: self.object,
                plugged: true,
            },
        })
    }

    fn wants(&self, leg: Leg) -> bool {
        match leg {
            Leg::Label => true,
            Leg::Plug => self.plug,
        }
    }
}

/// The act that failed, the object the verb had created before it, and the cause.
#[derive(Debug)]
pub struct VerbFailure {
    /// The act the carrier refused or failed to carry, boxed to keep the error small.
    pub act: Box<Act>,
    /// The object an earlier create act made, `None` when the create itself failed.
    pub created: Option<ObjectRef>,
    /// The acts of the verb that landed before the failed one, in order.
    pub landed: Vec<Act>,
    /// The error as the carrier raised it.
    pub cause: Error,
}

// A verb that stopped after its create landed keeps the failed act and the object it left, so
// the journal and the error can name them; any other failure is its bare cause.
impl From<VerbFailure> for Error {
    fn from(failure: VerbFailure) -> Self {
        if failure.created.is_some() {
            Self::Stopped(Box::new(failure))
        } else {
            failure.cause
        }
    }
}

/// One stage of a verb: the act it names, and the stage that act leads to.
pub trait Stage: Sized {
    /// The stage after this stage's act.
    type Next: Issue;

    /// The act this stage names.
    fn act(&self) -> Act;

    /// Whether the caller asked for this stage's act; a stage it did not ask for is passed
    /// over with nothing carried.
    fn wanted(&self) -> bool;

    /// The object the verb's create act made, `None` before it lands.
    fn created(&self) -> Option<ObjectRef>;

    /// The next stage, from what this stage's act did ([`Applied::Done`] when it was passed
    /// over).
    ///
    /// # Errors
    /// A create act that named no object.
    fn landed(self, applied: Applied) -> Result<Self::Next, Error>;
}

/// A verb [`issue`] can run to its end.
pub trait Issue {
    /// What the verb hands back once its acts have landed: the created object for a create.
    type Output;

    /// Hands the remaining acts to `carry` in order and returns the verb's output.
    ///
    /// # Errors
    /// The first act that failed.
    fn issue<C: FnMut(&Act) -> Result<Applied, Error>>(
        self,
        carry: &mut C,
    ) -> Result<Self::Output, VerbFailure>;
}

/// A create verb whose acts have all landed.
#[derive(Debug)]
pub struct Done(Created);

impl Issue for Done {
    type Output = ObjectRef;

    fn issue<C: FnMut(&Act) -> Result<Applied, Error>>(
        self,
        _carry: &mut C,
    ) -> Result<ObjectRef, VerbFailure> {
        Ok(self.0.object)
    }
}

/// A verb with no created object whose acts have all landed.
#[derive(Debug)]
pub struct Linked;

impl Issue for Linked {
    type Output = ();

    fn issue<C: FnMut(&Act) -> Result<Applied, Error>>(
        self,
        _carry: &mut C,
    ) -> Result<(), VerbFailure> {
        Ok(())
    }
}

impl<S: Stage> Issue for S {
    type Output = <S::Next as Issue>::Output;

    fn issue<C: FnMut(&Act) -> Result<Applied, Error>>(
        self,
        carry: &mut C,
    ) -> Result<Self::Output, VerbFailure> {
        let act = self.act();
        let created = self.created();
        let wanted = self.wanted();
        let outcome = if wanted {
            carry(&act)
        } else {
            Ok(Applied::Done)
        };
        match outcome.and_then(|applied| self.landed(applied)) {
            Ok(next) => next.issue(carry).map_err(|mut failure| {
                if wanted {
                    failure.landed.insert(0, act);
                }
                failure
            }),
            Err(cause) => Err(VerbFailure {
                act: Box::new(act),
                created,
                landed: Vec::new(),
                cause,
            }),
        }
    }
}

/// Sends `verb`'s acts through `carry`, in the one order its type allows, and returns the
/// created object.
///
/// # Errors
/// The first act that failed; the acts before it are not undone.
pub fn issue<V: Issue>(
    verb: V,
    mut carry: impl FnMut(&Act) -> Result<Applied, Error>,
) -> Result<V::Output, VerbFailure> {
    verb.issue(&mut carry)
}

// One stage per leg: `$stage` names the `$leg` act on the created object and leads to `$next`.
macro_rules! legs {
    ($stage:ident : $leg:ident, $next:ident : $next_leg:ident $(, $rest:ident : $rest_leg:ident)*) => {
        legs!(@stage $stage, $leg, $next);
        legs!($next : $next_leg $(, $rest : $rest_leg)*);
    };
    ($stage:ident : $leg:ident) => {
        legs!(@stage $stage, $leg, Done);
    };
    (@stage $stage:ident, $leg:ident, $next:ident) => {
        #[doc = concat!("The ", stringify!($leg), " stage of a create verb.")]
        #[derive(Debug)]
        pub struct $stage(Created);

        impl Stage for $stage {
            type Next = $next;
            fn act(&self) -> Act {
                self.0.act(Leg::$leg)
            }
            fn wanted(&self) -> bool {
                self.0.wants(Leg::$leg)
            }
            fn created(&self) -> Option<ObjectRef> {
                Some(self.0.object)
            }
            fn landed(self, _applied: Applied) -> Result<$next, Error> {
                Ok($next(self.0))
            }
        }
    };
}

// One row per family action: the verb, its operands, its create shape, whether it plugs, then
// its legs in the order the row states.
macro_rules! create_verbs {
    ($(
        $(#[$doc:meta])*
        $verb:ident { $($operand:ident : $type:ty),* } shape $shape:expr, plugged $plug:expr;
        then $first:ident : $first_leg:ident $(, $stage:ident : $leg:ident)*;
    )*) => {$(
        $(#[$doc])*
        #[derive(Debug)]
        pub struct $verb(Asked);

        impl $verb {
            /// The verb, before any act.
            #[must_use]
            pub fn new(container: DprcId, label: &ConstructName $(, $operand: $type)*) -> Self {
                Self(Asked {
                    container,
                    shape: $shape,
                    label: label.clone(),
                    plug: $plug,
                })
            }
        }

        impl Stage for $verb {
            type Next = $first;
            fn act(&self) -> Act {
                Act::Command(Primitive::Create {
                    family: self.0.shape.family(),
                    container: self.0.container,
                    flags: None,
                    shape: Some(self.0.shape.clone()),
                })
            }
            fn wanted(&self) -> bool {
                true
            }
            fn created(&self) -> Option<ObjectRef> {
                None
            }
            fn landed(self, applied: Applied) -> Result<$first, Error> {
                let Applied::Created(object) = applied else {
                    return Err(Error::Backend(format!(
                        "the {} create named no object",
                        self.0.shape.family().as_str()
                    )));
                };
                Ok($first(Created {
                    container: self.0.container,
                    object,
                    label: self.0.label,
                    plug: self.0.plug,
                }))
            }
        }

        legs!($first : $first_leg $(, $stage : $leg)*);
    )*};
}

create_verbs! {
    /// dpbp create: create, label, then plug when asked (label before plug, ADR-0010).
    DpbpCreate { plug: bool } shape CreateShape::Dpbp, plugged plug;
    then DpbpLabel: Label, DpbpPlug: Plug;

    /// The reconciler's dpbp create until it labels before it plugs: create, plug, label.
    LegacyDpbpCreate {} shape CreateShape::Dpbp, plugged true;
    then LegacyDpbpPlug: Plug, LegacyDpbpLabel: Label;

    /// dpni create: create, label, then plug when asked (label before plug, ADR-0010).
    DpniCreate { cfg: DpniCfg, plug: bool } shape CreateShape::Dpni(cfg), plugged plug;
    then DpniLabel: Label, DpniPlug: Plug;

    /// dpmcp create: create, label, then plug when asked (label before plug, ADR-0010).
    DpmcpCreate { plug: bool } shape CreateShape::Dpmcp, plugged plug;
    then DpmcpLabel: Label, DpmcpPlug: Plug;

    /// The reconciler's dpmcp create until it labels before it plugs: create, plug, label.
    LegacyDpmcpCreate {} shape CreateShape::Dpmcp, plugged true;
    then LegacyDpmcpPlug: Plug, LegacyDpmcpLabel: Label;

    /// dpcon create: create, label, then plug when asked (label before plug, ADR-0010).
    DpconCreate { priorities: Priorities, plug: bool } shape CreateShape::Dpcon(priorities),
        plugged plug;
    then DpconLabel: Label, DpconPlug: Plug;

    /// The reconciler's dpcon create until it labels before it plugs: create, plug, label.
    LegacyDpconCreate { priorities: Priorities } shape CreateShape::Dpcon(priorities),
        plugged true;
    then LegacyDpconPlug: Plug, LegacyDpconLabel: Label;

    /// dpio create: create, label, then plug when asked (label before plug, ADR-0010).
    DpioCreate { cfg: DpioCfg, plug: bool } shape CreateShape::Dpio(cfg), plugged plug;
    then DpioLabel: Label, DpioPlug: Plug;

    /// The reconciler's dpio create until it labels before it plugs: create, plug, label.
    LegacyDpioCreate { cfg: DpioCfg } shape CreateShape::Dpio(cfg), plugged true;
    then LegacyDpioPlug: Plug, LegacyDpioLabel: Label;

    /// dpseci create: create, label, then plug when asked (label before plug, ADR-0010).
    DpseciCreate { cfg: DpseciCfg, plug: bool } shape CreateShape::Dpseci(cfg), plugged plug;
    then DpseciLabel: Label, DpseciPlug: Plug;

    /// The reconciler's dpseci create until it labels before it plugs: create, plug, label.
    LegacyDpseciCreate { cfg: DpseciCfg } shape CreateShape::Dpseci(cfg), plugged true;
    then LegacyDpseciPlug: Plug, LegacyDpseciLabel: Label;

    /// dpsw create: create, then label; a switch is never plugged.
    DpswCreate { cfg: DpswCfg } shape CreateShape::Dpsw(cfg), plugged false;
    then DpswLabel: Label;

    /// dpdmux create: create, then label; a demux is never plugged.
    DpdmuxCreate { cfg: DpdmuxCfg } shape CreateShape::Dpdmux(cfg), plugged false;
    then DpdmuxLabel: Label;

    /// dpci create: create, then label; a dpci is plugged by its connect, never by its create.
    DpciCreate { priorities: crate::families::dpci::Priorities }
        shape CreateShape::Dpci(priorities), plugged false;
    then DpciLabel: Label;

    /// dpdcei create: create, label, then plug when asked (label before plug, ADR-0010).
    DpdceiCreate { cfg: DpdceiCfg, plug: bool } shape CreateShape::Dpdcei(cfg), plugged plug;
    then DpdceiLabel: Label, DpdceiPlug: Plug;

    /// dpdmai create: create, label, then plug when asked (label before plug, ADR-0010).
    DpdmaiCreate { cfg: DpdmaiCfg, plug: bool } shape CreateShape::Dpdmai(cfg), plugged plug;
    then DpdmaiLabel: Label, DpdmaiPlug: Plug;

    /// dprtc create: create, label, then plug when asked (label before plug, ADR-0010).
    DprtcCreate { plug: bool } shape CreateShape::Dprtc, plugged plug;
    then DprtcLabel: Label, DprtcPlug: Plug;

    /// dpdbg create: create, label, then plug when asked (label before plug, ADR-0010).
    DpdbgCreate { plug: bool } shape CreateShape::Dpdbg, plugged plug;
    then DpdbgLabel: Label, DpdbgPlug: Plug;
}

/// The operands of a dpni connect: the container that plugs the dpni and connects it.
#[derive(Debug, Clone)]
struct Link {
    container: DprcId,
    dpni: ObjectRef,
    dpmac: ObjectRef,
}

/// A dpni connect before its plug act: plug the dpni in its container, then connect it.
#[derive(Debug)]
pub struct DpniConnect(Link);

impl DpniConnect {
    /// The verb, before any act.
    #[must_use]
    pub fn new(container: DprcId, dpni: ObjectRef, dpmac: ObjectRef) -> Self {
        Self(Link {
            container,
            dpni,
            dpmac,
        })
    }
}

impl Stage for DpniConnect {
    type Next = DpniLink;

    fn act(&self) -> Act {
        Act::Command(Primitive::SetPlugged {
            container: self.0.container,
            object: self.0.dpni,
            plugged: true,
        })
    }

    fn wanted(&self) -> bool {
        true
    }

    fn created(&self) -> Option<ObjectRef> {
        None
    }

    fn landed(self, _applied: Applied) -> Result<DpniLink, Error> {
        Ok(DpniLink(self.0))
    }
}

/// A dpni connect after its plug landed: the connect act remains.
#[derive(Debug)]
pub struct DpniLink(Link);

impl Stage for DpniLink {
    type Next = Linked;

    fn act(&self) -> Act {
        Act::Command(Primitive::Connect {
            ancestor: self.0.container,
            a: Endpoint::new(self.0.dpni, None),
            b: Endpoint::new(self.0.dpmac, None),
        })
    }

    fn wanted(&self) -> bool {
        true
    }

    fn created(&self) -> Option<ObjectRef> {
        None
    }

    fn landed(self, _applied: Applied) -> Result<Linked, Error> {
        Ok(Linked)
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use super::*;
    use crate::contract::fake::FakeBackend;
    use crate::contract::{KernelControl, KernelWrite};
    use crate::core::family::Family;

    const CHILD: DprcId = DprcId::new(3);

    fn label() -> ConstructName {
        ConstructName::from("pool")
    }

    /// Carries every act, naming `dpbp.9` for a create, and keeps each act in order.
    fn board(acts: &RefCell<Vec<Act>>) -> impl FnMut(&Act) -> Result<Applied, Error> + '_ {
        |act| {
            acts.borrow_mut().push(act.clone());
            Ok(match act {
                Act::Command(Primitive::Create { family, .. }) => {
                    Applied::Created(ObjectRef::new(*family, 9))
                }
                _ => Applied::Done,
            })
        }
    }

    fn create() -> Act {
        Act::Command(Primitive::Create {
            family: Family::Dpbp,
            container: CHILD,
            flags: None,
            shape: Some(CreateShape::Dpbp),
        })
    }

    fn set_label() -> Act {
        Act::Command(Primitive::SetLabel {
            container: CHILD,
            object: ObjectRef::new(Family::Dpbp, 9),
            label: label(),
        })
    }

    fn plug() -> Act {
        Act::Command(Primitive::SetPlugged {
            container: CHILD,
            object: ObjectRef::new(Family::Dpbp, 9),
            plugged: true,
        })
    }

    // The verb table: each dpbp row's acts, in the row's order.
    #[test]
    fn each_dpbp_row_issues_its_acts_in_its_order() {
        let legacy = RefCell::default();
        let object = issue(LegacyDpbpCreate::new(CHILD, &label()), board(&legacy)).expect("legacy");
        assert_eq!(object, ObjectRef::new(Family::Dpbp, 9));
        assert_eq!(legacy.into_inner(), vec![create(), plug(), set_label()]);

        let ruled = RefCell::default();
        issue(DpbpCreate::new(CHILD, &label(), true), board(&ruled)).expect("ruled");
        assert_eq!(ruled.into_inner(), vec![create(), set_label(), plug()]);

        let unplugged = RefCell::default();
        issue(DpbpCreate::new(CHILD, &label(), false), board(&unplugged)).expect("unplugged");
        assert_eq!(unplugged.into_inner(), vec![create(), set_label()]);
    }

    #[test]
    fn a_failed_leg_names_its_act_and_the_created_object() {
        let carried = board_refusing(plug());
        let failure = issue(LegacyDpbpCreate::new(CHILD, &label()), carried)
            .expect_err("the plug is refused");
        assert_eq!(*failure.act, plug());
        assert_eq!(failure.created, Some(ObjectRef::new(Family::Dpbp, 9)));
        assert!(matches!(failure.cause, Error::McStatus { status: 0x8 }));
    }

    #[test]
    fn a_failed_leg_lists_the_acts_that_landed_and_stops_the_error_on_the_object() {
        let failure = issue(
            DpbpCreate::new(CHILD, &label(), true),
            board_refusing(plug()),
        )
        .expect_err("the plug is refused");
        assert_eq!(failure.landed, vec![create(), set_label()]);
        let Error::Stopped(stopped) = Error::from(failure) else {
            panic!("a verb that created its object stops on it");
        };
        assert_eq!(stopped.created, Some(ObjectRef::new(Family::Dpbp, 9)));
        assert!(matches!(stopped.cause, Error::McStatus { status: 0x8 }));

        let refused = issue(
            DpbpCreate::new(CHILD, &label(), true),
            board_refusing(create()),
        )
        .expect_err("the create is refused");
        assert_eq!(refused.landed, Vec::new());
        assert!(matches!(
            Error::from(refused),
            Error::McStatus { status: 0x8 }
        ));
    }

    #[test]
    fn a_failed_create_names_no_object() {
        let carried = board_refusing(create());
        let failure = issue(DpbpCreate::new(CHILD, &label(), true), carried)
            .expect_err("the create is refused");
        assert_eq!(*failure.act, create());
        assert_eq!(failure.created, None);
    }

    #[test]
    fn a_create_that_names_no_object_stops_the_verb() {
        let acts = RefCell::new(Vec::new());
        let failure = issue(DpbpCreate::new(CHILD, &label(), true), |act: &Act| {
            acts.borrow_mut().push(act.clone());
            Ok(Applied::Done)
        })
        .expect_err("no object");
        assert_eq!(*failure.act, create());
        assert!(matches!(failure.cause, Error::Backend(_)));
        assert_eq!(acts.into_inner(), vec![create()]);
    }

    // The fake board carries a verb's acts through its own single commands.
    #[test]
    fn the_fake_board_lists_a_dpbp_its_acts_made() {
        let fake = FakeBackend::new();
        let object = issue(
            DpbpCreate::new(FakeBackend::DEFAULT_ROOT, &label(), true),
            |act: &Act| {
                use crate::contract::WireControl;
                fake.actuate(act.as_command()?).outcome?
            },
        )
        .expect("created");
        let rows =
            crate::contract::McControl::observe_pool(&fake, None, Family::Dpbp).expect("listing");
        let row = rows
            .iter()
            .find(|row| row.object == object)
            .expect("listed");
        assert!(row.plugged);
        assert_eq!(row.label.as_str(), "pool");
    }

    #[test]
    fn a_kernel_write_is_carried_by_its_one_method_and_never_on_the_wire() {
        let fake = FakeBackend::new();
        let child = crate::contract::McControl::dprc_create(
            &fake,
            FakeBackend::DEFAULT_ROOT,
            crate::families::dprc::Options::DEFAULT,
            &label(),
        )
        .expect("child");
        KernelWrite::VfioSetOverride(child)
            .carry(&fake)
            .expect("override");
        assert_eq!(
            fake.driver_override(child).expect("read").as_deref(),
            Some(crate::families::dprc::VFIO_FSL_MC_DRIVER)
        );
        let act = Act::Kernel(KernelWrite::VfioBind(child));
        assert!(matches!(act.as_command(), Err(Error::NotCarried { .. })));
    }

    /// [`board`], but refusing `refused` with the MC no-space status.
    fn board_refusing(refused: Act) -> impl FnMut(&Act) -> Result<Applied, Error> {
        move |act| {
            if *act == refused {
                return Err(Error::McStatus { status: 0x8 });
            }
            Ok(match act {
                Act::Command(Primitive::Create { family, .. }) => {
                    Applied::Created(ObjectRef::new(*family, 9))
                }
                _ => Applied::Done,
            })
        }
    }
}
