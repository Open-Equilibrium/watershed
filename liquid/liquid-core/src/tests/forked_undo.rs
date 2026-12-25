use std::collections::HashSet;

use super::wander::Dice;
use super::*;
use crate::{Cell, RowId, SectionEdit};

const VALUES: [&str; 4] = ["Open", "Here", "There", "Settled"];

#[derive(Clone, Debug, PartialEq)]
enum Wrote {
    Value(usize, String),
    Word(String),
    Cut(String),
}

type Shown = (Vec<String>, Vec<String>);

struct Step {
    action: ActionId,
    wrote: Wrote,
    seen: HashSet<usize>,
}

struct Device {
    workspace: Workspace<Flaky>,
    seen: HashSet<usize>,
}

struct Fleet {
    devices: Vec<Device>,
    steps: Vec<Step>,
    page: PageId,
    text: BlockId,
    table: BlockId,
    field: FieldId,
    rows: Vec<RowId>,
    named: bool,
}

fn sent(from: &mut Workspace<Flaky>, to: &mut Workspace<Flaky>) {
    let mut documents = HashSet::new();
    let mut new = from.store.inner.history(None, usize::MAX).unwrap();
    new.retain(|action| to.store.inner.action(&action.id).unwrap().is_none());
    for action in new.iter().rev() {
        let mut writes = Vec::new();
        for (document, _) in &action.changes {
            if documents.insert(document) {
                let known = to.store.inner.chunks(document).unwrap_or_default();
                let mut chunks = from.store.inner.chunks(document).unwrap();
                chunks.retain(|chunk| !known.contains(chunk));
                writes.extend(chunks.into_iter().map(|chunk| crate::Write::Append {
                    document: document.clone(),
                    chunk,
                }));
            }
        }
        let commit = Commit {
            action,
            writes,
            index: Vec::new(),
            redact: Vec::new(),
        };
        to.store.commit(&commit).unwrap();
    }
    to.docs.clear();
}

fn words(text: &str) -> Vec<String> {
    text.split_whitespace().map(str::to_owned).collect()
}

impl Fleet {
    fn new(devices: usize) -> Self {
        let mut first = Workspace::create(PersonId::new("benni"), Flaky::default()).unwrap();
        let (_, page) = new_page(&mut first);
        let (text, _) = add_text(&mut first, &page, None, "Beds ");
        let table = commands::table_on(&mut first, &page, "Tasks");
        let field = first.database(&table).unwrap().unwrap().fields[0]
            .id
            .clone();
        let rows = (0..3).map(|_| {
            let add = Mutation::AddRow {
                block: table.clone(),
                place: Place::Last,
                cells: vec![(field.clone(), Cell::Text(VALUES[0].into()))],
            };
            match created(&mut first, add) {
                Created::Row(row) => row,
                _ => panic!("a row"),
            }
        });
        let rows = rows.collect();
        let rename = Mutation::RenameField {
            block: table.clone(),
            field: field.clone(),
            name: VALUES[0].into(),
        };
        apply(&mut first, rename).unwrap();
        let base = first.store.inner;
        let devices = (0..devices).map(|_| Device {
            workspace: Workspace::open(Flaky {
                inner: base.clone(),
                ..Flaky::default()
            })
            .unwrap(),
            seen: HashSet::new(),
        });
        Self {
            devices: devices.collect(),
            steps: Vec::new(),
            page,
            text,
            table,
            field,
            rows,
            named: false,
        }
    }

    fn words(&mut self, on: usize) -> Vec<String> {
        let workspace = &mut self.devices[on].workspace;
        words(&text_of(workspace, &self.page, &self.text).unwrap())
    }

    fn values(&mut self, on: usize) -> Vec<String> {
        let workspace = &mut self.devices[on].workspace;
        let rows = self.rows.iter();
        let mut values: Vec<String> = rows
            .map(|row| workspace.row_title(&self.table, row).unwrap())
            .collect();
        if self.named {
            let read = workspace.database(&self.table).unwrap().unwrap();
            values.push(read.fields[0].name.clone());
        }
        values
    }

