use std::collections::{HashMap, HashSet};

use liquid_core::{
    ActionId, AutomationSetup, AutomationStep, BlockId, Cell, CellInput, Created, Document, Error,
    FieldId, FieldKind, Filter, Found, MAX_CONDITIONS, Match, MemoryStore, Mutation, Origin,
    PageId, Place, Purge, Request, RowId, Sort, Step, Store, Template, Trigger, Write,
};

use super::entries;
use crate::common::*;

struct Requests {
    w: Workspace,
    page: PageId,
    table: BlockId,
    name: FieldId,
}

fn add(w: &mut Workspace, table: &BlockId, name: &FieldId, text: &str) -> RowId {
    let added = Mutation::AddRow {
        block: table.clone(),
        place: Place::Last,
        cells: vec![(name.clone(), Cell::Text(text.into()))],
    };
    let Created::Row(row) = created(w, added) else {
        panic!("a row")
    };
    row
}

fn requests(rows: &[&str]) -> Requests {
    let (mut w, _, page) = private_page("Requests");
    let (table, _) = table(&mut w, &page, "Requests");
    let name = w.database(&table).unwrap().unwrap().fields[0].id.clone();
    for text in rows {
        add(&mut w, &table, &name, text);
    }
    Requests {
        w,
        page,
        table,
        name,
    }
}

fn listed(w: &mut Workspace, table: &BlockId) -> Vec<String> {
    let database = w.database(table).unwrap().unwrap();
    let ids: Vec<FieldId> = database
        .fields
        .iter()
        .filter(|field| field.kind == FieldKind::Id)
        .map(|field| field.id.clone())
        .collect();
    let rows = w.rows(table, &all()).unwrap().rows;
    rows.iter()
        .map(|row| {
            let shown: Vec<String> = ids
                .iter()
                .map(|field| match row.cell(field) {
                    Some(Cell::Id(id)) if id.shared => format!("{id} shared"),
                    Some(Cell::Id(id)) => id.to_string(),
                    other => format!("{other:?}"),
                })
                .collect();
            shown.join(" ")
        })
        .collect()
}

fn hits(w: &mut Workspace, query: &str) -> Vec<String> {
    let found = w.search(query, Found::Row, 10).unwrap();
    found.into_iter().map(|hit| hit.text).collect()
}

fn remove(w: &mut Workspace, table: &BlockId, row: &RowId) {
    let gone = Mutation::RemoveRow {
        block: table.clone(),
        row: row.clone(),
    };
    apply(w, gone).unwrap();
}

fn set_prefix(w: &mut Workspace, table: &BlockId, field: &FieldId, prefix: &str) {
    let changed = Mutation::SetPrefix {
        block: table.clone(),
        field: field.clone(),
        prefix: prefix.into(),
    };
    apply(w, changed).unwrap();
}

#[test]
fn rows_get_a_number_once_and_for_good() {
    let mut t = requests(&["Quotes", "Dark mode"]);
    assert_eq!(listed(&mut t.w, &t.table), ["", ""]);
    let field = give_ids(&mut t.w, &t.table, "app");
    assert_eq!(listed(&mut t.w, &t.table), ["APP-1", "APP-2"]);

    let third = add(&mut t.w, &t.table, &t.name, "Export");
    let first = Mutation::AddRow {
        block: t.table.clone(),
        place: Place::First,
        cells: Vec::new(),
    };
    apply(&mut t.w, first).unwrap();
    let four = ["APP-4", "APP-1", "APP-2", "APP-3"];
    assert_eq!(listed(&mut t.w, &t.table), four);
    let mut w = Workspace::open(t.w.into_store()).unwrap();
    assert_eq!(listed(&mut w, &t.table), four);

    let typed = Mutation::SetCell {
        block: t.table.clone(),
        row: third,
        field: field.clone(),
        value: Cell::Empty,
    };
    assert_eq!(apply(&mut w, typed).unwrap_err(), Error::WrongKind);
    let kind = Mutation::SetFieldKind {
        block: t.table.clone(),
        field: field.clone(),
        kind: FieldKind::Text,
        several: false,
    };
    assert_eq!(apply(&mut w, kind).unwrap_err(), Error::WrongKind);
    let second = apply(&mut w, id_field(&t.table, "TWO")).unwrap_err();
    assert_eq!(
        second,
        Error::Refused("This Table already has an ID field.".into())
    );

    let gone = Mutation::RemoveField {
        block: t.table.clone(),
        field,
    };
    apply(&mut w, gone).unwrap();
    add(&mut w, &t.table, &t.name, "Meanwhile");
    give_ids(&mut w, &t.table, "NEW");
    assert_eq!(
        listed(&mut w, &t.table),
        ["NEW-4", "NEW-1", "NEW-2", "NEW-3", "NEW-5"]
    );
}

#[test]
fn no_number_is_given_twice() {
    let mut t = requests(&["One"]);
    let numbering = give_ids(&mut t.w, &t.table, "APP");
    let two = add(&mut t.w, &t.table, &t.name, "Two");
    let begun = entries(&mut t.w)[0].actions.clone();
    add(&mut t.w, &t.table, &t.name, "Three");
    t.w.revert(&owner(), &begun).unwrap();
    assert_eq!(listed(&mut t.w, &t.table), ["APP-1", "APP-3"]);
    add(&mut t.w, &t.table, &t.name, "Four");
    t.w.undo(&owner()).unwrap().unwrap();
    add(&mut t.w, &t.table, &t.name, "Five");
    assert_eq!(listed(&mut t.w, &t.table), ["APP-1", "APP-3", "APP-5"]);

    let undone = entries(&mut t.w)
        .iter()
        .find(|entry| entry.title.starts_with("Reverted"))
        .map(|entry| entry.actions.clone())
        .unwrap();
    t.w.revert(&owner(), &undone).unwrap();
    assert_eq!(
        listed(&mut t.w, &t.table),
        ["APP-1", "APP-2", "APP-3", "APP-5"]
    );

    let five = t.w.rows(&t.table, &all()).unwrap().rows[3].id.clone();
    remove(&mut t.w, &t.table, &five);
    remove(&mut t.w, &t.table, &two);
    t.w.purge(&owner(), &Purge::Table(t.table.clone())).unwrap();
    add(&mut t.w, &t.table, &t.name, "Six");
    assert_eq!(listed(&mut t.w, &t.table), ["APP-1", "APP-3", "APP-6"]);
    let found = t.w.database(&t.table).unwrap().unwrap().fields;
    assert_eq!(found[0].id, numbering);
}

#[test]
fn undoing_a_new_row_and_redoing_it_keeps_its_number() {
    let mut t = requests(&["One"]);
    give_ids(&mut t.w, &t.table, "APP");
    add(&mut t.w, &t.table, &t.name, "Two");
    t.w.undo(&owner()).unwrap().unwrap();
    assert_eq!(listed(&mut t.w, &t.table), ["APP-1"]);
    t.w.redo(&owner()).unwrap().unwrap();
    assert_eq!(listed(&mut t.w, &t.table), ["APP-1", "APP-2"]);
    add(&mut t.w, &t.table, &t.name, "Three");
    assert_eq!(listed(&mut t.w, &t.table), ["APP-1", "APP-2", "APP-3"]);
}

