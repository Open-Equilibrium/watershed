use std::slice::from_ref;

use liquid_core::{
    ActionId, AreaId, BlockId, Cell, ChartSource, ChartValue, Created, Document, FieldKind,
    Mutation, Operation, PageId, Purge, SectionEdit, SourceId, Store, ViewId,
};

use super::entries;
use crate::common::*;

fn made_page(w: &mut Workspace, area: &AreaId, parent: &PageId, title: &str) -> PageId {
    let create = new_page(area, Some(parent), title);
    id_of!(Page, created(w, create))
}

fn listed(w: &mut Workspace, folder: &Folder, area: &AreaId, parent: &PageId) -> SourceId {
    let path = folder.0.join("secret.csv");
    std::fs::write(&path, "City,Cost\nLisbon,900\n").unwrap();
    let path = path.to_str().unwrap();
    let added = w.add_source(&owner(), area, Some(parent), path).unwrap();
    id_of!(Source, added.created.unwrap())
}

fn show(w: &mut Workspace, page: &PageId, table: &BlockId) -> ViewId {
    let view = show_table(page, table);
    block(w, view).1
}

fn reading(w: &mut Workspace, page: &PageId, (from, chart): (&PageId, &BlockId)) -> BlockId {
    let (block, line) = calculation(w, page);
    let set = Mutation::SetLine {
        page: page.clone(),
        block: block.clone(),
        line,
        setup: plain_line("Sum", &format!("{{{from}.{chart}}}")),
    };
    apply(w, set).unwrap();
    block
}

fn inline_value(w: &mut Workspace, page: &PageId, (from, chart): (&PageId, &BlockId)) {
    let (block, _) = section(w, page, None, "Total ");
    let edit = Mutation::EditSection {
        page: page.clone(),
        block,
        edits: vec![SectionEdit::Value {
            at: 7,
            formula: format!("SUM({{{from}.{chart}}})"),
        }],
    };
    apply(w, edit).unwrap();
}

fn delete(w: &mut Workspace, page: &PageId) -> ActionId {
    apply(w, Mutation::DeletePage { page: page.clone() })
        .unwrap()
        .action
}

fn counting(w: &mut Workspace, page: &PageId, table: &BlockId) -> BlockId {
    chart(
        w,
        page,
        ChartSource::Table(table.clone()),
        ChartValue::Count,
    )
}

#[test]
fn a_waiting_view_returns_with_its_table_beside_a_text_that_reads_a_chart() {
    let (mut w, area, plan) = private_page("Plan");
    let costs = table_in_area(&mut w, &area, "Costs");
    apply(&mut w, show_table(&plan, &costs)).unwrap();
    let total = counting(&mut w, &plan, &costs);
    inline_value(&mut w, &plan, (&plan, &total));
    let version = w.history(None, 1).unwrap()[0].id.clone();
    let gone = delete_table(&mut w, &costs);
    w.restore(&owner(), &plan, &version).unwrap();
    assert_eq!(w.views(&plan, 0, 9).unwrap().len(), 2);
    w.revert(&owner(), &[gone]).unwrap();
    assert_eq!(w.views(&plan, 0, 9).unwrap().len(), 3);
}

#[test]
fn a_version_shows_a_waiting_view_as_restoring_it_would() {
    let (mut w, area, plan) = private_page("Plan");
    let costs = table_in_area(&mut w, &area, "Costs");
    apply(&mut w, show_table(&plan, &costs)).unwrap();
    let shown = w.history(None, 1).unwrap()[0].id.clone();
    let gone = delete_table(&mut w, &costs);
    apply(&mut w, new_section(&plan, "Now")).unwrap();
    let version = w.restore(&owner(), &plan, &shown).unwrap().action;
    w.revert(&owner(), &[gone]).unwrap();
    apply(&mut w, new_section(&plan, "Later")).unwrap();
    let mut then = w.preview(&plan, &version).unwrap();
    assert!(then.database(&costs).unwrap().is_some());
    w.restore(&owner(), &plan, &version).unwrap();
    let views = w.views(&plan, 0, 9).unwrap();
    assert_eq!(then.views(&plan, 0, 9).unwrap(), views);
    assert!(views.iter().any(|view| view.block == costs));
}

fn kept_action(w: &mut Workspace, id: &ActionId) -> String {
    let changes = format!("{:?}", w.changes(from_ref(id)).unwrap());
    let history = w.history(None, 100).unwrap();
    let action = history.iter().find(|action| action.id == *id).unwrap();
    assert!(matches!(
        action.operation,
        Operation::Mutation(Mutation::DeletePage { .. })
    ));
    let entry = entries(w)
        .into_iter()
        .find(|entry| entry.actions.contains(id))
        .unwrap();
    assert!(entry.revertable && !entry.purged);
    format!("{changes} {entry:?} {action:?}")
}

