use std::collections::{BTreeMap, BTreeSet, HashSet};

use super::{Chance, Flaky, agrees, apply, created, new_page, row_query};
use crate::{
    ActionId, Actor, BlockId, Cell, Created, Document, Error, FieldId, FieldKind, FieldMove,
    Mutation, Operation, PageId, PersonId, Place, Purge, RowId, Workspace, row_move,
};

const TABLES: [&str; 3] = ["Tickets", "Requests", "Ideas"];
const STEPS: usize = 45;

struct World {
    w: Workspace<Flaky>,
    chance: Chance,
    pages: Vec<PageId>,
    tables: Vec<BlockId>,
    links: Vec<FieldId>,
    ids: BTreeMap<PageId, String>,
    said: Vec<(ActionId, PageId, String)>,
    purged: HashSet<PageId>,
}

fn gives_ids(operation: &Operation) -> bool {
    matches!(operation, Operation::Mutation(Mutation::AddIdField { .. }))
}

fn every_row() -> crate::RowQuery {
    crate::RowQuery {
        limit: usize::MAX,
        ..row_query()
    }
}

fn owner() -> Actor {
    Actor::Person(PersonId::new("benni"))
}

#[test]
fn grouping_opens_only_the_tables_that_linked_rows_went_to() {
    let mut world = World::new(1);
    let [tickets, requests, ideas] = [0, 1, 2].map(|at| world.tables[at].clone());
    let rows = world.rows(&tickets);
    let linking = world.rows(&requests).remove(0);
    let link = Mutation::SetCell {
        block: requests.clone(),
        row: linking,
        field: world.links[1].clone(),
        value: Cell::Links(vec![rows[0].clone()]),
    };
    apply(&mut world.w, link).unwrap();
    let to_ideas = |row: &RowId| Mutation::MoveRows {
        from: tickets.clone(),
        rows: vec![row.clone()],
        to: ideas.clone(),
        fields: Vec::new(),
        apart: false,
    };
    for (moved, groups) in [(1, 2), (0, 2)] {
        apply(&mut world.w, to_ideas(&rows[moved])).unwrap();
        world.w.docs.remove(&Document::Table(ideas.clone()));
        let found = world.w.groups(&requests, &every_row(), &world.links[1]);
        assert_eq!(found.unwrap().groups.len(), groups);
        let opened = world.w.docs.contains_key(&Document::Table(ideas.clone()));
        assert_eq!(opened, moved == 0);
    }
}

impl World {
    fn new(seed: u64) -> Self {
        let mut w = Workspace::create(PersonId::new("benni"), Flaky::default()).unwrap();
        let (_, page) = new_page(&mut w);
        let (_, other) = new_page(&mut w);
        let pages = vec![page.clone(), other.clone()];
        let mut world = Self {
            w,
            chance: Chance(seed),
            pages,
            tables: Vec::new(),
            links: Vec::new(),
            ids: BTreeMap::new(),
            said: Vec::new(),
            purged: HashSet::new(),
        };
        for (at, name) in TABLES.iter().enumerate() {
            let on = if at < 2 { &page } else { &other };
            world.add_table(on, name);
            for _ in 0..3 {
                world.add_row(at);
            }
        }
        world
    }

    fn add_table(&mut self, page: &PageId, name: &str) {
        let table = Mutation::AddDatabaseBlock {
            page: page.clone(),
            after: None,
            name: name.into(),
            layout: crate::Layout::Table,
            id: None,
        };
        let Created::Block { block, .. } = created(&mut self.w, table) else {
            panic!("a Table")
        };
        let ids = Mutation::AddIdField {
            block: block.clone(),
            place: Place::Last,
            name: "ID".into(),
            prefix: name[..1].into(),
            numbers: None,
        };
        created(&mut self.w, ids);
        for (name, kind) in [
            (name.to_lowercase(), FieldKind::Number),
            ("Linked".to_owned(), FieldKind::Link),
        ] {
            let field = Mutation::AddField {
                block: block.clone(),
                place: Place::Last,
                name,
                kind,
            };
            let Created::Field(field) = created(&mut self.w, field) else {
                panic!("a field")
            };
            if kind == FieldKind::Link {
                let link = Mutation::SetFieldLink {
                    block: block.clone(),
                    field: field.clone(),
                    table: Some(self.tables.first().unwrap_or(&block).clone()),
                };
                apply(&mut self.w, link).unwrap();
                self.links.push(field);
            }
        }
        self.tables.push(block);
    }

    fn add_row(&mut self, table: usize) {
        let added = Mutation::AddRow {
            block: self.tables[table].clone(),
            place: Place::Last,
            cells: Vec::new(),
        };
        apply(&mut self.w, added).ok();
    }