#[test]
fn undoing_the_field_frees_its_prefix() {
    let mut t = requests(&["One"]);
    let area = t.w.areas().unwrap()[0].id.clone();
    let other = table_in_area(&mut t.w, &area, "Other");
    give_ids(&mut t.w, &t.table, "APP");
    t.w.undo(&owner()).unwrap().unwrap();
    assert_eq!(listed(&mut t.w, &t.table), [""]);
    give_ids(&mut t.w, &other, "APP");
    assert!(hits(&mut t.w, "APP-1").is_empty());
    t.w.undo(&owner()).unwrap().unwrap();
    t.w.redo(&owner()).unwrap().unwrap();
    assert_eq!(
        apply(&mut t.w, id_field(&t.table, "APP")).unwrap_err(),
        Error::Refused("“APP” is already used in this Workspace.".into())
    );
}

#[test]
fn restoring_a_version_never_lowers_or_changes_a_number() {
    let mut t = requests(&["One", "Two"]);
    let before = entries(&mut t.w)[0].actions[0].clone();
    give_ids(&mut t.w, &t.table, "APP");
    let one = t.w.rows(&t.table, &all()).unwrap().rows[0].id.clone();
    add(&mut t.w, &t.table, &t.name, "Three");
    let three = entries(&mut t.w)[0].actions[0].clone();
    t.w.undo(&owner()).unwrap().unwrap();
    remove(&mut t.w, &t.table, &one);
    add(&mut t.w, &t.table, &t.name, "Four");
    assert_eq!(listed(&mut t.w, &t.table), ["APP-2", "APP-4"]);

    t.w.restore(&owner(), &t.page, &three).unwrap();
    assert_eq!(listed(&mut t.w, &t.table), ["APP-1", "APP-2", "APP-3"]);
    add(&mut t.w, &t.table, &t.name, "Five");
    assert_eq!(listed(&mut t.w, &t.table)[3], "APP-5");

    t.w.restore(&owner(), &t.page, &before).unwrap();
    assert_eq!(listed(&mut t.w, &t.table), ["", ""]);
    give_ids(&mut t.w, &t.table, "APP");
    add(&mut t.w, &t.table, &t.name, "Six");
    assert_eq!(listed(&mut t.w, &t.table), ["APP-1", "APP-2", "APP-6"]);
}

#[test]
fn a_row_that_comes_back_from_before_the_field_gets_the_next_number() {
    let mut t = requests(&["One", "Two"]);
    let one = t.w.rows(&t.table, &all()).unwrap().rows[0].id.clone();
    remove(&mut t.w, &t.table, &one);
    let gone = entries(&mut t.w)[0].actions.clone();
    give_ids(&mut t.w, &t.table, "APP");
    assert_eq!(listed(&mut t.w, &t.table), ["APP-1"]);
    t.w.revert(&owner(), &gone).unwrap();
    assert_eq!(listed(&mut t.w, &t.table), ["APP-2", "APP-1"]);
}

#[test]
fn a_deleted_row_whose_id_was_given_out_again_comes_back_under_the_next_one() {
    let mut t = requests(&["One", "Two"]);
    give_ids(&mut t.w, &t.table, "APP");
    let given = entries(&mut t.w)[0].actions.clone();
    let two = t.w.rows(&t.table, &all()).unwrap().rows[1].id.clone();
    remove(&mut t.w, &t.table, &two);
    let gone = entries(&mut t.w)[0].actions.clone();
    t.w.revert(&owner(), &given).unwrap();
    give_ids(&mut t.w, &t.table, "APP");
    let three = Mutation::AddRow {
        block: t.table.clone(),
        place: Place::First,
        cells: vec![(t.name.clone(), Cell::Text("Three".into()))],
    };
    apply(&mut t.w, three).unwrap();
    assert_eq!(listed(&mut t.w, &t.table), ["APP-2", "APP-1"]);

    t.w.revert(&owner(), &gone).unwrap();
    let back = ["APP-2", "APP-1", "APP-3"];
    assert_eq!(listed(&mut t.w, &t.table), back);
    assert_eq!(hits(&mut t.w, "APP-2"), ["Three"]);
    assert_eq!(hits(&mut t.w, "APP-3"), ["Two"]);
    t.w.undo(&owner()).unwrap().unwrap();
    assert_eq!(listed(&mut t.w, &t.table), ["APP-2", "APP-1"]);
    t.w.redo(&owner()).unwrap().unwrap();
    assert_eq!(listed(&mut t.w, &t.table), back);
    add(&mut t.w, &t.table, &t.name, "Four");
    assert_eq!(listed(&mut t.w, &t.table)[3], "APP-4");
}

#[test]
fn a_version_whose_prefix_another_table_took_comes_back_under_a_free_one() {
    let mut t = requests(&["One"]);
    let field = give_ids(&mut t.w, &t.table, "APP");
    set_prefix(&mut t.w, &t.table, &field, "BUG");
    let then = entries(&mut t.w)[0].actions[0].clone();
    t.w.undo(&owner()).unwrap().unwrap();
    let area = t.w.areas().unwrap()[0].id.clone();
    let other = table_in_area(&mut t.w, &area, "Bugs");
    give_ids(&mut t.w, &other, "BUG");
    add(&mut t.w, &t.table, &t.name, "Two");
    t.w.restore(&owner(), &t.page, &then).unwrap();
    assert_eq!(listed(&mut t.w, &t.table), ["BUG2-1"]);
    assert_eq!(hits(&mut t.w, "BUG2-1"), ["One"]);
    assert!(hits(&mut t.w, "BUG-1").is_empty());
}

#[test]
fn a_prefix_belongs_to_one_table_and_old_ids_keep_leading_to_the_row() {
    let mut t = requests(&["Quotes are lost on export"]);
    let field = give_ids(&mut t.w, &t.table, "REQ");
    set_prefix(&mut t.w, &t.table, &field, "app");
    assert_eq!(listed(&mut t.w, &t.table), ["APP-1"]);
    for query in ["APP-1", "app 1", "app1", "REQ-1", " req-1 "] {
        assert_eq!(hits(&mut t.w, query), ["Quotes are lost on export"]);
    }
    for query in ["APP-2", "APP", "NOT-1", "APP-1 export"] {
        assert!(hits(&mut t.w, query).is_empty(), "{query}");
    }
    let area = t.w.areas().unwrap()[0].id.clone();
    let other = table_in_area(&mut t.w, &area, "Other");
    for taken in ["REQ", "app"] {
        let refused = apply(&mut t.w, id_field(&other, taken)).unwrap_err();
        assert!(matches!(refused, Error::Refused(_)), "{taken}: {refused:?}");
    }
    for wrong in ["", "1A", "A-B", "Ä", "ABCDEFGHIJK"] {
        let refused = apply(&mut t.w, id_field(&other, wrong)).unwrap_err();
        assert!(matches!(refused, Error::Refused(_)), "{wrong}: {refused:?}");
    }
    let deleted = Mutation::DeleteTable {
        block: t.table.clone(),
    };
    apply(&mut t.w, deleted).unwrap();
    assert!(hits(&mut t.w, "APP-1").is_empty());
    let refused = apply(&mut t.w, id_field(&other, "APP")).unwrap_err();
    assert!(matches!(refused, Error::Refused(_)));
    t.w.purge(&owner(), &Purge::Table(t.table)).unwrap();
    give_ids(&mut t.w, &other, "REQ");
    let numbered = t.w.database(&other).unwrap().unwrap().fields[0].id.clone();
    set_prefix(&mut t.w, &other, &numbered, "APP");
}

