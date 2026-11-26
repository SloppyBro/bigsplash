//! CPU reference interpreter for RDNA2 (GFX10.3) wave64 compute programs.

pub mod access;
pub mod census;
pub mod decode;
pub mod diff;
pub mod exec;
pub mod float;
pub mod image;
pub mod mem;
pub mod opcodes;
pub mod run;
pub mod sig;
pub mod trace;
pub mod valu;

pub use exec::{Config, Error, run_dispatch, run_group};
