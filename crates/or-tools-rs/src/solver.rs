use std::error::Error;
use std::fmt::{self, Display, Formatter};
use std::ops::Index;
use std::time::Duration;

use or_tools_rs_sys::{CallError, Session, StopHandle};

use crate::cp_model::CpModel;
use crate::linear_expr::{BoolVar, IntVar, LinearExpr};
use crate::proto::{CpSolverResponse, CpSolverStatus, SatParameters};

/// Settings for one solve.
///
/// ```
/// # let mut model = or_tools_rs::CpModel::new();
/// # model.int_var(0..=1, "x");
/// use std::time::Duration;
///
/// use or_tools_rs::Solver;
///
/// let solution = Solver::new()
///     .time_limit(Duration::from_secs(10))
///     .workers(4)
///     .solve(&model)?;
/// # Ok::<(), or_tools_rs::SolveError>(())
/// ```
#[derive(Debug, Default)]
#[must_use = "a solver does nothing until `solve` is called"]
pub struct Solver {
    params: SatParameters,
    session: Session,
}

/// A solution that satisfies every constraint. Read variables with
/// `solution[x]`, and expressions with [`value`](Solution::value).
///
/// # Panics
///
/// Reading a variable that belongs to another model panics, or returns an
/// unrelated value if this model has a variable at the same position.
#[derive(Clone, Debug)]
#[must_use]
pub struct Solution {
    response: CpSolverResponse,
}

/// Why there is no [`Solution`].
#[derive(Clone, Debug)]
#[non_exhaustive]
pub enum SolveError {
    /// CP-SAT proved that no solution exists.
    Infeasible(Box<CpSolverResponse>),
    /// The solve reached a limit or was stopped before it found a solution or
    /// proved that none exists.
    Unknown(Box<CpSolverResponse>),
    /// CP-SAT rejected the model or the settings, for the given reason.
    InvalidModel(String),
    /// CP-SAT could not be called or its response not be read.
    Call(CallError),
}

impl Solver {
    /// Creates a solver with CP-SAT's default settings.
    pub fn new() -> Self {
        Self::default()
    }

    /// Stops after this much time and returns the best solution so far.
    pub fn time_limit(mut self, limit: Duration) -> Self {
        self.params.max_time_in_seconds = Some(limit.as_secs_f64());
        self
    }

    /// Sets the number of threads. The default is one per CPU core.
    pub fn workers(mut self, workers: u16) -> Self {
        self.params.num_workers = Some(workers.into());
        self
    }

    /// Prints the search log to stdout.
    pub fn log(mut self, enabled: bool) -> Self {
        self.params.log_search_progress = Some(enabled);
        self
    }

    /// Every CP-SAT setting, including those without a method here.
    #[must_use]
    pub fn params_mut(&mut self) -> &mut SatParameters {
        &mut self.params
    }

    /// Returns a handle that can stop the solve from another thread. Take it
    /// before calling [`solve`](Solver::solve), which consumes the solver.
    pub fn stop_handle(&self) -> StopHandle {
        self.session.stop_handle()
    }

    /// Solves `model`, blocking until the solver finishes or is stopped.
    pub fn solve(self, model: &CpModel) -> Result<Solution, SolveError> {
        let response = self
            .session
            .solve(model.proto(), &self.params)
            .map_err(SolveError::Call)?;

        match response.status() {
            CpSolverStatus::Optimal | CpSolverStatus::Feasible => Ok(Solution { response }),
            CpSolverStatus::Infeasible => Err(SolveError::Infeasible(response.into())),
            CpSolverStatus::ModelInvalid => Err(SolveError::InvalidModel(response.solution_info)),
            // A status added by a later or-tools promises no solution either.
            CpSolverStatus::Unknown | _ => Err(SolveError::Unknown(response.into())),
        }
    }
}

impl Solution {
    /// Whether this was proven to be the best solution. Without an objective,
    /// every solution is.
    #[must_use]
    pub fn is_optimal(&self) -> bool {
        self.response.status() == CpSolverStatus::Optimal
    }

    /// The value of the objective, or 0 without one.
    #[must_use]
    pub fn objective(&self) -> f64 {
        self.response.objective_value
    }

    /// The value of an expression, such as `x + 2 * y`.
    ///
    /// # Panics
    ///
    /// Panics if the value doesn't fit in an `i64`.
    #[must_use]
    pub fn value(&self, expr: impl Into<LinearExpr>) -> i64 {
        let expr = expr.into();
        let mut value = i128::from(expr.constant);
        for (&var, &coeff) in &expr.terms {
            value += i128::from(coeff) * i128::from(self[IntVar(var)]);
        }
        i64::try_from(value).expect("value overflow")
    }

    /// The full response, including the objective bound and statistics.
    #[must_use]
    pub fn response(&self) -> &CpSolverResponse {
        &self.response
    }
}

impl Index<IntVar> for Solution {
    type Output = i64;
    fn index(&self, var: IntVar) -> &i64 {
        &self.response.solution[var.0 as usize]
    }
}

impl Index<BoolVar> for Solution {
    type Output = bool;
    fn index(&self, var: BoolVar) -> &bool {
        if self.value(var) == 1 { &true } else { &false }
    }
}

impl Display for SolveError {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        match self {
            SolveError::Infeasible(_) => write!(f, "the model has no solution"),
            SolveError::Unknown(_) => write!(f, "the solve ended before finding a solution"),
            SolveError::InvalidModel(reason) => {
                write!(f, "invalid CP-SAT model: {}", reason.trim())
            }
            SolveError::Call(e) => write!(f, "cannot call CP-SAT: {e}"),
        }
    }
}

impl Error for SolveError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            SolveError::Call(e) => Some(e),
            SolveError::Infeasible(_) | SolveError::Unknown(_) | SolveError::InvalidModel(_) => {
                None
            }
        }
    }
}
