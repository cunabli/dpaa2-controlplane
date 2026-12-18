//! `dpaa2ctl mc backend`: which backend carries each family this invocation; reads no board
//! (nested-cli task 4.1).

use crate::board::{BoardProvider, Route, routes, word};
use crate::cli::BackendChoice;
use crate::context::Context;
use crate::error::report::Failure;
use crate::report::Rows;

#[derive(clap::Args, Debug)]
pub(crate) struct Arguments {}

crate::report::report! {
    /// The `--backend` choice and the backend each family's commands take under it.
    show Routing("backend", 1) { backend: String, routes: Rows<Route> }
}

/// Answers from the choice alone; the board is never seated.
// The signature is the command contract; this command never fails.
#[allow(clippy::unnecessary_wraps)]
pub(crate) fn run<P: BoardProvider>(
    _arguments: &Arguments,
    context: &mut Context<'_, P>,
) -> Result<Routing, Failure> {
    Ok(Routing {
        backend: word(&context.backend),
        routes: Rows(routes(context.backend == BackendChoice::Restool)),
    })
}
