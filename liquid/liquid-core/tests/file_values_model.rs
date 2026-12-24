#![allow(clippy::unwrap_used)]

mod common;

use std::collections::BTreeMap;
use std::path::PathBuf;

use common::*;
use liquid_core::{
    AreaId, BlockId, Cell, Created, Document, FieldId, FieldKind, MemoryStore, Mutation::*, PageId,
    RowId, SectionEdit, Shown, SourceId, Store, TextStyle,
};

const DEVICES: usize = 3;
const FILES: usize = 2;
const VALUES: usize = 6;
const SEEDS: [u64; 3] = [1, 2, 12];

struct Dice(u64);

impl Dice {
    fn below(&mut self, sides: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % sides as u64) as usize
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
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
}

fn reads(value: usize) -> (&'static [usize], bool) {
    match value {
        1 => (&[0, 1], false),
        2 => (&[0], true),
        5 => (&[1], false),
        _ => (&[0], false),
    }
}

fn result(value: usize, files: [Option<Copy>; FILES], cell: usize) -> String {
    let sum = |at: usize| match files[at] {
        Some(Copy::Sum(sum)) => Some(sum),
        _ => None,
    };
    let shown = |sum: Option<usize>| sum.map_or("#REF!".into(), |sum| sum.to_string());
    match value {
        1 => shown(sum(0).zip(sum(1)).map(|(a, b)| a + b)),
        2 => shown(sum(0).map(|sum| sum + cell)),
        3 => usize::from(sum(0).is_some()).to_string(),
        4 => sum(0).unwrap_or(0).to_string(),
        value => shown(sum(reads(value).0[0])),
    }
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
            cell: (row, price.clone()),
            values: Vec::new(),
            unrelated,
            table: table.clone(),
        };
        desk.set_cell(&mut w, 1000);
        let formulas = [
            format!("SUM({})", columns[0]),
            format!("SUM({})+SUM({})", columns[0], columns[1]),
            format!("SUM({})+SUM({{{table}.{price}}})", columns[0]),
            format!("COUNT({})", columns[0]),
            format!("IFERROR(SUM({}),0)", columns[0]),
            format!("SUM({})", columns[1]),
        ];
        for (at, formula) in formulas.into_iter().enumerate() {
            let page = desk.pages[at % 2].clone();
            let block = section(&mut w, &page, None, "").0;
            let edit = SectionEdit::Value { at: 1, formula };
            apply(&mut w, desk.edit(&page, &block, edit)).unwrap();
            desk.values.push((page, block));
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
        (devices, desk)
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
    alive: [bool; FILES],
    cell: usize,
    known: Vec<Vec<Known>>,
    shown: Vec<String>,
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
        let first = [Some(Copy::Sum(100)); FILES];
        Self {
            files: (0..DEVICES).map(copies).collect(),
            away: [Copy::Sum(1); FILES],
            alive: [true; FILES],
            cell: 1000,
            known: (0..DEVICES)
                .map(|device| (0..VALUES).map(|value| known(device, value)).collect())
                .collect(),
            shown: (0..VALUES)
                .map(|value| result(value, first, 1000))
                .collect(),
            writes: [0; VALUES],
        }
    }

    fn show(&mut self, value: usize, shown: String) {
        if self.shown[value] != shown {
            self.shown[value] = shown;
            self.writes[value] += 1;
        }
    }

    fn step(&mut self, device: usize, step: Step, before: usize) -> Last {
        let shown = self.shown.clone();
        self.compute(device, |value| step.causes(value));
        Last {
            device,
            step,
            before,
            shown,
            writes: self.writes,
        }
    }

    fn undo(&mut self, last: &Last) {
        for value in (0..VALUES).filter(|value| last.step.causes(*value)) {
            if self.writes[value] == last.writes[value] {
                self.show(value, last.shown[value].clone());
            }
        }
        self.compute(last.device, |value| last.step.causes(value));
    }

    fn compute(&mut self, device: usize, caused: impl Fn(usize) -> bool) {
        let mut computed = Vec::new();
        for value in 0..VALUES {
            let files = self.files[device];
            let live: Vec<usize> = reads(value)
                .0
                .iter()
                .copied()
                .filter(|at| self.alive[*at])
                .collect();
            let known = &mut self.known[device][value];
            let differs = |at: &usize| {
                files[*at].there()
                    && known
                        .files
                        .get(at)
                        .is_some_and(|noted| *noted != files[*at])
            };
            let due = caused(value) || known.owed || live.iter().any(differs);
            if due && live.iter().all(|at| files[*at].there()) {
                let read = std::array::from_fn(|at| self.alive[at].then_some(files[at]));
                *known = Known::default();
                computed.push((value, result(value, read, self.cell)));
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

#[derive(Clone, Copy, PartialEq, Debug)]
enum Step {
    File(usize, Copy),
    Table,
    Remove(usize),
    Typed,
}

impl Step {
    fn causes(self, value: usize) -> bool {
        match self {
            Self::Table => reads(value).1,
            Self::Remove(at) => reads(value).0.contains(&at),
            Self::File(..) | Self::Typed => false,
        }
    }
}

struct Last {
    device: usize,
    step: Step,
    before: usize,
    shown: Vec<String>,
    writes: [usize; VALUES],
}

#[test]
fn a_value_follows_its_last_cause_whatever_the_devices_hold() {
    for seed in SEEDS {
        let mut dice = Dice(0x9e37_79b9_7f4a_7c15_u64.wrapping_mul(seed));
        let (mut devices, desk) = Desk::new(&format!("model-{seed}"));
        let mut told = Told::new();
        let mut last: Option<Last> = None;
        let mut taken = Vec::new();
        for turn in 0..40 {
            let device = dice.below(DEVICES);
            let w = &mut devices[device];
            let said = match dice.below(12) {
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
                6 | 7 => {
                    let before = told.cell;
                    told.cell = 1000 + turn + 1;
                    desk.set_cell(w, told.cell);
                    last = Some(told.step(device, Step::Table, before));
                    "a cell".into()
                }
                8 => {
                    let at = dice.below(FILES);
                    if !told.alive[at] {
                        continue;
                    }
                    let source = desk.sources[at].clone();
                    apply(w, RemoveSource { source }).unwrap();
                    told.alive[at] = false;
                    last = Some(told.step(device, Step::Remove(at), 0));
                    format!("remove {at}")
                }
                9 | 10 => {
                    let Some(last) = last.take() else {
                        continue;
                    };
                    let (device, step, before) = (last.device, last.step, last.before);
                    devices[device].undo(&owner()).unwrap().unwrap();
                    match step {
                        Step::Table => told.cell = before,
                        Step::Remove(at) => told.alive[at] = true,
                        _ => {}
                    }
                    told.undo(&last);
                    taken.push(step);
                    let w = &mut devices[device];
                    let text = paragraphs(w, &desk.pages[0], &desk.unrelated).unwrap();
                    assert!(
                        step != Step::Typed || text.concat().len() == before,
                        "seed {seed}, turn {turn}"
                    );
                    assert_eq!(desk.live(w), told.alive);
                    desk.look(&mut devices[device]);
                    desk.share_all(&mut devices, device);
                    format!("undo {step:?}")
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
                assert_eq!(desk.shows(w), told.shown, "{said}, seen on {at}");
            }
            for other in 0..DEVICES {
                desk.look(&mut devices[other]);
                told.compute(other, |_| false);
                desk.share_all(&mut devices, other);
            }
            let shown = desk.shows(&mut devices[0]);
            assert_eq!(shown, told.shown, "{said}, after every device looked");
        }
        assert!(taken.len() > 1, "seed {seed} undid nothing");
        desk.stays_quiet(&mut devices, &mut dice, &format!("seed {seed}"));
    }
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
                3 => desk.set_cell(w, 1000 + turn),
                4 => {
                    let source = desk.sources[at].clone();
                    if apply(w, RemoveSource { source }).is_ok() && dice.below(4) > 0 {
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
                let cell = desk.cell_now(&mut devices[0]);
                result(value, files, cell)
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

    fn cell_now(&self, w: &mut Workspace) -> usize {
        let rows = w.rows(&self.table, &all()).unwrap().rows;
        let mut cells = rows[0].cells.iter();
        match cells.find(|(field, _)| *field == self.cell.1) {
            Some((_, Cell::Number(value))) => *value as usize,
            other => panic!("a number, not {other:?}"),
        }
    }
}
