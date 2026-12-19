//! The `systemd` commands: the host integration built on the intent commands
//! (nested-cli task 1.4; nested-cli design D17).

crate::commands::commands!(parent:
    Service => service,
);
