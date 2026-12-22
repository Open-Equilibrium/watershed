use std::slice::from_ref;

use liquid_core::{
    Cell, ChartSource, ChartValue, Created, FieldId, FieldKind, Mutation, PageId, SectionEdit, Used,
};

use crate::common::*;

fn shown(w: &mut Workspace, table: &liquid_core::BlockId) -> Vec<Vec<(FieldId, Cell)>> {
    let rows = w.rows(table, &all()).unwrap().rows;
    rows.into_iter().map(|row| row.cells).collect()
}

#[test]
fn undo_goes_back_through_every_change_of_one_cell() {
    let (mut w, area, _) = private_page("Trip");
    let costs = table_in_area(&mut w, &area, "Costs");
    let name = w.database(&costs).unwrap().unwrap().fields[0].id.clone();
    let hotel = row(&mut w, &costs);
    let texts = ["Hotel", "Hostel", "Tent"].map(|text| Cell::Text(text.into()));
    for text in &texts {
        set_cell(&mut w, &costs, &hotel, &name, text.clone());
    }
    for text in [&texts[1], &texts[0]] {
        w.undo(&owner()).unwrap().unwrap();
        assert_eq!(shown(&mut w, &costs), [[(name.clone(), text.clone())]]);
    }
    for text in &texts[1..] {
        w.redo(&owner()).unwrap().unwrap();
        assert_eq!(shown(&mut w, &costs), [[(name.clone(), text.clone())]]);
    }
}

#[test]
fn redo_brings_back_what_was_written_into_a_block_made_again() {
    let (mut w, _, trip) = private_page("Trip");
    let (note, _) = section(&mut w, &trip, None, "Pack");
    apply(&mut w, splice(&trip, &note, 5, 0, " shirts")).unwrap();
    for _ in 0..2 {
        for _ in 0..2 {
            w.undo(&owner()).unwrap().unwrap();
        }
        assert!(texts(&mut w, &trip).is_empty());
        for _ in 0..2 {
            w.redo(&owner()).unwrap().unwrap();
        }
        assert_eq!(texts(&mut w, &trip), [["Pack shirts"]]);
    }
}

#[test]
fn undoing_a_revert_brings_back_what_was_added_later() {
    let (mut w, area, _) = private_page("Trip");
    let costs = table_in_area(&mut w, &area, "Costs");
    let name = w.database(&costs).unwrap().unwrap().fields[0].id.clone();
    let add = Mutation::AddRow {
        block: costs.clone(),
        place: liquid_core::Place::Last,
        cells: Vec::new(),
    };
    let added = apply(&mut w, add).unwrap();
    let Some(liquid_core::Created::Row(hotel)) = added.created else {
        panic!("a row")
    };
    let text = Cell::Text("Hotel".into());
    set_cell(&mut w, &costs, &hotel, &name, text.clone());
    w.revert(&owner(), from_ref(&added.action)).unwrap();
    assert!(shown(&mut w, &costs).is_empty());
    w.undo(&owner()).unwrap().unwrap();
    assert_eq!(shown(&mut w, &costs), [[(name, text)]]);
}

#[test]
fn undo_takes_out_words_that_an_earlier_undo_had_brought_back() {
    let (mut w, _, trip) = private_page("Trip");
    let (note, _) = section(&mut w, &trip, None, "Pack");
    let rename = |title: &str| Mutation::RenamePage {
        page: trip.clone(),
        title: title.into(),
    };
    apply(&mut w, splice(&trip, &note, 5, 0, " shirts")).unwrap();
    apply(&mut w, rename("Holiday")).unwrap();
    apply(&mut w, splice(&trip, &note, 5, 7, "")).unwrap();
    for _ in 0..2 {
        w.undo(&owner()).unwrap().unwrap();
        assert_eq!(texts(&mut w, &trip), [["Pack shirts"]]);
        for _ in 0..2 {
            w.undo(&owner()).unwrap().unwrap();
        }
        assert_eq!(texts(&mut w, &trip), [["Pack"]]);
        for _ in 0..3 {
            w.redo(&owner()).unwrap().unwrap();
        }
        assert_eq!(texts(&mut w, &trip), [["Pack"]]);
    }
}

fn views_on(w: &mut Workspace, page: &PageId) -> usize {
    w.views(page, 0, usize::MAX).unwrap().len()
}

