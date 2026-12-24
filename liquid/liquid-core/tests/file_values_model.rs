#![allow(clippy::unwrap_used)]

mod common;

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use common::*;
use liquid_core::{
    ActionId, AreaId, BlockId, Cell, Created, Document, FieldId, FieldKind, MemoryStore,
    Mutation::*, PageId, RowId, SectionEdit, Shown, SourceId, Store, TextMark, TextStyle,
};

const DEVICES: usize = 3;
const FILES: usize = 2;
const VALUES: usize = 8;
const TWICE: usize = 6;
const LINKING: usize = 7;
const SEEDS: [u64; 2] = [1, 2];

struct Dice(u64);

impl Dice {
    fn below(&mut self, sides: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % sides as u64) as usize
    }
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
enum Copy {
    Sum(usize),
    NoColumn,
    Missing,
}

struct Desk {
    folder: Folder,
    area: AreaId,
    pages: [PageId; 2],
    sources: [SourceId; FILES],
    table: BlockId,
    cell: (RowId, FieldId),
    values: Vec<(PageId, BlockId)>,
    unrelated: BlockId,
    elsewhere: AreaId,
    linked: BlockId,
    linked_cell: (RowId, FieldId),
    toggled: ActionId,
}

#[derive(Clone, Copy)]
struct Tables {
    cell: Option<usize>,
    linked: Option<usize>,
}

fn reads(value: usize) -> (&'static [usize], bool) {
    match value {
        1 => (&[0, 1], false),
        2 | LINKING => (&[0], true),
        5 => (&[1], false),
        _ => (&[0], false),
    }
}

fn result(value: usize, files: [Option<Copy>; FILES], tables: Tables) -> String {
    let sum = |at: usize| match files[at] {
        Some(Copy::Sum(sum)) => Some(sum),
        _ => None,
    };
    let shown = |sum: Option<usize>| sum.map_or("#REF!".into(), |sum| sum.to_string());
    match value {
        1 => shown(sum(0).zip(sum(1)).map(|(a, b)| a + b)),
        2 => shown(sum(0).zip(tables.cell).map(|(a, b)| a + b)),
        LINKING => {
            let linked = tables.cell.and(tables.linked);
            shown(sum(0).zip(linked).map(|(a, b)| a + b))
        }
        3 => usize::from(sum(0).is_some()).to_string(),
        4 => sum(0).unwrap_or(0).to_string(),
        value => shown(sum(reads(value).0[0])),
    }
}

fn fails_before_the_second_file(value: usize, alive: bool, first: Copy) -> bool {
    value == 1 && (!alive || first == Copy::NoColumn)
}

impl Desk {
    fn new(name: &str) -> (Vec<Workspace>, Self) {
        let (mut w, area, page) = private_page("Budget");
        let folder = Folder::new(name);
        let other = common::page(&mut w, &area, "Report");
        let (table, _) = table(&mut w, &page, "Trips");
        let price = field(&mut w, &table, "Price", FieldKind::Number);
        let row = row(&mut w, &table);
        let unrelated = section(&mut w, &page, None, "").0;
        let mut columns = Vec::new();
        let sources = std::array::from_fn(|at| {
            let path = folder.0.join(format!("0-{at}.csv"));
            write(&path, Copy::Sum(100));
            let added = w.add_source(&owner(), &area, None, path.to_str().unwrap());
            let Some(Created::Source(source)) = added.unwrap().created else {
                panic!("a Source")
            };
            let Shown::Table(csv) = w.source_file(&source, "").unwrap().shown else {
                panic!("a table")
            };
            columns.push(format!("{{{source}.{}}}", csv.columns[1].id));
            source
        });
        let mut desk = Self {
            folder,
            area,
            pages: [page, other],
            sources,
            cell: (row.clone(), price.clone()),
            values: Vec::new(),
            unrelated,
            table: table.clone(),
            elsewhere: AreaId::new().unwrap(),
            linked: table.clone(),
            linked_cell: (row, price.clone()),
            toggled: ActionId::new().unwrap(),
        };
        desk.set_cell(&mut w, 1000);
        let formulas = [
            format!("SUM({})", columns[0]),
            format!("SUM({})+SUM({})", columns[0], columns[1]),
            format!("SUM({})+SUM({{{table}.{price}}})", columns[0]),
            format!("COUNT({})", columns[0]),
            format!("IFERROR(SUM({}),0)", columns[0]),
            format!("SUM({})", columns[1]),
            format!("SUM({})", columns[0]),
        ];
        for formula in formulas {
            desk.add_value(&mut w, formula);
        }
        let mut store = w.into_store();
        let documents = desk.documents().into_iter();
        let held = documents.map(|document| {
            let chunks = store.chunks(&document).unwrap();
            (document, chunks.concat())
        });
        let held: Vec<_> = held.collect();
        let mut devices: Vec<Workspace> = (0..DEVICES)
            .map(|_| Workspace::open(MemoryStore::holding(held.clone())).unwrap())
            .collect();
        for (device, w) in devices.iter_mut().enumerate() {
            for at in 0..FILES {
                let path = desk.path(device, at);
                write(&path, Copy::Sum(100 * (device + 1)));
                let path = path.to_str().unwrap();
                w.locate_source(&owner(), &desk.sources[at], path).unwrap();
            }
            desk.look(w);
        }
        desk.link(&mut devices[DEVICES - 1], &columns[0]);
        desk.settle(&mut devices);
        (devices, desk)
    }

