//! The `object` commands (nested-cli task 5.1).

#[path = "../common/mod.rs"]
mod common;

mod dispatch;
// Named by its command path, `object dpdmux`, so its snapshots are too.
#[path = "families/dpdmux.rs"]
mod dpdmux;
// Named by its command path, `object dpmac`, so its snapshots are too.
#[path = "families/dpmac.rs"]
mod dpmac;
// Named by its command path, `object dpni`, so its snapshots are too.
#[path = "families/dpni.rs"]
mod dpni;
// Named by its command path, `object dprc`, so its snapshots are too.
#[path = "families/dprc.rs"]
mod dprc;
// Named by its command path, `object dpseci`, so its snapshots are too.
#[path = "families/dpseci.rs"]
mod dpseci;
// Named by its command path, `object dpsw`, so its snapshots are too.
#[path = "families/dpsw.rs"]
mod dpsw;
mod identity;
// Every pool family's show, one loop over the families.
#[path = "families/pools.rs"]
mod pools;
// Every family's list but dprc's, one loop over the families.
#[path = "families/lists.rs"]
mod lists;
mod table;
// Every family read over the wire, one file for the four.
#[path = "families/wire_reads.rs"]
mod wire_reads;
// Every family the wire seam alone creates, one file for the five.
#[path = "families/wire_verbs.rs"]
mod wire_verbs;
