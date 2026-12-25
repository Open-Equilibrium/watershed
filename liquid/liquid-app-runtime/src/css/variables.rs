use super::condition::Condition;
use super::container::{Query, same, style};
use super::media::{self, Screen};
use super::open::Open;
use super::sheet::{Declaration, supports};
use super::tokens::{Scanner, Token, cost, print, split, trimmed};
use crate::{MAX_CSS_EXPANSION, MAX_CSS_NESTING, MAX_CSS_VARIABLE_TOKENS};
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

pub type Variables = BTreeMap<Rc<str>, Rc<Vec<Token>>>;

pub fn keep(variables: &mut Variables, name: &str, value: Option<Rc<Vec<Token>>>) {
    match value {
        Some(value) => variables.insert(name.into(), value),
        None => variables.remove(name),
    };
}

pub fn registered_first<'n>(
    set: &BTreeMap<&'n str, &Rc<Declaration>>,
    is_known: impl Fn(&str) -> bool,
) -> Vec<&'n str> {
    let (mut seen, mut order) = (BTreeSet::new(), Vec::new());
    for name in set.keys().filter(|name| is_known(name)) {
        visit(set, name, 0, &mut seen, &mut order);
    }
    order.retain(|name| is_known(name));
    let others = set.keys().filter(|name| !is_known(name));
    order.extend(others);
    order
}

fn visit<'n>(
    set: &BTreeMap<&'n str, &Rc<Declaration>>,
    name: &str,
    depth: usize,
    seen: &mut BTreeSet<&'n str>,
    order: &mut Vec<&'n str>,
) {
    let Some((name, held)) = set.get_key_value(name) else {
        return;
    };
    if depth > MAX_CSS_NESTING || !seen.insert(name) {
        return;
    }
    let mut left: Vec<&Token> = held.value.iter().collect();
    while let Some(token) = left.pop() {
        if let Token::Function(kind, args) = token
            && kind == "var"
            && let Some(Token::Ident(name)) = trimmed(args).first()
        {
            visit(set, name, depth + 1, seen, order);
        }
        left.extend(token.inner());
    }
    order.push(name);
}

const PERSONAL: [&str; 3] = ["attr", "sibling-index", "sibling-count"];
const AROUND: [&str; 14] = [
    "safe-area-inset-top",
    "safe-area-inset-right",
    "safe-area-inset-bottom",
    "safe-area-inset-left",
    "safe-area-max-inset-top",
    "safe-area-max-inset-right",
    "safe-area-max-inset-bottom",
    "safe-area-max-inset-left",
    "keyboard-inset-top",
    "keyboard-inset-right",
    "keyboard-inset-bottom",
    "keyboard-inset-left",
    "keyboard-inset-width",
    "keyboard-inset-height",
];
const SHARED: [&str; 3] = ["var", "env", "if"];

fn names(tokens: &[Token], among: &[&str]) -> bool {
    tokens.iter().any(|token| match token {
        Token::Function(name, args) => among.contains(&name.as_str()) || names(args, among),
        Token::Group(_, inner) => names(inner, among),
        _ => false,
    })
}

pub fn uses_variable(tokens: &[Token]) -> bool {
    names(tokens, &SHARED) || is_personal(tokens)
}

pub fn is_personal(tokens: &[Token]) -> bool {
    names(tokens, &PERSONAL)
}

#[derive(Clone, Copy)]
pub struct Facts<'f> {
    pub attribute: &'f dyn Fn(&str) -> Option<String>,
    pub place: i64,
    pub count: i64,
    pub screen: Screen,
    pub open: &'f Open<'f>,
}

pub struct Expansion<'v> {
    variables: &'v Variables,
    facts: Facts<'v>,
    open: Vec<String>,
    depth: usize,
    values: usize,
    bytes: usize,
    missing: bool,
    unknown: Option<String>,
    pub read: BTreeSet<String>,
}

impl<'v> Expansion<'v> {
    pub fn new(variables: &'v Variables, within: Option<&str>, facts: Facts<'v>) -> Self {
        Self {
            variables,
            facts,
            open: within.map(str::to_owned).into_iter().collect(),
            depth: 0,
            values: 0,
            bytes: 0,
            missing: false,
            unknown: None,
            read: BTreeSet::new(),
        }
    }

