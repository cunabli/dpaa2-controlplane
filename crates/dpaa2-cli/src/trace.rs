//! The `--trace` file: the commands exchanged with the Management Complex during one
//! invocation (nested-cli task 2.5; nested-cli design D11). Every command seats the board here.

use std::cell::RefCell;
use std::fs::File;
use std::io::{self, Write};
use std::process::ExitCode;
use std::rc::Rc;

use dpaa2_api::core::error::Error;
use dpaa2_trace::SharedExporter;
use dpaa2_trace::export::json::JsonExporter;

use crate::board::{BoardProvider, BoardVisitor, SeatFailure};
use crate::context::Context;

impl<P: BoardProvider> Context<'_, P> {
    /// Seats the board and runs `visitor` on it. With `--trace`, the file is created before
    /// the board is asked for, and holds the exchanges when the visit ends, well or not.
    ///
    /// # Errors
    /// Says the trace file could not be created, the board could not be seated, or the
    /// command failed on it.
    pub(crate) fn seat<V: BoardVisitor>(&self, visitor: V) -> Result<ExitCode, SeatFailure> {
        let Some(path) = &self.trace else {
            return self
                .provider
                .seat(self.root_container, self.backend, None, visitor);
        };
        let mut file = File::create(path).map_err(|error| {
            let why = format!(
                "the trace file {} could not be created: {error}",
                path.display()
            );
            SeatFailure::Command(Error::Io(io::Error::new(error.kind(), why)))
        })?;
        let exporter = Rc::new(RefCell::new(JsonExporter::default()));
        let shared: SharedExporter = exporter.clone();
        let seated = self
            .provider
            .seat(self.root_container, self.backend, Some(shared), visitor);
        let document = std::mem::take(&mut *exporter.borrow_mut()).finish();
        // The command's own result stands; a lost trace is only said.
        if let Err(error) = file.write_all(document.as_bytes()) {
            tracing::error!(
                target: "dpaa2_cli",
                "the trace file {} could not be written: {error}",
                path.display()
            );
        }
        seated
    }
}