#[test]
fn a_duplicated_table_keeps_the_numbers_under_a_prefix_of_its_own() {
    let mut t = requests(&["One", "Two"]);
    give_ids(&mut t.w, &t.table, "APP");
    let two = t.w.rows(&t.table, &all()).unwrap().rows[1].id.clone();
    remove(&mut t.w, &t.table, &two);
    let twice = Mutation::DuplicateTable {
        id: None,
        page: t.page.clone(),
        after: None,
        table: t.table.clone(),
        name: "Copy".into(),
        tabs: Vec::new(),
    };
    let (copy, _) = block(&mut t.w, twice.clone());
    add(&mut t.w, &copy, &t.name, "Three");
    assert_eq!(listed(&mut t.w, &copy), ["APP2-1", "APP2-3"]);
    assert_eq!(listed(&mut t.w, &t.table), ["APP-1"]);
    let (third, _) = block(&mut t.w, twice);
    assert_eq!(listed(&mut t.w, &third), ["APP3-1"]);
    assert_eq!(hits(&mut t.w, "app2 3"), ["Three"]);
}

#[test]
fn an_agent_and_an_automation_add_rows_with_numbers() {
    let mut t = requests(&["One"]);
    let area = t.w.areas().unwrap()[0].id.clone();
    let log = table_in_area(&mut t.w, &area, "Log");
    let note = t.w.database(&log).unwrap().unwrap().fields[0].id.clone();
    give_ids(&mut t.w, &t.table, "APP");
    let field = give_ids(&mut t.w, &log, "LOG");
    let copied = |from: &FieldId| Mutation::CreateAutomation {
        setup: Box::new(AutomationSetup {
            name: "Log".into(),
            trigger: Some(Trigger::RowAdded(t.table.clone())),
            conditions: Vec::new(),
            steps: vec![
                Step::AddRow {
                    table: log.clone(),
                    cells: vec![(note.clone(), CellInput::Trigger(from.clone()))],
                }
                .into(),
            ],
            outside: false,
        }),
    };
    let refused = Mutation::CreateAutomation {
        setup: Box::new(AutomationSetup {
            name: "Type into IDs".into(),
            trigger: Some(Trigger::RowAdded(t.table.clone())),
            conditions: Vec::new(),
            steps: vec![
                Step::AddRow {
                    table: log.clone(),
                    cells: vec![(field, CellInput::Value(Cell::Text("LOG-9".into())))],
                }
                .into(),
            ],
            outside: false,
        }),
    };
    assert_eq!(apply(&mut t.w, refused).unwrap_err(), Error::WrongKind);
    created(&mut t.w, copied(&t.name));
    let agent = scribe(&mut t.w, Template::CanEdit);
    let added = Request {
        actor: agent,
        origin: Origin::Cli,
        mutation: Mutation::AddRow {
            block: t.table.clone(),
            place: Place::Last,
            cells: vec![(t.name.clone(), Cell::Text("Two".into()))],
        },
    };
    t.w.apply(added).unwrap();
    assert_eq!(listed(&mut t.w, &t.table), ["APP-1", "APP-2"]);
    assert!(listed(&mut t.w, &log).is_empty());
    add(&mut t.w, &t.table, &t.name, "Three");
    assert_eq!(listed(&mut t.w, &t.table), ["APP-1", "APP-2", "APP-3"]);
    assert_eq!(listed(&mut t.w, &log), ["LOG-1"]);
}

#[test]
fn numbers_that_come_with_a_column_of_keys_are_kept_and_counting_goes_on_after_them() {
    let mut t = requests(&["APP-12", "", "old-40", "APP-12", "soon", "7"]);
    let taken = Mutation::AddIdField {
        block: t.table.clone(),
        place: Place::First,
        name: "ID".into(),
        prefix: "APP".into(),
        numbers: Some(t.name.clone()),
    };
    apply(&mut t.w, taken).unwrap();
    assert_eq!(
        listed(&mut t.w, &t.table),
        ["APP-12", "APP-41", "APP-40", "APP-42", "APP-43", "APP-7"]
    );
    add(&mut t.w, &t.table, &t.name, "next");
    assert_eq!(listed(&mut t.w, &t.table)[6], "APP-44");
}

#[test]
fn ids_sort_and_filter_as_numbers_and_are_found_in_the_table() {
    let mut t = requests(&["a"; 12]);
    let id = give_ids(&mut t.w, &t.table, "APP");
    let read = |w: &mut Workspace, filters: Vec<Match>, descending: bool, search: &str| {
        let query = liquid_core::RowQuery {
            sorts: vec![Sort {
                field: id.clone(),
                descending,
            }],
            filters: filters
                .into_iter()
                .map(|matches| Filter {
                    field: id.clone(),
                    matches,
                })
                .collect(),
            search: Some(search.into()),
            ..all()
        };
        let rows = w.rows(&t.table, &query).unwrap().rows;
        rows.iter()
            .map(|row| match row.cell(&id) {
                Some(Cell::Id(id)) => id.number.unwrap(),
                other => panic!("{other:?}"),
            })
            .collect::<Vec<u64>>()
    };
    let number = |number: f64| Cell::Number(number);
    let w = &mut t.w;
    assert_eq!(read(w, vec![], true, "")[..3], [12, 11, 10]);
    assert_eq!(read(w, vec![Match::Is(number(10.0))], false, ""), [10]);
    let between = vec![Match::Above(number(8.0)), Match::Below(number(11.0))];
    assert_eq!(read(w, between, false, ""), [9, 10]);
    assert_eq!(read(w, vec![], false, "app-1"), [1]);
    assert_eq!(read(w, vec![], false, "1"), [1, 10, 11, 12]);
    assert_eq!(
        read(w, vec![Match::Contains("-12".into())], false, ""),
        [12]
    );
    assert!(read(w, vec![Match::Empty], false, "").is_empty());
}

#[test]
fn the_title_of_a_row_is_its_first_field_that_is_not_the_id() {
    let mut t = requests(&["Quotes"]);
    give_ids(&mut t.w, &t.table, "APP");
    let row = t.w.rows(&t.table, &all()).unwrap().rows[0].id.clone();
    let page = t.w.row_page(&t.table, &row).unwrap();
    assert_eq!(
        t.w.row_page_title(&page).unwrap().as_deref(),
        Some("Quotes")
    );
    let area = t.w.areas().unwrap()[0].id.clone();
    let other = table_in_area(&mut t.w, &area, "Contracts");
    let link = field(&mut t.w, &other, "Request", FieldKind::Link);
    let to = Mutation::SetFieldLink {
        block: other.clone(),
        field: link.clone(),
        table: Some(t.table.clone()),
    };
    apply(&mut t.w, to).unwrap();
    let contract = self::row(&mut t.w, &other);
    set_cell(
        &mut t.w,
        &other,
        &contract,
        &link,
        Cell::Links(vec![row.clone()]),
    );
    let rows = t.w.rows(&other, &all()).unwrap().rows;
    let linked = &rows[0].links[0].1[0];
    assert_eq!(
        (linked.name.as_str(), linked.shown_id.as_deref()),
        ("Quotes", Some("APP-1"))
    );
    set_cell(
        &mut t.w,
        &t.table,
        &row,
        &t.name,
        Cell::Text("Exports".into()),
    );
    assert_eq!(hits(&mut t.w, "exports").len(), 2);
}

fn chunks(w: &mut Workspace, document: &Document) -> Vec<Vec<u8>> {
    let mut store = w.replace_store(MemoryStore::default());
    let chunks = store.chunks(document).unwrap();
    w.replace_store(store);
    chunks
}

