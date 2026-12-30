//! The mutation: one verb's acts between two reads of one object, and their verdict
//! (object-mutations design D2; object-mutations design D5).

mod command;
mod table;
mod verbs;
mod verdict;

pub use command::{Listing, Observed, Reader};
pub use table::TABLE;
pub use verbs::{
    Assign, Bind, Config, Connect, Create, Destroy, Disconnect, Unassign, Unbind, assign, bind,
    config, connect, create, destroy, disconnect, unassign, unbind,
};
pub use verdict::{Expectation, Reading, Verdict, judge};