    fn write(&mut self, on: usize, wrote: Wrote, dice: &mut Dice) {
        let known = self.words(on);
        let start = |before: usize| {
            let before = known[..before].iter();
            1 + before.map(|word| word.len() + 1).sum::<usize>()
        };
        let edit = |edit| Mutation::EditSection {
            page: self.page.clone(),
            block: self.text.clone(),
            edits: vec![edit],
        };
        let mutation = match &wrote {
            Wrote::Value(row, value) if *row == self.rows.len() => Mutation::RenameField {
                block: self.table.clone(),
                field: self.field.clone(),
                name: value.clone(),
            },
            Wrote::Value(row, value) => Mutation::SetCell {
                block: self.table.clone(),
                row: self.rows[*row].clone(),
                field: self.field.clone(),
                value: Cell::Text(value.clone()),
            },
            Wrote::Word(word) => edit(SectionEdit::Splice {
                at: start(dice.below(known.len() + 1)),
                delete: 0,
                insert: format!("{word} "),
            }),
            Wrote::Cut(word) => edit(SectionEdit::Splice {
                at: start(known.iter().position(|known| known == word).unwrap()),
                delete: word.len() + 1,
                insert: String::new(),
            }),
        };
        let device = &mut self.devices[on];
        let applied = match apply(&mut device.workspace, mutation) {
            Err(Error::NoChange) if matches!(wrote, Wrote::Value(..)) => return,
            applied => applied.unwrap(),
        };
        let step = self.steps.len();
        self.steps.push(Step {
            action: applied.action,
            wrote,
            seen: device.seen.clone(),
        });
        device.seen.insert(step);
    }

    fn some_write(&mut self, on: usize, dice: &mut Dice) {
        let known = self.words(on);
        let wrote = match dice.below(6) {
            0 | 1 => Wrote::Word(format!("w{}", self.steps.len())),
            2 if known.len() > 1 => Wrote::Cut(dice.one_of(&known[1..]).unwrap().clone()),
            _ => {
                let value = (*dice.one_of(&VALUES).unwrap()).to_owned();
                Wrote::Value(dice.below(self.rows.len() + usize::from(self.named)), value)
            }
        };
        self.write(on, wrote, dice);
    }

    fn meet(&mut self, from: usize, to: usize) {
        if from != to {
            let mut device = self.devices.remove(from);
            let other = &mut self.devices[to - usize::from(to > from)];
            sent(&mut device.workspace, &mut other.workspace);
            other.seen.extend(device.seen.iter().copied());
            device.workspace.docs.clear();
            self.devices.insert(from, device);
        }
    }

    fn newest(&self, among: &HashSet<usize>) -> Vec<usize> {
        let seen = |step: &usize| {
            among
                .iter()
                .any(|other| self.steps[*other].seen.contains(step))
        };
        among.iter().copied().filter(|step| !seen(step)).collect()
    }

    fn values_of(&self, row: usize, steps: impl Iterator<Item = usize>) -> HashSet<String> {
        let values = steps.filter_map(|step| match &self.steps[step].wrote {
            Wrote::Value(on, value) if *on == row => Some(value.clone()),
            _ => None,
        });
        values.collect()
    }

    fn standing(&self, row: usize, undone: &HashSet<usize>) -> HashSet<String> {
        let writes =
            |step: &usize| matches!(&self.steps[*step].wrote, Wrote::Value(on, _) if *on == row);
        let rest = (0..self.steps.len()).filter(|step| !undone.contains(step) && writes(step));
        let mut found = self.values_of(row, self.newest(&rest.collect()).into_iter());
        if found.is_empty() {
            found.insert(VALUES[0].to_owned());
        }
        found
    }

    fn written_by_both(&self, row: usize, undone: &HashSet<usize>) -> bool {
        let kept = (0..self.steps.len()).filter(|step| !undone.contains(step));
        if self.values_of(row, kept).is_empty() {
            return false;
        }
        let taken = self.values_of(row, undone.iter().copied());
        !taken.is_disjoint(&self.standing(row, undone))
    }

