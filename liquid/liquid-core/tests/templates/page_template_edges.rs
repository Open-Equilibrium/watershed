use super::brought_templates::{as_template, page};
use super::page_template::{Customers, all_agree, sets};
use super::*;
use liquid_core::{Changed, ChartSetup, Document, Filter, Found, Match, Purge, Store};

struct Parts {
    cost: FieldId,
    deals: BlockId,
    chart: BlockId,
}

impl Customers {
    fn with_parts() -> (Self, Parts) {
        let mut c = Self::new();
        let (area, template) = (c.area.clone(), c.template.clone());
        let deals = table_in_area(&mut c.w, &area, "Deals");
        let cost = field(&mut c.w, &deals, "Cost", Kind::Number);
        let deal = common::row(&mut c.w, &deals);
        set_cell(&mut c.w, &deals, &deal, &cost, Cell::Number(3.0));
        let shown = AddTableView {
            page: template.clone(),
            after: None,
            table: deals.clone(),
            title: "Their deals".into(),
            tabs: Vec::new(),
        };
        apply(&mut c.w, shown).unwrap();
        c.value(&format!("SUM({{{deals}.{cost}}})"));
        let chart = chart_block(&mut c.w, &template);
        let setup = ChartSetup {
            source: Some(ChartSource::Table(deals.clone())),
            ..ChartSetup::default()
        };
        let set = SetChart {
            page: template,
            block: chart,
            setup,
        };
        apply(&mut c.w, set).unwrap();
        let page = c.page();
        let views = c.w.views(&page, 0, 10).unwrap().into_iter();
        let mut charts = views.filter(|view| view.kind == BlockKind::Chart);
        let chart = charts.next().unwrap().block;
        (c, Parts { cost, deals, chart })
    }

    fn value(&mut self, formula: &str) {
        let page = self.template.clone();
        let (block, _) = section(&mut self.w, &page, None, "Spent ");
        let edits = vec![SectionEdit::Value {
            at: 7,
            formula: formula.into(),
        }];
        apply(&mut self.w, EditSection { page, block, edits }).unwrap();
    }

    fn found(&mut self, words: &str) -> Vec<PageId> {
        let hits = self.w.search(words, Found::Text, 20).unwrap();
        hits.into_iter().filter_map(|hit| hit.page).collect()
    }

    fn shown_in(&mut self, table: &BlockId) -> Vec<PageId> {
        let views = self.w.table_views(table).unwrap().into_iter();
        views.map(|(page, _)| page).collect()
    }

    fn spends(&mut self, parts: &Parts, cost: f64) {
        let deal = self.w.rows(&parts.deals, &all()).unwrap().rows[0]
            .id
            .clone();
        set_cell(
            &mut self.w,
            &parts.deals,
            &deal,
            &parts.cost,
            Cell::Number(cost),
        );
    }

    fn is_untouched(&mut self, parts: &Parts) {
        let (page, template) = (self.page(), self.template.clone());
        assert_eq!(self.found("calls"), std::slice::from_ref(&template));
        assert_eq!(self.found("spent"), std::slice::from_ref(&template));
        assert!(!self.shown_in(&parts.deals).contains(&page));
        assert!(!self.written());
    }

    fn is_begun(&mut self, parts: &Parts) {
        let page = self.page();
        assert!(self.written());
        assert!(self.found("calls").contains(&page));
        assert!(self.shown_in(&parts.deals).contains(&page));
        for cost in [8.0, 9.0] {
            self.spends(parts, cost);
            assert!(self.texts().contains(&format!("Spent {cost}")));
            assert!(self.found(&format!("spent {cost}")).contains(&page));
        }
    }

    fn links_a_formula(&mut self, parts: &Parts) -> (PageId, BlockId) {
        let (open, area) = (self.page(), self.area.clone());
        let notes = page(&mut self.w, &area, None, "Notes");
        let (total, line) = calculation(&mut self.w, &notes);
        let set = SetLine {
            page: notes.clone(),
            block: total.clone(),
            line,
            setup: LineSetup {
                label: "Deals".into(),
                formula: format!("SUM({{{open}.{}}})", parts.chart),
                ..LineSetup::default()
            },
        };
        apply(&mut self.w, set).unwrap();
        (notes, total)
    }

    fn moves(&mut self, to: &BlockId) -> Mutation {
        MoveRows {
            from: self.table.clone(),
            rows: vec![self.row.clone()],
            to: to.clone(),
            fields: Vec::new(),
            apart: false,
        }
    }

