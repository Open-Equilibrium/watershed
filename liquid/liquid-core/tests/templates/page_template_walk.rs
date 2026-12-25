use std::collections::{BTreeMap, BTreeSet};

use super::brought_templates::{as_template, page};
use super::wandering::Random;
use super::*;
use liquid_core::{ActionId, ChartSetup, Document};

const ROWS: usize = 3;

struct Word {
    row: usize,
    text: String,
    block: BlockId,
    makes: bool,
}

#[derive(Clone)]
enum Wrote {
    Word(String),
    Value(usize),
    Else,
}

struct Device {
    w: Workspace,
    done: Vec<(ActionId, Wrote)>,
    began: [BTreeSet<(BlockId, String)>; ROWS],
    values: [Vec<String>; ROWS],
}

fn words_of(text: &str) -> Vec<String> {
    let mut words: Vec<String> = Vec::new();
    for part in text.split("t-").skip(1) {
        let end = part.find('.').map_or(part.len(), |at| at + 1);
        words.push(format!("t-{}", &part[..end]));
    }
    words
}

fn plain(text: String) -> String {
    match text.split_once("Spent ") {
        Some((before, _)) => format!("{before}Spent"),
        None => text,
    }
}

struct Walk {
    random: Random,
    own_lines: [LineId; 2],
    devices: [Device; 2],
    area: AreaId,
    table: BlockId,
    cost: FieldId,
    notes: PageId,
    template: PageId,
    rows: Vec<RowId>,
    live: Vec<Word>,
    gone: BTreeSet<BlockId>,
    touched: BTreeSet<usize>,
    count: usize,
}

impl Walk {
    fn new(seed: u64) -> Self {
        let (mut w, area, notes) = private_page("Notes");
        let table = table_in_area(&mut w, &area, "Meetings");
        let rows = (0..ROWS).map(|_| common::row(&mut w, &table));
        let rows = rows.collect();
        let draft = page(&mut w, &area, None, "Meeting");
        let (_, first) = section(&mut w, &draft, None, "t-Agenda");
        section(&mut w, &draft, Some(&first), "t-Next steps");
        let cost = field(&mut w, &table, "Cost", Kind::Number);
        let (block, _) = section(&mut w, &draft, None, "t-Spent ");
        let edits = vec![SectionEdit::Value {
            at: 9,
            formula: format!("SUM({{{table}.{cost}}})"),
        }];
        let value = EditSection {
            page: draft.clone(),
            block,
            edits,
        };
        apply(&mut w, value).unwrap();
        let (block, _) = calculation(&mut w, &draft);
        let line = AddLine {
            page: draft.clone(),
            block,
            after: None,
            line: LineSetup::default(),
        };
        apply(&mut w, line).unwrap();
        let chart = chart_block(&mut w, &draft);
        let setup = ChartSetup {
            source: Some(ChartSource::Table(table.clone())),
            ..ChartSetup::default()
        };
        let set = SetChart {
            page: draft.clone(),
            block: chart,
            setup,
        };
        apply(&mut w, set).unwrap();
        let template = as_template(&mut w, &draft, Copied::default());
        apply(&mut w, page_template::sets(&table, Some(&template))).unwrap();
        let views = w.views(&template, 0, 9).unwrap().into_iter();
        let mut sums = views.filter(|view| view.kind == BlockKind::Calculation);
        let sum = sums.next().unwrap().block;
        let lines = w.calculation(&template, &sum).unwrap().unwrap().lines;
        let own_lines = [0, 1].map(|at| lines[at].id.clone());
        let store = w.into_store();
        let devices = std::array::from_fn(|_| Device {
            w: Workspace::open(store.clone()).unwrap(),
            done: Vec::new(),
            began: Default::default(),
            values: Default::default(),
        });
        Self {
            own_lines,
            random: Random(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1),
            devices,
            area,
            table,
            cost,
            notes,
            template,
            rows,
            live: Vec::new(),
            gone: BTreeSet::new(),
            touched: BTreeSet::new(),
            count: 0,
        }
    }

