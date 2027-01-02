//! The orchestrations the engine library drives: the intent pipeline, one verb's mutation,
//! the pool grow and reclaim, and the child population with its VFIO handoff.

pub mod mutation;
pub mod pipeline;
pub mod pool;
pub mod population;
