use std::ops::RangeBounds;

use crate::linear_expr::{self, BoolVar, Comparison, IntVar, LinearExpr};
use crate::proto::constraint_proto::Constraint as Kind;
use crate::proto::{
    AllDifferentConstraintProto, BoolArgumentProto, ConstraintProto, CpModelProto,
    CpObjectiveProto, IntegerVariableProto, IntervalConstraintProto, LinearArgumentProto,
    LinearConstraintProto, NoOverlapConstraintProto,
};
use crate::solver::{Solution, SolveError, Solver};

/// A CP-SAT model under construction.
///
/// CP-SAT checks the model when it is solved and reports mistakes, such as
/// unbounded variables, as [`SolveError::InvalidModel`].
///
/// # Panics
///
/// Adding a variable or an interval panics if the model already has more than
/// `i32::MAX` variables or constraints, the most that CP-SAT can refer to.
#[derive(Clone, Debug, Default)]
pub struct CpModel {
    proto: CpModelProto,
}

/// A constraint that was just added, for giving it a condition or a name.
#[derive(Debug)]
pub struct Constraint<'model> {
    proto: &'model mut ConstraintProto,
}

/// An interval of the [`CpModel`] that created it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Interval(i32);

impl Constraint<'_> {
    /// Enforces the constraint only if `condition` is true. With several
    /// conditions, all must be true.
    pub fn only_if(self, condition: BoolVar) -> Self {
        self.proto.enforcement_literal.push(condition.literal());
        self
    }

    /// Stores a name with the constraint, to recognize it in
    /// [`CpModel::proto`]. or-tools doesn't show it in logs or errors.
    pub fn named(self, name: impl Into<String>) -> Self {
        self.proto.name = name.into();
        self
    }
}

impl Interval {
    /// The interval's position in the generated messages.
    #[must_use]
    pub fn index(self) -> i32 {
        self.0
    }
}

impl CpModel {
    /// Creates a model without variables, constraints or an objective.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds an integer variable. CP-SAT needs both ends of `domain` bounded.
    pub fn int_var(&mut self, domain: impl RangeBounds<i64>, name: impl Into<String>) -> IntVar {
        let index = index(self.proto.variables.len());
        self.proto.variables.push(IntegerVariableProto {
            name: name.into(),
            domain: linear_expr::bounds(&domain).into(),
        });
        IntVar(index)
    }

    /// Adds a true/false variable.
    pub fn bool_var(&mut self, name: impl Into<String>) -> BoolVar {
        BoolVar(self.int_var(0..=1, name).0)
    }

