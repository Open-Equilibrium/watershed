use super::tokens::{Token, trimmed, words};
use crate::MAX_CSS_NESTING;

#[derive(Clone, Debug)]
pub enum Condition<T> {
    Always(bool),
    Leaf(T),
    Not(Box<Condition<T>>),
    All(Vec<Condition<T>>),
    Any(Vec<Condition<T>>),
}

impl<T> Condition<T> {
    pub fn holds(&self, leaf: &impl Fn(&T) -> bool) -> bool {
        match self {
            Self::Always(held) => *held,
            Self::Leaf(test) => leaf(test),
            Self::Not(inner) => !inner.holds(leaf),
            Self::All(parts) => parts.iter().all(|part| part.holds(leaf)),
            Self::Any(parts) => parts.iter().any(|part| part.holds(leaf)),
        }
    }

    pub fn map<U>(self, change: &impl Fn(T) -> U) -> Condition<U> {
        let all = |parts: Vec<Self>| parts.into_iter().map(|part| part.map(change)).collect();
        match self {
            Self::Always(held) => Condition::Always(held),
            Self::Leaf(test) => Condition::Leaf(change(test)),
            Self::Not(inner) => Condition::Not(Box::new(inner.map(change))),
            Self::All(parts) => Condition::All(all(parts)),
            Self::Any(parts) => Condition::Any(all(parts)),
        }
    }

    pub fn leaves(&self, found: &mut impl FnMut(&T)) {
        match self {
            Self::Always(_) => {}
            Self::Leaf(test) => found(test),
            Self::Not(inner) => inner.leaves(found),
            Self::All(parts) | Self::Any(parts) => {
                parts.iter().for_each(|part| part.leaves(found));
            }
        }
    }

    pub fn read(
        tokens: &[Token],
        leaf: &impl Fn(&Token) -> Result<Self, String>,
    ) -> Result<Self, String> {
        Self::joined(&words(tokens), leaf, 0)
    }

    fn joined(
        words: &[&Token],
        leaf: &impl Fn(&Token) -> Result<Self, String>,
        depth: usize,
    ) -> Result<Self, String> {
        if depth > MAX_CSS_NESTING {
            return Err(format!("a condition nests deeper than {MAX_CSS_NESTING}"));
        }
        let link = |word: &Token| match word {
            Token::Ident(name) => ["and", "or"]
                .into_iter()
                .find(|link| name.eq_ignore_ascii_case(link)),
            _ => None,
        };
        let Some(first) = words.iter().find_map(|word| link(word)) else {
            return Self::one(words, leaf, depth);
        };
        if words
            .iter()
            .any(|word| link(word).is_some_and(|other| other != first))
        {
            return Err("and and or are mixed; put brackets around one of them".into());
        }
        let parts = words.split(|word| link(word).is_some());
        let parts = parts.map(|part| Self::one(part, leaf, depth));
        let parts = parts.collect::<Result<_, _>>()?;
        Ok(match first {
            "and" => Self::All(parts),
            _ => Self::Any(parts),
        })
    }

    fn one(
        words: &[&Token],
        leaf: &impl Fn(&Token) -> Result<Self, String>,
        depth: usize,
    ) -> Result<Self, String> {
        match words {
            [Token::Ident(not), rest @ ..] if not.eq_ignore_ascii_case("not") => {
                Ok(Self::Not(Box::new(Self::one(rest, leaf, depth + 1)?)))
            }
            [Token::Function(not, rest)] if not == "not" => {
                let group = Token::Group('(', rest.clone());
                Ok(Self::Not(Box::new(Self::one(&[&group], leaf, depth + 1)?)))
            }
            [Token::Group('(', inner)] if is_nested(trimmed(inner)) => {
                Self::joined(&super::tokens::words(inner), leaf, depth + 1)
            }
            [one] => leaf(one),
            [] => Err("a condition is empty".into()),
            many => Err(format!(
                "a condition joins its parts with and or or, not {}",
                many.iter()
                    .map(ToString::to_string)
                    .collect::<Vec<_>>()
                    .join(" ")
            )),
        }
    }
}

fn is_nested(inner: &[Token]) -> bool {
    match inner.first() {
        Some(Token::Group('(', _) | Token::Function(..)) => inner
            .iter()
            .all(|token| !matches!(token, Token::Delim('<' | '>' | '='))),
        Some(Token::Ident(not)) => not.eq_ignore_ascii_case("not") && inner.len() > 1,
        _ => false,
    }
}
