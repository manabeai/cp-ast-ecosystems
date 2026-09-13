use super::draft_action::{ConstraintDraft, build_constraint_actions_from_draft};
use super::{Action, AstEngine};
use crate::constraint::expression::{format_expression, try_parse_expression_str};
use crate::constraint::{ArithOp, Constraint, Expression};
use crate::projection::ExprCandidate;
use crate::projection::full_projection::constraint_expression_candidates;
use crate::structure::{Ident, Reference};

/// Check a draft against the current document before producing its atomic edit.
///
/// # Errors
/// Rejects malformed expressions, illegal references and impossible constant bounds.
pub fn build_validated_constraint_actions(
    engine: &AstEngine,
    draft: &ConstraintDraft,
) -> Result<Vec<Action>, String> {
    if !engine.structure.contains(draft.target_id) {
        return Err("編集対象がありません。変数を選び直してください".to_owned());
    }
    let candidates = constraint_expression_candidates(engine, Some(draft.target_id));
    let parse = |input: Option<&String>, field: &str| {
        let expression = try_parse_expression_str(input.map_or("", String::as_str))
            .map_err(|error| format!("{field}: {error}"))?;
        validate_expression(&expression, &candidates).map_err(|error| format!("{field}: {error}"))
    };
    match draft.template.as_str() {
        "Range" | "StringLength" => {
            let lower = parse(draft.lower.as_ref(), "下限")?;
            let upper = parse(draft.upper.as_ref(), "上限")?;
            if draft.template == "StringLength"
                && (lower.is_some_and(|n| n < 0) || upper.is_some_and(|n| n < 0))
            {
                return Err("文字列長には0以上の値を指定してください".to_owned());
            }
            if let (Some(lower), Some(upper)) = (lower, upper) {
                if lower > upper {
                    return Err("下限は上限以下にしてください".to_owned());
                }
            }
        }
        "SumBound" => {
            if !constraint_expression_candidates(engine, None)
                .iter()
                .any(|candidate| candidate.node_id == draft.target_id)
            {
                return Err("総和の対象には数値の変数を選んでください".to_owned());
            }
            parse(draft.upper.as_ref(), "総和の上限")?;
        }
        _ => {}
    }
    if let Some(id) = draft.existing_constraint_id {
        let constraint = engine
            .constraints
            .get(id)
            .ok_or("制約がありません。編集を開き直してください")?;
        let (Constraint::Range { target, .. }
        | Constraint::StringLength { target, .. }
        | Constraint::CharSet { target, .. }
        | Constraint::SumBound {
            variable: target, ..
        }) = constraint
        else {
            return Err("この制約は数式エディターから編集できません".to_owned());
        };
        if *target != Reference::VariableRef(draft.target_id) {
            return Err("制約の編集対象が一致しません".to_owned());
        }
    }
    build_constraint_actions_from_draft(draft)
}

// Evaluate only constant subtrees. A variable-dependent bound is retained as an
// expression; generation resolves its value using the document's dependency graph.
fn validate_expression(
    expression: &Expression,
    candidates: &[ExprCandidate],
) -> Result<Option<i64>, String> {
    let overflow = || "計算結果が整数の範囲を超えています".to_owned();
    match expression {
        Expression::Lit(n) => Ok(Some(*n)),
        Expression::Var(Reference::Unresolved(name)) => {
            if candidates
                .iter()
                .any(|candidate| candidate.name == name.as_str())
            {
                Ok(None)
            } else {
                Err(format!(
                    "「{}」は参照できません。候補の数値変数を選んでください",
                    name.as_str()
                ))
            }
        }
        Expression::Var(_) => Err("変数名で入力してください".to_owned()),
        Expression::BinOp { op, lhs, rhs } => {
            let left = validate_expression(lhs, candidates)?;
            let right = validate_expression(rhs, candidates)?;
            if *op == ArithOp::Div && right == Some(0) {
                return Err("0で割ることはできません".to_owned());
            }
            let (Some(left), Some(right)) = (left, right) else {
                return Ok(None);
            };
            let value = match op {
                ArithOp::Add => left.checked_add(right),
                ArithOp::Sub => left.checked_sub(right),
                ArithOp::Mul => left.checked_mul(right),
                ArithOp::Div => left.checked_div(right),
            };
            value.map(Some).ok_or_else(overflow)
        }
        Expression::Pow { base, exp } => {
            let base = validate_expression(base, candidates)?;
            let exp = validate_expression(exp, candidates)?;
            let exp = exp
                .map(|n| u32::try_from(n).map_err(|_| "指数は0以上の整数にしてください".to_owned()))
                .transpose()?;
            match (base, exp) {
                (Some(base), Some(exp)) => base.checked_pow(exp).map(Some).ok_or_else(overflow),
                _ => Ok(None),
            }
        }
        Expression::FnCall { name, args } => {
            let name = name.as_str();
            if !matches!((name, args.len()), ("min" | "max", 2) | ("abs", 1)) {
                return Err("min・maxには2つ、absには1つの引数を指定してください".to_owned());
            }
            let values = args
                .iter()
                .map(|arg| validate_expression(arg, candidates))
                .collect::<Result<Vec<_>, _>>()?;
            let Some(values) = values.into_iter().collect::<Option<Vec<_>>>() else {
                return Ok(None);
            };
            match name {
                "min" => Ok(values.into_iter().min()),
                "max" => Ok(values.into_iter().max()),
                _ => values[0].checked_abs().map(Some).ok_or_else(overflow),
            }
        }
    }
}

/// Apply an editor operation to the whole current expression, preserving grouping.
///
/// # Errors
/// Rejects invalid operands or unknown operations.
pub fn compose_constraint_expression(
    base: &str,
    operation: &str,
    operand: &str,
) -> Result<String, String> {
    let base = try_parse_expression_str(base)?;
    let operand = try_parse_expression_str(operand)?;
    let expression = match operation {
        "power" => Expression::Pow {
            base: Box::new(base),
            exp: Box::new(operand),
        },
        "min" | "max" => Expression::FnCall {
            name: Ident::new(operation),
            args: vec![base, operand],
        },
        _ => Expression::BinOp {
            op: match operation {
                "add" => ArithOp::Add,
                "subtract" => ArithOp::Sub,
                "multiply" => ArithOp::Mul,
                "divide" => ArithOp::Div,
                _ => return Err("未対応の演算です".to_owned()),
            },
            lhs: Box::new(base),
            rhs: Box::new(operand),
        },
    };
    Ok(format_expression(
        &expression,
        &|reference| match reference {
            Reference::Unresolved(name) => name.as_str().to_owned(),
            _ => String::new(),
        },
    ))
}