    fn rows(&mut self, table: &BlockId) -> Vec<RowId> {
        match self.w.rows(table, &every_row()) {
            Ok(window) => window.rows.into_iter().map(|row| row.id).collect(),
            Err(Error::NotFound) => Vec::new(),
            Err(error) => panic!("{error:?}"),
        }
    }

    fn live(&mut self) -> BTreeMap<PageId, (BlockId, RowId)> {
        let mut live = BTreeMap::new();
        for table in self.tables.clone() {
            if self.w.table_name(&table).unwrap().is_none() {
                continue;
            }
            for row in self.rows(&table) {
                let page = self.w.row_page(&table, &row).unwrap();
                let at = (table.clone(), row);
                assert!(live.insert(page, at).is_none(), "a Page with two rows");
            }
        }
        live
    }

    fn some_row(&mut self) -> Option<(PageId, (BlockId, RowId))> {
        let tables = self.tables.clone().into_iter();
        let live: Vec<_> = tables
            .flat_map(|table| {
                let rows = self.rows(&table).into_iter();
                rows.map(move |row| (table.clone(), row))
                    .collect::<Vec<_>>()
            })
            .collect();
        let (table, row) = live.get(self.chance.below(live.len().max(1)))?.clone();
        let page = self.w.row_page(&table, &row).unwrap();
        Some((page, (table, row)))
    }

    fn matching(&mut self, from: &BlockId, to: &BlockId) -> Vec<(FieldId, FieldMove)> {
        let source = self.w.database(from).unwrap().unwrap();
        let target = self.w.database(to).unwrap().unwrap();
        let numbers = |fields: &[crate::Field]| -> Vec<FieldId> {
            let numbers = fields
                .iter()
                .filter(|field| field.kind == FieldKind::Number);
            numbers.map(|field| field.id.clone()).collect()
        };
        let mut open = numbers(&target.fields);
        let mut matching = Vec::new();
        for field in numbers(&source.fields) {
            let how = match self.chance.below(8) {
                0 => FieldMove::Page,
                1 => FieldMove::LeaveOut,
                2 if target.fields.len() < 7 => FieldMove::Add,
                _ => match open.pop() {
                    Some(field) => FieldMove::Into {
                        field,
                        options: Vec::new(),
                    },
                    None => continue,
                },
            };
            matching.push((field, how));
        }
        matching
    }

    fn try_undone(&mut self, undone: Result<Option<crate::Applied>, Error>) -> bool {
        match undone {
            Ok(done) => done.is_some(),
            Err(Error::Conflict | Error::Purged | Error::NoChange | Error::MovedSince(_)) => false,
            Err(error) => panic!("{error:?}"),
        }
    }

    fn moves(&mut self, action: &ActionId) -> Option<bool> {
        let actions = self.w.history(None, usize::MAX).unwrap();
        let mut id = action.clone();
        loop {
            let found = actions.iter().find(|known| known.id == id).unwrap();
            match &found.operation {
                Operation::Mutation(Mutation::MoveRows { apart, .. }) => return Some(*apart),
                Operation::Revert { reverted, .. } => id = reverted[0].clone(),
                _ => return None,
            }
        }
    }

    fn newest(&mut self) -> ActionId {
        self.w.history(None, 1).unwrap()[0].id.clone()
    }