    pub fn steps(&self) -> usize {
        self.values * 4 + self.bytes / 16
    }

    fn reads(&mut self, token: &Token) -> Result<(), String> {
        self.values += 1;
        self.bytes += token.text().map_or(0, str::len);
        if self.values > MAX_CSS_VARIABLE_TOKENS {
            return Err(format!(
                "var() expands to more than {MAX_CSS_VARIABLE_TOKENS} values"
            ));
        }
        if self.bytes > MAX_CSS_EXPANSION {
            return Err(format!(
                "var() expands to more than {MAX_CSS_EXPANSION} bytes"
            ));
        }
        Ok(())
    }

    pub fn whole(&mut self, value: &[Token]) -> Result<Option<Vec<Token>>, String> {
        let made = self.expand(value);
        if self.missing {
            Ok(None)
        } else {
            made.map(Some)
        }
    }

    pub fn unknown(self) -> Option<String> {
        let name = self.unknown.filter(|_| self.missing)?;
        Some(format!(
            "{name} is not defined; define it on :root or give var() a fallback"
        ))
    }

    fn expand(&mut self, value: &[Token]) -> Result<Vec<Token>, String> {
        if self.depth > MAX_CSS_NESTING || self.open.len() > MAX_CSS_NESTING {
            return Err(format!("var() nests deeper than {MAX_CSS_NESTING}"));
        }
        let mut made = Vec::new();
        for token in value {
            self.reads(token)?;
            match token {
                Token::Function(name, args) => match name.as_str() {
                    "var" => made.extend(self.variable(trimmed(args))?),
                    "env" => made.extend(self.environment(trimmed(args))?),
                    "attr" => made.extend(self.attribute(trimmed(args))?),
                    "if" => made.extend(self.choice(args)?),
                    "sibling-index" => made.push(Token::Number(self.facts.place as f64)),
                    "sibling-count" => made.push(Token::Number(self.facts.count as f64)),
                    _ => made.push(Token::Function(name.clone(), self.inner(args)?)),
                },
                Token::Group(bracket, inner) => {
                    made.push(Token::Group(*bracket, self.inner(inner)?));
                }
                token => made.push(token.clone()),
            }
        }
        Ok(made)
    }

    fn inner(&mut self, value: &[Token]) -> Result<Vec<Token>, String> {
        self.depth += 1;
        let made = self.expand(value)?;
        self.depth -= 1;
        Ok(made)
    }

    fn variable(&mut self, args: &[Token]) -> Result<Vec<Token>, String> {
        let Some(Token::Ident(name)) = args.first() else {
            return Err("var() needs a name such as var(--gap)".into());
        };
        if self.open.contains(name) {
            return Err(format!("{name} refers to itself"));
        }
        let variables = self.variables;
        if let Some(held) = variables.get(name.as_str()) {
            if !self.facts.open.registered.is_empty() && !self.read.contains(name) {
                self.read.insert(name.clone());
            }
            let before = std::mem::take(&mut self.missing);
            self.open.push(name.clone());
            let made = self.expand(trimmed(held))?;
            self.open.pop();
            let found = !std::mem::replace(&mut self.missing, before);
            if found {
                return Ok(made);
            }
        }
        if let Some(found) = fallback(args) {
            return self.inner(trimmed(found));
        }
        self.unknown.get_or_insert_with(|| name.clone());
        self.missing = true;
        Ok(Vec::new())
    }

    fn environment(&mut self, args: &[Token]) -> Result<Vec<Token>, String> {
        let Some(Token::Ident(name)) = args.first() else {
            return Err("env() needs a name such as env(safe-area-inset-top)".into());
        };
        if AROUND.contains(&name.as_str()) {
            return Ok(vec![Token::Dimension(0.0, "px".into())]);
        }
        match fallback(args) {
            Some(fallback) => self.inner(trimmed(fallback)),
            None => Err(format!("env({name}) needs a fallback")),
        }
    }

