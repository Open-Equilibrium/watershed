use std::collections::BTreeSet;

use super::brought_templates::{as_template, page};
use super::page_template::sets;
use super::wandering::Random;
use super::*;
use liquid_core::{
    ActionId, Actor, ChartSetup, Document, Found, MemoryStore, Operation, Purge, Request, Store,
    Target,
};
use serde_json::json;

const ROWS: usize = 3;

struct Place {
    table: BlockId,
    template: PageId,
    left: FieldId,
}

#[derive(Clone, Default)]
struct Effect {
    gone: Vec<String>,
    came: Vec<String>,
}

struct Walk {
    random: Random,
    w: Workspace,
    places: [Place; 2],
    deals: BlockId,
    cost: FieldId,
    spent: f64,
    notes: PageId,
    pages: [PageId; ROWS],
    own: [Option<Vec<String>>; ROWS],
    begun: [bool; ROWS],
    links: Vec<(usize, BlockId, BlockId)>,
    done: Vec<(ActionId, Option<(usize, Effect)>)>,
    stood: [Vec<String>; ROWS],
    earlier: [Vec<(ActionId, Option<Vec<String>>)>; ROWS],
    words: Vec<String>,
    agent: Actor,
}

fn without_value(text: String) -> String {
    match text.split_once("Spent ") {
        Some((before, _)) => format!("{before}Spent"),
        None => text,
    }
}

fn turned(mut shown: Vec<String>, effect: &Effect) -> Vec<String> {
    for gone in &effect.gone {
        let at = shown.iter().position(|text| text == gone);
        shown.remove(at.unwrap_or_else(|| panic!("{gone} in {shown:?}")));
    }
    shown.extend(effect.came.iter().cloned());
    shown.sort();
    shown
}

fn shown(w: &mut Workspace, page: &PageId) -> Vec<String> {
    let mut shown = Vec::new();
    for view in w.views(page, 0, usize::MAX).unwrap() {
        match view.kind {
            BlockKind::Section => {
                let texts = paragraphs(w, page, &view.block).unwrap().into_iter();
                shown.extend(texts.map(without_value));
            }
            BlockKind::Calculation => {
                let read = w.calculation(page, &view.block).unwrap().unwrap();
                let lines = read.lines.iter();
                shown.extend(lines.map(|line| format!("{}={}", line.label, line.value)));
            }
            kind => shown.push(format!("{kind:?} {}", view.title)),
        }
    }
    shown.sort();
    shown
}

impl Walk {
    fn new(seed: u64) -> Self {
        let (mut w, area, notes) = private_page("Notes");
        let secret = common::area(&mut w, "Secret");
        let deals = table_in_area(&mut w, &area, "Deals");
        let cost = field(&mut w, &deals, "Cost", Kind::Number);
        let deal = common::row(&mut w, &deals);
        set_cell(&mut w, &deals, &deal, &cost, Cell::Number(1.0));
        let places = [("Leads", "Phone"), ("Customers", "Mail")].map(|(name, left)| {
            let table = table_in_area(&mut w, &area, name);
            let left = field(&mut w, &table, left, Kind::Text);
            let template = Self::template(&mut w, &secret, (&deals, &cost), name);
            apply(&mut w, sets(&table, Some(&template))).unwrap();
            Place {
                table,
                template,
                left,
            }
        });
        let pages = std::array::from_fn(|at| {
            let table = &places[at % 2].table;
            let row = common::row(&mut w, table);
            w.row_page(table, &row).unwrap()
        });
        let grants = vec![liquid_core::Grant {
            target: Target::Area(area),
            allows: EDIT,
        }];
        let role = role(&mut w, grants, Vec::new());
        allow_role(&mut w, role);
        let profile = liquid_core::AgentProfileId::new("scribe");
        let agent = w.agent_actor("desk", "t", Some(&profile), &mut vec![]);
        Self {
            random: Random(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1),
            agent: agent.unwrap(),
            w,
            places,
            deals,
            cost,
            spent: 1.0,
            notes,
            pages,
            own: std::array::from_fn(|_| None),
            begun: [false; ROWS],
            links: Vec::new(),
            done: Vec::new(),
            stood: Default::default(),
            earlier: Default::default(),
            words: vec!["tagenda".into()],
        }
    }

