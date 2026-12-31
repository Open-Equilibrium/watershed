use std::collections::{BTreeMap, BTreeSet, HashSet};

use liquid_core::{
    ActionId, BlockId, Cell, Document, Error, FieldId, FieldKind, Mutation, Operation, PageId,
    RowId, SectionEdit, TextMark,
};

use super::undo::{Steps, seeds};
use crate::common::*;

const SOURCE: &str = "import { app } from \"liquid:app\";\n\nexport default app({ tables: {}, queries: {}, actions: {} });\n";

type Marks = BTreeMap<&'static str, String>;
type Slots = BTreeMap<String, String>;
type Held = BTreeMap<String, Shown>;

#[derive(Clone, Debug, Default, PartialEq)]
struct Shown {
    texts: BTreeMap<char, Marks>,
    slots: Slots,
}

#[derive(Clone, Debug)]
struct Entry {
    id: ActionId,
    told: String,
    documents: Vec<String>,
    before: Held,
    after: Held,
    exact: (String, String),
    open: bool,
}

struct Walk {
    workspace: Workspace,
    pages: [PageId; 2],
    sections: [BlockId; 2],
    table: BlockId,
    rows: [RowId; 3],
    amount: FieldId,
    links: FieldId,
    app: BlockId,
    drafts: u32,
    draft: Option<u32>,
    steps: Steps,
    fresh: u32,
    entries: Vec<Entry>,
}

fn key(document: &Document) -> String {
    format!("{document:?}")
}

fn marks_of(marks: &[TextMark]) -> Marks {
    marks
        .iter()
        .map(|mark| match mark {
            TextMark::Bold => ("bold", String::new()),
            TextMark::Italic => ("italic", String::new()),
            TextMark::Link(to) => ("link", to.clone()),
            other => panic!("{other:?}"),
        })
        .collect()
}

impl Walk {
    fn new(seed: u64) -> Self {
        let (mut workspace, area, first) = app_workspace();
        let second = page(&mut workspace, &area, "Second");
        let (one, _) = section(&mut workspace, &first, None, "abcdef\nghi");
        let (two, _) = section(&mut workspace, &second, None, "klmnop");
        let (table, _) = table(&mut workspace, &first, "Costs");
        let amount = field(&mut workspace, &table, "Amount", FieldKind::Number);
        let links = field(&mut workspace, &table, "Links", FieldKind::Link);
        set_field_link(&mut workspace, &table, &links, &table);
        let rows = [(); 3].map(|()| row(&mut workspace, &table));
        let (app, _) = create_app(&mut workspace, &first, SOURCE);
        Self {
            workspace,
            pages: [first, second],
            sections: [one, two],
            table,
            rows,
            amount,
            links,
            app,
            drafts: 0,
            draft: None,
            steps: Steps(seed),
            fresh: 0,
            entries: Vec::new(),
        }
    }

    fn shown(&mut self) -> Held {
        let mut shown = BTreeMap::new();
        for (page, block) in self.pages.iter().zip(&self.sections) {
            let section = self.workspace.section(page, block).unwrap().unwrap();
            let mut texts = BTreeMap::new();
            for run in section.iter().flat_map(|paragraph| &paragraph.runs) {
                for unit in run.text.chars() {
                    let twice = texts.insert(unit, marks_of(&run.marks));
                    assert!(twice.is_none(), "{unit} twice: {:#?}", self.told());
                }
            }
            let slots = Slots::new();
            shown.insert(key(&Document::Page(page.clone())), Shown { texts, slots });
        }
        let mut slots = Slots::new();
        for row in self.workspace.rows(&self.table, &all()).unwrap().rows {
            slots.insert(row.id.to_string(), "there".into());
            for field in [&self.amount, &self.links] {
                match row.cell(field) {
                    Some(Cell::Links(links)) => {
                        let links = links.iter().enumerate();
                        slots.extend(links.map(|(at, link)| {
                            (format!("{} {field} {link}", row.id), at.to_string())
                        }));
                    }
                    Some(cell) => {
                        slots.insert(format!("{} {field}", row.id), format!("{cell:?}"));
                    }
                    None => {}
                }
            }
        }
        let texts = BTreeMap::new();
        shown.insert(
            key(&Document::Table(self.table.clone())),
            Shown { texts, slots },
        );
        let mut slots = Slots::new();
        let summary = self.workspace.app_summary(&self.pages[0], &self.app);
        if let Some(draft) = summary.unwrap().draft {
            slots.extend(
                draft
                    .files
                    .texts
                    .into_iter()
                    .filter(|(path, _)| path != "app.ts"),
            );
            slots.extend(draft.summary.map(|text| ("summary".to_owned(), text)));
            slots.insert("draft".into(), self.draft.unwrap().to_string());
        }
        let texts = BTreeMap::new();
        shown.insert(
            key(&Document::App(self.app.clone())),
            Shown { texts, slots },
        );
        let area = self.workspace.areas().unwrap().remove(0).id;
        let titles = self.workspace.pages(&area).unwrap().into_iter();
        let slots = titles.map(|page| (page.id.to_string(), page.title));
        let slots = slots.collect();
        let texts = BTreeMap::new();
        shown.insert(key(&Document::Area(area)), Shown { texts, slots });
        shown
    }

