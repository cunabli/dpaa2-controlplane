//! The container family's object verbs: create, destroy, assign, unassign, config, bind and
//! unbind (object-mutations design D1; object-mutations design D3).
//!
//! Each verb issues its acts in order and stops at the first failure; nothing is undone
//! (object-mutations design D4). Each accepted act is checked against the board before the
//! next (object-mutations design D5).

use dpaa2_api::contract::{
    ActError, ActVerb, Acting, KernelControl, McControl, WireControl, WireRead,
};
use dpaa2_api::core::error::Error;
use dpaa2_api::core::family::Family;
use dpaa2_api::core::model::{DprcId, ObjectRef};
use dpaa2_api::core::types::ConstructName;
use dpaa2_api::families::dprc::{self, VfioBind};
use dpaa2_api::families::pool_lifecycle::{RawDriver, RawLabel};
use dpaa2_api::intent::compiled::BindingRegime;

use crate::orchestration::mutation::command::{
    Created, Destroyed, Labelled, Released, held_for, nothing_asked, placement, plug_admitted,
    released,
};
use crate::orchestration::mutation::{
    Accepted, Assign, Bind, Config, Create, Destroy, Finding, Settled, Shown, Unassign, Unbind,
};
use crate::orchestration::run::Run;

/// The container family, `dprc`.
pub struct Containers;

/// What a container create acts with.
pub struct CreateOperands {
    /// The container the new one is created in; `None` for the root.
    pub parent: Option<DprcId>,
    /// The label the new container is stamped with.
    pub label: ConstructName,
    /// The new container's options; the library default is [`dprc::Options::DEFAULT`].
    pub options: dprc::Options,
}

/// What a container destroy acts with.
pub struct DestroyOperands {
    /// The container to destroy.
    pub container: DprcId,
}

/// What an assign acts with: a move, a plug, or both in one call.
pub struct AssignOperands {
    /// The object to assign, of any family.
    pub object: ObjectRef,
    /// The container the object moves into; `None` leaves it where it stands.
    pub to: Option<DprcId>,
    /// The plugged state to set; `None` leaves it as it stands.
    pub plugged: Option<bool>,
}

/// What an unassign acts with.
pub struct UnassignOperands {
    /// The object to return to the root container.
    pub object: ObjectRef,
    /// The container that holds the object now.
    pub from: DprcId,
}

/// What a container config acts with; each attribute is set only when given.
pub struct ConfigOperands {
    /// The container to configure.
    pub container: DprcId,
    /// The label to stamp.
    pub label: Option<ConstructName>,
    /// The lock to set.
    pub locked: Option<bool>,
}

/// What a container bind acts with.
pub struct BindOperands {
    /// The container to bind.
    pub container: DprcId,
    /// The driver to bind it to: the VFIO driver for a userspace consumer, else the kernel's.
    pub driver: BindingRegime,
}

/// What a container unbind acts with.
pub struct UnbindOperands {
    /// The container to take from its driver.
    pub container: DprcId,
}

fn container_object(container: DprcId) -> ObjectRef {
    ObjectRef::new(Family::Dprc, container.into_inner())
}

/// What an assign leaves: the object held and plugged as asked.
struct Placed;
/// What an unassign leaves: the object back in the root.
struct Returned;
/// What a lock set leaves: nothing a backend reads back.
struct Locked;
/// What a kernel bind leaves: the kernel container driver bound.
struct BoundToKernel;
/// What a driver override leaves: the VFIO driver named as the override.
struct Overridden;
/// What a VFIO bind leaves: the VFIO driver bound.
struct BoundToVfio;

impl Create for Containers {
    type Operands = CreateOperands;

    fn container(operands: &CreateOperands) -> Option<DprcId> {
        operands.parent
    }

    fn create<M: McControl + WireRead + WireControl, K: KernelControl>(
        run: &Run<M, K>,
        operands: &CreateOperands,
    ) -> Result<(ObjectRef, Settled), ActError> {
        let created = container_object(Acting::new(run.mc()).dprc_create(
            operands.parent.unwrap_or(run.root()),
            operands.options,
            &operands.label,
        )?);
        let settled = Accepted::<Created>::new(ActVerb::Create, created).left_to_the_verdict();
        Ok((created, settled))
    }
}

impl Destroy for Containers {
    type Operands = DestroyOperands;

    fn object(operands: &DestroyOperands) -> ObjectRef {
        container_object(operands.container)
    }

    fn destroy<M: McControl + WireRead + WireControl, K: KernelControl>(
        run: &Run<M, K>,
        operands: &DestroyOperands,
    ) -> Result<Settled, ActError> {
        Acting::new(run.mc()).dprc_destroy(operands.container)?;
        let object = container_object(operands.container);
        Ok(Accepted::<Destroyed>::new(ActVerb::Destroy, object).left_to_the_verdict())
    }
}

