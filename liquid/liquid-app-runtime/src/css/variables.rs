use super::tokens::{Token, trimmed};
use crate::{MAX_CSS_NESTING, MAX_CSS_VARIABLE_TOKENS};
use std::collections::BTreeMap;
use std::rc::Rc;

pub type Variables = BTreeMap<String, Rc<Vec<Token>>>;

pub fn uses_variable(tokens: &[Token]) -> bool {
    tokens.iter().any(|token| match token {
        Token::Function(name, args) => name == "var" || uses_variable(args),
        Token::Group(_, inner) => uses_variable(inner),
        _ => false,
    })
}

pub struct Expansion<'v> {
    variables: &'v Variables,
    open: Vec<String>,
    depth: usize,
    pub values: usize,
}

impl<'v> Expansion<'v> {
    pub fn new(variables: &'v Variables, within: Option<&str>) -> Self {
        Self {
            variables,
            open: within.map(str::to_owned).into_iter().collect(),
            depth: 0,
            values: 0,
        }
    }

    pub fn expand(&mut self, value: &[Token]) -> Result<Vec<Token>, String> {
        if self.depth > MAX_CSS_NESTING || self.open.len() > MAX_CSS_NESTING {
            return Err(format!("var() nests deeper than {MAX_CSS_NESTING}"));
        }
        let mut made = Vec::new();
        for token in value {
            self.values += 1;
            if self.values > MAX_CSS_VARIABLE_TOKENS {
                return Err(format!(
                    "var() expands to more than {MAX_CSS_VARIABLE_TOKENS} values"
                ));
            }
            match token {
                Token::Function(name, args) if name == "var" => {
                    made.extend(self.variable(trimmed(args))?);
                }
                Token::Function(name, args) => {
                    made.push(Token::Function(name.clone(), self.inner(args)?));
                }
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
        let comma = args.iter().position(|token| *token == Token::Comma);
        let variables = self.variables;
        let held = variables.get(name).map(|held| held.as_slice());
        let found = held.or(comma.map(|at| &args[at + 1..])).ok_or_else(|| {
            format!("{name} is not defined; define it on :root or give var() a fallback")
        })?;
        self.open.push(name.clone());
        let made = self.expand(trimmed(found))?;
        self.open.pop();
        Ok(made)
    }
}
