use crate::MAX_CSS_NESTING;
use std::fmt::{self, Write};

#[derive(Clone, Debug, PartialEq)]
pub enum Token {
    Ident(String),
    At(String),
    Hash(String),
    Text(String),
    Url(String),
    Number(f64),
    Percent(f64),
    Dimension(f64, String),
    Delim(char),
    Comma,
    Colon,
    Semicolon,
    Space,
    Function(String, Vec<Token>),
    Group(char, Vec<Token>),
}

impl fmt::Display for Token {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Ident(name) => f.write_str(name),
            Self::At(name) => write!(f, "@{name}"),
            Self::Hash(name) => write!(f, "#{name}"),
            Self::Text(text) => write!(f, "\"{text}\""),
            Self::Url(url) => write!(f, "url({url})"),
            Self::Number(number) => write!(f, "{number}"),
            Self::Percent(number) => write!(f, "{number}%"),
            Self::Dimension(number, unit) => write!(f, "{number}{unit}"),
            Self::Delim(delim) => f.write_char(*delim),
            Self::Comma => f.write_char(','),
            Self::Colon => f.write_char(':'),
            Self::Semicolon => f.write_char(';'),
            Self::Space => f.write_char(' '),
            Self::Function(name, args) => write!(f, "{name}({})", print(args)),
            Self::Group(open, inner) => write!(f, "{open}{}{}", print(inner), closing(*open)),
        }
    }
}

impl Token {
    pub fn text(&self) -> Option<&str> {
        match self {
            Self::Ident(text)
            | Self::At(text)
            | Self::Hash(text)
            | Self::Text(text)
            | Self::Url(text)
            | Self::Dimension(_, text)
            | Self::Function(text, _) => Some(text),
            _ => None,
        }
    }

    pub fn inner(&self) -> &[Self] {
        match self {
            Self::Function(_, inner) | Self::Group(_, inner) => inner,
            _ => &[],
        }
    }
}

pub fn print(tokens: &[Token]) -> String {
    let text: String = tokens.iter().map(Token::to_string).collect();
    text.trim().to_owned()
}

pub fn cost(tokens: &[Token]) -> usize {
    let one = |token: &Token| 1 + token.text().map_or(0, str::len) / 16 + cost(token.inner());
    tokens.iter().map(one).sum()
}

fn closing(open: char) -> char {
    match open {
        '(' => ')',
        '[' => ']',
        _ => '}',
    }
}

#[derive(Clone, Debug)]
pub struct Failure {
    pub offset: usize,
    pub message: String,
}

pub fn failure<T>(offset: usize, message: impl Into<String>) -> Result<T, Failure> {
    let message = message.into();
    Err(Failure { offset, message })
}

pub struct Scanner<'s> {
    source: &'s str,
    pub at: usize,
}

impl<'s> Scanner<'s> {
    pub fn new(source: &'s str) -> Self {
        Self { source, at: 0 }
    }