impl Assign for Containers {
    type Operands = AssignOperands;

    fn object(operands: &AssignOperands) -> ObjectRef {
        operands.object
    }

    // One call carries both operands as given; a backend that cannot carry them at once
    // refuses it itself (object-mutations design D1).
    fn assign<M: McControl + WireRead + WireControl, K: KernelControl>(
        run: &Run<M, K>,
        operands: &AssignOperands,
    ) -> Result<Settled, ActError> {
        let object = operands.object;
        let (holder, _) = held_for(ActVerb::Assign, run, object)?;
        if operands.plugged == Some(true) {
            let container = Some(operands.to.unwrap_or(holder));
            plug_admitted(run, object.family(), container, Some(object))
                .map_err(|cause| ActError::preparing(ActVerb::Assign, object, cause))?;
        }
        Acting::new(run.mc()).dprc_assign(holder, object, operands.to, operands.plugged)?;
        Accepted::<Placed>::new(ActVerb::Assign, object)
            .check(placement(run, object, operands.to, operands.plugged))
            .map(Shown::settled)
    }
}

impl Unassign for Containers {
    type Operands = UnassignOperands;

    fn object(operands: &UnassignOperands) -> ObjectRef {
        operands.object
    }

    fn unassign<M: McControl + WireRead + WireControl, K: KernelControl>(
        run: &Run<M, K>,
        operands: &UnassignOperands,
    ) -> Result<Settled, ActError> {
        let object = operands.object;
        let root = run.root();
        Acting::new(run.mc()).dprc_unassign(root, operands.from, object)?;
        Accepted::<Returned>::new(ActVerb::Unassign, object)
            .check(placement(run, object, Some(root), None))
            .map(Shown::settled)
    }
}

impl Config for Containers {
    type Operands = ConfigOperands;

    fn object(operands: &ConfigOperands) -> ObjectRef {
        container_object(operands.container)
    }

    fn config<M: McControl + WireRead + WireControl, K: KernelControl>(
        run: &Run<M, K>,
        operands: &ConfigOperands,
    ) -> Result<Settled, ActError> {
        let container = operands.container;
        let object = container_object(container);
        let acting = Acting::new(run.mc());
        let labelled = operands
            .label
            .as_ref()
            .map(|label| {
                acting.dprc_set_label(container, label)?;
                Accepted::<Labelled>::new(ActVerb::Config, object)
                    .check(container_label(run.mc(), container, label))
                    .map(Shown::settled)
            })
            .transpose()?;
        // No backend reads the lock back (object-mutations design D2).
        let locked = operands
            .locked
            .map(|locked| {
                acting.dprc_set_locked(container, locked)?;
                Ok::<_, ActError>(Accepted::<Locked>::new(ActVerb::Config, object).not_readable())
            })
            .transpose()?;
        locked.or(labelled).ok_or_else(|| nothing_asked(object))
    }
}

/// Whether `container` reads the label `label`.
fn container_label<M: McControl + ?Sized>(
    mc: &M,
    container: DprcId,
    label: &ConstructName,
) -> Result<Finding, Error> {
    let read = mc
        .observe_container(container)?
        .map(|observed| observed.label);
    if read.as_ref() == Some(label) {
        return Ok(Finding::Shows);
    }
    Ok(Finding::Differs(Error::LabelNotTaken {
        object: container_object(container),
        asked: label.clone(),
        read: RawLabel::from(read.as_ref().map_or("", ConstructName::as_str)),
    }))
}

/// Whether `container` reads bound to the driver of `regime`.
fn driver_reads<K: KernelControl + ?Sized>(
    kernel: &K,
    container: DprcId,
    regime: BindingRegime,
) -> Result<Finding, Error> {
    let read = kernel.bound_driver(container)?;
    if read.as_ref().map(RawDriver::as_str) == Some(regime.driver()) {
        return Ok(Finding::Shows);
    }
    Ok(Finding::Differs(Error::DriverNotTaken {
        dprc: container,
        asked: regime,
    }))
}

/// Whether `container` reads the VFIO driver as its override.
fn override_reads<K: KernelControl + ?Sized>(
    kernel: &K,
    container: DprcId,
) -> Result<Finding, Error> {
    let read = kernel.driver_override(container)?;
    if read.as_deref() == Some(BindingRegime::VfioConsumer.driver()) {
        return Ok(Finding::Shows);
    }
    Ok(Finding::Differs(Error::DriverOverrideNotTaken {
        dprc: container,
        asked: BindingRegime::VfioConsumer,
    }))
}