fn merged(mut desk: Workspace, mut laptop: Workspace, tables: &[&BlockId]) -> Workspace {
    let mut writes = Vec::new();
    let tables = tables.iter().map(|table| Document::Table((*table).clone()));
    for document in tables.chain([Document::Workspace]) {
        let known = chunks(&mut desk, &document);
        writes.extend(
            chunks(&mut laptop, &document)
                .into_iter()
                .filter(|chunk| !known.contains(chunk))
                .map(|chunk| Write::Append {
                    document: document.clone(),
                    chunk,
                }),
        );
    }
    let mut store = desk.into_store();
    store.migrate(&writes).unwrap();
    Workspace::open(store).unwrap()
}

#[test]
fn two_devices_that_number_apart_show_which_ids_are_shared() {
    let mut t = requests(&["One"]);
    give_ids(&mut t.w, &t.table, "APP");
    let store = t.w.into_store();
    let mut desk = Workspace::open(store.clone()).unwrap();
    let mut laptop = Workspace::open(store).unwrap();
    add(&mut desk, &t.table, &t.name, "From the desk");
    let away = add(&mut laptop, &t.table, &t.name, "From the laptop");
    add(&mut laptop, &t.table, &t.name, "Later");

    let mut w = merged(desk, laptop, &[&t.table]);
    let mut shown = listed(&mut w, &t.table);
    shown.sort();
    assert_eq!(shown, ["APP-1", "APP-2 shared", "APP-2 shared", "APP-3"]);
    let mut found = hits(&mut w, "APP-2");
    found.sort();
    assert_eq!(found, ["From the desk", "From the laptop"]);
    add(&mut w, &t.table, &t.name, "Next");
    assert!(listed(&mut w, &t.table).contains(&"APP-4".to_string()));
    remove(&mut w, &t.table, &away);
    let mut shown = listed(&mut w, &t.table);
    shown.sort();
    assert_eq!(shown, ["APP-1", "APP-2", "APP-3", "APP-4"]);
}

#[test]
fn undoing_a_change_to_one_row_keeps_the_ids_of_the_others_right() {
    let mut desk = requests(&["One"]);
    give_ids(&mut desk.w, &desk.table, "APP");
    let store = desk.w.into_store();
    let mut laptop = Workspace::open(store.clone()).unwrap();
    let mut desk_w = Workspace::open(store).unwrap();
    let mine = add(&mut desk_w, &desk.table, &desk.name, "Mine");
    let theirs = add(&mut laptop, &desk.table, &desk.name, "Theirs");
    let mut w = merged(desk_w, laptop, &[&desk.table]);
    let apart = ["APP-1", "APP-2 shared", "APP-2 shared"];
    assert_eq!(listed(&mut w, &desk.table), apart);

    let renamed = |row: &RowId| Mutation::SetCell {
        block: desk.table.clone(),
        row: row.clone(),
        field: desk.name.clone(),
        value: Cell::Text("Renamed".into()),
    };
    apply(&mut w, renamed(&mine)).unwrap();
    w.undo(&owner()).unwrap().unwrap();
    assert_eq!(listed(&mut w, &desk.table), apart);

    remove(&mut w, &desk.table, &theirs);
    assert_eq!(listed(&mut w, &desk.table), ["APP-1", "APP-2"]);
    w.undo(&owner()).unwrap().unwrap();
    assert_eq!(listed(&mut w, &desk.table), apart);
    w.redo(&owner()).unwrap().unwrap();
    assert_eq!(listed(&mut w, &desk.table), ["APP-1", "APP-2"]);

    add(&mut w, &desk.table, &desk.name, "Next");
    w.undo(&owner()).unwrap().unwrap();
    assert_eq!(listed(&mut w, &desk.table), ["APP-1", "APP-2"]);
    w.redo(&owner()).unwrap().unwrap();
    let whole = ["APP-1", "APP-2", "APP-3"];
    assert_eq!(listed(&mut w, &desk.table), whole);
    let mut w = Workspace::open(w.into_store()).unwrap();
    assert_eq!(listed(&mut w, &desk.table), whole);
}

#[test]
fn a_row_from_a_device_that_did_not_know_the_field_waits_for_its_number() {
    let t = requests(&["One"]);
    let store = t.w.into_store();
    let mut desk = Workspace::open(store.clone()).unwrap();
    let mut laptop = Workspace::open(store).unwrap();
    give_ids(&mut desk, &t.table, "APP");
    add(&mut laptop, &t.table, &t.name, "Unnumbered");
    let mut w = merged(desk, laptop, &[&t.table]);
    assert_eq!(listed(&mut w, &t.table), ["APP-1", "APP-…"]);
    assert!(hits(&mut w, "APP-…").is_empty());
    add(&mut w, &t.table, &t.name, "Next");
    assert_eq!(listed(&mut w, &t.table), ["APP-1", "APP-2", "APP-3"]);
}

#[test]
fn a_prefix_two_devices_took_apart_leads_to_both_rows() {
    let mut t = requests(&["One"]);
    let area = t.w.areas().unwrap()[0].id.clone();
    let other = table_in_area(&mut t.w, &area, "Other");
    let name = t.w.database(&other).unwrap().unwrap().fields[0].id.clone();
    add(&mut t.w, &other, &name, "Another one");
    let store = t.w.into_store();
    let mut desk = Workspace::open(store.clone()).unwrap();
    let mut laptop = Workspace::open(store).unwrap();
    give_ids(&mut desk, &t.table, "APP");
    give_ids(&mut laptop, &other, "APP");
    let mut w = merged(desk, laptop, &[&t.table, &other]);
    let mut found = hits(&mut w, "APP-1");
    found.sort();
    assert_eq!(found, ["Another one", "One"]);
}

fn numbers_where(
    w: &mut Workspace,
    table: &BlockId,
    matches: Option<Match>,
    search: &str,
) -> Vec<u64> {
    let fields = w.database(table).unwrap().unwrap().fields;
    let id = fields
        .into_iter()
        .find(|field| field.kind == FieldKind::Id)
        .unwrap()
        .id;
    let query = liquid_core::RowQuery {
        filters: matches
            .into_iter()
            .map(|matches| Filter {
                field: id.clone(),
                matches,
            })
            .collect(),
        search: Some(search.into()),
        ..all()
    };
    let rows = w.rows(table, &query).unwrap().rows;
    rows.iter()
        .map(|row| match row.cell(&id) {
            Some(Cell::Id(id)) => id.number.unwrap(),
            other => panic!("{other:?}"),
        })
        .collect()
}

fn typed(id: &str) -> Cell {
    Cell::Text(id.into())
}

#[test]
fn an_id_is_the_same_however_it_is_written() {
    let mut t = requests(&["row"; 12]);
    let field = give_ids(&mut t.w, &t.table, "REQ");
    set_prefix(&mut t.w, &t.table, &field, "APP");
    let w = &mut t.w;
    for same in [
        "APP-12", "app 12", "app12", "APP-0012", " App-12 ", "req-12", "REQ012",
    ] {
        assert_eq!(hits(w, same).len(), 1, "{same}");
        assert_eq!(numbers_where(w, &t.table, None, same), [12], "{same}");
        let is = Some(Match::Is(typed(same)));
        assert_eq!(numbers_where(w, &t.table, is, ""), [12], "{same}");
        let contains = Some(Match::Contains(same.into()));
        assert_eq!(numbers_where(w, &t.table, contains, ""), [12], "{same}");
    }
    let bare = Some(Match::Below(typed("002")));
    assert_eq!(numbers_where(w, &t.table, bare, ""), [1]);
    for none in ["APP-0", "APP--1", "APP-00000000000000001", "LAW-1", "A PP1"] {
        assert!(hits(w, none).is_empty(), "{none}");
        assert!(numbers_where(w, &t.table, None, none).is_empty(), "{none}");
    }
    let long = "a1".repeat(500);
    assert!(hits(w, &long).is_empty());
}