    fn exact(&mut self) -> String {
        let mut exact = String::new();
        for (page, block) in self.pages.iter().zip(&self.sections) {
            let views = self.workspace.views(page, 0, usize::MAX).unwrap();
            let section = self.workspace.section(page, block).unwrap();
            exact.push_str(&format!("{views:?}\n{section:?}\n"));
        }
        exact + &format!("{:?}", self.shown())
    }

    fn told(&self) -> Vec<String> {
        let told = self.entries.iter().enumerate();
        told.map(|(at, entry)| format!("{at} {}", entry.told))
            .collect()
    }

    fn step(&mut self) -> Mutation {
        let which = self.steps.below(2);
        let page = self.pages[which].clone();
        let first = self.pages[0].clone();
        let app = self.app.clone();
        let path = ["x", "y"][self.steps.below(2)].to_owned();
        let value = ["1", "2"][self.steps.below(2)].to_owned();
        match self.steps.below(22) {
            0..=7 => self.edit(which),
            8 => Mutation::RenamePage { page, title: value },
            9 | 16..=19 => {
                let numbers = [Cell::Number(1.0), Cell::Number(2.0), Cell::Empty];
                self.cell(self.amount.clone(), &numbers)
            }
            10 => {
                let [one, two, _] = self.rows.clone();
                let rows = [vec![one.clone()], vec![two.clone()], vec![one, two]];
                self.cell(self.links.clone(), &rows.map(Cell::Links))
            }
            11 | 12 => {
                let held = self.shown();
                if held[&key(&Document::App(app.clone()))]
                    .slots
                    .contains_key(&path)
                {
                    return Mutation::RemoveAppDraftFile {
                        page: first,
                        block: app,
                        path,
                    };
                }
                Mutation::SetAppDraftFile {
                    page: first,
                    block: app,
                    path,
                    text: value,
                }
            }
            13 => Mutation::SetAppDraftSummary {
                page: first,
                block: app,
                summary: value,
            },
            20 | 21 => row_removal(&self.table, &self.rows[2]),
            _ => {
                let shown = self.workspace.app_summary(&first, &app).unwrap().draft;
                Mutation::DiscardAppDraft {
                    page: first,
                    block: app,
                    draft: shown.map_or_else(String::new, |draft| draft.content),
                }
            }
        }
    }

    fn cell(&mut self, field: FieldId, values: &[Cell]) -> Mutation {
        Mutation::SetCell {
            block: self.table.clone(),
            row: self.steps.of(&self.rows).clone(),
            field,
            value: self.steps.of(values).clone(),
        }
    }

    fn edit(&mut self, which: usize) -> Mutation {
        let (page, block) = (self.pages[which].clone(), self.sections[which].clone());
        let mut places = Vec::new();
        let mut at = 0;
        for text in paragraphs(&mut self.workspace, &page, &block).unwrap() {
            places.extend(at + 1..=at + 1 + text.chars().count());
            at += 1 + text.chars().count();
        }
        let (one, two) = (*self.steps.of(&places), *self.steps.of(&places));
        let (start, end) = (one.min(two), one.max(two));
        self.fresh += 2;
        let fresh = |at: u32| char::from_u32(0x3400 + self.fresh + at).unwrap();
        let word: String = [fresh(0), fresh(1)].iter().collect();
        let marks = [
            TextMark::Bold,
            TextMark::Italic,
            TextMark::Link("https://a.example".into()),
            TextMark::Link("https://b.example".into()),
        ];
        let mark = self.steps.of(&marks).clone();
        let edit = match self.steps.below(9) {
            0 | 1 => letters(start, 0, &word),
            2 | 3 => letters(start, (end - start).min(3), &word),
            4 => letters(start, end - start, ""),
            5 => SectionEdit::Insert {
                at: start,
                text: word,
                marks: vec![mark],
            },
            6 | 7 => SectionEdit::Mark { start, end, mark },
            _ => SectionEdit::Unmark { start, end, mark },
        };
        section_edit(&page, &block, edit)
    }

    fn enter(&mut self, told: String, before: (Held, String), draft: Option<u32>) {
        self.draft = draft;
        let action = self.workspace.history(None, 1).unwrap().remove(0);
        let documents = action.changes.iter().map(|(document, _)| key(document));
        let documents = documents.collect();
        let (after, exact) = (self.shown(), self.exact());
        self.entries.push(Entry {
            id: action.id,
            told,
            documents,
            before: before.0,
            after,
            exact: (before.1, exact),
            open: true,
        });
    }

