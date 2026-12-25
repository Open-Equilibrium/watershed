use super::brought_templates::{as_template, page};
use super::page_template::{Customers, sets, told_on};
use super::*;
use liquid_core::{Changed, ChartSetup, Clipboard, Found, Origin, Region};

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
    c.table = copy;
    c.row = common::row(&mut c.w, &c.table);
    assert_eq!(c.texts(), ["# Contact", "Who calls them"]);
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
    let row = common::row(&mut b.w, &tickets);
    let page = b.w.row_page(&tickets, &row).unwrap();
    assert_eq!(b.shown(&page, BlockKind::Database), tickets);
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
    assert_eq!(b.w.tables_showing(&shared).unwrap(), [b.epics.clone()]);
    let page = b.page.clone();
    let refused = apply(&mut b.w, sets(&b.epics, Some(&page))).unwrap_err();
    assert_eq!(
        refused,
        Error::Refused("Only a template can be shown on the Pages of rows.".into())
    );
}

#[test]
fn cells_pasted_into_a_page_nobody_has_written_on_are_a_first_write() {
    let mut c = Customers::new();
    let page = c.page();
    pastes_cells(&mut c.w, &page).unwrap();
    let kinds = |c: &mut Customers| {
        let views = c.w.views(&page, 0, 10).unwrap().into_iter();
        views.map(|view| view.kind).collect::<Vec<_>>()
    };
    let whole = [BlockKind::Database, BlockKind::Section, BlockKind::Section];
    let mut begun = kinds(&mut c);
    begun.sort_by_key(|kind| *kind != BlockKind::Database);
    assert_eq!(begun, whole);
    assert!(c.written());
    c.w.undo(&owner()).unwrap().unwrap();
    assert_eq!(kinds(&mut c), whole[1..]);
    assert_eq!(c.texts(), ["# Contact", "Who calls them"]);
}

#[test]
fn a_moved_row_follows_the_template_of_its_new_table() {
    for written in [false, true] {
        let mut c = Customers::new();
        let area = c.area.clone();
        let partners = table_in_area(&mut c.w, &area, "Partners");
        let draft = page(&mut c.w, &area, None, "Partner");
        section(&mut c.w, &draft, None, "Since when");
        let partner = as_template(&mut c.w, &draft, Copied::default());
        apply(&mut c.w, sets(&partners, Some(&partner))).unwrap();
        if written {
            c.write("Called on Monday");
        }
        let moving = MoveRows {
            from: c.table.clone(),
            rows: vec![c.row.clone()],
            to: partners.clone(),
            fields: Vec::new(),
            apart: false,
        };
        apply(&mut c.w, moving).unwrap();
        c.row = c.w.rows(&partners, &all()).unwrap().rows[0].id.clone();
        c.table = partners;
        match written {
            true => assert_eq!(
                c.texts(),
                ["# Contact", "Who calls them", "Called on Monday"]
            ),
            false => assert_eq!(c.texts(), ["Since when"]),
        }
    }
}

#[test]
fn a_text_of_a_template_is_found_once_until_a_page_is_written_on() {
    let mut c = Customers::new();
    let hits = |c: &mut Customers| c.w.search("calls", Found::Text, 9).unwrap().len();
    let before = hits(&mut c);
    assert_eq!(c.texts().len(), 2);
    assert_eq!(hits(&mut c), before);
    let first = c.write("Called on Monday");
    assert_eq!(hits(&mut c), before + 1);
    c.w.revert(&owner(), &[first.action]).unwrap();
    assert_eq!(hits(&mut c), before + 1);
}

#[test]
fn a_value_in_a_template_is_right_on_every_page() {
    let mut c = Customers::new();
    let cost = field(&mut c.w, &c.table, "Cost", Kind::Number);
    let formula = format!("SUM({{{}.{cost}}})", c.table);
    let agenda = c.w.views(&c.template, 0, 10).unwrap()[0].block.clone();
    let value = EditSection {
        page: c.template.clone(),
        block: agenda,
        edits: vec![SectionEdit::Value { at: 10, formula }],
    };
    apply(&mut c.w, value).unwrap();
    let set = |c: &mut Customers, cost_is: f64| {
        let (table, row) = (c.table.clone(), c.row.clone());
        set_cell(&mut c.w, &table, &row, &cost, Cell::Number(cost_is));
    };
    set(&mut c, 3.0);
    assert_eq!(c.texts()[0], "# Contact3");
    let first = c.write("Called on Monday");
    set(&mut c, 4.0);
    assert_eq!(c.texts()[0], "# Contact4");
    c.w.revert(&owner(), &[first.action]).unwrap();
    set(&mut c, 5.0);
    assert_eq!(c.texts(), ["# Contact5", "Who calls them"]);
}

