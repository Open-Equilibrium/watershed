#![allow(clippy::unwrap_used)]

mod common;

use automerge::transaction::Transactable;
use automerge::{AutoCommit, ObjType, ROOT, ReadDoc};
use common::*;
use liquid_core::{
    AutomationSetup, BlockId, Cell, ChartKind, ChartSetup, ChartSource, ChartValue, Created,
    Document, Error, FieldId, FieldKind, FieldTotal, Filter, JoinedColumn, Match, MemoryStore,
    Mutation, OptionId, PageId, Permission, Place, RowId, Sort, Step, Store, Template, Total,
    Trigger, ValueChange, ViewId, Write,
};
use serde_json::{Value, json};

use Cell::{Empty, Links, Options, Text};

struct Tickets {
    w: Workspace,
    page: PageId,
    table: BlockId,
    labels: FieldId,
    names: Vec<OptionId>,
    rows: Vec<RowId>,
}

const NAMES: [&str; 3] = ["Export", "Customer", "Safari"];

fn tickets(held: &[&[usize]]) -> Tickets {
    let (mut w, _, page) = private_page("Board");
    let table = table(&mut w, &page, "Tickets").0;
    let labels = field(&mut w, &table, "Labels", FieldKind::Select);
    let names = NAMES.map(|name| option(&mut w, &table, &labels, name));
    let mut t = Tickets {
        w,
        page,
        table,
        labels,
        names: names.into(),
        rows: Vec::new(),
    };
    t.several(true, None).unwrap();
    for held in held {
        let added = row(&mut t.w, &t.table);
        t.rows.push(added.clone());
        if !held.is_empty() {
            let value = t.of(held);
            t.set(&added, value).unwrap();
        }
    }
    t
}

impl Tickets {
    fn of(&self, held: &[usize]) -> Cell {
        if held.is_empty() {
            return Empty;
        }
        Options(held.iter().map(|&at| self.names[at].clone()).collect())
    }

    fn one(&self, at: usize) -> Cell {
        Cell::Select(self.names[at].clone())
    }

    fn several(&mut self, several: bool, rest: Option<&str>) -> Result<(), Error> {
        let change = Mutation::SetFieldSeveral {
            block: self.table.clone(),
            field: self.labels.clone(),
            several,
            rest: rest.map(str::to_owned),
        };
        apply(&mut self.w, change).map(|_| ())
    }

    fn set(&mut self, row: &RowId, value: Cell) -> Result<(), Error> {
        let set = Mutation::SetCell {
            block: self.table.clone(),
            row: row.clone(),
            field: self.labels.clone(),
            value,
        };
        apply(&mut self.w, set).map(|_| ())
    }

    fn change(&mut self, at: usize, add: Cell, remove: Cell) -> Result<(), Error> {
        let change = Mutation::ChangeValues {
            block: self.table.clone(),
            row: self.rows[at].clone(),
            cells: Vec::new(),
            values: vec![ValueChange {
                field: self.labels.clone(),
                add,
                remove,
            }],
        };
        apply(&mut self.w, change).map(|_| ())
    }

    fn held(&mut self) -> Vec<Cell> {
        self.cells(&self.labels.clone())
    }

    fn cells(&mut self, field: &FieldId) -> Vec<Cell> {
        let rows = self.w.rows(&self.table, &all()).unwrap().rows;
        let cells = rows.iter().map(|r| r.cell(field).cloned());
        cells.map(|cell| cell.unwrap_or(Empty)).collect()
    }

    fn found(&mut self, matches: Match) -> Vec<usize> {
        let mut query = all();
        query.filters = vec![Filter {
            field: self.labels.clone(),
            matches,
        }];
        let rows = self.w.rows(&self.table, &query).unwrap().rows;
        let at = |id: &RowId| self.rows.iter().position(|row| row == id).unwrap();
        rows.iter().map(|row| at(&row.id)).collect()
    }