    fn change(&mut self) {
        let mutation = self.step();
        let before = (self.shown(), self.exact());
        let told = format!("{mutation:?}");
        let made = matches!(
            mutation,
            Mutation::SetAppDraftFile { .. } | Mutation::SetAppDraftSummary { .. }
        );
        let discarded = matches!(mutation, Mutation::DiscardAppDraft { .. });
        if apply(&mut self.workspace, mutation).is_err() {
            assert_eq!(self.exact(), before.1, "{told}");
            return;
        }
        let draft = match self.draft {
            None if made => {
                self.drafts += 1;
                Some(self.drafts)
            }
            _ if discarded => None,
            held => held,
        };
        self.enter(told, before, draft);
    }

    fn restore(&mut self) {
        let page = self.pages[self.steps.below(2)].clone();
        let mut restored = vec![key(&Document::Page(page.clone()))];
        if page == self.pages[0] {
            restored.push(key(&Document::Table(self.table.clone())));
            restored.push(key(&Document::App(self.app.clone())));
        }
        let touching = |entry: &Entry| entry.documents.iter().any(|held| restored.contains(held));
        let versions: Vec<usize> = (0..self.entries.len())
            .filter(|at| touching(&self.entries[*at]))
            .collect();
        if versions.is_empty() {
            return;
        }
        let to = *self.steps.of(&versions);
        let before = (self.shown(), self.exact());
        let id = self.entries[to].id.clone();
        if let Err(error) = self.workspace.restore(&owner(), &page, &id) {
            assert_eq!(error, Error::NoChange, "{to}: {:#?}", self.told());
            assert_eq!(self.exact(), before.1);
            return;
        }
        let mut wanted = before.0.clone();
        for document in restored {
            let then = self.entries[to].after[&document].clone();
            wanted.insert(document, then);
        }
        let app = &wanted[&key(&Document::App(self.app.clone()))];
        let draft = app.slots.get("draft").map(|held| held.parse().unwrap());
        self.enter(format!("restore {page} to {to}"), before, draft);
        assert_eq!(self.shown(), wanted, "{:#?}", self.told());
    }

    fn back_and_forth(&mut self) {
        let mut states = vec![(self.exact(), self.draft)];
        for _ in 0..1 + self.steps.below(4) {
            if !self.entries.iter().any(|entry| entry.open) {
                break;
            }
            self.workspace.undo(&owner()).unwrap().unwrap();
            let undo = self.workspace.history(None, 1).unwrap().remove(0);
            let Operation::Revert { reverted, .. } = undo.operation else {
                panic!("an undo")
            };
            let mut known = self.entries.iter();
            let Some(oldest) = known.find(|entry| reverted.contains(&entry.id)) else {
                self.workspace.redo(&owner()).unwrap().unwrap();
                break;
            };
            let (wanted, app) = (
                oldest.exact.0.clone(),
                key(&Document::App(self.app.clone())),
            );
            let held = oldest.before[&app].slots.get("draft").cloned();
            self.draft = held.map(|held| held.parse().unwrap());
            assert_eq!(self.exact(), wanted, "undone: {:#?}", self.told());
            states.push((wanted, self.draft));
        }
        states.pop();
        while let Some((wanted, draft)) = states.pop() {
            self.workspace.redo(&owner()).unwrap().unwrap();
            self.draft = draft;
            assert_eq!(self.exact(), wanted, "redone: {:#?}", self.told());
        }
    }

    fn counting(&mut self, table: &str) -> Slots {
        let mut undone: HashSet<ActionId> = HashSet::new();
        for action in self.workspace.history(None, usize::MAX).unwrap() {
            if let Operation::Revert { reverted, .. } = action.operation
                && !undone.contains(&action.id)
            {
                undone.extend(reverted);
            }
        }
        let mut left = self.entries[0].before[table].slots.clone();
        for entry in self
            .entries
            .iter()
            .filter(|entry| !undone.contains(&entry.id))
        {
            let [before, after] = [&entry.before, &entry.after].map(|held| &held[table].slots);
            let keys = before.keys().chain(after.keys());
            for key in keys.filter(|key| key.split(' ').count() == 2) {
                let (row, field) = key.split_once(' ').unwrap();
                let sets = entry.told.starts_with("SetCell")
                    && [row, field].iter().all(|id| entry.told.contains(id));
                let restores = entry.told.starts_with("restore");
                if sets || restores && before.get(key) != after.get(key) {
                    left.remove(key);
                    left.extend(after.get(key).map(|value| (key.clone(), value.clone())));
                }
            }
        }
        left
    }

