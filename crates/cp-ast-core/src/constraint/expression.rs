use super::types::ArithOp;
use crate::structure::{Ident, Reference};

pub use super::expression_syntax::{format_expression, try_parse_expression_str};

/// Expression in constraints — represents numeric formulas.
///
/// Rev.1: 5 variants replacing the old 4.
/// Lit/Var/BinOp/Pow/FnCall.
#[derive(Debug, Clone, PartialEq)]
pub enum Expression {
    /// Integer literal: 1, 42, 1000000007.
    Lit(i64),
    /// Variable reference, such as `N` or `A[i]`.
    Var(Reference),
    /// Binary arithmetic: lhs op rhs.
    BinOp {
        op: ArithOp,
        lhs: Box<Expression>,
        rhs: Box<Expression>,
    },
    /// Power: base^exp (e.g., 10^9, 2^30).
    Pow {
        base: Box<Expression>,
        exp: Box<Expression>,
    },
    /// Function call: min(a,b), max(a,b), abs(x), len(arr).
    FnCall { name: Ident, args: Vec<Expression> },
}

impl Expression {
    /// Evaluate to a constant if possible (no variable references).
    #[must_use]
    pub fn evaluate_constant(&self) -> Option<i64> {
        match self {
            Self::Lit(v) => Some(*v),
            Self::Var(_) | Self::FnCall { .. } => None,
            Self::BinOp { op, lhs, rhs } => {
                let l = lhs.evaluate_constant()?;
                let r = rhs.evaluate_constant()?;
                match op {
                    ArithOp::Add => l.checked_add(r),
                    ArithOp::Sub => l.checked_sub(r),
                    ArithOp::Mul => l.checked_mul(r),
                    ArithOp::Div => {
                        if r == 0 {
                            None
                        } else {
                            l.checked_div(r)
                        }
                    }
                }
            }
            Self::Pow { base, exp } => {
                let b = base.evaluate_constant()?;
                let e = exp.evaluate_constant()?;
                let e_u32 = u32::try_from(e).ok()?;
                b.checked_pow(e_u32)
            }
        }
    }
}

/// Parse a compact numeric expression string used by editor actions.
///
/// This parser intentionally supports the small expression language accepted by
/// the UI: integer literals, variable names, binary arithmetic, power, and
/// simple function calls such as `min(N,5)`.
#[must_use]
pub fn parse_expression_str(input: &str) -> Expression {
    // Preserve incomplete legacy structure drafts; constraint editing uses the
    // checked parser before an Action is produced.
    try_parse_expression_str(input)
        .unwrap_or_else(|_| Expression::Var(Reference::Unresolved(Ident::new(input.trim()))))
}