    fn may_hold(&self, row: usize, held: &str, undone: &HashSet<usize>) -> HashSet<String> {
        let stand = self.standing(row, undone);
        if self.written_by_both(row, undone) {
            let kept = (0..self.steps.len()).filter(|step| !undone.contains(step));
            let mut found = self.values_of(row, kept);
            found.insert(VALUES[0].to_owned());
            return found;
        }
        if stand.contains(held) {
            return HashSet::from([held.to_owned()]);
        }
        stand
    }

    fn undone_among(&self, wrote: &Wrote, undone: &HashSet<usize>) -> Vec<bool> {
        let steps = self.steps.iter().enumerate();
        let same = steps.filter(|(_, step)| step.wrote == *wrote);
        same.map(|(step, _)| undone.contains(&step)).collect()
    }

    fn cut_by_both(&self, word: &str, undone: &HashSet<usize>) -> bool {
        let cuts = self.undone_among(&Wrote::Cut(word.to_owned()), undone);
        cuts.contains(&true) && cuts.contains(&false)
    }

    fn reads(&self, word: &str, undone: &HashSet<usize>) -> Option<bool> {
        let typed = self.undone_among(&Wrote::Word(word.to_owned()), undone);
        if typed.contains(&true) {
            return Some(false);
        }
        let cuts = self.undone_among(&Wrote::Cut(word.to_owned()), undone);
        (!self.cut_by_both(word, undone)).then(|| !cuts.contains(&false))
    }

    fn known(&self, (mut values, mut text): Shown, undone: &HashSet<usize>) -> Shown {
        for (row, value) in values.iter_mut().enumerate() {
            if self.written_by_both(row, undone) {
                value.clear();
            }
        }
        text.retain(|word| !self.cut_by_both(word, undone));
        (values, text)
    }

    fn shown(&mut self, on: usize) -> Shown {
        (self.values(on), self.words(on))
    }

    fn is_renamed_since(&self, shown: &str, undone: &HashSet<usize>) -> bool {
        let row = self.rows.len();
        let renames = (0..self.steps.len())
            .filter(|step| matches!(self.steps[*step].wrote, Wrote::Value(on, _) if on == row));
        let renames: HashSet<usize> = renames.collect();
        let taken: Vec<usize> = renames.intersection(undone).copied().collect();
        let newest = self.newest(&renames);
        let is_shown = |step: &usize| {
            newest.contains(step) && self.steps[*step].wrote == Wrote::Value(row, shown.to_owned())
        };
        let mut stay = renames.difference(undone);
        self.named
            && !taken.is_empty()
            && stay.any(|step| {
                let seen = &self.steps[*step].seen;
                is_shown(step) || taken.iter().any(|taken| seen.contains(taken))
            })
    }

    fn undone_elsewhere(
        &mut self,
        order: impl Iterator<Item = usize>,
        ids: &[ActionId],
    ) -> (Shown, Result<ActionId, Error>) {
        let mut met = order.map(|on| {
            let store = Flaky {
                inner: self.devices[on].workspace.store.inner.clone(),
                ..Flaky::default()
            };
            Workspace::open(store).unwrap()
        });
        let mut workspace = met.next().unwrap();
        for mut other in met {
            sent(&mut other, &mut workspace);
        }
        let done = workspace.revert(&Actor::Person(PersonId::new("benni")), ids);
        self.devices.push(Device {
            workspace,
            seen: HashSet::new(),
        });
        let shown = self.shown(self.devices.len() - 1);
        self.devices.pop();
        (shown, done.map(|done| done.action))
    }

    fn wrong_in(
        &self,
        (held, now, read): (&[String], &[String], &[String]),
        (undone, texts_left): (&HashSet<usize>, bool),
    ) -> Option<String> {
        for (row, (held, now)) in held.iter().zip(now).enumerate() {
            let may = self.may_hold(row, held, undone);
            if !may.contains(now) {
                return Some(format!("row {row} holds {now}, not one of {may:?}"));
            }
        }
        let typed = self.steps.iter().filter_map(|step| match &step.wrote {
            Wrote::Word(word) => Some(word.as_str()),
            _ => None,
        });
        let known: Vec<&str> = typed.chain(["Beds"]).collect();
        if read.iter().any(|word| !known.contains(&word.as_str())) {
            return Some(format!("reads {read:?}"));
        }
        known.into_iter().find_map(|word| {
            let shown = read.iter().filter(|shown| *shown == word).count();
            let may = self.reads(word, undone);
            let of = |wrote: Wrote| self.undone_among(&wrote, undone).contains(&true);
            let may_stay = match may {
                Some(true) => of(Wrote::Cut(word.to_owned())),
                _ => of(Wrote::Word(word.to_owned())),
            };
            let is_other = may.is_some_and(|may| may != (shown == 1));
            let is_wrong = shown > 1 || is_other && !(texts_left && may_stay);
            is_wrong.then(|| format!("reads {read:?}, {word}: {may:?}"))
        })
    }

