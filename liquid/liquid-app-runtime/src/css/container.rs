use super::cascade::Around;
use super::condition::Condition;
use super::media::{Feature, Measure, Screen, sized};
use super::open::Open;
use super::tokens::{Token, cost, print, split, trimmed, words};
use super::value::Context;
use super::variables::Variables;
use std::rc::Rc;

#[derive(Clone, Debug)]
pub enum Query {
    Size(Feature),
    Style(String, Option<Vec<Token>>),
}

#[derive(Debug)]
pub struct Container {
    name: Option<String>,
    condition: Condition<Query>,
    pub cost: usize,
}

#[derive(Clone, Debug)]
pub struct Held {
    pub names: Vec<String>,
    pub sides: (bool, bool),
    pub vertical: bool,
    pub size: (f64, f64),
    pub variables: Rc<Variables>,
}

impl Container {
    pub fn read(tokens: &[Token]) -> Result<Self, String> {
        let (name, rest) = match tokens {
            [Token::Ident(name), rest @ ..] if name != "not" => (Some(name.clone()), rest),
            rest => (None, rest),
        };
        let condition = match trimmed(rest) {
            [] if name.is_some() => Condition::Always(true),
            rest => Condition::read(rest, &leaf)?,
        };
        Ok(Self {
            name,
            condition,
            cost: cost(tokens),
        })
    }

    fn needs(&self, vertical: bool) -> (bool, bool) {
        let (mut across, mut down) = (false, false);
        self.condition.leaves(&mut |query| {
            if let Query::Size(feature) = query {
                match feature.turned(vertical) {
                    Feature::Size(Measure::Width, ..) => across = true,
                    Feature::Size(Measure::Height, ..) => down = true,
                    _ => (across, down) = (true, true),
                }
            }
        });
        (across, down)
    }

    pub fn holds(&self, around: &Around) -> bool {
        let fits = |held: &&Held| {
            let (across, down) = self.needs(held.vertical);
            let named = self
                .name
                .as_ref()
                .is_none_or(|name| held.names.contains(name));
            named && (!across || held.sides.0) && (!down || held.sides.1)
        };
        let Some(held) = around.containers.iter().rev().find(fits) else {
            return false;
        };
        let screen = Screen {
            width: held.size.0,
            height: held.size.1,
            scale: 1.0,
            dark: false,
            reduced: false,
            contrast: false,
            inverted: false,
        };
        self.condition.holds(&|query| match query {
            Query::Size(feature) => feature.turned(held.vertical).holds(screen),
            Query::Style(name, wanted) => {
                same(&held.variables, name, wanted.as_deref(), around.open)
            }
        })
    }
}

pub fn same(variables: &Variables, name: &str, wanted: Option<&[Token]>, open: &Open) -> bool {
    let known = open.registered.get(name);
    let known = known.zip(wanted);
    let known =
        known.and_then(|(known, wanted)| known.computed(trimmed(wanted), &Context::default()));
    let wanted = known.as_deref().or(wanted);
    match (variables.get(name), wanted) {
        (held, None) => held.is_some(),
        (Some(held), Some(wanted)) => trimmed(held) == trimmed(wanted),
        (None, Some(_)) => false,
    }
}

pub fn style(inner: &[Token]) -> Result<Condition<Query>, String> {
    let halves = split(inner, &Token::Colon);
    match halves.as_slice() {
        [[Token::Ident(name)]] if name.starts_with("--") => {
            Ok(Condition::Leaf(Query::Style(name.clone(), None)))
        }
        [[Token::Ident(name)], value] if name.starts_with("--") => Ok(Condition::Leaf(
            Query::Style(name.clone(), Some(value.to_vec())),
        )),
        _ => Err("style() compares a custom property, for example style(--wide: 1)".into()),
    }
}

fn leaf(token: &Token) -> Result<Condition<Query>, String> {
    const HINT: &str = "use (min-width: …), (width >= …) or style(--name: value)";
    match token {
        Token::Group('(', inner) => {
            let found = sized(inner, false)?;
            let found = found.or_else(|| upright(inner));
            let found = found
                .ok_or_else(|| format!("@container ({}) is not supported; {HINT}", print(inner)))?;
            Ok(found.map(&Query::Size))
        }
        Token::Function(name, inner) if name == "style" => style(trimmed(inner)),
        other => Err(format!("@container cannot read {other}; {HINT}")),
    }
}

fn upright(inner: &[Token]) -> Option<Condition<Feature>> {
    let tall = Condition::Leaf(Feature::Size(Measure::Ratio, '<', true, 1.0));
    match words(inner).as_slice() {
        [Token::Ident(name), Token::Colon, Token::Ident(way)] if name == "orientation" => {
            match way.as_str() {
                "portrait" => Some(tall),
                "landscape" => Some(Condition::Not(Box::new(tall))),
                _ => None,
            }
        }
        _ => None,
    }
}
