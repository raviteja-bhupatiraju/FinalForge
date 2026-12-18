//! The performance tools as the shell sees them: the core's `perf` module (re-exported) and the parts that open the IDE.

pub use forge_core::perf::*;

pub mod bench;
pub mod feature;
