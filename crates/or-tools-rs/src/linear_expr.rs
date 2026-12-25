use std::collections::BTreeMap;
use std::iter::Sum;
use std::mem;
use std::ops::{Add, AddAssign, Bound, Mul, MulAssign, Neg, Not, RangeBounds, Sub, SubAssign};

use crate::proto::LinearExpressionProto;

/// An integer variable of the [`CpModel`](crate::CpModel) that created it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct IntVar(pub(crate) i32);

/// A true/false variable of the [`CpModel`](crate::CpModel) that created it, or
/// the negation of one: `!b`. In arithmetic, true is 1 and false is 0.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct BoolVar(pub(crate) i32);

/// A sum of integer multiples of variables plus a constant, such as
/// `2 * x + y - 3`.
///
/// Arithmetic panics if a coefficient or the constant overflows an `i64`.
#[derive(Clone, Debug, Default)]
#[must_use = "an expression does nothing until it is used in a model"]
pub struct LinearExpr {
    /// Coefficient by variable index, so each variable appears once.
    pub(crate) terms: BTreeMap<i32, i64>,
    pub(crate) constant: i64,
}

/// A comparison such as `x.at_most(y + 1)`, to pass to
/// [`CpModel::add`](crate::CpModel::add).
#[derive(Clone, Debug)]
#[must_use = "a comparison does nothing until it is passed to `CpModel::add`"]
pub struct Comparison {
    pub(crate) expr: LinearExpr,
    /// Inclusive ranges that `expr` may fall in, constant included.
    pub(crate) ranges: Vec<[i64; 2]>,
}

impl IntVar {
    /// The variable's position in the generated messages.
    #[must_use]
    pub fn index(self) -> i32 {
        self.0
    }
}

impl BoolVar {
    /// The literal that stands for this variable in the generated messages:
    /// its position, or `-position - 1` if negated.
    #[must_use]
    pub fn literal(self) -> i32 {
        self.0
    }
}

impl Not for BoolVar {
    type Output = BoolVar;
    fn not(self) -> BoolVar {
        BoolVar(!self.0)
    }
}

impl LinearExpr {
    /// An expression without variables. Methods that take `impl
    /// Into<LinearExpr>` also accept a plain `i64`.
    pub fn from_constant(constant: i64) -> Self {
        LinearExpr {
            terms: BTreeMap::new(),
            constant,
        }
    }

    fn plus(mut self, rhs: LinearExpr) -> LinearExpr {
        for (var, coeff) in rhs.terms {
            let sum = self.terms.entry(var).or_insert(0);
            *sum = sum.checked_add(coeff).expect("coefficient overflow");
        }
        self.constant = self
            .constant
            .checked_add(rhs.constant)
            .expect("constant overflow");
        self
    }

    fn times(mut self, rhs: i64) -> LinearExpr {
        for coeff in self.terms.values_mut() {
            *coeff = coeff.checked_mul(rhs).expect("coefficient overflow");
        }
        self.constant = self.constant.checked_mul(rhs).expect("constant overflow");
        self
    }
}

impl From<i64> for LinearExpr {
    fn from(constant: i64) -> Self {
        LinearExpr::from_constant(constant)
    }
}

impl From<IntVar> for LinearExpr {
    fn from(var: IntVar) -> Self {
        LinearExpr {
            terms: BTreeMap::from([(var.0, 1)]),
            constant: 0,
        }
    }
}

impl From<BoolVar> for LinearExpr {
    fn from(var: BoolVar) -> Self {
        if var.0 >= 0 {
            LinearExpr::from(IntVar(var.0))
        } else {
            1 - IntVar(!var.0)
        }
    }
}

impl From<&IntVar> for LinearExpr {
    fn from(var: &IntVar) -> Self {
        (*var).into()
    }
}

impl From<&BoolVar> for LinearExpr {
    fn from(var: &BoolVar) -> Self {
        (*var).into()
    }
}

impl From<&LinearExpr> for LinearExpr {
    fn from(expr: &LinearExpr) -> Self {
        expr.clone()
    }
}

impl From<LinearExpr> for LinearExpressionProto {
    fn from(expr: LinearExpr) -> Self {
        LinearExpressionProto {
            vars: expr.terms.keys().copied().collect(),
            coeffs: expr.terms.values().copied().collect(),
            offset: expr.constant,
        }
    }
}