    fn add_value(&mut self, w: &mut Workspace, formula: String) {
        let page = self.pages[self.values.len() % 2].clone();
        let block = section(w, &page, None, "").0;
        let edit = SectionEdit::Value { at: 1, formula };
        apply(w, self.edit(&page, &block, edit)).unwrap();
        self.values.push((page, block));
    }

    fn link(&mut self, w: &mut Workspace, column: &str) {
        self.elsewhere = common::area(w, "Elsewhere");
        self.toggled = w.history(None, 1).unwrap()[0].id.clone();
        self.linked = table_in_area(w, &self.elsewhere, "Fares");
        let fare = field(w, &self.linked, "Fare", FieldKind::Number);
        self.linked_cell = (row(w, &self.linked), fare.clone());
        self.set_linked(w, 5000);
        let link = field(w, &self.table, "Goes by", FieldKind::Link);
        let target = SetFieldLink {
            block: self.table.clone(),
            field: link.clone(),
            table: Some(self.linked.clone()),
        };
        apply(w, target).unwrap();
        let linked = Cell::Links(vec![self.linked_cell.0.clone()]);
        set_cell(w, &self.table, &self.cell.0, &link, linked);
        let fares = format!("{{{}.{link}}}.{{{fare}}}", self.table);
        self.add_value(w, format!("SUM({column})+SUM({fares})"));
    }

    fn path(&self, device: usize, at: usize) -> PathBuf {
        self.folder.0.join(format!("{device}-{at}.csv"))
    }

    fn edit(&self, page: &PageId, block: &BlockId, edit: SectionEdit) -> liquid_core::Mutation {
        EditSection {
            page: page.clone(),
            block: block.clone(),
            edits: vec![edit],
        }
    }

    fn set_cell(&self, w: &mut Workspace, value: usize) {
        let (row, field) = &self.cell;
        let cell = Cell::Number(value as f64);
        set_cell(w, &self.table, row, field, cell);
    }

    fn set_linked(&self, w: &mut Workspace, value: usize) {
        let (row, field) = &self.linked_cell;
        set_cell(w, &self.linked, row, field, Cell::Number(value as f64));
    }

    fn paste(&self, w: &mut Workspace) {
        let (page, block) = &self.values[TWICE];
        let formula = {
            let section = w.section(page, block).unwrap().unwrap();
            let marks = section[0].runs[0].marks.clone();
            let [TextMark::Value { formula, .. }] = &marks[..] else {
                panic!("a Value, not {marks:?}")
            };
            formula.clone()
        };
        let edit = SectionEdit::Value { at: 2, formula };
        apply(w, self.edit(page, block, edit)).unwrap();
    }

