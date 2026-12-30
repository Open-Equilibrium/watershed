use super::brought_templates::{as_template, page};
use super::page_template::{Customers, sets};
use super::*;
use liquid_core::{Clipboard, Origin, Region};

const OWN: &str = "Every row would get its own copy of the Tables and Apps of this template. Keep one Table and show it on the template, filtered by \u{201c}this row\u{201d}.";

fn shows(w: &mut Workspace, table: &BlockId) -> Option<PageId> {
    w.database(table).unwrap().unwrap().page_template
}

fn pastes_cells(w: &mut Workspace, page: &PageId) -> Result<Applied, Error> {
    let copied = Clipboard {
        text: Some("Item\tCost\nDesk\t4\nLamp\t2".into()),
        ..Clipboard::default()
    };
    let cells = liquid_core::cells_for_table(&copied).unwrap();
    let place = (page, None);
    let region = Region {
        decimal: '.',
        group: ',',
        day_first: false,
        currency: "USD".into(),
        language: "en".into(),
        months: Vec::new(),
    };
    let made = w.paste_table(owner(), Origin::Ui, place, "Bought", cells, &region);
    made.map(|made| made.applied)
}

fn plan_of_tickets(b: &mut Board) -> PageId {
    let area = b.area.clone();
    let draft = page(&mut b.w, &area, None, "Plan");
    show(&mut b.w, &draft, &b.tickets);
    let plan = as_template(&mut b.w, &draft, copied(&[], true));
    apply(&mut b.w, DeletePage { page: draft }).unwrap();
    apply(&mut b.w, sets(&b.tickets, Some(&plan))).unwrap();
    plan
}

#[test]
fn a_copied_table_shows_the_same_template() {
    let mut c = Customers::new();
    let copy = DuplicateTable {
        table: c.table.clone(),
        page: page(&mut c.w, &c.area, None, "Copies"),
        after: None,
        id: None,
        name: "Partners".into(),
        tabs: Vec::new(),
    };
    let (copy, _) = block(&mut c.w, copy);
    assert_eq!(shows(&mut c.w, &copy), Some(c.template.clone()));
}

#[test]
fn a_template_brings_the_page_template_that_shows_its_tables() {
    let mut b = Board::new();
    let plan = plan_of_tickets(&mut b);
    let template = b.save(b.whole());
    let own = b.shown(&template, BlockKind::Database);
    let inner = shows(&mut b.w, &own).unwrap();
    assert_ne!(inner, plan);
    assert_eq!(b.children(&template)[1..], [(inner.clone(), "Plan".into())]);
    assert_eq!(b.shown(&inner, BlockKind::Database), own);

    let made = b.from(&template);
    let tickets = b.shown(&made, BlockKind::Database);
    let used = shows(&mut b.w, &tickets).unwrap();
    assert!(![&inner, &plan].contains(&&used));
    assert_eq!(b.shown(&used, BlockKind::Database), tickets);
}

#[test]
fn a_table_that_joins_a_template_brings_its_page_template() {
    let mut b = Board::new();
    let plan = plan_of_tickets(&mut b);
    let template = b.save(copied(&[], true));
    let join = SetTemplateTables {
        page: template.clone(),
        with: copied(&[(&b.tickets, true)], false),
    };
    let joined = apply(&mut b.w, join).unwrap();
    let own = b.shown(&template, BlockKind::Database);
    let inner = shows(&mut b.w, &own).unwrap();
    assert_ne!(inner, plan);
    assert_eq!(b.shown(&inner, BlockKind::Database), own);
    b.w.revert(&owner(), &[joined.action]).unwrap();
    assert_eq!(b.shown(&template, BlockKind::Database), b.tickets);
    assert_eq!(shows(&mut b.w, &b.tickets.clone()), Some(plan));
}

#[test]
fn a_template_with_tables_of_its_own_is_no_page_template() {
    let mut b = Board::new();
    let whole = b.save(b.whole());
    let refused = |done: Result<Applied, Error>| {
        assert_eq!(done.unwrap_err(), Error::Refused(OWN.into()));
    };
    refused(apply(&mut b.w, sets(&b.epics, Some(&whole))));
    let shared = b.save(copied(&[], false));
    apply(&mut b.w, sets(&b.epics, Some(&shared))).unwrap();
    let steps = b.w.history(None, 100).unwrap().len();
    let join = SetTemplateTables {
        page: shared.clone(),
        with: copied(&[(&b.tickets, false)], false),
    };
    refused(apply(&mut b.w, join));
    let add = AddDatabaseBlock {
        id: None,
        page: shared.clone(),
        after: None,
        name: "Own".into(),
        layout: Layout::Table,
    };
    refused(apply(&mut b.w, add));
    refused(pastes_cells(&mut b.w, &shared));
    assert_eq!(b.w.history(None, 100).unwrap().len(), steps);
    let page = b.page.clone();
    let refused = apply(&mut b.w, sets(&b.epics, Some(&page))).unwrap_err();
    assert_eq!(
        refused,
        Error::Refused("Only a template can start the Pages of rows.".into())
    );
}
