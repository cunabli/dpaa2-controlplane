//! The `mc` commands: board-wide facts
//! (nested-cli task 1.4; nested-cli design D17).

crate::commands::commands!(parent:
    #[command(about = "Wait until the Management Complex answers.")]
    WaitReady => wait_ready,
);
