//! `dpaa2ctl object dprtc`: the real-time clocks of the board (nested-cli task 5.1;
//! nested-cli task 5.8), and the verbs that create, destroy, label and unbind them
//! (object-mutations task 3.5).

use std::path::Path;

use dpaa2_api::contract::{KernelControl, McControl, Probe, Readback, WireRead};
use dpaa2_api::core::family::Family;
use dpaa2_api::core::model::DprcId;
use dpaa2_api::core::types::ConstructName;
use dpaa2_tools::orchestration::mutation::families::dprtc::Clocks;
use dpaa2_tools::orchestration::mutation::{LeafCreateOperands, plug_by_default};
use dpaa2_tools::orchestration::run::Run;

use super::super::identity::{self, Identity};
use super::super::verbs::{
    self, Create, List, ListArguments, ObjectList, ReadBack, Show, lifecycle_verbs,
    object_arguments, object_unbind,
};
use crate::error::report::Failure;
use crate::report::cell::{ApiVersion, Driver, Label, Maybe};

/// The family this module reads.
pub(crate) const FAMILY: Family = Family::Dprtc;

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
    /// One real-time clock: where it is held, its label, whether it is plugged, the driver that
    /// holds it and its API version; `unknown` where the board reports no version.
    #[derive(PartialEq)]
    show RealTimeClock("dprtc", 1) {
        #[serde(flatten)]
        id: Identity,
        container: String,
        label: Maybe<Label>,
        plugged: bool,
        driver: Maybe<Driver>,
        version: Option<ApiVersion>,
    }
}

impl Show for Objects {
    type Arguments = ObjectArguments;
    type Report = RealTimeClock;

    fn show<M: McControl + WireRead, K: KernelControl>(
        run: &Run<M, K>,
        arguments: &ObjectArguments,
        root: &str,
        _config: &Path,
    ) -> Result<RealTimeClock, Failure> {
        let (mc, kernel) = (run.mc(), run.kernel());
        RealTimeClock::read(mc, kernel, arguments.object, root)
    }
}

impl ReadBack for Objects {
    const FAMILY: Family = FAMILY;
    type Report = RealTimeClock;

    fn read_back<M: McControl + WireRead, K: KernelControl>(
        run: &Run<M, K>,
        object: Identity,
        root: &str,
        _config: &Path,
    ) -> Result<Option<RealTimeClock>, Failure> {
        let (mc, kernel) = (run.mc(), run.kernel());
        RealTimeClock::read(mc, kernel, object, root).map(Some)
    }
}

// The arguments of `create`: the label of the clock, where it goes, and whether it is plugged,
// which it is unless told not to (ADR-0030).
#[derive(clap::Args, Debug)]
pub(crate) struct CreateArguments {
    #[arg(long)]
    label: ConstructName,
    #[arg(long, value_name = "CONTAINER", value_parser = identity::of(Family::Dprc))]
    container: Option<Identity>,
    #[arg(long, action = clap::ArgAction::Set, default_value_t = plug_by_default(None))]
    plug: bool,
}

impl Create for Objects {
    type Arguments = CreateArguments;
    type Library = Clocks;

    fn operands(arguments: &CreateArguments) -> Result<LeafCreateOperands<()>, Failure> {
        Ok(LeafCreateOperands {
            container: arguments
                .container
                .map(|container| DprcId::new(container.object.ordinal())),
            label: arguments.label.clone(),
            configuration: (),
            plug: arguments.plug,
        })
    }
}

lifecycle_verbs!(Clocks);
object_unbind!(Clocks);

impl RealTimeClock {
    /// The real-time clock `id`, read from `mc` and its host `kernel` under the root container
    /// `root`.
    ///
    /// # Errors
    /// Propagates a backend read error, and refuses an object no container holds.
    pub(crate) fn read<M: McControl + WireRead, K: KernelControl>(
        mc: &M,
        kernel: &K,
        id: Identity,
        root: &str,
    ) -> Result<Self, Failure> {
        let (holder, row) = verbs::held(mc, id, root)?;
        let Readback::DprtcAttributes(attributes) =
            verbs::read(mc, &Probe::DprtcAttributes { dprtc: id.object })?
        else {
            return Err(verbs::another_probe());
        };
        let label = row.label.as_str();
        Ok(Self {
            id,
            container: verbs::container_text(holder, root),
            label: Maybe((!label.is_empty()).then(|| Label(label.into()))),
            plugged: row.plugged,
            driver: Maybe(kernel.driver_of(&id.object)?.map(Driver)),
            version: attributes
                .version
                .map(|(major, minor)| ApiVersion { major, minor }),
        })
    }
}
