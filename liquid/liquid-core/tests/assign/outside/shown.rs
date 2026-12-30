use super::*;
use liquid_core::Shown;

type Spot = (BlockId, RowId, FieldId);
type Showing = fn(&mut Desk, &RowId) -> Spot;
type Way = (&'static str, &'static str, Showing);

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

    fn here(&self) -> Grant {
        Grant {
            target: Target::Area(self.area.clone()),
            allows: EDIT,
        }
    }

    fn reporter_access(&mut self, private: Option<AreaId>) -> RoleId {
        let mut grants = vec![self.here()];
        if let Some(area) = private {
            grants.push(Grant {
                target: Target::Area(area),
                allows: READ,
            });
        }
        let role = role(&mut self.w, grants, vec![]);
        let trigger = Trigger::Clicked(self.table.clone(), self.assign.clone());
        let automation = self
            .w
            .automations()
            .unwrap()
            .into_iter()
            .find(|a| a.setup.trigger.as_ref() == Some(&trigger))
            .unwrap()
            .id;
        apply(
            &mut self.w,
            SetAutomationRole {
                automation,
                role: role.clone(),
            },
        )
        .unwrap();
        role
    }

    fn three(&mut self) -> [RowId; 3] {
        [self.own("First"), self.own("Second"), self.own("Third")]
    }
}