    fn template(
        w: &mut Workspace,
        area: &AreaId,
        (deals, cost): (&BlockId, &FieldId),
        name: &str,
    ) -> PageId {
        let draft = page(w, area, None, name);
        section(w, &draft, None, "tagenda");
        let (block, _) = section(w, &draft, None, "tSpent ");
        let edits = vec![SectionEdit::Value {
            at: 8,
            formula: format!("SUM({{{deals}.{cost}}})"),
        }];
        let value = EditSection {
            page: draft.clone(),
            block,
            edits,
        };
        apply(w, value).unwrap();
        let (block, line) = calculation(w, &draft);
        let set = SetLine {
            page: draft.clone(),
            block,
            line,
            setup: LineSetup {
                label: "tflour".into(),
                formula: "500".into(),
                ..LineSetup::default()
            },
        };
        apply(w, set).unwrap();
        let view = AddTableView {
            page: draft.clone(),
            after: None,
            table: deals.clone(),
            title: "Their deals".into(),
            tabs: Vec::new(),
        };
        apply(w, view).unwrap();
        let block = chart_block(w, &draft);
        let setup = ChartSetup {
            source: Some(ChartSource::Table(deals.clone())),
            ..ChartSetup::default()
        };
        let set = SetChart {
            page: draft.clone(),
            block,
            setup,
        };
        apply(w, set).unwrap();
        let template = as_template(w, &draft, Copied::default());
        apply(w, DeletePage { page: draft }).unwrap();
        template
    }

    fn word(&mut self, kind: &str) -> String {
        let word = format!("{kind}{:04}x", self.words.len());
        self.words.push(word.clone());
        word
    }

    fn place(&mut self, row: usize) -> (usize, RowId) {
        let place = self.w.row_place(&self.pages[row]).unwrap().unwrap();
        let at = self
            .places
            .iter()
            .position(|known| known.table == place.table);
        (at.unwrap(), place.row)
    }

    fn follows(&mut self, at: usize) -> Vec<String> {
        let Place {
            table, template, ..
        } = &self.places[at];
        match self.w.tables_showing(template).unwrap().contains(table) {
            true => shown(&mut self.w, template),
            false => Vec::new(),
        }
    }

    fn expected(&mut self, row: usize) -> Vec<String> {
        match self.own[row].clone() {
            Some(own) => own,
            None => {
                let (at, _) = self.place(row);
                self.follows(at)
            }
        }
    }

    fn change_own(&mut self, row: usize, before: Vec<String>, effect: Effect, action: ActionId) {
        if self.own[row].is_none() {
            self.begun[row] |= !before.is_empty();
            self.stood[row].clone_from(&before);
        }
        self.own[row] = Some(turned(before, &effect));
        self.done.push((action, Some((row, effect))));
    }

    fn write(&mut self) {
        let row = self.random.below(ROWS);
        let (page, before) = (self.pages[row].clone(), self.expected(row));
        let views = self.w.views(&page, 0, usize::MAX).unwrap();
        let word = self.word("w");
        let into = self.random.of(&views).filter(|_| self.random.below(3) > 0);
        let mut effect = Effect::default();
        let change = match &into {
            Some(view) if view.kind == BlockKind::Section => {
                let text = paragraphs(&mut self.w, &page, &view.block)
                    .unwrap()
                    .remove(0);
                let text = without_value(text);
                effect.came.push(format!("{word} {text}"));
                effect.gone.push(text);
                splice(&page, &view.block, 1, 0, &format!("{word} "))
            }
            Some(view) if view.kind == BlockKind::Calculation => {
                let read = self.w.calculation(&page, &view.block).unwrap().unwrap();
                let line = self.random.of(&read.lines).unwrap();
                let value = self.words.len().to_string();
                effect.came.push(format!("{}={value}", line.label));
                effect.gone.push(format!("{}={}", line.label, line.value));
                SetLine {
                    page,
                    block: view.block.clone(),
                    line: line.id,
                    setup: LineSetup {
                        label: line.label,
                        formula: value,
                        ..LineSetup::default()
                    },
                }
            }
            _ => {
                effect.came.push(word.clone());
                AddSection {
                    id: None,
                    after: self.random.of(&views).map(|view| view.id),
                    page,
                    text: word,
                }
            }
        };
        let done = apply(&mut self.w, change).unwrap();
        self.change_own(row, before, effect, done.action);
    }

    fn try_quietly(&mut self, change: Mutation) {
        if let Ok(applied) = apply(&mut self.w, change) {
            self.done.push((applied.action, None));
        }
    }