    fn step(&mut self) -> String {
        let before: BTreeSet<PageId> = self.live().into_keys().collect();
        let mut moved = None;
        let done = match self.chance.below(20) {
            0..=2 => {
                let table = self.chance.below(3);
                self.add_row(table);
                "add"
            }
            3..=8 => {
                let Some((_, (from, row))) = self.some_row() else {
                    return "nothing".into();
                };
                let to = self.tables[self.chance.below(3)].clone();
                if self.w.table_name(&to).unwrap().is_none() {
                    return "nothing".into();
                }
                let mut rows = vec![row];
                let others = self.rows(&from);
                if self.chance.below(3) == 0 {
                    rows.extend(others.into_iter().find(|other| *other != rows[0]));
                }
                let fields = self.matching(&from, &to);
                let apart = self.chance.below(3) == 0;
                let moving = Mutation::MoveRows {
                    from: from.clone(),
                    rows,
                    to: to.clone(),
                    fields,
                    apart,
                };
                match apply(&mut self.w, moving) {
                    Ok(_) => assert_ne!(from, to),
                    Err(error) => assert_eq!((error, &from), (Error::NoChange, &to)),
                }
                moved = Some(apart);
                "move"
            }
            9 | 10 => {
                let Some((_, (table, row))) = self.some_row() else {
                    return "nothing".into();
                };
                let database = self.w.database(&table).unwrap().unwrap();
                let number = database
                    .fields
                    .iter()
                    .find(|field| field.kind == FieldKind::Number);
                let Some(number) = number.map(|field| field.id.clone()) else {
                    return "nothing".into();
                };
                let value = Cell::Number(self.chance.below(100) as f64);
                let set = Mutation::SetCell {
                    block: table,
                    row,
                    field: number,
                    value,
                };
                apply(&mut self.w, set).ok();
                "set"
            }
            11 => {
                let (first, at) = (self.tables[0].clone(), self.chance.below(3));
                let (from, link) = (self.tables[at].clone(), self.links[at].clone());
                let (targets, rows) = (self.rows(&first), self.rows(&from));
                if targets.is_empty() || rows.is_empty() {
                    return "nothing".into();
                }
                let to = targets[self.chance.below(targets.len())].clone();
                let set = Mutation::SetCell {
                    block: from,
                    row: rows[self.chance.below(rows.len())].clone(),
                    field: link,
                    value: Cell::Links(vec![to]),
                };
                apply(&mut self.w, set).ok();
                "link"
            }
            12 => {
                let Some((page, _)) = self.some_row() else {
                    return "nothing".into();
                };
                let text = format!("said {}", self.said.len());
                if self.chance.below(2) == 0 {
                    let words = Mutation::AddSection {
                        id: None,
                        page,
                        after: None,
                        text,
                    };
                    apply(&mut self.w, words).unwrap();
                } else {
                    let words = Mutation::AddComment {
                        page: page.clone(),
                        text: text.clone(),
                        answers: None,
                        id: None,
                    };
                    let action = apply(&mut self.w, words).unwrap().action;
                    self.said.push((action, page, text));
                }
                "say"
            }
            13 | 14 => {
                let undone = self.w.undo(&owner());
                if self.try_undone(undone) {
                    let newest = self.newest();
                    moved = self.moves(&newest);
                }
                "undo"
            }
            15 => {
                let redone = self.w.redo(&owner());
                if self.try_undone(redone) {
                    let newest = self.newest();
                    moved = self.moves(&newest);
                }
                "redo"
            }
            16 => {
                let mut actions = self.w.history(None, 12).unwrap();
                actions.retain(|action| !gives_ids(&action.operation));
                let id = actions[self.chance.below(actions.len())].id.clone();
                let moves = self.moves(&id);
                let reverted = self.w.revert(&owner(), &[id]).map(Some);
                moved = moves.filter(|_| self.try_undone(reverted));
                "revert"
            }
            17 => {
                let Some((_, (block, row))) = self.some_row() else {
                    return "nothing".into();
                };
                match self.chance.below(5) {
                    0 => apply(&mut self.w, Mutation::DeleteTable { block }).unwrap(),
                    _ => apply(&mut self.w, Mutation::RemoveRow { block, row }).unwrap(),
                };
                "delete"
            }
            18 => {
                let table = self.tables[self.chance.below(3)].clone();
                let gone = self.w.documents_of_gone_rows(&table).unwrap();
                self.w.purge(&owner(), &Purge::Table(table)).ok();
                for document in gone {
                    if let Document::Page(page) | Document::Comments(page) = document {
                        assert!(!before.contains(&page), "a living row lost its Page");
                        self.purged.insert(page);
                    }
                }
                moved = Some(false);
                "purge"
            }
            _ => {
                let page = self.pages[self.chance.below(2)].clone();
                let versions = self.w.versions(&page).unwrap();
                let to = versions[self.chance.below(versions.len())].after.clone();
                let restored = self.w.restore(&owner(), &page, &to).map(Some);
                self.try_undone(restored);
                "restore"
            }
        };
        if let Some(apart) = moved {
            let after: BTreeSet<PageId> = self.live().into_keys().collect();
            assert!(after.len() >= before.len(), "{done} lost a row");
            assert!(apart || after.is_superset(&before), "{done} lost a Page");
            let mut tables = self.tables.clone().into_iter();
            if tables.all(|table| self.w.table_name(&table).unwrap().is_some()) {
                assert_eq!(after.len(), before.len(), "{done} made a row");
            }
        }
        done.into()
    }