/// Lets each type, and references to it, be used on either side of `+`, `-` and
/// `*`.
macro_rules! arithmetic {
    ($($t:ty),*) => {$(
        impl<R: Into<LinearExpr>> Add<R> for $t {
            type Output = LinearExpr;
            fn add(self, rhs: R) -> LinearExpr {
                LinearExpr::from(self).plus(rhs.into())
            }
        }
        impl<R: Into<LinearExpr>> Sub<R> for $t {
            type Output = LinearExpr;
            fn sub(self, rhs: R) -> LinearExpr {
                LinearExpr::from(self).plus(rhs.into().times(-1))
            }
        }
        impl Mul<i64> for $t {
            type Output = LinearExpr;
            fn mul(self, rhs: i64) -> LinearExpr {
                LinearExpr::from(self).times(rhs)
            }
        }
        impl Neg for $t {
            type Output = LinearExpr;
            fn neg(self) -> LinearExpr {
                LinearExpr::from(self).times(-1)
            }
        }
        impl Add<$t> for i64 {
            type Output = LinearExpr;
            fn add(self, rhs: $t) -> LinearExpr {
                LinearExpr::from(self) + rhs
            }
        }
        impl Sub<$t> for i64 {
            type Output = LinearExpr;
            fn sub(self, rhs: $t) -> LinearExpr {
                LinearExpr::from(self) - rhs
            }
        }
        impl Mul<$t> for i64 {
            type Output = LinearExpr;
            fn mul(self, rhs: $t) -> LinearExpr {
                rhs * self
            }
        }
    )*};
}
arithmetic!(IntVar, &IntVar, BoolVar, &BoolVar, LinearExpr, &LinearExpr);

impl<R: Into<LinearExpr>> AddAssign<R> for LinearExpr {
    fn add_assign(&mut self, rhs: R) {
        *self = mem::take(self) + rhs;
    }
}

impl<R: Into<LinearExpr>> SubAssign<R> for LinearExpr {
    fn sub_assign(&mut self, rhs: R) {
        *self = mem::take(self) - rhs;
    }
}

impl MulAssign<i64> for LinearExpr {
    fn mul_assign(&mut self, rhs: i64) {
        *self = mem::take(self) * rhs;
    }
}

impl<T: Into<LinearExpr>> Sum<T> for LinearExpr {
    fn sum<I: Iterator<Item = T>>(iter: I) -> Self {
        iter.fold(LinearExpr::default(), |sum, term| sum + term)
    }
}

// These aren't called `le` or `eq` because `Iterator` closures often hold an
// `&IntVar`, on which `eq` would mean `PartialEq::eq`.
macro_rules! comparisons {
    ($($t:ty),*) => {$(
        impl $t {
            /// `self <= rhs`
            pub fn at_most(self, rhs: impl Into<LinearExpr>) -> Comparison {
                (self - rhs).within(..=0)
            }

            /// `self >= rhs`
            pub fn at_least(self, rhs: impl Into<LinearExpr>) -> Comparison {
                (self - rhs).within(0..)
            }

            /// `self == rhs`
            pub fn equals(self, rhs: impl Into<LinearExpr>) -> Comparison {
                (self - rhs).within(0..=0)
            }

            /// `self != rhs`
            pub fn not_equals(self, rhs: impl Into<LinearExpr>) -> Comparison {
                Comparison {
                    expr: self - rhs,
                    ranges: vec![[i64::MIN, -1], [1, i64::MAX]],
                }
            }

            /// `self` lies in `range`, such as `1..=5` or `3..`.
            pub fn within(self, range: impl RangeBounds<i64>) -> Comparison {
                Comparison { expr: self.into(), ranges: vec![bounds(&range)] }
            }
        }
    )*};
}
comparisons!(IntVar, BoolVar, LinearExpr);

/// Inclusive bounds, with the `i64` extremes standing for "no limit".
pub(crate) fn bounds(range: &impl RangeBounds<i64>) -> [i64; 2] {
    let lo = match range.start_bound() {
        Bound::Included(&b) => b,
        Bound::Excluded(&b) => b.saturating_add(1),
        Bound::Unbounded => i64::MIN,
    };
    let hi = match range.end_bound() {
        Bound::Included(&b) => b,
        Bound::Excluded(&b) => b.saturating_sub(1),
        Bound::Unbounded => i64::MAX,
    };
    [lo, hi]
}
