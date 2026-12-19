//! `dpaa2ctl object dpdcei`: the compression engines of the board (nested-cli task 5.1;
//! nested-cli task 5.8).

use std::path::Path;

use dpaa2_api::contract::{KernelControl, McControl, Probe, Readback, WireRead};
use dpaa2_api::core::family::Family;

use super::super::identity::{self, Identity};
use super::super::verbs::{self, List, ListArguments, ObjectList, Show};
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

#[derive(clap::Args, Debug)]
pub(crate) struct ShowArguments {
    /// The compression engine to show.
    #[arg(
        value_name = "OBJECT",
        value_parser = identity::of(FAMILY),
        help = "The compression engine to show, written dpdcei.N"
    )]
    object: Identity,
}

crate::report::report! {
    /// One compression engine: where it is held, its label, whether it is plugged and its
    /// engine in lower snake case; `unknown` where the board reports no engine.
    show CompressionEngine("dpdcei", 1) {
        #[serde(flatten)]
        id: Identity,
        container: String,
        label: Maybe<Label>,
        plugged: bool,
        engine: Option<String>,
    }
}

impl Show for Objects {
    type Arguments = ShowArguments;
    type Report = CompressionEngine;

    fn show<M: McControl + WireRead, K: KernelControl>(
        mc: &M,
        _kernel: &K,
        arguments: &ShowArguments,
        root: &str,
        _config: &Path,
    ) -> Result<CompressionEngine, Failure> {
        let id = arguments.object;
        let (holder, row) = verbs::held(mc, id, root)?;
        let Readback::DpdceiAttributes(attributes) =
            verbs::read(mc, &Probe::DpdceiAttributes { dpdcei: id.object })?
        else {
            return Err(verbs::another_probe());
        };
        let label = row.label.as_str();
        Ok(CompressionEngine {
            id,
            container: verbs::container_text(holder, root),
            label: Maybe((!label.is_empty()).then(|| Label(label.into()))),
            plugged: row.plugged,
            engine: attributes
                .engine
                .map(|engine| snake_case(&format!("{engine:?}"))),
        })
    }
}
