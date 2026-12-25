use super::cascade::Pass;
use super::computed::{Computed, is_word};
use super::elements::At;
use super::selector::Element;
use super::sheet::{Declaration, is_wide};
use super::styles::{Match, settled};
use super::tokens::Token;
use super::value::Context;
use super::variables::{Expansion, Facts, Variables, keep, registered_first, uses_variable};
use crate::AppError;
use crate::error::run;
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

const VARIABLE: usize = 20;
const FONT: [&str; 5] = ["em", "ex", "ch", "cap", "ic"];
const ROOT: [&str; 5] = ["rem", "rex", "rch", "rcap", "ric"];

pub type Fixed = BTreeMap<String, Option<Rc<Vec<Token>>>>;
pub type Lost = &'static [&'static str];
pub type Needs = BTreeMap<String, Need>;

#[derive(Default)]
pub struct Need {
    font: bool,
    pub line: bool,
    names: BTreeSet<String>,
}

pub struct Settled {
    pub all: Rc<Variables>,
    pub needs: Needs,
}

pub struct Expanded {
    pub value: Result<Option<Vec<Token>>, String>,
    pub steps: usize,
    pub unknown: Option<String>,
    read: BTreeSet<String>,
}

impl Need {
    fn of(read: &BTreeSet<String>, needs: &Needs) -> Self {
        let mut all = Self::default();
        for need in read.iter().filter_map(|name| needs.get(name)) {
            all.font = true;
            all.line |= need.line;
            all.names.extend(need.names.iter().cloned());
        }
        all
    }

    fn measure(&mut self, value: &[Token], is_root: bool) {
        for token in value {
            if let Token::Dimension(_, unit) = token {
                let unit = unit.to_ascii_lowercase();
                let line = unit == "lh" || is_root && unit == "rlh";
                let font = FONT.contains(&unit.as_str());
                self.line |= line;
                self.font |= line || font || is_root && ROOT.contains(&unit.as_str());
            }
            self.measure(token.inner(), is_root);
        }
    }
}

impl Pass<'_, '_> {
    pub fn variables(
        &mut self,
        matched: &[Match],
        parent: &Computed,
        context: &Context,
        fixed: &Fixed,
    ) -> Result<Settled, AppError> {
        let declared = matched
            .iter()
            .filter(|held| held.declaration.name.starts_with("--"));
        let set = settled(declared);
        let resets = self.open.registered.iter().any(|(name, known)| {
            let missing = || !parent.variables.contains_key(*name);
            !known.inherits || known.initial.is_some() && missing()
        });
        let glides = self.gliding.given.get(&(self.at, self.part)).cloned();
        if set.is_empty() && !resets && glides.is_none() {
            return Ok(Settled {
                all: parent.variables.clone(),
                needs: Needs::new(),
            });
        }
        let first = set.values().next().map(|held| &***held);
        self.spend(
            VARIABLE * (parent.variables.len() + set.len() + self.open.registered.len()),
            first,
        )?;
        let mut raw = (*parent.variables).clone();
        for (name, known) in &self.open.registered {
            if let Some(initial) = &known.initial
                && (!known.inherits || !raw.contains_key(*name))
            {
                raw.insert((*name).into(), initial.clone());
            }
        }
        for (name, held) in &set {
            self.spend(held.cost, Some(held))?;
            raw.insert((*name).into(), Rc::new(held.value.clone()));
        }
        let glides = glides.unwrap_or_default();
        raw.extend(glides.iter().cloned());
        let mut own = raw.clone();
        let mut needs = Needs::new();
        for (name, value) in fixed {
            keep(&mut raw, name, value.clone());
            keep(&mut own, name, value.clone());
        }
        let mut unknowns = Vec::new();
        for name in registered_first(&set, |name| self.open.registered.contains_key(name)) {
            let held = set[name];
            if fixed.contains_key(name) || glides.iter().any(|(glided, _)| **glided == *name) {
                continue;
            }
            let registered = self.open.registered.get(name);
            let wide =
                is_wide(&held.value).filter(|word| *word != "initial" || registered.is_some());
            if let Some(word) = wide {
                let inherits = registered.is_none_or(|known| known.inherits);
                let kept = word == "inherit" || (word != "initial" && inherits);
                let initial = registered.and_then(|known| known.initial.clone());
                let found = match kept {
                    true => parent.variables.get(name).cloned(),
                    false => initial,
                };
                keep(&mut own, name, found.clone());
                if registered.is_some() {
                    keep(&mut raw, name, found);
                }
                continue;
            }
            let expanded = self.expanded(&raw, Some(name), &held.value);
            self.spend(expanded.steps, Some(held))?;
            let value = expanded
                .value
                .map_err(|message| run(format!("{}: {name}: {message}", held.place)))?;
            if let Some(unknown) = expanded.unknown {
                unknowns.push(format!("{}: {name}: {unknown}", held.place));
            }
            let initial = held.value.len() == 1 && is_word(&held.value, "initial");
            let value = value.filter(|_| !initial);
            let mut need = Need::of(&expanded.read, &needs);
            if let (Some(known), Some(value)) = (registered, &value)
                && known.is_typed()
            {
                need.measure(value, parent.id == usize::MAX);
            }
            if need.font {
                need.names.insert(name.to_owned());
                needs.insert(name.to_owned(), need);
            }
            let found = match registered {
                Some(known) => known.settled(value, parent.variables.get(name), context),
                None => value.map(Rc::new),
            };
            keep(&mut own, name, found.clone());
            if registered.is_some() {
                keep(&mut raw, name, found);
            }
        }
        unknowns.into_iter().for_each(|note| self.note(note));
        Ok(Settled {
            all: Rc::new(own),
            needs,
        })
    }

