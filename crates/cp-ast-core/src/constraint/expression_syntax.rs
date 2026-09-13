use super::{ArithOp, Expression};
use crate::structure::{Ident, Reference};

/// Parse integer arithmetic without converting malformed input into a variable.
/// Power is right associative and binds more tightly than unary minus.
///
/// # Errors
/// Returns a diagnostic for invalid syntax, oversized input, or integer overflow.
pub fn try_parse_expression_str(input: &str) -> Result<Expression, String> {
    if input.len() > 512 {
        return Err("式は512バイト以内で入力してください".to_owned());
    }
    let mut parser = Parser { rest: input.trim() };
    let expression = parser.binary(0)?;
    if !parser.rest.trim().is_empty() {
        return Err(format!("式の末尾「{}」を確認してください", parser.rest));
    }
    Ok(expression)
}

struct Parser<'a> {
    rest: &'a str,
}

impl Parser<'_> {
    fn take(&mut self, token: char) -> bool {
        self.rest = self.rest.trim_start();
        if let Some(rest) = self.rest.strip_prefix(token) {
            self.rest = rest;
            true
        } else {
            false
        }
    }

    fn binary(&mut self, minimum: u8) -> Result<Expression, String> {
        let mut lhs = if self.take('-') {
            // Permit i64::MIN, whose unsigned magnitude is not an i64.
            let start = self.rest.trim_start();
            if let Some(rest) = start.strip_prefix("9223372036854775808") {
                if rest.starts_with(|c: char| c.is_ascii_digit())
                    || rest.trim_start().starts_with('^')
                {
                    return Err("整数が扱える範囲を超えています".to_owned());
                }
                self.rest = rest;
                Expression::Lit(i64::MIN)
            } else {
                let rhs = self.binary(3)?;
                match rhs {
                    Expression::Lit(n) => {
                        Expression::Lit(n.checked_neg().ok_or("整数が扱える範囲を超えています")?)
                    }
                    rhs => Expression::BinOp {
                        op: ArithOp::Sub,
                        lhs: Box::new(Expression::Lit(0)),
                        rhs: Box::new(rhs),
                    },
                }
            }
        } else if self.take('+') {
            self.binary(3)?
        } else {
            self.atom()?
        };
        loop {
            self.rest = self.rest.trim_start();
            let Some(operator) = self.rest.chars().next() else {
                break;
            };
            let (left, right) = match operator {
                '+' | '-' => (1, 2),
                '*' | '/' => (2, 3),
                '^' => (4, 4),
                _ => break,
            };
            if left < minimum {
                break;
            }
            self.rest = &self.rest[operator.len_utf8()..];
            let rhs = self.binary(right)?;
            lhs = if operator == '^' {
                Expression::Pow {
                    base: Box::new(lhs),
                    exp: Box::new(rhs),
                }
            } else {
                Expression::BinOp {
                    op: match operator {
                        '+' => ArithOp::Add,
                        '-' => ArithOp::Sub,
                        '*' => ArithOp::Mul,
                        _ => ArithOp::Div,
                    },
                    lhs: Box::new(lhs),
                    rhs: Box::new(rhs),
                }
            };
        }
        Ok(lhs)
    }

    fn atom(&mut self) -> Result<Expression, String> {
        if self.take('(') {
            let value = self.binary(0)?;
            if !self.take(')') {
                return Err("閉じ括弧 ) が必要です".to_owned());
            }
            return Ok(value);
        }
        self.rest = self.rest.trim_start();
        let start = self.rest;
        let Some(first) = start.chars().next() else {
            return Err("数値または変数を入力してください".to_owned());
        };
        if first.is_ascii_digit() {
            let end = start
                .find(|c: char| !c.is_ascii_digit())
                .unwrap_or(start.len());
            self.rest = &start[end..];
            return start[..end]
                .parse::<i64>()
                .map(Expression::Lit)
                .map_err(|_| "整数が扱える範囲を超えています".to_owned());
        }
        if !first.is_alphabetic() && first != '_' {
            return Err(format!("「{first}」の位置に数値または変数が必要です"));
        }
        let end = start
            .find(|c: char| !c.is_alphanumeric() && c != '_')
            .unwrap_or(start.len());
        let name = &start[..end];
        self.rest = &start[end..];
        if !self.take('(') {
            return Ok(Expression::Var(Reference::Unresolved(Ident::new(name))));
        }
        let mut args = Vec::new();
        if !self.take(')') {
            loop {
                args.push(self.binary(0)?);
                if self.take(')') {
                    break;
                }
                if !self.take(',') {
                    return Err("関数の引数は , で区切り、) で閉じてください".to_owned());
                }
            }
        }
        Ok(Expression::FnCall {
            name: Ident::new(name),
            args,
        })
    }
}

/// Editable expression text that preserves the AST's precedence and grouping.
#[must_use]
pub fn format_expression(expression: &Expression, name: &impl Fn(&Reference) -> String) -> String {
    fn precedence(e: &Expression) -> u8 {
        match e {
            Expression::BinOp {
                op: ArithOp::Add | ArithOp::Sub,
                ..
            } => 1,
            Expression::BinOp { .. } => 2,
            Expression::Lit(n) if *n < 0 => 3,
            Expression::Pow { .. } => 4,
            _ => 5,
        }
    }
    let child = |expr: &Expression, minimum: u8| {
        let text = format_expression(expr, name);
        if precedence(expr) < minimum {
            format!("({text})")
        } else {
            text
        }
    };
    match expression {
        Expression::Lit(n) => n.to_string(),
        Expression::Var(reference) => name(reference),
        Expression::BinOp { op, lhs, rhs } => {
            let (symbol, level) = match op {
                ArithOp::Add => ("+", 1),
                ArithOp::Sub => ("-", 1),
                ArithOp::Mul => ("*", 2),
                ArithOp::Div => ("/", 2),
            };
            format!("{}{symbol}{}", child(lhs, level), child(rhs, level + 1))
        }
        Expression::Pow { base, exp } => format!("{}^{}", child(base, 5), child(exp, 4)),
        Expression::FnCall {
            name: function,
            args,
        } => format!(
            "{}({})",
            function.as_str(),
            args.iter()
                .map(|arg| format_expression(arg, name))
                .collect::<Vec<_>>()
                .join(",")
        ),
    }
}