    /// Adds a comparison, such as `(x + y).at_most(10)`.
    pub fn add(&mut self, comparison: Comparison) -> Constraint<'_> {
        let Comparison { expr, ranges } = comparison;
        // The extremes mean "no limit", so they must not move with the constant.
        let shift = |b: i64| match b {
            i64::MIN | i64::MAX => b,
            _ => b.saturating_sub(expr.constant),
        };
        self.add_proto(Kind::Linear(LinearConstraintProto {
            domain: ranges.into_iter().flatten().map(shift).collect(),
            vars: expr.terms.keys().copied().collect(),
            coeffs: expr.terms.values().copied().collect(),
        }))
    }

    /// Requires at least one of `vars` to be true.
    pub fn add_at_least_one(&mut self, vars: impl IntoIterator<Item = BoolVar>) -> Constraint<'_> {
        self.add_proto(Kind::BoolOr(literals(vars)))
    }

    /// Requires at most one of `vars` to be true.
    pub fn add_at_most_one(&mut self, vars: impl IntoIterator<Item = BoolVar>) -> Constraint<'_> {
        self.add_proto(Kind::AtMostOne(literals(vars)))
    }

    /// Requires exactly one of `vars` to be true.
    pub fn add_exactly_one(&mut self, vars: impl IntoIterator<Item = BoolVar>) -> Constraint<'_> {
        self.add_proto(Kind::ExactlyOne(literals(vars)))
    }

    /// Requires `then` to be true whenever `condition` is.
    pub fn add_implication(&mut self, condition: BoolVar, then: BoolVar) -> Constraint<'_> {
        self.add_at_least_one([then]).only_if(condition)
    }

    /// Requires all expressions to take different values.
    pub fn add_all_different<E: Into<LinearExpr>>(
        &mut self,
        exprs: impl IntoIterator<Item = E>,
    ) -> Constraint<'_> {
        let exprs = exprs.into_iter().map(|e| e.into().into()).collect();
        self.add_proto(Kind::AllDiff(AllDifferentConstraintProto { exprs }))
    }

    /// Requires `target` to equal the largest of `exprs`.
    pub fn add_max_equality<E: Into<LinearExpr>>(
        &mut self,
        target: impl Into<LinearExpr>,
        exprs: impl IntoIterator<Item = E>,
    ) -> Constraint<'_> {
        self.add_proto(Kind::LinMax(LinearArgumentProto {
            target: Some(target.into().into()),
            exprs: exprs.into_iter().map(|e| e.into().into()).collect(),
        }))
    }

    /// Adds an interval of fixed `size`, which must not be negative. `start`
    /// may use at most one variable.
    pub fn fixed_interval(&mut self, start: impl Into<LinearExpr>, size: i64) -> Interval {
        let start = start.into();
        // CP-SAT doesn't enforce start + size == end itself. Deriving `end`
        // from `start` makes it hold without an extra constraint.
        let end = &start + size;
        let interval = Interval(index(self.proto.constraints.len()));
        self.add_proto(Kind::Interval(IntervalConstraintProto {
            start: Some(start.into()),
            size: Some(LinearExpr::from_constant(size).into()),
            end: Some(end.into()),
        }));
        interval
    }

    /// Like [`fixed_interval`](Self::fixed_interval), but the interval only
    /// exists if `present` is true. Other constraints ignore it otherwise.
    pub fn optional_fixed_interval(
        &mut self,
        start: impl Into<LinearExpr>,
        size: i64,
        present: BoolVar,
    ) -> Interval {
        let interval = self.fixed_interval(start, size);
        self.proto.constraints[interval.0 as usize]
            .enforcement_literal
            .push(present.literal());
        interval
    }

    /// Requires that no two intervals overlap. Touching ends are fine.
    pub fn add_no_overlap(
        &mut self,
        intervals: impl IntoIterator<Item = Interval>,
    ) -> Constraint<'_> {
        let intervals = intervals.into_iter().map(Interval::index).collect();
        self.add_proto(Kind::NoOverlap(NoOverlapConstraintProto { intervals }))
    }

    /// Adds any constraint CP-SAT has, including those without a method here.
    ///
    /// ```
    /// use or_tools_rs::proto::CumulativeConstraintProto;
    /// use or_tools_rs::proto::constraint_proto::Constraint;
    /// use or_tools_rs::{CpModel, LinearExpr};
    ///
    /// // Two tasks may run at once only if their demands fit the capacity.
    /// let mut model = CpModel::new();
    /// let starts = [model.int_var(0..=9, "a"), model.int_var(0..=9, "b")];
    /// let tasks = starts.map(|start| model.fixed_interval(start, 3));
    /// model.add_proto(Constraint::Cumulative(CumulativeConstraintProto {
    ///     capacity: Some(LinearExpr::from_constant(5).into()),
    ///     intervals: tasks.iter().map(|task| task.index()).collect(),
    ///     demands: [3, 4].map(|d| LinearExpr::from_constant(d).into()).into(),
    /// }));
    /// let solution = model.solve()?;
    /// assert!((solution[starts[0]] - solution[starts[1]]).abs() >= 3);
    /// # Ok::<(), or_tools_rs::SolveError>(())
    /// ```
    pub fn add_proto(&mut self, constraint: Kind) -> Constraint<'_> {
        self.proto.constraints.push(ConstraintProto {
            constraint: Some(constraint),
            ..Default::default()
        });
        let proto = self.proto.constraints.last_mut().expect("just pushed");
        Constraint { proto }
    }

    /// Minimizes `expr`, replacing any earlier objective.
    pub fn minimize(&mut self, expr: impl Into<LinearExpr>) {
        self.set_objective(expr.into(), 1.0);
    }

    /// Maximizes `expr`, replacing any earlier objective.
    pub fn maximize(&mut self, expr: impl Into<LinearExpr>) {
        self.set_objective(-expr.into(), -1.0);
    }

    /// Solves the model with default settings. Use [`Solver`] to set a time
    /// limit, print the log or stop the search.
    pub fn solve(&self) -> Result<Solution, SolveError> {
        Solver::new().solve(self)
    }

    /// The generated message behind this model.
    #[must_use]
    pub fn proto(&self) -> &CpModelProto {
        &self.proto
    }

    /// Direct access to the generated message, for features without a method
    /// here. Removing or reordering entries invalidates existing variables and
    /// intervals.
    #[must_use]
    pub fn proto_mut(&mut self) -> &mut CpModelProto {
        &mut self.proto
    }

    fn set_objective(&mut self, expr: LinearExpr, scaling_factor: f64) {
        self.proto.objective = Some(CpObjectiveProto {
            vars: expr.terms.keys().copied().collect(),
            coeffs: expr.terms.values().copied().collect(),
            offset: expr.constant as f64,
            scaling_factor,
            ..Default::default()
        });
    }
}

fn literals(vars: impl IntoIterator<Item = BoolVar>) -> BoolArgumentProto {
    BoolArgumentProto {
        literals: vars.into_iter().map(BoolVar::literal).collect(),
    }
}

fn index(len: usize) -> i32 {
    i32::try_from(len).expect("CP-SAT models hold at most i32::MAX entries")
}