#[test]
fn an_id_under_a_prefix_that_ends_in_a_digit_belongs_to_the_table_that_has_it() {
    let mut t = requests(&["a", "b", "c"]);
    give_ids(&mut t.w, &t.table, "TASK2");
    let area = t.w.areas().unwrap()[0].id.clone();
    let other = table_in_area(&mut t.w, &area, "Other");
    give_ids(&mut t.w, &other, "TASK");
    let w = &mut t.w;
    let is = Some(Match::Is(typed("task23")));
    assert_eq!(numbers_where(w, &t.table, is, ""), [3]);
    assert_eq!(numbers_where(w, &t.table, None, "TASK22"), [2]);
    assert_eq!(hits(w, "task23"), ["c"]);

    let area = w.areas().unwrap()[0].id.clone();
    let keyed = table_in_area(w, &area, "Keys");
    let name = w.database(&keyed).unwrap().unwrap().fields[0].id.clone();
    for key in ["V25", "V212"] {
        add(w, &keyed, &name, key);
    }
    apply(w, id_field_from(&keyed, "V2", &name)).unwrap();
    assert_eq!(listed(w, &keyed), ["V2-5", "V2-12"]);
}

fn id_field_from(table: &BlockId, prefix: &str, column: &FieldId) -> Mutation {
    Mutation::AddIdField {
        block: table.clone(),
        place: Place::First,
        name: "ID".into(),
        prefix: prefix.into(),
        numbers: Some(column.clone()),
    }
}

#[test]
fn a_filter_by_id_is_kept_as_its_number_and_refused_when_it_is_no_id() {
    let mut t = requests(&["a", "b"]);
    let field = give_ids(&mut t.w, &t.table, "REQ");
    set_prefix(&mut t.w, &t.table, &field, "APP");
    let view = t.w.views(&t.page, 0, usize::MAX).unwrap().remove(0);
    let filtered = |matches: Match| Mutation::SetTabFilter {
        page: t.page.clone(),
        view: view.id.clone(),
        tab: view.tabs[0].id.clone(),
        filters: vec![Filter {
            field: field.clone(),
            matches,
        }],
    };
    apply(&mut t.w, filtered(Match::Is(typed("req 2")))).unwrap();
    let kept = t.w.views(&t.page, 0, usize::MAX).unwrap().remove(0);
    let filter = &kept.tabs[0].setup.filters[0];
    assert_eq!(filter.matches, Match::Is(Cell::Number(2.0)));
    assert_eq!(
        apply(&mut t.w, filtered(Match::Is(typed("LAW-2")))).unwrap_err(),
        Error::Refused("“LAW-2” is no ID of this Table.".into())
    );

    let asked = |id: &str| {
        vec![Filter {
            field: field.clone(),
            matches: Match::Is(typed(id)),
        }]
    };
    let reacting = |top: &str, step: &str| Mutation::CreateAutomation {
        setup: Box::new(AutomationSetup {
            name: "Second".into(),
            trigger: Some(Trigger::FieldChanged(t.table.clone(), t.name.clone())),
            conditions: asked(top),
            steps: vec![AutomationStep {
                act: Step::Notify {
                    message: "Moved".into(),
                },
                only_if: asked(step),
            }],
            outside: false,
        }),
    };
    created(&mut t.w, reacting("app2", "req 2"));
    let setup = t.w.automations().unwrap().remove(0).setup;
    for kept in [&setup.conditions, &setup.steps[0].only_if] {
        assert_eq!(kept[0].matches, Match::Is(Cell::Number(2.0)));
    }
    for (top, step) in [("LAW-2", "app2"), ("app2", "LAW-2")] {
        let refused = apply(&mut t.w, reacting(top, step)).unwrap_err();
        assert!(matches!(refused, Error::Refused(_)), "{refused:?}");
    }
}

const HIGHEST: u64 = (1 << 53) - 1;

#[test]
fn the_highest_number_is_exact_and_the_last_one() {
    let highest = format!("APP-{HIGHEST}");
    let below = format!("APP-{}", HIGHEST - 1);
    let mut t = requests(&[&below, &highest]);
    apply(&mut t.w, id_field_from(&t.table, "APP", &t.name)).unwrap();
    assert_eq!(listed(&mut t.w, &t.table), [below, highest.clone()]);
    assert_eq!(hits(&mut t.w, &highest), [highest.as_str()]);
    for matches in [
        Match::Is(typed(&highest)),
        Match::Above(Cell::Number((HIGHEST - 1) as f64)),
    ] {
        assert_eq!(
            numbers_where(&mut t.w, &t.table, Some(matches), ""),
            [HIGHEST]
        );
    }
    let next = Mutation::AddRow {
        block: t.table.clone(),
        place: Place::Last,
        cells: Vec::new(),
    };
    let used_up = Error::Refused("This Table has no number left for another row.".into());
    assert_eq!(apply(&mut t.w, next).unwrap_err(), used_up);
    assert_eq!(t.w.rows(&t.table, &all()).unwrap().count, 2);

    let mut t = requests(&[&highest, "soon"]);
    let refused = apply(&mut t.w, id_field_from(&t.table, "APP", &t.name)).unwrap_err();
    assert_eq!(refused, used_up);
}

#[test]
fn undoing_the_field_takes_back_the_numbers_it_gave() {
    let mut t = requests(&["APP-12", "APP-7"]);
    give_ids(&mut t.w, &t.table, "APP");
    t.w.undo(&owner()).unwrap().unwrap();
    t.w.redo(&owner()).unwrap().unwrap();
    assert_eq!(listed(&mut t.w, &t.table), ["APP-1", "APP-2"]);
    t.w.undo(&owner()).unwrap().unwrap();
    let from_keys = id_field_from(&t.table, "APP", &t.name);
    apply(&mut t.w, from_keys.clone()).unwrap();
    assert_eq!(listed(&mut t.w, &t.table), ["APP-12", "APP-7"]);
    t.w.undo(&owner()).unwrap().unwrap();
    add(&mut t.w, &t.table, &t.name, "Third");
    give_ids(&mut t.w, &t.table, "APP");
    assert_eq!(listed(&mut t.w, &t.table), ["APP-1", "APP-2", "APP-3"]);
}

#[test]
fn undoing_the_field_leaves_the_numbers_once_another_row_got_one() {
    let mut t = requests(&["APP-12", "APP-7"]);
    give_ids(&mut t.w, &t.table, "APP");
    add(&mut t.w, &t.table, &t.name, "Third");
    t.w.undo(&owner()).unwrap().unwrap();
    t.w.undo(&owner()).unwrap().unwrap();
    assert_eq!(listed(&mut t.w, &t.table), ["", ""]);
    assert_eq!(
        apply(&mut t.w, id_field_from(&t.table, "APP", &t.name)).unwrap_err(),
        Error::Refused("The rows of this Table keep the numbers they have.".into())
    );
    give_ids(&mut t.w, &t.table, "APP");
    add(&mut t.w, &t.table, &t.name, "Fourth");
    assert_eq!(listed(&mut t.w, &t.table), ["APP-1", "APP-2", "APP-4"]);
}

