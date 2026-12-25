//! Generated bindings to or-tools, and a safe [`Session`] for calling them.
//!
//! Everything in `generated/` is written by `cargo xtask codegen <tag>`; do not
//! edit it by hand.

#![warn(clippy::undocumented_unsafe_blocks)]

mod session;

pub use session::{CallError, Session, StopHandle};

/// The or-tools git tag these bindings were generated from.
pub const ORTOOLS_TAG: &str = include_str!("generated/TAG").trim_ascii();

/// CP-SAT messages from `cp_model.proto` and `sat_parameters.proto`.
#[allow(clippy::all, rustdoc::all)]
pub mod sat {
    include!("generated/operations_research.sat.rs");
}

/// CP-SAT functions from `cp_solver_c.h`.
#[allow(non_camel_case_types, non_snake_case, clippy::all)]
pub mod ffi {
    include!("generated/cp_sat_ffi.rs");
}
