use std::collections::{BTreeMap, BTreeSet, HashSet};

use serde_json::{Value, json};

use super::history_entries::versions_asking;
use super::wander::stand_last;
use super::{Chance, Flaky, agrees, apply, created, new_page, read, row_query};
use crate::database::Index;
use crate::{
    ActionId, Actor, AgentProfileId, Allows, BlockId, Cell, Created, Document, Error, Field,
    FieldId, FieldKind, FieldMove, Filter, Grant, Layout, Match, Mutation, Operation, PageId,
    PersonId, Place, Purge, RoleSetup, Row, RowId, TabChange, Target, ViewId, Workspace, row_move,
};

const TABLES: [&str; 3] = ["Tickets", "Requests", "Ideas"];
const STEPS: usize = 45;
const KINDS: [FieldKind; 6] = [
    FieldKind::Text,
    FieldKind::Number,
    FieldKind::Date,
    FieldKind::Checkbox,
    FieldKind::Select,
    FieldKind::Link,
];

struct Held {
    name: String,
    row: Option<(BlockId, RowId)>,
}

struct Went {
    stays: Vec<Held>,
    all: Vec<Held>,
    known: Vec<(RowId, Vec<FieldId>)>,
}

struct Standing {
    page: PageId,
    at: (BlockId, RowId),
    id: Option<String>,
}

