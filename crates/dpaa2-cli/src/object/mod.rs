//! The `object` commands: acting on one Management Complex object directly
//! (nested-cli task 1.4; nested-cli design D17).
//!
//! The family table builds the subtree; each family's verbs live in `families/<family>.rs`
//! (nested-cli task 5.1; nested-cli design D4).

mod dispatch;
mod families;
pub(crate) mod identity;
mod options;
mod pool;
mod read_back;
mod table;
mod verbs;

pub(crate) use table::{Arguments, ROWS, run};