    fn follows_to(&mut self, table: BlockId) {
        self.row = self.w.rows(&table, &all()).unwrap().rows[0].id.clone();
        self.table = table;
    }
}

#[test]
fn a_comment_on_a_page_nobody_has_written_on_begins_nothing() {
    let (mut c, parts) = Customers::with_parts();
    let page = c.page();
    let said = AddComment {
        page,
        text: "Who is this?".into(),
        answers: None,
        id: None,
    };
    apply(&mut c.w, said).unwrap();
    c.is_untouched(&parts);
    c.write("Called on Monday");
    c.is_begun(&parts);
}

#[test]
fn a_formula_on_a_chart_of_an_unwritten_page_keeps_nothing_of_the_template() {
    let (mut c, parts) = Customers::with_parts();
    let (notes, total) = c.links_a_formula(&parts);
    let read = |c: &mut Customers| {
        let shown = c.w.calculation(&notes, &total).unwrap().unwrap();
        shown.lines[0].value.to_string()
    };
    assert_eq!(read(&mut c), "1");
    c.is_untouched(&parts);
    c.change_template("Who writes to them");
    assert_eq!(c.found("writes"), [c.template.clone()]);
    c.change_template("Who calls them");
    let table = c.table.clone();
    apply(&mut c.w, sets(&table, None)).unwrap();
    assert!(c.texts().is_empty());
    c.open_again();
    assert!(c.texts().is_empty());
    let template = c.template.clone();
    apply(&mut c.w, sets(&table, Some(&template))).unwrap();
    c.is_untouched(&parts);
    assert_eq!(read(&mut c), "1");
    c.write("Called on Monday");
    c.is_begun(&parts);
    common::row(&mut c.w, &parts.deals);
    assert_eq!(read(&mut c), "2");
    let used = c.page();
    let chart = c.w.chart(&used, &parts.chart).unwrap().unwrap();
    assert_eq!(chart.used_by.len(), 1);
}

#[test]
fn the_formula_that_reads_a_chart_can_be_undone_and_purged_around() {
    let (mut c, parts) = Customers::with_parts();
    c.links_a_formula(&parts);
    let page = c.page();
    let used = |c: &mut Customers| {
        let chart = c.w.chart(&page, &parts.chart).unwrap().unwrap();
        chart.used_by.len()
    };
    assert_eq!(used(&mut c), 1);
    c.w.undo(&owner()).unwrap().unwrap();
    assert_eq!(used(&mut c), 0);
    c.is_untouched(&parts);
    let (notes, _) = c.links_a_formula(&parts);
    c.w.purge(&owner(), &Purge::Page(page.clone())).unwrap();
    c.is_untouched(&parts);
    let texts = c.texts();
    let table = c.table.clone();
    apply(&mut c.w, sets(&table, None)).unwrap();
    assert!(c.texts().is_empty());
    let template = c.template.clone();
    apply(&mut c.w, sets(&table, Some(&template))).unwrap();
    assert_eq!(c.texts(), texts);
    assert_eq!(used(&mut c), 1);
    apply(&mut c.w, DeletePage { page: notes }).unwrap();
    assert_eq!(used(&mut c), 0);
    c.is_untouched(&parts);
}

#[test]
fn a_moved_row_with_a_value_left_over_begins_the_page_of_its_new_table() {
    for open in [false, true] {
        let (mut c, parts) = Customers::with_parts();
        let area = c.area.clone();
        let (partners, template) = (c.table.clone(), c.template.clone());
        let leads = table_in_area(&mut c.w, &area, "Leads");
        let other = page(&mut c.w, &area, None, "Lead");
        section(&mut c.w, &other, None, "Where from");
        let other = as_template(&mut c.w, &other, Copied::default());
        apply(&mut c.w, sets(&leads, Some(&other))).unwrap();
        let phone = field(&mut c.w, &leads, "Phone", Kind::Text);
        let gone = RemoveRow {
            block: partners.clone(),
            row: c.row.clone(),
        };
        apply(&mut c.w, gone).unwrap();
        c.table = leads.clone();
        c.row = common::row(&mut c.w, &leads);
        let row = c.row.clone();
        set_cell(&mut c.w, &leads, &row, &phone, Cell::Text("555 12".into()));
        match open {
            true => assert_eq!(c.texts(), ["Where from"]),
            false => c.open_again(),
        }
        let moving = c.moves(&partners);
        apply(&mut c.w, moving).unwrap();
        c.follows_to(partners);
        assert_eq!(c.template, template);
        let texts = c.texts();
        assert!(!texts.contains(&"Where from".to_owned()), "{texts:?}");
        assert!(texts.contains(&"Who calls them".to_owned()), "{texts:?}");
        assert!(texts.contains(&"Phone: 555 12".to_owned()), "{texts:?}");
        c.is_begun(&parts);
    }
}