    fn undo(&mut self, undone: &HashSet<usize>) -> String {
        let count = self.devices.len();
        let ids = undone.iter().map(|step| self.steps[*step].action.clone());
        let ids: Vec<ActionId> = ids.collect();
        let (backwards, elsewhere) = self.undone_elsewhere((0..count).rev(), &ids);
        for from in 1..count {
            self.meet(from, 0);
        }
        let (values, text) = (self.values(0), self.words(0));
        let person = Actor::Person(PersonId::new("benni"));
        let done = self.devices[0].workspace.revert(&person, &ids);
        let texts_left = done.as_ref().is_ok_and(|done| done.left.texts > 0);
        let (now, read) = self.shown(0);
        for on in 1..count {
            self.meet(0, on);
        }
        let after: Vec<_> = (1..count).map(|on| self.shown(on)).collect();
        let told = |what: &str| {
            let steps = self.steps.iter().enumerate();
            let steps = steps.map(|(at, step)| {
                let mut seen: Vec<_> = step.seen.iter().collect();
                seen.sort();
                format!(
                    "{at} {:?} {} saw {seen:?}",
                    step.wrote,
                    undone.contains(&at)
                )
            });
            let steps: Vec<String> = steps.collect();
            format!(
                "{what}\n{done:?}\n{values:?} {text:?}\n{now:?} {read:?}\n{}",
                steps.join("\n")
            )
        };
        let mut wrong = String::new();
        if done == Err(Error::Conflict)
            && values
                .last()
                .is_some_and(|name| self.is_renamed_since(name, undone))
        {
            let before = (values.clone(), text.clone());
            if backwards != before || (now.clone(), read.clone()) != before {
                wrong = told("a refused undo changed something");
            }
            return wrong;
        }
        let same = |one: &Error, other: &Error| {
            one == other && matches!(one, Error::NoChange | Error::Conflict)
        };
        let is_same = match (&done, &elsewhere) {
            (Ok(_), Ok(_)) => true,
            (Err(one), Err(other)) => same(one, other),
            _ => false,
        };
        if !is_same {
            wrong = told(&format!("another order of arrival ends with {elsewhere:?}"));
        }
        let ours = (now.clone(), read.clone());
        if self.known(backwards.clone(), undone) != self.known(ours, undone) {
            wrong = told(&format!("another order of arrival shows {backwards:?}"));
        }
        for (now, read) in [(&now, &read), (&backwards.0, &backwards.1)] {
            if let Some(what) = self.wrong_in((&values, now, read), (undone, texts_left)) {
                wrong = told(&what);
            }
        }
        if let Some(shown) = after
            .iter()
            .find(|shown| **shown != (now.clone(), read.clone()))
        {
            wrong = told(&format!("another device shows {shown:?}"));
        }
        wrong
    }
}

#[derive(Default)]
struct Covered {
    values: usize,
    words: usize,
    cuts: usize,
    names: usize,
}

