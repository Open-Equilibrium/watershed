use std::slice::from_ref;

use liquid_core::{
    ActionId, AreaId, BlockId, Cell, ChartSource, ChartValue, Created, Document, Error, FieldKind,
    Found, LineSetup, LineStyle, Mutation, Operation, Origin, PageId, Purge, Request, SectionEdit,
    SourceId, Store, Template, Used, ViewId,
};

use super::entries;
use crate::common::*;

fn made_page(w: &mut Workspace, area: &AreaId, parent: &PageId, title: &str) -> PageId {
    let create = Mutation::CreatePage {
        id: None,
        area: area.clone(),
        parent: Some(parent.clone()),
        title: title.into(),
        table: None,
    };
    let Created::Page(page) = created(w, create) else {
        panic!("a Page")
    };
    page
}

fn listed(w: &mut Workspace, folder: &Folder, area: &AreaId, parent: &PageId) -> SourceId {
    let path = folder.0.join("secret.csv");
    std::fs::write(&path, "City,Cost\nLisbon,900\n").unwrap();
    let path = path.to_str().unwrap();
    let added = w.add_source(&owner(), area, Some(parent), path).unwrap();
    let Some(Created::Source(source)) = added.created else {
        panic!("a Source")
    };
    source
}

fn show(w: &mut Workspace, page: &PageId, table: &BlockId) -> ViewId {
    let view = Mutation::AddTableView {
        page: page.clone(),
        after: None,
        table: table.clone(),
        title: String::new(),
        tabs: Vec::new(),
    };
    block(w, view).1
}