    fn columns(&mut self) -> Vec<(Cell, Vec<usize>)> {
        let groups = self.w.groups(&self.table, &all(), &self.labels).unwrap();
        let at = |id: &RowId| self.rows.iter().position(|row| row == id).unwrap();
        groups
            .into_iter()
            .map(|group| {
                assert_eq!(group.count, group.rows.len());
                (group.value, group.rows.iter().map(|r| at(&r.id)).collect())
            })
            .collect()
    }

    fn drag(&mut self, at: usize, from: Cell, to: Cell) -> Result<(), Error> {
        let drag = Mutation::MoveRow {
            block: self.table.clone(),
            row: self.rows[at].clone(),
            place: Place::Last,
            group: Some((self.labels.clone(), to)),
            from: Some(from),
        };
        apply(&mut self.w, drag).map(|_| ())
    }

    fn liq(&mut self, command: &str, asked: Value) -> Result<Value, String> {
        let done = self.w.cli(owner(), command, asked);
        done.map(|(answer, _)| answer)
            .map_err(|failure| failure.code)
    }

    fn apart(self) -> (Self, Self) {
        let base = self.w.into_store();
        let part = |store: MemoryStore| Self {
            w: Workspace::open(store).unwrap(),
            page: self.page.clone(),
            table: self.table.clone(),
            labels: self.labels.clone(),
            names: self.names.clone(),
            rows: self.rows.clone(),
        };
        (part(base.clone()), part(base))
    }

    fn joined(self, other: Self) -> Self {
        let table = Document::Table(self.table.clone());
        let mut others = stored(&mut other.w.into_store(), &table);
        self.edited(|doc| {
            doc.merge(&mut others).unwrap();
        })
    }

    fn edited(self, edit: impl FnOnce(&mut AutoCommit)) -> Self {
        let document = Document::Table(self.table.clone());
        let mut store = self.w.into_store();
        let mut doc = stored(&mut store, &document);
        edit(&mut doc);
        let snapshot = doc.save();
        store
            .migrate(&[Write::Replace { document, snapshot }])
            .unwrap();
        let w = Workspace::open(store).unwrap();
        Self { w, ..self }
    }
}

fn stored(store: &mut MemoryStore, document: &Document) -> AutoCommit {
    AutoCommit::load(&store.chunks(document).unwrap().concat()).unwrap()
}

#[test]
fn values_two_people_add_at_once_are_both_kept_and_one_removed_stays_removed() {
    let t = tickets(&[&[], &[0]]);
    let (export, customer, safari) = (t.of(&[0]), t.of(&[1]), t.of(&[2]));
    let (mut one, mut other) = t.apart();
    one.change(0, export.clone(), Empty).unwrap();
    other.change(0, customer, Empty).unwrap();
    one.change(1, Empty, export).unwrap();
    other.change(1, safari, Empty).unwrap();
    let mut both = one.joined(other);
    assert_eq!(both.held(), [both.of(&[0, 1]), both.of(&[2])]);
}

#[test]
fn a_value_added_again_stays_when_another_device_removes_it_at_once() {
    let t = tickets(&[&[0, 1]]);
    let export = t.of(&[0]);
    let (mut one, mut other) = t.apart();
    one.change(0, export.clone(), Empty).unwrap();
    other.change(0, Empty, export).unwrap();
    let mut both = one.joined(other);
    assert_eq!(both.held(), [both.of(&[0, 1])]);
}

#[test]
fn linked_rows_two_people_add_at_once_are_both_kept_in_the_order_they_were_added() {
    let mut t = tickets(&[&[], &[], &[]]);
    let link = field(&mut t.w, &t.table.clone(), "Epic", FieldKind::Link);
    let target = Mutation::SetFieldLink {
        block: t.table.clone(),
        field: link.clone(),
        table: Some(t.table.clone()),
    };
    apply(&mut t.w, target).unwrap();
    let rows = t.rows.clone();
    let add = |t: &mut Tickets, to: usize, on: bool| {
        let at = (t.table.clone(), rows[0].clone(), link.clone());
        t.w.link_row(owner(), liquid_core::Origin::Ui, at, &rows[to], on)
            .unwrap();
    };
    add(&mut t, 2, true);
    let (mut one, mut other) = t.apart();
    add(&mut one, 1, true);
    add(&mut one, 2, false);
    add(&mut other, 0, true);
    let mut both = one.joined(other);
    let Links(mut linked) = both.cells(&link)[0].clone() else {
        panic!("linked rows")
    };
    linked.sort();
    let mut expected = vec![rows[0].clone(), rows[1].clone()];
    expected.sort();
    assert_eq!(linked, expected);
    add(&mut both, 2, true);
    let Links(linked) = both.cells(&link)[0].clone() else {
        panic!("linked rows")
    };
    assert_eq!(linked.last(), Some(&rows[2]));
}