    fn page(&mut self, at: usize, row: usize) -> PageId {
        let row = &self.rows[row];
        self.devices[at].w.row_page(&self.table, row).unwrap()
    }

    fn texts(&mut self, at: usize, page: &PageId) -> Vec<String> {
        let texts = texts(&mut self.devices[at].w, page).concat().into_iter();
        texts.map(plain).collect()
    }

    fn begin(&mut self, at: usize, row: usize) {
        let page = self.page(at, row);
        let w = &mut self.devices[at].w;
        if w.row_place(&page).unwrap().unwrap().shows.is_none() {
            return;
        }
        for view in w.views(&page, 0, usize::MAX).unwrap() {
            if view.kind == BlockKind::Section {
                let text = paragraphs(w, &page, &view.block).unwrap().concat();
                let began = &mut self.devices[at].began[row];
                began.insert((view.block, plain(text)));
            }
        }
    }

    fn sums(&mut self, at: usize, page: &PageId) -> Vec<(BlockId, Vec<LineId>, Vec<String>)> {
        let w = &mut self.devices[at].w;
        let views = w.views(page, 0, usize::MAX).unwrap().into_iter();
        let sums = views.filter(|view| view.kind == BlockKind::Calculation);
        let mut found = Vec::new();
        for view in sums {
            let read = w.calculation(page, &view.block).unwrap().unwrap();
            let (ids, values) = read
                .lines
                .into_iter()
                .map(|line| (line.id, line.value.to_string()))
                .unzip();
            found.push((view.block, ids, values));
        }
        found
    }

    fn set_line(&mut self, at: usize) {
        let row = self.random.below(ROWS);
        let page = self.page(at, row);
        let line = self.own_lines.clone()[at].clone();
        let sums = self.sums(at, &page);
        let Some((block, ..)) = sums.iter().find(|(_, ids, _)| ids.contains(&line)) else {
            return;
        };
        self.count += 1;
        let value = (1000 + self.count).to_string();
        let set = SetLine {
            page,
            block: block.clone(),
            line,
            setup: LineSetup {
                label: "own".into(),
                formula: value.clone(),
                ..LineSetup::default()
            },
        };
        self.begin(at, row);
        let action = apply(&mut self.devices[at].w, set).unwrap().action;
        self.touched.insert(row);
        self.devices[at].values[row].push(value);
        self.devices[at].done.push((action, Wrote::Value(row)));
    }

    fn change_beside(&mut self, at: usize) {
        let row = self.random.below(ROWS);
        let page = self.page(at, row);
        self.count += 1;
        let w = &mut self.devices[at].w;
        let written = w.row_place(&page).unwrap().unwrap().written;
        match self.random.below(3) {
            0 => {
                let said = AddComment {
                    page: page.clone(),
                    text: "Who comes?".into(),
                    answers: None,
                    id: None,
                };
                apply(w, said).unwrap();
            }
            1 => {
                let cost = Cell::Number(self.count as f64);
                set_cell(w, &self.table, &self.rows[row], &self.cost, cost);
            }
            _ => {
                let views = w.views(&page, 0, usize::MAX).unwrap().into_iter();
                let mut charts = views.filter(|view| view.kind == BlockKind::Chart);
                let Some(chart) = charts.next() else {
                    return;
                };
                let (block, line) = calculation(w, &self.notes);
                let set = SetLine {
                    page: self.notes.clone(),
                    block,
                    line,
                    setup: LineSetup {
                        formula: format!("SUM({{{page}.{}}})", chart.block),
                        ..LineSetup::default()
                    },
                };
                apply(w, set).unwrap();
            }
        }
        let now = w.row_place(&page).unwrap().unwrap().written;
        assert_eq!(now, written);
    }

    fn try_on(&mut self, at: usize, change: Mutation) -> Option<ActionId> {
        let applied = apply(&mut self.devices[at].w, change).ok()?;
        Some(applied.action)
    }

    fn word(&mut self, kind: &str) -> String {
        self.count += 1;
        format!("{kind}{}.", self.count)
    }