    pub fn rest(&self) -> &'s str {
        &self.source[self.at..]
    }

    pub fn peek(&self) -> Option<char> {
        self.rest().chars().next()
    }

    fn bump(&mut self) -> Option<char> {
        let next = self.peek()?;
        self.at += next.len_utf8();
        Some(next)
    }

    fn take(&mut self, mut keep: impl FnMut(char) -> bool) -> &'s str {
        let start = self.at;
        while self.peek().is_some_and(&mut keep) {
            self.bump();
        }
        &self.source[start..self.at]
    }

    pub fn skip_space(&mut self) -> Result<bool, Failure> {
        let start = self.at;
        loop {
            self.take(char::is_whitespace);
            if !self.rest().starts_with("/*") {
                return Ok(self.at > start);
            }
            match self.rest().find("*/") {
                Some(end) => self.at += end + 2,
                None => return failure(self.at, "a comment is not closed"),
            }
        }
    }

    pub fn until(&mut self, stops: &[char]) -> Result<Vec<Token>, Failure> {
        self.values(stops, 0)
    }

    pub fn eat(&mut self, wanted: char) -> bool {
        let found = self.peek() == Some(wanted);
        if found {
            self.bump();
        }
        found
    }

    fn values(&mut self, stops: &[char], depth: usize) -> Result<Vec<Token>, Failure> {
        if depth > MAX_CSS_NESTING {
            return failure(self.at, format!("CSS nests deeper than {MAX_CSS_NESTING}"));
        }
        let mut tokens = Vec::new();
        loop {
            if self.skip_space()? {
                tokens.push(Token::Space);
            }
            match self.peek() {
                None => return Ok(tokens),
                Some(next) if stops.contains(&next) => return Ok(tokens),
                Some(next) => tokens.push(self.token(next, depth)?),
            }
        }
    }

    fn token(&mut self, next: char, depth: usize) -> Result<Token, Failure> {
        let start = self.at;
        if self.starts_number() {
            return self.number();
        }
        if starts_name(next) || self.rest().starts_with("--") || self.starts_dashed_name() {
            let name = self.name();
            if !self.eat('(') {
                return Ok(Token::Ident(name));
            }
            let lower = name.to_ascii_lowercase();
            if lower == "url" && !self.rest().trim_start().starts_with(['"', '\'']) {
                let url = self.take(|c| c != ')').trim().to_owned();
                if url.contains(|c: char| c.is_whitespace() || matches!(c, '"' | '\'' | '(')) {
                    return self.close(')', start, Token::Function(lower, Vec::new()));
                }
                return self.close(')', start, Token::Url(url));
            }
            let args = self.values(&[')'], depth + 1)?;
            let token = match trimmed(&args) {
                [Token::Text(url)] if lower == "url" => Token::Url(url.clone()),
                _ => Token::Function(lower, args),
            };
            return self.close(')', start, token);
        }
        self.bump();
        Ok(match next {
            '"' | '\'' => self.text(next, start)?,
            '#' => Token::Hash(self.name()),
            '@' => Token::At(self.name().to_ascii_lowercase()),
            ',' => Token::Comma,
            ':' => Token::Colon,
            ';' => Token::Semicolon,
            '(' | '[' | '{' => {
                let inner = self.values(&[closing(next)], depth + 1)?;
                self.close(closing(next), start, Token::Group(next, inner))?
            }
            ')' | ']' | '}' => return failure(start, format!("'{next}' has no opening bracket")),
            other => Token::Delim(other),
        })
    }

    fn close(&mut self, bracket: char, start: usize, token: Token) -> Result<Token, Failure> {
        if self.eat(bracket) {
            Ok(token)
        } else {
            failure(start, format!("a bracket is not closed with '{bracket}'"))
        }
    }

    fn text(&mut self, quote: char, start: usize) -> Result<Token, Failure> {
        let mut text = String::new();
        loop {
            match self.bump() {
                None | Some('\n') => return failure(start, "a string is not closed"),
                Some('\\') => text.extend(self.escape()),
                Some(next) if next == quote => return Ok(Token::Text(text)),
                Some(next) => text.push(next),
            }
        }
    }

    fn escape(&mut self) -> Option<char> {
        let mut digits = 0;
        let hex = self.take(|c| {
            digits += 1;
            c.is_ascii_hexdigit() && digits <= 6
        });
        if hex.is_empty() {
            return self.bump();
        }
        self.eat(' ');
        u32::from_str_radix(hex, 16).ok().and_then(char::from_u32)
    }

    fn name(&mut self) -> String {
        let mut name = String::new();
        loop {
            name.push_str(self.take(|c| starts_name(c) || c == '-' || c.is_ascii_digit()));
            if !self.eat('\\') {
                return name;
            }
            name.extend(self.escape());
        }
    }

    fn starts_dashed_name(&self) -> bool {
        let mut chars = self.rest().chars();
        chars.next() == Some('-') && chars.next().is_some_and(starts_name)
    }

    fn starts_number(&self) -> bool {
        let rest = self.rest();
        let rest = rest.strip_prefix(['+', '-']).unwrap_or(rest);
        let rest = rest.strip_prefix('.').unwrap_or(rest);
        rest.starts_with(|c: char| c.is_ascii_digit())
    }

    fn number(&mut self) -> Result<Token, Failure> {
        let start = self.at;
        if matches!(self.peek(), Some('+' | '-')) {
            self.bump();
        }
        self.take(|c| c.is_ascii_digit());
        let mut ahead = self.rest().chars();
        if ahead.next() == Some('.') && ahead.next().is_some_and(|c| c.is_ascii_digit()) {
            self.bump();
            self.take(|c| c.is_ascii_digit());
        }
        let exponent = self.rest().strip_prefix(['e', 'E']);
        let exponent = exponent.map(|rest| rest.strip_prefix(['+', '-']).unwrap_or(rest));
        if exponent.is_some_and(|rest| rest.starts_with(|c: char| c.is_ascii_digit())) {
            self.bump();
            self.bump();
            self.take(|c| c.is_ascii_digit());
        }
        let text = &self.source[start..self.at];
        let Some(number) = text.parse::<f64>().ok().filter(|number| number.is_finite()) else {
            return failure(start, format!("{text} is not a number"));
        };
        if self.eat('%') {
            return Ok(Token::Percent(number));
        }
        if self.peek().is_some_and(starts_name) {
            return Ok(Token::Dimension(number, self.name().to_ascii_lowercase()));
        }
        Ok(Token::Number(number))
    }
}

fn starts_name(c: char) -> bool {
    c.is_alphabetic() || c == '_' || !c.is_ascii() || c == '\\'
}

pub fn trimmed(tokens: &[Token]) -> &[Token] {
    let start = tokens.iter().position(|token| *token != Token::Space);
    let Some(start) = start else { return &[] };
    let end = tokens.iter().rposition(|token| *token != Token::Space);
    &tokens[start..=end.unwrap_or(start)]
}

pub fn split<'t>(tokens: &'t [Token], at: &Token) -> Vec<&'t [Token]> {
    tokens.split(|token| token == at).map(trimmed).collect()
}

pub fn words(tokens: &[Token]) -> Vec<&Token> {
    tokens
        .iter()
        .filter(|token| **token != Token::Space)
        .collect()
}