    fn attribute(&mut self, args: &[Token]) -> Result<Vec<Token>, String> {
        let head = split(args, &Token::Comma)[0];
        let (Some(Token::Ident(name)), kind) =
            (head.first(), trimmed(head.get(1..).unwrap_or(&[])))
        else {
            return Err("attr() needs a name such as attr(data-label)".into());
        };
        let held = (self.facts.attribute)(name);
        let read = |text: &str| Scanner::new(text).until(&[]).unwrap_or_default();
        let made = held.and_then(|text| match kind {
            [] => Some(vec![Token::Text(text)]),
            [Token::Ident(raw)] if raw == "raw-string" || raw == "string" => {
                Some(vec![Token::Text(text)])
            }
            [Token::Function(kind, syntax)] if kind == "type" => {
                let value = trimmed(&read(&text)).to_vec();
                let any = matches!(trimmed(syntax), [Token::Delim('*')]);
                typed(&print(syntax), &value)
                    .then_some(value)
                    .filter(|value| any || !value.is_empty())
            }
            [unit] => match (unit, trimmed(&read(&text))) {
                (Token::Ident(unit), [Token::Number(number)]) if unit == "number" => {
                    Some(vec![Token::Number(*number)])
                }
                (Token::Ident(unit), [Token::Number(number)]) => {
                    Some(vec![Token::Dimension(*number, unit.clone())])
                }
                (Token::Delim('%'), [Token::Number(number)]) => Some(vec![Token::Percent(*number)]),
                _ => None,
            },
            _ => None,
        });
        match (made, fallback(args)) {
            (Some(made), _) => {
                self.taken(&made)?;
                Ok(made)
            }
            (None, Some(fallback)) => self.inner(trimmed(fallback)),
            (None, None) if kind.is_empty() => Ok(vec![Token::Text(String::new())]),
            (None, None) => {
                self.missing = true;
                Ok(Vec::new())
            }
        }
    }

    fn taken(&mut self, tokens: &[Token]) -> Result<(), String> {
        tokens.iter().try_for_each(|token| {
            self.reads(token)?;
            self.taken(token.inner())
        })
    }

    fn choice(&mut self, args: &[Token]) -> Result<Vec<Token>, String> {
        self.bytes += cost(args);
        for part in split(args, &Token::Semicolon) {
            let Some(at) = part.iter().position(|token| *token == Token::Colon) else {
                continue;
            };
            let (test, value) = (trimmed(&part[..at]), trimmed(&part[at + 1..]));
            if self.holds(test)? {
                return self.inner(value);
            }
        }
        self.missing = true;
        Ok(Vec::new())
    }

    fn holds(&self, test: &[Token]) -> Result<bool, String> {
        if matches!(test, [Token::Ident(word)] if word == "else") {
            return Ok(true);
        }
        let leaf = |token: &Token| match token {
            Token::Function(name, inner) if name == "style" => style(trimmed(inner)),
            Token::Function(name, inner) if name == "media" => {
                let query = match trimmed(inner) {
                    inner @ [Token::Group(..) | Token::Ident(_), ..] if !holds_colon(inner) => {
                        media::query(inner)?
                    }
                    inner => media::query(&[Token::Group('(', inner.to_vec())])?,
                };
                Ok(Condition::Always(media::holds(&query, self.facts.screen)))
            }
            Token::Function(name, inner) if name == "supports" => {
                let wrapped = [Token::Group('(', inner.clone())];
                Ok(Condition::Always(
                    supports(&wrapped)? || supports(inner).unwrap_or(false),
                ))
            }
            other => Err(format!(
                "if() cannot read {other}; use style(), media() or supports()"
            )),
        };
        let test = Condition::read(test, &leaf)?;
        Ok(test.holds(&|query| match query {
            Query::Style(name, wanted) => {
                same(self.variables, name, wanted.as_deref(), self.facts.open)
            }
            Query::Size(_) => false,
        }))
    }
}

fn holds_colon(tokens: &[Token]) -> bool {
    tokens.contains(&Token::Colon)
        || tokens
            .iter()
            .any(|token| matches!(token, Token::Delim('<' | '>' | '=')))
}

fn fallback(args: &[Token]) -> Option<&[Token]> {
    let comma = args.iter().position(|token| *token == Token::Comma);
    comma.map(|at| &args[at + 1..])
}

fn typed(syntax: &str, value: &[Token]) -> bool {
    let mut registered = super::registered::Registered::default();
    let syntax = [Token::Text(syntax.replace(' ', ""))];
    registered.describe("syntax", &syntax).is_ok()
        && registered
            .computed(value, &super::value::Context::default())
            .is_some()
}