    fn change_template(&mut self) {
        let at = self.random.below(2);
        let page = self.places[at].template.clone();
        let Ok(views) = self.w.views(&page, 0, usize::MAX) else {
            return;
        };
        let word = self.word("t");
        let view = self.random.of(&views);
        let change = match (self.random.below(4), view) {
            (0, Some(view)) if view.kind == BlockKind::Section => {
                splice(&page, &view.block, 1, 0, &format!("{word} "))
            }
            (1, Some(view)) => RemoveView {
                page,
                view: view.id,
            },
            (2, Some(view)) if view.kind == BlockKind::Calculation => AddLine {
                page,
                block: view.block,
                after: None,
                line: LineSetup {
                    label: word,
                    formula: "1".into(),
                    ..LineSetup::default()
                },
            },
            (_, view) => AddSection {
                id: None,
                page,
                after: view.map(|view| view.id),
                text: word,
            },
        };
        self.try_quietly(change);
    }

    fn change_setting(&mut self) {
        let at = self.random.below(2);
        let place = &self.places[at];
        let change = match self.random.below(5) {
            0 => sets(&place.table, None),
            1 => DeletePage {
                page: place.template.clone(),
            },
            _ => sets(&place.table, Some(&place.template)),
        };
        self.try_quietly(change);
    }

    fn change_value(&mut self) {
        if self.random.below(2) == 0 {
            common::row(&mut self.w, &self.deals);
            return;
        }
        self.spent += 1.0;
        let deal = self.w.rows(&self.deals, &all()).unwrap().rows[0].id.clone();
        let spent = Cell::Number(self.spent);
        set_cell(&mut self.w, &self.deals, &deal, &self.cost, spent);
    }

    fn undo(&mut self) {
        let Some((action, effect)) = self.done.pop() else {
            return;
        };
        let places = [0, 1, 2].map(|row| self.place(row).0);
        let undone = self.w.revert(&owner(), std::slice::from_ref(&action));
        for (row, place) in places.into_iter().enumerate() {
            if self.place(row).0 != place {
                let mut earlier = self.earlier[row].iter();
                let moved = earlier.position(|(known, _)| *known == action);
                self.earlier[row].truncate(moved.unwrap_or(0));
            }
        }
        let Some((row, Effect { gone, came })) = effect else {
            return;
        };
        if undone.is_err() {
            self.forget(row);
            return;
        }
        let back = Effect {
            gone: came,
            came: gone,
        };
        let own = turned(self.own[row].take().unwrap(), &back);
        self.own[row] = (self.begun[row] || !own.is_empty()).then_some(own);
    }

    fn forget(&mut self, row: usize) {
        self.done
            .retain(|(_, effect)| effect.as_ref().is_none_or(|(on, _)| *on != row));
    }

    fn comment(&mut self) {
        let said = AddComment {
            page: self.pages[self.random.below(ROWS)].clone(),
            text: "Who is this?".into(),
            answers: None,
            id: None,
        };
        self.try_quietly(said);
    }

    fn link(&mut self) {
        let row = self.random.below(ROWS);
        let page = self.pages[row].clone();
        let views = self.w.views(&page, 0, usize::MAX).unwrap().into_iter();
        let mut charts = views.filter(|view| view.kind == BlockKind::Chart);
        let Some(chart) = charts.next() else {
            return;
        };
        let (block, line) = calculation(&mut self.w, &self.notes);
        let set = SetLine {
            page: self.notes.clone(),
            block: block.clone(),
            line,
            setup: LineSetup {
                label: "Deals".into(),
                formula: format!("SUM({{{page}.{}}})", chart.block),
                ..LineSetup::default()
            },
        };
        apply(&mut self.w, set).unwrap();
        self.links.push((row, chart.block, block));
    }

    fn purge(&mut self) {
        let row = self.random.below(ROWS);
        let page = Purge::Page(self.pages[row].clone());
        if self.w.purge(&owner(), &page).is_ok() {
            self.forget(row);
            self.earlier[row].clear();
        }
    }