fn undone_on_many_devices(seed: u64, named: bool, covered: &mut Covered) -> String {
    let mut dice = Dice(seed);
    let mut fleet = Fleet::new(2 + dice.below(3));
    fleet.named = named;
    let count = fleet.devices.len();
    for _ in 0..4 + dice.below(14) {
        let on = dice.below(count);
        match dice.below(3) {
            0 => fleet.meet(dice.below(count), on),
            _ => fleet.some_write(on, &mut dice),
        }
    }
    let most = 1 + dice.below(4);
    let undone = (0..fleet.steps.len()).filter(|_| dice.below(4) < most);
    let undone: HashSet<usize> = undone.collect();
    if undone.is_empty() {
        return String::new();
    }
    for step in &undone {
        *match &fleet.steps[*step].wrote {
            Wrote::Value(row, _) if *row == fleet.rows.len() => &mut covered.names,
            Wrote::Value(..) => &mut covered.values,
            Wrote::Word(_) => &mut covered.words,
            Wrote::Cut(_) => &mut covered.cuts,
        } += 1;
    }
    fleet.undo(&undone)
}

#[test]
fn undo_leaves_nothing_of_what_it_takes_back_whatever_each_device_had_seen() {
    let mut covered = Covered::default();
    let late = [1774, 1808, 4974, 5813, 6284];
    for seed in (0..200).chain(late) {
        for named in [false, true] {
            let wrong = undone_on_many_devices(seed, named, &mut covered);
            assert!(wrong.is_empty(), "seed {seed}, names {named}: {wrong}");
        }
    }
    let Covered {
        values,
        words,
        cuts,
        names,
    } = covered;
    assert!(
        values > 400 && words > 400 && cuts > 40 && names > 100,
        "{values} {words} {cuts} {names}"
    );
}

#[test]
fn undo_takes_back_both_sides_when_a_later_change_saw_only_one() {
    let mut fleet = Fleet::new(3);
    let dice = &mut Dice(0);
    let value = |row: usize, value: &str| Wrote::Value(row, value.to_owned());
    fleet.write(0, value(0, "Here"), dice);
    for at in 0..6 {
        fleet.write(0, value(1, &at.to_string()), dice);
    }
    fleet.write(1, value(0, "There"), dice);
    fleet.write(1, value(0, "Open"), dice);
    fleet.meet(0, 2);
    fleet.write(2, value(0, "Settled"), dice);
    let undone = (0..fleet.steps.len()).filter(|step| !(1..7).contains(step));
    let wrong = fleet.undo(&undone.collect());
    assert!(wrong.is_empty(), "{wrong}");
    assert_eq!(fleet.values(0), ["Open", "5", "Open"]);
}

#[test]
fn undo_never_hides_a_write_that_stays_behind_one_it_takes_back() {
    let dice = &mut Dice(0);
    let value = |value: &str| Wrote::Value(0, value.to_owned());
    let mut fleet = Fleet::new(3);
    fleet.write(0, value("Here"), dice);
    fleet.meet(0, 2);
    fleet.write(2, value("There"), dice);
    fleet.write(2, value("Settled"), dice);
    for at in 0..5 {
        fleet.write(1, value(&at.to_string()), dice);
    }
    let undone = (0..fleet.steps.len()).filter(|step| *step != 1);
    let wrong = fleet.undo(&undone.collect());
    assert!(wrong.is_empty(), "{wrong}");
    assert_eq!(fleet.values(0)[0], "There");
}

#[test]
fn undo_of_one_write_shows_the_write_that_stood_behind_it() {
    let dice = &mut Dice(0);
    let value = |value: &str| Wrote::Value(0, value.to_owned());
    let mut fleet = Fleet::new(3);
    fleet.write(0, value("Here"), dice);
    fleet.write(1, value("There"), dice);
    fleet.write(2, value("Settled"), dice);
    fleet.meet(0, 2);
    fleet.meet(1, 2);
    let held = fleet.values(2)[0].clone();
    let shown = |step: &Step| step.wrote == value(&held);
    let shown = fleet.steps.iter().position(shown).unwrap();
    let wrong = fleet.undo(&HashSet::from([shown]));
    assert!(wrong.is_empty(), "{wrong}");
    assert_ne!(fleet.values(0)[0], VALUES[0]);
}

#[test]
fn undo_shows_the_write_that_every_device_shows_without_it() {
    let dice = &mut Dice(0);
    let value = |row: usize, value: &str| Wrote::Value(row, value.to_owned());
    let mut fleet = Fleet::new(3);
    fleet.write(1, value(0, "There"), dice);
    fleet.write(0, value(1, "Here"), dice);
    fleet.write(0, value(0, "Here"), dice);
    fleet.meet(0, 2);
    fleet.write(2, value(0, "Settled"), dice);
    let wrong = fleet.undo(&HashSet::from([3]));
    assert!(wrong.is_empty(), "{wrong}");
    assert_eq!(fleet.values(0)[0], "Here");
}