#[test]
fn a_page_copied_as_a_whole_takes_no_template_in() {
    let mut c = Customers::new();
    c.write("Called on Monday");
    let texts = c.texts();
    let (area, from) = (c.area.clone(), c.table.clone());
    let home = page(&mut c.w, &area, None, "Home");
    let copy = DuplicateTable {
        id: None,
        page: home,
        after: None,
        table: from.clone(),
        name: "Partners".into(),
        tabs: Vec::new(),
    };
    apply(&mut c.w, copy).unwrap();
    c.table = table_id(&mut c.w, "Partners");
    c.row = c.w.rows(&c.table, &all()).unwrap().rows[0].id.clone();
    assert_eq!(c.texts(), texts);

    let far = common::area(&mut c.w, "Far");
    let friends = table_in_area(&mut c.w, &far, "Friends");
    apply(&mut c.w, sets(&friends, Some(&c.template))).unwrap();
    let mut moving = c.moves(&friends);
    if let MoveRows { apart, .. } = &mut moving {
        *apart = true;
    }
    apply(&mut c.w, moving).unwrap();
    c.follows_to(friends);
    assert_eq!(c.texts(), texts);
    assert!(c.written());
}

#[test]
fn a_value_that_depends_on_the_row_is_right_before_anybody_writes() {
    let mut c = Customers::new();
    let (area, template, table) = (c.area.clone(), c.template.clone(), c.table.clone());
    let deals = table_in_area(&mut c.w, &area, "Deals");
    let cost = field(&mut c.w, &deals, "Cost", Kind::Number);
    let customer = field(&mut c.w, &deals, "Customer", Kind::Link);
    let link = SetFieldLink {
        block: deals.clone(),
        field: customer.clone(),
        table: Some(table.clone()),
    };
    apply(&mut c.w, link).unwrap();
    let chart = chart_block(&mut c.w, &template);
    let set = SetChart {
        page: template.clone(),
        block: chart.clone(),
        setup: ChartSetup {
            source: Some(ChartSource::Table(deals.clone())),
            value: ChartValue::Sum(cost.clone()),
            filters: vec![Filter {
                field: customer.clone(),
                matches: Match::ThisRow,
            }],
            ..ChartSetup::default()
        },
    };
    apply(&mut c.w, set).unwrap();
    c.value(&format!("SUM({{{template}.{chart}}})"));
    let spent = |c: &mut Customers| {
        let (page, texts) = (c.page(), c.texts());
        let export = c.w.export_markdown(&page, false).unwrap();
        let text = texts.into_iter().find(|text| text.starts_with("Spent"));
        let text = text.unwrap();
        assert!(export.files[0].text.contains(&text), "{text}");
        text
    };
    let (first, second) = (c.row.clone(), common::row(&mut c.w, &table));
    let mut made = Vec::new();
    for (row, cost_is) in [(&first, 2.0), (&second, 5.0)] {
        let deal = common::row(&mut c.w, &deals);
        set_cell(&mut c.w, &deals, &deal, &cost, Cell::Number(cost_is));
        let of = Cell::Links(vec![row.clone()]);
        set_cell(&mut c.w, &deals, &deal, &customer, of);
        made.push(deal);
    }
    assert_eq!(spent(&mut c), "Spent 2");
    let page = c.page();
    let block = c.w.views(&page, 0, 1).unwrap()[0].block.clone();
    let dearer = SetCell {
        block: deals.clone(),
        row: made[0].clone(),
        field: cost.clone(),
        value: Cell::Number(7.0),
    };
    let done = apply(&mut c.w, dearer).unwrap();
    let told = c.w.changed_with_template(&page, &done.changed).unwrap();
    assert!(
        told.contains(&Changed::Block(page.clone(), block)),
        "{told:?}"
    );
    assert_eq!(spent(&mut c), "Spent 7");
    c.row = second;
    assert_eq!(spent(&mut c), "Spent 5");
    assert!(!c.stored());
    c.write("Called on Monday");
    assert_eq!(spent(&mut c), "Spent 5");
}

