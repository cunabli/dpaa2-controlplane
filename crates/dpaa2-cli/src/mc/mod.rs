//! The `mc` commands: board-wide facts
//! (nested-cli task 1.4; nested-cli design D17).

crate::commands::commands!(parent:
    Version => version,
    Objects => objects,
    Capacity => capacity,
    Backend => backend,
    WaitReady => wait_ready,
);