    fn restore(&mut self) {
        let row = self.random.below(ROWS);
        let page = self.pages[row].clone();
        let Some((to, own)) = self.random.of(&self.earlier[row]) else {
            return;
        };
        let restored = self.w.restore(&owner(), &page, &to);
        if restored
            .as_ref()
            .is_err_and(|error| *error == Error::NotFound)
        {
            let mut history = self.w.history(None, usize::MAX).unwrap().into_iter();
            let known = history.find(|action| action.id == to).unwrap();
            assert!(matches!(
                known.operation,
                Operation::Purge { .. }
                    | Operation::Purged { .. }
                    | Operation::Revert { purged: true, .. }
            ));
            return;
        }
        if self.own[row].is_none() && own.is_none() {
            assert_eq!(restored.unwrap_err(), Error::NoChange);
            return;
        }
        let own = own.unwrap_or_else(|| self.stood[row].clone());
        match restored {
            Ok(_) => {
                self.own[row] = (self.begun[row] || !own.is_empty()).then_some(own);
                self.forget(row);
            }
            Err(error) => {
                assert_eq!(error, Error::NoChange);
                assert_eq!(self.own[row].as_ref(), Some(&own));
            }
        }
    }

    fn remember(&mut self) {
        let last = self.w.history(None, 1).unwrap().remove(0).id;
        for (earlier, own) in self.earlier.iter_mut().zip(&self.own) {
            earlier.push((last.clone(), own.clone()));
        }
    }

    fn leave_over(&mut self) {
        let row = self.random.below(ROWS);
        let (at, id) = self.place(row);
        let word = self.word("p");
        let Place { table, left, .. } = &self.places[at];
        set_cell(&mut self.w, table, &id, left, Cell::Text(word));
    }

    fn move_row(&mut self) {
        let row = self.random.below(ROWS);
        let (at, id) = self.place(row);
        let Place { table, left, .. } = &self.places[at];
        let mut rows = self.w.rows(table, &all()).unwrap().rows.into_iter();
        let held = rows.find(|known| known.id == id).unwrap();
        let held = match held.cell(left) {
            Some(Cell::Text(text)) => Some(text.clone()),
            _ => None,
        };
        let moving = MoveRows {
            from: table.clone(),
            rows: vec![id],
            to: self.places[1 - at].table.clone(),
            fields: Vec::new(),
            apart: false,
        };
        let done = apply(&mut self.w, moving).unwrap();
        let Some(held) = held else {
            self.done.push((done.action, None));
            return;
        };
        let before = match self.own[row].clone() {
            Some(own) => own,
            None => self.follows(1 - at),
        };
        let name = ["Phone", "Mail"][at];
        let effect = Effect {
            gone: Vec::new(),
            came: vec![format!("{name}: {held}")],
        };
        self.change_own(row, before, effect, done.action);
    }

    fn fail_to_read(&mut self) {
        let row = self.random.below(ROWS);
        let (at, _) = self.place(row);
        if self.own[row].is_some() || self.follows(at).is_empty() {
            return;
        }
        let page = self.pages[row].clone();
        let template = Document::Page(self.places[at].template.clone());
        let w = std::mem::replace(&mut self.w, workspace());
        let (mut w, whole) = unread_document(w, &template);
        let add = AddSection {
            id: None,
            page: page.clone(),
            after: None,
            text: "lost".into(),
        };
        for _ in 0..2 {
            assert!(w.views(&page, 0, 10).is_err());
            assert!(w.views(&page, 0, 10).is_err());
            assert!(apply(&mut w, add.clone()).is_err());
        }
        let mut store = w.into_store();
        let damaged = store.chunks(&template).unwrap();
        assert!(store.replace(&template, &damaged, whole).unwrap());
        self.w = Workspace::open(store).unwrap();
    }

    fn ask_an_agent(&mut self) {
        let row = self.random.below(ROWS);
        let (page, (at, id)) = (self.pages[row].clone(), self.place(row));
        let hidden = self.own[row].is_none() && !self.follows(at).is_empty();
        let asked = json!({"page": id.as_str()});
        let read = self.w.cli(self.agent.clone(), "page read", asked);
        let read = read.unwrap().0["markdown"].to_string();
        let own = self.own[row].iter().flatten();
        for word in self.words.iter().filter(|word| !word.starts_with('p')) {
            let held = own.clone().any(|text| text.contains(word.as_str()));
            let is_line = own.clone().any(|text| text.contains(&format!("{word}=")));
            assert!(
                read.contains(word.as_str()) == held || is_line,
                "{word}: {read}"
            );
        }
        if hidden {
            let add = AddSection {
                id: None,
                page,
                after: None,
                text: "copied".into(),
            };
            let asked = self.w.apply(Request {
                actor: self.agent.clone(),
                origin: liquid_core::Origin::Cli,
                mutation: add,
            });
            assert!(asked.is_err());
        }
    }

