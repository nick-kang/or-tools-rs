//! Safe Rust API for the or-tools CP-SAT solver.
//!
//! ```
//! use or_tools_rs::CpModel;
//!
//! let mut model = CpModel::new();
//! let x = model.int_var(0..=10, "x");
//! let y = model.int_var(0..=10, "y");
//! model.add((2 * x + y).at_most(14));
//! model.add(x.at_most(y + 1));
//! model.maximize(3 * x + 2 * y);
//!
//! let solution = model.solve()?;
//! assert!(solution.is_optimal());
//! assert_eq!((solution[x], solution[y]), (2, 10));
//! # Ok::<(), or_tools_rs::SolveError>(())
//! ```
//!
//! A constraint can depend on a true/false variable:
//!
//! ```
//! # let mut model = or_tools_rs::CpModel::new();
//! # let x = model.int_var(0..=10, "x");
//! let discount = model.bool_var("discount");
//! model.add(x.at_least(5)).only_if(discount);
//! model.add(x.at_most(4)).only_if(!discount);
//! ```
//!
//! [`CpModel`] has methods for common constraints. Every other one is available
//! through [`CpModel::add_proto`], and every setting through
//! [`Solver::params_mut`].

#![forbid(unsafe_code)]
#![warn(missing_docs)]

mod cp_model;
mod linear_expr;
mod solver;

pub use cp_model::{Constraint, CpModel, Interval};
pub use linear_expr::{BoolVar, Comparison, IntVar, LinearExpr};
/// Messages generated from or-tools, covering all of CP-SAT.
pub use or_tools_rs_sys::sat as proto;
pub use or_tools_rs_sys::{CallError, ORTOOLS_TAG, StopHandle};
pub use solver::{Solution, SolveError, Solver};