fn reading(w: &mut Workspace, page: &PageId, (from, chart): (&PageId, &BlockId)) -> BlockId {
    let (block, line) = calculation(w, page);
    let set = Mutation::SetLine {
        page: page.clone(),
        block: block.clone(),
        line,
        setup: LineSetup {
            label: "Sum".into(),
            formula: format!("{{{from}.{chart}}}"),
            style: LineStyle::Plain,
        },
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
    let drop = Mutation::DeleteTable {
        block: expenses.clone(),
    };
    apply(&mut w, drop).unwrap();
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
fn a_removed_chart_comes_back_once_its_source_was_deleted_for_good() {
    let (mut w, area, trip) = private_page("Trip");
    let folder = Folder::new("copied-chart");
    let source = listed(&mut w, &folder, &area, &trip);
    let plot = chart_block(&mut w, &trip);
    let input = ChartSource::Source(source.clone());
    let read = apply(&mut w, set_chart(&trip, &plot, input, ChartValue::Count)).unwrap();
    let view = w.views(&trip, 0, 10).unwrap()[0].id.clone();
    let scribe = scribe(&mut w, Template::CanEdit);
    let copy = Request {
        actor: scribe,
        origin: Origin::Cli,
        mutation: Mutation::CopyBlock {
            page: trip.clone(),
            after: None,
            source: trip.clone(),
            view: view.clone(),
        },
    };
    let copied = w.apply(copy).unwrap().action;
    let remove = Mutation::RemoveView {
        page: trip.clone(),
        view,
    };
    let removed = apply(&mut w, remove).unwrap().action;
    let remove = Mutation::RemoveSource {
        source: source.clone(),
    };
    apply(&mut w, remove).unwrap();
    w.purge(&owner(), &Purge::Source(source)).unwrap();
    assert_eq!(
        w.revert(&owner(), &[read.action]).unwrap_err(),
        Error::Purged
    );
    let pending = w.to_review().unwrap();
    assert_eq!(pending.len(), 1);
    assert_eq!(pending[0].action, copied);
    w.revert(&owner(), &[removed]).unwrap();
    assert_eq!(texts(&mut w, &trip), [["Chart"], ["Chart"]]);
}

fn used_by(w: &mut Workspace, page: &PageId, chart: &BlockId) -> Vec<Used> {
    w.chart(page, chart).unwrap().unwrap().used_by
}

#[test]
fn a_page_deleted_before_the_versions_of_what_it_read_is_connected_again_when_it_comes_back() {
    let (mut w, area, costs) = private_page("Costs");
    let expenses = table_in_area(&mut w, &area, "Expenses");
    let total = counting(&mut w, &costs, &expenses);
    let report = page(&mut w, &area, "Report");
    let view = show(&mut w, &report, &expenses);
    let sum = reading(&mut w, &report, (&costs, &total));
    let share = field(&mut w, &expenses, "Share", FieldKind::Formula);
    let set = Mutation::SetFieldFormula {
        block: expenses.clone(),
        field: share,
        formula: format!("{{{costs}.{total}}}"),
    };
    apply(&mut w, set).unwrap();
    let report_reads = Used::Block(report.clone(), sum);
    let table_reads = Used::Table(expenses.clone());

    delete(&mut w, &report);
    w.purge(&owner(), &Purge::Table(expenses.clone())).unwrap();
    w.purge(&owner(), &Purge::Page(costs.clone())).unwrap();
    assert_eq!(used_by(&mut w, &costs, &total), *from_ref(&table_reads));
    let mut both = vec![report_reads, table_reads.clone()];
    both.sort();
    for _ in 0..2 {
        w.undo(&owner()).unwrap().unwrap();
        w = Workspace::open(w.into_store()).unwrap();
        assert_eq!(
            w.table_views(&expenses).unwrap(),
            [(report.clone(), view.clone())]
        );
        assert_eq!(used_by(&mut w, &costs, &total), both);
        w.redo(&owner()).unwrap().unwrap();
        w = Workspace::open(w.into_store()).unwrap();
        assert!(w.table_views(&expenses).unwrap().is_empty());
        assert_eq!(used_by(&mut w, &costs, &total), *from_ref(&table_reads));
    }

    let drop = Mutation::DeleteTable {
        block: expenses.clone(),
    };
    let dropped = apply(&mut w, drop).unwrap().action;
    w.purge(&owner(), &Purge::Page(costs.clone())).unwrap();
    w.revert(&owner(), &[dropped]).unwrap();
    assert_eq!(used_by(&mut w, &costs, &total), [table_reads]);
}

#[test]
fn what_only_the_purged_document_held_leaves_no_action_that_can_be_reverted() {
    let (mut w, area, trip) = private_page("Trip");
    let import = Mutation::ImportMarkdown {
        area,
        parent: Some(trip),
        files: vec![liquid_core::MarkdownFile {
            path: "hunter2.md".into(),
            text: "hunter2".into(),
        }],
        images: Vec::new(),
    };
    let applied = apply(&mut w, import).unwrap();
    let Some(Created::Page(page)) = applied.created else {
        panic!("a Page")
    };
    delete(&mut w, &page);
    w.purge(&owner(), &Purge::Page(page.clone())).unwrap();
    let history = w.history(None, 100).unwrap();
    let import = history.iter().find(|a| a.id == applied.action).unwrap();
    assert!(matches!(import.operation, Operation::Purged { .. }));
    let mut store = w.into_store();
    assert_eq!(store.chunks(&Document::Page(page)).unwrap().len(), 0);
}

#[test]
fn a_page_is_deleted_for_good_after_a_source_under_it_was() {
    let (mut w, area, trip) = private_page("Trip");
    let folder = Folder::new("source-first");
    let source = listed(&mut w, &folder, &area, &trip);
    w.undo(&owner()).unwrap().unwrap();
    w.redo(&owner()).unwrap().unwrap();
    let remove = Mutation::RemoveSource {
        source: source.clone(),
    };
    apply(&mut w, remove).unwrap();
    w.purge(&owner(), &Purge::Source(source)).unwrap();
    delete(&mut w, &trip);
    w.purge(&owner(), &Purge::Page(trip.clone())).unwrap();
    w.undo(&owner()).unwrap();
}

#[test]
fn undo_takes_back_a_revert_that_also_refreshed_a_value() {
    let (mut w, area, costs) = private_page("Costs");
    let expenses = table_in_area(&mut w, &area, "Expenses");
    let total = counting(&mut w, &costs, &expenses);
    let report = page(&mut w, &area, "Report");
    inline_value(&mut w, &report, (&costs, &total));
    let value = w.views(&report, 0, 1).unwrap()[0].clone();
    let remove = Mutation::RemoveView {
        page: report.clone(),
        view: value.id,
    };
    let removed = apply(&mut w, remove).unwrap().action;
    let (note, _) = section(&mut w, &report, None, "Note");
    row(&mut w, &expenses);
    w.revert(&owner(), &[removed]).unwrap();
    let both = [vec!["Note".to_string()], vec!["Total 1".to_string()]];
    let mut shown = texts(&mut w, &report);
    shown.sort();
    assert_eq!(shown, both);
    for _ in 0..2 {
        w.undo(&owner()).unwrap().unwrap();
        assert_eq!(texts(&mut w, &report), [["Note"]]);
        w = Workspace::open(w.into_store()).unwrap();
        w.redo(&owner()).unwrap().unwrap();
        let mut shown = texts(&mut w, &report);
        shown.sort();
        assert_eq!(shown, both);
    }
    apply(&mut w, splice(&report, &note, 5, 0, "s")).unwrap();
    w.undo(&owner()).unwrap().unwrap();
}

#[test]
fn a_page_is_still_found_by_its_text_after_its_versions_were_deleted_for_good() {
    let (mut w, _, trip) = private_page("Trip");
    section(&mut w, &trip, None, "Pack shirts");
    w.purge(&owner(), &Purge::Page(trip.clone())).unwrap();
    let hits = w.search("shirts", Found::Text, 5).unwrap();
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].page.as_ref(), Some(&trip));
}