    fn revert(&mut self) {
        let open: Vec<usize> = (0..self.entries.len())
            .filter(|at| self.entries[*at].open)
            .collect();
        if open.is_empty() {
            return;
        }
        let mut group = BTreeSet::new();
        for _ in 0..1 + self.steps.below(4) {
            let at = *self.steps.of(&open);
            group.insert(at);
        }
        let ids: Vec<ActionId> = group
            .iter()
            .map(|at| self.entries[*at].id.clone())
            .collect();
        let before = (self.shown(), self.exact());
        let told = format!("revert {group:?}");
        let table = key(&Document::Table(self.table.clone()));
        let mut wanted = Wanted::of(&self.entries, &group, &before.0, (&table, &self.rows));
        let reverted = self.workspace.revert(&owner(), &ids);
        if let Err(error) = &reverted {
            let all = self.told();
            assert_eq!(self.exact(), before.1, "{told} {error:?}: {all:#?}");
            match error {
                Error::Conflict => {
                    let left = wanted.left.iter().any(|left| !left.is_empty());
                    let open = !wanted.hidden.is_empty() || !wanted.placed.is_empty();
                    let left = left || open || wanted.rewritten;
                    let clash =
                        wanted.clash || wanted.gone || wanted.rewritten || left && wanted.nothing;
                    assert!(clash, "{told}: {all:#?}");
                }
                Error::NoChange => assert!(wanted.nothing, "{told}: {all:#?}"),
                other => panic!("{told}: {other:?}: {all:#?}"),
            }
            return;
        }
        let liquid_core::Left {
            cells: left, texts, ..
        } = reverted.unwrap().left;
        assert!(texts == 0 || wanted.rewritten, "{told}: {:#?}", self.told());
        assert!(
            (0..6).any(|way| wanted.leaves(way, left)),
            "{told}: {left} left instead of {:?}: {:#?}",
            wanted.left,
            self.told()
        );
        let app = key(&Document::App(self.app.clone()));
        let mut slots = vec![before.0[&app].slots.get("draft").cloned()];
        slots.extend(wanted.ways.iter().take(2).map(|way| {
            let shown = &way[&app].slots;
            shown.get("draft").cloned()
        }));
        let summary = self.workspace.app_summary(&self.pages[0], &self.app);
        let draft = summary.unwrap().draft.is_some();
        let held = slots.into_iter().rev().find(|held| held.is_some() == draft);
        let held = held.unwrap_or_else(|| panic!("{told}, a draft {draft}: {:#?}", self.told()));
        let held = held.map(|held| held.parse().unwrap());
        for at in &group {
            self.entries[*at].open = false;
        }
        self.enter(told.clone(), before.clone(), held);
        let now = self.shown();
        wanted.counts = self.counting(&table);
        wanted.met(
            &now,
            &before.0,
            texts > 0,
            &format!("{told}: {:#?}", self.told()),
        );
        if self.steps.below(2) == 0 {
            self.workspace.undo(&owner()).unwrap().unwrap();
            let app = before.0[&app].slots.get("draft");
            self.draft = app.map(|held| held.parse().unwrap());
            assert_eq!(self.exact(), before.1, "{told} undone: {:#?}", self.told());
            self.workspace.redo(&owner()).unwrap().unwrap();
            self.draft = held;
            let entry = self.entries.last().unwrap();
            let wanted = entry.exact.1.clone();
            assert_eq!(self.exact(), wanted, "{told} redone: {:#?}", self.told());
        }
    }
}

struct Wanted {
    ways: Vec<Held>,
    counts: Slots,
    later: HashSet<char>,
    passing: HashSet<char>,
    left: Vec<BTreeSet<String>>,
    hidden: BTreeSet<String>,
    placed: BTreeSet<String>,
    clash: bool,
    gone: bool,
    nothing: bool,
    rewritten: bool,
    several: bool,
}