#[test]
fn a_field_that_starts_to_hold_several_values_reads_the_old_ones_and_rewrites_no_row() {
    let mut t = tickets(&[&[1], &[], &[0]]);
    t.several(false, None).unwrap();
    assert_eq!(t.held(), [t.one(1), Empty, t.one(0)]);
    let before = t.held();
    let (one, other) = (t.one(2), t.one(1));
    t.set(&t.rows[1].clone(), one).unwrap();
    t.several(true, None).unwrap();
    assert_eq!(t.held(), [t.of(&[1]), t.of(&[2]), t.of(&[0])]);
    t.change(0, t.of(&[0]), Empty).unwrap();
    assert_eq!(t.held()[0], t.of(&[0, 1]));
    t.change(0, Empty, other).unwrap();
    assert_eq!(t.held()[0], t.of(&[0]));
    assert_ne!(before, t.held());
}

#[test]
fn a_filter_asks_for_any_all_or_none_of_the_values() {
    let mut t = tickets(&[&[0, 1], &[2], &[], &[0]]);
    let both = t.of(&[0, 1]);
    assert_eq!(t.found(Match::AnyOf(both.clone())), [0, 3]);
    assert_eq!(t.found(Match::AllOf(both.clone())), [0]);
    assert_eq!(t.found(Match::NoneOf(both)), [1, 2]);
    assert_eq!(t.found(Match::Empty), [2]);
    assert_eq!(t.found(Match::NotEmpty), [0, 1, 3]);
    let (is, is_not) = (Match::Is(t.one(0)), Match::IsNot(t.one(0)));
    assert_eq!(t.found(is.clone()), [0, 3]);
    assert_eq!(t.found(is_not), [1, 2]);
    t.several(false, None).unwrap();
    assert_eq!(t.found(is), [0, 3]);
    assert_eq!(t.found(Match::AnyOf(t.of(&[1, 2]))), [1]);
}

#[test]
fn rows_sort_by_their_first_value_in_the_order_of_the_list() {
    let mut t = tickets(&[&[2], &[2, 0], &[], &[1, 2], &[0]]);
    let mut query = all();
    query.sorts = vec![Sort {
        field: t.labels.clone(),
        descending: false,
    }];
    let rows = t.w.rows(&t.table, &query).unwrap().rows;
    let at = |id: &RowId| t.rows.iter().position(|row| row == id).unwrap();
    let order: Vec<usize> = rows.iter().map(|row| at(&row.id)).collect();
    assert_eq!(order, [1, 4, 3, 0, 2]);
}

#[test]
fn a_row_stands_in_the_column_of_each_value_and_a_total_counts_it_once() {
    let mut t = tickets(&[&[0, 1], &[2], &[], &[0]]);
    let columns = [
        (Empty, vec![2]),
        (t.one(0), vec![0, 3]),
        (t.one(1), vec![0]),
        (t.one(2), vec![1]),
    ];
    assert_eq!(t.columns(), columns);
    let filled = FieldTotal {
        field: t.labels.clone(),
        total: Total::Filled,
    };
    let mut query = all();
    query.totals = vec![filled];
    let totals = t.w.rows(&t.table, &query).unwrap().totals;
    assert_eq!(totals[0].1, liquid_core::Value::Number(3.0));
    let groups = t.w.groups(&t.table, &query, &t.labels).unwrap();
    assert_eq!(groups[2].totals[0].1, liquid_core::Value::Number(1.0));
    let sum = |part: fn(&liquid_core::Group) -> usize| groups.iter().map(part).sum::<usize>();
    let several = t
        .held()
        .iter()
        .filter(|cell| matches!(cell, Cell::Options(held) if held.len() > 1))
        .count();
    assert_eq!(sum(|group| group.count - group.again), t.rows.len());
    assert_eq!((sum(|group| group.spread), several > 0), (several, true));
}