#[test]
fn undoing_a_creation_takes_what_was_added_to_it_and_redo_brings_all_back() {
    let (mut w, area, trip) = private_page("Trip");
    let create = |parent: Option<&PageId>, title: &str| Mutation::CreatePage {
        id: None,
        area: area.clone(),
        parent: parent.cloned(),
        title: title.into(),
    };
    let made = apply(&mut w, create(None, "Packing")).unwrap();
    let Some(Created::Page(packing)) = made.created else {
        panic!("a Page")
    };
    let table = Mutation::CreateTable {
        id: None,
        area: area.clone(),
        name: "Costs".into(),
    };
    let listed = apply(&mut w, table).unwrap();
    let Some(Created::Table(costs)) = listed.created else {
        panic!("a Table")
    };
    apply(&mut w, create(Some(&packing), "Shoes")).unwrap();
    row(&mut w, &costs);
    let show = Mutation::AddTableView {
        page: trip.clone(),
        after: None,
        table: costs.clone(),
        title: String::new(),
        tabs: Vec::new(),
    };
    apply(&mut w, show).unwrap();

    w.revert(&owner(), from_ref(&made.action)).unwrap();
    assert_eq!(w.pages(&area).unwrap().len(), 1);
    w.revert(&owner(), from_ref(&listed.action)).unwrap();
    assert!(w.tables().unwrap().is_empty());
    assert_eq!(views_on(&mut w, &trip), 0);

    for _ in 0..2 {
        w.undo(&owner()).unwrap().unwrap();
    }
    assert_eq!(w.pages(&area).unwrap().len(), 3);
    assert_eq!(w.rows(&costs, &all()).unwrap().rows.len(), 1);
    assert_eq!(views_on(&mut w, &trip), 1);
    assert_eq!(w.table_views(&costs).unwrap().len(), 1);
}

#[test]
fn undoing_the_first_source_of_an_area_keeps_the_second() {
    let (mut w, area, _) = private_page("Trip");
    let folder = Folder::new("first-source");
    let mut add = |name: &str| {
        let path = folder.0.join(name);
        std::fs::write(&path, "City,Cost\nLisbon,900\n").unwrap();
        let path = path.to_str().unwrap();
        w.add_source(&owner(), &area, None, path).unwrap().action
    };
    let first = add("costs.csv");
    add("cities.csv");
    w.revert(&owner(), &[first]).unwrap();
    let names = |w: &mut Workspace| -> Vec<String> {
        let sources = w.sources(&area).unwrap().into_iter();
        sources.map(|source| source.name).collect()
    };
    assert_eq!(names(&mut w), ["cities.csv"]);
    w.undo(&owner()).unwrap().unwrap();
    assert_eq!(names(&mut w).len(), 2);
}

#[test]
fn undo_passes_over_what_left_nothing_behind() {
    let (mut w, _, trip) = private_page("Trip");
    let (note, _) = section(&mut w, &trip, None, "Pack");
    apply(&mut w, splice(&trip, &note, 5, 0, "!")).unwrap();
    apply(&mut w, splice(&trip, &note, 5, 1, "")).unwrap();
    w.undo(&owner()).unwrap().unwrap();
    assert!(texts(&mut w, &trip).is_empty());
    w.redo(&owner()).unwrap().unwrap();
    assert_eq!(texts(&mut w, &trip), [["Pack"]]);
}

#[test]
fn restoring_a_page_keeps_who_reads_its_charts() {
    let (mut w, area, trip) = private_page("Trip");
    let costs = table_in_area(&mut w, &area, "Costs");
    let total = chart(
        &mut w,
        &trip,
        ChartSource::Table(costs.clone()),
        ChartValue::Count,
    );
    let version = w.versions(&trip).unwrap()[0].after.clone();
    let sum = field(&mut w, &costs, "Sum", FieldKind::Formula);
    let set = Mutation::SetFieldFormula {
        block: costs.clone(),
        field: sum,
        formula: format!("SUM({{{trip}.{total}}})"),
    };
    apply(&mut w, set).unwrap();
    section(&mut w, &trip, None, "Note");
    let shown = w.preview(&trip, &version).unwrap();
    let drawn = { shown }.chart(&trip, &total).unwrap().unwrap();
    assert_eq!(drawn.source_name.as_deref(), Some("Costs"));
    w.restore(&owner(), &trip, &version).unwrap();
    assert_eq!(texts(&mut w, &trip), [["Chart"]]);
    let read = w.chart(&trip, &total).unwrap().unwrap();
    assert_eq!(read.used_by, [Used::Table(costs)]);
}

#[test]
fn a_value_comes_back_when_restoring_an_earlier_version_is_undone() {
    let (mut w, _, trip) = private_page("Trip");
    let (note, _) = section(&mut w, &trip, None, "Pack");
    let version = w.versions(&trip).unwrap()[0].after.clone();
    let formula = "SUM(1, 2)".to_owned();
    let write = Mutation::EditSection {
        page: trip.clone(),
        block: note.clone(),
        edits: vec![
            SectionEdit::Splice {
                at: 1,
                delete: 0,
                insert: "Costs  ".into(),
            },
            SectionEdit::Value {
                at: 7,
                formula: formula.clone(),
            },
        ],
    };
    apply(&mut w, write).unwrap();
    let written = w.section(&trip, &note).unwrap();
    w.restore(&owner(), &trip, &version).unwrap();
    assert_eq!(texts(&mut w, &trip), [["Pack"]]);
    w.undo(&owner()).unwrap().unwrap();
    assert_eq!(w.section(&trip, &note).unwrap(), written);
}