#[test]
fn an_open_page_is_told_when_its_template_changes() {
    let mut c = Customers::new();
    let (open, table, template) = (c.page(), c.table.clone(), c.template.clone());
    let views = [Changed::Views(open.clone())];
    let block = c.w.views(&open, 0, 10).unwrap()[1].block.clone();
    let from = c.w.views(&template, 0, 10).unwrap()[1].block.clone();
    let edit = apply(&mut c.w, splice(&template, &from, 1, 3, "Ada")).unwrap();
    let told = told_on(&mut c.w, &open, &edit.changed);
    assert_eq!(told, [Changed::Block(open.clone(), block)]);
    let (_, added) = section(&mut c.w, &template, None, "Since when");
    let gone = RemoveView {
        page: template.clone(),
        view: added,
    };
    let gone = apply(&mut c.w, gone).unwrap();
    let told = told_on(&mut c.w, &open, &gone.changed);
    assert!(told.contains(&views[0]));
    let steps = [
        sets(&table, None),
        sets(&table, Some(&template)),
        DeletePage { page: template },
    ];
    let all_told = |w: &mut Workspace, done: &Applied| {
        let told = told_on(w, &open, &done.changed);
        assert_eq!(told[0], views[0]);
        let shown = w.views(&open, 0, 10).unwrap().into_iter();
        let shown = shown.map(|view| Changed::Block(open.clone(), view.block));
        let shown: Vec<_> = shown.collect();
        assert!(shown.iter().all(|block| told.contains(block)));
        assert_eq!(told.len(), 1 + shown.len());
    };
    for step in steps {
        let done = apply(&mut c.w, step).unwrap();
        all_told(&mut c.w, &done);
        let undone = c.w.undo(&owner()).unwrap().unwrap();
        all_told(&mut c.w, &undone);
        c.w.redo(&owner()).unwrap();
    }
    let other = c.area.clone();
    let other = page(&mut c.w, &other, None, "Other");
    let told = told_on(&mut c.w, &other, &[Changed::Templates]);
    assert!(told.is_empty());
}

#[test]
fn a_formula_that_names_a_chart_of_a_page_does_not_begin_it_and_stays_right() {
    let mut c = Customers::new();
    let (template, area) = (c.template.clone(), c.area.clone());
    let chart = chart_block(&mut c.w, &template);
    let setup = ChartSetup {
        source: Some(ChartSource::Table(c.table.clone())),
        ..ChartSetup::default()
    };
    let set = SetChart {
        page: template,
        block: chart,
        setup,
    };
    apply(&mut c.w, set).unwrap();
    let open = c.page();
    let views = c.w.views(&open, 0, 10).unwrap().into_iter();
    let mut charts = views.filter(|view| view.kind == BlockKind::Chart);
    let shown = charts.next_back().unwrap().block;
    let notes = page(&mut c.w, &area, None, "Notes");
    let (total, _) = block(
        &mut c.w,
        AddCalculationBlock {
            id: None,
            page: notes.clone(),
            after: None,
        },
    );
    let line = AddLine {
        page: notes.clone(),
        block: total.clone(),
        after: None,
        line: LineSetup {
            label: "Rows".into(),
            formula: format!("SUM({{{open}.{shown}}})"),
            ..LineSetup::default()
        },
    };
    apply(&mut c.w, line).unwrap();
    let read = |c: &mut Customers| {
        let shown = c.w.calculation(&notes, &total).unwrap().unwrap();
        shown.lines[0].value.to_string()
    };
    let readers = |c: &mut Customers| {
        let chart = c.w.chart(&open, &shown).unwrap().unwrap();
        chart.used_by.len()
    };
    let before = read(&mut c);
    assert_eq!(before, "1");
    assert!(!c.written());
    assert_eq!(readers(&mut c), 1);
    c.change_template("Who writes to them");
    assert_eq!(c.texts()[1..], ["# Contact", "Who writes to them"]);
    assert_eq!(readers(&mut c), 1);
    c.write("Called on Monday");
    assert_eq!((read(&mut c), readers(&mut c)), (before.clone(), 1));
    let table = c.table.clone();
    common::row(&mut c.w, &table);
    assert_ne!(read(&mut c), before);
}
