use std::collections::BTreeSet;

use super::brought_templates::{as_template, page};
use super::page_template::sets;
use super::page_template_open::Open;
use super::wandering::Random;
use super::*;
use liquid_core::{
    ActionId, Actor, Changed, ChartSetup, Document, Filter, Found, Match, MemoryStore, Operation,
    Place as At, Purge, Request, Store, Target, Used,
};
use serde_json::json;

const ROWS: usize = 3;
const AT_ONCE: u64 = 4;

struct Place {
    table: BlockId,
    template: PageId,
    left: FieldId,
    of: FieldId,
}

#[derive(Clone, Default)]
struct Effect {
    gone: Vec<String>,
    came: Vec<String>,
}

#[derive(Clone)]
struct Reader {
    row: usize,
    chart: BlockId,
    total: BlockId,
    text: BlockId,
    label: String,
}

struct Walk {
    random: Random,
    open: Open,
    changed: Vec<Changed>,
    w: Workspace,
    places: [Place; 2],
    deals: BlockId,
    cost: FieldId,
    spent: f64,
    notes: PageId,
    pages: [PageId; ROWS],
    own: [Option<Vec<String>>; ROWS],
    begun: [bool; ROWS],
    links: Vec<Reader>,
    done: Vec<(ActionId, Option<(usize, Effect)>)>,
    stood: [Vec<String>; ROWS],
    earlier: [Vec<(ActionId, Option<Vec<String>>)>; ROWS],
    words: Vec<String>,
    agent: Actor,
}

fn without_value(text: String) -> String {
    for words in ["Spent", "Own"] {
        if let Some((before, _)) = text.split_once(&format!("{words} ")) {
            return format!("{before}{words}");
        }
    }
    text
}

