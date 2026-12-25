use super::colour::Rgba;
use super::tokens::{Token, split, trimmed, words};
use serde_json::{Value as Json, json};

const REACH: f64 = 1e6;
pub const UNWRITTEN: &str = "is not how CSS writes it";
pub const NO_COLOUR: &str = "is not a colour";

#[derive(Clone, Copy, Debug)]
pub struct Metrics {
    pub em: f64,
    pub ex: f64,
    pub zero: f64,
    pub cap: f64,
    pub wide: f64,
    pub line: f64,
}

impl Default for Metrics {
    fn default() -> Self {
        Self {
            em: 16.0,
            ex: 8.0,
            zero: 8.0,
            cap: 11.0,
            wide: 16.0,
            line: 19.0,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Context {
    pub own: Metrics,
    pub parent: Metrics,
    pub root: Metrics,
    pub width: f64,
    pub height: f64,
    pub container: (f64, f64),
    pub stands: bool,
    pub dark: bool,
    pub colour: Rgba,
    pub zoom: f64,
    pub scale: f64,
    pub weight: f64,
    pub sized: bool,
    pub folder: String,
}

impl Default for Context {
    fn default() -> Self {
        Self {
            own: Metrics::default(),
            parent: Metrics::default(),
            root: Metrics::default(),
            width: 800.0,
            height: 600.0,
            container: (800.0, 600.0),
            stands: false,
            dark: false,
            colour: [0.0, 0.0, 0.0, 1.0],
            zoom: 1.0,
            scale: 1.0,
            weight: 400.0,
            sized: false,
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

fn bounded(value: f64) -> f64 {
    match value.is_nan() {
        true => 0.0,
        false => value.clamp(-REACH, REACH),
    }
}

impl Expr {
    pub fn px(px: f64) -> Self {
        Self::Linear(bounded(px), 0.0)
    }

    pub fn of(&self, whole: f64) -> f64 {
        let all = |args: &[Self]| args.iter().map(|arg| arg.of(whole)).collect::<Vec<_>>();
        match self {
            Self::Linear(px, share) => px + share / 100.0 * whole,
            Self::Min(args) => all(args).into_iter().fold(REACH, f64::min),
            Self::Max(args) => all(args).into_iter().fold(-REACH, f64::max),
            Self::Sum(args) => all(args).into_iter().sum(),
        }
    }

    pub fn json(&self) -> Json {
        let all = |args: &[Self]| args.iter().map(Self::json).collect::<Vec<_>>();
        let tidy = |value: f64| (bounded(value) * 1e4).round() / 1e4;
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

    pub fn scale(self, by: f64) -> Self {
        let all = |args: Vec<Self>| args.into_iter().map(|arg| arg.scale(by)).collect();
        match self {
            Self::Linear(px, 0.0) => Self::Linear(px * by, 0.0),
            Self::Linear(px, share) => Self::Linear(px * by, share * by),
            Self::Min(args) if by >= 0.0 => Self::Min(all(args)),
            Self::Max(args) if by >= 0.0 => Self::Max(all(args)),
            Self::Min(args) => Self::Max(all(args)),
            Self::Max(args) => Self::Min(all(args)),
            Self::Sum(args) => Self::Sum(all(args)),
        }
    }

    fn bounded(self) -> Self {
        let all = |args: Vec<Self>| args.into_iter().map(Self::bounded).collect();
        match self {
            Self::Linear(px, share) => Self::Linear(bounded(px), bounded(share)),
            Self::Min(args) => Self::Min(all(args)),
            Self::Max(args) => Self::Max(all(args)),
            Self::Sum(args) => Self::Sum(all(args)),
        }
    }

    pub fn plus(self, other: Self) -> Self {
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

    fn with(&self, value: f64) -> Self {
        match self {
            Self::Number(_) => Self::Number(value),
            Self::Percent(_) => Self::Percent(value),
            Self::Angle(_) => Self::Angle(value),
            Self::Time(_) => Self::Time(value),
            Self::Share(_) => Self::Share(value),
            Self::Length(_) => Self::Length(Expr::Linear(value, 0.0)),
        }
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
        [Token::Ident(word)] => Err(format!("{word} is not a number or a length")),
        [token] => Ok(match one(token, context)? {
            Quantity::Number(value) => Quantity::Number(bounded(value)),
            Quantity::Percent(value) => Quantity::Percent(bounded(value)),
            Quantity::Angle(value) => Quantity::Angle(bounded(value)),
            Quantity::Time(value) => Quantity::Time(bounded(value)),
            Quantity::Length(expr) => Quantity::Length(expr.bounded()),
            Quantity::Share(value) => Quantity::Share(bounded(value)),
        }),
        [] => Err("a value is missing".into()),
        many => Err(format!(
            "{} is more than one value",
            super::tokens::print(many)
        )),
    }
}

pub fn unbounded(tokens: &[Token], context: &Context) -> Result<Quantity, String> {
    match trimmed(tokens) {
        [Token::Number(number)] => Ok(Quantity::Number(*number)),
        tokens => evaluate(tokens, context),
    }
}

fn one(token: &Token, context: &Context) -> Result<Quantity, String> {
    Ok(match token {
        Token::Number(number) => Quantity::Number(*number),
        Token::Percent(share) => Quantity::Percent(*share),
        Token::Dimension(number, unit) => return dimension(*number, unit, context),
        Token::Function(name, args) => return function(name, args, context),
        Token::Group('(', inner) => return sum(inner, context),
        Token::Ident(word) => Quantity::Number(match word.to_ascii_lowercase().as_str() {
            "pi" => std::f64::consts::PI,
            "e" => std::f64::consts::E,
            "infinity" => f64::INFINITY,
            "-infinity" => f64::NEG_INFINITY,
            "nan" => f64::NAN,
            _ => return Err(format!("{word} {UNWRITTEN}")),
        }),
        other => return Err(format!("{other} is not a number or a length")),
    })
}

fn dimension(number: f64, unit: &str, context: &Context) -> Result<Quantity, String> {
    let (width, height) = (context.width / 100.0, context.height / 100.0);
    let (across, down) = (context.container.0 / 100.0, context.container.1 / 100.0);
    let ((inline, block), (within, beside)) = match context.stands {
        true => ((height, width), (down, across)),
        false => ((width, height), (across, down)),
    };
    let (own, root) = (&context.own, &context.root);
    let zoom = match unit {
        "em" | "ch" | "ex" | "cap" | "ic" | "lh" => 1.0,
        _ => context.zoom,
    };
    let px = match unit {
        "px" => 1.0,
        "em" => own.em,
        "ch" => own.zero,
        "ex" => own.ex,
        "cap" => own.cap,
        "ic" => own.wide,
        "lh" => own.line,
        "rem" => root.em,
        "rch" => root.zero,
        "rex" => root.ex,
        "rcap" => root.cap,
        "ric" => root.wide,
        "rlh" => root.line,
        "pt" => 4.0 / 3.0,
        "pc" => 16.0,
        "in" => 96.0,
        "cm" => 96.0 / 2.54,
        "mm" => 9.6 / 2.54,
        "q" => 2.4 / 2.54,
        "vw" | "svw" | "dvw" | "lvw" => width,
        "vi" | "svi" | "dvi" | "lvi" => inline,
        "cqw" => across,
        "cqi" => within,
        "vh" | "svh" | "dvh" | "lvh" => height,
        "vb" | "svb" | "dvb" | "lvb" => block,
        "cqh" => down,
        "cqb" => beside,
        "vmin" | "svmin" | "dvmin" | "lvmin" => width.min(height),
        "cqmin" => across.min(down),
        "vmax" | "svmax" | "dvmax" | "lvmax" => width.max(height),
        "cqmax" => across.max(down),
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
    Ok(Quantity::Length(Expr::Linear(number * px * zoom, 0.0)))
}

fn function(name: &str, args: &[Token], context: &Context) -> Result<Quantity, String> {
    let list = || -> Result<Vec<Quantity>, String> {
        split(args, &Token::Comma)
            .into_iter()
            .map(|part| sum(part, context))
            .collect()
    };
    match name {
        "calc" | "-webkit-calc" => sum(args, context),
        "min" | "max" => extreme(name == "min", list()?),
        "clamp" => clamp(args, context),
        "round" => round(args, context),
        "progress" => {
            let list = list()?;
            let [value, from, to] = list.as_slice() else {
                return Err(format!("progress() {UNWRITTEN}"));
            };
            alike(name, &list).map_err(|_| format!("progress() {UNWRITTEN}"))?;
            let part = |one: &Quantity| {
                let plain = one.same();
                plain.ok_or("progress() takes three plain values of one kind")
            };
            let (value, from, to) = (part(value)?, part(from)?, part(to)?);
            let share = if from == to {
                0.0
            } else {
                (value - from) / (to - from)
            };
            Ok(Quantity::Number(share.clamp(0.0, 1.0)))
        }
        _ if MATH.iter().any(|(known, ..)| *known == name) => math(name, &list()?),
        other => Err(format!(
            "{other}() is not supported here; use calc(), min(), max() or clamp()"
        )),
    }
}

const MATH: &[(&str, usize, usize, &[u8])] = &[
    ("abs", 1, 1, &[0, 1, 2, 4]),
    ("sign", 1, 1, &[0, 1, 2, 4]),
    ("mod", 2, 2, &[0, 1, 2, 4]),
    ("rem", 2, 2, &[0, 1, 2, 4]),
    ("sin", 1, 1, &[0, 1]),
    ("cos", 1, 1, &[0, 1]),
    ("tan", 1, 1, &[0, 1]),
    ("asin", 1, 1, &[0]),
    ("acos", 1, 1, &[0]),
    ("atan", 1, 1, &[0]),
    ("atan2", 2, 2, &[0, 1, 2, 4]),
    ("sqrt", 1, 1, &[0]),
    ("pow", 2, 2, &[0]),
    ("hypot", 1, usize::MAX, &[0, 1, 2, 4]),
    ("log", 1, 2, &[0]),
    ("exp", 1, 1, &[0]),
];

fn alike(name: &str, args: &[Quantity]) -> Result<(), String> {
    let share = |arg: &Quantity| matches!(arg, Quantity::Percent(_));
    let first = args.first().map(|first| (kind(first), share(first)));
    let kinds = args.iter().map(|arg| Some((kind(arg), share(arg))));
    if kinds
        .clone()
        .any(|own| own.map(|own| own.0) != first.map(|own| own.0))
    {
        return Err(format!("{name}() of different kinds of values {UNWRITTEN}"));
    }
    match kinds.into_iter().all(|own| own == first) {
        true => Ok(()),
        false => Err(format!(
            "{name}() works with lengths or with percentages, not with both"
        )),
    }
}

fn clamp(args: &[Token], context: &Context) -> Result<Quantity, String> {
    let parts = split(args, &Token::Comma);
    let [low, middle, high] = parts.as_slice() else {
        return Err(format!("clamp() {UNWRITTEN}"));
    };
    let open = |part: &[Token]| matches!(part, [Token::Ident(none)] if none == "none");
    let mut value = sum(middle, context)?;
    if !open(high) {
        value = extreme(true, vec![value, sum(high, context)?])?;
    }
    if !open(low) {
        value = extreme(false, vec![sum(low, context)?, value])?;
    }
    Ok(value)
}

fn round(args: &[Token], context: &Context) -> Result<Quantity, String> {
    let mut parts = split(args, &Token::Comma);
    let how = match parts.first() {
        Some([Token::Ident(how)])
            if matches!(how.as_str(), "nearest" | "up" | "down" | "to-zero") =>
        {
            parts.remove(0);
            how.as_str()
        }
        _ => "nearest",
    };
    let values: Vec<Quantity> = parts
        .into_iter()
        .map(|part| sum(part, context))
        .collect::<Result<_, _>>()?;
    let lone = values.len() == 1 && kind(&values[0]) != 0;
    if lone || !(1..=2).contains(&values.len()) {
        return Err(format!("round() {UNWRITTEN}"));
    }
    alike("round", &values)?;
    let plain = |value: &Quantity| value.same().ok_or("round() takes plain values");
    let value = plain(&values[0])?;
    let step = values.get(1).map_or(Ok(1.0), plain)?.abs();
    let share = value / step;
    let whole = match how {
        "up" => share.ceil(),
        "down" => share.floor(),
        "to-zero" => share.trunc(),
        _ => (share + 0.5).floor(),
    };
    Ok(values[0].with(whole * step))
}

fn math(name: &str, args: &[Quantity]) -> Result<Quantity, String> {
    let bad = || format!("{name}() needs plain numbers here");
    let number = |index: usize| args.get(index).and_then(Quantity::same).ok_or_else(bad);
    let radians = || match args.first() {
        Some(Quantity::Angle(degrees)) => Ok(degrees.to_radians()),
        _ => number(0),
    };
    let degrees = |radians: f64| Ok(Quantity::Angle(radians.to_degrees()));
    let written = |(known, least, most, kinds): &(&str, usize, usize, &[u8])| {
        *known == name
            && (*least..=*most).contains(&args.len())
            && args.iter().all(|arg| kinds.contains(&kind(arg)))
    };
    if !MATH.iter().any(written) {
        return Err(format!("{name}() {UNWRITTEN}"));
    }
    alike(name, args)?;
    let first = number(0)?;
    let value = match name {
        "sin" => return Ok(Quantity::Number(radians()?.sin())),
        "cos" => return Ok(Quantity::Number(radians()?.cos())),
        "tan" => return Ok(Quantity::Number(radians()?.tan())),
        "asin" => return degrees(first.asin()),
        "acos" => return degrees(first.acos()),
        "atan" => return degrees(first.atan()),
        "atan2" => return degrees(first.atan2(number(1)?)),
        "sign" => {
            let sign = if first == 0.0 { 0.0 } else { first.signum() };
            return Ok(Quantity::Number(sign));
        }
        "exp" => first.exp(),
        "log" if args.len() > 1 => first.ln() / number(1)?.ln(),
        "log" => first.ln(),
        "sqrt" => first.sqrt(),
        "pow" => first.powf(number(1)?),
        "hypot" => {
            let all: Option<Vec<f64>> = args.iter().map(Quantity::same).collect();
            let squares = all.ok_or_else(bad)?.into_iter().map(|part| part * part);
            squares.sum::<f64>().sqrt()
        }
        "mod" => {
            let by = number(1)?;
            first - by * (first / by).floor()
        }
        "rem" => first % number(1)?,
        _ => first.abs(),
    };
    Ok(args[0].with(value))
}

fn kind(quantity: &Quantity) -> u8 {
    match quantity {
        Quantity::Number(_) => 0,
        Quantity::Angle(_) => 1,
        Quantity::Time(_) => 2,
        Quantity::Share(_) => 3,
        _ => 4,
    }
}

fn extreme(least: bool, args: Vec<Quantity>) -> Result<Quantity, String> {
    let name = if least { "min()" } else { "max()" };
    let Some(first) = args.first().map(kind) else {
        return Err(format!("{name} {UNWRITTEN}"));
    };
    if args.iter().any(|arg| kind(arg) != first) || first == 3 {
        return Err(format!("{name} of different kinds of values {UNWRITTEN}"));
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
            Some(total) => total
                .plus(value)
                .ok_or_else(|| format!("a sum of different kinds of values {UNWRITTEN}"))?,
        });
    }
    total.ok_or_else(|| format!("calc() {UNWRITTEN}"))
}

fn multiply(tokens: &[Token], context: &Context) -> Result<Quantity, String> {
    let bad = || format!("{} {UNWRITTEN}", super::tokens::print(tokens));
    let mut parts = tokens.iter();
    if tokens
        .iter()
        .step_by(2)
        .any(|token| matches!(token, Token::Delim(_)))
    {
        return Err(bad());
    }
    let mut total = one(parts.next().ok_or_else(bad)?, context)?;
    while let Some(operator) = parts.next() {
        let next = one(parts.next().ok_or_else(bad)?, context)?;
        total = match (operator, total, next) {
            (Token::Delim('*'), Quantity::Number(by), value)
            | (Token::Delim('*'), value, Quantity::Number(by)) => value.scale(by),
            (Token::Delim('/'), value, Quantity::Number(by)) => value.scale(1.0 / by),
            (Token::Delim('/'), value, by) if kind(&value) == kind(&by) => {
                alike("calc", &[value.clone(), by.clone()])?;
                match (value.same(), by.same()) {
                    (Some(value), Some(by)) => Quantity::Number(value / by),
                    _ => return Err("calc() divides only plain values".into()),
                }
            }
            _ => return Err(bad()),
        };
    }
    Ok(total)
}
