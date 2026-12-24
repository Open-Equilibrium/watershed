use super::parts;
use super::script::runs_back;
use super::tokens::{Token, print, split, trimmed};
use std::rc::Rc;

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
    Selection,
    FirstLetter,
    FirstLine,
}

#[derive(Clone, Debug)]
enum Test {
    Tag(String),
    Part(String),
    Id(String),
    Class(String),
    Attribute(String, char, String, bool),
    State(u8),
    Nth {
        step: i64,
        first: i64,
        end: bool,
        typed: bool,
        of: Selectors,
    },
    Anchor,
    Has(Selectors),
    Lang(String),
    Direction(String),
    Root,
    Empty,
    Flag(&'static str),
    Any(Selectors, bool),
}

#[derive(Clone, Debug, Default)]
pub struct Selector {
    parts: Vec<(Combinator, Vec<Test>)>,
    pub generated: Option<Generated>,
    pub specificity: u32,
    pub key: Key,
    states: u8,
    stateful: bool,
    nested: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub enum Key {
    Class(Rc<str>),
    Tag(Rc<str>),
    #[default]
    Any,
}

#[derive(Debug, Default)]
pub struct Group {
    pub all: Vec<Selector>,
    weight: u32,
    states: u8,
    pub stateful: bool,
    nested: bool,
}

pub type Selectors = Rc<Group>;

#[derive(Clone, Copy, PartialEq)]
enum Fit {
    Yes,
    No,
    NoneBeside,
    NoneAbove,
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
    fn is_same(self, other: Self) -> bool;
    fn next(self) -> Option<Self>;
    fn child(self) -> Option<Self>;
    fn spend(self, steps: usize) -> bool;
    fn blame(self, place: impl FnOnce() -> String);
    fn once(self, group: &Selectors, lenient: bool, find: impl FnOnce() -> bool) -> bool;
    fn flag(self, name: &str) -> bool;
    fn is_part(self) -> bool;
    fn leans(self) -> bool;
}

const STATES: &str = ":hover, :active, :focus, :focus-visible, :focus-within, :first-child, :last-child, :only-child, :nth-child(), :nth-last-child(), :nth-of-type(), :first-of-type, :last-of-type, :not(), :is(), :where(), :has(), :lang(), :dir(), :root, :empty, :disabled, :enabled, :checked, :indeterminate, :required, :optional, :valid, :invalid, :user-valid, :user-invalid, :in-range, :out-of-range, :placeholder-shown, :read-only, :read-write, :default, :open, :modal, :link, :any-link, :visited";
const FLAGS: [&str; 23] = [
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
    "-liquid-native",
];

impl Group {
    pub fn of(all: Vec<Selector>) -> Selectors {
        let weights = all.iter().map(|selector| selector.specificity);
        Rc::new(Self {
            weight: weights.max().unwrap_or(0),
            states: all.iter().fold(0, |held, selector| held | selector.states),
            stateful: all.iter().any(|selector| selector.stateful),
            nested: all.iter().any(|selector| selector.nested),
            all,
        })
    }

    pub fn sensitive<E: Element>(&self, element: E, whole: bool) -> u8 {
        let apart = |selector: &&Selector| whole || selector.parts.len() > 1;
        let selectors = self.all.iter().filter(apart);
        selectors.fold(0, |all, selector| all | selector.sensitive(element))
    }