    fn comments_made(&mut self) -> BTreeMap<PageId, BTreeSet<String>> {
        let mut undone = HashSet::new();
        for action in self.w.history(None, usize::MAX).unwrap() {
            if let Operation::Revert { reverted, .. } = action.operation
                && !undone.contains(&action.id)
            {
                undone.extend(reverted);
            }
        }
        let mut made: BTreeMap<PageId, BTreeSet<String>> = BTreeMap::new();
        for (action, page, text) in &self.said {
            if !undone.contains(action) {
                let said = made.entry(page.clone()).or_default();
                said.insert(text.clone());
            }
        }
        made
    }

    fn check(&mut self, step: &str) {
        agrees(&mut self.w, step);
        let live = self.live();
        let made = self.comments_made();
        let ids = self.shown_ids();
        let mut shown = HashSet::new();
        for (page, (table, row)) in &live {
            let at = Some((table.clone(), row.clone()));
            assert_eq!(self.w.row_of(page).unwrap(), at, "{step}");
            let place = self.w.place_of_row(table, row).unwrap().unwrap();
            assert_eq!((&place.page, &place.row), (page, row), "{step}");
            let comments = self.w.comments(page).unwrap().into_iter();
            let comments: BTreeSet<String> = comments.map(|comment| comment.text).collect();
            assert_eq!(
                comments,
                made.get(page).cloned().unwrap_or_default(),
                "{step}"
            );
            assert!(!self.purged.contains(page), "{step} brought {page} back");
            let Some(id) = ids.get(&(table.clone(), row.clone())).cloned() else {
                continue;
            };
            assert!(shown.insert(id.clone()), "{step} gave {id} to two rows");
            let found = self.w.rows_with_id(&id).unwrap();
            assert_eq!(found, [(table.clone(), row.clone())], "{step} {id}");
            let known = self.ids.entry(page.clone()).or_insert_with(|| id.clone());
            assert_eq!(*known, id, "{step} changed an ID");
        }
        for table in self.tables.clone() {
            let Ok(doc) = self.w.doc(&Document::Table(table.clone())) else {
                continue;
            };
            let gone = row_move::all_moved(doc, &table);
            let closed = gone
                .iter()
                .map(|(row, _)| row_move::moved(doc, &table, row)?.closed);
            let closed: Vec<Option<PageId>> = closed.collect();
            for ((row, to), closed) in gone.into_iter().zip(closed) {
                if let Some(page) = closed {
                    self.check_closed(&page, (&table, &row), made.get(&page), step);
                }
                assert_eq!(self.w.living(&table, &row).unwrap(), to, "{step}");
                assert_eq!(self.w.living(&to.0, &to.1).unwrap(), to, "{step}");
                assert!(!self.rows(&table).contains(&row), "{step}");
            }
        }
    }

    fn check_closed(
        &mut self,
        page: &PageId,
        (table, row): (&BlockId, &RowId),
        made: Option<&BTreeSet<String>>,
        step: &str,
    ) {
        let (there, now) = self.w.living(table, row).unwrap();
        let stands = self.w.table_name(table).unwrap().is_some();
        if !stands || !self.rows(&there).contains(&now) {
            assert!(self.w.comments(page).is_err(), "{step} still shows {page}");
            return;
        }
        let within = self.w.row_of(page).unwrap().map(|(within, _)| within);
        assert_eq!(within.as_ref(), Some(table), "{step}");
        assert!(!self.purged.contains(page), "{step} brought {page} back");
        let comments = self.w.comments(page).unwrap().into_iter();
        let comments: BTreeSet<String> = comments.map(|comment| comment.text).collect();
        assert_eq!(comments, made.cloned().unwrap_or_default(), "{step}");
        let words = Mutation::AddSection {
            id: None,
            page: page.clone(),
            after: None,
            text: "late".into(),
        };
        let refused = apply(&mut self.w, words).unwrap_err();
        assert!(matches!(refused, Error::Refused(_)), "{step} {refused:?}");
    }

    fn shown_ids(&mut self) -> BTreeMap<(BlockId, RowId), String> {
        let mut shown = BTreeMap::new();
        for table in self.tables.clone() {
            let rows = self.w.rows(&table, &every_row());
            for row in rows.map_or_else(|_| Vec::new(), |window| window.rows) {
                let mut cells = row.cells.iter();
                let id = cells.find_map(|(_, cell)| match cell {
                    Cell::Id(id) => Some(id.to_string()),
                    _ => None,
                });
                shown.extend(id.map(|id| ((table.clone(), row.id.clone()), id)));
            }
        }
        shown
    }
}

#[test]
fn every_id_leads_to_one_living_row_or_none_whatever_is_moved_undone_and_purged() {
    for seed in 0..6 {
        let mut world = World::new(seed);
        for at in 0..STEPS {
            let done = world.step();
            world.check(&format!("seed {seed} step {at} {done}"));
        }
    }
}