#[test]
fn undoing_the_field_leaves_the_numbers_another_device_gave_as_well() {
    let t = requests(&["One", "Two"]);
    let store = t.w.into_store();
    let mut desk = Workspace::open(store.clone()).unwrap();
    let mut laptop = Workspace::open(store).unwrap();
    give_ids(&mut desk, &t.table, "APP");
    give_ids(&mut laptop, &t.table, "BUG");
    let mut w = merged(desk, laptop, &[&t.table]);
    assert_eq!(listed(&mut w, &t.table).len(), 2);
    w.undo(&owner()).unwrap().unwrap();
    assert_eq!(listed(&mut w, &t.table), ["BUG-1", "BUG-2"]);
}

#[test]
fn only_an_undo_that_brings_a_prefix_back_may_change_it() {
    let mut t = requests(&["One"]);
    let area = t.w.areas().unwrap()[0].id.clone();
    let other = table_in_area(&mut t.w, &area, "Other");
    let store = t.w.into_store();
    let mut desk = Workspace::open(store.clone()).unwrap();
    let mut laptop = Workspace::open(store).unwrap();
    give_ids(&mut desk, &t.table, "APP");
    let theirs = give_ids(&mut laptop, &other, "APP");
    let mut w = merged(desk, laptop, &[&t.table, &other]);
    let prefix = |w: &mut Workspace, table: &BlockId| {
        w.database(table).unwrap().unwrap().fields[0].prefix.clone()
    };
    for table in [&t.table, &other] {
        row(&mut w, table);
        w.undo(&owner()).unwrap().unwrap();
        assert_eq!(prefix(&mut w, table), "APP");
    }
    set_prefix(&mut w, &other, &theirs, "BUG");
    w.undo(&owner()).unwrap().unwrap();
    assert_eq!(prefix(&mut w, &other), "APP2");
    assert_eq!(prefix(&mut w, &t.table), "APP");
}

#[test]
fn a_text_that_ends_in_an_id_leads_to_its_row() {
    let mut t = requests(&["Quotes", "Exports"]);
    let field = give_ids(&mut t.w, &t.table, "REQ");
    set_prefix(&mut t.w, &t.table, &field, "APP");
    let mut ending = |text: &str| {
        let (id, hits) = t.w.id_at_end(text).unwrap()?;
        let shown: Vec<_> = hits.into_iter().filter_map(|hit| hit.shown_id).collect();
        Some((id, shown.join(" ")))
    };
    for (text, id, shown) in [
        ("We wait for app-2", "app-2", "APP-2"),
        ("über (APP 1", "APP 1", "APP-1"),
        ("see REQ-02", "REQ-02", "APP-2"),
        ("app2", "app2", "APP-2"),
        ("the 9 APP-2", "APP-2", "APP-2"),
        ("ISO-9001", "ISO-9001", ""),
        ("app2-2", "app2-2", ""),
    ] {
        assert_eq!(ending(text), Some((id.into(), shown.into())), "{text}");
    }
    for text in ["", "app-2 ", "app-", "2", "x-app-2", "üapp-2", "1 2"] {
        assert_eq!(ending(text), None, "{text}");
    }
    assert_eq!(ending(&"app2".repeat(1_000)), None);
}

fn offer(
    w: &mut Workspace,
    table: &BlockId,
    prefix: Option<&str>,
) -> (String, bool, bool, [usize; 2]) {
    let offer = w.id_offer(table, prefix).unwrap();
    let column = offer.column.is_some();
    (
        offer.prefix,
        offer.numbered,
        column,
        [offer.from_column, offer.new_numbers],
    )
}

#[test]
fn a_column_of_keys_is_offered_with_what_becomes_of_every_row() {
    let mut t = requests(&["OLD-7", "old 9", "OLD-7", "soon", ""]);
    let kept = |prefix: &str| (prefix.to_owned(), false, true, [2, 3]);
    assert_eq!(offer(&mut t.w, &t.table, None), kept("OLD"));
    assert_eq!(offer(&mut t.w, &t.table, Some("new")), kept("NEW"));
    apply(&mut t.w, id_field_from(&t.table, "OLD", &t.name)).unwrap();
    assert_eq!(
        listed(&mut t.w, &t.table),
        ["OLD-7", "OLD-9", "OLD-10", "OLD-11", "OLD-12"]
    );
    let numbered = ("OLD".to_owned(), true, false, [0, 0]);
    assert_eq!(offer(&mut t.w, &t.table, Some("OLD")), numbered);

    let area = t.w.areas().unwrap()[0].id.clone();
    let other = table_in_area(&mut t.w, &area, "2 Old-timers");
    assert_eq!(
        offer(&mut t.w, &other, None),
        ("OLD2".to_owned(), false, false, [0, 0])
    );
    let name = t.w.database(&other).unwrap().unwrap().fields[0].id.clone();
    for key in ["T21", "T22", "T213"] {
        add(&mut t.w, &other, &name, key);
    }
    assert_eq!(offer(&mut t.w, &other, None).0, "T");
    let two = ("T2".to_owned(), false, true, [3, 0]);
    assert_eq!(offer(&mut t.w, &other, Some("T2")), two);
    apply(&mut t.w, id_field_from(&other, "T2", &name)).unwrap();
    assert_eq!(listed(&mut t.w, &other), ["T2-1", "T2-2", "T2-13"]);
}

fn from_elsewhere(w: &mut Workspace, mutation: Mutation) {
    let request = Request {
        actor: owner(),
        origin: Origin::Cli,
        mutation,
    };
    w.apply(request).unwrap();
}

#[test]
fn every_way_back_to_the_field_finds_its_numbers_and_a_prefix_of_its_own() {
    type Way = fn(&mut Workspace, &PageId, &[ActionId]);
    let undo: Way = |w, _, _| drop(w.undo(&owner()).unwrap().unwrap());
    let redo: Way = |w, _, _| drop(w.redo(&owner()).unwrap().unwrap());
    let revert: Way = |w, _, added| drop(w.revert(&owner(), added).unwrap());
    let revert_the_undo: Way = |w, _, _| {
        let undone = entries(w)
            .into_iter()
            .find(|entry| entry.origin == Origin::Ui)
            .unwrap();
        w.revert(&owner(), &undone.actions).unwrap();
    };
    let restore: Way = |w, page, added| drop(w.restore(&owner(), page, &added[0]).unwrap());
    let ways = [
        ("redo", undo, redo),
        ("undo of a revert", revert, undo),
        ("revert of an undo", undo, revert_the_undo),
        ("restore", undo, restore),
    ];
    for (way, away, back) in ways {
        for taken in [false, true] {
            let mut t = requests(&["One", "Two"]);
            let area = t.w.areas().unwrap()[0].id.clone();
            let other = table_in_area(&mut t.w, &area, "Other");
            let second = t.w.rows(&t.table, &all()).unwrap().rows[1].id.clone();
            give_ids(&mut t.w, &t.table, "APP");
            let added = entries(&mut t.w)[0].actions.clone();
            away(&mut t.w, &t.page, &added);
            assert_eq!(listed(&mut t.w, &t.table), ["", ""], "{way}");
            let moved = Mutation::MoveRow {
                block: t.table.clone(),
                row: second,
                place: Place::First,
                group: None,
                from: None,
                sub: None,
            };
            from_elsewhere(&mut t.w, moved);
            if taken {
                from_elsewhere(&mut t.w, id_field(&other, "APP"));
            }
            back(&mut t.w, &t.page, &added);
            let own = if taken { "APP2" } else { "APP" };
            for (number, title) in [(1, "One"), (2, "Two")] {
                let id = format!("{own}-{number}");
                assert_eq!(hits(&mut t.w, &id), [title], "{way}, {id}");
            }
            assert_eq!(hits(&mut t.w, "APP-2").len(), usize::from(!taken), "{way}");
            let refused = apply(&mut t.w, id_field(&other, own)).unwrap_err();
            assert!(matches!(refused, Error::Refused(_)), "{way}: {refused:?}");
        }
    }
}