/// The VFIO bind, which takes the shown override: it cannot be sent before the override is
/// shown (models/orchestration/mutation.qnt invariant (h)).
fn bind_to_vfio<K: KernelControl>(
    kernel: &K,
    container: DprcId,
    _overridden: &Shown<Overridden>,
) -> Result<Settled, ActError> {
    Acting::new(kernel).vfio_bind(container)?;
    Accepted::<BoundToVfio>::new(ActVerb::Bind, container_object(container))
        .check(driver_reads(kernel, container, BindingRegime::VfioConsumer))
        .map(Shown::settled)
}

impl Bind for Containers {
    type Operands = BindOperands;

    fn object(operands: &BindOperands) -> ObjectRef {
        container_object(operands.container)
    }

    // The VFIO bind is the one verb of two calls: the override, then the bind
    // (object-mutations design D4).
    fn bind<M: McControl + WireRead + WireControl, K: KernelControl>(
        run: &Run<M, K>,
        operands: &BindOperands,
    ) -> Result<Settled, ActError> {
        let kernel = run.kernel();
        let container = operands.container;
        let object = container_object(container);
        let acting = Acting::new(kernel);
        match operands.driver {
            BindingRegime::KernelDriven => {
                acting.dprc_kernel_bind(container)?;
                Accepted::<BoundToKernel>::new(ActVerb::Bind, object)
                    .check(driver_reads(kernel, container, BindingRegime::KernelDriven))
                    .map(Shown::settled)
            }
            BindingRegime::VfioConsumer => {
                acting.vfio_set_override(container)?;
                let overridden = Accepted::<Overridden>::new(ActVerb::Bind, object)
                    .check(override_reads(kernel, container))?;
                bind_to_vfio(kernel, container, &overridden)
            }
        }
    }
}

impl Unbind for Containers {
    type Operands = UnbindOperands;

    fn object(operands: &UnbindOperands) -> ObjectRef {
        container_object(operands.container)
    }

    // The VFIO driver is left through its own unbind, which also clears the override; any
    // other driver, or none, through the generic release.
    fn unbind<M: McControl + WireRead + WireControl, K: KernelControl>(
        run: &Run<M, K>,
        operands: &UnbindOperands,
    ) -> Result<Settled, ActError> {
        let kernel = run.kernel();
        let object = container_object(operands.container);
        let driver = kernel
            .bound_driver(operands.container)
            .map_err(|cause| ActError::preparing(ActVerb::Unbind, object, cause))?;
        let acting = Acting::new(kernel);
        match VfioBind::classify(driver.as_ref().map(RawDriver::as_str)) {
            VfioBind::BoundVfioFslMc => acting.vfio_unbind(operands.container)?,
            VfioBind::Unbound => acting.unbind_current(&object)?,
        }
        Accepted::<Released>::new(ActVerb::Unbind, object)
            .check(released(object, kernel.bound_driver(operands.container)))
            .map(Shown::settled)
    }
}

#[cfg(test)]
mod tests {
    use dpaa2_api::contract::fake::FakeBackend;
    use dpaa2_api::contract::{ActObject, AttemptedAct};
    use dpaa2_api::families::dprc::{FSL_MC_DPRC_DRIVER, VFIO_FSL_MC_DRIVER};
    use dpaa2_api::families::pool_lifecycle::{ObservedPoolObject, RawLabel};
    use dpaa2_api::plan::dprc::ObservedContainer;

    use super::*;

    use crate::orchestration::mutation::lifecycle::tests::{RUN_ROOT, board_on, seeded};
    use crate::orchestration::mutation::{
        ContainerListing, Listing, Reader, Reading, Verdict, assign, bind, config, create, destroy,
        holding, unassign, unbind,
    };

    /// The error of a verb expected to fail for the reason `expected`.
    fn failed(result: Result<Settled, ActError>, expected: &str) -> ActError {
        match result {
            Ok(_) => panic!("expected a failure: {expected}"),
            Err(error) => error,
        }
    }

    const CHILD: DprcId = DprcId::new(2);

    /// A fake board with one child container, `dprc.2`, made by the fake's own create.
    fn board() -> FakeBackend {
        let fake = FakeBackend::new();
        let child = fake
            .dprc_create(
                FakeBackend::DEFAULT_ROOT,
                dprc::Options::DEFAULT,
                &ConstructName::from("neta"),
            )
            .expect("the child is created");
        assert_eq!(child, CHILD);
        fake
    }

    fn pool_object(ordinal: u32, plugged: bool) -> ObservedPoolObject {
        ObservedPoolObject {
            object: ObjectRef::new(Family::Dpbp, ordinal),
            label: RawLabel::from(""),
            plugged,
            drawn: false,
        }
    }