    pub fn deeper(&self, visit: &mut impl FnMut(&Selectors, bool) -> bool) {
        let tests = self.all.iter().flat_map(|selector| &selector.parts);
        for test in tests.flat_map(|(_, tests)| tests) {
            let (inner, whole) = match test {
                Test::Any(inner, _) => (inner, false),
                Test::Has(inner) | Test::Nth { of: inner, .. } => (inner, true),
                _ => continue,
            };
            if inner.stateful && visit(inner, whole) {
                inner.deeper(visit);
            }
        }
    }
}

impl Selector {
    pub fn list(tokens: &[Token], within: Option<&Selectors>) -> Result<Vec<Self>, String> {
        let parts = split(tokens, &Token::Comma).into_iter();
        let Some(within) = within else {
            return parts.map(|part| Self::parse(part, None)).collect();
        };
        let nested = parts.map(|part| {
            let relative = matches!(part.first(), Some(Token::Delim('>' | '+' | '~')));
            if !relative && holds_parent(part) {
                return Self::parse(part, Some(within));
            }
            let head = [Token::Delim('&'), Token::Space];
            Self::parse(&[&head, part].concat(), Some(within))
        });
        nested.collect()
    }

    fn list_within(tokens: &[Token], within: Option<&Selectors>) -> Result<Selectors, String> {
        let parts = split(tokens, &Token::Comma).into_iter();
        let parts = parts.map(|part| Self::parse(part, within));
        parts.collect::<Result<_, _>>().map(Group::of)
    }

    fn relative(tokens: &[Token], within: Option<&Selectors>) -> Result<Selectors, String> {
        let anchored = split(tokens, &Token::Comma).into_iter().map(|part| {
            let head = [Token::Delim('\0'), Token::Space];
            Self::parse(&[&head, part].concat(), within)
        });
        anchored.collect::<Result<_, _>>().map(Group::of)
    }

    fn settled(mut self) -> Self {
        let last = self.parts.last().into_iter().flat_map(|(_, tests)| tests);
        let keys = last.map(|test| match test {
            Test::Class(class) => Key::Class(class.as_str().into()),
            Test::Tag(tag) | Test::Part(tag) => Key::Tag(tag.as_str().into()),
            Test::Root => Key::Tag("html".into()),
            Test::Any(inner, true) => match inner.all.as_slice() {
                [only] => only.key.clone(),
                _ => Key::Any,
            },
            _ => Key::Any,
        });
        let rank = |key: &Key| match key {
            Key::Class(_) => 0,
            Key::Tag(_) => 1,
            Key::Any => 2,
        };
        self.key = keys.min_by_key(rank).unwrap_or_default();
        let tests = || self.parts.iter().flat_map(|(_, tests)| tests);
        self.states = tests().fold(0, |all, test| all | test.states());
        self.stateful = self.states != 0 || tests().any(Test::stateful);
        self.nested =
            self.nested || tests().any(|test| matches!(test, Test::Any(inner, _) if inner.nested));
        self
    }

