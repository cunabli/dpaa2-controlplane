//! Boards and buffers the test programs share (nested-cli task 2.1.1).

#![allow(dead_code)] // each test program uses its own slice of the module

use std::io::Write;
use std::process::ExitCode;
use std::sync::{Arc, Mutex};

use dpaa2_api::contract::fake::FakeBackend;
use dpaa2_api::core::error::Error;
use dpaa2_cli::board::{BoardProvider, BoardVisitor};
use dpaa2_cli::cli::SouthboundArg;
use dpaa2_cli::report::color::TerminalFacts;

/// Hands out the library's fake board.
pub struct FakeBoard;

impl BoardProvider for FakeBoard {
    fn seat<V: BoardVisitor>(
        &self,
        _container: &str,
        _southbound: SouthboundArg,
        visitor: V,
    ) -> Result<ExitCode, Error> {
        visitor.visit(FakeBackend::new(), FakeBackend::new())
    }
}

/// Fails the test if a command asks for a board.
pub struct NoBoard;

impl BoardProvider for NoBoard {
    fn seat<V: BoardVisitor>(
        &self,
        _container: &str,
        _southbound: SouthboundArg,
        _visitor: V,
    ) -> Result<ExitCode, Error> {
        panic!("the board was asked for");
    }
}

/// A stderr the test reads back after `run` has its clone.
#[derive(Clone, Default)]
pub struct Shared(Arc<Mutex<Vec<u8>>>);

impl Shared {
    pub fn text(&self) -> String {
        String::from_utf8(self.0.lock().unwrap().clone()).unwrap()
    }
}

impl Write for Shared {
    fn write(&mut self, buffer: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().write(buffer)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

// The typed exit codes come with nested-cli task 2.4; until then the Debug form is compared.
pub fn same_code(code: ExitCode, expected: ExitCode) -> bool {
    format!("{code:?}") == format!("{expected:?}")
}

/// Runs into a stdout that is not a terminal, with no color variable set.
pub fn run_on(arguments: &[&str], provider: impl BoardProvider) -> (ExitCode, String, String) {
    run_with(arguments, &TerminalFacts::default(), provider)
}

pub fn run_with(
    arguments: &[&str],
    terminal: &TerminalFacts,
    provider: impl BoardProvider,
) -> (ExitCode, String, String) {
    let (mut stdout, stderr) = (Vec::new(), Shared::default());
    let code = dpaa2_cli::run(arguments, terminal, provider, &mut stdout, stderr.clone());
    (code, String::from_utf8(stdout).unwrap(), stderr.text())
}

/// Whether every escape sequence in `text` sets only bold, green, yellow or red, or resets.
pub fn only_basic_styles(text: &str) -> bool {
    text.split('\x1b').skip(1).all(|sequence| {
        sequence
            .strip_prefix('[')
            .and_then(|rest| rest.split_once('m'))
            .is_some_and(|(parameters, _)| {
                parameters
                    .split(';')
                    .all(|p| ["", "0", "1", "31", "32", "33"].contains(&p))
            })
    })
}