impl Wanted {
    fn of(
        entries: &[Entry],
        group: &BTreeSet<usize>,
        now: &Held,
        (table, rows): (&str, &[RowId]),
    ) -> Self {
        let mut wanted = Self {
            ways: vec![now.clone(); 6],
            counts: BTreeMap::new(),
            later: HashSet::new(),
            passing: HashSet::new(),
            left: vec![BTreeSet::new(); 6],
            hidden: BTreeSet::new(),
            placed: BTreeSet::new(),
            clash: false,
            gone: false,
            nothing: false,
            rewritten: false,
            several: group.len() > 1,
        };
        for document in now.keys() {
            let mut moved = HashSet::new();
            for entry in group.iter().map(|at| &entries[*at]) {
                let held = [&entry.before, &entry.after].map(|held| &held[document].texts);
                for (from, to) in [(held[0], held[1]), (held[1], held[0])] {
                    let units = from.keys().filter(|unit| !to.contains_key(unit));
                    let again = units.copied().filter(|unit| !moved.insert(*unit));
                    wanted.passing.extend(again);
                }
            }
            let touching = entries.iter().enumerate();
            let touching: Vec<usize> = touching
                .filter(|(_, entry)| entry.documents.contains(document))
                .map(|(at, _)| at)
                .collect();
            let runs = |touching: &[usize]| {
                let mut runs: Vec<(usize, usize)> = Vec::new();
                let mut open = false;
                for at in touching {
                    match runs.last_mut() {
                        Some(run) if open && group.contains(at) => run.1 = *at,
                        _ if group.contains(at) => runs.push((*at, *at)),
                        _ => {}
                    }
                    open = group.contains(at);
                }
                runs
            };
            let seen = |at: &usize| {
                let entry = &entries[*at];
                group.contains(at) || entry.before[document] != entry.after[document]
            };
            let seen: Vec<usize> = touching.iter().copied().filter(seen).collect();
            let (runs, joined) = (runs(&touching), runs(&seen));
            let single: Vec<(usize, usize)> = touching
                .iter()
                .filter(|at| group.contains(at))
                .map(|at| (*at, *at))
                .collect();
            let ways = [&runs, &single, &joined];
            for (way, runs) in ways.iter().chain(&ways).enumerate() {
                for &(first, last) in runs.iter().rev() {
                    let before = &entries[first].before[document];
                    let after = &entries[last].after[document];
                    let mut shown = wanted.ways[way][document].clone();
                    let restored = (first..=last)
                        .any(|at| group.contains(&at) && entries[at].told.starts_with("restore"));
                    let drafts = [before, after].map(|held| held.slots.contains_key("draft"));
                    wanted.gone |= restored && drafts == [true, true] && shown.slots != after.slots;
                    for held in [before, after, &shown] {
                        let absent = rows
                            .iter()
                            .map(ToString::to_string)
                            .filter(|row| document == table && !held.slots.contains_key(row));
                        wanted.hidden.extend(absent);
                    }
                    wanted.take_back(way, (before, after), &mut shown);
                    wanted.ways[way].insert(document.clone(), shown);
                }
            }
        }
        wanted.nothing =
            wanted.clash || !wanted.later.is_empty() || wanted.ways.iter().any(|way| way == now);
        wanted
    }

    fn take_back(&mut self, way: usize, (before, after): (&Shown, &Shown), now: &mut Shown) {
        let (mut before, mut after) = (before.clone(), after.clone());
        let units: BTreeSet<char> = before
            .texts
            .keys()
            .chain(after.texts.keys())
            .copied()
            .collect();
        self.later
            .extend(now.texts.keys().filter(|unit| !units.contains(unit)));
        self.rewritten |= after
            .texts
            .keys()
            .any(|unit| !before.texts.contains_key(unit) && !now.texts.contains_key(unit));
        for unit in units {
            match (before.texts.get(&unit), after.texts.get(&unit)) {
                (None, _) => {
                    now.texts.remove(&unit);
                }
                (Some(before), None) => {
                    now.texts.entry(unit).or_insert_with(|| before.clone());
                }
                (Some(before), Some(after)) => {
                    let Some(now) = now.texts.get_mut(&unit) else {
                        continue;
                    };
                    for name in ["bold", "italic", "link"] {
                        let (was, made) = (before.get(name), after.get(name));
                        if was != made && now.get(name) == made {
                            now.remove(name);
                            now.extend(was.map(|was| (name, was.clone())));
                        }
                    }
                }
            }
        }
        if way > 2 {
            for shown in [&mut *now, &mut before, &mut after] {
                if let Some(draft) = shown.slots.get_mut("draft") {
                    draft.clear();
                }
            }
        }
        let draft = |shown: &Shown| shown.slots.get("draft").cloned();
        let within = |shown: &Shown| {
            let mut slots = shown.slots.clone();
            slots.remove("draft").map(|_| slots)
        };
        if draft(&before) != draft(&after) && within(now).is_some() && within(now) == within(&after)
        {
            now.slots = after.slots.clone();
        }
        if draft(&before) != draft(&after) {
            if within(&before) == within(&after) && now.slots != after.slots {
                return;
            }
            if draft(now) == draft(&after) {
                let mut made = after.slots.iter();
                self.gone |= made.any(|(key, made)| now.slots.get(key) != Some(made));
                now.slots = before.slots;
            } else {
                self.clash = true;
            }
            return;
        }
        if draft(now) != draft(&after) {
            self.gone |= before.slots != after.slots;
            return;
        }
        let keys = before.slots.keys().chain(after.slots.keys());
        let keys: BTreeSet<&String> = keys.collect();
        for key in keys {
            let (was, made) = (before.slots.get(key), after.slots.get(key));
            if was == made {
                continue;
            }
            if key.split(' ').count() == 3 {
                let there = [was, made, now.slots.get(key)].into_iter().flatten();
                if there.collect::<BTreeSet<_>>().len() > 1 {
                    self.placed.insert(key.clone());
                }
                if was.is_some() == made.is_some() {
                    continue;
                }
            }
            if let Some((row, _)) = key.split_once(' ') {
                if !after.slots.contains_key(row) || before.slots.contains_key(row) {
                    let row = now.slots.contains_key(row);
                    if row && now.slots.get(key) != made && now.slots.get(key) == was {
                        continue;
                    }
                    let there = row && now.slots.get(key) == made;
                    if !there || self.left[way].contains(key) {
                        self.left[way].insert(key.clone());
                        continue;
                    }
                }
            } else if now.slots.get(key) != made {
                self.clash = true;
                continue;
            }
            now.slots.remove(key);
            now.slots.extend(was.map(|was| (key.clone(), was.clone())));
        }
        let there: HashSet<String> = now.slots.keys().cloned().collect();
        let row = |key: &str| key.split_once(' ').map(|(row, _)| row.to_owned());
        now.slots
            .retain(|key, _| row(key).is_none_or(|row| there.contains(&row)));
    }

