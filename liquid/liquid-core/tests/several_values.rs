#![allow(clippy::unwrap_used)]

mod common;

use std::collections::HashSet;

use automerge::transaction::Transactable;
use automerge::{AutoCommit, ObjType, ROOT, ReadDoc};
use common::*;
use liquid_core::{
    ActionId, AutomationSetup, AutomationStep, BlockId, Cell, ChartKind, ChartSetup, ChartSource,
    ChartValue, Created, Document, Error, FieldId, FieldKind, FieldTotal, Filter, JoinedColumn,
    Match, MemoryStore, Mutation, OptionId, Origin, PageId, Permission, Place, Request, RowId,
    Sort, Step, Store, Template, Total, Trigger, ValueChange, ViewId, Write,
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
        let groups = groups.groups;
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
            sub: None,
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
        let table = self.table.clone();
        self.joined_in(&mut other.w.into_store(), &table)
    }

    fn joined_in(self, other: &mut MemoryStore, table: &BlockId) -> Self {
        let mut others = stored(other, &Document::Table(table.clone()));
        self.edited_in(table, |doc| {
            doc.merge(&mut others).unwrap();
        })
    }

    fn stored_rows(self) -> (Self, automerge::hydrate::Value) {
        let table = self.table.clone();
        let mut held = None;
        let t = self.edited(|doc| {
            let rows = at(doc, &["blocks", table.as_str(), "rows"]);
            held = Some(doc.hydrate(rows, None).unwrap());
        });
        (t, held.unwrap())
    }

    fn edited(self, edit: impl FnOnce(&mut AutoCommit)) -> Self {
        let table = self.table.clone();
        self.edited_in(&table, edit)
    }

    fn edited_in(self, table: &BlockId, edit: impl FnOnce(&mut AutoCommit)) -> Self {
        let document = Document::Table(table.clone());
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

fn at(doc: &AutoCommit, path: &[&str]) -> automerge::ObjId {
    path.iter()
        .fold(ROOT, |at, key| doc.get(&at, *key).unwrap().unwrap().1)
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
    let (mut t, kept) = t.stored_rows();
    t.several(true, None).unwrap();
    let (mut t, now) = t.stored_rows();
    assert_eq!(now, kept);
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
    let groups = t.w.groups(&t.table, &query, &t.labels).unwrap().groups;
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
fn one_value_is_taken_back_beside_another_an_agent_or_a_person_added_since() {
    for agent_first in [true, false] {
        let mut t = tickets(&[&[]]);
        let agent = scribe(&mut t.w, Template::CanManage);
        let mut added = Vec::new();
        for (at, by_agent) in [(0, agent_first), (1, !agent_first)] {
            let request = Request {
                actor: if by_agent { agent.clone() } else { owner() },
                origin: Origin::Cli,
                mutation: Mutation::ChangeValues {
                    block: t.table.clone(),
                    row: t.rows[0].clone(),
                    cells: Vec::new(),
                    values: vec![ValueChange {
                        field: t.labels.clone(),
                        add: t.of(&[at]),
                        remove: Empty,
                    }],
                },
            };
            added.push(t.w.apply(request).unwrap().action);
        }
        t.w.revert(&owner(), &added[..1]).unwrap();
        assert_eq!(t.held(), [t.of(&[1])]);
        t.w.revert(&owner(), &added[1..]).unwrap();
        assert_eq!(t.held(), [Empty]);
    }
}

#[test]
fn a_reverted_conversion_shows_the_same_of_two_values_chosen_at_once() {
    for _ in 0..12 {
        let mut t = tickets(&[&[]]);
        t.several(false, None).unwrap();
        let (yes, no) = (t.one(0), t.one(1));
        let store = t.w.into_store();
        let mut other = Workspace::open(store.clone()).unwrap();
        set_cell(&mut other, &t.table, &t.rows[0], &t.labels, yes);
        t.w = Workspace::open(store).unwrap();
        t.set(&t.rows[0].clone(), no).unwrap();
        let document = Document::Table(t.table.clone());
        let load = |mut store: MemoryStore| {
            AutoCommit::load(&store.chunks(&document).unwrap().concat()).unwrap()
        };
        let mut store = t.w.into_store();
        let mut both = load(store.clone());
        both.merge(&mut load(other.into_store())).unwrap();
        let write = Write::Replace {
            document: document.clone(),
            snapshot: both.save(),
        };
        store.migrate(&[write]).unwrap();
        t.w = Workspace::open(store).unwrap();
        let before = t.held();
        assert!(before == [t.one(0)] || before == [t.one(1)]);
        let convert = Mutation::SetFieldKind {
            block: t.table.clone(),
            field: t.labels.clone(),
            kind: FieldKind::Checkbox,
            several: false,
        };
        let converted = apply(&mut t.w, convert).unwrap().action;
        t.w.revert(&owner(), &[converted]).unwrap();
        assert_eq!(t.held(), before);
    }
}

#[test]
fn undoing_a_step_counts_a_cell_whose_values_were_added_again_once() {
    let mut t = tickets(&[&[]]);
    let name = t.w.database(&t.table).unwrap().unwrap().fields[0]
        .id
        .clone();
    let step = Mutation::ChangeValues {
        block: t.table.clone(),
        row: t.rows[0].clone(),
        cells: vec![(name.clone(), Text("Slow".into()))],
        values: vec![ValueChange {
            field: t.labels.clone(),
            add: t.of(&[0, 1]),
            remove: Empty,
        }],
    };
    apply(&mut t.w, step).unwrap();
    let step = entries(&mut t.w)[0].actions[0].clone();
    t.change(0, t.of(&[0, 1]), Empty).unwrap();
    let undone = t.w.revert(&owner(), &[step]).unwrap();
    assert_eq!(undone.left.cells, 1);
    assert_eq!(t.cells(&name), [Empty]);
    assert_eq!(t.held(), [t.of(&[0, 1])]);
}

#[test]
fn undoing_beside_a_later_choice_puts_no_second_value_into_a_field_of_one() {
    let mut t = tickets(&[&[], &[], &[], &[]]);
    let table = t.table.clone();
    let link = linked(&mut t, "Epic", &table);
    let one = Mutation::SetFieldSeveral {
        block: table.clone(),
        field: link.clone(),
        several: false,
        rest: None,
    };
    apply(&mut t.w, one).unwrap();
    let rows = t.rows.clone();
    for to in &rows[1..] {
        let set = Mutation::SetCell {
            block: table.clone(),
            row: rows[0].clone(),
            field: link.clone(),
            value: Links(vec![to.clone()]),
        };
        apply(&mut t.w, set).unwrap();
    }
    let second = entries(&mut t.w)[1].actions[0].clone();
    let refused = t.w.revert(&owner(), &[second]).unwrap_err();
    assert_eq!(refused, Error::Conflict);
    assert_eq!(t.cells(&link)[0], Links(vec![rows[3].clone()]));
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
        let mut asked = json!({"table": table, "rows": [row]});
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
    assert_eq!(now["Sprint"], json!([{"id": next, "name": ""}]));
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
fn many_rows_take_ids_lists_and_links_by_title_in_one_command() {
    let mut t = tickets(&[&[], &[], &[]]);
    let table = t.table.clone();
    let numbered = Mutation::AddIdField {
        block: table.clone(),
        place: Place::First,
        name: "ID".into(),
        prefix: "APP".into(),
        numbers: None,
    };
    apply(&mut t.w, numbered).unwrap();
    let area = t.w.areas().unwrap().remove(0).id;
    let epics = table_in_area(&mut t.w, &area, "Epics");
    let epic = field(&mut t.w, &table, "Epic", FieldKind::Link);
    let target = Mutation::SetFieldLink {
        block: table.clone(),
        field: epic,
        table: Some(epics.clone()),
    };
    apply(&mut t.w, target).unwrap();
    t.liq(
        "row add",
        json!({"table": epics.to_string(), "set": ["Name=Launch"]}),
    )
    .unwrap();
    let ask = |more: Value| {
        let mut asked = json!({"table": table.to_string()});
        for (key, value) in more.as_object().unwrap() {
            asked[key] = value.clone();
        }
        asked
    };
    let shown = |t: &mut Tickets| -> Vec<Value> {
        let rows = json!({"table": t.table.to_string(), "field": ["ID", "Labels", "Epic"]});
        let mut read = t.liq("table rows", rows).unwrap();
        let rows = read["rows"].as_array_mut().unwrap().iter_mut();
        rows.map(|row| {
            let mut cells = row["cells"].take();
            if let Some(linked) = cells.get_mut("Epic") {
                *linked = linked[0]["name"].take();
            }
            cells
        })
        .collect()
    };
    let file = [
        json!({"id": "APP-1", "cells": {"Labels": ["Export", "Safari"], "Epic": "Launch"}}),
        json!({"id": "app 2", "cells": {"Labels": "Customer", "Epic": ["Launch"]}}),
    ];
    let text = |lines: &[Value]| {
        let lines: Vec<String> = lines.iter().map(Value::to_string).collect();
        ask(json!({"text": lines.join("\n")}))
    };
    t.liq("row set", text(&file)).unwrap();
    let filled = [
        json!({"ID": "APP-1", "Labels": ["Export", "Safari"], "Epic": "Launch"}),
        json!({"ID": "APP-2", "Labels": ["Customer"], "Epic": "Launch"}),
        json!({"ID": "APP-3"}),
    ];
    assert_eq!(shown(&mut t), filled);

    let empty = json!({"rows": ["APP-1", "APP-2"], "set": ["Labels=[]", "Epic=[]"]});
    t.liq("row set", ask(empty)).unwrap();
    assert_eq!(
        shown(&mut t),
        ["APP-1", "APP-2", "APP-3"].map(|id| json!({"ID": id}))
    );
    let emptied = t.w.history(None, 1).unwrap().remove(0).id;
    t.w.revert(&owner(), &[emptied]).unwrap();
    assert_eq!(shown(&mut t), filled);

    let added = [
        json!({"cells": {"Epic": "Launch"}}),
        json!({"cells": {"Labels": null}}),
    ];
    t.liq("row add", text(&added)).unwrap();
    assert_eq!(
        shown(&mut t)[3..],
        [
            json!({"ID": "APP-4", "Epic": "Launch"}),
            json!({"ID": "APP-5"})
        ]
    );
    for (command, asked, code) in [
        (
            "row set",
            json!({"rows": ["APP-1", "APP-2"], "add": ["Labels=Export"]}),
            "usage",
        ),
        (
            "row set",
            json!({"rows": ["APP-1", "APP-9"], "set": ["Labels=Export"]}),
            "not_found",
        ),
        ("row rm", json!({"rows": ["APP-1", "LAW-2"]}), "not_found"),
    ] {
        assert_eq!(t.liq(command, ask(asked)), Err(code.to_owned()));
    }
    let twice = [&file[0], &json!({"id": t.rows[0].to_string(), "cells": {}})].map(Clone::clone);
    for (line, code) in [
        (json!({"id": "APP-1", "cells": {"ID": 7}}), "unsupported"),
        (
            json!({"id": "APP-1", "cells": {"Epic": "Landing"}}),
            "bad_value",
        ),
        (
            json!({"id": "APP-1", "cells": {"Labels": ["Export", 1]}}),
            "bad_value",
        ),
        (
            json!({"id": "APP-1", "cells": {"Labels": {"Export": true}}}),
            "bad_value",
        ),
    ] {
        assert_eq!(t.liq("row set", text(&[line])), Err(code.to_owned()));
    }
    assert_eq!(t.liq("row set", text(&twice)), Err("usage".to_owned()));
    t.liq("row rm", ask(json!({"rows": ["APP-1", "APP-4", "app-5"]})))
        .unwrap();
    assert_eq!(shown(&mut t), filled[1..]);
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
        let cells = at(doc, &path);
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
            .groups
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
            sub: None,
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
    let labels = t.labels.clone();
    let step = |add: Cell, remove: Cell, but: Cell| AutomationStep {
        act: Step::Change {
            field: labels.clone(),
            add,
            remove,
        },
        only_if: vec![Filter {
            field: labels.clone(),
            matches: Match::NoneOf(but),
        }],
    };
    let mut setup = AutomationSetup {
        name: "Label".into(),
        trigger: Some(Trigger::FieldChanged(table.clone(), done.clone())),
        conditions: vec![Filter {
            field: t.labels.clone(),
            matches: Match::NoneOf(both.clone()),
        }],
        steps: vec![step(both.clone(), export.clone(), both)],
        outside: false,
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
    setup.steps = vec![step(t.of(&[2]), export, t.of(&[2]))];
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
        ..Default::default()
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
    let asked = json!({"table": table, "rows": [row], "add": ["Labels=Safari"]});
    t.w.cli(agent, "row set", asked).unwrap();
    let marks = t.w.review_marks(&t.page).unwrap();
    let cells: Vec<_> = marks.cells.iter().map(|(_, _, field, _)| field).collect();
    assert_eq!(cells, [&t.labels]);
}

struct Random(u64);

impl Random {
    fn below(&mut self, end: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % end as u64) as usize
    }

    fn some(&mut self, among: &[usize], most: usize) -> Vec<usize> {
        let mut left = among.to_vec();
        let count = (1 + self.below(most)).min(left.len());
        (0..count)
            .map(|_| left.swap_remove(self.below(left.len())))
            .collect()
    }
}

const VALUES: usize = 70;
const LIMIT: usize = 50;
const LISTED: usize = 5;

#[derive(Clone, Default)]
struct Model {
    held: Vec<usize>,
    gone: HashSet<usize>,
    added: HashSet<usize>,
    unsure: HashSet<usize>,
    doubted: HashSet<usize>,
    mixed: bool,
    removed: Vec<(usize, ActionId, bool)>,
}

impl Model {
    fn shown(&self) -> Vec<usize> {
        let shown = self.held.iter().filter(|at| !self.gone.contains(at));
        shown.copied().collect()
    }

    fn add(&mut self, at: usize) {
        if !self.held.contains(&at) {
            self.held.push(at);
        }
        self.added.insert(at);
    }

    fn remove(&mut self, at: usize) {
        self.held.retain(|held| *held != at);
        self.added.remove(&at);
    }

    fn set(&mut self, wanted: &[usize]) {
        let hidden = |m: &Self| -> Vec<usize> {
            let hidden = m.held.iter().filter(|at| m.gone.contains(at));
            hidden.copied().collect()
        };
        let mut kept = self.shown();
        kept.retain(|at| wanted.contains(at));
        if !wanted.starts_with(&kept) {
            let hidden = hidden(self);
            for at in wanted.iter().chain(&hidden) {
                if self.held.contains(at) {
                    self.unsure.insert(*at);
                } else {
                    self.added.insert(*at);
                }
            }
            self.held = wanted.iter().copied().chain(hidden).collect();
            return;
        }
        for at in self.shown() {
            if !wanted.contains(&at) {
                self.remove(at);
            }
        }
        for at in wanted {
            if !self.held.contains(at) {
                self.add(*at);
            }
        }
    }

    fn merged(&self, other: &Self, base: &Self) -> Self {
        let gone = |at: &usize| match (self.gone.contains(at), other.gone.contains(at)) {
            (one, two) if one == two => one,
            _ => !base.gone.contains(at),
        };
        let held = |at: &usize| match (self.held.contains(at), other.held.contains(at)) {
            (true, false) => self.added.contains(at),
            (false, true) => other.added.contains(at),
            (one, _) => one,
        };
        let unsure: HashSet<usize> = self.unsure.union(&other.unsure).copied().collect();
        let doubted = unsure.iter().chain(&self.doubted).chain(&other.doubted);
        Self {
            held: (0..VALUES).filter(held).collect(),
            gone: (0..VALUES).filter(gone).collect(),
            added: HashSet::new(),
            doubted: doubted.copied().filter(gone).collect(),
            mixed: self.mixed || other.mixed,
            removed: self.removed.clone(),
            unsure,
        }
    }
}

struct Device {
    t: Tickets,
    m: Model,
    side: usize,
    linked: Option<(BlockId, Vec<RowId>)>,
}

impl Device {
    fn select() -> Self {
        let mut t = tickets(&[&[]]);
        let table = t.table.clone();
        for at in t.names.len()..VALUES {
            let made = option(&mut t.w, &table, &t.labels, &format!("Label {at}"));
            t.names.push(made);
        }
        t.several(false, None).unwrap();
        t.set(&t.rows[0].clone(), t.one(4)).unwrap();
        t.several(true, None).unwrap();
        let held = vec![4];
        let m = Model {
            held,
            ..Model::default()
        };
        Self {
            t,
            m,
            side: 0,
            linked: None,
        }
    }

    fn link() -> Self {
        let mut t = tickets(&[&[]]);
        let home = area(&mut t.w, "Epics");
        let epics = table_in_area(&mut t.w, &home, "Epics");
        let rows: Vec<RowId> = (0..VALUES).map(|_| row(&mut t.w, &epics)).collect();
        t.labels = field(&mut t.w, &t.table.clone(), "Epic", FieldKind::Link);
        let target = Mutation::SetFieldLink {
            block: t.table.clone(),
            field: t.labels.clone(),
            table: Some(epics.clone()),
        };
        apply(&mut t.w, target).unwrap();
        let (table, row, link) = (t.table.clone(), t.rows[0].clone(), t.labels.clone());
        let t = t.edited(|doc| {
            let path = ["blocks", table.as_str(), "rows", row.as_str(), "cells"];
            let cells = at(doc, &path);
            let list = doc.put_object(&cells, link.as_str(), ObjType::List);
            let list = list.unwrap();
            for (at, row) in rows.iter().enumerate().take(LISTED) {
                doc.insert(&list, at, row.as_str()).unwrap();
            }
        });
        let m = Model {
            held: (0..LISTED).collect(),
            ..Model::default()
        };
        Self {
            t,
            m,
            side: 0,
            linked: Some((epics, rows)),
        }
    }

    fn cell(&self, held: &[usize]) -> Cell {
        match &self.linked {
            _ if held.is_empty() => Empty,
            Some((_, rows)) => Links(held.iter().map(|&at| rows[at].clone()).collect()),
            None => self.t.of(held),
        }
    }

    fn shown(&mut self) -> Vec<usize> {
        match (self.t.held().remove(0), &self.linked) {
            (Empty, _) => Vec::new(),
            (Links(held), Some((_, rows))) => {
                let at = |id: &RowId| rows.iter().position(|row| row == id).unwrap();
                held.iter().map(at).collect()
            }
            (Options(held), None) => {
                let names = &self.t.names;
                let at = |id: &OptionId| names.iter().position(|name| name == id).unwrap();
                held.iter().map(at).collect()
            }
            (cell, _) => panic!("{cell:?}"),
        }
    }

    fn agrees(&mut self, told: &str) {
        let mut expected = self.m.shown();
        if self.linked.is_none() {
            expected.sort_unstable();
        }
        assert_eq!(self.shown(), expected, "{told}");
        let empty = self.t.found(Match::Empty).len();
        assert_eq!(empty, usize::from(expected.is_empty()), "{told}");
    }

    fn undo(&mut self, before: Model, touched: HashSet<usize>) {
        self.t.w.undo(&owner()).unwrap().unwrap();
        self.m = Model {
            mixed: before.mixed || touched.iter().any(|at| *at < LISTED),
            unsure: before.unsure.union(&touched).copied().collect(),
            ..before
        };
    }

    fn write(&mut self, random: &mut Random) -> String {
        let shown = self.m.shown();
        let live: Vec<usize> = (0..VALUES).filter(|at| !self.m.gone.contains(at)).collect();
        let before = self.m.clone();
        let mut touched: HashSet<usize> = HashSet::new();
        let (told, done) = if random.below(3) == 0 {
            let mut wanted = random.some(&shown, shown.len().max(1));
            if self.linked.is_none() {
                wanted.sort_unstable();
            } else if random.below(2) == 0 {
                wanted.sort_by_key(|at| shown.iter().position(|held| held == at));
            }
            if random.below(2) == 0 {
                let more = random.some(&live, 30);
                wanted.extend(more.iter().filter(|at| !shown.contains(at)));
            }
            self.m.set(&wanted);
            let (row, cell) = (self.t.rows[0].clone(), self.cell(&wanted));
            (format!("set {wanted:?}"), self.t.set(&row, cell))
        } else {
            let most = if random.below(4) == 0 { 25 } else { 3 };
            let (add, remove) = match random.below(3) {
                0 => (Vec::new(), random.some(&shown, most)),
                1 => (random.some(&live, most), random.some(&shown, most)),
                _ => (random.some(&live, most), Vec::new()),
            };
            let mut wanted = shown.clone();
            if self.linked.is_some() {
                wanted.retain(|at| !remove.contains(at));
            } else {
                wanted.retain(|at| add.contains(at) || !remove.contains(at));
            }
            wanted.extend(
                add.iter()
                    .filter(|at| !shown.contains(at) || remove.contains(at)),
            );
            let mut seen = HashSet::new();
            wanted.retain(|at| seen.insert(*at));
            self.m.set(&wanted);
            self.m.added.extend(&add);
            self.m.unsure.retain(|at| !add.contains(at));
            touched.extend(add.iter().chain(&remove));
            let (more, less) = (self.cell(&add), self.cell(&remove));
            let told = format!("add {add:?} remove {remove:?}");
            (told, self.t.change(0, more, less))
        };
        if self.linked.is_none() {
            self.m.held.sort_unstable();
        }
        let now = self.m.shown();
        let told = format!("{told} from {shown:?}");
        if now.len() > LIMIT.max(shown.len()) {
            assert_eq!(done, Err(Error::TooMany), "{told}");
            self.m = before;
        } else if now == shown && done == Err(Error::NoChange) {
            self.m = before;
        } else {
            assert_eq!(done, Ok(()), "{told}");
            self.agrees(&told);
            if self.m.mixed {
                self.m.unsure.extend(&self.m.held);
            }
            if random.below(4) == 0 {
                let both = now.iter().filter(|at| shown.contains(at));
                let both: HashSet<usize> = both.copied().collect();
                touched.extend(now.iter().chain(&shown).filter(|at| !both.contains(at)));
                touched.extend(self.m.added.difference(&before.added));
                touched.extend(self.m.unsure.difference(&before.unsure));
                self.undo(before, touched);
                return format!("undo {told}");
            }
        }
        told
    }

    fn lose(&mut self, at: usize) -> String {
        let gone = match &self.linked {
            Some((epics, rows)) => Mutation::RemoveRow {
                block: epics.clone(),
                row: rows[at].clone(),
            },
            None => Mutation::RemoveOption {
                block: self.t.table.clone(),
                field: self.t.labels.clone(),
                option: self.t.names[at].clone(),
            },
        };
        let action = apply(&mut self.t.w, gone).unwrap().action;
        let held = self.linked.is_none() && self.m.held.contains(&at);
        if self.linked.is_none() {
            self.m.remove(at);
        }
        self.m.gone.insert(at);
        self.m.removed.push((at, action, held));
        format!("lose {at}")
    }

    fn regain(&mut self) -> String {
        let (at, action, held) = self.m.removed.pop().unwrap();
        let done = self.t.w.revert(&owner(), &[action]);
        if done == Err(Error::Conflict) {
            let written = [&self.m.unsure, &self.m.doubted];
            let written = written.iter().any(|known| known.contains(&at));
            assert!(written || self.m.held.contains(&at), "regain {at}");
            return format!("refused {at}");
        }
        done.unwrap();
        self.m.gone.remove(&at);
        let shown = self.shown();
        if self.m.unsure.contains(&at) || self.m.doubted.remove(&at) {
            self.m.held.retain(|held| *held != at);
        } else {
            let held = held || self.m.held.contains(&at);
            assert_eq!(shown.contains(&at), held, "regain {at}");
        }
        self.m.held.retain(|held| self.m.gone.contains(held));
        self.m.held.splice(0..0, shown);
        self.m.unsure.insert(at);
        format!("regain {at}")
    }

    fn step(&mut self, random: &mut Random) {
        let told = match random.below(8) {
            0 => {
                let own = |at: &usize| at % 2 == self.side && !self.m.gone.contains(at);
                let live: Vec<usize> = (0..VALUES).filter(own).collect();
                let shown: Vec<usize> = self.m.shown().into_iter().filter(own).collect();
                let among = if shown.is_empty() { live } else { shown };
                self.lose(among[random.below(among.len())])
            }
            1 if !self.m.removed.is_empty() => self.regain(),
            _ => self.write(random),
        };
        self.agrees(&told);
    }

    fn apart(self) -> (Self, Self) {
        let (one, two) = self.t.apart();
        let part = |t, side| Self {
            t,
            m: Model {
                added: HashSet::new(),
                unsure: HashSet::new(),
                removed: match side {
                    0 => self.m.removed.clone(),
                    _ => Vec::new(),
                },
                ..self.m.clone()
            },
            side,
            linked: self.linked.clone(),
        };
        (part(one, 0), part(two, 1))
    }

    fn joined(self, other: Self, base: &Model) -> Self {
        let mut store = other.t.w.into_store();
        let table = self.t.table.clone();
        let mut t = self.t.joined_in(&mut store, &table);
        if let Some((epics, _)) = &self.linked {
            t = t.joined_in(&mut store, epics);
        }
        let m = self.m.merged(&other.m, base);
        let mut both = Self { t, m, ..self };
        let shown = both.shown();
        let mut once = shown.clone();
        once.sort_unstable();
        once.dedup();
        assert_eq!(once.len(), shown.len());
        for at in (0..VALUES).filter(|at| !both.m.gone.contains(at)) {
            if !both.m.unsure.contains(&at) {
                let held = both.m.held.contains(&at);
                assert_eq!(shown.contains(&at), held, "merged {at}");
            }
        }
        both.m.held.retain(|at| both.m.gone.contains(at));
        both.m.held.splice(0..0, shown);
        both
    }

    fn narrow(mut self) {
        let shown = self.shown();
        let told = self.t.w.surplus(&self.t.table, &self.t.labels, 0, 9);
        let told = told.unwrap();
        assert_eq!(told.count, usize::from(shown.len() > 1));
        let cell = self.cell(&shown);
        for row in &told.shown {
            assert_eq!(row.cell(&self.t.labels), Some(&cell));
        }
        self.t.several(false, None).unwrap();
        let first = match (&self.linked, shown.first()) {
            (_, None) => Empty,
            (None, Some(&at)) => self.t.one(at),
            (Some(_), Some(&at)) => self.cell(&[at]),
        };
        assert_eq!(self.t.held(), [first]);
        self.t.w.undo(&owner()).unwrap().unwrap();
        assert_eq!(self.shown(), shown);
    }
}

#[test]
fn values_behave_like_a_plain_list_through_edits_merges_undo_and_the_limit() {
    let mut largest = 0;
    for mut start in [Device::select(), Device::link()] {
        for seed in 1..=5_u64 {
            let mut random = Random(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15));
            let mut both;
            (start, both) = start.apart();
            for _ in 0..3 {
                let base = both.m.clone();
                let (mut one, mut other) = both.apart();
                for _ in 0..8 {
                    one.step(&mut random);
                    other.step(&mut random);
                }
                both = one.joined(other, &base);
                largest = largest.max(both.m.shown().len());
            }
            both.narrow();
        }
    }
    assert!(largest > LIMIT, "{largest}");
}

fn linked(t: &mut Tickets, name: &str, target: &BlockId) -> FieldId {
    let link = field(&mut t.w, &t.table.clone(), name, FieldKind::Link);
    let to = Mutation::SetFieldLink {
        block: t.table.clone(),
        field: link.clone(),
        table: Some(target.clone()),
    };
    apply(&mut t.w, to).unwrap();
    link
}

fn named(t: &mut Tickets, at: usize, name: &str) {
    let (table, row) = (t.table.clone(), t.rows[at].clone());
    let title = t.w.database(&table).unwrap().unwrap().fields[0].id.clone();
    set_cell(&mut t.w, &table, &row, &title, Text(name.into()));
}

#[test]
fn a_linked_row_that_is_gone_neither_counts_nor_stays_as_the_only_one() {
    let mut t = tickets(&[&[], &[], &[], &[]]);
    let table = t.table.clone();
    t.labels = linked(&mut t, "Epic", &table);
    let rows = t.rows.clone();
    let to = |held: &[usize]| Links(held.iter().map(|&at| rows[at].clone()).collect());
    for (row, held) in [(0, &[2, 3][..]), (1, &[2][..]), (3, &[2, 0, 1][..])] {
        t.set(&rows[row], to(held)).unwrap();
    }
    let gone = Mutation::RemoveRow {
        block: table.clone(),
        row: rows[2].clone(),
    };
    apply(&mut t.w, gone).unwrap();
    assert_eq!(t.held(), [to(&[3]), Empty, to(&[0, 1])]);
    let told = t.w.surplus(&table, &t.labels, 0, 9).unwrap();
    assert_eq!((told.rows, told.count, told.shown.len()), (3, 1, 1));
    assert_eq!(told.shown[0].links[0].1.len(), 2);
    named(&mut t, 0, "Login");
    named(&mut t, 1, "Export");
    t.several(false, Some("More")).unwrap();
    assert_eq!(t.held(), [to(&[3]), Empty, to(&[0])]);
    let database = t.w.database(&table).unwrap().unwrap();
    let rest = database.fields.last().unwrap().id.clone();
    assert_eq!(t.cells(&rest), [Empty, Empty, Text("Export".into())]);
}

#[test]
fn history_names_the_values_a_row_gained_and_lost() {
    let mut t = tickets(&[&[0], &[]]);
    let table = t.table.clone();
    named(&mut t, 0, "Login");
    named(&mut t, 1, "Security");
    let told = |t: &mut Tickets| {
        let action = t.w.history(None, 1).unwrap().remove(0).id;
        let mut changes = t.w.changes(&[action]).unwrap();
        assert_eq!(changes.len(), 1);
        let change = changes.remove(0);
        (change.before.unwrap(), change.after.unwrap())
    };
    let (export, safari) = (t.of(&[0]), t.of(&[2]));
    t.change(0, safari, export).unwrap();
    assert_eq!(
        told(&mut t),
        ("Login, Export".into(), "Login, Safari".into())
    );
    t.labels = linked(&mut t, "Epic", &table);
    let epic = Links(vec![t.rows[1].clone()]);
    t.change(0, epic, Empty).unwrap();
    let linked = ("Login, Safari".into(), "Login, Safari, Security".into());
    assert_eq!(told(&mut t), linked);
}

#[test]
fn undoing_a_value_of_the_title_field_finds_the_linking_rows_by_the_old_title() {
    let mut t = tickets(&[&[], &[]]);
    let home = area(&mut t.w, "Epics");
    let epics = table_in_area(&mut t.w, &home, "Epics");
    let title = t.w.database(&epics).unwrap().unwrap().fields[0].id.clone();
    let kind = Mutation::SetFieldKind {
        block: epics.clone(),
        field: title.clone(),
        kind: FieldKind::Select,
        several: true,
    };
    apply(&mut t.w, kind).unwrap();
    let names = ["Billing", "Zebra"].map(|name| option(&mut t.w, &epics, &title, name));
    let epic = row(&mut t.w, &epics);
    set_cell(
        &mut t.w,
        &epics,
        &epic,
        &title,
        Options(vec![names[0].clone()]),
    );
    let link = linked(&mut t, "Epic", &epics);
    let (table, ticket) = (t.table.clone(), t.rows[0].clone());
    set_cell(&mut t.w, &table, &ticket, &link, Links(vec![epic.clone()]));
    let found = |t: &mut Tickets| {
        let hits = t.w.search("Zebra", liquid_core::Found::Row, 9).unwrap();
        hits.iter().any(|hit| hit.id.contains(ticket.as_str()))
    };
    assert!(!found(&mut t));
    let add = Mutation::ChangeValues {
        block: epics,
        row: epic,
        cells: Vec::new(),
        values: vec![ValueChange {
            field: title,
            add: Options(vec![names[1].clone()]),
            remove: Empty,
        }],
    };
    apply(&mut t.w, add).unwrap();
    assert!(found(&mut t));
    t.w.undo(&owner()).unwrap();
    assert!(!found(&mut t));
}

#[test]
fn a_filter_that_does_not_fit_is_refused_and_only_a_view_leaves_it_out() {
    let mut t = tickets(&[&[0, 1], &[2], &[]]);
    let day = field(&mut t.w, &t.table.clone(), "Day", FieldKind::Date);
    let view = t.w.views(&t.page, 0, 9).unwrap();
    let view = view
        .iter()
        .find(|view| view.block == t.table)
        .unwrap()
        .id
        .clone();
    for matches in [
        Match::Contains("x".into()),
        Match::AnyOf(Options(Vec::new())),
    ] {
        let mut query = all();
        query.filters = vec![Filter {
            field: t.labels.clone(),
            matches,
        }];
        assert_eq!(t.w.rows(&t.table, &query), Err(Error::WrongKind));
        assert_eq!(
            t.w.groups(&t.table, &query, &t.labels),
            Err(Error::WrongKind)
        );
        let shown = t.w.joined_rows(&Permission::Owner, &t.page, &view, &query);
        assert_eq!(shown.unwrap().count, 3);
        let fitting = t.w.on_page(None, &t.table, query).unwrap();
        assert_eq!(t.w.rows(&t.table, &fitting).unwrap().count, 3);
    }
    let mut query = all();
    query.filters = vec![Filter {
        field: day.clone(),
        matches: Match::Empty,
    }];
    let gone = Mutation::RemoveField {
        block: t.table.clone(),
        field: day,
    };
    field(&mut t.w, &t.table.clone(), "Due", FieldKind::Date);
    apply(&mut t.w, gone).unwrap();
    assert_eq!(t.w.rows(&t.table, &query), Err(Error::NotFound));
    let (table, view) = (t.table.to_string(), view.to_string());
    for (asked, count) in [
        (r#"Labels=["Export"]"#, Ok(1)),
        ("Labels=Export", Ok(1)),
        (r#"Labels=["Export","Safari"]"#, Ok(2)),
        ("Labels=[]", Ok(1)),
        ("Due=soon", Err("bad_value")),
    ] {
        for (command, asked) in [
            ("table rows", json!({"table": table, "where": [asked]})),
            ("view rows", json!({"view": view, "where": [asked]})),
        ] {
            let found = t.liq(command, asked.clone());
            let found = found.map(|answer| answer["count"].as_u64().unwrap());
            assert_eq!(found, count.map_err(str::to_owned), "{command} {asked}");
        }
    }
}

#[test]
fn an_automation_whose_condition_no_longer_fits_reports_it_and_does_not_run() {
    let mut t = tickets(&[&[0]]);
    let table = t.table.clone();
    let done = field(&mut t.w, &table, "Done", FieldKind::Checkbox);
    let note = field(&mut t.w, &table, "Note", FieldKind::Text);
    let setup = AutomationSetup {
        name: "Note".into(),
        trigger: Some(Trigger::FieldChanged(table.clone(), done.clone())),
        conditions: vec![Filter {
            field: t.labels.clone(),
            matches: Match::NoneOf(t.of(&[1])),
        }],
        steps: vec![
            Step::Set {
                field: note.clone(),
                value: Text("ran".into()),
            }
            .into(),
        ],
        outside: false,
    };
    let create = Mutation::CreateAutomation {
        setup: Box::new(setup),
    };
    apply(&mut t.w, create).unwrap();
    let kind = Mutation::SetFieldKind {
        block: table.clone(),
        field: t.labels.clone(),
        kind: FieldKind::Text,
        several: false,
    };
    apply(&mut t.w, kind).unwrap();
    let tick = Mutation::SetCell {
        block: table,
        row: t.rows[0].clone(),
        field: done,
        value: Cell::Checkbox(true),
    };
    let ran = apply(&mut t.w, tick).unwrap().ran;
    assert_eq!(ran.len(), 1);
    let reason = "its condition uses “Labels”, whose type was changed";
    assert_eq!(ran[0].outcome, Err(Error::Refused(reason.into())));
    assert_eq!(t.cells(&note), [Empty]);
}

#[test]
fn a_link_cell_whose_rows_are_all_gone_counts_as_empty_until_one_returns() {
    let mut t = tickets(&[&[0], &[0], &[]]);
    let (table, page) = (t.table.clone(), t.page.clone());
    let labels = t.labels.clone();
    let home = area(&mut t.w, "Epics");
    let epics = table_in_area(&mut t.w, &home, "Epics");
    let [login, export] = [(); 2].map(|()| row(&mut t.w, &epics));
    t.labels = linked(&mut t, "Epic", &epics);
    let rows = t.rows.clone();
    t.set(&rows[0], Links(vec![login.clone(), export.clone()]))
        .unwrap();
    let set = Mutation::SetCell {
        block: table.clone(),
        row: rows[1].clone(),
        field: t.labels.clone(),
        value: Links(vec![export]),
    };
    let exported = apply(&mut t.w, set).unwrap().action;
    t.set(&rows[1], Links(vec![login.clone()])).unwrap();
    let view = t.w.views(&page, 0, 9).unwrap();
    let view = view.iter().find(|view| view.block == table).unwrap();
    let view = view.id.clone();
    let agrees = |t: &mut Tickets, empty: &[usize]| {
        let left: Vec<usize> = (0..3).filter(|at| !empty.contains(at)).collect();
        for (matches, wanted) in [(Match::Empty, empty), (Match::NotEmpty, &left)] {
            assert_eq!(t.found(matches.clone()), wanted, "{matches:?}");
            let mut query = all();
            query.filters = vec![Filter {
                field: t.labels.clone(),
                matches,
            }];
            let shown = t.w.joined_rows(&Permission::Owner, &page, &view, &query);
            let shown = shown.unwrap().rows.into_iter().map(|row| row.row.id);
            let wanted: Vec<RowId> = wanted.iter().map(|&at| t.rows[at].clone()).collect();
            assert_eq!(shown.collect::<Vec<_>>(), wanted);
            let groups = t.w.groups(&table, &query, &labels).unwrap().groups;
            let counted: usize = groups.iter().map(|group| group.count).sum();
            assert_eq!(counted, wanted.len());
        }
        let asked = json!({"table": table.as_str(), "where": ["Epic=[]"]});
        assert_eq!(t.liq("table rows", asked).unwrap()["count"], empty.len());
    };
    agrees(&mut t, &[2]);
    let gone = Mutation::RemoveRow {
        block: epics,
        row: login,
    };
    let gone = apply(&mut t.w, gone).unwrap().action;
    agrees(&mut t, &[1, 2]);
    t.w.revert(&owner(), std::slice::from_ref(&gone)).unwrap();
    agrees(&mut t, &[2]);
    t.w.undo(&owner()).unwrap().unwrap();
    agrees(&mut t, &[1, 2]);
    let linking = t.w.row_page(&table, &rows[1]).unwrap();
    t.w.restore_fields(&owner(), &linking, &exported).unwrap();
    agrees(&mut t, &[2]);
}

#[test]
fn a_view_over_several_tables_counts_a_link_cell_whose_rows_are_all_gone_as_empty() {
    let mut b = both();
    let home = area(&mut b.t.w, "Epics");
    let epics = table_in_area(&mut b.t.w, &home, "Epics");
    let login = row(&mut b.t.w, &epics);
    let ticket_epic = linked(&mut b.t, "Epic", &epics);
    b.t.table = b.requests.clone();
    let request_epic = linked(&mut b.t, "Epic", &epics);
    let (tickets, requests) = (b.t.rows.clone(), b.requests.clone());
    let own = b.t.w.view(&b.page, &b.view).unwrap().unwrap().block;
    for (table, row, field) in [
        (&own, &tickets[0], &ticket_epic),
        (&requests, &b.row, &request_epic),
    ] {
        set_cell(&mut b.t.w, table, row, field, Links(vec![login.clone()]));
    }
    let shown =
        b.t.w
            .joined_tables(&Permission::Owner, &b.page, &b.view)
            .unwrap();
    let epic = shown.columns.iter().find(|c| c.field.name == "Epic");
    let epic = epic.unwrap().field.id.clone();
    let found = |t: &mut Tickets, matches: Match| {
        let mut query = all();
        query.filters = vec![Filter {
            field: epic.clone(),
            matches,
        }];
        let shown =
            t.w.joined_rows(&Permission::Owner, &b.page, &b.view, &query);
        let shown = shown.unwrap();
        assert_eq!(shown.count, shown.rows.len());
        let rows = shown.rows.into_iter().map(|row| row.row.id);
        rows.collect::<Vec<_>>()
    };
    let linking = vec![tickets[0].clone(), b.row.clone()];
    let every = vec![tickets[0].clone(), tickets[1].clone(), b.row.clone()];
    for _ in 0..2 {
        assert_eq!(found(&mut b.t, Match::NotEmpty), linking);
        assert_eq!(found(&mut b.t, Match::Empty), every[1..2]);
        let gone = Mutation::RemoveRow {
            block: epics.clone(),
            row: login.clone(),
        };
        let gone = apply(&mut b.t.w, gone).unwrap().action;
        assert_eq!(found(&mut b.t, Match::NotEmpty), []);
        assert_eq!(found(&mut b.t, Match::Empty), every);
        b.t.w.revert(&owner(), &[gone]).unwrap();
    }
}