    fn write(&mut self, at: usize) {
        let row = self.random.below(ROWS);
        let page = self.page(at, row);
        self.begin(at, row);
        let mut views = self.devices[at].w.views(&page, 0, usize::MAX).unwrap();
        views.retain(|view| view.kind == BlockKind::Section);
        let word = self.word("w");
        let into = self
            .random
            .of(&views)
            .filter(|_| self.count.is_multiple_of(2));
        let change = match &into {
            Some(view) => splice(&page, &view.block, 1, 0, &word),
            None => AddSection {
                id: None,
                after: self.random.of(&views).map(|view| view.id),
                page,
                text: word.clone(),
            },
        };
        let applied = apply(&mut self.devices[at].w, change).unwrap();
        let block = match (&into, applied.created) {
            (Some(view), _) => view.block.clone(),
            (None, Some(Created::Block { block, .. })) => block,
            (None, other) => panic!("a Section, not {other:?}"),
        };
        self.touched.insert(row);
        self.live.push(Word {
            row,
            text: word.clone(),
            block,
            makes: into.is_none(),
        });
        self.devices[at]
            .done
            .push((applied.action, Wrote::Word(word)));
    }

    fn change_template(&mut self, at: usize) {
        let page = self.template.clone();
        let Ok(views) = self.devices[at].w.views(&page, 0, usize::MAX) else {
            return;
        };
        let word = self.word("t-");
        let view = self.random.of(&views);
        let change = match (self.random.below(4), view) {
            (0, Some(view)) if view.kind == BlockKind::Section => {
                splice(&page, &view.block, 1, 0, &word)
            }
            (2, Some(view)) if view.kind == BlockKind::Calculation => {
                return self.change_sum(at, &page, &view.block);
            }
            (1, Some(view)) => RemoveView {
                page,
                view: view.id,
            },
            (_, view) => AddSection {
                id: None,
                page,
                after: view.map(|view| view.id),
                text: word,
            },
        };
        if let Some(action) = self.try_on(at, change) {
            self.devices[at].done.push((action, Wrote::Else));
        }
    }

    fn change_sum(&mut self, at: usize, page: &PageId, block: &BlockId) {
        let line = self.random.below(2);
        let line = self.own_lines.clone()[line].clone();
        let setup = |text: &str| LineSetup {
            label: text.into(),
            formula: "7".into(),
            ..LineSetup::default()
        };
        for more in 0..self.random.below(2) * 30 {
            let add = AddLine {
                page: page.clone(),
                block: block.clone(),
                after: None,
                line: setup(&more.to_string()),
            };
            self.try_on(at, add);
        }
        let set = SetLine {
            page: page.clone(),
            block: block.clone(),
            line,
            setup: setup(&self.count.to_string()),
        };
        self.try_on(at, set);
    }

    fn change_setting(&mut self, at: usize) {
        let change = match self.random.below(4) {
            0 => page_template::sets(&self.table, None),
            1 => DeletePage {
                page: self.template.clone(),
            },
            _ => page_template::sets(&self.table, Some(&self.template)),
        };
        if let Some(action) = self.try_on(at, change) {
            self.devices[at].done.push((action, Wrote::Else));
        }
    }

    fn undo(&mut self, at: usize) {
        let device = &mut self.devices[at];
        let Some((action, wrote)) = device.done.pop() else {
            return;
        };
        if device.w.revert(&owner(), &[action]).is_err() {
            return;
        }
        match wrote {
            Wrote::Word(text) => {
                let known = self.live.iter().position(|word| word.text == text);
                let word = self.live.remove(known.unwrap());
                if word.makes {
                    self.gone.insert(word.block);
                }
            }
            Wrote::Value(row) => drop(device.values[row].pop()),
            Wrote::Else => {}
        }
    }