#[test]
fn an_earlier_title_is_gone_from_the_entries_of_a_rename_and_its_undo() {
    let (mut w, _, trip) = private_page("Secret plan");
    let rename = |title: &str| Mutation::RenamePage {
        page: trip.clone(),
        title: title.into(),
    };
    let renamed = apply(&mut w, rename("Open plan")).unwrap().action;
    let undone = w.undo(&owner()).unwrap().unwrap().action;
    let last = apply(&mut w, rename("Trip")).unwrap().action;
    section(&mut w, &trip, None, "Note");
    w.purge(&owner(), &Purge::Page(trip.clone())).unwrap();
    for id in [renamed, undone, last] {
        assert_eq!(w.changes(from_ref(&id)).unwrap(), []);
    }
    let shown = format!("{:?}", entries(&mut w));
    assert!(!shown.contains("Secret plan") && !shown.contains("Open plan"));
}

#[test]
fn an_earlier_title_is_gone_from_the_entries_of_the_page_above() {
    let (mut w, area, _) = private_page("Trip");
    let plan = page(&mut w, &area, "Plan");
    let create = |title: &str| Mutation::CreatePage {
        table: None,
        id: None,
        area: area.clone(),
        parent: Some(plan.clone()),
        title: title.into(),
    };
    let created = apply(&mut w, create("Secret notes")).unwrap().created;
    let Some(Created::Page(notes)) = created else {
        panic!("a Page")
    };
    section(&mut w, &notes, None, "Note");
    let page = plan.clone();
    let deleted = apply(&mut w, Mutation::DeletePage { page }).unwrap().action;
    let back = w.revert(&owner(), from_ref(&deleted)).unwrap().action;
    let rename = Mutation::RenamePage {
        page: notes.clone(),
        title: "Notes".into(),
    };
    apply(&mut w, rename).unwrap();
    w.purge(&owner(), &Purge::Page(notes.clone())).unwrap();
    let gone = apply(&mut w, Mutation::DeletePage { page: notes });
    let kept = w.changes(&[gone.unwrap().action]).unwrap();
    assert_eq!(kept[0].before.as_deref(), Some("Notes"));
    for id in [deleted, back] {
        let shown = format!("{:?}", w.changes(&[id]).unwrap());
        assert!(!shown.contains("Secret notes"), "{shown}");
        assert!(shown.contains("Plan") && shown.contains("Notes"), "{shown}");
    }
}