#[test]
fn numbers_start_over_only_when_the_field_was_undone() {
    let mut t = requests(&["One", "Two"]);
    let field = give_ids(&mut t.w, &t.table, "APP");
    let gone = Mutation::RemoveField {
        block: t.table.clone(),
        field,
    };
    apply(&mut t.w, gone).unwrap();
    let second = t.w.rows(&t.table, &all()).unwrap().rows[1].id.clone();
    let moved = Mutation::MoveRow {
        block: t.table.clone(),
        row: second,
        place: Place::First,
        group: None,
        from: None,
        sub: None,
    };
    apply(&mut t.w, moved.clone()).unwrap();
    give_ids(&mut t.w, &t.table, "APP");
    assert_eq!(listed(&mut t.w, &t.table), ["APP-2", "APP-1"]);

    let mut t = requests(&["One", "Two", "Three"]);
    let rows = t.w.rows(&t.table, &all()).unwrap().rows;
    let removed = Mutation::RemoveRow {
        block: t.table.clone(),
        row: rows[0].id.clone(),
    };
    give_ids(&mut t.w, &t.table, "APP");
    t.w.undo(&owner()).unwrap().unwrap();
    apply(&mut t.w, removed).unwrap();
    let removed = entries(&mut t.w)[0].actions.clone();
    give_ids(&mut t.w, &t.table, "APP");
    assert_eq!(listed(&mut t.w, &t.table), ["APP-1", "APP-2"]);
    t.w.revert(&owner(), &removed).unwrap();
    assert_eq!(listed(&mut t.w, &t.table), ["APP-3", "APP-1", "APP-2"]);
}

#[test]
fn a_row_another_device_added_gets_its_number_with_the_next_change_of_the_table() {
    let t = requests(&["One"]);
    let store = t.w.into_store();
    let mut desk = Workspace::open(store.clone()).unwrap();
    let mut laptop = Workspace::open(store).unwrap();
    give_ids(&mut desk, &t.table, "APP");
    add(&mut laptop, &t.table, &t.name, "Unnumbered");
    let mut w = merged(desk, laptop, &[&t.table]);
    let one = w.rows(&t.table, &all()).unwrap().rows[0].id.clone();
    let edited = Mutation::SetCell {
        block: t.table.clone(),
        row: one,
        field: t.name.clone(),
        value: Cell::Text("Edited".into()),
    };
    apply(&mut w, edited).unwrap();
    assert_eq!(listed(&mut w, &t.table), ["APP-1", "APP-2"]);
    w.undo(&owner()).unwrap().unwrap();
    assert_eq!(listed(&mut w, &t.table), ["APP-1", "APP-2"]);
}

#[test]
fn an_id_narrows_a_group_under_any_way_to_write_it() {
    let mut t = requests(&["a", "b"]);
    let field = give_ids(&mut t.w, &t.table, "REQ");
    set_prefix(&mut t.w, &t.table, &field, "APP");
    let mut within = |matches: Match| {
        let query = liquid_core::RowQuery {
            within: vec![Filter {
                field: field.clone(),
                matches,
            }],
            ..all()
        };
        let rows = t.w.rows(&t.table, &query).unwrap().rows;
        rows.iter()
            .map(|row| row.cell(&t.name).cloned().unwrap())
            .collect::<Vec<_>>()
    };
    assert_eq!(within(Match::Is(typed("req 2"))), [typed("b")]);
    assert_eq!(within(Match::IsNot(typed("APP-2"))), [typed("a")]);
    assert_eq!(within(Match::Contains("REQ-2".into())), [typed("b")]);
}

#[test]
fn every_row_an_id_can_mean_in_one_table_is_found() {
    let mut t = requests(&["row"; 23]);
    let rows = t.w.rows(&t.table, &all()).unwrap().rows;
    let field = give_ids(&mut t.w, &t.table, "T");
    set_prefix(&mut t.w, &t.table, &field, "T2");
    let meant: HashSet<RowId> = [&rows[2], &rows[22]].map(|row| row.id.clone()).into();
    let found = t.w.rows_with_id("T23").unwrap();
    assert_eq!(found.len(), 2);
    let found: HashSet<RowId> = found.into_iter().map(|(_, row)| row).collect();
    assert_eq!(found, meant);
    assert_eq!(numbers_where(&mut t.w, &t.table, None, "T23"), [3, 23]);
    assert_eq!(numbers_where(&mut t.w, &t.table, None, "T-23"), [23]);
}

#[test]
fn a_table_with_two_id_fields_is_searched_by_both() {
    let t = requests(&["One", "Two"]);
    let store = t.w.into_store();
    let mut desk = Workspace::open(store.clone()).unwrap();
    let mut laptop = Workspace::open(store).unwrap();
    give_ids(&mut desk, &t.table, "APP");
    let theirs = give_ids(&mut laptop, &t.table, "REQ");
    set_prefix(&mut laptop, &t.table, &theirs, "BUG");
    let mut w = merged(desk, laptop, &[&t.table]);
    for id in ["app 2", "bug 2", "req 2"] {
        assert_eq!(numbers_where(&mut w, &t.table, None, id), [2], "{id}");
        assert_eq!(hits(&mut w, id), ["Two"], "{id}");
    }
}

#[test]
fn an_oversized_setup_is_refused_before_its_ids_are_read() {
    let mut t = requests(&["a"]);
    let field = give_ids(&mut t.w, &t.table, "APP");
    let condition = Filter {
        field,
        matches: Match::Is(typed("LAW-1")),
    };
    let setup = AutomationSetup {
        name: "Many".into(),
        trigger: Some(Trigger::RowAdded(t.table.clone())),
        conditions: vec![condition; MAX_CONDITIONS + 1],
        steps: Vec::new(),
        outside: false,
    };
    let refused = apply(
        &mut t.w,
        Mutation::CreateAutomation {
            setup: Box::new(setup),
        },
    );
    assert_eq!(refused.unwrap_err(), Error::TooMany);
}

struct Dice(u64);

impl Dice {
    fn below(&mut self, end: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % end as u64) as usize
    }
}

#[derive(Clone, Default)]
struct Given {
    names: HashMap<u64, HashSet<RowId>>,
    first: Option<u64>,
    begun: u32,
    elsewhere: HashSet<(u64, RowId)>,
}

impl Given {
    fn highest(&self) -> u64 {
        self.names.keys().max().copied().unwrap_or_default()
    }
}

#[derive(Clone)]
struct Model {
    page: PageId,
    tables: Vec<(BlockId, FieldId)>,
    given: HashMap<BlockId, Given>,
    apart: bool,
    alike: HashSet<String>,
}

