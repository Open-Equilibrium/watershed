use super::*;
use liquid_core::Shown;

type Spot = (BlockId, RowId, FieldId);
type Showing = fn(&mut Desk, &RowId) -> Spot;

impl Desk {
    pub(super) fn link(&mut self, table: &BlockId, name: &str, to: &BlockId) -> FieldId {
        let field = field(&mut self.w, table, name, Kind::Link);
        let to = SetFieldLink {
            block: table.clone(),
            field: field.clone(),
            table: Some(to.clone()),
        };
        apply(&mut self.w, to).unwrap();
        field
    }

    pub(super) fn formula(&mut self, table: &BlockId, name: &str, formula: String) -> FieldId {
        let field = field(&mut self.w, table, name, Kind::Formula);
        let set = SetFieldFormula {
            block: table.clone(),
            field: field.clone(),
            formula,
        };
        apply(&mut self.w, set).unwrap();
        field
    }

    fn sources(&mut self, name: &str) -> (Spot, FieldId) {
        let area = self.area.clone();
        let table = table_in_area(&mut self.w, &area, name);
        let title = self.w.database(&table).unwrap().unwrap().fields[0]
            .id
            .clone();
        let notes = field(&mut self.w, &table, "Notes", Kind::Text);
        let row = row(&mut self.w, &table);
        ((table, row, title), notes)
    }

    fn about(&mut self, own: &RowId) -> (Spot, FieldId, FieldId) {
        let (source, notes) = self.sources("Customers");
        let table = self.table.clone();
        let link = self.link(&table, "About", &source.0);
        let to = Links(vec![source.1.clone()]);
        set_cell(&mut self.w, &table, own, &link, to);
        (source, notes, link)
    }

    fn comes_from_outside(&mut self, (table, row, field): &Spot) {
        let guest = self.stranger("Guest");
        let from = self.range(&[&guest], &[&self.notes]);
        let clipboard = self.w.copy_cells(&from, None, &region()).unwrap();
        let onto = CellRange {
            tables: vec![RangeTable {
                table: table.clone(),
                fields: vec![Some(field.clone())],
            }],
            rows: vec![RangeRow {
                table: 0,
                row: row.clone(),
            }],
        };
        let target = PasteTarget {
            range: onto,
            height: 1,
            width: 1,
            grows: false,
            fill: Vec::new(),
        };
        self.paste(clipboard, target);
    }

    fn waits(&mut self, row: &RowId) -> bool {
        let start = self.start(row);
        let apart = start.together.is_none();
        assert_eq!(start.outside, apart);
        assert!(!apart || start.state == StartState::Asked && start.thread.is_none());
        apart
    }

    fn three(&mut self) -> [RowId; 3] {
        [self.own("First"), self.own("Second"), self.own("Third")]
    }
}

const WAYS: [(&str, Showing); 5] = [
    ("a link", |d, own| d.about(own).0),
    ("a rollup", |d, own| {
        let ((from, row, _), notes, link) = d.about(own);
        let table = d.table.clone();
        let joined = format!("TEXTJOIN(\", \", TRUE, {{{link}}}.{{{notes}}})");
        d.formula(&table, "All notes", joined);
        (from, row, notes)
    }),
    ("a formula over a link", |d, own| {
        let ((from, row, _), notes, link) = d.about(own);
        let table = d.table.clone();
        let said = format!("CONCAT(\"Said \", {{{link}}}.{{{notes}}})");
        d.formula(&table, "Said", said);
        (from, row, notes)
    }),
    ("a formula over a formula", |d, own| {
        let ((from, row, _), notes, link) = d.about(own);
        let table = d.table.clone();
        let said = d.formula(
            &table,
            "Said",
            format!("CONCAT({{{link}}}.{{{notes}}}, \"\")"),
        );
        d.formula(&table, "Loud", format!("UPPER({{{said}}})"));
        (from, row, notes)
    }),
    ("two links", |d, own| {
        let ((customers, customer, _), _, link) = d.about(own);
        let ((from, row, _), notes) = d.sources("Companies");
        let works = d.link(&customers, "Works at", &from);
        let to = Links(vec![row.clone()]);
        set_cell(&mut d.w, &customers, &customer, &works, to);
        let says = format!("CONCAT({{{works}}}.{{{notes}}}, \"\")");
        let says = d.formula(&customers, "Says", says);
        let table = d.table.clone();
        let said = format!("CONCAT({{{link}}}.{{{says}}}, \"\")");
        d.formula(&table, "Said", said);
        (from, row, notes)
    }),
];

#[test]
fn a_row_that_shows_text_from_outside_waits_in_a_thread_of_its_own() {
    for (way, show) in WAYS {
        let mut d = Desk::new(true, false);
        let rows = d.three();
        let from = show(&mut d, &rows[0]);
        d.comes_from_outside(&from);
        d.press(&rows);
        let waits = rows.each_ref().map(|row| d.waits(row));
        assert_eq!(waits, [true, false, false], "{way}");
    }
}

