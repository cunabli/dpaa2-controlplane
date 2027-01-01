//! The mutation: one verb's acts between two reads of one object, and their verdict
//! (object-mutations design D2; object-mutations design D5).

mod check;
mod command;
mod edge;
pub mod families;
mod interface;
mod lifecycle;
mod table;
mod verbs;
mod verdict;

pub use check::{Accepted, Finding, Settled, Shown};
pub use command::{
    ContainerListing, Listing, Observed, Peer, Reader, UnbindOperands, holding, peer_object,
    plug_by_default,
};
pub use edge::{EdgeConnectOperands, EdgeDisconnectOperands, EdgeFamily};
pub use interface::{ConnectOperands, DisconnectOperands, Interface, InterfaceFamily};
pub use lifecycle::{CreateOperands, DestroyOperands, LabelOperands, LeafCreateOperands};
pub use table::TABLE;
pub use verbs::{
    Assign, Bind, Config, Connect, Create, Destroy, Disconnect, Unassign, Unbind, assign, bind,
    config, connect, create, destroy, disconnect, unassign, unbind,
};
pub use verdict::{Expectation, Reading, Verdict, judge};