fn value_of(w: &mut Workspace, page: &PageId, words: &str, chart: &BlockId) -> Mutation {
    let (block, _) = section(w, page, None, words);
    EditSection {
        page: page.clone(),
        block,
        edits: vec![SectionEdit::Value {
            at: words.len() + 1,
            formula: format!("SUM({{{page}.{chart}}})"),
        }],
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

fn drawn(w: &mut Workspace, page: &PageId, chart: &BlockId) -> String {
    let on = w.views(page, 0, usize::MAX).unwrap_or_default();
    if !on.iter().any(|view| view.block == *chart) {
        return "#REF!".into();
    }
    let points = w.chart(page, chart).unwrap().unwrap().points.into_iter();
    let total = points.fold(0.0, |total, point| total + point.value);
    total.to_string()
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
            let of = field(&mut w, &deals, name, Kind::Link);
            let link = SetFieldLink {
                block: deals.clone(),
                field: of.clone(),
                table: Some(table.clone()),
            };
            apply(&mut w, link).unwrap();
            let template = Self::template(&mut w, &secret, (&deals, &cost, &of), name);
            apply(&mut w, sets(&table, Some(&template))).unwrap();
            Place {
                table,
                template,
                left,
                of,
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
        let mut open = pages.to_vec();
        open.push(notes.clone());
        Self {
            open: Open::of(&mut w, &open),
            changed: Vec::new(),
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
        (deals, cost, of): (&BlockId, &FieldId, &FieldId),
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
        let on_this_row = Filter {
            field: of.clone(),
            matches: Match::ThisRow,
        };
        for filters in [Vec::new(), vec![on_this_row]] {
            let own = !filters.is_empty();
            let block = chart_block(w, &draft);
            let set = SetChart {
                page: draft.clone(),
                block: block.clone(),
                setup: ChartSetup {
                    source: Some(ChartSource::Table(deals.clone())),
                    filters,
                    ..ChartSetup::default()
                },
            };
            apply(w, set).unwrap();
            if own {
                let text = value_of(w, &draft, "tOwn ", &block);
                apply(w, text).unwrap();
            }
        }
        let template = as_template(w, &draft, Copied::default());
        apply(w, DeletePage { page: draft }).unwrap();
        template
    }

    fn did(&mut self, change: Mutation) -> Result<Applied, Error> {
        let done = apply(&mut self.w, change)?;
        self.changed.extend(done.changed.iter().cloned());
        Ok(done)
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
        let done = self.did(change).unwrap();
        self.change_own(row, before, effect, done.action);
    }

    fn start_again(&mut self) {
        let row = self.random.below(ROWS);
        let (at, id) = self.place(row);
        let now = self.follows(at);
        let again = StartPagesAgain {
            block: self.places[at].table.clone(),
            rows: vec![id],
            template: None,
        };
        let done = self.did(again);
        let Some(before) = self.own[row].clone().filter(|_| !now.is_empty()) else {
            assert!(matches!(done, Err(Error::Refused(_))), "{done:?}");
            return;
        };
        let effect = Effect {
            gone: before.clone(),
            came: now,
        };
        self.change_own(row, before, effect, done.unwrap().action);
    }

    fn try_quietly(&mut self, change: Mutation) {
        if let Ok(applied) = self.did(change) {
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
        let deals = self.w.rows(&self.deals, &all()).unwrap().rows;
        let (field, value) = match self.random.below(4) {
            0 => {
                let add = AddRow {
                    block: self.deals.clone(),
                    place: At::Last,
                    cells: Vec::new(),
                };
                self.did(add).unwrap();
                return;
            }
            1 => {
                self.spent += 1.0;
                (self.cost.clone(), Cell::Number(self.spent))
            }
            _ => {
                let row = self.random.below(ROWS);
                let (at, row) = self.place(row);
                (self.places[at].of.clone(), Cell::Links(vec![row]))
            }
        };
        let deal = match field == self.cost {
            true => deals[0].id.clone(),
            false => self.random.of(&deals).unwrap().id,
        };
        let set = SetCell {
            block: self.deals.clone(),
            row: deal,
            field,
            value,
        };
        let _ = self.did(set);
    }

    fn set_chart(&mut self, page: &PageId) -> Option<Mutation> {
        let views = self.w.views(page, 0, usize::MAX).ok()?.into_iter();
        let charts: Vec<_> = views.filter(|view| view.kind == BlockKind::Chart).collect();
        let block = self.random.of(&charts)?.block;
        let mut setup = self.w.chart(page, &block).unwrap().unwrap().setup;
        setup.value = match setup.value {
            ChartValue::Count => ChartValue::Sum(self.cost.clone()),
            _ => ChartValue::Count,
        };
        Some(SetChart {
            page: page.clone(),
            block,
            setup,
        })
    }

    fn change_chart(&mut self) {
        let at = self.random.below(2);
        let Some(row) = self.random.below(2 * ROWS).checked_sub(ROWS) else {
            let page = self.places[at].template.clone();
            if let Some(change) = self.set_chart(&page) {
                self.try_quietly(change);
            }
            return;
        };
        let (page, before) = (self.pages[row].clone(), self.expected(row));
        if let Some(change) = self.set_chart(&page) {
            let done = self.did(change).unwrap();
            self.change_own(row, before, Effect::default(), done.action);
        }
    }

    fn takes_back_at_once(&mut self, change: Mutation, gone: Option<usize>) {
        let done = self.did(change).unwrap();
        self.hear();
        let notes = self.notes.clone();
        self.check_open(std::slice::from_ref(&notes), gone);
        let undone = self.w.revert(&owner(), &[done.action]).unwrap();
        self.changed.extend(undone.changed);
    }

    fn unlink(&mut self) {
        let Some(reader) = self.random.of(&self.links) else {
            return;
        };
        let gone = [reader.total, reader.text];
        let gone = self.random.of(&gone).unwrap();
        let views = self.w.views(&self.notes, 0, usize::MAX).unwrap();
        let Some(view) = views.into_iter().find(|view| view.block == gone) else {
            return;
        };
        let gone = RemoveView {
            page: self.notes.clone(),
            view: view.id,
        };
        self.takes_back_at_once(gone, None);
    }

    fn remove_row(&mut self) {
        let row = self.random.below(ROWS);
        let (at, id) = self.place(row);
        let gone = RemoveRow {
            block: self.places[at].table.clone(),
            row: id,
        };
        self.takes_back_at_once(gone, Some(row));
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
        if let Ok(undone) = &undone {
            self.changed.extend(undone.changed.iter().cloned());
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
        let charts: Vec<_> = views.filter(|view| view.kind == BlockKind::Chart).collect();
        let Some(chart) = self.random.of(&charts) else {
            return;
        };
        let (total, line) = calculation(&mut self.w, &self.notes);
        let formula = format!("SUM({{{page}.{}}})", chart.block);
        let set = SetLine {
            page: self.notes.clone(),
            block: total.clone(),
            line,
            setup: LineSetup {
                label: "Deals".into(),
                formula: formula.clone(),
                ..LineSetup::default()
            },
        };
        let label = format!("Total{} ", self.links.len());
        let (text, _) = section(&mut self.w, &self.notes, None, &label);
        self.changed.push(Changed::Views(self.notes.clone()));
        self.did(set).unwrap();
        let value = EditSection {
            page: self.notes.clone(),
            block: text.clone(),
            edits: vec![SectionEdit::Value {
                at: label.len() + 1,
                formula,
            }],
        };
        self.did(value).unwrap();
        self.links.push(Reader {
            row,
            chart: chart.block,
            total,
            text,
            label,
        });
    }

    fn purge(&mut self) {
        let row = self.random.below(ROWS);
        let page = Purge::Page(self.pages[row].clone());
        if let Ok(done) = self.w.purge(&owner(), &page) {
            self.changed.extend(done.changed);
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
            Ok(done) => {
                self.changed.extend(done.changed);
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
        let set = SetCell {
            block: table.clone(),
            row: id,
            field: left.clone(),
            value: Cell::Text(word),
        };
        self.did(set).unwrap();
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
        let done = self.did(moving).unwrap();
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
        assert_eq!(store.replace(&template, &damaged, whole), Ok(Some(0)));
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
            if let Some((_, own)) = text.split_once("Own ") {
                assert_eq!(own, self.drawn_for_row(&page));
            }
        }
        let views = self.w.table_views(&self.deals).unwrap();
        let listed = views.iter().filter(|(on, _)| *on == page).count();
        let own = self.own[row].iter().flatten();
        let held = own.filter(|text| text.contains("Their deals")).count();
        assert_eq!(listed, held);
    }

    fn drawn_for_row(&mut self, page: &PageId) -> String {
        for view in self.w.views(page, 0, usize::MAX).unwrap() {
            if view.kind == BlockKind::Chart {
                let chart = self.w.chart(page, &view.block).unwrap().unwrap();
                if !chart.setup.filters.is_empty() {
                    return drawn(&mut self.w, page, &view.block);
                }
            }
        }
        "#REF!".into()
    }

    fn hear(&mut self) {
        let changed = std::mem::take(&mut self.changed);
        self.open.hear(&mut self.w, &changed);
    }

    fn anew(&mut self) -> Workspace {
        let store = self.w.replace_store(MemoryStore::default());
        let mut anew = Workspace::open(store.clone()).unwrap();
        self.w.replace_store(store);
        for row in 0..ROWS {
            if let Ok(Some(place)) = self.w.row_place(&self.pages[row]) {
                anew.row_page(&place.table, &place.row).unwrap();
            }
        }
        anew
    }

    fn check_open(&mut self, pages: &[PageId], gone: Option<usize>) -> Workspace {
        let mut anew = self.anew();
        self.open.check(&mut anew, pages);
        for reader in self.links.clone() {
            let page = self.pages[reader.row].clone();
            let views = anew.views(&self.notes, 0, usize::MAX).unwrap();
            let held = |block: &BlockId| views.iter().any(|view| view.block == *block);
            let drawn = match gone == Some(reader.row) {
                true => "#REF!".into(),
                false => drawn(&mut anew, &page, &reader.chart),
            };
            if held(&reader.total) {
                let read = anew.calculation(&self.notes, &reader.total);
                assert_eq!(read.unwrap().unwrap().lines[0].value.to_string(), drawn);
            }
            for text in texts(&mut anew, &self.notes).concat() {
                if let Some(total) = text.strip_prefix(&reader.label) {
                    assert_eq!(total, drawn, "{}", reader.label);
                }
            }
            if drawn != "#REF!" && held(&reader.total) {
                let chart = anew.chart(&page, &reader.chart).unwrap().unwrap();
                let total = Used::Block(self.notes.clone(), reader.total);
                assert!(chart.used_by.contains(&total));
            }
        }
        anew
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
        let mut pages = self.pages.to_vec();
        pages.push(self.notes.clone());
        let mut anew = self.check_open(&pages, None);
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
        match self.random.below(28) {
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
            21 | 22 => self.change_chart(),
            23 => self.unlink(),
            24 => self.remove_row(),
            25 | 26 => self.start_again(),
            _ => self.change_value(),
        }
        self.hear();
        self.remember();
        self.check();
    }
}

#[test]
fn every_page_shows_what_its_row_and_its_template_say() {
    let seeds = std::env::var("PAGE_TEMPLATE_SEEDS").ok();
    let seeds = seeds.and_then(|seeds| seeds.parse().ok()).unwrap_or(8);
    let walk = |seed| {
        let walked = std::panic::catch_unwind(|| {
            let mut walk = Walk::new(seed);
            for _ in 0..40 {
                walk.step();
            }
        });
        walked.is_err().then_some(seed)
    };
    let faults: Vec<u64> = std::thread::scope(|scope| {
        let threads = (1..=AT_ONCE)
            .map(|from| {
                let seeds = (from..=seeds).step_by(AT_ONCE as usize);
                scope.spawn(move || seeds.filter_map(walk).collect::<Vec<_>>())
            })
            .collect::<Vec<_>>();
        let faults = threads
            .into_iter()
            .flat_map(|thread| thread.join().unwrap());
        faults.collect()
    });
    assert_eq!(faults, Vec::<u64>::new());
}