struct World {
    w: Workspace<Flaky>,
    chance: Chance,
    pages: Vec<PageId>,
    tables: Vec<BlockId>,
    views: Vec<ViewId>,
    links: Vec<FieldId>,
    values: usize,
    ids: BTreeMap<PageId, String>,
    said: Vec<(ActionId, PageId, String)>,
    purged: HashSet<PageId>,
    standing: Vec<Standing>,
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
    let others = Mutation::RemoveRows {
        block: requests.clone(),
        rows: world.rows(&requests),
    };
    apply(&mut world.w, others).unwrap();
    for linked in [vec![rows[0].clone()], Vec::new()] {
        let field = world.links[1].clone();
        let cells = linked
            .into_iter()
            .map(|row| (field.clone(), Cell::Links(vec![row])));
        let linking = Mutation::AddRow {
            block: requests.clone(),
            place: Place::Last,
            cells: cells.collect(),
        };
        apply(&mut world.w, linking).unwrap();
    }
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
            views: Vec::new(),
            links: Vec::new(),
            values: 1_000,
            ids: BTreeMap::new(),
            said: Vec::new(),
            purged: HashSet::new(),
            standing: Vec::new(),
        };
        for (at, name) in TABLES.iter().enumerate() {
            let on = if at < 2 { &page } else { &other };
            world.add_table(on, name);
        }
        for at in 0..TABLES.len() {
            world.add_ideas_field(at);
            world.change_kind(at, 0);
            for _ in 0..3 {
                world.add_row(at);
            }
        }
        world.look();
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
        let Created::Block { block, view } = created(&mut self.w, table) else {
            panic!("a Table")
        };
        self.views.push(view);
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
            (format!("{name} note"), FieldKind::Text),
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

    fn add_ideas_field(&mut self, at: usize) {
        let block = self.tables[at].clone();
        let field = Mutation::AddField {
            block: block.clone(),
            place: Place::Last,
            name: "Idea".into(),
            kind: FieldKind::Link,
        };
        let Created::Field(field) = created(&mut self.w, field) else {
            panic!("a field")
        };
        let link = Mutation::SetFieldLink {
            block,
            field,
            table: Some(self.tables[2].clone()),
        };
        apply(&mut self.w, link).unwrap();
    }

    fn change_kind(&mut self, table: usize, field: usize) {
        let block = self.tables[table].clone();
        let Some(database) = self.w.database(&block).unwrap() else {
            return;
        };
        let field = &database.fields[field % database.fields.len()];
        if field.kind == FieldKind::Id || self.links.contains(&field.id) {
            return;
        }
        let kind = KINDS[self.chance.below(KINDS.len())];
        let change = Mutation::SetFieldKind {
            block: block.clone(),
            field: field.id.clone(),
            kind,
            several: self.chance.below(2) == 0 && matches!(kind, FieldKind::Select),
        };
        let field = field.id.clone();
        if apply(&mut self.w, change).is_ok() && kind == FieldKind::Link {
            let table = Some(self.tables[self.chance.below(3)].clone());
            let link = Mutation::SetFieldLink {
                block,
                field,
                table,
            };
            let _ = apply(&mut self.w, link);
        }
    }

    fn some_value(&mut self, field: &Field) -> Cell {
        self.values += 1;
        let value = self.values;
        match field.kind {
            FieldKind::Text => Cell::Text(format!("note {value}")),
            FieldKind::Number => Cell::Number(value as f64),
            FieldKind::Date => Cell::Date(format!("{}-02-03", value + 1_000)),
            FieldKind::Checkbox => Cell::Checkbox(true),
            FieldKind::Select => match field.options.len() {
                0 => Cell::Empty,
                known => Cell::Select(field.options[self.chance.below(known)].id.clone()),
            },
            FieldKind::Link => {
                let rows = field.link.clone().map(|table| self.rows(&table));
                let rows = rows.unwrap_or_default();
                match rows.len() {
                    0 => Cell::Empty,
                    known => Cell::Links(vec![rows[self.chance.below(known)].clone()]),
                }
            }
            _ => Cell::Empty,
        }
    }

    fn add_row(&mut self, table: usize) {
        let block = self.tables[table].clone();
        let Some(database) = self.w.database(&block).unwrap() else {
            return;
        };
        let mut cells = Vec::new();
        for field in &database.fields {
            let value = self.some_value(field);
            if value != Cell::Empty && self.chance.below(4) > 0 {
                cells.push((field.id.clone(), value));
            }
        }
        let added = Mutation::AddRow {
            block,
            place: Place::Last,
            cells,
        };
        apply(&mut self.w, added).unwrap();
    }

    fn row(&mut self, table: &BlockId, row: &RowId) -> Row {
        let rows = self.w.rows(table, &every_row()).unwrap().rows;
        rows.into_iter().find(|known| known.id == *row).unwrap()
    }

    fn held(&mut self, table: &BlockId, row: &RowId, fields: &[Field]) -> Vec<Held> {
        let row = self.row(table, row);
        let mut held = Vec::new();
        for field in fields {
            match row.cell(&field.id) {
                Some(Cell::Links(_)) => {
                    let linked = row.links.iter().filter(|(id, _)| *id == field.id);
                    held.extend(linked.flat_map(|(_, rows)| rows).map(|linked| Held {
                        name: linked.name.clone(),
                        row: Some((linked.table.clone(), linked.id.clone())),
                    }));
                }
                Some(cell) if !row_move::leaves_nothing(field.kind) => {
                    let text = cell.text(field);
                    let names = text.split(", ").filter(|name| !name.is_empty());
                    held.extend(names.map(|name| Held {
                        name: name.to_owned(),
                        row: None,
                    }));
                }
                _ => {}
            }
        }
        held
    }

    fn same(&mut self, one: &Held, other: &Held) -> bool {
        match (&one.row, &other.row) {
            (Some((table, row)), Some((there, now))) => {
                self.w.living(table, row).unwrap() == self.w.living(there, now).unwrap()
            }
            _ => one.name == other.name,
        }
    }

    fn check_arrived(&mut self, went: &Went, (table, row): (&BlockId, &RowId), step: &str) {
        let mut fields = self.w.database(table).unwrap().unwrap().fields;
        let there = self.held(table, row, &fields);
        let page = self.w.row_page(table, row).unwrap();
        let written = format!("{:?}", self.w.page_text(&page).unwrap());
        for value in &went.stays {
            let stands = there.iter().any(|held| self.same(value, held));
            let name = &value.name;
            assert!(stands || written.contains(name), "{step} lost {name}");
        }
        if let Some((_, taken)) = went.known.iter().find(|(known, _)| known == row) {
            let title = fields[0].id.clone();
            fields.retain(|field| field.id == title || taken.contains(&field.id));
        }
        for value in self.held(table, row, &fields) {
            let known = went.all.iter().any(|held| self.same(&value, held));
            assert!(known, "{step} brought {} back", value.name);
        }
    }

    fn going(&mut self, from: &BlockId, row: &RowId, stays: &[Field], to: &BlockId) -> Went {
        let fields = self.w.database(from).unwrap().unwrap().fields;
        let doc = self.w.doc(&Document::Table(from.clone())).unwrap();
        let earlier = row_move::kept(doc, from, row).map_or_else(Vec::new, |kept| kept.from);
        let mut known = Vec::new();
        for (_, place) in earlier.into_iter().filter(|(table, _)| table == to) {
            let doc = self.w.doc(&Document::Table(to.clone())).unwrap();
            let went = row_move::moved(doc, to, &place).unwrap().fields.into_iter();
            let taken = went.filter(|(_, how)| matches!(how, FieldMove::Into { .. }));
            known.push((place, taken.map(|(field, _)| field).collect()));
        }
        Went {
            stays: self.held(from, row, stays),
            all: self.held(from, row, &fields),
            known,
        }
    }

    fn move_over(&mut self, from: &BlockId, rows: Vec<RowId>, to: &BlockId) -> Vec<RowId> {
        let fields = self.matching(from, to);
        let apart = self.chance.below(3) == 0;
        let known = self.w.database(from).unwrap().unwrap().fields;
        let mut stays = known;
        stays.retain(|field| {
            let mut told = fields.iter().filter(|(from, _)| *from == field.id);
            !told.any(|(_, how)| *how == FieldMove::LeaveOut)
        });
        let held: Vec<_> = rows
            .iter()
            .map(|row| self.going(from, row, &stays, to))
            .collect();
        let moving = Mutation::MoveRows {
            from: from.clone(),
            rows: rows.clone(),
            to: to.clone(),
            fields,
            apart,
        };
        let step = format!("{moving:?}");
        let Created::Rows(made) = created(&mut self.w, moving) else {
            panic!("the moved rows")
        };
        assert_eq!(made.len(), rows.len(), "{step}");
        assert!(stand_last(&mut self.w, to, &made), "{step}");
        let left = self.rows(from);
        for ((row, made), held) in rows.iter().zip(&made).zip(&held) {
            assert!(!left.contains(row), "{step}");
            let at = (to.clone(), made.clone());
            assert_eq!(self.w.living(from, row).unwrap(), at, "{step}");
            self.check_arrived(held, (to, made), &step);
        }
        made
    }

    fn change_there_and_return(&mut self) -> Option<&'static str> {
        let (_, (table, row)) = self.some_row()?;
        let there = self.other_table(&table)?;
        let now = self.move_over(&table, vec![row], &there).remove(0);
        let title = self.w.database(&there).unwrap().unwrap().fields.remove(0);
        let value = match self.chance.below(3) {
            0 => Cell::Empty,
            _ => self.some_value(&title),
        };
        let change = Mutation::SetCell {
            block: there.clone(),
            row: now.clone(),
            field: title.id,
            value,
        };
        let _ = apply(&mut self.w, change);
        self.move_over(&there, vec![now], &table);
        Some("changed there and returned")
    }

    fn other_table(&mut self, table: &BlockId) -> Option<BlockId> {
        let mut others = self.tables.clone();
        others.retain(|other| other != table && self.w.table_name(other).unwrap().is_some());
        match others.len() {
            0 => None,
            known => Some(others.swap_remove(self.chance.below(known))),
        }
    }

    fn move_on_and_undo_at_once(&mut self) -> Option<&'static str> {
        let (first, (mut table, mut row)) = self.some_row()?;
        let before = read(&mut self.w);
        let mut actions = Vec::new();
        for _ in 0..2 + self.chance.below(2) {
            let to = self.other_table(&table)?;
            row = self.move_over(&table, vec![row], &to).remove(0);
            table = to;
            actions.push(self.newest());
        }
        let page = self.w.row_page(&table, &row).unwrap();
        let (later, refuses) = match self.chance.below(4) {
            0 => {
                let words = Mutation::AddSection {
                    id: None,
                    page: page.clone(),
                    after: None,
                    text: "changed since".into(),
                };
                (Some(words), page != first)
            }
            1 => {
                let fields = self.w.database(&table).unwrap().unwrap().fields;
                let field = &fields[self.chance.below(fields.len())];
                let cell = Mutation::SetCell {
                    block: table.clone(),
                    row: row.clone(),
                    field: field.id.clone(),
                    value: self.some_value(field),
                };
                (Some(cell), true)
            }
            _ => (None, false),
        };
        let changed = later.is_some_and(|later| apply(&mut self.w, later).is_ok());
        let undone = self.w.revert(&owner(), &actions);
        if changed && refuses {
            let refused = undone.unwrap_err();
            assert!(matches!(refused, Error::MovedSince(_)), "{refused:?}");
            return Some("several moves");
        }
        undone.unwrap();
        if changed {
            let written = format!("{:?}", self.w.page_text(&first).unwrap());
            assert!(written.contains("changed since"), "{written}");
        } else {
            assert_eq!(read(&mut self.w), before, "several moves undone");
        }
        Some("several moves undone")
    }

    fn rows(&mut self, table: &BlockId) -> Vec<RowId> {
        match self.w.rows(table, &every_row()) {
            Ok(window) => window.rows.into_iter().map(|row| row.id).collect(),
            Err(Error::NotFound) => Vec::new(),
            Err(error) => panic!("{error:?}"),
        }
    }

    fn look(&mut self) {
        let mut standing = Vec::new();
        let mut pages = HashSet::new();
        for table in self.tables.clone() {
            let rows = match self.w.rows(&table, &every_row()) {
                Ok(window) => window.rows,
                Err(Error::NotFound) => continue,
                Err(error) => panic!("{error:?}"),
            };
            for row in rows {
                let page = self.w.row_page(&table, &row.id).unwrap();
                assert!(pages.insert(page.clone()), "a Page with two rows");
                let id = row.cells.iter().find_map(|(_, cell)| match cell {
                    Cell::Id(id) => Some(id.to_string()),
                    _ => None,
                });
                let at = (table.clone(), row.id);
                standing.push(Standing { page, at, id });
            }
        }
        self.standing = standing;
    }

    fn pages_standing(&self) -> BTreeSet<PageId> {
        let pages = self.standing.iter().map(|standing| standing.page.clone());
        pages.collect()
    }

    fn stands(&self, at: &(BlockId, RowId)) -> bool {
        self.standing.iter().any(|standing| standing.at == *at)
    }

    fn some_row(&mut self) -> Option<(PageId, (BlockId, RowId))> {
        let chosen = self.chance.below(self.standing.len().max(1));
        let standing = self.standing.get(chosen)?;
        Some((standing.page.clone(), standing.at.clone()))
    }

    fn matching(&mut self, from: &BlockId, to: &BlockId) -> Vec<(FieldId, FieldMove)> {
        let source = self.w.database(from).unwrap().unwrap().fields;
        let mut open = self.w.database(to).unwrap().unwrap().fields;
        let room = open.len() < 9;
        open.remove(0);
        let mut matching = Vec::new();
        for field in &source[1..] {
            if row_move::leaves_nothing(field.kind) {
                continue;
            }
            let how = match self.chance.below(8) {
                0 => FieldMove::Page,
                1 => FieldMove::LeaveOut,
                2 if room => FieldMove::Add,
                _ => match open.iter().position(|to| row_move::fits(field, to)) {
                    Some(at) => FieldMove::Into {
                        field: open.remove(at).id,
                        options: Vec::new(),
                    },
                    None => continue,
                },
            };
            matching.push((field.id.clone(), how));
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
        let before = self.pages_standing();
        let mut moved = None;
        let done = match self.chance.below(25) {
            0..=2 => {
                let table = self.chance.below(3);
                self.add_row(table);
                "add"
            }
            3..=8 => {
                let Some((_, (from, row))) = self.some_row() else {
                    return "nothing".into();
                };
                let Some(to) = self.other_table(&from) else {
                    return "nothing".into();
                };
                let mut rows = vec![row];
                let others = self.rows(&from);
                if self.chance.below(3) == 0 {
                    rows.extend(others.into_iter().find(|other| *other != rows[0]));
                }
                self.move_over(&from, rows, &to);
                let newest = self.newest();
                moved = self.moves(&newest);
                "move"
            }
            9 | 10 => {
                let Some((_, (table, row))) = self.some_row() else {
                    return "nothing".into();
                };
                let fields = self.w.database(&table).unwrap().unwrap().fields;
                let field = &fields[self.chance.below(fields.len())];
                let set = Mutation::SetCell {
                    block: table,
                    row,
                    field: field.id.clone(),
                    value: self.some_value(field),
                };
                let _ = apply(&mut self.w, set);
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
                let _ = apply(&mut self.w, set);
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
                let purged = self.w.purge(&owner(), &Purge::Table(table.clone()));
                if let Err(error) = purged {
                    assert_eq!(error, Error::NotFound);
                    let left = self.w.documents_of_gone_rows(&table).unwrap();
                    assert_eq!(left, gone, "a refused purge took something");
                    return "purge refused".into();
                }
                let left = self.w.documents_of_gone_rows(&table).unwrap();
                assert!(left.is_empty(), "a purge left {left:?}");
                for document in gone {
                    if let Document::Page(page) | Document::Comments(page) = document {
                        assert!(!before.contains(&page), "a living row lost its Page");
                        self.purged.insert(page);
                    }
                }
                moved = Some(false);
                "purge"
            }
            19 | 20 => {
                moved = Some(true);
                match self.move_on_and_undo_at_once() {
                    Some(done) => done,
                    None => return "nothing".into(),
                }
            }
            21 | 22 => {
                moved = Some(true);
                match self.change_there_and_return() {
                    Some(done) => done,
                    None => return "nothing".into(),
                }
            }
            23 => {
                let (table, field) = (self.chance.below(3), self.chance.below(9));
                self.change_kind(table, field);
                "change kind"
            }
            _ => {
                let page = self.pages[self.chance.below(2)].clone();
                let versions = self.w.versions(&page).unwrap();
                let (always, _) = versions_asking(&mut self.w, &page, true);
                assert_eq!(versions, always);
                let to = versions[self.chance.below(versions.len())].after.clone();
                let restored = self.w.restore(&owner(), &page, &to).map(Some);
                self.try_undone(restored);
                "restore"
            }
        };
        self.look();
        if let Some(apart) = moved {
            let after = self.pages_standing();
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
        let made = self.comments_made();
        let mut shown = HashSet::new();
        let standing = std::mem::take(&mut self.standing);
        for Standing { page, at, id } in &standing {
            let (table, row) = at;
            assert_eq!(self.w.row_of(page).unwrap().as_ref(), Some(at), "{step}");
            let place = self.w.place_of_row(table, row).unwrap().unwrap();
            let holds = self.w.holds_content(page).unwrap();
            assert_eq!(place.written, holds, "{step} marks {page}");
            assert_eq!((&place.page, &place.row), (page, row), "{step}");
            let comments = self.w.comments(page).unwrap().into_iter();
            let comments: BTreeSet<String> = comments.map(|comment| comment.text).collect();
            assert_eq!(
                comments,
                made.get(page).cloned().unwrap_or_default(),
                "{step}"
            );
            assert!(!self.purged.contains(page), "{step} brought {page} back");
            let Some(id) = id else {
                continue;
            };
            assert!(shown.insert(id.clone()), "{step} gave {id} to two rows");
            let found = self.w.rows_with_id(id).unwrap();
            assert_eq!(found, std::slice::from_ref(at), "{step} {id}");
            let known = self.ids.entry(page.clone()).or_insert_with(|| id.clone());
            assert_eq!(known, id, "{step} changed an ID");
        }
        self.standing = standing;
        for table in self.tables.clone() {
            let Ok(doc) = self.w.doc(&Document::Table(table.clone())) else {
                continue;
            };
            let fresh =
                Index::read(doc, &table).map(|index| (index.row_ids(), index.gone, index.values));
            if let Ok((rows, left, values)) = fresh {
                let index = self.w.database_index(&table).unwrap().1;
                assert_eq!(index.row_ids(), rows, "{step}");
                assert_eq!(index.gone, left, "{step}");
                assert_eq!(index.values, values, "{step}");
            }
            let doc = self.w.doc(&Document::Table(table.clone())).unwrap();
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
                assert!(!self.stands(&(table.clone(), row)), "{step}");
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
        let now = self.w.living(table, row).unwrap();
        let stands = self.w.table_name(table).unwrap().is_some();
        if !stands || !self.stands(&now) {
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

    fn answers(&mut self, by: &Actor, name: &str) -> Vec<(String, String)> {
        for at in 0..2 {
            self.show_board(at, None);
        }
        let mut asked = Vec::new();
        for table in &self.tables[..2] {
            let table = table.to_string();
            asked.push(("table read", json!({ "table": table })));
            for link in ["Linked", "Idea"] {
                let totals = ["empty", "filled", "count"].map(|total| format!("{link}:{total}"));
                asked.push(("table rows", json!({ "table": table, "total": totals })));
                let equals = [format!("{link}={name}")];
                asked.push(("table rows", json!({ "table": table, "where": equals })));
            }
            asked.push(("table rows", json!({ "table": table, "search": name })));
        }
        let mut answers = Vec::new();
        for (command, args) in asked {
            answers.push(self.answer(by, command, args));
        }
        for at in 0..2 {
            for matches in [None, Some(Match::Empty), Some(Match::NotEmpty)] {
                self.show_board(at, matches);
                let board = json!({ "view": self.views[at].to_string(), "tab": "Table" });
                answers.push(self.answer(by, "view rows", board));
            }
        }
        answers
    }

    fn answer(&mut self, by: &Actor, command: &str, args: Value) -> (String, String) {
        let asked = format!("{command} {args}");
        let answer = self.w.cli(by.clone(), command, args);
        (asked, format!("{:?}", answer.map(|(answer, _)| answer)))
    }

    fn show_board(&mut self, at: usize, matches: Option<Match>) {
        let (page, view) = (self.pages[0].clone(), self.views[at].clone());
        let shown = self.w.views(&page, 0, usize::MAX).unwrap();
        let Some(shown) = shown.into_iter().find(|shown| shown.id == view) else {
            return;
        };
        let tab = shown.tabs[0].id.clone();
        let field = self.links[at].clone();
        let filter = matches.map(|matches| Filter {
            field: field.clone(),
            matches,
        });
        for step in [
            Mutation::SetTab {
                page: page.clone(),
                view: view.clone(),
                tab: tab.clone(),
                change: Box::new(TabChange {
                    layout: Some(Layout::Board),
                    ..TabChange::default()
                }),
            },
            Mutation::SetTab {
                page: page.clone(),
                view: view.clone(),
                tab: tab.clone(),
                change: Box::new(TabChange {
                    group: Some(Some(field)),
                    ..TabChange::default()
                }),
            },
            Mutation::SetTab {
                page,
                view,
                tab,
                change: Box::new(TabChange {
                    filters: Some(filter.into_iter().collect()),
                    ..TabChange::default()
                }),
            },
        ] {
            let done = apply(&mut self.w, step);
            assert!(matches!(done, Ok(_) | Err(Error::NoChange)), "{done:?}");
        }
    }

    fn reader(&mut self) -> Actor {
        let read = |target| Grant {
            target,
            allows: Allows {
                read: true,
                ..Allows::default()
            },
        };
        let mut tables = self.tables[..2].to_vec();
        tables.retain(|table| self.w.table_name(table).unwrap().is_some());
        let tables = tables.into_iter().map(Target::Table);
        let grants = tables.chain([Target::Page(self.pages[0].clone())]);
        let setup = RoleSetup {
            name: "Narrow".into(),
            grants: grants.map(read).collect(),
            sensitive: Vec::new(),
        };
        let Created::Role(role) = created(&mut self.w, Mutation::CreateRole { setup }) else {
            panic!("a Role")
        };
        let scribe = AgentProfileId::new("scribe");
        let known = Mutation::SetAgentRole {
            agent: scribe.clone(),
            role: role.clone(),
        };
        apply(&mut self.w, known).unwrap();
        let grant = Mutation::AllowAgentGrant {
            host: "desk".into(),
            thread: "t".into(),
            profile: scribe.clone(),
            role,
            area: None,
            expires: None,
        };
        apply(&mut self.w, grant).unwrap();
        let reader = self
            .w
            .agent_actor("desk", "t", Some(&scribe), &mut Vec::new());
        reader.unwrap()
    }

    fn check_reader(&mut self, step: &str) -> bool {
        let ideas = self.tables[2].clone();
        let mut hidden = self.rows(&ideas);
        hidden.retain(|row| {
            let doc = self.w.doc(&Document::Table(ideas.clone())).unwrap();
            row_move::kept(doc, &ideas, row).is_some_and(|kept| !kept.from.is_empty())
        });
        if hidden.is_empty() {
            return false;
        }
        let store = Flaky {
            inner: self.w.store.inner.clone(),
            ..Flaky::default()
        };
        let here = Workspace::open(store).unwrap();
        let before = std::mem::replace(&mut self.w, here);
        let fields = self.w.database(&ideas).unwrap().unwrap().fields;
        let titles = self.held(&ideas, &hidden[0], &fields[..1]);
        let name = titles
            .first()
            .map_or("nothing", |held| &held.name)
            .to_owned();
        let reader = self.reader();
        let moved = self.answers(&reader, &name);
        let remove = Mutation::RemoveRows {
            block: ideas,
            rows: hidden,
        };
        apply(&mut self.w, remove).unwrap();
        let deleted = self.answers(&reader, &name);
        for (moved, deleted) in moved.iter().zip(&deleted) {
            assert_eq!(moved, deleted, "{step}");
        }
        self.w = before;
        true
    }
}

fn walk(seed: u64) {
    let mut asked = 0;
    let mut world = World::new(seed);
    for at in 0..STEPS {
        let done = world.step();
        let step = format!("seed {seed} step {at} {done}");
        world.check(&step);
        if at % 5 == 0 {
            asked += usize::from(world.check_reader(&step));
        }
    }
    assert!(asked > 3, "the reader was asked {asked} times");
}

#[test]
fn every_row_stays_whole_and_one_on_the_first_walk() {
    walk(0);
}

#[test]
fn every_row_stays_whole_and_one_on_the_second_walk() {
    walk(4);
}

#[test]
fn every_row_stays_whole_and_one_on_the_third_walk() {
    walk(5);
}

#[test]
fn every_row_stays_whole_and_one_on_the_fourth_walk() {
    walk(10);
}