#[test]
fn undoing_a_late_revert_leaves_what_was_gone_before_it() {
    let (mut w, _, trip) = private_page("Trip");
    let (note, _) = section(&mut w, &trip, None, "Pack");
    let version = w.versions(&trip).unwrap()[0].after.clone();
    let removed = apply(&mut w, splice(&trip, &note, 1, 4, "")).unwrap();
    let typed = apply(&mut w, splice(&trip, &note, 1, 0, "Tent")).unwrap();
    w.restore(&owner(), &trip, &version).unwrap();
    let steps = [typed.action, removed.action];
    let reverted = w.revert(&owner(), &steps).unwrap();
    w.revert(&owner(), &[reverted.action]).unwrap();
    assert_eq!(texts(&mut w, &trip), [["Pack"]]);
}

#[test]
fn the_first_value_goes_while_a_later_one_stays() {
    let (mut w, _, trip) = private_page("Trip");
    let (note, _) = section(&mut w, &trip, None, "Pack");
    let value = |at: usize, formula: &str| Mutation::EditSection {
        page: trip.clone(),
        block: note.clone(),
        edits: vec![SectionEdit::Value {
            at,
            formula: formula.into(),
        }],
    };
    let first = apply(&mut w, value(1, "SUM(1, 2)")).unwrap();
    apply(&mut w, value(6, "SUM(3, 4)")).unwrap();
    w.revert(&owner(), &[first.action]).unwrap();
    assert_eq!(texts(&mut w, &trip), [["Pack7"]]);
}

#[test]
fn undo_passes_over_what_already_is_as_it_was() {
    let (mut w, area, trip) = private_page("Trip");
    let scribe = scribe(&mut w, liquid_core::Template::CanEdit);
    let costs = table_in_area(&mut w, &area, "Costs");
    let name = w.database(&costs).unwrap().unwrap().fields[0].id.clone();
    let hotel = row(&mut w, &costs);
    let (tent, hut) = (Cell::Text("Tent".into()), Cell::Text("Hut".into()));
    section(&mut w, &trip, None, "Pack");
    set_cell(&mut w, &costs, &hotel, &name, tent.clone());
    set_cell(&mut w, &costs, &hotel, &name, hut);
    let request = liquid_core::Request {
        actor: scribe,
        origin: liquid_core::Origin::Cli,
        mutation: Mutation::SetCell {
            block: costs.clone(),
            row: hotel,
            field: name.clone(),
            value: tent.clone(),
        },
    };
    w.apply(request).unwrap();
    assert_eq!(shown(&mut w, &costs), [[(name, tent)]]);
    w.undo(&owner()).unwrap().unwrap();
    assert_eq!(shown(&mut w, &costs), [Vec::new()]);
}

#[test]
fn a_change_whose_redo_lost_its_content_for_good_is_not_offered_for_revert() {
    let (mut w, area, trip) = private_page("Trip");
    let scribe = scribe(&mut w, liquid_core::Template::CanEdit);
    let made = apply(
        &mut w,
        Mutation::CreateTable {
            id: None,
            area,
            name: "Costs".into(),
        },
    )
    .unwrap();
    let Some(Created::Table(costs)) = made.created else {
        panic!("a Table")
    };
    let reverted = w.revert(&owner(), &[made.action]).unwrap().action;
    w.undo(&owner()).unwrap().unwrap();
    let request = liquid_core::Request {
        actor: scribe,
        origin: liquid_core::Origin::Cli,
        mutation: Mutation::AddTableView {
            page: trip.clone(),
            after: None,
            table: costs,
            title: String::new(),
            tabs: Vec::new(),
        },
    };
    w.apply(request).unwrap();
    w.redo(&owner()).unwrap().unwrap();
    w.purge(&owner(), &liquid_core::Purge::Page(trip)).unwrap();
    let listed = super::entries(&mut w).into_iter();
    let mut listed = listed.filter(|entry| entry.actions.contains(&reverted));
    assert!(!listed.next().unwrap().revertable);
    let refused = w.revert(&owner(), &[reverted]);
    assert_eq!(refused, Err(liquid_core::Error::Purged));
}

#[test]
fn a_revert_is_taken_back_after_a_version_already_brought_the_app_back() {
    let (mut w, _, trip) = app_workspace();
    let source = r#"import { app, table, text } from "liquid:app";
const habits = table("Habits", { name: text() });
export default app({ tables: { habits }, queries: {}, actions: {} });"#;
    create_app(&mut w, &trip, source);
    let made = w.history(None, 1).unwrap()[0].id.clone();
    let reverted = w.revert(&owner(), from_ref(&made)).unwrap().action;
    w.restore(&owner(), &trip, &made).unwrap();
    assert_eq!(w.apps().unwrap().len(), 1);
    let again = w.revert(&owner(), &[reverted]);
    assert_eq!(again, Err(liquid_core::Error::NoChange));
    assert_eq!(w.apps().unwrap().len(), 1);
}
