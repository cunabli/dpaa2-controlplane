//! The `mc` commands: board-wide facts
//! (nested-cli task 1.4; nested-cli design D17).

crate::commands::commands!(parent:
    #[command(about = "Show the Management Complex firmware version and the one this tool is built for.")]
    Version => version,
    #[command(about = "List every object by the container that holds it.")]
    Objects => objects,
    #[command(about = "Show each family's ceiling, how many objects exist and how many are free.")]
    Capacity => capacity,
    #[command(about = "Show which backend carries each family; needs no board.")]
    Backend => backend,
    #[command(about = "Wait until the Management Complex answers.")]
    WaitReady => wait_ready,
);
