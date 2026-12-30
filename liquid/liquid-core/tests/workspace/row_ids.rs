use liquid_core::RowQuery;
use std::collections::{HashMap, HashSet};

use liquid_core::{
    ActionId, AutomationSetup, AutomationStep, BlockId, Cell, CellInput, Created, Document, Error,
    FieldId, FieldKind, Filter, Found, MAX_CONDITIONS, Match, MemoryStore, Mutation, Origin,
    PageId, Place, Purge, Request, RowId, Step, Store, Template, Trigger, Write,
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
    let mut by_old = all();
    by_old.search = Some("req 1".into());
    assert_eq!(t.w.rows(&t.table, &by_old).unwrap().count, 1);
    let ending = t.w.id_at_end("x-app-1").unwrap().map(|(id, _)| id);
    assert_eq!(ending, None);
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

    let mut t = requests(&["row"; 23]);
    let field = give_ids(&mut t.w, &t.table, "T");
    set_prefix(&mut t.w, &t.table, &field, "T2");
    assert_eq!(t.w.rows_with_id("T23").unwrap().len(), 2);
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

    let area = t.w.areas().unwrap()[0].id.clone();
    let keyed = table_in_area(&mut t.w, &area, "Keys");
    let name = t.w.database(&keyed).unwrap().unwrap().fields[0].id.clone();
    for key in ["V25", "V212", "V2-9007199254740991"] {
        add(&mut t.w, &keyed, &name, key);
    }
    apply(&mut t.w, keys(&keyed, "V2", &name)).unwrap();
    let kept = ["V2-5", "V2-12", "V2-9007199254740991"];
    assert_eq!(listed(&mut t.w, &keyed), kept);
    let more = apply(
        &mut t.w,
        Mutation::AddRow {
            block: keyed,
            place: Place::Last,
            cells: Vec::new(),
        },
    );
    assert!(matches!(more, Err(Error::Refused(_))), "{more:?}");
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

fn typed(id: &str) -> Cell {
    Cell::Text(id.into())
}

#[test]
fn a_filter_by_id_is_kept_as_its_number_and_refused_when_it_is_no_id() {
    let mut t = requests(&["a", "b"]);
    let field = give_ids(&mut t.w, &t.table, "REQ");
    set_prefix(&mut t.w, &t.table, &field, "APP");
    let asks = |matches: Match| {
        vec![Filter {
            field: field.clone(),
            matches,
        }]
    };
    for (filters, within) in [
        (asks(Match::Contains("req-2".into())), Vec::new()),
        (Vec::new(), asks(Match::Is(typed("req 2")))),
    ] {
        let query = RowQuery {
            filters,
            within,
            ..all()
        };
        assert_eq!(t.w.rows(&t.table, &query).unwrap().count, 1);
    }
    let view = t.w.views(&t.page, 0, usize::MAX).unwrap().remove(0);
    let filtered = |matches: Match| Mutation::SetTab {
        page: t.page.clone(),
        view: view.id.clone(),
        tab: view.tabs[0].id.clone(),
        change: tab_change(|it| {
            it.filters = Some(vec![Filter {
                field: field.clone(),
                matches,
            }])
        }),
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
    let mut t = requests(&["APP-12"]);
    apply(&mut t.w, keys(&t.table, "APP", &t.name)).unwrap();
    t.w.undo(&owner()).unwrap().unwrap();
    add(&mut t.w, &t.table, &t.name, "Second");
    let field = give_ids(&mut t.w, &t.table, "APP");
    assert_eq!(listed(&mut t.w, &t.table), ["APP-1", "APP-2"]);

    let gone = Mutation::RemoveField {
        block: t.table.clone(),
        field,
    };
    apply(&mut t.w, gone).unwrap();
    assert_eq!(
        apply(&mut t.w, keys(&t.table, "APP", &t.name)).unwrap_err(),
        Error::Refused("The rows of this Table keep the numbers they have.".into())
    );
    let second = t.w.rows(&t.table, &all()).unwrap().rows[1].id.clone();
    let moved = Mutation::MoveRow {
        block: t.table.clone(),
        row: second,
        place: Place::First,
        group: None,
        from: None,
        sub: None,
    };
    apply(&mut t.w, moved).unwrap();
    give_ids(&mut t.w, &t.table, "APP");
    assert_eq!(listed(&mut t.w, &t.table), ["APP-2", "APP-1"]);
}

#[test]
fn what_another_device_did_unaware_of_the_field_is_numbered_in_order_and_kept() {
    let t = requests(&["One"]);
    let (mut desk, mut laptop) = two_devices(t.w);
    give_ids(&mut desk, &t.table, "APP");
    add(&mut laptop, &t.table, &t.name, "Unnumbered");
    let mut w = merged(desk, laptop, &[&t.table]);
    add(&mut w, &t.table, &t.name, "Next");
    assert_eq!(listed(&mut w, &t.table), ["APP-1", "APP-2", "APP-3"]);

    let t = requests(&["One", "Two"]);
    let (mut desk, mut laptop) = two_devices(t.w);
    give_ids(&mut desk, &t.table, "APP");
    give_ids(&mut laptop, &t.table, "BUG");
    let mut w = merged(desk, laptop, &[&t.table]);
    w.undo(&owner()).unwrap().unwrap();
    assert_eq!(listed(&mut w, &t.table), ["BUG-1", "BUG-2"]);
}

#[test]
fn a_prefix_two_devices_took_apart_leads_to_both_rows_and_stays() {
    let mut t = requests(&["One"]);
    let area = t.w.areas().unwrap()[0].id.clone();
    let other = table_in_area(&mut t.w, &area, "Other");
    let name = t.w.database(&other).unwrap().unwrap().fields[0].id.clone();
    add(&mut t.w, &other, &name, "Another one");
    let (mut desk, mut laptop) = two_devices(t.w);
    give_ids(&mut desk, &t.table, "APP");
    give_ids(&mut laptop, &other, "APP");
    let mut w = merged(desk, laptop, &[&t.table, &other]);
    let mut found = hits(&mut w, "APP-1");
    found.sort();
    assert_eq!(found, ["Another one", "One"]);
    for table in [&t.table, &other] {
        row(&mut w, table);
        w.undo(&owner()).unwrap().unwrap();
        assert_eq!(w.database(table).unwrap().unwrap().fields[0].prefix, "APP");
    }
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

fn keys(table: &BlockId, prefix: &str, column: &FieldId) -> Mutation {
    Mutation::AddIdField {
        block: table.clone(),
        place: Place::First,
        name: "ID".into(),
        prefix: prefix.into(),
        numbers: Some(column.clone()),
    }
}

fn two_devices(w: Workspace) -> (Workspace, Workspace) {
    let store = w.into_store();
    let open = |store| Workspace::open(store).unwrap();
    (open(store.clone()), open(store))
}