#[test]
fn a_drag_replaces_the_value_the_card_came_from_and_keeps_the_others() {
    let mut t = tickets(&[&[0, 1]]);
    let (export, customer, safari) = (t.one(0), t.one(1), t.one(2));
    t.drag(0, export, safari.clone()).unwrap();
    assert_eq!(t.held(), [t.of(&[1, 2])]);
    let refused = t.drag(0, safari.clone(), Empty);
    assert!(matches!(refused, Err(Error::Refused(_))));
    t.drag(0, safari, customer.clone()).unwrap();
    assert_eq!(t.held(), [t.of(&[1])]);
    t.drag(0, customer.clone(), Empty).unwrap();
    assert_eq!(t.held(), [Empty]);
    t.drag(0, Empty, customer).unwrap();
    assert_eq!(t.held(), [t.of(&[1])]);
}

#[test]
fn a_value_removed_while_another_device_chose_it_leaves_the_row_among_those_without() {
    let t = tickets(&[&[], &[]]);
    let (mut one, mut other) = t.apart();
    let gone = Mutation::RemoveOption {
        block: one.table.clone(),
        field: one.labels.clone(),
        option: one.names[1].clone(),
    };
    apply(&mut one.w, gone).unwrap();
    let customer = other.of(&[1]);
    other.change(0, customer, Empty).unwrap();
    let both_held = other.of(&[0, 1]);
    other.change(1, both_held, Empty).unwrap();
    let mut both = one.joined(other);
    assert_eq!(both.held(), [Empty, both.of(&[0])]);
    assert_eq!(both.columns()[0], (Empty, vec![0]));
    assert_eq!(both.found(Match::Empty), [0]);
    both.several(false, None).unwrap();
    assert_eq!(both.columns()[0], (Empty, vec![0]));
}

#[test]
fn removing_a_value_from_the_list_keeps_the_others_of_a_row() {
    let mut t = tickets(&[&[0, 1]]);
    let gone = Mutation::RemoveOption {
        block: t.table.clone(),
        field: t.labels.clone(),
        option: t.names[1].clone(),
    };
    apply(&mut t.w, gone).unwrap();
    assert_eq!(t.held(), [t.of(&[0])]);
    t.w.undo(&owner()).unwrap();
    assert_eq!(t.held(), [t.of(&[0, 1])]);
}

#[test]
fn undoing_one_value_keeps_the_ones_added_after_it() {
    let mut t = tickets(&[&[]]);
    t.change(0, t.of(&[0]), Empty).unwrap();
    let first = entries(&mut t.w)[0].actions[0].clone();
    t.change(0, t.of(&[1]), Empty).unwrap();
    t.w.revert(&owner(), &[first]).unwrap();
    assert_eq!(t.held(), [t.of(&[1])]);
}

#[test]
fn back_to_one_value_keeps_the_first_and_puts_the_rest_into_a_text_field() {
    let mut t = tickets(&[&[2, 0], &[1], &[], &[1, 2, 0]]);
    let before = t.held();
    let told = t.w.surplus(&t.table, &t.labels, 0, 1).unwrap();
    assert_eq!((told.rows, told.count), (4, 2));
    assert_eq!(told.shown[0].id, t.rows[0]);
    t.several(false, Some("More labels")).unwrap();
    assert_eq!(t.held(), [t.one(0), t.one(1), Empty, t.one(0)]);
    let database = t.w.database(&t.table).unwrap().unwrap();
    let rest = database.fields.last().unwrap().clone();
    assert_eq!(
        (rest.name.as_str(), rest.kind),
        ("More labels", FieldKind::Text)
    );
    let kept = ["Safari", "", "", "Customer, Safari"].map(|text| match text {
        "" => Empty,
        text => Text(text.into()),
    });
    assert_eq!(t.cells(&rest.id), kept);
    t.w.undo(&owner()).unwrap();
    assert_eq!(t.held(), before);
    t.several(false, None).unwrap();
    assert_eq!(t.held()[3], t.one(0));
    assert_eq!(t.w.database(&t.table).unwrap().unwrap().fields.len(), 2);
}

