use std::cell::RefCell;
use std::cmp::Ordering;
use std::collections::HashMap;
use std::fmt;
use std::rc::Rc;

use crate::FieldKind;
use crate::mean::mean;

pub const MAX_FORMULA: usize = 8_192;
pub const MAX_NESTING: usize = 64;
pub const MAX_TEXT: usize = 32_767;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Failure {
    Div0,
    Value,
    Ref,
    Name,
    Num,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Blank,
    Number(f64),
    Text(String),
    Bool(bool),
    Error(Failure),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Operand {
    Value(Value),
    Range(Rc<[Value]>),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reference(Vec<String>);

impl Reference {
    pub fn ids(&self) -> &[String] {
        &self.0
    }
}

pub trait Resolve {
    fn resolve(&mut self, reference: &Reference) -> Operand;

    fn now(&mut self, _minute: bool) -> String {
        crate::zone::now()
    }

    fn above(&mut self) -> Operand {
        Operand::Value(Value::Error(Failure::Name))
    }

    fn linked(&mut self, _link: &Reference, _field: &Reference) -> Operand {
        Operand::Value(Value::Error(Failure::Name))
    }

    fn settled(&self, _column: &[String; 2]) -> bool {
        false
    }

    fn results(&mut self) -> Option<&mut HashMap<String, Result<Value, Failure>>> {
        None
    }

    fn enter(&mut self) -> bool {
        true
    }

    fn leave(&mut self) {}

    fn outside(&mut self) -> Option<&mut bool> {
        None
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Syntax {
    pub at: usize,
}

#[derive(Clone, Debug)]
pub struct Formula {
    expr: Expr,
    references: Vec<Reference>,
    links: Vec<(usize, usize)>,
    above: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Op {
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    Concat,
    Add,
    Sub,
    Mul,
    Div,
    Pow,
}

#[derive(Clone, Debug)]
enum Expr {
    Value(Value),
    Ref(usize),
    Linked { link: usize, field: usize },
    Above,
    Name,
    Call(String, Vec<Expr>),
    Sign { negate: bool, operand: Box<Expr> },
    Percent { times: i32, operand: Box<Expr> },
    Chain(Box<Expr>, Vec<(Op, Expr)>),
}

impl Formula {
    pub fn parse(source: &str) -> Result<Self, Syntax> {
        if source.chars().count() > MAX_FORMULA {
            return Err(Syntax { at: MAX_FORMULA });
        }
        let mut parser = Parser {
            tokens: lex(source)?,
            next: 0,
            depth: 0,
            references: Vec::new(),
            links: Vec::new(),
            above: false,
        };
        let expr = parser.chain(PRECEDENCE)?;
        match parser.tokens.get(parser.next) {
            Some((_, at)) => Err(Syntax { at: *at }),
            None => Ok(Self {
                expr,
                references: parser.references,
                links: parser.links,
                above: parser.above,
            }),
        }
    }

    pub fn references(&self) -> impl Iterator<Item = &Reference> {
        self.references.iter()
    }

    pub fn links(&self) -> &[(usize, usize)] {
        &self.links
    }

    pub fn above(&self) -> bool {
        self.above
    }

    pub(crate) fn kind(&self, field: &dyn Fn(&str) -> Option<FieldKind>) -> Option<FieldKind> {
        self.kind_of(&self.expr, field)
    }

    fn kind_of(&self, expr: &Expr, field: &dyn Fn(&str) -> Option<FieldKind>) -> Option<FieldKind> {
        Some(match expr {
            Expr::Value(Value::Number(_)) | Expr::Sign { .. } | Expr::Percent { .. } => {
                FieldKind::Number
            }
            Expr::Value(Value::Text(_)) => FieldKind::Text,
            Expr::Value(Value::Bool(_)) => FieldKind::Checkbox,
            Expr::Value(_) | Expr::Linked { .. } | Expr::Above | Expr::Name => return None,
            Expr::Ref(at) => match self.references[*at].ids() {
                [id] => match field(id)? {
                    kind @ (FieldKind::Number | FieldKind::Checkbox | FieldKind::Text) => kind,
                    FieldKind::Select | FieldKind::File => FieldKind::Text,
                    _ => return None,
                },
                _ => return None,
            },
            Expr::Chain(_, rest) => match rest.last()?.0 {
                Op::Eq | Op::Ne | Op::Lt | Op::Le | Op::Gt | Op::Ge => FieldKind::Checkbox,
                Op::Concat => FieldKind::Text,
                Op::Add | Op::Sub | Op::Mul | Op::Div | Op::Pow => FieldKind::Number,
            },
            Expr::Call(name, args) => match name.as_str() {
                "IF" if args.len() == 2 => {
                    let kind = self.kind_of(&args[1], field)?;
                    (kind == FieldKind::Checkbox).then_some(kind)?
                }
                "IF" => self.one_kind(args.get(1..)?, field)?,
                "IFERROR" => self.one_kind(args, field)?,
                "AND" | "OR" | "NOT" | "ISBLANK" | "ISNUMBER" | "ISTEXT" | "ISERROR" => {
                    FieldKind::Checkbox
                }
                "CONCAT" | "TEXTJOIN" | "UPPER" | "LOWER" | "TRIM" | "LEFT" | "RIGHT" | "MID" => {
                    FieldKind::Text
                }
                "DATE" | "TODAY" | "NOW" => FieldKind::Text,
                "INDEX" => return None,
                name => arity(name).map(|_| FieldKind::Number)?,
            },
        })
    }

    fn one_kind(
        &self,
        parts: &[Expr],
        field: &dyn Fn(&str) -> Option<FieldKind>,
    ) -> Option<FieldKind> {
        let first = self.kind_of(parts.first()?, field)?;
        parts[1..]
            .iter()
            .all(|part| self.kind_of(part, field) == Some(first))
            .then_some(first)
    }

    pub fn evaluate(&self, resolver: &mut dyn Resolve) -> Value {
        Eval {
            resolver: RefCell::new(resolver),
            references: &self.references,
            read: RefCell::default(),
        }
        .value(&self.expr)
    }
}

#[derive(Clone, Debug, PartialEq)]
enum Token {
    Number(f64),
    Text(String),
    Name(String),
    Ref(Vec<String>),
    Op(char),
    Le,
    Ge,
    Ne,
}

fn starts_with(text: &[char], name: &str) -> Option<usize> {
    let mut length = 0;
    for letter in name.chars() {
        let same = text.get(length)?.to_lowercase().eq(letter.to_lowercase());
        same.then(|| length += 1)?;
    }
    let ends = text.get(length).is_none_or(|next| !in_word(*next));
    (length > 0 && ends).then_some(length)
}

fn in_word(letter: char) -> bool {
    letter.is_alphanumeric() || letter == '_'
}

const SIGNS: &str = "+-*/^&=<>(),;.%!|";

fn is_name(name: &str) -> bool {
    let tells = |it: char| !(it.is_ascii_digit() || it.is_whitespace() || SIGNS.contains(it));
    !name.starts_with(|first| SIGNS.contains(first)) && name.contains(tells)
}

fn name_length(text: &[char]) -> usize {
    let mut end = 0;
    for (i, c) in text.iter().enumerate() {
        if in_word(*c) || *c == '.' {
            end = i + 1;
        } else if end == 0 || !c.is_whitespace() {
            break;
        }
    }
    end
}

pub fn typed_formula(formula: &str, names: Vec<(String, String)>) -> (String, Option<String>) {
    let mut known = HashMap::new();
    for (name, token) in names {
        let name = name.trim();
        if is_name(name)
            && name.parse::<f64>().is_err()
            && !matches!(name.to_uppercase().as_str(), "TRUE" | "FALSE" | "ABOVE")
        {
            known
                .entry(name.to_lowercase())
                .and_modify(|held| *held = None)
                .or_insert(Some(token));
        }
    }
    let mut names: Vec<_> = known.keys().collect();
    names.sort_by_key(|name| std::cmp::Reverse(name.len()));
    let mut issue = None;
    let text: Vec<char> = formula.trim().chars().collect();
    let mut made = String::new();
    let mut at = 0;
    while let Some(&letter) = text.get(at) {
        let closing = match letter {
            '"' => Some('"'),
            '{' => Some('}'),
            _ => None,
        };
        let kept = if let Some(closing) = closing {
            let rest = text[at + 1..].iter().position(|next| *next == closing);
            rest.map_or(text.len() - at, |rest| rest + 2)
        } else {
            let rest = &text[at..];
            let after = |length: usize| rest[length..].iter().find(|c| !c.is_whitespace()).copied();
            let word = name_length(rest);
            let found = if after(word) == Some('(') {
                None
            } else {
                names.iter().find_map(|name| {
                    let length = starts_with(rest, name)?;
                    (length >= word && after(length) != Some('('))
                        .then_some((length, &known[*name]))
                })
            };
            if let Some((length, token)) = found {
                if let Some(token) = token {
                    made.push_str(token);
                    at += length;
                    continue;
                }
                let name: String = rest[..length].iter().collect();
                issue.get_or_insert_with(|| format!("Ambiguous name “{name}”"));
                length
            } else {
                let length = word;
                if (letter.is_alphabetic() || letter == '_') && issue.is_none() {
                    let name: String = rest[..length].iter().collect();
                    let upper = name.to_uppercase();
                    let unknown = if after(length) == Some('(') {
                        arity(&upper).is_none()
                    } else {
                        !matches!(upper.as_str(), "TRUE" | "FALSE" | "ABOVE")
                    };
                    if unknown {
                        issue = Some(format!("Unknown name “{name}”"));
                    }
                }
                length.max(1)
            }
        };
        made.extend(&text[at..at + kept]);
        at += kept;
    }
    (made, issue)
}

pub(crate) fn map_fields(
    source: &str,
    field: impl Fn(&crate::FieldId) -> Option<crate::FieldId>,
) -> String {
    let Ok(tokens) = lex(source) else {
        return source.to_owned();
    };
    let mut text: Vec<char> = source.chars().collect();
    let mut linked = false;
    for (token, at) in tokens {
        if !linked
            && let Token::Ref(ids) = &token
            && let [id] = ids.as_slice()
            && let Some(mapped) = field(&crate::FieldId::stored(id))
        {
            text.splice(at + 1..at + 1 + id.len(), mapped.as_str().chars());
        }
        linked = matches!(token, Token::Op('.'));
    }
    text.into_iter().collect()
}

fn lex(source: &str) -> Result<Vec<(Token, usize)>, Syntax> {
    let chars: Vec<char> = source.chars().collect();
    let mut tokens = Vec::new();
    let mut i = 0;
    while let Some(&c) = chars.get(i) {
        let at = i;
        let token = match c {
            ' ' | '\t' | '\n' | '\r' => {
                i += 1;
                continue;
            }
            '.' if !chars.get(i + 1).is_some_and(char::is_ascii_digit) => {
                i += 1;
                Token::Op('.')
            }
            '0'..='9' | '.' => {
                while chars
                    .get(i)
                    .is_some_and(|c| c.is_ascii_digit() || *c == '.')
                {
                    i += 1;
                }
                if chars.get(i).is_some_and(|c| *c == 'e' || *c == 'E') {
                    let sign =
                        usize::from(chars.get(i + 1).is_some_and(|c| *c == '+' || *c == '-'));
                    if chars.get(i + 1 + sign).is_some_and(char::is_ascii_digit) {
                        i += 1 + sign;
                        while chars.get(i).is_some_and(char::is_ascii_digit) {
                            i += 1;
                        }
                    }
                }
                let text: String = chars[at..i].iter().collect();
                Token::Number(text.parse().map_err(|_| Syntax { at })?)
            }
            '"' => {
                let mut text = String::new();
                i += 1;
                loop {
                    match chars.get(i) {
                        None => return Err(Syntax { at }),
                        Some('"') if chars.get(i + 1) == Some(&'"') => {
                            text.push('"');
                            i += 2;
                        }
                        Some('"') => break,
                        Some(c) => {
                            text.push(*c);
                            i += 1;
                        }
                    }
                }
                i += 1;
                Token::Text(text)
            }
            '{' => {
                let end = chars[i..]
                    .iter()
                    .position(|c| *c == '}')
                    .ok_or(Syntax { at })?;
                let inner: String = chars[i + 1..i + end].iter().collect();
                let ids: Vec<String> = inner.split('.').map(str::to_string).collect();
                let valid = ids.iter().all(|id| {
                    id.len() == 32 && id.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
                });
                if !valid {
                    return Err(Syntax { at });
                }
                i += end + 1;
                Token::Ref(ids)
            }
            c if c.is_alphabetic() || c == '_' => {
                i += name_length(&chars[at..]);
                Token::Name(chars[at..i].iter().collect::<String>().to_uppercase())
            }
            '<' if chars.get(i + 1) == Some(&'=') => {
                i += 2;
                Token::Le
            }
            '<' if chars.get(i + 1) == Some(&'>') => {
                i += 2;
                Token::Ne
            }
            '>' if chars.get(i + 1) == Some(&'=') => {
                i += 2;
                Token::Ge
            }
            '−' => {
                i += 1;
                Token::Op('-')
            }
            '+' | '-' | '*' | '/' | '^' | '&' | '%' | '=' | '<' | '>' | '(' | ')' | ',' => {
                i += 1;
                Token::Op(c)
            }
            _ => return Err(Syntax { at }),
        };
        tokens.push((token, at));
    }
    Ok(tokens)
}

static PRECEDENCE: &[&[(Token, Op)]] = &[
    &[
        (Token::Op('='), Op::Eq),
        (Token::Ne, Op::Ne),
        (Token::Op('<'), Op::Lt),
        (Token::Le, Op::Le),
        (Token::Op('>'), Op::Gt),
        (Token::Ge, Op::Ge),
    ],
    &[(Token::Op('&'), Op::Concat)],
    &[(Token::Op('+'), Op::Add), (Token::Op('-'), Op::Sub)],
    &[(Token::Op('*'), Op::Mul), (Token::Op('/'), Op::Div)],
    &[(Token::Op('^'), Op::Pow)],
];

struct Parser {
    tokens: Vec<(Token, usize)>,
    next: usize,
    depth: usize,
    references: Vec<Reference>,
    links: Vec<(usize, usize)>,
    above: bool,
}

impl Parser {
    fn peek(&self) -> Option<&Token> {
        self.tokens.get(self.next).map(|(token, _)| token)
    }

    fn here(&self) -> Syntax {
        Syntax {
            at: self.tokens.get(self.next).map_or_else(
                || self.tokens.last().map_or(0, |(_, at)| at + 1),
                |(_, at)| *at,
            ),
        }
    }

    fn take(&mut self, expected: char) -> bool {
        let found = self.peek() == Some(&Token::Op(expected));
        self.next += usize::from(found);
        found
    }

    fn chain(&mut self, levels: &[&[(Token, Op)]]) -> Result<Expr, Syntax> {
        let Some((operators, tighter)) = levels.split_first() else {
            return self.percent();
        };
        let first = self.chain(tighter)?;
        let mut rest = Vec::new();
        while let Some(token) = self.peek()
            && let Some(&(_, op)) = operators.iter().find(|(key, _)| key == token)
        {
            self.next += 1;
            rest.push((op, self.chain(tighter)?));
        }
        Ok(if rest.is_empty() {
            first
        } else {
            Expr::Chain(Box::new(first), rest)
        })
    }

    fn percent(&mut self) -> Result<Expr, Syntax> {
        let operand = self.sign()?;
        let mut times = 0;
        while self.take('%') {
            times += 1;
        }
        Ok(if times == 0 {
            operand
        } else {
            Expr::Percent {
                times,
                operand: Box::new(operand),
            }
        })
    }

    fn sign(&mut self) -> Result<Expr, Syntax> {
        let mut signs = 0;
        let mut negate = false;
        loop {
            if self.take('-') {
                negate = !negate;
            } else if !self.take('+') {
                break;
            }
            signs += 1;
        }
        let operand = self.primary()?;
        Ok(if signs == 0 {
            operand
        } else {
            Expr::Sign {
                negate,
                operand: Box::new(operand),
            }
        })
    }

    fn nested<T>(
        &mut self,
        inner: impl FnOnce(&mut Self) -> Result<T, Syntax>,
    ) -> Result<T, Syntax> {
        if self.depth == MAX_NESTING {
            return Err(self.here());
        }
        self.depth += 1;
        let result = inner(self);
        self.depth -= 1;
        let result = result?;
        if self.take(')') {
            Ok(result)
        } else {
            Err(self.here())
        }
    }

    fn primary(&mut self) -> Result<Expr, Syntax> {
        let error = self.here();
        let Some((token, _)) = self.tokens.get(self.next).cloned() else {
            return Err(error);
        };
        self.next += 1;
        match token {
            Token::Number(number) => Ok(Expr::Value(Value::Number(number))),
            Token::Text(text) => Ok(Expr::Value(Value::Text(text))),
            Token::Ref(ids) => {
                self.references.push(Reference(ids));
                let link = self.references.len() - 1;
                if !self.take('.') {
                    return Ok(Expr::Ref(link));
                }
                let Some(Token::Ref(field)) = self.peek().cloned() else {
                    return Err(self.here());
                };
                if field.len() != 1 {
                    return Err(self.here());
                }
                self.next += 1;
                self.references.push(Reference(field));
                let field = self.references.len() - 1;
                self.links.push((link, field));
                Ok(Expr::Linked { link, field })
            }
            Token::Op('(') => self.nested(|parser| parser.chain(PRECEDENCE)),
            Token::Name(name) if self.take('(') => {
                let args = self.nested(|parser| {
                    let mut args = Vec::new();
                    if parser.peek() != Some(&Token::Op(')')) {
                        loop {
                            args.push(parser.chain(PRECEDENCE)?);
                            if !parser.take(',') {
                                break;
                            }
                        }
                    }
                    Ok(args)
                })?;
                Ok(Expr::Call(name, args))
            }
            Token::Name(name) => Ok(match name.as_str() {
                "TRUE" => Expr::Value(Value::Bool(true)),
                "FALSE" => Expr::Value(Value::Bool(false)),
                "ABOVE" => {
                    self.above = true;
                    Expr::Above
                }
                _ => Expr::Name,
            }),
            _ => Err(error),
        }
    }
}

struct Eval<'a> {
    resolver: RefCell<&'a mut dyn Resolve>,
    references: &'a [Reference],
    read: RefCell<HashMap<usize, Operand>>,
}

type Outcome<T> = Result<T, Failure>;

impl Eval<'_> {
    fn operand(&self, expr: &Expr) -> Operand {
        match expr {
            Expr::Ref(index) => {
                let read = self.read.borrow_mut().remove(index);
                read.unwrap_or_else(|| {
                    let reference = &self.references[*index];
                    self.resolver.borrow_mut().resolve(reference)
                })
            }
            Expr::Linked { link, field } => self
                .resolver
                .borrow_mut()
                .linked(&self.references[*link], &self.references[*field]),
            Expr::Above => self.resolver.borrow_mut().above(),
            expr => Operand::Value(self.value(expr)),
        }
    }

    fn value(&self, expr: &Expr) -> Value {
        let before = self.resolver.borrow_mut().outside().copied();
        let value = if !matches!(
            expr,
            Expr::Chain(..) | Expr::Call(..) | Expr::Sign { .. } | Expr::Percent { .. }
        ) {
            self.leaf(expr)
        } else if self.resolver.borrow_mut().enter() {
            let value = self.leaf(expr);
            self.resolver.borrow_mut().leave();
            value
        } else {
            Value::Error(Failure::Ref)
        };
        if !matches!(value, Value::Text(_))
            && let Some(outside) = self.resolver.borrow_mut().outside()
        {
            *outside = before == Some(true);
        }
        match value {
            Value::Number(n) if !n.is_finite() => Value::Error(Failure::Num),
            value => value,
        }
    }

    fn leaf(&self, expr: &Expr) -> Value {
        match expr {
            Expr::Value(value) => value.clone(),
            Expr::Ref(_) | Expr::Linked { .. } | Expr::Above => match self.operand(expr) {
                Operand::Value(value) => value,
                Operand::Range(_) => Value::Error(Failure::Value),
            },
            Expr::Name => Value::Error(Failure::Name),
            Expr::Sign { negate, operand } => {
                lift(number(&self.value(operand)).map(|n| if *negate { -n } else { n }))
            }
            Expr::Percent { times, operand } => {
                lift(number(&self.value(operand)).map(|n| n * 0.01f64.powi(*times)))
            }
            Expr::Chain(first, rest) => {
                let mut left = self.value(first);
                for (op, right) in rest {
                    if matches!(left, Value::Error(_)) {
                        break;
                    }
                    left = apply(*op, &left, &self.value(right));
                }
                left
            }
            Expr::Call(name, args) => self.kept(name, args).unwrap_or_else(Value::Error),
        }
    }

    fn scalar(&self, expr: &Expr) -> Outcome<Value> {
        match self.value(expr) {
            Value::Error(failure) => Err(failure),
            value => Ok(value),
        }
    }

    fn operands(&self, args: &[Expr]) -> Vec<Operand> {
        args.iter()
            .map(|arg| match self.operand(arg) {
                Operand::Value(value) if matches!(arg, Expr::Ref(_) | Expr::Above) => {
                    Operand::Range(Rc::from(vec![value]))
                }
                operand => operand,
            })
            .collect()
    }

    fn numbers(&self, args: &[Expr]) -> Outcome<Vec<f64>> {
        let operands = self.operands(args);
        let mut numbers = Vec::new();
        for (value, direct) in each(&operands) {
            match value {
                Value::Error(failure) => return Err(*failure),
                Value::Number(n) => numbers.push(*n),
                value if direct => numbers.push(number(value)?),
                _ => {}
            }
        }
        Ok(numbers)
    }

    fn range(&self, expr: &Expr) -> Rc<[Value]> {
        match self.operand(expr) {
            Operand::Value(value) => Rc::from(vec![value]),
            Operand::Range(values) => values,
        }
    }

    fn matching(&self, args: &[Expr]) -> Outcome<Vec<f64>> {
        let tested = self.range(&args[0]);
        let criterion = Criterion::new(self.scalar(&args[1])?);
        let summed = args
            .get(2)
            .map_or_else(|| Rc::clone(&tested), |arg| self.range(arg));
        let mut numbers = Vec::new();
        for (index, value) in tested.iter().enumerate() {
            if criterion.matches(value) {
                match summed.get(index) {
                    Some(Value::Number(n)) => numbers.push(*n),
                    Some(Value::Error(failure)) => return Err(*failure),
                    _ => {}
                }
            }
        }
        Ok(numbers)
    }

    fn number(&self, expr: &Expr) -> Outcome<f64> {
        number(&self.scalar(expr)?)
    }

    fn text(&self, expr: &Expr) -> Outcome<String> {
        text(&self.scalar(expr)?)
    }

    fn truth(&self, expr: &Expr) -> Outcome<bool> {
        match self.scalar(expr)? {
            Value::Text(_) => Err(Failure::Value),
            value => Ok(number(&value)? != 0.0),
        }
    }

    fn kept(&self, name: &str, args: &[Expr]) -> Outcome<Value> {
        let Some(key) = self.key(name, args) else {
            return self.call(name, args);
        };
        if let Some(results) = self.resolver.borrow_mut().results()
            && let Some(result) = results.get(&key)
        {
            return result.clone();
        }
        let result = self.call(name, args);
        if let Some(results) = self.resolver.borrow_mut().results() {
            results.insert(key, result.clone());
        }
        result
    }

    fn key(&self, name: &str, args: &[Expr]) -> Option<String> {
        let settled = |arg: &Expr| {
            matches!(arg, Expr::Ref(index)
                if <&[String; 2]>::try_from(self.references[*index].ids())
                    .is_ok_and(|column| self.resolver.borrow().settled(column)))
        };
        let (min, max) = arity(name)?;
        if !REDUCERS.contains(&name)
            || !(min..=max).contains(&args.len())
            || !args.iter().any(settled)
            || self.resolver.borrow_mut().results().is_none()
        {
            return None;
        }
        let conditional = name.ends_with("IF");
        let mut read: Vec<(usize, &Expr)> = args.iter().enumerate().collect();
        if name == "COUNTIF" {
            read.reverse();
        }
        let mut key = name.to_string();
        for (at, arg) in read {
            let criterion = conditional && at == 1;
            let part = match arg {
                Expr::Value(value) => format!(" ={value:?}"),
                Expr::Ref(_) if criterion && settled(arg) => return None,
                Expr::Ref(index) if settled(arg) => {
                    format!(" {:?}", self.references[*index].ids())
                }
                Expr::Ref(index) if self.references[*index].ids().len() != 2 => {
                    let operand = self.operand(arg);
                    self.read.borrow_mut().insert(*index, operand.clone());
                    match operand {
                        Operand::Value(Value::Error(_)) if criterion => return None,
                        Operand::Value(value) => format!(" {value:?}"),
                        Operand::Range(_) => return None,
                    }
                }
                _ => return None,
            };
            key.push_str(&part);
        }
        Some(key)
    }

    fn call(&self, name: &str, args: &[Expr]) -> Outcome<Value> {
        let (min, max) = arity(name).ok_or(Failure::Name)?;
        if args.len() < min || args.len() > max {
            return Err(Failure::Value);
        }
        let arg = |index: usize| &args[index];
        let count = |index: usize, default: f64| {
            args.get(index)
                .map_or(Ok(default), |arg| self.number(arg))
                .map(f64::trunc)
        };
        let n = Value::Number;
        Ok(match name {
            "NOW" | "TODAY" => {
                let now = self.resolver.borrow_mut().now(name == "NOW");
                Value::Text(if name == "NOW" {
                    now
                } else {
                    crate::zone::written(&now).to_owned()
                })
            }
            "DAYS" => {
                let read = |i| -> Outcome<i64> {
                    match self.scalar(arg(i))? {
                        Value::Number(number) if (0.0..2958466.0).contains(&number) => {
                            Ok(number as i64 - 25569)
                        }
                        Value::Text(text) => day_number(&text).ok_or(Failure::Value),
                        _ => Err(Failure::Value),
                    }
                };
                n((read(0)? - read(1)?) as f64)
            }
            "DATE" => {
                let mut year = count(0, 0.0)?;
                if !(0.0..10000.0).contains(&year) {
                    return Err(Failure::Num);
                }
                if year < 1900.0 {
                    year += 1900.0;
                }
                let month = year * 12.0 + count(1, 0.0)? - 1.0;
                let day = count(2, 0.0)?;
                if !(0.0..120000.0).contains(&month) || day.abs() > 4_000_000.0 {
                    return Err(Failure::Num);
                }
                let month = month as i64;
                let start = crate::database_query::days_from_civil(month / 12, month % 12 + 1, 1);
                date_text(start + day as i64 - 1, "")?
            }
            "SUM" => n(self.numbers(args)?.iter().sum()),
            "AVERAGE" => average(&self.numbers(args)?)?,
            "PRODUCT" | "MIN" | "MAX" => {
                let numbers = self.numbers(args)?.into_iter();
                n(match name {
                    "MIN" => numbers.min_by(|a, b| compare_numbers(*a, *b)),
                    "MAX" => numbers.min_by(|a, b| compare_numbers(*b, *a)),
                    _ => numbers.reduce(std::ops::Mul::mul),
                }
                .unwrap_or(0.0))
            }
            "MEDIAN" => {
                let mut numbers = self.numbers(args)?;
                numbers.sort_by(|a, b| compare_numbers(*a, *b));
                let middle = numbers.len() / 2;
                match numbers.len() {
                    0 => return Err(Failure::Num),
                    len if len % 2 == 0 => n(numbers[middle - 1] / 2.0 + numbers[middle] / 2.0),
                    _ => n(numbers[middle]),
                }
            }
            "COUNT" => n(each(&self.operands(args))
                .filter(|(value, direct)| match value {
                    Value::Number(_) => true,
                    Value::Error(_) | Value::Blank => false,
                    value => *direct && number(value).is_ok(),
                })
                .count() as f64),
            "COUNTA" => n(each(&self.operands(args))
                .filter(|(value, _)| **value != Value::Blank)
                .count() as f64),
            "COUNTBLANK" => n(self
                .range(arg(0))
                .iter()
                .filter(|value| {
                    matches!(value, Value::Blank) || *value == &Value::Text(String::new())
                })
                .count() as f64),
            "SUMIF" => n(self.matching(args)?.iter().sum()),
            "COUNTIF" => {
                let criterion = Criterion::new(self.scalar(arg(1))?);
                n(self
                    .range(arg(0))
                    .iter()
                    .filter(|v| criterion.matches(v))
                    .count() as f64)
            }
            "AVERAGEIF" => average(&self.matching(args)?)?,
            "IF" => {
                if self.truth(arg(0))? {
                    self.value(arg(1))
                } else {
                    args.get(2)
                        .map_or(Value::Bool(false), |arg| self.value(arg))
                }
            }
            "IFERROR" => match self.value(arg(0)) {
                Value::Error(_) => self.value(arg(1)),
                value => value,
            },
            "AND" | "OR" => {
                let and = name == "AND";
                let mut result = and;
                let mut found = false;
                for (value, direct) in each(&self.operands(args)) {
                    match value {
                        Value::Text(_) if direct => return Err(Failure::Value),
                        Value::Text(_) | Value::Blank => continue,
                        _ => {
                            found = true;
                            if (number(value)? != 0.0) != and {
                                result = !and;
                            }
                        }
                    }
                }
                Value::Bool(found.then_some(result).ok_or(Failure::Value)?)
            }
            "NOT" => Value::Bool(!self.truth(arg(0))?),
            "ROUND" | "ROUNDUP" | "ROUNDDOWN" => {
                let value = self.number(arg(0))?;
                let scale = 10f64.powf(self.number(arg(1))?.trunc().clamp(-308.0, 308.0));
                if !(value * scale).is_finite() {
                    return finite(value);
                }
                let scaled = round15(value * scale);
                let rounded = match name {
                    "ROUND" => scaled.round(),
                    "ROUNDUP" => scaled.abs().ceil().copysign(scaled),
                    _ => scaled.trunc(),
                };
                finite(round15(rounded / scale))?
            }
            "ABS" => n(self.number(arg(0))?.abs()),
            "INT" => n(self.number(arg(0))?.floor()),
            "MOD" => {
                let (a, b) = (self.number(arg(0))?, self.number(arg(1))?);
                if b == 0.0 {
                    return Err(Failure::Div0);
                }
                finite(a - b * (a / b).floor())?
            }
            "POWER" => power(self.number(arg(0))?, self.number(arg(1))?)?,
            "SQRT" => finite(self.number(arg(0))?.sqrt())?,
            "LEN" => n(self.text(arg(0))?.chars().count() as f64),
            "UPPER" => Value::Text(self.text(arg(0))?.to_uppercase()),
            "LOWER" => Value::Text(self.text(arg(0))?.to_lowercase()),
            "TRIM" => Value::Text(
                self.text(arg(0))?
                    .split(' ')
                    .filter(|w| !w.is_empty())
                    .collect::<Vec<_>>()
                    .join(" "),
            ),
            "LEFT" | "RIGHT" | "MID" => {
                let source = self.text(arg(0))?;
                let (skip, take) = if name == "MID" {
                    (whole(count(1, 1.0)? - 1.0)?, whole(count(2, 0.0)?)?)
                } else {
                    let take = whole(count(1, 1.0)?)?;
                    let skip = if name == "RIGHT" {
                        source.chars().count().saturating_sub(take)
                    } else {
                        0
                    };
                    (skip, take)
                };
                Value::Text(source.chars().skip(skip).take(take).collect())
            }
            "CONCAT" | "TEXTJOIN" => {
                let (delimiter, ignore_empty, items) = if name == "TEXTJOIN" {
                    (self.text(arg(0))?, self.truth(arg(1))?, &args[2..])
                } else {
                    (String::new(), false, args)
                };
                let mut joined = String::new();
                let mut length = 0;
                let mut separator = "";
                let width = delimiter.chars().count();
                for (value, _) in each(&self.operands(items)) {
                    let part = text(value)?;
                    if ignore_empty && part.is_empty() {
                        continue;
                    }
                    length += part.chars().count() + if separator.is_empty() { 0 } else { width };
                    if length > MAX_TEXT {
                        if name == "CONCAT" {
                            return Err(Failure::Value);
                        }
                        continue;
                    }
                    joined.push_str(separator);
                    joined.push_str(&part);
                    separator = &delimiter;
                }
                if length > MAX_TEXT {
                    return Err(Failure::Value);
                }
                Value::Text(joined)
            }
            "INDEX" => {
                let row = whole(count(1, 1.0)? - 1.0)?;
                self.range(arg(0)).get(row).cloned().ok_or(Failure::Ref)?
            }
            "ISBLANK" => Value::Bool(self.value(arg(0)) == Value::Blank),
            "ISNUMBER" => Value::Bool(matches!(self.value(arg(0)), Value::Number(_))),
            "ISTEXT" => Value::Bool(matches!(self.value(arg(0)), Value::Text(_))),
            "ISERROR" => Value::Bool(matches!(self.value(arg(0)), Value::Error(_))),
            _ => return Err(Failure::Name),
        })
    }
}

fn each(operands: &[Operand]) -> impl Iterator<Item = (&Value, bool)> {
    operands.iter().flat_map(|operand| {
        let (values, direct) = match operand {
            Operand::Value(value) => (std::slice::from_ref(value), true),
            Operand::Range(values) => (&values[..], false),
        };
        values.iter().map(move |value| (value, direct))
    })
}

const REDUCERS: [&str; 11] = [
    "SUM",
    "AVERAGE",
    "PRODUCT",
    "MIN",
    "MAX",
    "MEDIAN",
    "COUNT",
    "COUNTA",
    "SUMIF",
    "COUNTIF",
    "AVERAGEIF",
];

fn arity(name: &str) -> Option<(usize, usize)> {
    Some(match name {
        "SUM" | "PRODUCT" | "AVERAGE" | "MIN" | "MAX" | "MEDIAN" | "COUNT" | "COUNTA" | "AND"
        | "OR" | "CONCAT" => (1, 255),
        "TEXTJOIN" => (3, 255),
        "COUNTBLANK" | "NOT" | "ABS" | "INT" | "SQRT" | "LEN" | "UPPER" | "LOWER" | "TRIM"
        | "ISBLANK" | "ISNUMBER" | "ISTEXT" | "ISERROR" => (1, 1),
        "SUMIF" | "AVERAGEIF" | "IF" => (2, 3),
        "COUNTIF" | "IFERROR" | "ROUND" | "ROUNDUP" | "ROUNDDOWN" | "MOD" | "POWER" => (2, 2),
        "LEFT" | "RIGHT" | "INDEX" => (1, 2),
        "DATE" | "MID" => (3, 3),
        "NOW" | "TODAY" => (0, 0),
        "DAYS" => (2, 2),
        _ => return None,
    })
}

fn lift(outcome: Outcome<f64>) -> Value {
    outcome.and_then(finite).unwrap_or_else(Value::Error)
}

fn finite(n: f64) -> Outcome<Value> {
    if n.is_finite() {
        Ok(Value::Number(n + 0.0))
    } else {
        Err(Failure::Num)
    }
}

fn whole(n: f64) -> Outcome<usize> {
    if (0.0..=f64::from(u32::MAX)).contains(&n) {
        Ok(n as usize)
    } else {
        Err(Failure::Value)
    }
}

fn average(numbers: &[f64]) -> Outcome<Value> {
    if numbers.is_empty() {
        return Err(Failure::Div0);
    }
    finite(mean(numbers.iter().copied()))
}

fn power(base: f64, exponent: f64) -> Outcome<Value> {
    if base == 0.0 && exponent == 0.0 {
        return Err(Failure::Num);
    }
    if base == 0.0 && exponent < 0.0 {
        return Err(Failure::Div0);
    }
    finite(base.powf(exponent))
}

fn number(value: &Value) -> Outcome<f64> {
    match value {
        Value::Blank => Ok(0.0),
        Value::Number(n) => Ok(*n),
        Value::Bool(b) => Ok(f64::from(u8::from(*b))),
        Value::Text(text) => numeric(text).ok_or(Failure::Value),
        Value::Error(failure) => Err(*failure),
    }
}

fn numeric(text: &str) -> Option<f64> {
    let text = text.trim();
    let plain = !text.is_empty()
        && text
            .bytes()
            .all(|b| b.is_ascii_digit() || matches!(b, b'.' | b'e' | b'E' | b'+' | b'-'));
    plain.then(|| text.parse().ok()).flatten()
}

fn text(value: &Value) -> Outcome<String> {
    match value {
        Value::Error(failure) => Err(*failure),
        Value::Blank => Ok(String::new()),
        value => Ok(value.to_string()),
    }
}

fn day_number(text: &str) -> Option<i64> {
    let day = crate::zone::written(text);
    (crate::database::valid_date(day)
        && (text.len() == 10
            || (text.len() == 16
                && text.as_bytes()[10] == b' '
                && crate::stored_date(text).is_some())))
    .then(|| crate::chart_axis::day_of(day))
}

fn date_text(day: i64, suffix: &str) -> Outcome<Value> {
    let date = crate::chart_axis::date_of(day);
    if date.len() != 10 || date.as_str() < "1900-01-01" {
        return Err(Failure::Num);
    }
    Ok(Value::Text(date + suffix))
}

fn apply(op: Op, left: &Value, right: &Value) -> Value {
    if let (Op::Sub, Value::Text(end), Value::Text(start)) = (op, left, right)
        && let (Some(end), Some(start)) = (day_number(end), day_number(start))
    {
        return Value::Number((end - start) as f64);
    }
    if let (Op::Add | Op::Sub, Value::Text(date), Value::Number(days))
    | (Op::Add, Value::Number(days), Value::Text(date)) = (op, left, right)
        && let Some(day) = day_number(date)
    {
        if days.abs() > 4_000_000.0 {
            return Value::Error(Failure::Num);
        }
        let days = if op == Op::Sub { -*days } else { *days };
        return date_text(day + days as i64, &date[10..]).unwrap_or_else(Value::Error);
    }
    let arithmetic = |f: fn(f64, f64) -> Outcome<Value>| {
        number(left)
            .and_then(|a| number(right).and_then(|b| f(a, b)))
            .unwrap_or_else(Value::Error)
    };
    let compared = |test: fn(Ordering) -> bool| match (left, right) {
        (Value::Error(failure), _) | (_, Value::Error(failure)) => Value::Error(*failure),
        _ => Value::Bool(test(compare(left, right))),
    };
    match op {
        Op::Add => arithmetic(|a, b| finite(a + b)),
        Op::Sub => arithmetic(|a, b| finite(a - b)),
        Op::Mul => arithmetic(|a, b| finite(a * b)),
        Op::Div => arithmetic(|a, b| {
            if b == 0.0 {
                Err(Failure::Div0)
            } else {
                finite(a / b)
            }
        }),
        Op::Pow => arithmetic(power),
        Op::Concat => match (text(left), text(right)) {
            (Ok(a), Ok(b)) if a.chars().count() + b.chars().count() > MAX_TEXT => {
                Value::Error(Failure::Value)
            }
            (Ok(a), Ok(b)) => Value::Text(a + &b),
            (Err(failure), _) | (_, Err(failure)) => Value::Error(failure),
        },
        Op::Eq => compared(Ordering::is_eq),
        Op::Ne => compared(Ordering::is_ne),
        Op::Lt => compared(Ordering::is_lt),
        Op::Le => compared(Ordering::is_le),
        Op::Gt => compared(Ordering::is_gt),
        Op::Ge => compared(Ordering::is_ge),
    }
}

fn compare_numbers(a: f64, b: f64) -> Ordering {
    (round15(a) + 0.0).total_cmp(&(round15(b) + 0.0))
}

fn compare(left: &Value, right: &Value) -> Ordering {
    let rank = |value: &Value| match value {
        Value::Number(_) | Value::Blank => 0,
        Value::Text(_) => 1,
        _ => 2,
    };
    match (left, right) {
        (Value::Text(text), Value::Blank) | (Value::Blank, Value::Text(text))
            if text.is_empty() =>
        {
            Ordering::Equal
        }
        (Value::Text(a), Value::Text(b)) => a.to_lowercase().cmp(&b.to_lowercase()),
        (Value::Bool(a), Value::Bool(b)) => a.cmp(b),
        (Value::Number(_) | Value::Blank, Value::Number(_) | Value::Blank) => {
            compare_numbers(number(left).unwrap_or(0.0), number(right).unwrap_or(0.0))
        }
        _ => rank(left).cmp(&rank(right)),
    }
}

struct Criterion {
    op: Op,
    against: Value,
}

impl Criterion {
    fn new(value: Value) -> Self {
        let Value::Text(text) = &value else {
            return Self {
                op: Op::Eq,
                against: value,
            };
        };
        let (op, rest) = [
            ("<=", Op::Le),
            (">=", Op::Ge),
            ("<>", Op::Ne),
            ("<", Op::Lt),
            (">", Op::Gt),
            ("=", Op::Eq),
        ]
        .into_iter()
        .find_map(|(prefix, op)| text.strip_prefix(prefix).map(|rest| (op, rest)))
        .unwrap_or((Op::Eq, text));
        let against = match numeric(rest) {
            Some(n) => Value::Number(n),
            None if rest.is_empty() => Value::Blank,
            None => Value::Text(rest.to_string()),
        };
        Self { op, against }
    }

    fn matches(&self, value: &Value) -> bool {
        let found = match (&self.against, value) {
            (Value::Text(pattern), Value::Text(text)) if matches!(self.op, Op::Eq | Op::Ne) => {
                let hit = wildcard(&pattern.to_lowercase(), &text.to_lowercase());
                return hit == (self.op == Op::Eq);
            }
            (Value::Number(_), Value::Text(text)) => {
                let Some(n) = numeric(text) else {
                    return self.op == Op::Ne;
                };
                apply(self.op, &Value::Number(n), &self.against)
            }
            (Value::Text(text), Value::Bool(_))
                if text.eq_ignore_ascii_case("true") || text.eq_ignore_ascii_case("false") =>
            {
                apply(
                    self.op,
                    value,
                    &Value::Bool(text.eq_ignore_ascii_case("true")),
                )
            }
            (Value::Number(_), Value::Number(_))
            | (Value::Text(_), Value::Text(_))
            | (Value::Bool(_), Value::Bool(_))
            | (Value::Blank, Value::Blank) => apply(self.op, value, &self.against),
            _ => return self.op == Op::Ne,
        };
        found == Value::Bool(true)
    }
}

fn wildcard(pattern: &str, text: &str) -> bool {
    let pattern: Vec<char> = pattern.chars().collect();
    let text: Vec<char> = text.chars().collect();
    let (mut at, mut read) = (0, 0);
    let mut star: Option<(usize, usize)> = None;
    while read < text.len() {
        match pattern.get(at) {
            Some('*') => {
                star = Some((at, read));
                at += 1;
            }
            Some(c) if *c == '?' || *c == text[read] => {
                at += 1;
                read += 1;
            }
            _ => match star {
                Some((starred, from)) => {
                    at = starred + 1;
                    read = from + 1;
                    star = Some((starred, from + 1));
                }
                None => return false,
            },
        }
    }
    pattern[at..].iter().all(|c| *c == '*')
}

pub(crate) fn round15(n: f64) -> f64 {
    format!("{n:.14e}").parse().unwrap_or(n)
}

impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Div0 => "#DIV/0!",
            Self::Value => "#VALUE!",
            Self::Ref => "#REF!",
            Self::Name => "#NAME?",
            Self::Num => "#NUM!",
        })
    }
}

impl Eq for Value {}

impl fmt::Display for Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Blank => Ok(()),
            Self::Number(n) => {
                let shown = round15(*n) + 0.0;
                if shown == 0.0 || (1e-9..1e15).contains(&shown.abs()) {
                    return write!(f, "{shown}");
                }
                let scientific = format!("{shown:E}");
                match scientific.split_once('E') {
                    Some((mantissa, exponent)) if !exponent.starts_with('-') => {
                        write!(f, "{mantissa}E+{exponent}")
                    }
                    _ => f.write_str(&scientific),
                }
            }
            Self::Text(text) => f.write_str(text),
            Self::Bool(b) => f.write_str(if *b { "TRUE" } else { "FALSE" }),
            Self::Error(failure) => failure.fmt(f),
        }
    }
}
