use super::colour::Rgba;
use super::tokens::{Token, split, trimmed, words};
use serde_json::{Value as Json, json};

const REACH: f64 = 1e6;

#[derive(Clone, Debug)]
pub struct Context {
    pub em: f64,
    pub parent: f64,
    pub parent_ex: f64,
    pub rem: f64,
    pub zero: f64,
    pub ex: f64,
    pub line: f64,
    pub width: f64,
    pub height: f64,
    pub dark: bool,
    pub colour: Rgba,
    pub folder: String,
}

impl Default for Context {
    fn default() -> Self {
        Self {
            em: 16.0,
            parent: 16.0,
            parent_ex: 8.0,
            rem: 16.0,
            zero: 8.0,
            ex: 8.0,
            line: 19.0,
            width: 800.0,
            height: 600.0,
            dark: false,
            colour: [0.0, 0.0, 0.0, 1.0],
            folder: String::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Expr {
    Linear(f64, f64),
    Min(Vec<Expr>),
    Max(Vec<Expr>),
    Sum(Vec<Expr>),
}

impl Expr {
    pub fn px(px: f64) -> Self {
        Self::Linear(px, 0.0)
    }

    pub fn json(&self) -> Json {
        let all = |args: &[Self]| args.iter().map(Self::json).collect::<Vec<_>>();
        let tidy = |value: f64| {
            let value = (value * 1e4).round() / 1e4;
            value.clamp(-REACH, REACH)
        };
        match self {
            Self::Linear(px, 0.0) => json!(tidy(*px)),
            Self::Linear(px, share) => json!([tidy(*px), tidy(*share)]),
            Self::Min(args) => json!({"min": all(args)}),
            Self::Max(args) => json!({"max": all(args)}),
            Self::Sum(args) => json!({"sum": all(args)}),
        }
    }

    pub fn plain(&self) -> Option<f64> {
        match self {
            Self::Linear(px, 0.0) => Some(*px),
            _ => None,
        }
    }

    fn scale(self, by: f64) -> Self {
        let all = |args: Vec<Self>| args.into_iter().map(|arg| arg.scale(by)).collect();
        match self {
            Self::Linear(px, share) => Self::Linear(px * by, share * by),
            Self::Min(args) if by >= 0.0 => Self::Min(all(args)),
            Self::Max(args) if by >= 0.0 => Self::Max(all(args)),
            Self::Min(args) => Self::Max(all(args)),
            Self::Max(args) => Self::Min(all(args)),
            Self::Sum(args) => Self::Sum(all(args)),
        }
    }

    fn plus(self, other: Self) -> Self {
        match (self, other) {
            (Self::Linear(a, b), Self::Linear(c, d)) => Self::Linear(a + c, b + d),
            (Self::Sum(mut args), other) => {
                args.push(other);
                Self::Sum(args)
            }
            (one, other) => Self::Sum(vec![one, other]),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Quantity {
    Number(f64),
    Percent(f64),
    Length(Expr),
    Angle(f64),
    Time(f64),
    Share(f64),
}

impl Quantity {
    fn scale(self, by: f64) -> Self {
        match self {
            Self::Number(value) => Self::Number(value * by),
            Self::Percent(value) => Self::Percent(value * by),
            Self::Length(expr) => Self::Length(expr.scale(by)),
            Self::Angle(value) => Self::Angle(value * by),
            Self::Time(value) => Self::Time(value * by),
            Self::Share(value) => Self::Share(value * by),
        }
    }

    pub fn expr(self) -> Option<Expr> {
        match self {
            Self::Length(expr) => Some(expr),
            Self::Percent(share) => Some(Expr::Linear(0.0, share)),
            Self::Number(0.0) => Some(Expr::px(0.0)),
            _ => None,
        }
    }

    fn plus(self, other: Self) -> Option<Self> {
        Some(match (self, other) {
            (Self::Number(a), Self::Number(b)) => Self::Number(a + b),
            (Self::Percent(a), Self::Percent(b)) => Self::Percent(a + b),
            (Self::Angle(a), Self::Angle(b)) => Self::Angle(a + b),
            (Self::Time(a), Self::Time(b)) => Self::Time(a + b),
            (
                a @ (Self::Length(_) | Self::Percent(_)),
                b @ (Self::Length(_) | Self::Percent(_)),
            ) => Self::Length(a.expr()?.plus(b.expr()?)),
            _ => return None,
        })
    }

    fn same(&self) -> Option<f64> {
        match self {
            Self::Number(value) | Self::Percent(value) | Self::Angle(value) | Self::Time(value) => {
                Some(*value)
            }
            Self::Length(expr) => expr.plain(),
            Self::Share(_) => None,
        }
    }
}

pub fn evaluate(tokens: &[Token], context: &Context) -> Result<Quantity, String> {
    match trimmed(tokens) {
        [token] => one(token, context),
        [] => Err("a value is missing".into()),
        many => Err(format!(
            "{} is more than one value",
            super::tokens::print(many)
        )),
    }
}

fn one(token: &Token, context: &Context) -> Result<Quantity, String> {
    Ok(match token {
        Token::Number(number) => Quantity::Number(*number),
        Token::Percent(share) => Quantity::Percent(*share),
        Token::Dimension(number, unit) => return dimension(*number, unit, context),
        Token::Function(name, args) => return function(name, args, context),
        Token::Group('(', inner) => return sum(inner, context),
        other => return Err(format!("{other} is not a number or a length")),
    })
}

fn dimension(number: f64, unit: &str, context: &Context) -> Result<Quantity, String> {
    let (width, height) = (context.width / 100.0, context.height / 100.0);
    let px = match unit {
        "px" => 1.0,
        "em" => context.em,
        "rem" => context.rem,
        "ch" => context.zero,
        "ex" => context.ex,
        "lh" => context.line,
        "pt" => 4.0 / 3.0,
        "in" => 96.0,
        "cm" => 96.0 / 2.54,
        "mm" => 9.6 / 2.54,
        "vw" | "svw" | "dvw" | "lvw" | "cqw" | "cqi" | "vi" => width,
        "vh" | "svh" | "dvh" | "lvh" | "cqh" | "vb" => height,
        "vmin" => width.min(height),
        "vmax" => width.max(height),
        "deg" => return Ok(Quantity::Angle(number)),
        "rad" => return Ok(Quantity::Angle(number.to_degrees())),
        "turn" => return Ok(Quantity::Angle(number * 360.0)),
        "grad" => return Ok(Quantity::Angle(number * 0.9)),
        "s" => return Ok(Quantity::Time(number)),
        "ms" => return Ok(Quantity::Time(number / 1000.0)),
        "fr" => return Ok(Quantity::Share(number)),
        other => {
            return Err(format!(
                "the unit {other} is not supported; use px, em, rem, %, vw, vh, fr, deg, turn, s or ms"
            ));
        }
    };
    Ok(Quantity::Length(Expr::px(
        (number * px).clamp(-REACH, REACH),
    )))
}

fn function(name: &str, args: &[Token], context: &Context) -> Result<Quantity, String> {
    let list = || -> Result<Vec<Quantity>, String> {
        split(args, &Token::Comma)
            .into_iter()
            .map(|part| sum(part, context))
            .collect()
    };
    match name {
        "calc" => sum(args, context),
        "min" | "max" => extreme(name == "min", list()?),
        "clamp" => match <[Quantity; 3]>::try_from(list()?) {
            Ok([low, middle, high]) => {
                extreme(false, vec![low, extreme(true, vec![middle, high])?])
            }
            Err(_) => Err("clamp() takes three values".into()),
        },
        "abs" | "sign" | "round" | "mod" | "rem" | "sin" | "cos" | "tan" | "sqrt" | "pow"
        | "hypot" => math(name, &list()?),
        other => Err(format!(
            "{other}() is not supported here; use calc(), min(), max() or clamp()"
        )),
    }
}

fn math(name: &str, args: &[Quantity]) -> Result<Quantity, String> {
    let bad = || format!("{name}() needs plain numbers here");
    let number = |index: usize| args.get(index).and_then(Quantity::same).ok_or_else(bad);
    let radians = || match args.first() {
        Some(Quantity::Angle(degrees)) => Ok(degrees.to_radians()),
        _ => number(0),
    };
    let first = number(0)?;
    let value = match name {
        "sin" => return Ok(Quantity::Number(radians()?.sin())),
        "cos" => return Ok(Quantity::Number(radians()?.cos())),
        "tan" => return Ok(Quantity::Number(radians()?.tan())),
        "sign" => return Ok(Quantity::Number(first.signum())),
        "sqrt" => first.max(0.0).sqrt(),
        "pow" => first.powf(number(1)?),
        "hypot" => first.hypot(number(1)?),
        "mod" | "rem" => first.rem_euclid(number(1)?),
        "round" => {
            let step = if args.len() > 1 { number(1)? } else { 1.0 };
            (first / step).round() * step
        }
        _ => first.abs(),
    };
    if !value.is_finite() {
        return Err(format!("{name}() has no finite result"));
    }
    Ok(match args.first() {
        Some(Quantity::Length(_)) => Quantity::Length(Expr::px(value)),
        Some(Quantity::Percent(_)) => Quantity::Percent(value),
        Some(Quantity::Angle(_)) => Quantity::Angle(value),
        Some(Quantity::Time(_)) => Quantity::Time(value),
        _ => Quantity::Number(value),
    })
}

fn extreme(least: bool, args: Vec<Quantity>) -> Result<Quantity, String> {
    let kind = |quantity: &Quantity| match quantity {
        Quantity::Number(_) => 0,
        Quantity::Angle(_) => 1,
        Quantity::Time(_) => 2,
        Quantity::Share(_) => 3,
        _ => 4,
    };
    let name = if least { "min()" } else { "max()" };
    let Some(first) = args.first().map(kind) else {
        return Err(format!("{name} needs a value"));
    };
    if args.iter().any(|arg| kind(arg) != first) || first == 3 {
        return Err(format!("{name} mixes different kinds of values"));
    }
    let percents = args
        .iter()
        .filter(|arg| matches!(arg, Quantity::Percent(_)))
        .count();
    let plain: Option<Vec<f64>> = args.iter().map(Quantity::same).collect();
    if let Some(plain) = plain.filter(|_| percents == 0 || percents == args.len()) {
        let pick = if least { f64::min } else { f64::max };
        let best = plain.iter().copied().reduce(pick);
        let found = plain
            .iter()
            .position(|value| Some(*value) == best)
            .unwrap_or(0);
        return args
            .into_iter()
            .nth(found)
            .ok_or_else(|| format!("{name} needs a value"));
    }
    let exprs: Option<Vec<Expr>> = args.into_iter().map(Quantity::expr).collect();
    let exprs = exprs.ok_or_else(|| format!("{name} mixes different kinds of values"))?;
    Ok(Quantity::Length(if least {
        Expr::Min(exprs)
    } else {
        Expr::Max(exprs)
    }))
}

fn sum(tokens: &[Token], context: &Context) -> Result<Quantity, String> {
    let mut total: Option<Quantity> = None;
    let mut sign = 1.0;
    let mut product: Vec<Token> = Vec::new();
    let mut parts: Vec<(f64, Vec<Token>)> = Vec::new();
    for token in words(tokens) {
        let ends = matches!(product.last(), Some(last) if !matches!(last, Token::Delim('*' | '/')));
        match token {
            Token::Delim(delim @ ('+' | '-')) if ends => {
                parts.push((sign, std::mem::take(&mut product)));
                sign = if *delim == '-' { -1.0 } else { 1.0 };
            }
            token => product.push(token.clone()),
        }
    }
    parts.push((sign, product));
    for (sign, product) in parts {
        let value = multiply(&product, context)?.scale(sign);
        total = Some(match total {
            None => value,
            Some(total) => total.plus(value).ok_or(
                "calc() adds values of different kinds; both sides of + and - need a unit",
            )?,
        });
    }
    total.ok_or_else(|| "calc() is empty".into())
}

fn multiply(tokens: &[Token], context: &Context) -> Result<Quantity, String> {
    let bad = || format!("calc() cannot read {}", super::tokens::print(tokens));
    let mut parts = tokens.iter();
    let mut total = one(parts.next().ok_or_else(bad)?, context)?;
    while let Some(operator) = parts.next() {
        let next = one(parts.next().ok_or_else(bad)?, context)?;
        total = match (operator, total, next) {
            (Token::Delim('*'), Quantity::Number(by), value)
            | (Token::Delim('*'), value, Quantity::Number(by)) => value.scale(by),
            (Token::Delim('/'), value, Quantity::Number(by)) if by != 0.0 => value.scale(1.0 / by),
            (Token::Delim('/'), ..) => {
                return Err("calc() divides only by a number other than 0".into());
            }
            _ => return Err(bad()),
        };
    }
    Ok(total)
}