    fn parse(tokens: &[Token], within: Option<&Selectors>) -> Result<Self, String> {
        let mut selector = Self {
            parts: vec![(Combinator::Descendant, Vec::new())],
            ..Self::default()
        };
        if tokens.is_empty() {
            return Err("a rule has an empty selector".into());
        }
        let mut pending: Option<Combinator> = None;
        let mut index = 0;
        let (mut ended, mut started) = (false, false);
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
                    Some(held) if held != Combinator::Descendant => {
                        return Err(format!("'{token}' cannot follow another combinator"));
                    }
                    _ => Some(found),
                };
                continue;
            }
            if ended {
                if let Some(Token::Ident(name)) = tokens.get(index)
                    && *token == Token::Colon
                    && selector.generated.is_none()
                    && (matches!(name.as_str(), "hover" | "active")
                        || (parts::bars_only(name) && selector.scroller().is_some()))
                {
                    let test = match parts::bars_only(name) {
                        true => (Test::Anchor, 100),
                        false => pseudo_class(&tokens[index], within)?,
                    };
                    index += 1;
                    selector.specificity = selector.specificity.saturating_add(test.1);
                    if let Some((_, tests)) = selector.parts.last_mut() {
                        tests.push(test.0);
                    }
                    continue;
                }
                return Err(format!("nothing can follow a ::part, not {token}"));
            }
            if let Some(combinator) = pending.take() {
                if !started && combinator != Combinator::Descendant {
                    return Err("a selector cannot start with a combinator".into());
                }
                selector.parts.push((combinator, Vec::new()));
                started = false;
            }
            let first = !std::mem::replace(&mut started, true);
            let (test, weight) = match token {
                Token::Delim('*') | Token::Ident(_) if !first && !tagged(tokens, index) => {
                    return Err(format!("'{token}' must come first, as in {token}.name"));
                }
                Token::Delim('*' | '|') => continue,
                Token::Delim('\0') => (Test::Anchor, 0),
                Token::Delim('&') => match within {
                    Some(within) => {
                        selector.nested = true;
                        (Test::Any(within.clone(), true), within.weight)
                    }
                    None => (Test::Root, 0),
                },
                Token::Ident(tag) => (Test::Tag(tag.to_ascii_lowercase()), 1),
                Token::Hash(id) if !id.is_empty() => (Test::Id(id.clone()), 10_000),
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
                        selector.specificity = selector.specificity.saturating_add(1);
                        continue;
                    }
                    if double {
                        ended = true;
                        let part = Test::Part(parts::named(pseudo)?);
                        selector.parts.push((Combinator::Host, vec![part]));
                        selector.specificity = selector.specificity.saturating_add(1);
                        continue;
                    }
                    pseudo_class(pseudo, within)?
                }
                other => return Err(format!("'{other}' is not valid in a selector")),
            };
            selector.specificity = selector.specificity.saturating_add(weight);
            if let Some((_, tests)) = selector.parts.last_mut() {
                tests.push(test);
            }
        }
        match pending {
            None | Some(Combinator::Descendant) => Ok(selector.settled()),
            Some(_) => Err("a selector cannot end with a combinator".into()),
        }
    }

    pub fn scroller(&self) -> Option<(Self, Option<&str>)> {
        let (Combinator::Host, tests) = self.parts.last()? else {
            return None;
        };
        let [Test::Part(tag), states @ ..] = tests.as_slice() else {
            return None;
        };
        let part = parts::scrollbar(tag)?;
        let mut host = self.clone();
        host.parts.pop();
        host.specificity -= 1;
        Some((host.settled(), states.is_empty().then_some(part)))
    }

    pub fn matches<E: Element>(&self, element: E, lenient: bool) -> bool {
        self.anchored(element, None, lenient)
    }

    fn anchored<E: Element>(&self, element: E, anchor: Option<E>, lenient: bool) -> bool {
        self.from(self.parts.len() - 1, element, anchor, lenient) == Fit::Yes
    }

    fn found<E: Element>(&self, anchor: E, lenient: bool) -> bool {
        let sideways = self
            .parts
            .get(1)
            .is_some_and(|(how, _)| matches!(how, Combinator::Next | Combinator::Later));
        let mut at = if sideways {
            anchor.next()
        } else {
            anchor.child()
        };
        let mut depth = 0_usize;
        while let Some(element) = at {
            if !element.spend(1) {
                return false;
            }
            if self.anchored(element, Some(anchor), lenient) {
                return true;
            }
            at = element.child();
            depth += usize::from(at.is_some());
            let mut up = element;
            while at.is_none() {
                at = up.next();
                if at.is_none() {
                    let Some(parent) = up.parent().filter(|_| depth > 0) else {
                        return false;
                    };
                    (up, depth) = (parent, depth - 1);
                }
            }
        }
        false
    }

    fn from<E: Element>(&self, index: usize, element: E, anchor: Option<E>, lenient: bool) -> Fit {
        let (combinator, tests) = &self.parts[index];
        if !element.spend(1) {
            return Fit::NoneAbove;
        }
        if element.is_part() != (*combinator == Combinator::Host) {
            return Fit::No;
        }
        let fits = |test: &Test| test.matches(element, anchor, lenient);
        if !tests.iter().all(fits) {
            return Fit::No;
        }
        if index == 0 {
            return Fit::Yes;
        }
        let before = |candidate| self.from(index - 1, candidate, anchor, lenient);
        let mut up = std::iter::successors(element.parent(), |at| at.parent());
        let mut back = std::iter::successors(element.previous(), |at| at.previous());
        match combinator {
            Combinator::Child => match up.next().map(before) {
                Some(Fit::No) => Fit::NoneBeside,
                found => found.unwrap_or(Fit::NoneAbove),
            },
            Combinator::Next => back.next().map_or(Fit::NoneBeside, before),
            Combinator::Descendant => up
                .map(before)
                .find(|fit| matches!(fit, Fit::Yes | Fit::NoneAbove))
                .unwrap_or(Fit::NoneAbove),
            Combinator::Later => back
                .map(before)
                .find(|fit| *fit != Fit::No)
                .unwrap_or(Fit::NoneBeside),
            Combinator::Host => {
                let mut inside = true;
                let mut hosts =
                    up.take_while(|host| std::mem::replace(&mut inside, host.is_part()));
                match hosts.any(|host| before(host) == Fit::Yes) {
                    true => Fit::Yes,
                    false => Fit::No,
                }
            }
        }
    }

    fn sensitive<E: Element>(&self, element: E) -> u8 {
        let states = |tests: &[Test]| tests.iter().fold(0, |all, test| all | test.states());
        let parts = self.parts.iter().enumerate();
        let found = parts.filter(|(index, (_, tests))| {
            states(tests) != 0 && self.from(*index, element, None, true) == Fit::Yes
        });
        found.fold(0, |all, (_, (_, tests))| all | states(tests))
    }
}