    fn refused() -> Error {
        Error::McStatus { status: 0x6 }
    }

    /// The act a failed verb names.
    fn act_of(error: &ActError) -> &AttemptedAct {
        error.act.as_ref().expect("a failed verb names its act")
    }

    /// Where an object stands: its holder and whether it is plugged.
    struct Placement<'a> {
        mc: &'a FakeBackend,
        object: ObjectRef,
    }

    impl Reader for Placement<'_> {
        type Value = (DprcId, bool);
        type Error = Error;

        fn read_before(&self) -> Result<Reading<(DprcId, bool)>, Error> {
            Ok(
                holding(self.mc, self.object)?.map_or(Reading::Missing, |(holder, row)| {
                    Reading::Held((holder.unwrap_or(FakeBackend::DEFAULT_ROOT), row.plugged))
                }),
            )
        }

        fn read_after(&self, _: Option<ObjectRef>) -> Result<Reading<(DprcId, bool)>, Error> {
            self.read_before()
        }
    }

    /// A container as the MC observes it.
    struct Observation<'a> {
        mc: &'a FakeBackend,
        container: DprcId,
    }

    impl Reader for Observation<'_> {
        type Value = ObservedContainer;
        type Error = Error;

        fn read_before(&self) -> Result<Reading<ObservedContainer>, Error> {
            Ok(self
                .mc
                .observe_container(self.container)?
                .map_or(Reading::Missing, Reading::Held))
        }

        fn read_after(&self, _: Option<ObjectRef>) -> Result<Reading<ObservedContainer>, Error> {
            self.read_before()
        }
    }

    /// A container's driver and override, as the kernel reports them.
    struct Driving<'a> {
        board: &'a FakeBackend,
        container: DprcId,
    }

    impl Reader for Driving<'_> {
        type Value = (Option<RawDriver>, Option<String>);
        type Error = Error;

        fn read_before(&self) -> Result<Reading<Self::Value>, Error> {
            if self.board.observe_container(self.container)?.is_none() {
                return Ok(Reading::Missing);
            }
            Ok(Reading::Held((
                self.board.bound_driver(self.container)?,
                self.board.driver_override(self.container)?,
            )))
        }

        fn read_after(&self, _: Option<ObjectRef>) -> Result<Reading<Self::Value>, Error> {
            self.read_before()
        }
    }

    fn audited(fake: &FakeBackend, prefixes: &[&str]) -> Vec<String> {
        fake.audit()
            .into_iter()
            .filter(|entry| prefixes.iter().any(|prefix| entry.starts_with(prefix)))
            .collect()
    }

    #[test]
    fn a_create_in_the_root_lists_the_new_container() {
        let fake = FakeBackend::new();
        let operands = CreateOperands {
            parent: None,
            label: ConstructName::from("neta"),
            options: dprc::Options::DEFAULT,
        };
        let verdict = create::<Containers, _, _, _>(
            ContainerListing::new(&fake, None, Family::Dprc),
            &Run::new(&fake, &fake, FakeBackend::DEFAULT_ROOT),
            &operands,
        );
        let Ok(Verdict::Done {
            after: Reading::Held(listed),
        }) = verdict
        else {
            panic!("expected done, got {verdict:?}");
        };
        assert_eq!(listed, [container_object(CHILD)]);
    }

    #[test]
    fn a_refused_create_is_refused_unchanged_and_names_its_act() {
        let fake = FakeBackend::new().with_dprc_create_refusal(refused());
        let operands = CreateOperands {
            parent: None,
            label: ConstructName::from("neta"),
            options: dprc::Options::DEFAULT,
        };
        let verdict = create::<Containers, _, _, _>(
            ContainerListing::new(&fake, None, Family::Dprc),
            &Run::new(&fake, &fake, FakeBackend::DEFAULT_ROOT),
            &operands,
        );
        let Ok(Verdict::RefusedUnchanged { error, after }) = verdict else {
            panic!("expected a refused, unchanged verdict, got {verdict:?}");
        };
        assert_eq!(after, Reading::Held(Vec::new()));
        assert_eq!(act_of(&error).verb, ActVerb::Create);
    }

    #[test]
    fn a_destroy_unlists_the_container() {
        let fake = board();
        let verdict = destroy::<Containers, _, _, _>(
            Listing::new(&fake, None, container_object(CHILD)),
            &Run::new(&fake, &fake, FakeBackend::DEFAULT_ROOT),
            &DestroyOperands { container: CHILD },
        );
        assert!(matches!(
            verdict,
            Ok(Verdict::Done {
                after: Reading::Missing
            })
        ));
        assert_eq!(fake.observe_container(CHILD).expect("read"), None);
    }

    #[test]
    fn a_destroy_of_an_absent_container_sends_nothing() {
        let fake = board();
        let absent = DprcId::new(9);
        let verdict = destroy::<Containers, _, _, _>(
            Listing::new(&fake, None, container_object(absent)),
            &Run::new(&fake, &fake, FakeBackend::DEFAULT_ROOT),
            &DestroyOperands { container: absent },
        );
        assert!(matches!(verdict, Ok(Verdict::Absent)));
        assert_eq!(audited(&fake, &["dprc_destroy"]), Vec::<String>::new());
    }

    fn assigned(fake: &FakeBackend, operands: &AssignOperands) -> Reading<(DprcId, bool)> {
        let reader = Placement {
            mc: fake,
            object: operands.object,
        };
        match assign::<Containers, _, _, _>(
            reader,
            &Run::new(fake, fake, FakeBackend::DEFAULT_ROOT),
            operands,
        ) {
            Ok(Verdict::Done { after }) => after,
            other => panic!("expected done, got {other:?}"),
        }
    }

    #[test]
    fn an_assign_moves_plugs_or_both_from_wherever_the_object_stands() {
        let object = ObjectRef::new(Family::Dpbp, 4);
        let in_root = board().with_pool_object(FakeBackend::DEFAULT_ROOT, pool_object(4, false));
        let moved = AssignOperands {
            object,
            to: Some(CHILD),
            plugged: None,
        };
        assert_eq!(assigned(&in_root, &moved), Reading::Held((CHILD, false)));

        let in_child = board().with_pool_object(CHILD, pool_object(4, false));
        let plugged = AssignOperands {
            object,
            to: None,
            plugged: Some(true),
        };
        assert_eq!(assigned(&in_child, &plugged), Reading::Held((CHILD, true)));

        let in_root = board().with_pool_object(FakeBackend::DEFAULT_ROOT, pool_object(4, false));
        let both = AssignOperands {
            object,
            to: Some(CHILD),
            plugged: Some(true),
        };
        assert_eq!(assigned(&in_root, &both), Reading::Held((CHILD, true)));
    }

    // One call: the fake refuses the unplug before the move, so a split into a move and a plug
    // would leave the object moved.
    #[test]
    fn a_refused_move_and_unplug_is_one_call_and_leaves_the_object_in_place() {
        let fake = board().with_in_use_pool_object(FakeBackend::DEFAULT_ROOT, pool_object(4, true));
        let operands = AssignOperands {
            object: ObjectRef::new(Family::Dpbp, 4),
            to: Some(CHILD),
            plugged: Some(false),
        };
        let reader = Placement {
            mc: &fake,
            object: operands.object,
        };
        let verdict = assign::<Containers, _, _, _>(
            reader,
            &Run::new(&fake, &fake, FakeBackend::DEFAULT_ROOT),
            &operands,
        );
        let Ok(Verdict::RefusedUnchanged { error, after }) = verdict else {
            panic!("expected a refused, unchanged verdict, got {verdict:?}");
        };
        assert_eq!(after, Reading::Held((FakeBackend::DEFAULT_ROOT, true)));
        assert_eq!(act_of(&error).verb, ActVerb::Assign);
        assert_eq!(act_of(&error).container, Some(FakeBackend::DEFAULT_ROOT));
    }

    // object-mutations task 3.10: the crypto driver claims its names for the boot, so only the
    // object it holds plugs.
    #[test]
    fn a_plug_beside_a_driver_held_crypto_interface_is_refused_but_not_the_held_one() {
        let served = ObjectRef::new(Family::Dpseci, 0);
        let object = ObjectRef::new(Family::Dpseci, 1);
        let unplugged = ObservedPoolObject {
            object,
            label: RawLabel::from(""),
            plugged: false,
            drawn: false,
        };
        let fake = seeded(board(), FakeBackend::DEFAULT_ROOT, served, true)
            .with_pool_object(FakeBackend::DEFAULT_ROOT, unplugged);
        let listed = fake.observe_objects(None).expect("listing");
        let plug = |object| AssignOperands {
            object,
            to: None,
            plugged: Some(true),
        };
        let error = failed(
            Containers::assign(
                &Run::new(&fake, &fake, FakeBackend::DEFAULT_ROOT),
                &plug(object),
            ),
            "the driver takes no new crypto interface",
        );
        assert_eq!(act_of(&error).verb, ActVerb::Assign);
        assert_eq!(act_of(&error).object, ActObject::Existing(object));
        assert!(
            matches!(error.cause, Error::DriverTakesNoNewObject { served: held } if held == served)
        );
        assert_eq!(fake.observe_objects(None).expect("listing"), listed);
        assert_eq!(fake.audit(), Vec::<String>::new());
        let root = FakeBackend::DEFAULT_ROOT;
        assert_eq!(assigned(&fake, &plug(served)), Reading::Held((root, true)));
    }

    #[test]
    fn an_assign_of_an_object_no_container_holds_names_its_act() {
        let fake = board();
        let object = ObjectRef::new(Family::Dpbp, 4);
        let error = failed(
            Containers::assign(
                &Run::new(&fake, &fake, FakeBackend::DEFAULT_ROOT),
                &AssignOperands {
                    object,
                    to: Some(CHILD),
                    plugged: None,
                },
            ),
            "no container holds the object",
        );
        assert_eq!(act_of(&error).verb, ActVerb::Assign);
        assert_eq!(act_of(&error).object, ActObject::Existing(object));
    }

    #[test]
    fn an_unassign_returns_the_object_to_the_root() {
        let fake = board().with_pool_object(CHILD, pool_object(4, true));
        let operands = UnassignOperands {
            object: ObjectRef::new(Family::Dpbp, 4),
            from: CHILD,
        };
        let reader = Placement {
            mc: &fake,
            object: operands.object,
        };
        let verdict = unassign::<Containers, _, _, _>(
            reader,
            &Run::new(&fake, &fake, FakeBackend::DEFAULT_ROOT),
            &operands,
        );
        assert!(matches!(
            verdict,
            Ok(Verdict::Done {
                after: Reading::Held((FakeBackend::DEFAULT_ROOT, true))
            })
        ));
    }

    fn configured(label: Option<&str>, locked: Option<bool>) -> (FakeBackend, ObservedContainer) {
        let fake = board();
        let operands = ConfigOperands {
            container: CHILD,
            label: label.map(ConstructName::from),
            locked,
        };
        let reader = Observation {
            mc: &fake,
            container: CHILD,
        };
        let verdict = config::<Containers, _, _, _>(
            reader,
            &Run::new(&fake, &fake, FakeBackend::DEFAULT_ROOT),
            &operands,
        );
        let Ok(Verdict::Done {
            after: Reading::Held(after),
        }) = verdict
        else {
            panic!("expected done, got {verdict:?}");
        };
        (fake, after)
    }

    #[test]
    fn a_config_sets_each_given_attribute_label_first() {
        const CALLS: &[&str] = &["dprc_set_label", "dprc_set_locked"];
        let (fake, after) = configured(Some("netb"), None);
        assert_eq!(after.label, ConstructName::from("netb"));
        assert_eq!(audited(&fake, CALLS), ["dprc_set_label:dprc.2"]);

        let (fake, after) = configured(None, Some(true));
        assert_eq!(after.label, ConstructName::from("neta"));
        assert_eq!(audited(&fake, CALLS), ["dprc_set_locked:dprc.2"]);

        let (fake, after) = configured(Some("netb"), Some(true));
        assert_eq!(after.label, ConstructName::from("netb"));
        assert_eq!(
            audited(&fake, CALLS),
            ["dprc_set_label:dprc.2", "dprc_set_locked:dprc.2"]
        );
    }

    const BIND_CALLS: &[&str] = &["vfio_set_override", "vfio_bind", "dprc_kernel_bind"];

    fn bound(
        fake: &FakeBackend,
        driver: BindingRegime,
    ) -> Verdict<(Option<RawDriver>, Option<String>), Error> {
        let reader = Driving {
            board: fake,
            container: CHILD,
        };
        let operands = BindOperands {
            container: CHILD,
            driver,
        };
        bind::<Containers, _, _, _>(
            reader,
            &Run::new(fake, fake, FakeBackend::DEFAULT_ROOT),
            &operands,
        )
        .expect("the read before")
    }

    #[test]
    fn a_kernel_bind_reads_back_the_kernel_driver() {
        let fake = board();
        let Verdict::Done {
            after: Reading::Held((driver, _)),
        } = bound(&fake, BindingRegime::KernelDriven)
        else {
            panic!("expected done");
        };
        assert_eq!(driver, Some(RawDriver::from(FSL_MC_DPRC_DRIVER)));
        assert_eq!(audited(&fake, BIND_CALLS), ["dprc_kernel_bind:dprc.2"]);
    }

    #[test]
    fn a_vfio_bind_sets_the_override_then_binds() {
        let fake = board();
        let Verdict::Done {
            after: Reading::Held(after),
        } = bound(&fake, BindingRegime::VfioConsumer)
        else {
            panic!("expected done");
        };
        assert_eq!(
            after,
            (
                Some(RawDriver::from(VFIO_FSL_MC_DRIVER)),
                Some(VFIO_FSL_MC_DRIVER.to_owned())
            )
        );
        assert_eq!(
            audited(&fake, BIND_CALLS),
            ["vfio_set_override:dprc.2", "vfio_bind:dprc.2"]
        );
    }

    #[test]
    fn a_refused_vfio_bind_keeps_the_override_it_set() {
        let fake = board().with_vfio_bind_refusal(refused);
        let verdict = bound(&fake, BindingRegime::VfioConsumer);
        let Verdict::FailedChanged { error, after, .. } = verdict else {
            panic!("expected a failed, changed verdict, got {verdict:?}");
        };
        assert_eq!(
            after,
            Reading::Held((None, Some(VFIO_FSL_MC_DRIVER.to_owned())))
        );
        assert_eq!(act_of(&error).verb, ActVerb::Bind);
    }

    #[test]
    fn a_refused_override_sends_no_bind() {
        let fake = board().with_vfio_override_refusal(refused);
        let verdict = bound(&fake, BindingRegime::VfioConsumer);
        let Verdict::RefusedUnchanged { error, .. } = verdict else {
            panic!("expected a refused, unchanged verdict, got {verdict:?}");
        };
        assert_eq!(act_of(&error).verb, ActVerb::Bind);
        assert_eq!(audited(&fake, BIND_CALLS), Vec::<String>::new());
    }

    fn unbound(fake: &FakeBackend) -> Verdict<(Option<RawDriver>, Option<String>), Error> {
        let reader = Driving {
            board: fake,
            container: CHILD,
        };
        unbind::<Containers, _, _, _>(
            reader,
            &Run::new(fake, fake, FakeBackend::DEFAULT_ROOT),
            &UnbindOperands { container: CHILD },
        )
        .expect("the read before")
    }

    #[test]
    fn an_unbind_leaves_the_vfio_driver_through_its_own_unbind() {
        let fake = board();
        fake.vfio_set_override(CHILD).expect("override");
        fake.vfio_bind(CHILD).expect("bind");
        assert!(matches!(
            unbound(&fake),
            Verdict::Done {
                after: Reading::Held((None, None))
            }
        ));
        assert_eq!(
            audited(&fake, &["vfio_unbind", "unbind_current"]),
            ["vfio_unbind:dprc.2"]
        );
    }

    #[test]
    fn an_unbind_releases_any_other_driver() {
        let fake = board();
        fake.dprc_kernel_bind(CHILD).expect("bind");
        let Verdict::Done {
            after: Reading::Held((driver, _)),
        } = unbound(&fake)
        else {
            panic!("expected done");
        };
        assert_eq!(driver, None);
        assert_eq!(
            audited(&fake, &["vfio_unbind", "unbind_current"]),
            ["unbind_current:dprc.2"]
        );
    }

    #[test]
    fn an_assign_that_does_not_take_fails_naming_the_assign() {
        let fake = board()
            .with_pool_object(FakeBackend::DEFAULT_ROOT, pool_object(4, false))
            .with_assign_that_does_not_take();
        let object = ObjectRef::new(Family::Dpbp, 4);
        let operands = AssignOperands {
            object,
            to: Some(CHILD),
            plugged: Some(true),
        };
        let error = failed(
            Containers::assign(
                &Run::new(&fake, &fake, FakeBackend::DEFAULT_ROOT),
                &operands,
            ),
            "not placed",
        );
        assert_eq!(act_of(&error).verb, ActVerb::Assign);
        assert!(matches!(
            error.cause,
            Error::PlacementNotTaken {
                container: FakeBackend::DEFAULT_ROOT,
                plugged: false,
                ..
            }
        ));
    }

    #[test]
    fn an_unassign_that_does_not_take_fails_naming_the_unassign() {
        let fake = board()
            .with_pool_object(CHILD, pool_object(4, true))
            .with_unassign_that_does_not_take();
        let operands = UnassignOperands {
            object: ObjectRef::new(Family::Dpbp, 4),
            from: CHILD,
        };
        let error = failed(
            Containers::unassign(
                &Run::new(&fake, &fake, FakeBackend::DEFAULT_ROOT),
                &operands,
            ),
            "not returned",
        );
        assert_eq!(act_of(&error).verb, ActVerb::Unassign);
        assert!(matches!(
            error.cause,
            Error::PlacementNotTaken {
                container: CHILD,
                ..
            }
        ));
    }

    #[test]
    fn a_label_that_does_not_take_fails_the_config() {
        let fake = board().with_container_label_set_that_does_not_take();
        let operands = ConfigOperands {
            container: CHILD,
            label: Some(ConstructName::from("netb")),
            locked: None,
        };
        let error = failed(
            Containers::config(
                &Run::new(&fake, &fake, FakeBackend::DEFAULT_ROOT),
                &operands,
            ),
            "not labelled",
        );
        assert_eq!(act_of(&error).verb, ActVerb::Config);
        assert!(matches!(
            &error.cause,
            Error::LabelNotTaken { read, .. } if read.as_str() == "neta"
        ));
    }

    #[test]
    fn a_config_that_asks_nothing_sends_nothing() {
        let fake = board();
        let operands = ConfigOperands {
            container: CHILD,
            label: None,
            locked: None,
        };
        let error = failed(
            Containers::config(
                &Run::new(&fake, &fake, FakeBackend::DEFAULT_ROOT),
                &operands,
            ),
            "nothing asked",
        );
        assert_eq!(act_of(&error).verb, ActVerb::Config);
        assert!(matches!(error.cause, Error::Config(_)));
        assert_eq!(
            audited(&fake, &["dprc_set_label", "dprc_set_locked"]),
            Vec::<String>::new()
        );
    }

    fn bind_failure(fake: &FakeBackend, driver: BindingRegime) -> ActError {
        let operands = BindOperands {
            container: CHILD,
            driver,
        };
        failed(
            Containers::bind(&Run::new(fake, fake, FakeBackend::DEFAULT_ROOT), &operands),
            "not bound",
        )
    }

    #[test]
    fn an_override_that_does_not_take_sends_no_bind() {
        let fake = board().with_driver_override_that_does_not_take();
        let error = bind_failure(&fake, BindingRegime::VfioConsumer);
        assert_eq!(act_of(&error).verb, ActVerb::Bind);
        assert!(matches!(
            error.cause,
            Error::DriverOverrideNotTaken {
                asked: BindingRegime::VfioConsumer,
                ..
            }
        ));
        assert_eq!(audited(&fake, BIND_CALLS), ["vfio_set_override:dprc.2"]);
    }

    #[test]
    fn a_bind_that_does_not_bind_fails_naming_the_bind() {
        for driver in [BindingRegime::KernelDriven, BindingRegime::VfioConsumer] {
            let fake = board().with_container_bind_that_does_not_bind();
            let error = bind_failure(&fake, driver);
            assert_eq!(act_of(&error).verb, ActVerb::Bind);
            assert!(matches!(
                error.cause,
                Error::DriverNotTaken { asked, .. } if asked == driver
            ));
        }
    }

    #[test]
    fn an_unbind_that_leaves_the_driver_fails_naming_the_unbind() {
        let fake = board().with_container_unbind_that_leaves_the_driver();
        fake.dprc_kernel_bind(CHILD).expect("bind");
        let error = failed(
            Containers::unbind(
                &Run::new(&fake, &fake, FakeBackend::DEFAULT_ROOT),
                &UnbindOperands { container: CHILD },
            ),
            "still bound",
        );
        assert_eq!(act_of(&error).verb, ActVerb::Unbind);
        assert!(matches!(
            &error.cause,
            Error::StillBound { driver, .. } if driver.as_str() == FSL_MC_DPRC_DRIVER
        ));
    }

    /// Whether `container` lists `object`.
    fn lists(fake: &FakeBackend, container: DprcId, object: ObjectRef) -> bool {
        let listed = fake.observe_objects(Some(container)).expect("the listing");
        listed.iter().any(|row| row.object == object)
    }

    #[test]
    fn a_create_on_another_root_lists_the_new_container_in_that_root() {
        let fake = FakeBackend::new().with_root(RUN_ROOT);
        let operands = CreateOperands {
            parent: None,
            label: ConstructName::from("neta"),
            options: dprc::Options::DEFAULT,
        };
        let (created, _) =
            Containers::create(&Run::new(&fake, &fake, RUN_ROOT), &operands).expect("the create");
        assert!(lists(&fake, RUN_ROOT, created));
        assert!(
            fake.observe_containers()
                .expect("read")
                .contains_key(&DprcId::new(6))
        );
    }

    #[test]
    fn an_assign_into_a_child_and_an_unassign_back_on_another_root() {
        let (fake, child) = board_on(RUN_ROOT);
        let fake = fake.with_pool_object(RUN_ROOT, pool_object(4, true));
        let object = ObjectRef::new(Family::Dpbp, 4);
        let moved = AssignOperands {
            object,
            to: Some(child),
            plugged: None,
        };
        Containers::assign(&Run::new(&fake, &fake, RUN_ROOT), &moved).expect("the assign");
        assert!(lists(&fake, child, object) && !lists(&fake, RUN_ROOT, object));
        let returned = UnassignOperands {
            object,
            from: child,
        };
        Containers::unassign(&Run::new(&fake, &fake, RUN_ROOT), &returned).expect("the unassign");
        assert!(lists(&fake, RUN_ROOT, object) && !lists(&fake, child, object));
    }
}
