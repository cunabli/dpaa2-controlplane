//! The five outcomes an invocation exits with (nested-cli task 2.4; nested-cli design D8).

use std::process::ExitCode;

/// How an invocation ended, as its exit status.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Exit {
    /// The command is done, or its answer is yes.
    Done = 0,
    /// The answer is no, and nothing went wrong.
    No = 1,
    /// The command line was not understood.
    Usage = 2,
    /// Refused or failed before acting; the board is unchanged.
    Refused = 3,
    /// Failed while acting.
    Failed = 4,
}

impl From<Exit> for ExitCode {
    fn from(exit: Exit) -> Self {
        Self::from(exit as u8)
    }
}

#[cfg(test)]
mod tests {
    use std::process::ExitCode;

    use super::Exit;

    #[test]
    fn each_outcome_has_its_number() {
        let outcomes = [
            Exit::Done,
            Exit::No,
            Exit::Usage,
            Exit::Refused,
            Exit::Failed,
        ];
        for (number, exit) in (0u8..).zip(outcomes) {
            assert_eq!(ExitCode::from(exit), ExitCode::from(number), "{exit:?}");
        }
    }
}