#[test]
fn text_becomes_values_at_its_commas_and_turns_back_into_the_same_text() {
    let mut t = tickets(&[]);
    let table = t.table.clone();
    let text = field(&mut t.w, &table, "Tags", FieldKind::Text);
    let given = ["red, blue", "blue", "\"big, round\", red", ""];
    for value in given {
        let added = row(&mut t.w, &table);
        if !value.is_empty() {
            set_cell(&mut t.w, &table, &added, &text, Text(value.into()));
        }
    }
    let kind = |kind, several| Mutation::SetFieldKind {
        block: table.clone(),
        field: text.clone(),
        kind,
        several,
    };
    apply(&mut t.w, kind(FieldKind::Select, true)).unwrap();
    let database = t.w.database(&table).unwrap().unwrap();
    let made = database.fields.last().unwrap();
    assert!(made.several);
    let names: Vec<&str> = made.options.iter().map(|o| o.name.as_str()).collect();
    assert_eq!(names, ["red", "blue", "big, round"]);
    apply(&mut t.w, kind(FieldKind::Text, false)).unwrap();
    let back = ["red, blue", "blue", "red, \"big, round\"", ""].map(|text| match text {
        "" => Empty,
        text => Text(text.into()),
    });
    assert_eq!(t.cells(&text), back);
}