#[test]
fn a_restored_version_shows_what_it_showed_and_no_write_hidden_then() {
    let mut fleet = Fleet::new(4);
    let (page, table) = (fleet.page.clone(), fleet.table.clone());
    let titled = |fleet: &mut Fleet, on: usize| {
        let views = fleet.devices[on].workspace.views(&page, 0, 9).unwrap();
        views.into_iter().find(|view| view.block == table).unwrap()
    };
    let rename = |fleet: &mut Fleet, on: usize, title: &str| {
        let rename = Mutation::RenameView {
            page: page.clone(),
            view: titled(fleet, on).id,
            title: title.into(),
        };
        apply(&mut fleet.devices[on].workspace, rename).unwrap();
    };
    rename(&mut fleet, 1, "There");
    add_text(&mut fleet.devices[0].workspace, &page, None, "First");
    rename(&mut fleet, 0, "Here");
    fleet.meet(0, 3);
    rename(&mut fleet, 3, "Settled");
    fleet.meet(0, 2);
    fleet.meet(1, 2);
    add_text(&mut fleet.devices[2].workspace, &page, None, "Then");
    assert_eq!(titled(&mut fleet, 2).title, "Here");
    let version = fleet.devices[2].workspace.history(None, 1).unwrap();
    fleet.meet(3, 2);
    assert_eq!(titled(&mut fleet, 2).title, "Settled");
    let person = Actor::Person(PersonId::new("benni"));
    let there = &mut fleet.devices[2].workspace;
    there.restore(&person, &page, &version[0].id).unwrap();
    assert_eq!(titled(&mut fleet, 2).title, "Here");
}

#[test]
fn undo_of_two_renames_shows_the_name_another_device_gave_beside_them() {
    let dice = &mut Dice(0);
    for all in [false, true] {
        let mut fleet = Fleet::new(2);
        fleet.named = true;
        let name = fleet.rows.len();
        let value = |row: usize, value: &str| Wrote::Value(row, value.to_owned());
        fleet.write(1, value(name, "There"), dice);
        fleet.write(0, value(1, "Here"), dice);
        fleet.write(0, value(name, "Here"), dice);
        fleet.write(0, value(0, "Settled"), dice);
        fleet.write(0, value(name, "Settled"), dice);
        fleet.meet(1, 0);
        assert_eq!(fleet.values(0)[name], "Settled");
        if all {
            let both = [2, 4].map(|step| fleet.steps[step].action.clone());
            let person = Actor::Person(PersonId::new("benni"));
            let done = fleet.devices[0].workspace.revert_all(&person, &both);
            assert!(done.unwrap().stayed.is_empty());
        } else {
            let wrong = fleet.undo(&HashSet::from([2, 4]));
            assert!(wrong.is_empty(), "{wrong}");
        }
        assert_eq!(fleet.values(0)[name], "There");
        assert_eq!(fleet.values(0)[0], "Settled");
    }
}

#[test]
fn undo_of_two_renames_leaves_the_newest_of_two_names_that_others_gave() {
    let dice = &mut Dice(0);
    let mut fleet = Fleet::new(3);
    fleet.named = true;
    let name = fleet.rows.len();
    let value = |row: usize, value: &str| Wrote::Value(row, value.to_owned());
    fleet.write(1, value(name, "There"), dice);
    for at in 0..3 {
        fleet.write(2, value(1, &at.to_string()), dice);
    }
    fleet.write(2, value(name, "Kept"), dice);
    fleet.meet(2, 0);
    fleet.write(0, value(name, "Here"), dice);
    fleet.write(0, value(0, "Settled"), dice);
    fleet.write(0, value(name, "Settled"), dice);
    let wrong = fleet.undo(&HashSet::from([5, 7]));
    assert!(wrong.is_empty(), "{wrong}");
    assert_eq!(fleet.values(0)[name], "Kept");
}