    fn hides(&self, key: &str) -> bool {
        let row = key.split_once(' ').map(|(row, _)| row);
        row.is_some_and(|row| self.hidden.contains(row)) || self.placed.contains(key)
    }

    fn leaves(&self, way: usize, left: usize) -> bool {
        let known = self.left[way].iter().filter(|key| !self.hides(key));
        let cells = known.map(|key| key.split(' ').take(2).collect::<Vec<_>>());
        let known = cells.collect::<HashSet<_>>().len();
        let more = 2 * self.hidden.len() + self.placed.len() + usize::from(self.several);
        (known..=known + more).contains(&left)
    }

    fn met(&self, now: &Held, held: &Held, texts: bool, told: &str) {
        for (document, shown) in now {
            let ways = self.ways.iter().map(|way| &way[document]);
            let ways: Vec<&Shown> = ways.collect();
            let there: Vec<&char> = shown.texts.keys().collect();
            let was: Vec<&char> = held[document].texts.keys().collect();
            let mixed = |way: &Shown| {
                let moved = |unit: &char| way.texts.contains_key(unit) == there.contains(&unit);
                let units = way.texts.keys().chain(there.iter().copied());
                units.filter(|unit| !moved(unit)).all(|unit| {
                    self.passing.contains(unit) || there.contains(&unit) == was.contains(&unit)
                })
            };
            assert!(
                ways.iter()
                    .any(|way| there == way.texts.keys().collect::<Vec<_>>() || texts && mixed(way)),
                "{there:?} instead of {:?}: {told}",
                ways[0].texts.keys()
            );
            for (unit, marks) in &shown.texts {
                let met = ways.iter().any(|way| way.texts.get(unit) == Some(marks));
                let met = met || texts && ways.iter().all(|way| !way.texts.contains_key(unit));
                assert!(
                    met || self.later.contains(unit),
                    "{unit} is {marks:?} instead of {:?}: {told}",
                    ways[0].texts.get(unit)
                );
            }
            let keys = shown.slots.keys().chain(held[document].slots.keys());
            for key in keys {
                let value = shown.slots.get(key);
                let link = key.split(' ').count() == 3;
                let met = ways.iter().map(|way| way.slots.get(key));
                let mut met =
                    met.map(|met| met == value || link && met.is_some() == value.is_some());
                let met = met.any(|met| met);
                let met = met || !link && self.counts.get(key) == value;
                let was = &held[document].slots;
                let drafted = self.several && was.contains_key("draft");
                let met = met || drafted && was.get(key) == value;
                assert!(met || self.hides(key), "{key} is {value:?}: {told}");
            }
        }
    }
}

fn walked(seed: u64, count: usize) {
    let mut walk = Walk::new(seed);
    for _ in 0..count {
        match walk.steps.below(12) {
            0 | 1 => walk.revert(),
            2 => walk.restore(),
            3 => walk.back_and_forth(),
            _ => walk.change(),
        }
    }
}

#[test]
fn reverting_any_group_takes_back_only_what_it_changed() {
    for seed in seeds(1..13).chain([1_640, 1_880, 2_168, 2_814]) {
        walked(seed, 40);
    }
}

#[test]
fn a_deleted_table_comes_back_although_its_role_lost_another_one_since() {
    let (mut w, area, _) = private_page("Home");
    let [costs, plans] = ["Costs", "Plans"].map(|name| table_in_area(&mut w, &area, name));
    let on = |table: &BlockId| grant(liquid_core::Target::Table(table.clone()), READ);
    let reader = role(&mut w, vec![on(&costs), on(&plans)], vec![]);
    let deleted = delete_table(&mut w, &costs);
    delete_table(&mut w, &plans);
    let restored = w.revert(&owner(), &[deleted]).unwrap();
    assert_eq!(restored.left.notices, ["Later Role settings stay."]);
    assert!(w.tables().unwrap().iter().any(|known| known.id == costs));
    assert!(!w.allows(&reader, &costs).unwrap().read);
}