#[test]
fn devices_whose_values_differ_begin_with_one_text() {
    let (mut c, parts) = Customers::with_parts();
    let texts = c.texts().len();
    let [mut desk, mut laptop, mut phone] = c.on_devices();
    desk.spends(&parts, 8.0);
    laptop.spends(&parts, 9.0);
    desk.write("Called on Monday");
    laptop.write("Wrote on Tuesday");
    let shown = all_agree(&mut desk, &mut laptop, &mut phone);
    assert_eq!(shown.len(), texts + 2, "{shown:?}");
    let of = |text: &str| shown.iter().filter(|shown| shown.contains(text)).count();
    assert_eq!((of("Spent"), of("calls them")), (1, 1), "{shown:?}");
}

#[test]
fn a_page_whose_earlier_versions_were_purged_can_be_written_on() {
    for undone in [false, true] {
        let mut c = Customers::new();
        let first = c.write("Called on Monday");
        if undone {
            c.w.revert(&owner(), &[first.action]).unwrap();
        }
        c.open_again();
        let (page, texts) = (c.page(), c.texts());
        c.w.purge(&owner(), &Purge::Page(page)).unwrap();
        assert_eq!(c.texts(), texts);
        c.change_template("Who writes to them");
        assert_eq!(c.texts(), texts);
        c.write("Called on Tuesday");
        c.open_again();
        assert_eq!(c.texts()[..texts.len()], texts);
        assert!(c.texts().contains(&"Called on Tuesday".to_owned()));
        assert!(c.written());
    }
}

#[test]
fn a_page_whose_template_cannot_be_read_is_never_taken_for_an_empty_one() {
    let mut c = Customers::new();
    let (page, template) = (c.page(), Document::Page(c.template.clone()));
    let add = c.adds("Called on Monday");
    let w = std::mem::replace(&mut c.w, workspace());
    let (mut w, whole) = unread_document(w, &template);
    for _ in 0..3 {
        assert!(w.views(&page, 0, 10).is_err());
        assert!(w.views(&page, 0, 10).is_err());
        assert!(apply(&mut w, add.clone()).is_err());
    }
    let mut store = w.into_store();
    let damaged = store.chunks(&template).unwrap();
    assert!(store.replace(&template, &damaged, whole).unwrap());
    c.w = Workspace::open(store).unwrap();
    assert_eq!(c.texts(), ["# Contact", "Who calls them"]);
    assert!(!c.stored());
}

#[test]
fn words_and_values_of_a_person_outrank_every_version_of_the_template() {
    for turned in [false, true] {
        let mut c = Customers::new();
        let template = c.template.clone();
        let (sum, flour) = calculation(&mut c.w, &template);
        let line = |page: &PageId, block: &BlockId, label: &str, formula: &str| SetLine {
            page: page.clone(),
            block: block.clone(),
            line: flour.clone(),
            setup: LineSetup {
                label: label.into(),
                formula: formula.into(),
                ..LineSetup::default()
            },
        };
        apply(&mut c.w, line(&template, &sum, "Flour", "500")).unwrap();
        let [mut desk, mut laptop, mut phone] = c.on_devices();
        let page = desk.page();
        let block = desk.w.views(&page, 0, 1).unwrap()[0].block.clone();
        apply(&mut desk.w, line(&page, &block, "My flour", "250 * 3")).unwrap();

        apply(&mut laptop.w, line(&template, &sum, "Rye flour", "400")).unwrap();
        for more in 0..60 {
            let add = AddLine {
                page: template.clone(),
                block: sum.clone(),
                after: None,
                line: LineSetup {
                    label: format!("More {more}"),
                    formula: "1".into(),
                    ..LineSetup::default()
                },
            };
            apply(&mut laptop.w, add).unwrap();
        }
        laptop.write("Baked on Tuesday");
        match turned {
            true => all_agree(&mut laptop, &mut desk, &mut phone),
            false => all_agree(&mut desk, &mut laptop, &mut phone),
        };
        for device in [&mut desk, &mut laptop, &mut phone] {
            let shown = device.w.calculation(&page, &block).unwrap().unwrap();
            assert_eq!(shown.lines.len(), 61);
            let lines = shown.lines.iter();
            let mut own = lines.filter(|line| line.value.to_string() == "750");
            assert_eq!(own.next().unwrap().label, "My flour");
        }
    }
}

