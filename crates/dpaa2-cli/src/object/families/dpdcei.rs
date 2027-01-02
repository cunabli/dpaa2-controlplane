//! `dpaa2ctl object dpdcei`: the compression engines of the board (nested-cli task 5.1;
//! nested-cli task 5.8), and the verbs that create, destroy and label them
//! (object-mutations task 3.5).

use std::path::Path;

use dpaa2_api::contract::{KernelControl, McControl, Probe, Readback, WireRead};
use dpaa2_api::core::family::Family;
use dpaa2_api::core::model::DprcId;
use dpaa2_api::core::types::ConstructName;
use dpaa2_api::families::dpdcei::{DpdceiCfg, Engine, Priority};
use dpaa2_tools::orchestration::mutation::families::dpdcei::CompressionEngines;
use dpaa2_tools::orchestration::mutation::{LeafCreateOperands, plug_by_default};
use dpaa2_tools::orchestration::run::Run;

use super::super::identity::{self, Identity};
use super::super::verbs::{
    self, Create, List, ListArguments, ObjectList, ReadBack, Show, lifecycle_verbs,
    object_arguments, ranged,
};
use crate::error::report::Failure;
use crate::report::cell::{Label, Maybe, snake_case};

/// The family this module reads.
pub(crate) const FAMILY: Family = Family::Dpdcei;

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
    /// One compression engine: where it is held, its label, whether it is plugged, its engine
    /// in lower snake case, `unknown` where the board reports none, and its priority, which no
    /// backend reads back, so it is always `unknown`.
    #[derive(PartialEq)]
    show CompressionEngine("dpdcei", 1) {
        #[serde(flatten)]
        id: Identity,
        container: String,
        label: Maybe<Label>,
        plugged: bool,
        engine: Option<String>,
        priority: Option<u8>,
    }
}

impl Show for Objects {
    type Arguments = ObjectArguments;
    type Report = CompressionEngine;

    fn show<M: McControl + WireRead, K: KernelControl>(
        run: &Run<M, K>,
        arguments: &ObjectArguments,
        root: &str,
        _config: &Path,
    ) -> Result<CompressionEngine, Failure> {
        let mc = run.mc();
        CompressionEngine::read(mc, arguments.object, root)
    }
}

impl ReadBack for Objects {
    const FAMILY: Family = FAMILY;
    type Report = CompressionEngine;

    fn read_back<M: McControl + WireRead, K: KernelControl>(
        run: &Run<M, K>,
        object: Identity,
        root: &str,
        _config: &Path,
    ) -> Result<Option<CompressionEngine>, Failure> {
        let mc = run.mc();
        CompressionEngine::read(mc, object, root).map(Some)
    }
}

/// The catalogue path of `create`, which holds why a priority is refused.
const CREATE_PATH: &str = "object dpdcei create";

/// The engine `create` binds a compression engine to. A variant's doc is for the code; its help
/// lives in the help catalogue.
#[derive(clap::ValueEnum, Clone, Copy, Debug)]
pub(crate) enum EngineChoice {
    /// The compression engine.
    #[value(help = None)]
    Compression,
    /// The decompression engine.
    #[value(help = None)]
    Decompression,
}

// The arguments of `create`: the label of the compression engine, where it goes, its engine and
// priority, and whether it is plugged, which it is unless told not to (ADR-0030).
#[derive(clap::Args, Debug)]
pub(crate) struct CreateArguments {
    #[arg(long)]
    label: ConstructName,
    #[arg(long, value_name = "CONTAINER", value_parser = identity::of(Family::Dprc))]
    container: Option<Identity>,
    #[arg(long, value_enum)]
    engine: EngineChoice,
    #[arg(long, value_parser = ranged(CREATE_PATH, "priority", |number| Priority::new(u8::try_from(number).unwrap_or(u8::MAX)), u16::from(Priority::MAX)))]
    priority: Priority,
    #[arg(long, action = clap::ArgAction::Set, default_value_t = plug_by_default(None))]
    plug: bool,
}

impl Create for Objects {
    type Arguments = CreateArguments;
    type Library = CompressionEngines;

    fn operands(arguments: &CreateArguments) -> Result<LeafCreateOperands<DpdceiCfg>, Failure> {
        Ok(LeafCreateOperands {
            container: arguments
                .container
                .map(|container| DprcId::new(container.object.ordinal())),
            label: arguments.label.clone(),
            configuration: DpdceiCfg {
                engine: match arguments.engine {
                    EngineChoice::Compression => Engine::Compression,
                    EngineChoice::Decompression => Engine::Decompression,
                },
                priority: arguments.priority,
            },
            plug: arguments.plug,
        })
    }
}

lifecycle_verbs!(CompressionEngines);

impl CompressionEngine {
    /// The compression engine `id`, read from `mc` under the root container `root`.
    ///
    /// # Errors
    /// Propagates a backend read error, and refuses an object no container holds.
    pub(crate) fn read<M: McControl + WireRead>(
        mc: &M,
        id: Identity,
        root: &str,
    ) -> Result<Self, Failure> {
        let (holder, row) = verbs::held(mc, id, root)?;
        let Readback::DpdceiAttributes(attributes) =
            verbs::read(mc, &Probe::DpdceiAttributes { dpdcei: id.object })?
        else {
            return Err(verbs::another_probe());
        };
        let label = row.label.as_str();
        Ok(Self {
            id,
            container: verbs::container_text(holder, root),
            label: Maybe((!label.is_empty()).then(|| Label(label.into()))),
            plugged: row.plugged,
            engine: attributes
                .engine
                .map(|engine| snake_case(&format!("{engine:?}"))),
            priority: None,
        })
    }
}
