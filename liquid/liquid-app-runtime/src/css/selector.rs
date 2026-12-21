use super::parts;
use super::tokens::{Token, split, trimmed};

pub const HOVER: u8 = 1;
pub const ACTIVE: u8 = 2;
pub const FOCUS: u8 = 4;
pub const FOCUS_VISIBLE: u8 = 8;
pub const FOCUS_WITHIN: u8 = 16;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Combinator {
    Descendant,
    Child,
    Host,
    Next,
    Later,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Generated {
    Before,
    After,
    Placeholder,
    Marker,
    Backdrop,
}

#[derive(Clone, Debug)]
enum Test {
    Tag(String),
    Part(String),
    Id(String),
    Class(String),
    Attribute(String, char, String),
    State(u8),
    Nth {
        step: i64,
        first: i64,
        end: bool,
        typed: bool,
    },
    Root,
    Empty,
    Flag(&'static str),
    Any(Vec<Selector>, bool),
}

#[derive(Clone, Debug)]
pub struct Selector {
    parts: Vec<(Combinator, Vec<Test>)>,
    pub generated: Option<Generated>,
    pub specificity: u32,
}

pub trait Element: Copy {
    fn is(self, tag: &str) -> bool;
    fn attribute(self, name: &str) -> Option<String>;
    fn has_class(self, name: &str) -> bool;
    fn states(self) -> u8;
    fn parent(self) -> Option<Self>;
    fn previous(self) -> Option<Self>;
    fn place(self, end: bool, typed: bool) -> i64;
    fn is_empty(self) -> bool;
    fn flag(self, name: &str) -> bool;
    fn is_part(self) -> bool;
}

const STATES: &str = ":hover, :active, :focus, :focus-visible, :focus-within, :first-child, :last-child, :only-child, :nth-child(), :nth-last-child(), :nth-of-type(), :first-of-type, :last-of-type, :not(), :is(), :where(), :root, :empty, :disabled, :enabled, :checked, :indeterminate, :required, :optional, :valid, :invalid, :user-valid, :user-invalid, :in-range, :out-of-range, :placeholder-shown, :read-only, :read-write, :default, :open, :modal, :link, :any-link, :visited";
const FLAGS: [&str; 22] = [
    "link",
    "any-link",
    "visited",
    "disabled",
    "enabled",
    "checked",
    "indeterminate",
    "required",
    "optional",
    "valid",
    "invalid",
    "user-valid",
    "user-invalid",
    "in-range",
    "out-of-range",
    "placeholder-shown",
    "read-only",
    "read-write",
    "open",
    "modal",
    "default",
    "-liquid-list",
];

impl Selector {
    pub fn list(tokens: &[Token]) -> Result<Vec<Self>, String> {
        split(tokens, &Token::Comma)
            .into_iter()
            .map(Self::parse)
            .collect()
    }

    fn parse(tokens: &[Token]) -> Result<Self, String> {
        let mut selector = Self {
            parts: vec![(Combinator::Descendant, Vec::new())],
            generated: None,
            specificity: 0,
        };
        if tokens.is_empty() {
            return Err("a rule has an empty selector".into());
        }
        let mut pending: Option<Combinator> = None;
        let mut index = 0;
        let mut ended = false;
        while let Some(token) = tokens.get(index) {
            index += 1;
            let combinator = match token {
                Token::Space => Some(Combinator::Descendant),
                Token::Delim('>') => Some(Combinator::Child),
                Token::Delim('+') => Some(Combinator::Next),
                Token::Delim('~') => Some(Combinator::Later),
                _ => None,
            };
            if let Some(found) = combinator {
                pending = match pending {
                    Some(held) if found == Combinator::Descendant => Some(held),
                    _ => Some(found),
                };
                continue;
            }
            if ended {
                return Err(format!("nothing can follow a ::part, not {token}"));
            }
            if let Some(combinator) = pending.take() {
                selector.parts.push((combinator, Vec::new()));
            }
            let (test, weight) = match token {
                Token::Delim('*') => continue,
                Token::Delim('&') => {
                    return Err(
                        "nested rules are not supported; write the full selector as its own rule"
                            .into(),
                    );
                }
                Token::Ident(tag) => (Test::Tag(tag.to_ascii_lowercase()), 1),
                Token::Hash(id) => (Test::Id(id.clone()), 10_000),
                Token::Delim('.') => match tokens.get(index) {
                    Some(Token::Ident(class)) => {
                        index += 1;
                        (Test::Class(class.clone()), 100)
                    }
                    _ => return Err("'.' needs a class name".into()),
                },
                Token::Group('[', inner) => (attribute(inner)?, 100),
                Token::Colon => {
                    let double = tokens.get(index) == Some(&Token::Colon);
                    index += usize::from(double);
                    let pseudo = tokens.get(index).ok_or("':' needs a name")?;
                    index += 1;
                    if let Some(generated) = generated(pseudo) {
                        ended = true;
                        selector.generated = Some(generated);
                        selector.specificity += 1;
                        continue;
                    }
                    if double {
                        ended = true;
                        let part = Test::Part(parts::named(pseudo)?);
                        selector.parts.push((Combinator::Host, vec![part]));
                        selector.specificity += 1;
                        continue;
                    }
                    pseudo_class(pseudo)?
                }
                other => return Err(format!("'{other}' is not valid in a selector")),
            };
            selector.specificity += weight;
            if let Some((_, tests)) = selector.parts.last_mut() {
                tests.push(test);
            }
        }
        Ok(selector)
    }

    fn last(&self) -> impl Iterator<Item = &Test> {
        self.parts.last().into_iter().flat_map(|(_, tests)| tests)
    }

    pub fn class(&self) -> Option<&str> {
        self.last().find_map(|test| match test {
            Test::Class(class) => Some(class.as_str()),
            _ => None,
        })
    }

    pub fn tag(&self) -> Option<&str> {
        self.last().find_map(|test| match test {
            Test::Tag(tag) | Test::Part(tag) => Some(tag.as_str()),
            Test::Root => Some("html"),
            _ => None,
        })
    }

    pub fn stateful(&self) -> bool {
        self.parts
            .iter()
            .flat_map(|(_, tests)| tests)
            .any(|test| test.states() != 0)
    }

    pub fn matches<E: Element>(&self, element: E, lenient: bool) -> bool {
        self.from(self.parts.len() - 1, element, lenient)
    }

    fn from<E: Element>(&self, index: usize, element: E, lenient: bool) -> bool {
        let (combinator, tests) = &self.parts[index];
        if element.is_part() != (*combinator == Combinator::Host) {
            return false;
        }
        if !tests.iter().all(|test| test.matches(element, lenient)) {
            return false;
        }
        if index == 0 {
            return true;
        }
        let mut next = match combinator {
            Combinator::Descendant | Combinator::Child | Combinator::Host => element.parent(),
            Combinator::Next | Combinator::Later => element.previous(),
        };
        while let Some(candidate) = next {
            if self.from(index - 1, candidate, lenient) {
                return true;
            }
            next = match combinator {
                Combinator::Host if !candidate.is_part() => None,
                Combinator::Descendant | Combinator::Host => candidate.parent(),
                Combinator::Later => candidate.previous(),
                Combinator::Child | Combinator::Next => None,
            };
        }
        false
    }

    pub fn sensitive<E: Element>(&self, element: E) -> u8 {
        let states = |tests: &[Test]| tests.iter().fold(0, |all, test| all | test.states());
        let parts = self.parts.iter().enumerate();
        let found = parts
            .filter(|(index, (_, tests))| states(tests) != 0 && self.from(*index, element, true));
        found.fold(0, |all, (_, (_, tests))| all | states(tests))
    }
}

impl Test {
    fn states(&self) -> u8 {
        match self {
            Self::State(state) => *state,
            Self::Any(inner, _) => inner
                .iter()
                .flat_map(|selector| &selector.parts)
                .flat_map(|(_, tests)| tests)
                .fold(0, |all, test| all | test.states()),
            _ => 0,
        }
    }

    fn matches<E: Element>(&self, element: E, lenient: bool) -> bool {
        match self {
            Self::Tag(tag) | Self::Part(tag) => element.is(tag),
            Self::Id(id) => element.attribute("id").as_deref() == Some(id),
            Self::Class(class) => element.has_class(class),
            Self::Attribute(name, how, wanted) => {
                element.attribute(name).is_some_and(|held| match how {
                    '=' => held == *wanted,
                    '^' => held.starts_with(wanted),
                    '$' => held.ends_with(wanted),
                    '*' => held.contains(wanted),
                    '~' => held.split_whitespace().any(|word| word == wanted),
                    _ => true,
                })
            }
            Self::State(state) => lenient || element.states() & state != 0,
            Self::Nth {
                step,
                first,
                end,
                typed,
            } => {
                let offset = element.place(*end, *typed) - first;
                match step {
                    0 => offset == 0,
                    step => offset % step == 0 && offset / step >= 0,
                }
            }
            Self::Root => element.is("html"),
            Self::Empty => element.is_empty(),
            Self::Flag(name) => element.flag(name),
            Self::Any(inner, wanted) => {
                (lenient && self.states() != 0)
                    || inner
                        .iter()
                        .any(|selector| selector.matches(element, lenient))
                        == *wanted
            }
        }
    }
}

fn generated(token: &Token) -> Option<Generated> {
    match token {
        Token::Ident(name) if name == "before" => Some(Generated::Before),
        Token::Ident(name) if name == "after" => Some(Generated::After),
        Token::Ident(name) if name == "placeholder" => Some(Generated::Placeholder),
        Token::Ident(name) if name == "marker" => Some(Generated::Marker),
        Token::Ident(name) if name == "backdrop" => Some(Generated::Backdrop),
        _ => None,
    }
}

fn attribute(tokens: &[Token]) -> Result<Test, String> {
    let words: Vec<&Token> = super::tokens::words(tokens);
    let bad = || "an attribute selector is [name] or [name=\"value\"]".to_owned();
    let Some(Token::Ident(name)) = words.first() else {
        return Err(bad());
    };
    let value = |token: &Token| match token {
        Token::Text(text) | Token::Ident(text) => Ok(text.clone()),
        Token::Number(number) => Ok(number.to_string()),
        _ => Err(bad()),
    };
    match &words[1..] {
        [] => Ok(Test::Attribute(name.clone(), ' ', String::new())),
        [Token::Delim('='), wanted] => Ok(Test::Attribute(name.clone(), '=', value(wanted)?)),
        [
            Token::Delim(how @ ('^' | '$' | '*' | '~')),
            Token::Delim('='),
            wanted,
        ] => Ok(Test::Attribute(name.clone(), *how, value(wanted)?)),
        _ => Err(bad()),
    }
}

fn pseudo_class(token: &Token) -> Result<(Test, u32), String> {
    let nth = |step, first, end, typed| Test::Nth {
        step,
        first,
        end,
        typed,
    };
    let unknown = || Err(format!(":{token} is not supported; use one of {STATES}"));
    let test = match token {
        Token::Ident(name) => match name.as_str() {
            "hover" => Test::State(HOVER),
            "active" => Test::State(ACTIVE),
            "focus" => Test::State(FOCUS),
            "focus-visible" => Test::State(FOCUS_VISIBLE),
            "focus-within" => Test::State(FOCUS_WITHIN),
            "first-child" => nth(0, 1, false, false),
            "last-child" => nth(0, 1, true, false),
            "first-of-type" => nth(0, 1, false, true),
            "last-of-type" => nth(0, 1, true, true),
            "only-child" => {
                let selector = |test| Selector {
                    parts: vec![(Combinator::Descendant, vec![test])],
                    generated: None,
                    specificity: 0,
                };
                let edges = selector(nth(0, 1, false, false));
                let mut both = edges;
                both.parts[0].1.push(nth(0, 1, true, false));
                Test::Any(vec![both], true)
            }
            "root" => Test::Root,
            "empty" => Test::Empty,
            name => match FLAGS.iter().find(|flag| **flag == name) {
                Some(flag) => Test::Flag(flag),
                None => return unknown(),
            },
        },
        Token::Function(name, args) => match name.as_str() {
            "nth-child" | "nth-last-child" | "nth-of-type" | "nth-last-of-type" => {
                let (step, first) = steps(args)?;
                nth(step, first, name.contains("last"), name.ends_with("type"))
            }
            "not" | "is" | "where" => {
                let inner = Selector::list(trimmed(args))?;
                let heaviest = inner.iter().map(|selector| selector.specificity).max();
                let weight = if name == "where" {
                    0
                } else {
                    heaviest.unwrap_or(0)
                };
                return Ok((Test::Any(inner, name != "not"), weight));
            }
            _ => return unknown(),
        },
        _ => return unknown(),
    };
    Ok((test, 100))
}

fn steps(args: &[Token]) -> Result<(i64, i64), String> {
    let text: String = args
        .iter()
        .filter(|token| **token != Token::Space)
        .map(Token::to_string)
        .collect();
    let bad = || format!("nth-child takes even, odd, a number or an+b, not {text}");
    match text.as_str() {
        "even" => return Ok((2, 0)),
        "odd" => return Ok((2, 1)),
        _ => {}
    }
    let whole = |text: &str| text.parse::<i32>().map(i64::from).map_err(|_| bad());
    let Some((step, first)) = text.split_once('n') else {
        return Ok((0, whole(&text)?));
    };
    let step = match step {
        "" | "+" => 1,
        "-" => -1,
        step => whole(step)?,
    };
    let first = match first {
        "" => 0,
        first => whole(first)?,
    };
    Ok((step, first))
}