#[test]
fn a_subpage_comes_back_once_all_it_read_or_showed_was_deleted_for_good() {
    let (mut w, area, trip) = private_page("Trip");
    let packing = made_page(&mut w, &area, &trip, "Packing list");
    section(&mut w, &packing, None, "Pack shirts");
    let expenses = table_in_area(&mut w, &area, "Expenses");
    let hotel = row(&mut w, &expenses);
    let name = w.database(&expenses).unwrap().unwrap().fields[0].id.clone();
    set_cell(&mut w, &expenses, &hotel, &name, Cell::Text("Hotel".into()));
    let hotel_page = w.row_page(&expenses, &hotel).unwrap();
    let on_hotel = counting(&mut w, &hotel_page, &expenses);
    let on_trip = counting(&mut w, &trip, &expenses);
    let folder = Folder::new("read-once");
    let source = listed(&mut w, &folder, &area, &packing);
    let plot = chart(
        &mut w,
        &packing,
        ChartSource::Source(source.clone()),
        ChartValue::Count,
    );
    show(&mut w, &packing, &expenses);
    reading(&mut w, &packing, (&trip, &on_trip));
    reading(&mut w, &packing, (&hotel_page, &on_hotel));
    inline_value(&mut w, &trip, (&packing, &plot));

    let deleted = delete(&mut w, &packing);
    apply(&mut w, table_deletion(&expenses)).unwrap();
    w.purge(&owner(), &Purge::Table(expenses.clone())).unwrap();
    delete(&mut w, &trip);
    w.purge(&owner(), &Purge::Page(trip.clone())).unwrap();
    let kept = kept_action(&mut w, &deleted);
    for gone in [
        "secret.csv",
        "Lisbon",
        "Expenses",
        "Hotel",
        "Total",
        source.as_str(),
        trip.as_str(),
        expenses.as_str(),
        hotel_page.as_str(),
    ] {
        assert!(!kept.contains(gone), "{gone} in {kept}");
    }

    w.revert(&owner(), from_ref(&deleted)).unwrap();
    for _ in 0..2 {
        assert_eq!(
            texts(&mut w, &packing),
            [["Calculation"], ["Calculation"], ["Chart"], ["Pack shirts"]]
        );
        let shown = w.chart(&packing, &plot).unwrap().unwrap();
        assert_eq!(
            shown.setup.source,
            Some(ChartSource::Source(source.clone()))
        );
        assert!(w.tables().unwrap().is_empty());
        w = Workspace::open(w.into_store()).unwrap();
    }
}

#[test]
fn what_only_the_purged_document_held_leaves_no_action_that_can_be_reverted() {
    let (mut w, area, trip) = private_page("Trip");
    let import = Mutation::ImportMarkdown {
        roots: Vec::new(),
        area,
        parent: Some(trip),
        files: vec![liquid_core::MarkdownFile {
            path: "hunter2.md".into(),
            text: "hunter2".into(),
        }],
        images: Vec::new(),
    };
    let applied = apply(&mut w, import).unwrap();
    let page = id_of!(Page, applied.created.unwrap());
    delete(&mut w, &page);
    w.purge(&owner(), &Purge::Page(page.clone())).unwrap();
    let history = w.history(None, 100).unwrap();
    let import = history.iter().find(|a| a.id == applied.action).unwrap();
    assert!(matches!(import.operation, Operation::Purged { .. }));
    let mut store = w.into_store();
    assert_eq!(store.chunks(&Document::Page(page)).unwrap().len(), 0);
}

#[test]
fn what_comes_back_reads_a_chart_again() {
    let (mut w, area, costs) = private_page("Costs");
    let expenses = table_in_area(&mut w, &area, "Expenses");
    let total = counting(&mut w, &costs, &expenses);
    let report = page(&mut w, &area, "Report");
    reading(&mut w, &report, (&costs, &total));
    let share = field(&mut w, &expenses, "Share", FieldKind::Formula);
    set_formula(&mut w, &expenses, &share, &format!("{{{costs}.{total}}}"));
    let used = |w: &mut Workspace| w.chart(&costs, &total).unwrap().unwrap().used_by;
    let both = used(&mut w);
    assert_eq!(both.len(), 2);

    delete_table(&mut w, &expenses);
    w.undo(&owner()).unwrap().unwrap();
    assert_eq!(used(&mut w), both);
    delete_page(&mut w, &report);
    w.undo(&owner()).unwrap().unwrap();
    assert_eq!(used(&mut w), both);
}

#[test]
fn a_change_list_names_a_child_page_by_its_title_of_now() {
    let (mut w, area, plan) = private_page("Plan");
    let create = Mutation::CreatePage {
        table: None,
        id: None,
        area,
        parent: Some(plan.clone()),
        title: "Secret notes".into(),
    };
    let Created::Page(notes) = created(&mut w, create) else {
        panic!("a Page")
    };
    let deleted = delete_page(&mut w, &plan);
    let back = w.revert(&owner(), from_ref(&deleted)).unwrap().action;
    let rename = Mutation::RenamePage {
        page: notes,
        title: "Notes".into(),
    };
    apply(&mut w, rename).unwrap();
    for id in [deleted, back] {
        let shown = format!("{:?}", w.changes(&[id]).unwrap());
        assert!(shown.contains("Plan") && shown.contains("Notes"), "{shown}");
    }
}

#[test]
fn purging_a_page_removes_the_text_of_subpages_deleted_with_it() {
    let (mut w, area, trip) = private_page("Trip");
    let child = made_page(&mut w, &area, &trip, "Packing");
    let nested = made_page(&mut w, &area, &child, "Carry-on");
    section(&mut w, &nested, None, "Bring the map");
    delete(&mut w, &trip);
    w.purge(&owner(), &Purge::Page(trip)).unwrap();
    let mut store = w.into_store();
    for page in [nested, child] {
        assert!(store.chunks(&Document::Page(page)).unwrap().is_empty());
    }
}
