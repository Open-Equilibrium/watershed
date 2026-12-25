use std::collections::{HashMap, HashSet, VecDeque};
use std::hash::Hash;

use crate::text_diff::{Op, ops};

#[derive(Default)]
pub(crate) struct Unit {
    pub(crate) id: Option<String>,
    pub(crate) content: Option<String>,
    pub(crate) is_text: bool,
}

impl Unit {
    pub(crate) fn is_blank(&self) -> bool {
        self.is_text && self.content.is_none()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Moved {
    pub(crate) up: bool,
    pub(crate) below: Option<usize>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Placed {
    pub(crate) old: Option<usize>,
    pub(crate) new: Option<usize>,
    pub(crate) moved: Option<Moved>,
    pub(crate) joined: bool,
}

struct Matching {
    old_of: Vec<Option<usize>>,
    taken: Vec<bool>,
}

impl Matching {
    fn by<K: Eq + Hash>(
        &mut self,
        (old, new): (&[Unit], &[Unit]),
        key: impl Fn(&Unit) -> Option<K>,
    ) {
        let mut known: HashMap<K, VecDeque<usize>> = HashMap::new();
        for (at, unit) in old.iter().enumerate() {
            if !self.taken[at]
                && let Some(key) = key(unit)
            {
                known.entry(key).or_default().push_back(at);
            }
        }
        for (at, unit) in new.iter().enumerate() {
            if self.old_of[at].is_none()
                && let Some(key) = key(unit)
                && let Some(old) = known.get_mut(&key).and_then(VecDeque::pop_front)
            {
                self.old_of[at] = Some(old);
                self.taken[old] = true;
            }
        }
    }
}

fn matched(old: &[Unit], new: &[Unit]) -> Matching {
    let mut matching = Matching {
        old_of: vec![None; new.len()],
        taken: vec![false; old.len()],
    };
    matching.by((old, new), |unit| {
        Some((unit.id.clone()?, unit.content.clone()?))
    });
    matching.by((old, new), |unit| unit.content.clone());
    matching.by((old, new), |unit| {
        unit.id.clone().filter(|_| !unit.is_blank())
    });
    matching
}

pub(crate) fn placed(old: &[Unit], new: &[Unit]) -> Vec<Placed> {
    let Matching { old_of, taken } = matched(old, new);
    let before: Vec<usize> = (0..old.len()).collect();
    let after = old_of.iter().enumerate();
    let after: Vec<usize> = after
        .map(|(at, was)| was.unwrap_or(old.len() + at))
        .collect();
    let stays: HashSet<usize> = ops(&before, &after)
        .into_iter()
        .filter_map(|(op, was)| (op == Op::Same).then_some(was))
        .collect();
    let mut new_of = vec![None; old.len()];
    let mut moved = vec![false; new.len()];
    for (at, was) in old_of.iter().enumerate() {
        match was {
            Some(was) if stays.contains(was) => new_of[*was] = Some(at),
            Some(_) => moved[at] = true,
            None => {}
        }
    }
    let mut stood_above = Vec::with_capacity(old.len());
    let mut removed: HashMap<Option<usize>, Vec<usize>> = HashMap::new();
    let (mut above, mut count) = (None, 0);
    for (at, unit) in old.iter().enumerate() {
        stood_above.push(count);
        if new_of[at].is_some() {
            above = new_of[at];
            count += 1;
        } else if !taken[at] && !unit.is_blank() {
            removed.entry(above).or_default().push(at);
        }
    }
    let mut found = Vec::with_capacity(old.len().max(new.len()));
    let mut remove = |after: Option<usize>, found: &mut Vec<Placed>| {
        let gone = removed.remove(&after).unwrap_or_default().into_iter();
        found.extend(gone.map(|old| Placed {
            old: Some(old),
            new: None,
            moved: None,
            joined: false,
        }));
    };
    remove(None, &mut found);
    let mut stands_above = 0;
    for (at, old_at) in old_of.iter().enumerate() {
        let moved = old_at.filter(|_| moved[at]).map(|from| Moved {
            up: stands_above < stood_above[from],
            below: (0..from).rev().find(|above| !old[*above].is_blank()),
        });
        found.push(Placed {
            old: *old_at,
            new: Some(at),
            moved,
            joined: false,
        });
        if old_at.is_some() && moved.is_none() {
            stands_above += 1;
            remove(Some(at), &mut found);
        }
    }
    join(&mut found, old, new);
    found
}

fn join(found: &mut [Placed], old: &[Unit], new: &[Unit]) {
    let is_text = |placed: &Placed| {
        let old = placed.old.map(|at| &old[at]);
        old.or(placed.new.map(|at| &new[at]))
            .is_some_and(|unit| unit.is_text)
    };
    let follows = |last: &Placed, next: &Placed| match (last.moved, next.moved) {
        (Some(_), Some(moved)) => moved.below == last.old,
        (None, None) => {
            last.old.is_some() == next.old.is_some()
                && last.new.is_some() == next.new.is_some()
                && (last.old.is_none() || last.new.is_none())
        }
        _ => false,
    };
    let mut last: Option<Placed> = None;
    for placed in found {
        if placed.new.is_some_and(|at| new[at].is_blank()) {
            continue;
        }
        placed.joined =
            is_text(placed) && last.is_some_and(|last| is_text(&last) && follows(&last, placed));
        last = Some(*placed);
    }
}
