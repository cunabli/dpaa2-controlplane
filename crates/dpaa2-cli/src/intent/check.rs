//! `dpaa2ctl intent check`: validates the intent file alone, without a board
//! (nested-cli task 3.1).

use crate::board::BoardProvider;
use crate::context::Context;
use crate::error::report::Failure;

#[derive(clap::Args, Debug)]
pub(crate) struct Arguments {
    #[command(flatten)]
    file: super::IntentFile,
}

crate::report::report! {
    /// Whether the intent file parses and validates on its own.
    show IntentValidity("intent_validity", 1) { file: String, valid: bool }
}

/// Loads the file and nothing else; a refusal is the loader's error, and a file that cannot
/// be read is named as its object.
pub(crate) fn run<P: BoardProvider>(
    arguments: &Arguments,
    _context: &mut Context<'_, P>,
) -> Result<IntentValidity, Failure> {
    let file = &arguments.file.intent;
    arguments.file.load()?;
    Ok(IntentValidity {
        file: file.display().to_string(),
        valid: true,
    })
}