#[test]
fn devices_that_begin_after_an_undo_on_one_end_with_one_set_of_blocks() {
    let mut c = Customers::new();
    c.change_template("Who calls them");
    let [mut desk, mut laptop, mut phone] = c.on_devices();
    let first = desk.write("Called on Monday");
    desk.w.revert(&owner(), &[first.action]).unwrap();
    desk.write("Called on Tuesday");
    laptop.write("Wrote on Tuesday");
    let mut texts = all_agree(&mut desk, &mut laptop, &mut phone);
    texts.sort();
    let all = [
        "# Contact",
        "Called on Tuesday",
        "Who calls them",
        "Wrote on Tuesday",
    ];
    assert_eq!(texts, all);
}

#[test]
fn a_version_from_before_the_first_write_is_the_page_as_it_stood_then() {
    let (mut c, parts) = Customers::with_parts();
    let (table, row, page) = (c.table.clone(), c.row.clone(), c.page());
    let name = field(&mut c.w, &table, "Name", Kind::Text);
    let names = |c: &mut Customers, name_is: &str| {
        let set = SetCell {
            block: table.clone(),
            row: row.clone(),
            field: name.clone(),
            value: Cell::Text(name_is.into()),
        };
        apply(&mut c.w, set).unwrap().action
    };
    let first = names(&mut c, "Ada");
    c.links_a_formula(&parts);
    names(&mut c, "Ada Byron");
    let stood = c.texts();
    assert!(!c.w.row_version(&page, &first).unwrap().text);
    let unchanged = c.w.restore(&owner(), &page, &first);
    assert_eq!(unchanged.unwrap_err(), Error::NoChange);
    c.is_untouched(&parts);

    c.write("Called on Monday");
    let written = c.texts();
    assert!(c.w.row_version(&page, &first).unwrap().text);
    c.w.restore(&owner(), &page, &first).unwrap();
    assert_eq!(c.texts(), stood);
    c.w.undo(&owner()).unwrap().unwrap();
    assert_eq!(c.texts(), written);
}

#[test]
fn a_page_written_on_after_a_move_stays_listed_when_the_move_is_undone() {
    for shows_template in [true, false] {
        let (mut c, parts) = Customers::with_parts();
        let (area, template) = (c.area.clone(), c.template.clone());
        let partners = c.table.clone();
        let leads = table_in_area(&mut c.w, &area, "Leads");
        if shows_template {
            apply(&mut c.w, sets(&leads, Some(&template))).unwrap();
        } else {
            apply(&mut c.w, sets(&partners, None)).unwrap();
        }
        let moving = c.moves(&leads);
        let moved = apply(&mut c.w, moving).unwrap();
        c.follows_to(leads);
        let page = c.page();
        if shows_template {
            c.write("Called on Monday");
        } else {
            let shown = AddTableView {
                page: page.clone(),
                after: None,
                table: parts.deals.clone(),
                title: "Their deals".into(),
                tabs: Vec::new(),
            };
            apply(&mut c.w, shown).unwrap();
        }
        assert!(c.shown_in(&parts.deals).contains(&page));
        c.w.revert(&owner(), &[moved.action]).unwrap();
        c.follows_to(partners);
        assert_eq!(c.page(), page);
        assert!(c.written());
        assert!(c.shown_in(&parts.deals).contains(&page), "{shows_template}");
        if shows_template {
            assert!(c.found("monday").contains(&page));
        }
    }
}

#[test]
fn a_page_one_device_wrote_and_another_took_back_no_longer_shows_the_template() {
    let mut c = Customers::new();
    let [mut one, mut other] = c.on_devices();
    let table = other.table.clone();
    apply(&mut other.w, sets(&table, None)).unwrap();
    let taken_back = other.write("Never mind").action;
    one.write("Called on Monday");
    let texts = one.texts();
    other.w.revert(&owner(), &[taken_back]).unwrap();
    let template = other.template.clone();
    apply(&mut other.w, sets(&table, Some(&template))).unwrap();
    one.receive(&mut [&mut other]);
    other.receive(&mut [&mut one]);
    for device in [&mut one, &mut other] {
        let page = device.page();
        assert_eq!(device.texts(), texts);
        assert_eq!(device.w.row_place(&page).unwrap().unwrap().shows, None);
    }
}