    fn cut(&self, w: &mut Workspace) {
        let (page, block) = &self.values[TWICE];
        apply(w, splice(page, block, 2, 1, "")).unwrap();
    }

    fn drops(&self, w: &mut Workspace, thing: Thing) -> ActionId {
        let mutation = match thing {
            Thing::Source(at) => RemoveSource {
                source: self.sources[at].clone(),
            },
            Thing::Table => DeleteTable {
                block: self.table.clone(),
            },
            Thing::Linked => DeleteTable {
                block: self.linked.clone(),
            },
            Thing::Area => return self.reverts(w, &self.toggled),
        };
        apply(w, mutation).unwrap().action
    }

    fn reverts(&self, w: &mut Workspace, action: &ActionId) -> ActionId {
        let action = std::slice::from_ref(action);
        w.revert(&owner(), action).unwrap().action
    }

    fn look(&self, w: &mut Workspace) {
        for (page, block) in &self.values {
            w.values_shown(page, block).unwrap();
        }
    }

    fn shows(&self, w: &mut Workspace) -> Vec<String> {
        let shown = self.values.iter();
        shown
            .map(|(page, block)| paragraphs(w, page, block).unwrap().concat())
            .collect()
    }

    fn unrelated(&self, w: &mut Workspace, dice: &mut Dice) {
        match dice.below(3) {
            0 => drop(page(w, &self.area, "Another")),
            1 => drop(section(w, &self.pages[1], None, "More")),
            _ => {
                let typed = splice(&self.pages[0], &self.unrelated, 1, 0, "x");
                apply(w, typed).unwrap();
            }
        }
    }

    fn documents(&self) -> Vec<Document> {
        let mut documents = vec![
            Document::Workspace,
            Document::Area(self.area.clone()),
            Document::Table(self.table.clone()),
        ];
        if self.linked != self.table {
            documents.push(Document::Area(self.elsewhere.clone()));
            documents.push(Document::Table(self.linked.clone()));
        }
        documents.extend(self.pages.iter().cloned().map(Document::Page));
        documents.extend(self.sources.iter().cloned().map(Document::Source));
        documents
    }

    fn share(&self, devices: &mut [Workspace], from: usize, to: usize) {
        let [from, to] = devices.get_disjoint_mut([from, to]).unwrap();
        for document in &self.documents() {
            receive(to, from, document);
        }
    }

    fn share_all(&self, devices: &mut [Workspace], from: usize) {
        for to in (0..DEVICES).filter(|to| *to != from) {
            self.share(devices, from, to);
        }
    }

    fn settle(&self, devices: &mut [Workspace]) {
        for round in 0..2 * DEVICES {
            self.look(&mut devices[round % DEVICES]);
            self.share_all(devices, round % DEVICES);
        }
    }

    fn stays_quiet(&self, devices: &mut [Workspace], dice: &mut Dice, said: &str) {
        let shown = self.shows(&mut devices[0]);
        for _ in 0..2 * DEVICES {
            let device = dice.below(DEVICES);
            self.unrelated(&mut devices[device], dice);
            self.look(&mut devices[device]);
            self.share_all(devices, device);
            for w in devices.iter_mut() {
                assert_eq!(self.shows(w), shown, "{said}: written without a cause");
            }
        }
    }
}

fn write(path: &std::path::Path, copy: Copy) {
    let text = match copy {
        Copy::Sum(sum) => format!("Date,Amount\n2026-10-24,{sum}\n"),
        Copy::NoColumn => "Date,Other\n2026-10-24,1\n".into(),
        Copy::Missing => {
            let _ = std::fs::remove_file(path);
            return;
        }
    };
    std::fs::write(path, text).unwrap();
}

#[derive(Clone, Default)]
struct Known {
    files: BTreeMap<usize, Copy>,
    owed: bool,
}

struct Told {
    files: Vec<[Copy; FILES]>,
    away: [Copy; FILES],
    alive: BTreeMap<Thing, bool>,
    cell: usize,
    linked: usize,
    known: Vec<Vec<Known>>,
    shown: Vec<String>,
    second: Option<String>,
    pastes: usize,
    writes: [usize; VALUES],
}

