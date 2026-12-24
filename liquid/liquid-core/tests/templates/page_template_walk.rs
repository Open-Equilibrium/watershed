use std::collections::BTreeSet;

use super::brought_templates::{as_template, page};
use super::wandering::Random;
use super::*;
use liquid_core::{ActionId, Document};

const ROWS: usize = 3;

struct Word {
    row: usize,
    text: String,
    block: BlockId,
    makes: bool,
}

struct Device {
    w: Workspace,
    done: Vec<(ActionId, Option<String>)>,
}

struct Walk {
    random: Random,
    devices: [Device; 2],
    area: AreaId,
    table: BlockId,
    template: PageId,
    rows: Vec<RowId>,
    live: Vec<Word>,
    gone: BTreeSet<BlockId>,
    undone: BTreeSet<usize>,
    thinned: bool,
    touched: BTreeSet<usize>,
    count: usize,
}

impl Walk {
    fn new(seed: u64) -> Self {
        let (mut w, area, _) = private_page("Notes");
        let table = table_in_area(&mut w, &area, "Meetings");
        let rows = (0..ROWS).map(|_| common::row(&mut w, &table));
        let rows = rows.collect();
        let draft = page(&mut w, &area, None, "Meeting");
        let (_, first) = section(&mut w, &draft, None, "t-Agenda");
        section(&mut w, &draft, Some(&first), "t-Next steps");
        let template = as_template(&mut w, &draft, Copied::default());
        apply(&mut w, page_template::sets(&table, Some(&template))).unwrap();
        let store = w.into_store();
        let devices = std::array::from_fn(|_| Device {
            w: Workspace::open(store.clone()).unwrap(),
            done: Vec::new(),
        });
        Self {
            random: Random(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1),
            devices,
            area,
            table,
            template,
            rows,
            live: Vec::new(),
            gone: BTreeSet::new(),
            undone: BTreeSet::new(),
            thinned: false,
            touched: BTreeSet::new(),
            count: 0,
        }
    }

    fn page(&mut self, at: usize, row: usize) -> PageId {
        let row = &self.rows[row];
        self.devices[at].w.row_page(&self.table, row).unwrap()
    }

    fn texts(&mut self, at: usize, page: &PageId) -> Vec<String> {
        texts(&mut self.devices[at].w, page).concat()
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
        let views = self.devices[at].w.views(&page, 0, usize::MAX).unwrap();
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
        self.devices[at].done.push((applied.action, Some(word)));
    }

    fn change_template(&mut self, at: usize) {
        let page = self.template.clone();
        let Ok(views) = self.devices[at].w.views(&page, 0, usize::MAX) else {
            return;
        };
        let word = self.word("t-");
        let view = self.random.of(&views);
        let change = match (self.random.below(4), view) {
            (0, Some(view)) => splice(&page, &view.block, 1, 0, &word),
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
        self.thinned |= matches!(change, RemoveView { .. });
        if let Some(action) = self.try_on(at, change) {
            self.devices[at].done.push((action, None));
        }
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
            self.devices[at].done.push((action, None));
        }
    }

    fn undo(&mut self, at: usize) {
        let device = &mut self.devices[at];
        let Some((action, wrote)) = device.done.pop() else {
            return;
        };
        let undone = device.w.revert(&owner(), &[action]).is_ok();
        let known = self.live.iter();
        let mut known = known.filter(|word| Some(&word.text) == wrote.as_ref());
        if let Some(word) = known.next().filter(|_| undone) {
            self.undone.insert(word.row);
            if word.makes {
                self.gone.insert(word.block.clone());
            }
            self.live.retain(|word| Some(&word.text) != wrote.as_ref());
        }
    }

    fn receive(&mut self, at: usize) {
        let mut documents = vec![
            Document::Workspace,
            Document::Area(self.area.clone()),
            Document::Table(self.table.clone()),
            Document::Page(self.template.clone()),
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
            let whole = shown.concat();
            for word in &self.live {
                let taken_back = self.thinned && self.undone.contains(&word.row);
                if self.gone.contains(&word.block) || taken_back && !word.makes {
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
        match self.random.below(10) {
            0..4 => self.write(at),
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
