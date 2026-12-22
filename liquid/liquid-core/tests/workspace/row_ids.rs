use liquid_core::{
    AutomationSetup, BlockId, Cell, CellInput, Created, Document, Error, FieldId, FieldKind,
    Filter, Found, Match, MemoryStore, Mutation, Origin, PageId, Place, Purge, Request, RowId,
    Sort, Step, Store, Template, Trigger, Write,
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

fn id_field(table: &BlockId, prefix: &str) -> Mutation {
    Mutation::AddIdField {
        block: table.clone(),
        place: Place::First,
        name: "ID".into(),
        prefix: prefix.into(),
        numbers: None,
    }
}

fn give_ids(w: &mut Workspace, table: &BlockId, prefix: &str) -> FieldId {
    let Created::Field(field) = created(w, id_field(table, prefix)) else {
        panic!("a field")
    };
    field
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
            steps: vec![Step::AddRow {
                table: log.clone(),
                cells: vec![(note.clone(), CellInput::Trigger(from.clone()))],
            }],
        }),
    };
    let refused = Mutation::CreateAutomation {
        setup: Box::new(AutomationSetup {
            name: "Type into IDs".into(),
            trigger: Some(Trigger::RowAdded(t.table.clone())),
            conditions: Vec::new(),
            steps: vec![Step::AddRow {
                table: log.clone(),
                cells: vec![(field, CellInput::Value(Cell::Text("LOG-9".into())))],
            }],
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
    assert_eq!(read(w, vec![], false, "app-1"), [1, 10, 11, 12]);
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