    fn check_page(&mut self, row: usize) {
        let page = self.pages[row].clone();
        let expected = self.expected(row);
        assert_eq!(shown(&mut self.w, &page), expected);
        let written = self.w.row_place(&page).unwrap().unwrap().written;
        assert_eq!(written, self.own[row].is_some(), "{expected:?}");
        for text in texts(&mut self.w, &page).concat() {
            if let Some((_, spent)) = text.split_once("Spent ") {
                assert_eq!(spent, self.spent.to_string());
            }
        }
        let views = self.w.table_views(&self.deals).unwrap();
        let listed = views.iter().filter(|(on, _)| *on == page).count();
        let own = self.own[row].iter().flatten();
        let held = own.filter(|text| text.contains("Their deals")).count();
        assert_eq!(listed, held);
    }

    fn check_search(&mut self) {
        let mut held: Vec<_> = self.pages.iter().cloned().zip(self.own.clone()).collect();
        for at in 0..2 {
            let template = self.places[at].template.clone();
            let live = self.w.templates().unwrap();
            if live.iter().any(|known| known.id == template) {
                let texts = shown(&mut self.w, &template);
                held.push((template, Some(texts)));
            }
        }
        for word in &self.words {
            let on = held.iter().filter(|(_, texts)| {
                let mut texts = texts.iter().flatten();
                texts
                    .any(|text| text.contains(word.as_str()) && !text.contains(&format!("{word}=")))
            });
            let on: BTreeSet<_> = on.map(|(page, _)| page.clone()).collect();
            let hits = self.w.search(word, Found::Text, 50).unwrap().into_iter();
            let hits: BTreeSet<_> = hits.filter_map(|hit| hit.page).collect();
            assert_eq!(hits, on, "{word}");
        }
    }

    fn check(&mut self) {
        for row in 0..ROWS {
            self.check_page(row);
        }
        self.check_search();
        let count = self.w.rows(&self.deals, &all()).unwrap().rows.len();
        for (row, chart, total) in self.links.clone() {
            let page = self.pages[row].clone();
            let views = self.w.views(&page, 0, usize::MAX).unwrap();
            if !views.iter().any(|view| view.block == chart) {
                continue;
            }
            let read = self.w.calculation(&self.notes, &total).unwrap().unwrap();
            assert_eq!(read.lines[0].value.to_string(), count.to_string());
            let chart = self.w.chart(&page, &chart).unwrap().unwrap();
            assert!(!chart.used_by.is_empty());
        }
        let store = self.w.replace_store(MemoryStore::default());
        let mut anew = Workspace::open(store.clone()).unwrap();
        self.w.replace_store(store);
        for (row, page) in self.pages.clone().into_iter().enumerate() {
            let (at, id) = self.place(row);
            let known = anew.row_page(&self.places[at].table, &id).unwrap();
            assert_eq!(known, page);
            assert_eq!(shown(&mut anew, &page), shown(&mut self.w, &page));
            let ids = |w: &mut Workspace| {
                let views = w.views(&page, 0, usize::MAX).unwrap().into_iter();
                views.map(|view| (view.id, view.block)).collect::<Vec<_>>()
            };
            assert_eq!(ids(&mut anew), ids(&mut self.w));
        }
    }

    fn step(&mut self) {
        match self.random.below(22) {
            0..5 => self.write(),
            5..8 => self.change_template(),
            8 => self.change_setting(),
            9..12 => self.undo(),
            12 => self.comment(),
            13 => self.link(),
            14 => self.purge(),
            15 => self.leave_over(),
            16 => self.move_row(),
            17 => self.fail_to_read(),
            18 => self.ask_an_agent(),
            19 | 20 => self.restore(),
            _ => self.change_value(),
        }
        self.remember();
        self.check();
    }
}

#[test]
fn every_page_shows_what_its_row_and_its_template_say() {
    let seeds = std::env::var("PAGE_TEMPLATE_SEEDS").ok();
    let seeds = seeds.and_then(|seeds| seeds.parse().ok()).unwrap_or(8);
    let mut faults = Vec::new();
    for seed in 1..=seeds {
        let walked = std::panic::catch_unwind(|| {
            let mut walk = Walk::new(seed);
            for _ in 0..40 {
                walk.step();
            }
        });
        if walked.is_err() {
            faults.push(seed);
        }
    }
    assert_eq!(faults, Vec::<u64>::new());
}
