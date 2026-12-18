//! The configuration file the global `--config` names, read the one way every command reads it
//! (nested-cli task 4.1.2; nested-cli task 5.3).

use std::path::Path;

use dpaa2_api::core::error::Error;
use dpaa2_api::intent::Intent;

use crate::error::report::{Failure, Reason};

/// Reads and validates the configuration file; a file that cannot be read is the failure's
/// object.
pub(crate) fn load(file: &Path) -> Result<Intent, Failure> {
    dpaa2_config::load(file).map_err(|error| match error {
        Error::Io(_) => Failure::refused(Reason::from(&error).about(file.display()).into()),
        other => other.into(),
    })
}

/// Reads and validates the configuration file when it exists; an absent file is none, a file
/// that exists and cannot be read or is invalid fails as `load` fails.
pub(crate) fn load_if_present(file: &Path) -> Result<Option<Intent>, Failure> {
    if !file.try_exists().unwrap_or(true) {
        return Ok(None);
    }
    load(file).map(Some)
}