#[test]
fn liq_sets_adds_and_removes_values_and_links() {
    let mut t = tickets(&[&[], &[]]);
    let sprint = field(&mut t.w, &t.table.clone(), "Sprint", FieldKind::Link);
    let target = Mutation::SetFieldLink {
        block: t.table.clone(),
        field: sprint.clone(),
        table: Some(t.table.clone()),
    };
    apply(&mut t.w, target).unwrap();
    let (table, row) = (t.table.to_string(), t.rows[0].to_string());
    let next = t.rows[1].to_string();
    let ask = |more: Value| {
        let mut asked = json!({"table": table, "row": row});
        for (key, value) in more.as_object().unwrap() {
            asked[key] = value.clone();
        }
        asked
    };
    let cells = |t: &mut Tickets| {
        let rows = t.liq("table rows", json!({"table": t.table.to_string()}));
        rows.unwrap()["rows"][0]["cells"].clone()
    };
    let both = ask(json!({"set": [r#"Labels=["Safari","Export"]"#]}));
    t.liq("row set", both).unwrap();
    assert_eq!(cells(&mut t)["Labels"], json!(["Export", "Safari"]));
    let change = ask(json!({
        "add": ["Labels=Customer", format!("Sprint={next}")],
        "remove": ["Labels=Export"],
    }));
    t.liq("row set", change).unwrap();
    let now = cells(&mut t);
    assert_eq!(now["Labels"], json!(["Customer", "Safari"]));
    assert_eq!(now["Sprint"], json!([next]));
    let one = ask(json!({"set": ["Labels=Export"]}));
    t.liq("row set", one).unwrap();
    assert_eq!(cells(&mut t)["Labels"], json!(["Export"]));
    for (asked, code) in [
        (json!({"add": ["Labels=Nope"]}), "bad_value"),
        (json!({"set": ["Labels=[1]"]}), "bad_value"),
        (json!({"add": ["Name=x"]}), "bad_value"),
        (json!({"set": ["Sprint=nope"]}), "bad_value"),
    ] {
        assert_eq!(t.liq("row set", ask(asked)), Err(code.to_owned()));
    }
    let rows = json!({"table": table, "where": ["Labels=Export"]});
    assert_eq!(t.liq("table rows", rows).unwrap()["count"], json!(1));
    let read = t.liq("table read", json!({"table": table})).unwrap();
    assert_eq!(read["fields"][1]["several"], json!(true));
}

#[test]
fn links_stored_as_a_list_before_read_change_and_merge_like_new_ones() {
    let mut t = tickets(&[&[], &[], &[]]);
    let table = t.table.clone();
    let link = field(&mut t.w, &table, "Epic", FieldKind::Link);
    let target = Mutation::SetFieldLink {
        block: table.clone(),
        field: link.clone(),
        table: Some(table.clone()),
    };
    apply(&mut t.w, target).unwrap();
    let rows = t.rows.clone();
    let t = t.edited(|doc| {
        let path = ["blocks", table.as_str(), "rows", rows[0].as_str(), "cells"];
        let cells = path
            .iter()
            .fold(ROOT, |at, key| doc.get(&at, *key).unwrap().unwrap().1);
        let list = doc
            .put_object(&cells, link.as_str(), ObjType::List)
            .unwrap();
        for (at, row) in rows.iter().enumerate() {
            doc.insert(&list, at, row.as_str()).unwrap();
        }
    });
    let change = |t: &mut Tickets, to: usize, on: bool| {
        let at = (table.clone(), rows[0].clone(), link.clone());
        t.w.link_row(owner(), liquid_core::Origin::Ui, at, &rows[to], on)
            .unwrap();
    };
    let (mut one, mut other) = t.apart();
    assert_eq!(one.cells(&link)[0], Links(rows.clone()));
    change(&mut one, 0, false);
    change(&mut other, 1, false);
    let mut both = one.joined(other);
    assert_eq!(both.cells(&link)[0], Links(vec![rows[2].clone()]));
    change(&mut both, 0, true);
    let linked = Links(vec![rows[2].clone(), rows[0].clone()]);
    assert_eq!(both.cells(&link)[0], linked);
}

#[test]
fn two_devices_that_fill_a_field_of_one_value_keep_both_until_the_next_change() {
    let mut t = tickets(&[&[]]);
    t.several(false, None).unwrap();
    let row = t.rows[0].clone();
    let (mut one, mut other) = t.apart();
    let (customer, safari) = (one.one(1), one.one(2));
    one.set(&row, safari).unwrap();
    other.set(&row, customer.clone()).unwrap();
    let mut both = one.joined(other);
    assert_eq!(both.held(), [customer]);
    both.several(true, None).unwrap();
    assert_eq!(both.held(), [both.of(&[1, 2])]);
}

struct Both {
    t: Tickets,
    page: PageId,
    view: ViewId,
    requests: BlockId,
    topic: FieldId,
    topics: Vec<OptionId>,
    row: RowId,
}

fn both() -> Both {
    let mut t = tickets(&[&[0, 1], &[]]);
    let area = area(&mut t.w, "Support");
    let requests = table_in_area(&mut t.w, &area, "Requests");
    let topic = field(&mut t.w, &requests, "labels", FieldKind::Select);
    let topics = ["Safari", "export"].map(|name| option(&mut t.w, &requests, &topic, name));
    let row = row(&mut t.w, &requests);
    let page = page(&mut t.w, &area, "Overview");
    let add = Mutation::AddTableView {
        page: page.clone(),
        after: None,
        table: t.table.clone(),
        title: "Everything".into(),
        tabs: Vec::new(),
    };
    let view = block(&mut t.w, add).1;
    let choose = Mutation::SetViewTables {
        page: page.clone(),
        view: view.clone(),
        tables: vec![t.table.clone(), requests.clone()],
    };
    apply(&mut t.w, choose).unwrap();
    let topics = topics.into();
    Both {
        t,
        page,
        view,
        requests,
        topic,
        topics,
        row,
    }
}

impl Both {
    fn labels(&mut self) -> JoinedColumn {
        let shown = self
            .t
            .w
            .joined_tables(&Permission::Owner, &self.page, &self.view);
        let mut columns = shown.unwrap().columns.into_iter();
        columns
            .find(|column| column.field.name == "Labels")
            .unwrap()
    }

    fn columns(&mut self) -> Vec<(String, Vec<RowId>)> {
        let field = self.labels().field;
        let groups = self.t.w.joined_groups(
            &Permission::Owner,
            &self.page,
            &self.view,
            &all(),
            &field.id,
        );
        let name = |value: &Cell| match value {
            Cell::Select(id) => field
                .options
                .iter()
                .find(|o| o.id == *id)
                .unwrap()
                .name
                .clone(),
            _ => "No Labels".into(),
        };
        groups
            .unwrap()
            .into_iter()
            .map(|group| {
                let rows = group.rows.into_iter().map(|row| row.row.id).collect();
                (name(&group.value), rows)
            })
            .collect()
    }

    fn move_request(&mut self, from: Cell, to: Cell) {
        let moved = Mutation::MoveViewRow {
            page: self.page.clone(),
            view: self.view.clone(),
            block: self.requests.clone(),
            row: self.row.clone(),
            place: Place::First,
            group: Some((self.topic.clone(), to)),
            from: Some(from),
        };
        apply(&mut self.t.w, moved).unwrap();
    }
}

#[test]
fn a_view_joins_a_table_of_one_value_with_one_of_several() {
    let mut b = both();
    let (safari, export) = (b.topics[0].clone(), b.topics[1].clone());
    let (first, second, request) = (b.t.rows[0].clone(), b.t.rows[1].clone(), b.row.clone());
    assert!(b.labels().field.several);
    b.move_request(Empty, Cell::Select(export.clone()));
    let shown = [
        ("No Labels", vec![second.clone()]),
        ("Export", vec![request.clone(), first.clone()]),
        ("Customer", vec![first.clone()]),
        ("Safari", vec![]),
    ];
    let shown = shown.map(|(name, rows)| (name.to_owned(), rows));
    assert_eq!(b.columns(), shown);
    let several = Mutation::SetFieldSeveral {
        block: b.requests.clone(),
        field: b.topic.clone(),
        several: true,
        rest: None,
    };
    apply(&mut b.t.w, several).unwrap();
    b.move_request(Empty, Cell::Select(safari.clone()));
    let columns = b.columns();
    assert_eq!(columns[1].1, [request.clone(), first.clone()]);
    assert_eq!(columns[3].1, std::slice::from_ref(&request));
    b.move_request(Cell::Select(export), Cell::Select(safari));
    assert_eq!(b.columns()[1].1, std::slice::from_ref(&first));

    let column = b.labels().field;
    let value = |name: &str| {
        column
            .options
            .iter()
            .find(|o| o.name == name)
            .unwrap()
            .id
            .clone()
    };
    let pair = Options(vec![value("Export"), value("Customer")]);
    let mut found = |matches: Match| {
        let mut query = all();
        query.filters = vec![Filter {
            field: column.id.clone(),
            matches,
        }];
        let rows =
            b.t.w
                .joined_rows(&Permission::Owner, &b.page, &b.view, &query);
        let mut rows: Vec<RowId> = rows
            .unwrap()
            .rows
            .into_iter()
            .map(|row| row.row.id)
            .collect();
        rows.sort();
        rows
    };
    let sorted = |mut rows: Vec<RowId>| {
        rows.sort();
        rows
    };
    assert_eq!(
        found(Match::AllOf(pair.clone())),
        std::slice::from_ref(&first)
    );
    assert_eq!(
        found(Match::NoneOf(pair)),
        sorted(vec![second, request.clone()])
    );
    let any = Options(vec![value("Safari"), value("Customer")]);
    assert_eq!(found(Match::AnyOf(any)), sorted(vec![first, request]));
}

#[test]
fn a_field_added_for_a_column_of_several_values_holds_several_too() {
    let mut b = both();
    let area = area(&mut b.t.w, "Sales");
    let deals = table_in_area(&mut b.t.w, &area, "Deals");
    let choose = Mutation::SetViewTables {
        page: b.page.clone(),
        view: b.view.clone(),
        tables: vec![b.t.table.clone(), b.requests.clone(), deals.clone()],
    };
    apply(&mut b.t.w, choose).unwrap();
    let column = b.labels().field.id;
    let add = Mutation::AddColumn {
        page: b.page.clone(),
        view: b.view.clone(),
        tables: vec![deals.clone()],
        name: "Labels".into(),
        kind: FieldKind::Select,
        column: Some(column),
    };
    apply(&mut b.t.w, add).unwrap();
    let database = b.t.w.database(&deals).unwrap().unwrap();
    let added = database.fields.iter().find(|field| field.name == "Labels");
    assert!(added.unwrap().several);
}

#[test]
fn an_automation_adds_and_removes_one_value_and_forgets_a_removed_one() {
    let mut t = tickets(&[&[0]]);
    let table = t.table.clone();
    let done = field(&mut t.w, &table, "Done", FieldKind::Checkbox);
    let (export, both) = (t.of(&[0]), t.of(&[1, 2]));
    let step = |add: Cell, remove: Cell| Step::Change {
        field: t.labels.clone(),
        add,
        remove,
    };
    let mut setup = AutomationSetup {
        name: "Label".into(),
        trigger: Some(Trigger::FieldChanged(table.clone(), done.clone())),
        conditions: vec![Filter {
            field: t.labels.clone(),
            matches: Match::NoneOf(both.clone()),
        }],
        steps: vec![step(both, export)],
    };
    let made = created(
        &mut t.w,
        Mutation::CreateAutomation {
            setup: Box::new(setup.clone()),
        },
    );
    let Created::Automation(automation) = made else {
        panic!("an Automation")
    };
    let row = t.rows[0].clone();
    set_cell(&mut t.w, &table, &row, &done, Cell::Checkbox(true));
    assert_eq!(t.held(), [t.of(&[1, 2])]);
    set_cell(&mut t.w, &table, &row, &done, Cell::Checkbox(false));
    assert_eq!(t.held(), [t.of(&[1, 2])]);
    let gone = Mutation::RemoveOption {
        block: table,
        field: t.labels.clone(),
        option: t.names[1].clone(),
    };
    apply(&mut t.w, gone).unwrap();
    let known = t.w.automations().unwrap();
    let known = known.iter().find(|known| known.id == automation).unwrap();
    setup.conditions[0].matches = Match::NoneOf(t.of(&[2]));
    setup.steps = vec![Step::Change {
        field: t.labels.clone(),
        add: t.of(&[2]),
        remove: t.of(&[0]),
    }];
    assert_eq!(known.setup, setup);
}

#[test]
fn a_chart_counts_a_row_for_each_of_its_values() {
    let mut t = tickets(&[&[0, 1], &[0]]);
    let home = area(&mut t.w, "Charts");
    let page = page(&mut t.w, &home, "Charts");
    let block = chart_block(&mut t.w, &page);
    let setup = ChartSetup {
        kind: ChartKind::Bar,
        source: Some(ChartSource::Table(t.table.clone())),
        group: Some(t.labels.clone()),
        value: ChartValue::Count,
    };
    let set = Mutation::SetChart {
        page: page.clone(),
        block: block.clone(),
        setup,
    };
    apply(&mut t.w, set).unwrap();
    let shown = t.w.chart(&page, &block).unwrap().unwrap().points;
    let points: Vec<_> = shown.iter().map(|p| (p.label.as_str(), p.value)).collect();
    assert_eq!(points, [("Export", 2.0), ("Customer", 1.0)]);
}

#[test]
fn an_agents_added_value_is_marked_at_its_cell() {
    let mut t = tickets(&[&[0]]);
    let agent = scribe(&mut t.w, Template::CanEdit);
    let (table, row) = (t.table.to_string(), t.rows[0].to_string());
    let asked = json!({"table": table, "row": row, "add": ["Labels=Safari"]});
    t.w.cli(agent, "row set", asked).unwrap();
    let marks = t.w.review_marks(&t.page).unwrap();
    let cells: Vec<_> = marks.cells.iter().map(|(_, _, field, _)| field).collect();
    assert_eq!(cells, [&t.labels]);
}
