//! What the pool families share: the record every pool object reports and the parser of a
//! priority count (nested-cli task 5.4; object-mutations task 3.1).

use std::path::Path;

use dpaa2_api::contract::McControl;
use dpaa2_api::core::error::Error;
use dpaa2_api::families::dpio::Priorities;
use dpaa2_api::families::pool_lifecycle::label_membership;

use super::identity::Identity;
use super::verbs::{container_text, held};
use crate::configuration;
use crate::error::report::Failure;
use crate::report::cell::{Custody, Label, Maybe};

crate::report::report! {
    /// What every object of a pool family reports: where it is held, its label, whether it is
    /// plugged, and its custody as the library judges the label against the names the intent
    /// declares; custody is `unknown` when the configuration file is absent. Each pool family's
    /// report extends it.
    #[derive(PartialEq)]
    record PoolObject {
        #[serde(flatten)]
        id: Identity,
        container: String,
        label: Maybe<Label>,
        plugged: bool,
        custody: Option<Custody>,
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

/// The priority count of a dpio or dpcon create that `number` names; a number past `u8` is out of
/// range as well.
///
/// # Errors
/// Refuses a count outside the library's range.
pub(crate) fn priorities(number: u16) -> Result<Priorities, Error> {
    Priorities::new(u8::try_from(number).unwrap_or(u8::MAX))
}