#[test]
fn deletions_come_back_in_any_order_and_never_widen_rights() {
    use liquid_core::{CellInput, RoleSetup, Step, Target, Trigger};

    let folder = Folder::new("revert");
    for seed in seeds(1..25) {
        let mut steps = Steps(seed);
        let (mut w, area, page) = private_page("Home");
        let added = w
            .add_source(&owner(), &area, None, folder.0.to_str().unwrap())
            .unwrap();
        let source = id_of!(Source, added.created.unwrap());
        let (log, title) = titled_table(&mut w, &area, "Log");
        let t = table_in_area(&mut w, &area, "Tasks");
        let status = field(&mut w, &t, "Status", FieldKind::Select);
        let done = option(&mut w, &t, &status, "Done");
        let flag = field(&mut w, &t, "Flag", FieldKind::Checkbox);
        let targets = [
            Target::Table(log.clone()),
            Target::Page(page.clone()),
            Target::Source(source.clone()),
        ];
        let grants = targets.clone().map(|target| grant(target, READ));
        let role = role(&mut w, grants.into(), vec![]);
        let trigger = Trigger::RowAdded(t.clone());
        let setup = rule(
            "Record",
            trigger.clone(),
            vec![
                Step::AddRow {
                    table: log.clone(),
                    cells: vec![(title, CellInput::Value(Cell::Text("New".into())))],
                },
                Step::Set {
                    field: status.clone(),
                    value: Cell::Select(done.clone()),
                },
                Step::Set {
                    field: flag.clone(),
                    value: Cell::Checkbox(true),
                },
            ],
        );
        let automation = automate(&mut w, setup);
        let deletions = [
            table_deletion(&log),
            Mutation::DeletePage { page: page.clone() },
            Mutation::RemoveSource {
                source: source.clone(),
            },
            remove_field(&t, &flag),
            Mutation::RemoveOption {
                block: t.clone(),
                field: status.clone(),
                option: done.clone(),
            },
        ];
        let settings = |w: &mut Workspace| (w.roles().unwrap(), w.automations().unwrap());
        let visible = |w: &mut Workspace| {
            let fields = w.database(&t).unwrap().unwrap().fields;
            [
                w.tables().unwrap().iter().any(|a| a.id == log),
                w.pages(&area).unwrap().iter().any(|p| p.id == page),
                w.sources(&area).unwrap().iter().any(|s| s.id == source),
                fields.iter().any(|f| f.id == flag),
                fields
                    .iter()
                    .any(|f| f.options.iter().any(|o| o.id == done)),
            ]
        };
        let given = |w: &mut Workspace| {
            let roles = w.roles().unwrap();
            let held = roles.into_iter().find(|known| known.id == role).unwrap();
            targets.clone().map(|target| {
                let mut grants = held.setup.grants.iter();
                grants
                    .find(|grant| grant.target == target)
                    .map_or((false, false), |grant| {
                        (grant.allows.read, grant.allows.apply)
                    })
            })
        };
        let mut deletions: Vec<_> = deletions.into_iter().enumerate().collect();
        let mut deleted = vec![];
        let mut fixed = 0;
        while !deletions.is_empty() || !deleted.is_empty() {
            match steps.below(4) {
                0 if !deletions.is_empty() => {
                    let (index, deletion) = deletions.swap_remove(steps.below(deletions.len()));
                    let had = given(&mut w);
                    let id = apply(&mut w, deletion).unwrap().action;
                    deleted.push((index, id, had, settings(&mut w)));
                }
                1 if !deleted.is_empty() => {
                    let (index, id, had, made) = deleted.swap_remove(steps.below(deleted.len()));
                    let (before, could, later) = (visible(&mut w), given(&mut w), settings(&mut w));
                    w.revert(&owner(), &[id]).unwrap();
                    let (now, can) = (settings(&mut w), given(&mut w));
                    let mut after = before;
                    after[index] = true;
                    assert_eq!(visible(&mut w), after);
                    assert!(made.0 == later.0 || now.0 == later.0, "seed {seed}");
                    assert!(made.1 == later.1 || now.1 == later.1, "seed {seed}");
                    for target in 0..targets.len() {
                        let most = [&could, &had][usize::from(target == index)][target];
                        assert!(can[target].0 <= most.0 && can[target].1 <= most.1);
                    }
                    w.undo(&owner()).unwrap().unwrap();
                    assert_eq!((visible(&mut w), settings(&mut w)), (before, later));
                    w.redo(&owner()).unwrap().unwrap();
                    assert_eq!((visible(&mut w), settings(&mut w)), (after, now));
                }
                2 => {
                    let there = visible(&mut w);
                    let mut grants = vec![];
                    for (index, target) in targets.iter().enumerate() {
                        if there[index] && steps.below(2) == 0 {
                            let edits = index < 2 && steps.below(2) == 0;
                            grants.push(grant(target.clone(), if edits { EDIT } else { READ }));
                        }
                    }
                    let setup = RoleSetup {
                        name: "Narrow".into(),
                        grants,
                        sensitive: vec![],
                    };
                    let role = role.clone();
                    let _ = apply(&mut w, Mutation::SetRole { role, setup });
                }
                3 => {
                    fixed += 1;
                    let setup = rule("Fixed", trigger.clone(), vec![notify(&fixed.to_string())]);
                    let automation = automation.clone();
                    apply(&mut w, Mutation::SetAutomation { automation, setup }).unwrap();
                }
                _ => {}
            }
        }
    }
}

