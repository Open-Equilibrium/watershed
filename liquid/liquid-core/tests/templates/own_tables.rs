use super::*;
use liquid_core::{Found, Place};

impl Board {
    fn delete(&mut self, page: &PageId) -> Applied {
        apply(&mut self.w, DeletePage { page: page.clone() }).unwrap()
    }
}

#[test]
fn the_tables_of_a_template_are_nowhere_but_in_it() {
    let mut b = Board::new();
    let before = b.w.tables().unwrap();
    let template = b.save(b.whole());
    assert_eq!(b.w.tables().unwrap(), before);
    assert_eq!(b.w.search("csv", Found::Row, 10).unwrap().len(), 1);
    assert_eq!(b.w.search("tickets", Found::Table, 10).unwrap().len(), 1);

    let own = b.shown(&template, BlockKind::Database);
    let title = b.title.clone();
    let row = common::row(&mut b.w, &own);
    set_cell(&mut b.w, &own, &row, &title, Cell::Text("Quartz".into()));
    let rename = RenameDatabase {
        block: own.clone(),
        name: "Zebra".into(),
    };
    apply(&mut b.w, rename).unwrap();
    assert!(b.w.search("quartz", Found::Row, 10).unwrap().is_empty());
    assert!(b.w.search("zebra", Found::Table, 10).unwrap().is_empty());
    assert_eq!(b.w.database(&own).unwrap().unwrap().name, "Zebra");
}

#[test]
fn the_tables_of_a_template_cannot_leave_it() {
    let mut b = Board::new();
    let template = b.save(b.whole());
    let own = b.shown(&template, BlockKind::Database);
    let area = b.area.clone();
    let notes = page(&mut b.w, &area, "Notes");
    let show = AddTableView {
        page: notes.clone(),
        after: None,
        table: own.clone(),
        title: String::new(),
        tabs: Vec::new(),
    };
    assert_eq!(apply(&mut b.w, show).unwrap_err(), Error::NotAllowed);
    let link = |block: &BlockId, field: &FieldId, table: &BlockId| SetFieldLink {
        block: block.clone(),
        field: field.clone(),
        table: Some(table.clone()),
    };
    let elsewhere = field(&mut b.w, &b.epics.clone(), "Ticket", Kind::Link);
    let refused = apply(&mut b.w, link(&b.epics, &elsewhere, &own)).unwrap_err();
    assert_eq!(refused, Error::NotAllowed);
    apply(&mut b.w, link(&own, &b.epic, &b.epics)).unwrap();
    let chart = chart_block(&mut b.w, &notes);
    let draw = set_chart(
        &notes,
        &chart,
        ChartSource::Table(own.clone()),
        ChartValue::Count,
    );
    assert_eq!(apply(&mut b.w, draw).unwrap_err(), Error::NotAllowed);
    let guide = b.children(&template).remove(0).0;
    for (page, parent) in [(guide, None), (template.clone(), Some(notes.clone()))] {
        let to = MovePage {
            page,
            parent,
            place: Place::Last,
        };
        assert_eq!(apply(&mut b.w, to).unwrap_err(), Error::NotAllowed);
    }
}

#[test]
fn deleting_a_template_takes_its_tables_along_and_undo_brings_them_back() {
    let mut b = Board::new();
    let template = b.save(b.whole());
    let own = b.shown(&template, BlockKind::Database);
    let deleted = b.delete(&template);
    assert!(b.w.database(&own).unwrap().is_none());
    assert_eq!(b.w.tables().unwrap().len(), 2, "the Page keeps its Tables");
    b.w.revert(&owner(), &[deleted.action]).unwrap();
    let title = b.title.clone();
    assert_eq!(b.cells(&own, &title), [Cell::Text("CSV breaks".into())]);
    assert_eq!(b.w.tables().unwrap().len(), 2);
    let page = b.from(&template);
    let tickets = b.shown(&page, BlockKind::Database);
    assert_eq!(b.cells(&tickets, &title), [Cell::Text("CSV breaks".into())]);
}

#[test]
fn a_table_made_in_a_template_comes_along_to_each_page() {
    let mut b = Board::new();
    let template = b.save(Copied::default());
    let (labels, _) = table(&mut b.w, &template, "Labels");
    assert_eq!(b.w.tables().unwrap().len(), 2);
    let page = b.from(&template);
    let shown: Vec<BlockId> =
        b.w.views(&page, 0, usize::MAX)
            .unwrap()
            .into_iter()
            .filter(|view| view.kind == BlockKind::Database)
            .map(|view| view.block)
            .collect();
    assert_eq!(shown.len(), 2);
    assert!(shown.contains(&b.tickets) && !shown.contains(&labels));
    let names: Vec<_> =
        b.w.tables()
            .unwrap()
            .into_iter()
            .map(|table| table.name)
            .collect();
    assert_eq!(names, ["Epics", "Tickets", "Labels"]);
}

#[test]
fn duplicating_a_template_makes_another_with_its_own_tables() {
    let mut b = Board::new();
    let template = b.save(b.whole());
    let copy = DuplicatePage {
        id: None,
        page: template.clone(),
        template: false,
        with: Copied::default(),
    };
    let copy = page_of(created(&mut b.w, copy));
    let entry = b.w.pages(&b.area).unwrap();
    let entry = entry.into_iter().find(|entry| entry.id == copy).unwrap();
    assert!(entry.template);
    assert_eq!(entry.title, "Ticket board copy");
    let own = b.shown(&template, BlockKind::Database);
    assert_ne!(b.shown(&copy, BlockKind::Database), own);
    assert_eq!(b.w.tables().unwrap().len(), 2);
    b.delete(&template);
    let kept = b.shown(&copy, BlockKind::Database);
    assert!(b.w.database(&kept).unwrap().is_some());
}