    pub fn expanded(
        &self,
        variables: &Variables,
        within: Option<&str>,
        value: &[Token],
    ) -> Expanded {
        let at = At(self.elements, self.at);
        let ahead = at.place(false, false);
        let facts = Facts {
            attribute: &|name| at.attribute(name),
            place: ahead,
            count: ahead + at.place(true, false) - 1,
            screen: self.screen,
            open: &self.open,
        };
        let mut expansion = Expansion::new(variables, within, facts);
        let value = expansion.whole(value);
        let (steps, read) = (expansion.steps(), std::mem::take(&mut expansion.read));
        Expanded {
            value,
            steps,
            read,
            unknown: expansion.unknown(),
        }
    }

    pub fn held_by_font(
        &mut self,
        declared: &[&Match],
        parent: &Computed,
        settled: &Settled,
        fixed: &mut Fixed,
    ) -> Result<Lost, AppError> {
        if settled.needs.is_empty() {
            return Ok(&[]);
        }
        let declared: Vec<&Declaration> = declared.iter().map(|held| &*held.declaration).collect();
        let early = |held: &&&Declaration| {
            let name = held.name.as_str();
            let looks = name.starts_with("font") && name != "font-size";
            looks || matches!(name, "zoom" | "color" | "color-scheme")
        };
        for held in declared.iter().filter(early) {
            for name in self.needed(held, settled)?.names {
                let value = settled.all.get(name.as_str()).cloned();
                fixed.insert(name, value);
            }
        }
        let sizes = |held: &&&Declaration| matches!(held.name.as_str(), "font" | "font-size");
        let last = declared.iter().rev().find(sizes);
        let Some(held) = last.filter(|held| held.name == "font-size") else {
            return Ok(&[]);
        };
        let need = self.needed(held, settled)?;
        self.lose(&need, parent, fixed);
        Ok(match need.font {
            true => &["font-size", "font-size-kind"],
            false => &[],
        })
    }

    pub fn held_by_line(
        &mut self,
        declared: &[&Match],
        parent: &Computed,
        settled: &Settled,
        fixed: &mut Fixed,
    ) -> Result<Lost, AppError> {
        if !settled.needs.values().any(|need| need.line) {
            return Ok(&[]);
        }
        let mut declared = declared.iter().rev().map(|held| &*held.declaration);
        let last = declared.find(|held| matches!(held.name.as_str(), "font" | "line-height"));
        let Some(held) = last.filter(|held| held.name == "line-height") else {
            return Ok(&[]);
        };
        let need = self.needed(held, settled)?;
        if !need.line {
            return Ok(&[]);
        }
        self.lose(&need, parent, fixed);
        Ok(&["line-height"])
    }

    fn needed(&mut self, held: &Declaration, settled: &Settled) -> Result<Need, AppError> {
        if !uses_variable(&held.value) {
            return Ok(Need::default());
        }
        let found = self.expanded(&settled.all, None, &held.value);
        self.spend(found.steps, Some(held))?;
        Ok(Need::of(&found.read, &settled.needs))
    }

    fn lose(&self, need: &Need, parent: &Computed, fixed: &mut Fixed) {
        for name in &need.names {
            let known = self.open.registered.get(name.as_str());
            let above = parent.variables.get(name.as_str());
            fixed.insert(name.clone(), known.and_then(|known| known.unset(above)));
        }
    }
}