impl Copy {
    fn there(self) -> bool {
        self != Self::Missing
    }
}

impl Told {
    fn new() -> Self {
        let copies = |device: usize| [Copy::Sum(100 * (device + 1)); FILES];
        let known = |device: usize, value: usize| Known {
            files: reads(value)
                .0
                .iter()
                .map(|at| (*at, copies(device)[*at]))
                .collect(),
            owed: false,
        };
        let first = |value: usize| {
            let sum = if reads(value).1 { 100 * DEVICES } else { 100 };
            let tables = Tables {
                cell: Some(1000),
                linked: Some(5000),
            };
            result(value, [Some(Copy::Sum(sum)); FILES], tables)
        };
        Self {
            files: (0..DEVICES).map(copies).collect(),
            away: [Copy::Sum(1); FILES],
            alive: THINGS.into_iter().map(|thing| (thing, true)).collect(),
            cell: 1000,
            linked: 5000,
            known: (0..DEVICES)
                .map(|device| (0..VALUES).map(|value| known(device, value)).collect())
                .collect(),
            shown: (0..VALUES).map(first).collect(),
            second: None,
            pastes: 0,
            writes: [0; VALUES],
        }
    }

    fn show(&mut self, value: usize, shown: String) {
        let second = self.second.as_mut().filter(|_| value == TWICE);
        let apart = second.is_some_and(|second| std::mem::replace(second, shown.clone()) != shown);
        if self.shown[value] != shown || apart {
            self.shown[value] = shown;
            self.writes[value] += 1;
        }
    }

    fn tables(&self) -> Tables {
        let there = |things: &[Thing]| things.iter().all(|thing| self.alive[thing]);
        Tables {
            cell: there(&[Thing::Table]).then_some(self.cell),
            linked: there(&[Thing::Linked, Thing::Area]).then_some(self.linked),
        }
    }

    fn sources(&self) -> [bool; FILES] {
        std::array::from_fn(|at| self.alive[&Thing::Source(at)])
    }

    fn shows(&self) -> Vec<String> {
        let mut shown = self.shown.clone();
        if let Some(second) = &self.second {
            shown[TWICE] += match second.as_str() {
                "" => "–",
                second => second,
            };
        }
        shown
    }

    fn paste(&mut self, device: usize) {
        let file = self.files[device][0];
        let first = match (self.alive[&Thing::Source(0)], file) {
            (true, Copy::Missing) => String::new(),
            (alive, file) => result(TWICE, [alive.then_some(file); FILES], self.tables()),
        };
        self.second = Some(first);
        self.pastes += 1;
        self.compute(device, |_| false);
    }

    fn step(&mut self, device: usize, step: Step, before: usize) -> Last {
        let earlier = self.as_shown(device, step, before);
        self.compute(device, |value| step.causes(value));
        let writes = self.writes;
        Last { writes, ..earlier }
    }

    fn as_shown(&self, device: usize, step: Step, before: usize) -> Last {
        Last {
            device,
            step,
            before,
            shown: self.shown.clone(),
            second: self.second.clone(),
            pastes: self.pastes,
            writes: self.writes,
        }
    }

    fn undo(&mut self, last: &Last) -> Last {
        let earlier = self.as_shown(last.device, last.step, 0);
        for value in (0..VALUES).filter(|value| last.step.causes(*value)) {
            if self.writes[value] == last.writes[value] {
                if self.shown[value] != last.shown[value] {
                    self.shown[value] = last.shown[value].clone();
                    self.writes[value] += 1;
                }
                if value == TWICE && self.second.is_some() && self.pastes == last.pastes {
                    self.second = last.second.clone();
                }
            }
        }
        self.compute(last.device, |value| last.step.causes(value));
        let writes = self.writes;
        Last { writes, ..earlier }
    }