    fn receive(&mut self, at: usize) {
        let mut documents = vec![
            Document::Workspace,
            Document::Area(self.area.clone()),
            Document::Table(self.table.clone()),
            Document::Page(self.template.clone()),
            Document::Page(self.notes.clone()),
        ];
        documents.extend((0..ROWS).map(|row| Document::Page(self.page(at, row))));
        let [first, second] = &mut self.devices;
        let (to, from) = match at {
            0 => (first, second),
            _ => (second, first),
        };
        for document in &documents {
            common::receive(&mut to.w, &mut from.w, document);
        }
        for row in 0..ROWS {
            to.began[row].extend(from.began[row].iter().cloned());
        }
    }

    fn check(&mut self, at: usize) {
        let template = self.template.clone();
        let shows = self.devices[at].w.tables_showing(&template).unwrap();
        let shown = match shows.is_empty() {
            true => Vec::new(),
            false => self.texts(at, &template),
        };
        for row in 0..ROWS {
            let page = self.page(at, row);
            let views = self.devices[at].w.views(&page, 0, usize::MAX).unwrap();
            let ids: BTreeSet<_> = views.iter().map(|view| &view.id).collect();
            assert_eq!(ids.len(), views.len());
            if !self.touched.contains(&row) {
                assert_eq!(self.texts(at, &page), shown);
            }
            self.check_words(at, row);
        }
    }

    fn check_words(&mut self, at: usize, row: usize) {
        let began = self.devices[at].began[row].clone();
        if began.is_empty() {
            return;
        }
        let page = self.page(at, row);
        let texts = self.texts(at, &page).concat();
        let mut wanted: BTreeMap<String, usize> = BTreeMap::new();
        for (_, text) in &began {
            for word in words_of(text) {
                *wanted.entry(word).or_default() += 1;
            }
        }
        for (word, times) in wanted {
            assert_eq!(texts.matches(&word).count(), times, "{word} in {texts}");
        }
    }

    fn meet(&mut self) {
        self.receive(0);
        self.receive(1);
        for row in 0..ROWS {
            let page = self.page(0, row);
            assert_eq!(self.page(1, row), page);
            let shown = self.texts(0, &page);
            assert_eq!(self.texts(1, &page), shown);
            let sums = self.sums(0, &page);
            assert_eq!(self.sums(1, &page), sums);
            let lines = self.own_lines.clone();
            for (device, line) in self.devices.iter().zip(&lines) {
                if let Some(value) = device.values[row].last() {
                    let of = |(_, ids, values): &(BlockId, Vec<LineId>, Vec<String>)| {
                        let at = ids.iter().position(|id| id == line)?;
                        Some(values[at].clone())
                    };
                    assert_eq!(sums.iter().find_map(of).as_ref(), Some(value));
                }
            }
            let whole = shown.concat();
            for word in &self.live {
                if self.gone.contains(&word.block) {
                    continue;
                }
                let times = whole.matches(word.text.as_str()).count();
                assert_eq!(
                    times,
                    usize::from(word.row == row),
                    "{} in {shown:?}",
                    word.text
                );
            }
        }
    }

    fn step(&mut self) {
        let at = self.random.below(2);
        match self.random.below(14) {
            0..4 => self.write(at),
            10 | 11 => self.set_line(at),
            12 | 13 => self.change_beside(at),
            4..6 => self.change_template(at),
            6 => self.change_setting(at),
            7 => self.undo(at),
            8 => self.receive(at),
            _ => self.meet(),
        }
        self.check(at);
    }
}

fn walked(seed: u64) {
    let mut walk = Walk::new(seed);
    for _ in 0..40 {
        walk.step();
    }
    walk.meet();
}

#[test]
fn two_devices_agree_on_every_page_and_lose_no_word() {
    let seeds = std::env::var("PAGE_TEMPLATE_SEEDS").ok();
    let seeds = seeds.and_then(|seeds| seeds.parse().ok()).unwrap_or(8);
    let mut faults = Vec::new();
    for seed in 1..=seeds {
        if std::panic::catch_unwind(|| walked(seed)).is_err() {
            faults.push(seed);
        }
    }
    assert_eq!(faults, Vec::<u64>::new());
}