impl Model {
    fn step(&mut self, w: &mut Workspace, dice: &mut Dice) -> (String, Option<BlockId>) {
        let (table, name) = self.tables[dice.below(self.tables.len())].clone();
        let Some(database) = w.database(&table).unwrap() else {
            return (format!("bring back {:?}", w.redo(&owner()).err()), None);
        };
        let rows = w.rows(&table, &all()).unwrap().rows;
        let fields = database.fields;
        let id = fields.iter().find(|field| field.kind == FieldKind::Id);
        let row = |dice: &mut Dice| {
            rows.get(dice.below(rows.len().max(1)))
                .map(|r| r.id.clone())
        };
        let block = table.clone();
        let made = match dice.below(14) {
            0..=2 => Some(id_field(&table, ["APP", "BUG"][dice.below(2)])),
            3 | 4 => Some(Mutation::AddRow {
                block,
                place: Place::First,
                cells: vec![(name, Cell::Text("row".into()))],
            }),
            5 => row(dice).map(|row| Mutation::MoveRow {
                block,
                row,
                place: Place::First,
                group: None,
                from: None,
                sub: None,
            }),
            6 => row(dice).map(|row| Mutation::RemoveRow { block, row }),
            7 => id.map(|field| Mutation::RemoveField {
                block,
                field: field.id.clone(),
            }),
            8 => id.map(|field| Mutation::SetPrefix {
                block,
                field: field.id.clone(),
                prefix: ["APP", "BUG"][dice.below(2)].into(),
            }),
            9 | 10 => return (format!("undo {:?}", w.undo(&owner()).err()), None),
            11 => return (format!("redo {:?}", w.redo(&owner()).err()), None),
            way => {
                let known = entries(w);
                let entry = &known[dice.below(known.len().min(12))];
                let at = known.iter().position(|known| known == entry);
                let done = if way == 12 {
                    w.revert(&owner(), &entry.actions).err()
                } else {
                    w.restore(&owner(), &self.page, &entry.actions[0]).err()
                };
                let way = if way == 12 { "revert" } else { "restore" };
                return (format!("{way} {at:?} {done:?}"), None);
            }
        };
        let Some(made) = made else {
            return ("nothing".into(), None);
        };
        let adds = matches!(made, Mutation::AddIdField { .. });
        let said = format!("{made:?}");
        let done = apply(w, made);
        let began = (adds && done.is_ok()).then_some(table);
        (format!("{said} {:?}", done.err()), began)
    }

    fn check(&mut self, w: &mut Workspace, began: Option<&BlockId>, trace: &str) {
        let mut live: HashMap<String, HashSet<BlockId>> = HashMap::new();
        for (table, _) in &self.tables {
            let Some(database) = w.database(table).unwrap() else {
                continue;
            };
            let ids: Vec<_> = database
                .fields
                .into_iter()
                .filter(|field| field.kind == FieldKind::Id)
                .collect();
            let given = self.given.entry(table.clone()).or_default();
            let mut numbers = Vec::new();
            for row in w.rows(table, &all()).unwrap().rows {
                for field in &ids {
                    let Some(Cell::Id(id)) = row.cell(&field.id) else {
                        panic!("no ID: {trace}")
                    };
                    let number = id.number.unwrap_or_else(|| panic!("no number: {trace}"));
                    let named = w.rows_with_id(&id.to_string()).unwrap();
                    let own = (table.clone(), row.id.clone());
                    assert!(named.contains(&own), "{id} is not claimed: {trace}");
                    assert!(self.apart || named.len() == 1, "{id} is shared: {trace}");
                    numbers.push((number, row.id.clone()));
                }
            }
            for field in &ids {
                let holders = live.entry(field.prefix.clone()).or_default();
                holders.insert(table.clone());
            }
            let other = |given: &Given, named: &(u64, RowId)| {
                let names = given.names.get(&named.0);
                names.is_some_and(|names| !names.contains(&named.1))
                    && !given.elsewhere.contains(named)
            };
            let unused = given.first.is_none_or(|first| first == given.highest());
            if began == Some(table) && unused {
                given.names.clear();
                given.begun += 1;
                given.first = numbers.iter().map(|(number, _)| *number).max().or(Some(0));
            }
            for named in numbers {
                assert!(!other(given, &named), "{named:?} named another: {trace}");
                given.names.entry(named.0).or_default().insert(named.1);
            }
        }
        let alike: HashSet<String> = live
            .into_iter()
            .filter(|(_, tables)| tables.len() > 1)
            .map(|(prefix, _)| prefix)
            .collect();
        assert!(alike.is_subset(&self.alike), "{alike:?} twice: {trace}");
        self.alike = alike;
    }

    fn meet(&mut self, w: &mut Workspace, away: Self) {
        self.apart = true;
        let held = |w: &mut Workspace, table: &BlockId| -> HashSet<String> {
            let fields = w.database(table).unwrap().map(|known| known.fields);
            let ids = fields
                .into_iter()
                .flatten()
                .filter(|field| field.kind == FieldKind::Id);
            ids.map(|field| field.prefix).collect()
        };
        let [one, two] = [0, 1].map(|at| held(w, &self.tables[at].0));
        self.alike = one.intersection(&two).cloned().collect();
        for (table, mut theirs) in away.given {
            let mut ours = self.given.remove(&table).unwrap_or_default();
            if ours.begun < theirs.begun {
                std::mem::swap(&mut ours, &mut theirs);
            }
            if ours.begun > theirs.begun {
                for (number, rows) in theirs.names {
                    ours.elsewhere
                        .extend(rows.into_iter().map(|row| (number, row)));
                }
            } else {
                if ours.first != theirs.first {
                    ours.first = Some(u64::MAX);
                }
                for (number, rows) in theirs.names {
                    ours.names.entry(number).or_default().extend(rows);
                }
            }
            let live = w.database(&table).unwrap().is_some();
            let rows = live.then(|| w.rows(&table, &all()).unwrap().rows);
            for row in rows.into_iter().flatten() {
                for (_, cell) in row.cells {
                    if let Cell::Id(id) = cell {
                        let names = ours.names.entry(id.number.unwrap()).or_default();
                        names.insert(row.id.clone());
                    }
                }
            }
            self.given.insert(table, ours);
        }
    }

    fn run(&mut self, w: &mut Workspace, dice: &mut Dice, steps: usize, trace: &mut String) {
        for _ in 0..steps {
            let (said, began) = self.step(w, dice);
            trace.push('\n');
            trace.push_str(&said);
            for (table, _) in &self.tables {
                let live = w.database(table).unwrap().is_some();
                let shown = live.then(|| listed(w, table).join(","));
                trace.push_str(&format!(" {}", shown.as_deref().unwrap_or("gone")));
            }
            self.check(w, began.as_ref(), trace);
        }
    }
}

#[test]
fn a_live_id_field_is_whole_after_any_change_and_no_number_names_two_rows() {
    for seed in (1..=30_u64).chain([104]) {
        let mut dice = Dice(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15));
        let mut t = requests(&["One", "Two"]);
        let (other, _) = table(&mut t.w, &t.page, "Bugs");
        let name = t.w.database(&other).unwrap().unwrap().fields[0].id.clone();
        add(&mut t.w, &other, &name, "Another");
        let mut model = Model {
            page: t.page,
            tables: vec![(t.table, t.name), (other, name)],
            given: HashMap::new(),
            apart: false,
            alike: HashSet::new(),
        };
        let mut trace = format!("seed {seed}");
        model.run(&mut t.w, &mut dice, 20, &mut trace);

        let store = t.w.into_store();
        let mut desk = Workspace::open(store.clone()).unwrap();
        let mut laptop = Workspace::open(store).unwrap();
        let mut away = model.clone();
        model.run(&mut desk, &mut dice, 6, &mut trace);
        trace.push_str("\non the laptop");
        away.run(&mut laptop, &mut dice, 6, &mut trace);
        trace.push_str("\nboth");
        let tables: Vec<_> = model.tables.iter().map(|(table, _)| table).collect();
        let mut both = merged(desk, laptop, &tables);
        for (table, name) in &model.tables {
            if both.database(table).unwrap().is_some() {
                add(&mut both, table, name, "After");
            }
        }
        model.meet(&mut both, away);
        model.run(&mut both, &mut dice, 12, &mut trace);
    }
}
