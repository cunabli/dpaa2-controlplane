//! The orchestrations the engine library drives: the intent pipeline and its passes, one verb's
//! mutation, the pool grow and reclaim, the child population with its VFIO handoff, and the run
//! they share.

pub mod mutation;
pub mod passes;
pub mod pipeline;
pub mod pool;
pub mod population;
pub mod run;