    fn compute(&mut self, device: usize, caused: impl Fn(usize) -> bool) {
        let mut computed = Vec::new();
        let (alive, tables) = (self.sources(), self.tables());
        for value in 0..VALUES {
            let files = self.files[device];
            let live: Vec<usize> = reads(value)
                .0
                .iter()
                .copied()
                .filter(|at| alive[*at])
                .collect();
            let known = &mut self.known[device][value];
            let differs = |at: &usize| {
                files[*at].there()
                    && known
                        .files
                        .get(at)
                        .is_some_and(|noted| *noted != files[*at])
            };
            let second = self.second.as_ref().filter(|_| value == TWICE);
            let apart = second.is_some_and(|second| *second != self.shown[value]);
            let due = caused(value) || known.owed || apart || live.iter().any(differs);
            let sure = caused(value) && fails_before_the_second_file(value, alive[0], files[0]);
            if due && (sure || live.iter().all(|at| files[*at].there())) {
                let read = std::array::from_fn(|at| alive[at].then_some(files[at]));
                *known = Known::default();
                computed.push((value, result(value, read, tables)));
            } else if due {
                known.owed |= caused(value);
            }
            for at in live.into_iter().filter(|at| files[*at].there()) {
                known.files.entry(at).or_insert(files[at]);
            }
        }
        for (value, shown) in computed {
            self.show(value, shown);
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
enum Step {
    File(usize, Copy),
    Cell,
    LinkedCell,
    Drop(Thing),
    Paste,
    Typed,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
enum Thing {
    Source(usize),
    Table,
    Linked,
    Area,
}

const THINGS: [Thing; 5] = [
    Thing::Source(0),
    Thing::Source(1),
    Thing::Table,
    Thing::Linked,
    Thing::Area,
];

impl Step {
    fn causes(self, value: usize) -> bool {
        match self {
            Self::Drop(Thing::Source(at)) => reads(value).0.contains(&at),
            Self::Cell | Self::Drop(Thing::Table) => reads(value).1,
            Self::LinkedCell | Self::Drop(_) => value == LINKING,
            Self::File(..) | Self::Paste | Self::Typed => false,
        }
    }
}

#[derive(Clone)]
struct Last {
    device: usize,
    step: Step,
    before: usize,
    shown: Vec<String>,
    second: Option<String>,
    pastes: usize,
    writes: [usize; VALUES],
}

#[test]
fn a_value_follows_its_last_cause_whatever_the_devices_hold() {
    let mut back = BTreeSet::new();
    for seed in SEEDS {
        let mut dice = Dice(0x9e37_79b9_7f4a_7c15_u64.wrapping_mul(seed));
        let (mut devices, mut desk) = Desk::new(&format!("model-{seed}"));
        let mut told = Told::new();
        let mut last: Option<Last> = None;
        let mut gone: Vec<(ActionId, Last)> = Vec::new();
        let mut area_back: Option<Last> = None;
        for turn in 0..64 {
            let mut device = dice.below(DEVICES);
            let w = &mut devices[device];
            let said = match dice.below(18) {
                0..=5 => {
                    let at = dice.below(FILES);
                    let copy = match dice.below(6) {
                        0 | 1 => Copy::Missing,
                        2 => Copy::NoColumn,
                        3 => told.away[at],
                        _ => Copy::Sum(dice.below(5) * 10 + 100 * (device + 1)),
                    };
                    if told.files[device][at].there() {
                        told.away[at] = told.files[device][at];
                    }
                    told.files[device][at] = copy;
                    write(&desk.path(device, at), copy);
                    if dice.below(2) == 0 {
                        w.source_changed(&desk.sources[at]).unwrap();
                    }
                    told.compute(device, |_| false);
                    format!("{:?}", Step::File(at, copy))
                }
                6 | 7 if told.alive[&Thing::Table] => {
                    let before = std::mem::replace(&mut told.cell, 1000 + turn + 1);
                    desk.set_cell(w, told.cell);
                    last = Some(told.step(device, Step::Cell, before));
                    "a cell".into()
                }
                8 if told.tables().linked.is_some() => {
                    let before = std::mem::replace(&mut told.linked, 5000 + turn + 1);
                    desk.set_linked(w, told.linked);
                    last = Some(told.step(device, Step::LinkedCell, before));
                    "a linked cell".into()
                }
                9..=11 => {
                    let thing = THINGS[dice.below(THINGS.len())];
                    let out_of_reach = thing == Thing::Linked && !told.alive[&Thing::Area];
                    if !told.alive[&thing] || out_of_reach {
                        continue;
                    }
                    if thing == Thing::Area {
                        device = DEVICES - 1;
                    }
                    let action = desk.drops(&mut devices[device], thing);
                    told.alive.insert(thing, false);
                    let back = area_back.take_if(|_| thing == Thing::Area);
                    let step = match back {
                        Some(back) => told.undo(&back),
                        None => told.step(device, Step::Drop(thing), 0),
                    };
                    gone.push((action, step.clone()));
                    last = Some(step);
                    format!("drop {thing:?}")
                }
                12 | 13 => {
                    let Some(last) = last.take() else {
                        continue;
                    };
                    device = last.device;
                    let w = &mut devices[device];
                    let undone = w.undo(&owner()).unwrap().unwrap().action;
                    match last.step {
                        Step::Cell => told.cell = last.before,
                        Step::LinkedCell => told.linked = last.before,
                        Step::Drop(thing) => {
                            told.alive.insert(thing, true);
                            gone.pop();
                            if thing == Thing::Area {
                                desk.toggled = undone;
                            }
                        }
                        Step::Paste => told.second = None,
                        _ => {}
                    }
                    let undone = told.undo(&last);
                    if last.step == Step::Drop(Thing::Area) {
                        area_back = Some(undone);
                    }
                    back.insert(last.step);
                    let text = paragraphs(w, &desk.pages[0], &desk.unrelated).unwrap();
                    assert!(
                        last.step != Step::Typed || text.concat().len() == last.before,
                        "seed {seed}, turn {turn}"
                    );
                    assert_eq!(desk.live(w), told.sources());
                    format!("undo {:?}", last.step)
                }
                14 | 15 if !gone.is_empty() => {
                    let (action, dropped) = gone.remove(dice.below(gone.len()));
                    device = dropped.device;
                    let restored = desk.reverts(&mut devices[device], &action);
                    let Step::Drop(thing) = dropped.step else {
                        panic!("a drop, not {:?}", dropped.step)
                    };
                    told.alive.insert(thing, true);
                    let undone = told.undo(&dropped);
                    if thing == Thing::Area {
                        desk.toggled = restored;
                        area_back = Some(undone);
                    }
                    back.insert(dropped.step);
                    last = None;
                    format!("restore {thing:?}")
                }
                16 if told.second.is_none() => {
                    desk.paste(w);
                    let before = told.step(device, Step::Paste, 0);
                    told.paste(device);
                    last = Some(before);
                    "paste".into()
                }
                16 => {
                    desk.cut(w);
                    told.second = None;
                    last = None;
                    "cut".into()
                }
                _ => {
                    let text = paragraphs(w, &desk.pages[0], &desk.unrelated).unwrap();
                    let mut typed = splice(&desk.pages[0], &desk.unrelated, 1, 0, "x");
                    if let EditSection { edits, .. } = &mut typed {
                        let style = TextStyle::Paragraph;
                        edits.push(SectionEdit::Append { style });
                    }
                    apply(w, typed).unwrap();
                    last = Some(told.step(device, Step::Typed, text.concat().len()));
                    "typed".into()
                }
            };
            let said = format!("seed {seed}, turn {turn}, device {device}, {said}");
            desk.look(&mut devices[device]);
            told.compute(device, |_| false);
            desk.share_all(&mut devices, device);
            for (at, w) in devices.iter_mut().enumerate() {
                assert_eq!(desk.shows(w), told.shows(), "{said}, seen on {at}");
            }
            for other in 0..DEVICES {
                desk.look(&mut devices[other]);
                told.compute(other, |_| false);
                desk.share_all(&mut devices, other);
            }
            let shown = desk.shows(&mut devices[0]);
            assert_eq!(shown, told.shows(), "{said}, after every device looked");
        }
        desk.stays_quiet(&mut devices, &mut dice, &format!("seed {seed}"));
    }
    let drops = THINGS.map(Step::Drop).into_iter();
    let steps = [Step::Cell, Step::LinkedCell, Step::Paste, Step::Typed];
    let missed: Vec<_> = drops
        .chain(steps)
        .filter(|one| !back.contains(one))
        .collect();
    assert!(missed.is_empty(), "never taken back: {missed:?}");
}

#[test]
fn devices_that_were_apart_agree_and_then_stay_quiet() {
    for seed in SEEDS {
        let mut dice = Dice(0x2545_f491_4f6c_dd1d_u64.wrapping_mul(seed));
        let (mut devices, desk) = Desk::new(&format!("apart-{seed}"));
        for turn in 0..60 {
            let device = dice.below(DEVICES);
            let w = &mut devices[device];
            let at = dice.below(FILES);
            match dice.below(10) {
                0..=2 => {
                    let copy = match dice.below(4) {
                        0 => Copy::Missing,
                        1 => Copy::NoColumn,
                        _ => Copy::Sum(dice.below(50) + 100 * (device + 1)),
                    };
                    write(&desk.path(device, at), copy);
                }
                3 if desk.there(w, Thing::Table) => desk.set_cell(w, 1000 + turn),
                4 => {
                    let thing = THINGS[dice.below(THINGS.len() - 1)];
                    let there = desk.there(w, thing);
                    if there {
                        desk.drops(w, thing);
                    }
                    if there && dice.below(4) > 0 {
                        w.undo(&owner()).unwrap().unwrap();
                    }
                }
                5 => desk.unrelated(w, &mut dice),
                6 | 7 => desk.look(w),
                _ => {
                    let to = (device + 1 + dice.below(DEVICES - 1)) % DEVICES;
                    desk.share(&mut devices, device, to);
                }
            }
        }
        for device in 0..DEVICES {
            for at in 0..FILES {
                let sum = 100 * (device + 1) + 7;
                write(&desk.path(device, at), Copy::Sum(sum));
            }
        }
        for from in 0..2 * DEVICES {
            desk.share_all(&mut devices, from % DEVICES);
        }
        desk.settle(&mut devices);
        desk.stays_quiet(&mut devices, &mut dice, &format!("seed {seed}"));
        let shown = desk.shows(&mut devices[0]);
        for (value, shown) in shown.iter().enumerate() {
            let possible = (1..=DEVICES).map(|device| {
                let sum = 100 * device + 7;
                let live = desk.live(&mut devices[0]);
                let files = live.map(|live| live.then_some(Copy::Sum(sum)));
                result(value, files, desk.tables_now(&mut devices[0]))
            });
            let possible: Vec<String> = possible.collect();
            let alive = desk.live(&mut devices[0]);
            if !reads(value).0.iter().any(|at| alive[*at]) {
                continue;
            }
            assert!(
                possible.contains(shown),
                "seed {seed}, value {value}: {shown} of {possible:?}"
            );
        }
    }
}

impl Desk {
    fn live(&self, w: &mut Workspace) -> [bool; FILES] {
        let sources = w.sources(&self.area).unwrap();
        std::array::from_fn(|at| sources.iter().any(|source| source.id == self.sources[at]))
    }

    fn there(&self, w: &mut Workspace, thing: Thing) -> bool {
        let tables = w.tables().unwrap();
        let listed = |table: &BlockId| tables.iter().any(|one| one.id == *table);
        match thing {
            Thing::Source(at) => self.live(w)[at],
            Thing::Table => listed(&self.table),
            Thing::Linked | Thing::Area => listed(&self.linked),
        }
    }

    fn tables_now(&self, w: &mut Workspace) -> Tables {
        let mut number = |thing, table: &BlockId, (row, field): &(RowId, FieldId)| {
            if !self.there(w, thing) {
                return None;
            }
            let rows = w.rows(table, &all()).unwrap().rows;
            let held = rows.iter().find(|one| one.id == *row).unwrap();
            match held.cells.iter().find(|(known, _)| known == field) {
                Some((_, Cell::Number(value))) => Some(*value as usize),
                other => panic!("a number, not {other:?}"),
            }
        };
        Tables {
            cell: number(Thing::Table, &self.table, &self.cell),
            linked: number(Thing::Linked, &self.linked, &self.linked_cell),
        }
    }
}
