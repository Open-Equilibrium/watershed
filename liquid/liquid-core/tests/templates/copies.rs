use super::*;
use liquid_core::Found;

#[test]
fn a_page_from_a_template_has_its_own_tables_and_everything_on_it_points_at_them() {
    let mut b = Board::new();
    let template = b.filled();
    let page = b.from(&template);
    let tickets = b.shown(&page, BlockKind::Database);
    let own = b.shown(&template, BlockKind::Database);
    assert!(tickets != b.tickets && tickets != own && own != b.tickets);

    let epics = b.linked(&tickets).unwrap();
    assert!(epics != b.epics && Some(&epics) != b.linked(&own).as_ref());
    let title = b.title.clone();
    assert_eq!(b.cells(&tickets, &title), [Cell::Text("CSV breaks".into())]);
    let epic = b.epic.clone();
    let first = Cell::Links(vec![b.first_row(&epics)]);
    assert_eq!(b.cells(&tickets, &epic), [first]);
    let view = b.w.views(&page, 0, usize::MAX).unwrap();
    let view = view.iter().find(|view| view.block == tickets).unwrap();
    assert_eq!(
        (view.tabs[0].setup.layout, view.tabs[0].setup.group.clone()),
        (Layout::Board, Some(b.status.clone()))
    );

    common::filled_row(&mut b.w, &tickets, &title, Cell::Text("New".into()));
    let calculation = b.shown(&page, BlockKind::Calculation);
    let lines = b.w.calculation(&page, &calculation).unwrap().unwrap().lines;
    assert_eq!(lines[0].value.to_string(), "2");
    let chart = b.shown(&page, BlockKind::Chart);
    let setup = b.w.chart(&page, &chart).unwrap().unwrap().setup;
    assert_eq!(setup.source, Some(ChartSource::Table(tickets.clone())));
    let rows = b.w.rows(&tickets, &all()).unwrap().rows;
    assert_eq!(rows[0].computed[0].1.to_string(), "2");
    let old = b.tickets.clone();
    assert_eq!(b.cells(&old, &title).len(), 1);
    assert_eq!(b.cells(&own, &title).len(), 1);

    let guide = b.children(&page);
    assert_eq!(guide.len(), 1);
    assert_eq!(guide[0].1, "How we triage");
    let text = b.shown(&page, BlockKind::Section);
    let paragraph = b.w.section(&page, &text).unwrap().unwrap().remove(0);
    let links: Vec<_> = paragraph.runs.iter().flat_map(|run| &run.marks).collect();
    assert!(links.contains(&&TextMark::Link(format!("{PAGE_LINK}{}", guide[0].0))));
    assert!(paragraph.text().ends_with('2'), "{}", paragraph.text());
}

#[test]
fn a_page_from_a_template_is_one_action_and_one_undo() {
    let mut b = Board::new();
    let template = b.filled();
    let before = (
        b.w.pages(&b.area).unwrap(),
        b.w.tables().unwrap(),
        b.w.search("exports", Found::Row, 10).unwrap(),
    );
    let made = b.make(&template);
    let tables = b.w.tables().unwrap();
    let names: Vec<_> = tables.iter().map(|table| table.name.as_str()).collect();
    assert_eq!(names, ["Epics", "Tickets", "Tickets 2", "Epics 2"]);
    assert_eq!(b.w.search("exports", Found::Row, 10).unwrap().len(), 4);
    b.w.revert(&owner(), &[made.action]).unwrap();
    let after = (
        b.w.pages(&b.area).unwrap(),
        b.w.tables().unwrap(),
        b.w.search("exports", Found::Row, 10).unwrap(),
    );
    assert_eq!(after, before);
}

#[test]
fn copied_child_table_stays_under_its_page() {
    let mut b = Board::new();
    let template = b.save();
    let child = b.children(&template)[0].0.clone();
    table(&mut b.w, &child, "Steps");
    let made = b.from(&template);
    let copy = b.children(&made)[0].0.clone();
    let steps = b.shown(&copy, BlockKind::Database);
    apply(&mut b.w, DeletePage { page: copy }).unwrap();
    assert!(b.w.database(&steps).unwrap().is_none());
}