const WAYS: [Way; 5] = [
    ("a link", "About", |d, own| d.about(own).0),
    ("a rollup", "All notes", |d, own| {
        let ((from, row, _), notes, link) = d.about(own);
        let table = d.table.clone();
        let joined = format!("TEXTJOIN(\", \", TRUE, {{{link}}}.{{{notes}}})");
        d.formula(&table, "All notes", joined);
        (from, row, notes)
    }),
    ("a formula over a link", "Said", |d, own| {
        let ((from, row, _), notes, link) = d.about(own);
        let table = d.table.clone();
        let said = format!("CONCAT(\"Said \", {{{link}}}.{{{notes}}})");
        d.formula(&table, "Said", said);
        (from, row, notes)
    }),
    ("a formula over a formula", "Said", |d, own| {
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
    ("two links", "Said", |d, own| {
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
    for (way, field, show) in WAYS {
        let mut d = Desk::new(true, false);
        let rows = d.three();
        let from = show(&mut d, &rows[0]);
        d.comes_from_outside(&from);
        d.press(&rows);
        let waits = rows.each_ref().map(|row| d.waits(row));
        assert_eq!(waits, [true, false, false], "{way}");
        let shows = rows.each_ref().map(|row| d.start(row).shows);
        assert_eq!(shows, [Some(field.to_owned()), None, None], "{way}");
        let fields = d.w.database(&d.table).unwrap().unwrap().fields;
        let shown = fields.iter().find(|known| known.name == field).unwrap();
        let range = d.range(&[&rows[0]], &[&shown.id, &d.title]);
        let clipboard = d.w.copy_cells(&range, None, &region()).unwrap();
        let copied = liquid_core::read_cells(&clipboard).unwrap();
        assert!(copied[0][1].outside.is_none(), "{way}");
    }
}

#[test]
fn a_row_leaves_the_group_once_what_it_shows_comes_from_outside() {
    for (way, field, show) in WAYS {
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
            assert_eq!(d.start(&rows[0]).shows.as_deref(), Some(field), "{way}");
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
fn a_formula_over_a_table_shows_text_from_outside_in_every_row() {
    let mut d = Desk::new(true, false);
    let rows = d.three();
    let ((from, row, _), notes) = d.sources("Customers");
    let table = d.table.clone();
    let all = format!("TEXTJOIN(\", \", TRUE, {{{from}.{notes}}})");
    let all = d.formula(&table, "All", all);
    let count = d.formula(&table, "Count", format!("LEN({{{all}}})"));
    let ids = d.ready(&rows);
    d.comes_from_outside(&(from, row, notes));
    let range = d.range(&rows.iter().collect::<Vec<_>>(), &[&all, &count]);
    let clipboard = d.w.copy_cells(&range, None, &region()).unwrap();
    for copied in liquid_core::read_cells(&clipboard).unwrap() {
        assert!(copied[0].text.contains(STRANGER) && copied[0].outside.is_some());
        assert!(copied[1].outside.is_none());
    }
    assert!(d.w.start_order(&ids[1], None).unwrap().is_none());
    assert_eq!(rows.each_ref().map(|row| d.waits(row)), [true; 3]);
}

fn prices(
    d: &mut Desk,
    path: &std::path::Path,
) -> (liquid_core::SourceId, liquid_core::SourceTable) {
    std::fs::write(path, "Name,Price\nBolt,3\n").unwrap();
    let added =
        d.w.add_source(&owner(), &d.area, None, path.to_str().unwrap());
    let Some(Created::Source(source)) = added.unwrap().created else {
        panic!("a Source")
    };
    let Shown::Table(csv) = d.w.source_file(&source, "").unwrap().shown else {
        panic!("a table")
    };
    (source, csv)
}

#[test]
fn text_whose_origin_cannot_be_told_starts_nothing_by_itself() {
    let folder = Folder::new("shown-outside");
    let path = folder.0.join("prices.csv");
    let mut d = Desk::new(true, false);
    let row = d.own("First");
    let table = d.table.clone();
    let (source, csv) = prices(&mut d, &path);
    let price = format!("SUM({{{source}.{}}})", csv.columns[1].id);
    let price = d.formula(&table, "Price", price);
    let ids = d.ready(std::slice::from_ref(&row));
    assert!(d.w.start_order(&ids[0], None).unwrap().is_some());
    let name = format!("INDEX({{{source}.{}}}, 1)", csv.columns[0].id);
    let name = d.formula(&table, "Name", name);
    let range = d.range(&[&row], &[&price, &name]);
    let clipboard = d.w.copy_cells(&range, None, &region()).unwrap();
    let copied = liquid_core::read_cells(&clipboard).unwrap();
    assert!(copied[0][0].outside.is_none());
    assert!(copied[0][1].outside.is_some());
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

#[test]
fn an_unreadable_source_cannot_start_even_after_the_message_was_built() {
    let folder = Folder::new("unread-source");
    let path = folder.0.join("prices.csv");
    let mut d = Desk::new(true, false);
    let row = d.own("First");
    let table = d.table.clone();
    let (source, csv) = prices(&mut d, &path);
    let price = format!("SUM({{{source}.{}}})", csv.columns[1].id);
    d.formula(&table, "Price", price);
    let ids = d.ready(std::slice::from_ref(&row));
    assert!(d.w.start_order(&ids[0], None).unwrap().is_some());
    std::fs::remove_file(&path).unwrap();
    d.w.source_changed(&source).unwrap();
    assert!(!d.w.send_start(&ids[0], "t1", None).unwrap());
    assert!(d.waits(&row));
    assert!(d.start(&row).unread);
    assert!(matches!(
        d.w.start_outside(&owner(), &ids[0]),
        Err(Error::Refused(_))
    ));
    assert!(d.waits(&row));
    std::fs::write(&path, "Name,Price\nBolt,4\n").unwrap();
    d.w.source_changed(&source).unwrap();
    assert!(d.w.start_outside(&owner(), &ids[0]).unwrap());
    assert!(!d.start(&row).unread);
    assert!(d.w.send_start(&ids[0], "t1", None).unwrap());
}

#[test]
fn filling_across_tables_or_moving_a_link_into_text_keeps_its_origin() {
    for moving in [false, true] {
        let mut d = Desk::new(true, false);
        let first = d.own("First");
        let (from, _, link) = d.about(&first);
        d.comes_from_outside(&from);
        let to = table_in_area(&mut d.w, &d.area, "Later");
        let text = field(&mut d.w, &to, "Name", Kind::Text);
        if moving {
            let deed = RowsDeed::Move {
                table: d.table.clone(),
                rows: vec![first],
                to: to.clone(),
                fields: vec![(
                    link,
                    FieldMove::Into {
                        field: text,
                        options: vec![],
                    },
                )],
                apart: false,
            };
            let shown = RowsShown {
                query: all(),
                groups: Vec::new(),
            };
            let agents = liquid_core::AgentsAnswer {
                ask_above: 5,
                agreed: None,
            };
            d.w.change_together(&owner(), Origin::Ui, deed, &shown, &agents)
                .unwrap();
        } else {
            let mut from = d.range(&[&first], &[&link]);
            from.tables.push(RangeTable {
                table: to.clone(),
                fields: vec![Some(text)],
            });
            let fill = CellFill {
                from,
                onto: vec![RangeRow {
                    table: 1,
                    row: row(&mut d.w, &to),
                }],
                added: 0,
                up: false,
                repeat: true,
                values: vec![],
            };
            d.w.fill_cells(owner(), Origin::Ui, &fill, &region(), None)
                .unwrap();
        }
        assert_eq!(d.marked(&to), [(true, true)], "moving: {moving}");
    }
}

#[test]
fn text_hidden_from_the_role_neither_enters_the_message_nor_splits_the_group() {
    let mut d = Desk::new(true, false);
    let rows = d.three();
    let private = area(&mut d.w, "Private");
    let other = table_in_area(&mut d.w, &private, "People");
    let title = d.w.database(&other).unwrap().unwrap().fields[0].id.clone();
    let person = row(&mut d.w, &other);
    d.comes_from_outside(&(other.clone(), person.clone(), title.clone()));
    let table = d.table.clone();
    let link = d.link(&table, "Reporter", &other);
    set_cell(&mut d.w, &table, &rows[0], &link, Links(vec![person]));
    let copied =
        d.w.copy_cells(&d.range(&[&rows[0]], &[&link]), None, &region())
            .unwrap();
    let mut target = d.onto(&[&rows[1]], 1);
    target.range = d.range(&[&rows[1]], &[&link]);
    target.width = 1;
    d.paste(copied, target);
    d.formula(&table, "Name", format!("CONCAT({{{link}}}.{{{title}}})"));

    d.reporter_access(None);
    let ids = d.ready(&rows);
    let order = d.w.start_order(&ids[0], None).unwrap().unwrap();
    assert_eq!(order.rows.len(), 3);
    assert!(!order.message.contains(STRANGER));
    assert!(order.message.contains("hidden from this Automation's Role"));
}

#[test]
fn converting_a_suggested_formula_keeps_the_origin_of_its_text() {
    for (function, outside) in [("CONCAT", true), ("LEN", false)] {
        let mut d = Desk::new(true, false);
        let own = d.own("Own");
        let ((from, row, _), notes) = d.sources("Customers");
        d.comes_from_outside(&(from.clone(), row, notes.clone()));
        let field =
            d.w.add_found_field(owner(), Origin::Ui, &d.table)
                .unwrap()
                .field;
        let typed = liquid_core::TypedCell {
            table: d.table.clone(),
            row: own.clone(),
            field: field.clone(),
            text: format!("={function}({{{from}.{notes}}})"),
        };
        d.w.type_found(owner(), Origin::Ui, &typed, &region())
            .unwrap();
        d.w.choose_found_kind(
            owner(),
            Origin::Ui,
            &d.table,
            &field,
            (Kind::Text, None),
            &region(),
        )
        .unwrap();
        let range = d.range(&[&own], &[&field]);
        let text =
            d.w.copy_cells(&range, None, &region())
                .unwrap()
                .text
                .unwrap();
        assert_eq!(text.contains(STRANGER), outside, "{text}");
        d.press(std::slice::from_ref(&own));
        assert_eq!(d.waits(&own), outside, "{function}");
    }
}

#[test]
fn losing_access_to_a_link_between_message_and_send_invalidates_the_message() {
    let mut d = Desk::new(true, false);
    let rows = d.three();
    let private = area(&mut d.w, "Private");
    let other = table_in_area(&mut d.w, &private, "People");
    let title = d.w.database(&other).unwrap().unwrap().fields[0].id.clone();
    let person = row(&mut d.w, &other);
    set_cell(
        &mut d.w,
        &other,
        &person,
        &title,
        Text("Reporter name".into()),
    );
    let table = d.table.clone();
    let link = d.link(&table, "Reporter", &other);
    set_cell(&mut d.w, &table, &rows[0], &link, Links(vec![person]));
    let role = d.reporter_access(Some(private));
    let ids = d.ready(&rows);
    let order = d.w.start_order(&ids[0], None).unwrap().unwrap();
    assert!(order.message.contains("Reporter name"));
    let setup = RoleSetup {
        name: "Narrow".into(),
        grants: vec![d.here()],
        sensitive: vec![],
    };
    apply(&mut d.w, SetRole { role, setup }).unwrap();
    assert!(
        !d.w.send_order(&ids, "t1", None, Some(&order.message))
            .unwrap()
    );
    let fresh = d.w.start_order(&ids[0], None).unwrap().unwrap();
    assert_eq!(fresh.rows.len(), 3);
    assert!(!fresh.message.contains("Reporter name"));
    assert!(
        d.w.send_order(&ids, "t1", None, Some(&fresh.message))
            .unwrap()
    );
}

#[test]
fn a_row_that_shows_no_text_from_outside_stays_in_the_group() {
    let mut d = Desk::new(true, false);
    let rows = d.three();
    let ((from, row, _), notes, link) = d.about(&rows[0]);
    let table = d.table.clone();
    let known = format!("IF(CONCAT({{{link}}}.{{{notes}}}) = \"\", \"silent\", \"wrote\")");
    d.formula(&table, "Known", known);
    d.comes_from_outside(&(from, row, notes));
    let ids = d.ready(&rows);
    let order = d.w.start_order(&ids[0], None).unwrap().unwrap();
    assert_eq!(order.rows.len(), 3);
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
fn a_copied_number_has_no_mark_and_an_unchanged_link_can_be_cut() {
    let mut d = Desk::new(true, false);
    let own = d.own("Own");
    let (from, _, link) = d.about(&own);
    d.comes_from_outside(&from);
    let range = d.range(&[&own], &[&link]);
    let copy = d.w.copy_cells(&range, None, &region()).unwrap();
    std::thread::sleep(std::time::Duration::from_millis(3));
    d.w.cut_cells(owner(), Origin::Ui, &range, &region(), &copy)
        .unwrap();

    let amount = field(&mut d.w, &d.table, "Amount", Kind::Number);
    let guest = d.stranger("Guest");
    set_cell(&mut d.w, &d.table, &guest, &amount, Number(3.0));
    let range = d.range(&[&guest], &[&amount]);
    let copy = d.w.copy_cells(&range, None, &region()).unwrap();
    let copied = liquid_core::read_cells(&copy).unwrap();
    assert!(copied[0][0].outside.is_none());
}

#[test]
fn a_plain_paste_under_field_names_keeps_the_marks_of_outside_values() {
    let mut d = Desk::new(true, false);
    let guest = d.stranger("Guest");
    let number = d.own("42");
    let range = d.range(&[&guest, &number], &[&d.title]);
    let names = ["Customer".to_owned()];
    let clipboard = d.w.copy_cells(&range, Some(&names), &region()).unwrap();
    let (table, _) = super::table(&mut d.w, &d.page, "Pasted");
    let title = d.w.database(&table).unwrap().unwrap().fields[0].id.clone();
    let mut target = d.onto(&[], 1);
    target.width = 1;
    target.range.tables = vec![RangeTable {
        table: table.clone(),
        fields: vec![Some(title)],
    }];
    let paste = Paste {
        clipboard,
        target,
        region: region(),
        answers: None,
    };
    d.w.paste_cells_as(owner(), Origin::Ui, &paste, true)
        .unwrap();
    assert!(d.marked(&table).iter().any(|(_, outside)| *outside));
}