#[test]
fn a_row_leaves_the_group_once_what_it_shows_comes_from_outside() {
    for (way, show) in WAYS {
        for sent in [false, true] {
            let mut d = Desk::new(true, false);
            let rows = d.three();
            let from = show(&mut d, &rows[0]);
            let ids = d.ready(&rows);
            if sent {
                let order = d.w.start_order(&ids[1], None).unwrap().unwrap();
                assert_eq!(order.rows.len(), 3, "{way}");
            }
            d.comes_from_outside(&from);
            if sent {
                assert!(!d.w.send_starts(&ids, "t1", None).unwrap(), "{way}");
            }
            let order = d.w.start_order(&ids[1], None).unwrap().unwrap();
            assert_eq!(order.rows.len(), 2, "{way}");
            assert!(!order.message.contains(STRANGER), "{way}");
            assert!(d.w.send_starts(&ids[1..], "t1", None).unwrap());
            assert!(d.waits(&rows[0]), "{way}");
            assert!(!d.w.send_start(&ids[0], "t2", None).unwrap());
            assert!(d.w.start_outside(&owner(), &ids[0]).unwrap());
            let order = d.w.start_order(&ids[0], None).unwrap().unwrap();
            assert_eq!(order.rows.len(), 1, "{way}");
            assert!(order.message.contains(STRANGER), "{way}");
            assert!(d.w.send_start(&ids[0], "t2", None).unwrap());
        }
    }
}

#[test]
fn a_row_that_shows_no_text_from_outside_stays_in_the_group() {
    let mut d = Desk::new(true, false);
    let rows = d.three();
    let ((from, row, _), notes, link) = d.about(&rows[0]);
    let table = d.table.clone();
    let count = format!("CONCAT(\"Notes: \", COUNTA({{{link}}}.{{{notes}}}))");
    d.formula(&table, "Count", count);
    let known = format!("IF(CONCAT({{{link}}}.{{{notes}}}) = \"\", \"silent\", \"wrote\")");
    d.formula(&table, "Known", known);
    let length = format!("LEN({{{link}}}.{{{notes}}})");
    d.formula(&table, "Length", length);
    d.comes_from_outside(&(from, row, notes));
    let ids = d.ready(&rows);
    let order = d.w.start_order(&ids[0], None).unwrap().unwrap();
    assert_eq!(order.rows.len(), 3);
    assert!(order.message.contains("Notes: 1"));
    assert!(order.message.contains("wrote"));
}

#[test]
fn a_formula_over_a_table_shows_text_from_outside_in_every_row() {
    let mut d = Desk::new(true, false);
    let rows = d.three();
    let ((from, row, _), notes) = d.sources("Customers");
    let table = d.table.clone();
    let all = format!("TEXTJOIN(\", \", TRUE, {{{from}.{notes}}})");
    d.formula(&table, "All", all);
    let ids = d.ready(&rows);
    d.comes_from_outside(&(from, row, notes));
    assert!(d.w.start_order(&ids[1], None).unwrap().is_none());
    assert_eq!(rows.each_ref().map(|row| d.waits(row)), [true; 3]);
}

#[test]
fn a_link_an_earlier_step_sets_counts_too() {
    let mut d = Desk::new(true, false);
    let rows = d.three();
    let (from, _, link) = d.about(&rows[0]);
    d.comes_from_outside(&from);
    let set = Step::Set {
        field: link,
        value: Links(vec![from.1]),
    };
    let button = field(&mut d.w, &d.table, "Link and assign", Kind::Button);
    d.automation(&button, vec![set, assigns(true)], false);
    d.assign = button;
    d.press(&rows[1..]);
    assert!(d.waits(&rows[1]) && d.waits(&rows[2]));
}

#[test]
fn text_whose_origin_cannot_be_told_starts_nothing_by_itself() {
    let folder = Folder::new("shown-outside");
    let path = folder.0.join("prices.csv");
    std::fs::write(&path, "Name,Price\nBolt,3\n").unwrap();
    let mut d = Desk::new(true, false);
    let row = d.own("First");
    let table = d.table.clone();
    let added =
        d.w.add_source(&owner(), &d.area, None, path.to_str().unwrap());
    let Some(Created::Source(source)) = added.unwrap().created else {
        panic!("a Source")
    };
    let Shown::Table(csv) = d.w.source_file(&source, "").unwrap().shown else {
        panic!("a table")
    };
    let price = format!("SUM({{{source}.{}}})", csv.columns[1].id);
    d.formula(&table, "Price", price);
    let ids = d.ready(std::slice::from_ref(&row));
    assert!(d.w.start_order(&ids[0], None).unwrap().is_some());
    let name = format!("INDEX({{{source}.{}}}, 1)", csv.columns[0].id);
    d.formula(&table, "Name", name);
    assert!(d.w.start_order(&ids[0], None).unwrap().is_none());
    assert!(d.waits(&row));

    let mut d = Desk::new(true, false);
    let row = d.own("First");
    let ((from, _, _), notes) = d.sources("Customers");
    let table = d.table.clone();
    let all = format!("CONCAT(\"Notes \", {{{from}.{notes}}})");
    d.formula(&table, "All", all);
    let ids = d.ready(std::slice::from_ref(&row));
    let whole = std::mem::replace(&mut d.w, workspace());
    d.w = unread_document(whole, &Document::Table(from)).0;
    let unread = |error| matches!(error, Error::Document(_));
    assert!(d.w.start_order(&ids[0], None).is_err_and(unread));
    assert!(d.w.send_start(&ids[0], "t1", None).is_err_and(unread));
}