#[test]
fn newer_role_settings_keep_the_protection_that_an_older_revert_would_lift() {
    use liquid_core::{RoleSetup, Target};
    let (mut w, area, page) = private_page("Home");
    let costs = table_in_area(&mut w, &area, "Costs");
    let everywhere = grant(Target::Area(area), EDIT);
    let editor = role(&mut w, vec![everywhere.clone()], vec![]);
    let targets = [
        Mutation::ProtectTable {
            table: costs.clone(),
            roles: vec![editor.clone()],
        },
        Mutation::ProtectPage {
            page,
            roles: vec![editor.clone()],
        },
    ];
    let protected = targets.map(|protect| apply(&mut w, protect).unwrap().action);
    let setup = RoleSetup {
        name: "Editor".into(),
        grants: vec![everywhere],
        sensitive: vec![],
    };
    let role = editor.clone();
    apply(&mut w, Mutation::SetRole { role, setup }).unwrap();
    for id in protected {
        assert_eq!(w.revert(&owner(), &[id]), Err(Error::Conflict));
    }
    assert!(!w.allows(&editor, &costs).unwrap().apply);
}

#[test]
fn a_newer_setup_never_keeps_an_automation_on_or_a_role_renamed() {
    use liquid_core::{RoleSetup, Target, Trigger};
    let (mut w, area, _) = private_page("Home");
    let t = table_in_area(&mut w, &area, "Tasks");
    let setup = |text| rule("Tell", Trigger::RowAdded(t.clone()), vec![notify(text)]);
    let automation = automate(&mut w, setup("New"));
    let off = Mutation::SetAutomationOn {
        automation: automation.clone(),
        on: false,
    };
    apply(&mut w, off).unwrap();
    let on = apply(&mut w, switch_on(&automation)).unwrap().action;
    let setup = setup("Newer");
    apply(&mut w, Mutation::SetAutomation { automation, setup }).unwrap();
    w.revert(&owner(), &[on]).unwrap();
    assert!(!w.automations().unwrap()[0].on);

    let known = role(&mut w, vec![], vec![]);
    let mut set = |name: &str, grants| {
        let setup = RoleSetup {
            name: name.into(),
            grants,
            sensitive: vec![],
        };
        let role = known.clone();
        apply(&mut w, Mutation::SetRole { role, setup })
            .unwrap()
            .action
    };
    let renamed = set("Wide", vec![]);
    let later = vec![grant(Target::Table(t.clone()), READ)];
    set("Wide", later.clone());
    w.revert(&owner(), &[renamed]).unwrap();
    let roles = w.roles().unwrap();
    let now = &roles.iter().find(|role| role.id == known).unwrap().setup;
    assert_eq!((now.name.as_str(), &now.grants), ("Narrow", &later));
}

#[test]
fn newer_filters_and_chart_stay_while_the_tab_name_goes_back() {
    use liquid_core::{ChartSource, ChartValue, Match};
    let (mut w, _, page) = private_page("Home");
    let (t, view) = table(&mut w, &page, "Tasks");
    let title = first_field(&mut w, &t);
    let read = |w: &mut Workspace| w.view(&page, &view).unwrap().unwrap().tabs.remove(0);
    let tab = read(&mut w);
    let set = |name, ask| Mutation::SetTab {
        target: (page.clone(), view.clone()).into(),
        tab: tab.id.clone(),
        change: tab_change(|it| {
            it.name = name;
            it.filters = Some(vec![filter(&title, ask)]);
        }),
    };
    let block = chart_block(&mut w, &page);
    let count = set_chart(
        &page,
        &block,
        ChartSource::Table(t.clone()),
        ChartValue::Count,
    );
    let chart = apply(&mut w, count).unwrap().action;
    let change = apply(&mut w, set(Some("Only".into()), Match::Empty))
        .unwrap()
        .action;
    apply(&mut w, set(None, Match::NotEmpty)).unwrap();
    let mut setup = w.chart(&page, &block).unwrap().unwrap().setup;
    setup.kind = liquid_core::ChartKind::Pie;
    apply(&mut w, chart_change(&page, &block, setup.clone())).unwrap();
    assert_eq!(
        w.revert(&owner(), std::slice::from_ref(&chart)),
        Err(Error::Conflict)
    );
    let restored = w.revert(&owner(), &[chart, change]).unwrap();
    assert_eq!(restored.left.notices.len(), 2);
    let now = read(&mut w).setup;
    assert_eq!(now.name, tab.setup.name);
    assert_eq!(now.filters, [filter(&title, Match::NotEmpty)]);
    assert_eq!(w.chart(&page, &block).unwrap().unwrap().setup, setup);
}