impl Test {
    fn states(&self) -> u8 {
        match self {
            Self::State(state) => *state,
            Self::Any(inner, _) => inner.states,
            _ => 0,
        }
    }

    fn stateful(&self) -> bool {
        match self {
            Self::Any(inner, _) | Self::Has(inner) | Self::Nth { of: inner, .. } => inner.stateful,
            _ => false,
        }
    }

    fn matches<E: Element>(&self, element: E, anchor: Option<E>, lenient: bool) -> bool {
        if !element.spend(1) {
            return false;
        }
        match self {
            Self::Anchor => anchor.is_none_or(|anchor| element.is_same(anchor)),
            Self::Has(inner) => inner
                .all
                .iter()
                .any(|selector| (lenient && selector.stateful) || selector.found(element, lenient)),
            Self::Lang(wanted) => {
                let held = closest(element, "lang");
                held.is_some_and(|held| speaks(&held, wanted))
            }
            Self::Direction(wanted) => wanted == if runs_back(element) { "rtl" } else { "ltr" },
            Self::Tag(tag) | Self::Part(tag) => element.is(tag),
            Self::Id(id) => element.attribute("id").as_deref() == Some(id),
            Self::Class(class) => element.has_class(class),
            Self::Attribute(name, how, wanted, folded) => {
                let held = element.attribute(name).map(|held| match folded {
                    true => held.to_ascii_lowercase(),
                    false => held,
                });
                held.is_some_and(|held| match how {
                    '=' => held == *wanted,
                    '|' => {
                        let rest = held.strip_prefix(wanted.as_str());
                        rest.is_some_and(|rest| rest.is_empty() || rest.starts_with('-'))
                    }
                    '^' | '$' | '*' if wanted.is_empty() => false,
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
                of,
            } => {
                let place = match of.all.is_empty() {
                    _ if lenient && of.stateful => return true,
                    true => element.place(*end, *typed),
                    false => match among(element, &of.all, *end, lenient) {
                        Some(place) => place,
                        None => return false,
                    },
                };
                let offset = place - first;
                match step {
                    0 => offset == 0,
                    step => offset % step == 0 && offset / step >= 0,
                }
            }
            Self::Root => element.is("html"),
            Self::Empty => element.is_empty(),
            Self::Flag(name) => element.flag(name),
            Self::Any(inner, wanted) => {
                let find = || {
                    inner
                        .all
                        .iter()
                        .any(|selector| selector.matches(element, lenient))
                };
                (lenient && inner.stateful)
                    || *wanted
                        == match inner.nested {
                            true => element.once(inner, lenient, find),
                            false => find(),
                        }
            }
        }
    }
}

fn has_has(tokens: &[Token]) -> bool {
    tokens.iter().any(|token| match token {
        Token::Function(name, inner) => name == "has" || has_has(inner),
        _ => false,
    })
}

fn tagged(tokens: &[Token], index: usize) -> bool {
    let before = index.checked_sub(2).and_then(|at| tokens.get(at));
    matches!(before, Some(Token::Delim('|' | '&' | '\0')))
}

fn holds_parent(tokens: &[Token]) -> bool {
    tokens.iter().any(|token| match token {
        Token::Delim('&') => true,
        Token::Function(_, inner) => holds_parent(inner),
        _ => false,
    })
}

pub fn closest<E: Element>(element: E, name: &str) -> Option<String> {
    let up = std::iter::successors(Some(element), |at| at.parent());
    up.into_iter().find_map(|at| at.attribute(name))
}

fn speaks(held: &str, wanted: &str) -> bool {
    let (held, wanted) = (held.to_ascii_lowercase(), wanted.to_ascii_lowercase());
    match wanted.strip_prefix("*-") {
        Some(rest) => held.split('-').skip(1).any(|part| part == rest),
        None => {
            let rest = held.strip_prefix(&wanted);
            wanted == "*" || rest.is_some_and(|rest| rest.is_empty() || rest.starts_with('-'))
        }
    }
}

fn among<E: Element>(element: E, of: &[Selector], end: bool, lenient: bool) -> Option<i64> {
    let fits = |at: &E| of.iter().any(|selector| selector.matches(*at, lenient));
    let step = |at: &E| if end { at.next() } else { at.previous() };
    let line = std::iter::successors(Some(element).filter(fits), step);
    let count = line.take_while(|at| at.spend(1)).filter(fits).count();
    i64::try_from(count).ok().filter(|count| *count > 0)
}

fn generated(token: &Token) -> Option<Generated> {
    match token {
        Token::Ident(name) if name == "before" => Some(Generated::Before),
        Token::Ident(name) if name == "after" => Some(Generated::After),
        Token::Ident(name) if name == "placeholder" || name == "-webkit-input-placeholder" => {
            Some(Generated::Placeholder)
        }
        Token::Ident(name) if name == "marker" => Some(Generated::Marker),
        Token::Ident(name) if name == "backdrop" => Some(Generated::Backdrop),
        Token::Ident(name) if name == "selection" => Some(Generated::Selection),
        Token::Ident(name) if name == "first-letter" => Some(Generated::FirstLetter),
        Token::Ident(name) if name == "first-line" => Some(Generated::FirstLine),
        _ => None,
    }
}

fn attribute(tokens: &[Token]) -> Result<Test, String> {
    let mut words: Vec<&Token> = super::tokens::words(tokens);
    let apart = |pair: &[Token]| pair == [Token::Space, Token::Delim('=')];
    let halved = |three: &[Token]| matches!(three[0], Token::Delim(_)) && apart(&three[1..]);
    let bad = || "an attribute selector is [name] or [name=\"value\"]".to_owned();
    if tokens.windows(3).any(halved) {
        return Err(bad());
    }
    if let Some(Token::Delim('|')) = words.first() {
        words.remove(0);
    } else if let [Token::Delim('*'), Token::Delim('|'), _, ..] = words.as_slice() {
        words.drain(..2);
    }
    let Some(Token::Ident(name)) = words.first() else {
        return Err(bad());
    };
    let (how, rest) = match &words[1..] {
        [] => return Ok(Test::Attribute(name.clone(), ' ', String::new(), false)),
        [Token::Delim('='), rest @ ..] => ('=', rest),
        [
            Token::Delim(how @ ('^' | '$' | '*' | '~' | '|')),
            Token::Delim('='),
            rest @ ..,
        ] => (*how, rest),
        _ => return Err(bad()),
    };
    let (wanted, folded) = match rest {
        [wanted] => (*wanted, false),
        [wanted, Token::Ident(flag)] if flag.eq_ignore_ascii_case("i") => (*wanted, true),
        _ => return Err(bad()),
    };
    let wanted = match wanted {
        Token::Text(text) | Token::Ident(text) if folded => text.to_ascii_lowercase(),
        Token::Text(text) | Token::Ident(text) => text.clone(),
        _ => return Err(bad()),
    };
    Ok(Test::Attribute(name.clone(), how, wanted, folded))
}

const NEVER: &str = "target autofill -webkit-autofill fullscreen -webkit-full-screen playing paused muted seeking buffering stalled volume-locked picture-in-picture host current past future popover-open window-inactive active-view-transition target-current target-before target-after interest-source interest-target xr-overlay corner-present";

fn pseudo_class(token: &Token, within: Option<&Selectors>) -> Result<(Test, u32), String> {
    let nth = |step, first, end, typed| Test::Nth {
        step,
        first,
        end,
        typed,
        of: Selectors::default(),
    };
    let only = |typed| {
        let ends = vec![nth(0, 1, false, typed), nth(0, 1, true, typed)];
        let both = Selector {
            parts: vec![(Combinator::Descendant, ends)],
            ..Selector::default()
        };
        Test::Any(Group::of(vec![both]), true)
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
            "only-child" => only(false),
            "only-of-type" => only(true),
            "-webkit-any-link" => Test::Flag("any-link"),
            "defined" => Test::Any(Selectors::default(), false),
            name if NEVER.split(' ').any(|never| never == name) => {
                Test::Any(Selectors::default(), true)
            }
            "root" | "scope" => Test::Root,
            "empty" => Test::Empty,
            name => match FLAGS.iter().find(|flag| **flag == name) {
                Some(flag) => Test::Flag(flag),
                None => return unknown(),
            },
        },
        Token::Function(name, args) => match name.as_str() {
            "nth-child" | "nth-last-child" | "nth-of-type" | "nth-last-of-type" => {
                let word = args.iter().position(|token| is_word(token, "of"));
                let (step, first) = steps(&args[..word.unwrap_or(args.len())])?;
                let mut test = nth(step, first, name.contains("last"), name.ends_with("type"));
                let mut weight = 100;
                if let (Some(word), Test::Nth { of, .. }) = (word, &mut test) {
                    if name.ends_with("type") {
                        return Err(format!(":{name}() takes no 'of'"));
                    }
                    *of = Selector::list_within(trimmed(&args[word + 1..]), within)?;
                    weight = of.weight.saturating_add(weight);
                }
                return Ok((test, weight));
            }
            "not" | "is" | "where" | "-webkit-any" => {
                let inner = Selector::list_within(trimmed(args), within)?;
                let weight = if name == "where" { 0 } else { inner.weight };
                return Ok((Test::Any(inner, name != "not"), weight));
            }
            "has" => {
                if trimmed(args).is_empty() || has_has(args) {
                    return Err(":has() takes selectors without another :has()".into());
                }
                let inner = Selector::relative(trimmed(args), within)?;
                let weight = inner.weight;
                return Ok((Test::Has(inner), weight));
            }
            "lang" => {
                let [Token::Ident(name)] = trimmed(args) else {
                    return Err(":lang() takes one language, for example :lang(de)".to_owned());
                };
                Test::Lang(name.clone())
            }
            "dir" => Test::Direction(print(args)),
            "host" | "host-context" | "state" | "active-view-transition-type" => {
                Test::Any(Selectors::default(), true)
            }
            _ => return unknown(),
        },
        _ => return unknown(),
    };
    Ok((test, 100))
}

fn is_word(token: &Token, wanted: &str) -> bool {
    matches!(token, Token::Ident(word) if word.eq_ignore_ascii_case(wanted))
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
