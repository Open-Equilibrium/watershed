use crate::common;

use common::*;
use liquid_core::{
    AreaId, BlockId, Cell, CellChange, CellInput, ChangeRows, ColumnTo, Created, Error, FieldId,
    FieldKind, ImportCheck, ImportChoices, ImportMisfit, ImportPlace, ImportProgress, Imported,
    ImportedFile, Match, Mutation, NumberStyle, Origin, PageId, PasteMisfit, Row, RowId, SameRows,
    SheetChoices, Step, TableImport, Trigger,
};

const INVOICES: &str = "No.;Customer;Amount;Due;Paid\n\
    INV-201;Lopez;1.240,00 €;03.04.2026;yes\n\
    INV-202;Nordwind;860,00 €;09.04.2026;no\n\
    INV-203;Aster;1.380,50 €;21.04.2026;yes\n";
const CUSTOMERS: &str = "Name,City\nLopez,Lisbon\nNordwind,Kiel\nAster,Wien\n";

struct Desk {
    w: Workspace,
    area: AreaId,
    import: TableImport,
    place: Option<ImportPlace>,
    choices: ImportChoices,
}

fn desk(files: &[(&str, &str)]) -> Desk {
    let mut w = workspace();
    let area = area(&mut w, "Office");
    let place = Some(ImportPlace::Area {
        area: area.clone(),
        parent: None,
    });
    Desk {
        w,
        area,
        import: import(files),
        place,
        choices: ImportChoices::default(),
    }
}

fn import(files: &[(&str, &str)]) -> TableImport {
    let files = files.iter().map(|(name, text)| ImportedFile {
        name: (*name).into(),
        bytes: text.as_bytes().to_vec(),
    });
    TableImport::of(files.collect()).unwrap()
}

impl Desk {
    fn check(&mut self) -> ImportCheck {
        let place = self.place.as_ref();
        (self.w)
            .check_import(&self.import, place, &self.choices, &region())
            .unwrap()
    }

    fn import(&mut self) -> Imported {
        self.import_with(None).unwrap()
    }

    fn import_with(&mut self, progress: Option<&ImportProgress>) -> Result<Imported, Error> {
        let asked = (self.place.as_ref(), &self.choices);
        let actor = (owner(), Origin::Ui);
        (self.w).import_tables(actor, &self.import, asked, &region(), progress)
    }

    fn aim(&mut self, table: &BlockId, text: &str) {
        self.aim_all(table, &[("invoices-may.csv", text)]);
    }

    fn aim_all(&mut self, table: &BlockId, files: &[(&str, &str)]) {
        self.import = import(files);
        self.place = None;
        let sheet = SheetChoices {
            into: Some(table.clone()),
            ..SheetChoices::default()
        };
        self.choices.sheets = vec![sheet; files.len()];
    }

    fn drop_on(&mut self, table: &BlockId, files: &[(&str, &str)]) {
        self.aim_all(table, files);
        self.choices = self.import.by_name(Some(table.clone()));
    }

    fn table(&mut self, name: &str) -> BlockId {
        table_id(&mut self.w, name)
    }

    fn rows(&mut self, table: &BlockId) -> Vec<Row> {
        self.w.rows(table, &all()).unwrap().rows
    }

    fn fields(&mut self, table: &BlockId) -> Vec<(String, FieldKind)> {
        let database = self.w.database(table).unwrap().unwrap();
        let fields = database.fields.into_iter();
        fields.map(|field| (field.name, field.kind)).collect()
    }

    fn field(&mut self, table: &BlockId, name: &str) -> FieldId {
        let database = self.w.database(table).unwrap().unwrap();
        let mut fields = database.fields.into_iter();
        fields.find(|field| field.name == name).unwrap().id
    }

    fn column_of(&mut self, table: &BlockId, name: &str) -> Vec<Option<Cell>> {
        let field = self.field(table, name);
        let rows = self.rows(table).into_iter();
        rows.map(|row| row.cell(&field).cloned()).collect()
    }

    fn texts(&mut self, table: &BlockId, name: &str) -> Vec<String> {
        let database = self.w.database(table).unwrap().unwrap();
        let id = self.field(table, name);
        let field = database.fields.iter().find(|it| it.id == id).unwrap();
        let text = |row: Row| match row.cell(&id) {
            None => String::new(),
            Some(Cell::Text(text) | Cell::Date(text)) => text.clone(),
            Some(Cell::Select(option)) => {
                let mut options = field.options.iter();
                options.find(|it| it.id == *option).unwrap().name.clone()
            }
            Some(Cell::Id(id)) => id.to_string(),
            Some(cell) => panic!("{cell:?}"),
        };
        self.rows(table).into_iter().map(text).collect()
    }
}

fn invoices() -> (Desk, BlockId) {
    let mut desk = desk(&[("Invoices.csv", INVOICES)]);
    desk.import();
    let table = desk.table("Invoices");
    (desk, table)
}

#[test]
fn a_misfit_preserves_an_explicitly_mapped_text_field() {
    let (mut desk, table) = invoices();
    field(&mut desk.w, &table, "Amount (text)", FieldKind::Text);
    desk.aim(
        &table,
        "No.,Amount (text),Amount\nINV-201,verified,unknown\nINV-202,checked,27\n",
    );
    desk.import();
    assert_eq!(
        &desk.texts(&table, "Amount (text)")[..2],
        ["verified", "checked"]
    );
    assert_eq!(
        desk.column_of(&table, "Amount")[1],
        Some(Cell::Number(27.0))
    );
    let fields = desk.fields(&table);
    assert!(fields.iter().any(|(name, kind)| {
        *kind == FieldKind::Text && desk.texts(&table, name)[0] == "unknown"
    }));
}

#[test]
fn imported_amounts_group_thousands_without_changing_the_decimal_comma() {
    let mut desk = desk(&[(
        "Sales.csv",
        "Name;Amount;Year;Order;Count\nA;400,5;2026;100234;1,002,003\nB;4994263,96;2027;100235;9000\n",
    )]);
    let check = desk.check();
    let groups = |at: usize| check.sheets[0].columns[at].kind.format.thousands;
    assert_eq!([1, 2, 3, 4].map(groups), [true, false, false, true]);
    desk.import();
    let table = desk.table("Sales");
    assert_eq!(
        desk.column_of(&table, "Amount"),
        [Some(Cell::Number(400.5)), Some(Cell::Number(4_994_263.96))]
    );
}

#[test]
fn a_check_says_what_a_file_holds_and_writes_nothing() {
    let mut desk = desk(&[("Invoices.csv", INVOICES)]);
    let before = desk.w.history(None, 100).unwrap().len();
    let check = desk.check();
    let [sheet] = check.sheets.as_slice() else {
        panic!("{check:?}")
    };
    assert_eq!(
        (sheet.name.as_str(), sheet.rows, sheet.named),
        ("Invoices", 3, true)
    );
    assert_eq!(
        (sheet.separator, sheet.new, sheet.changed),
        (Some(';'), 3, 0)
    );
    let columns = sheet.columns.iter();
    let columns: Vec<_> = columns.map(|it| (it.name.as_str(), it.kind.kind)).collect();
    let wanted = [
        ("No.", FieldKind::Text),
        ("Customer", FieldKind::Text),
        ("Amount", FieldKind::Number),
        ("Due", FieldKind::Date),
        ("Paid", FieldKind::Checkbox),
    ];
    assert_eq!(columns, wanted);
    assert_eq!(sheet.columns[0].samples, ["INV-201", "INV-202", "INV-203"]);
    let euro = NumberStyle::Currency("EUR".into());
    assert_eq!(sheet.columns[2].kind.format.style, euro);
    assert_eq!(desk.w.history(None, 100).unwrap().len(), before);
    assert!(desk.w.pages(&desk.area.clone()).unwrap().is_empty());
}

#[test]
fn a_file_becomes_one_table_in_the_area_and_one_undo_takes_it_back() {
    let mut desk = desk(&[("Invoices.csv", INVOICES)]);
    let imported = desk.import();
    let table = desk.table("Invoices");
    assert_eq!(
        imported.applied.unwrap().created,
        Some(Created::Table(table.clone()))
    );
    assert!(desk.w.pages(&desk.area).unwrap().is_empty());
    assert_eq!(
        desk.w.library(&desk.area).unwrap(),
        [(liquid_core::LibraryItem::Table(table.clone()), None)]
    );
    assert_eq!(desk.texts(&table, "No."), ["INV-201", "INV-202", "INV-203"]);
    let amounts = [1240.0, 860.0, 1380.5].map(|it| Some(Cell::Number(it)));
    assert_eq!(desk.column_of(&table, "Amount"), amounts);
    let days = ["2026-04-03", "2026-04-09", "2026-04-21"];
    assert_eq!(desk.texts(&table, "Due"), days);
    let paid = [true, false, true].map(|it| Some(Cell::Checkbox(it)));
    assert_eq!(desk.column_of(&table, "Paid"), paid);
    desk.w.undo(&owner()).unwrap().unwrap();
    assert!(desk.w.pages(&desk.area.clone()).unwrap().is_empty());
    assert_eq!(table_id_of(&mut desk.w, "Invoices"), None);
    desk.w.redo(&owner()).unwrap().unwrap();
    assert_eq!(desk.rows(&table).len(), 3);
}

#[test]
fn files_of_one_import_link_to_each_other_by_name() {
    let files = [("Invoices.csv", INVOICES), ("Customers.csv", CUSTOMERS)];
    for turned in [false, true] {
        let mut files = files;
        if turned {
            files.reverse();
        }
        let mut desk = desk(&files);
        let check = desk.check();
        let invoices = check
            .sheets
            .iter()
            .find(|it| it.name == "Invoices")
            .unwrap();
        let customer = &invoices.columns[1];
        assert_eq!(customer.kind.kind, FieldKind::Link);
        assert_eq!(customer.linked.as_deref(), Some("Customers"));
        desk.import();
        let (invoices, customers) = (desk.table("Invoices"), desk.table("Customers"));
        let there: Vec<RowId> = desk.rows(&customers).into_iter().map(|it| it.id).collect();
        let linked = desk.column_of(&invoices, "Customer");
        let wanted: Vec<_> = there
            .into_iter()
            .map(|row| Some(Cell::Links(vec![row])))
            .collect();
        assert_eq!(linked, wanted, "{turned}");
        desk.w.undo(&owner()).unwrap().unwrap();
        assert!(desk.w.pages(&desk.area.clone()).unwrap().is_empty());
    }
}

#[test]
fn a_few_values_that_do_not_fit_are_said_and_kept_as_text() {
    let mut text = String::from("No.,Amount\n");
    for at in 0..60 {
        text += &format!("INV-{at},{}\n", at * 7 + 1);
    }
    text += "INV-60,open\nINV-61,ca. 300\n";
    let mut kept = desk(&[("Invoices.csv", text.as_str())]);
    let amount = kept.check().sheets[0].columns[1].clone();
    assert_eq!(amount.kind.kind, FieldKind::Number);
    let misfit = amount.misfit.unwrap();
    assert_eq!((misfit.problem, misfit.count), (PasteMisfit::NoNumber, 2));
    assert_eq!(misfit.examples, ["open", "ca. 300"]);
    assert_eq!(misfit.as_text.as_deref(), Some("Amount (text)"));
    assert_eq!(misfit.answer, ImportMisfit::AsText);
    kept.import();
    let table = kept.table("Invoices");
    let texts = kept.texts(&table, "Amount (text)");
    assert_eq!(texts[60..], ["open", "ca. 300"]);
    assert_eq!(
        kept.column_of(&table, "Amount")[59..],
        [Some(Cell::Number(414.0)), None, None]
    );
}

#[test]
fn error_values_and_days_that_read_two_ways_are_said() {
    let text = "Name,Rate,Due\nA,1.5,03/04/2026\nB,#N/A,05/06/2026\nC,#DIV/0!,\n";
    let columns = desk(&[("Rates.csv", text)])
        .check()
        .sheets
        .remove(0)
        .columns;
    assert_eq!(columns[1].kind.kind, FieldKind::Number);
    assert_eq!((columns[1].errors, columns[1].filled), (2, 1));
    let due = &columns[2];
    assert!(due.kind.unsure);
    assert_eq!((due.kind.kind, due.day_first), (FieldKind::Date, false));
}

#[test]
fn two_drops_without_ids_can_be_undone_in_turn() {
    let files = [("Items.csv", "Name,Price\nTea,5\n")];
    let mut desk = desk(&files);
    desk.choices = desk.import.by_name(None);
    let table = desk.import().tables[0].table.clone();
    desk.drop_on(&table, &files);
    assert_eq!(desk.import().tables[0].added, 1);
    desk.w.undo(&owner()).unwrap().unwrap();
    assert_eq!(desk.texts(&table, "Name"), ["Tea"]);
    desk.w.undo(&owner()).unwrap().unwrap();
    assert_eq!(table_id_of(&mut desk.w, "Items"), None);
}

#[test]
fn undoing_an_import_protects_a_row_added_by_an_agent() {
    let mut desk = desk(&[("Items.csv", "Name,Price\nTea,5\n")]);
    let agent = scribe(&mut desk.w, liquid_core::Template::CanEdit);
    let table = desk.import().tables[0].table.clone();
    let price = desk.field(&table, "Price");
    let row = new_row(&table, vec![(price, Cell::Number(7.0))]);
    apply_as(&mut desk.w, &agent, row).unwrap();
    assert_eq!(desk.w.undo(&owner()), Err(Error::Conflict));
    assert_eq!(desk.column_of(&table, "Price")[1], Some(Cell::Number(7.0)));
}

#[test]
fn undoing_an_import_refuses_to_hide_new_values_in_its_fields() {
    let (mut desk, table) = invoices();
    desk.aim(&table, "No.;Note\nINV-201;Check\n");
    let imported = desk.import().applied.unwrap().action;
    let field = desk.field(&table, "Note");
    let row = desk.rows(&table)[1].id.clone();
    set_cell(&mut desk.w, &table, &row, &field, Cell::Text("Paid".into()));
    assert!(matches!(
        desk.w.revert(&owner(), std::slice::from_ref(&imported)),
        Err(Error::Conflict)
    ));
    assert_eq!(desk.texts(&table, "Note"), ["Check", "Paid", ""]);
    desk.w.undo(&owner()).unwrap().unwrap();
    desk.w.revert(&owner(), &[imported]).unwrap();
    assert!(!desk.fields(&table).iter().any(|(name, _)| name == "Note"));
}

#[test]
fn a_later_file_updates_the_rows_it_names_and_adds_the_rest() {
    let (mut desk, table) = invoices();
    let before = desk.rows(&table);
    let text = "No.;Amount;Due;Paid\n\
        INV-201;1.240,00 €;03.04.2026;yes\n\
        INV-202;900,00 €;;yes\n\
        INV-204;50,00 €;30.04.2026;no\n\
        INV-204;55,00 €;30.04.2026;no\n";
    desk.aim(&table, text);
    let check = desk.check();
    let sheet = &check.sheets[0];
    let number = desk.field(&table, "No.");
    assert_eq!(sheet.same_by, Some(number));
    assert_eq!((sheet.new, sheet.changed, sheet.same), (1, 1, 1));
    assert_eq!(sheet.twice, ["INV-204"]);
    let [change] = sheet.changes.as_slice() else {
        panic!("{sheet:?}")
    };
    assert_eq!(change.row, "INV-202");
    let told = change.cells.iter();
    let told: Vec<_> = told
        .map(|it| (it.field.as_str(), it.new.as_str()))
        .collect();
    assert_eq!(told, [("Amount", "€900.00"), ("Paid", "true")]);
    desk.import();
    let rows = desk.rows(&table);
    assert_eq!(rows.len(), 4);
    assert_eq!((&rows[0], &rows[2]), (&before[0], &before[2]));
    let days = ["2026-04-03", "2026-04-09", "2026-04-21", "2026-04-30"];
    assert_eq!(desk.texts(&table, "Due"), days);
    let amounts = [1240.0, 900.0, 1380.5, 55.0].map(|it| Some(Cell::Number(it)));
    assert_eq!(desk.column_of(&table, "Amount"), amounts);
    desk.w.undo(&owner()).unwrap().unwrap();
    assert_eq!(desk.rows(&table), before);
}

#[test]
fn rows_are_only_added_when_told_so_or_when_no_field_names_them() {
    let (mut desk, table) = invoices();
    let text = "No.;Amount\nINV-201;5\nINV-202;6\n";
    desk.aim(&table, text);
    desk.choices.sheets[0].same = Some(SameRows::AddAll);
    let sheet = desk.check().sheets.remove(0);
    assert_eq!((sheet.new, sheet.changed, sheet.same_by), (2, 0, None));
    let number = desk.field(&table, "No.");
    desk.aim(&table, "No.;Amount\nINV-901;860\nINV-902;1240\nINV-903;7\n");
    let sheet = desk.check().sheets.remove(0);
    let told = (sheet.new, sheet.changed, sheet.same_by);
    assert_eq!(told, (3, 0, Some(number.clone())));
    desk.aim(&table, "No.;Amount\nINV-901;5\nINV-902;6\nINV-201;7\n");
    let sheet = desk.check().sheets.remove(0);
    let told = (sheet.new, sheet.changed, sheet.same_by);
    assert_eq!(told, (2, 1, Some(number)));
}

#[test]
fn a_name_that_stands_twice_on_either_side_tells_no_row_by_itself() {
    let (mut desk, table) = invoices();
    desk.aim(&table, "No.;Amount\nINV-201;5\nINV-201;6\nINV-202;7\n");
    let sheet = desk.check().sheets.remove(0);
    assert_eq!((sheet.new, sheet.changed, sheet.same_by), (3, 0, None));
    let rows = desk.rows(&table);
    let number = desk.field(&table, "No.");
    let again = Cell::Text("INV-201".into());
    set_cell(&mut desk.w, &table, &rows[2].id, &number, again);
    desk.aim(&table, "No.;Amount\nINV-202;5\nINV-9;6\n");
    let sheet = desk.check().sheets.remove(0);
    assert_eq!((sheet.new, sheet.changed), (1, 1));
    desk.aim(&table, "No.;Amount\nINV-201;5\nINV-202;6\n");
    let sheet = desk.check().sheets.remove(0);
    assert_eq!((sheet.new, sheet.changed, sheet.same_by), (2, 0, None));
    let customer = desk.field(&table, "Customer");
    let again = Cell::Text("Lopez".into());
    set_cell(&mut desk.w, &table, &rows[2].id, &customer, again);
    desk.aim(&table, "Customer;Amount\nLopez;1\nNordwind;2\n");
    desk.choices.sheets[0].same = Some(SameRows::By(customer));
    let sheet = desk.check().sheets.remove(0);
    assert_eq!((sheet.new, sheet.changed, sheet.left), (0, 1, 1));
}

#[test]
fn a_dropped_file_changes_only_rows_it_names_by_id_and_says_which_look_alike() {
    let (mut desk, table) = invoices();
    let before = desk.rows(&table);
    let text = "No.;Amount\nINV-201;5\nINV-9;6\nINV-201;7\nINV-202;8\n";
    desk.drop_on(&table, &[("may.csv", text)]);
    let done = desk.import();
    let sheet = &done.check.sheets[0];
    assert_eq!((sheet.new, sheet.changed, sheet.doubled), (4, 0, 3));
    assert_eq!(sheet.doubles, ["INV-201", "INV-202"]);
    assert_eq!(desk.rows(&table)[..3], before);
    desk.w.undo(&owner()).unwrap().unwrap();
    give_ids(&mut desk.w, &table, "APP");
    let text = "ID;No.;Amount;Due\nAPP-1;INV-201;5;2026-04-04\n;INV-202;8;\n";
    desk.drop_on(&table, &[("may.csv", text)]);
    let done = desk.import();
    let (sheet, made) = (&done.check.sheets[0], &done.tables[0]);
    assert_eq!((made.added, made.changed, made.values), (1, 1, 2));
    assert_eq!(
        (sheet.doubled, &sheet.doubles[..]),
        (1, &["INV-202".to_owned()][..])
    );
}

fn refused(desk: &mut Desk) -> String {
    let (import, choices) = (&desk.import, &desk.choices);
    let place = desk.place.as_ref();
    match desk.w.check_import(import, place, choices, &region()) {
        Err(Error::Refused(told)) => told,
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_choice_that_cannot_be_followed_is_refused_with_its_reason() {
    let (mut desk, table) = invoices();
    let [number, amount, due, paid] =
        ["No.", "Amount", "Due", "Paid"].map(|it| desk.field(&table, it));
    let text = "No.;Amount;New amount;Paid\nINV-201;7;1240;yes\n";
    desk.aim(&table, text);
    desk.choices.sheets[0].same = Some(SameRows::By(due));
    let told = "No column of “invoices-may.csv” goes into “Due”, so it cannot tell the same row.";
    assert_eq!(refused(&mut desk), told);
    desk.choices.sheets[0].same = Some(SameRows::By(paid));
    let told = "“Paid” cannot tell the same row. Choose an ID, Text, Number or Date field.";
    assert_eq!(refused(&mut desk), told);
    desk.choices.sheets[0].same = Some(SameRows::By(number));
    let into_amount = || Some(ColumnTo::Field(amount.clone()));
    desk.choices.sheets[0].columns = vec![None, into_amount(), into_amount()];
    let told = "Two columns go into “Amount”. Leave one of them out.";
    assert_eq!(refused(&mut desk), told);
    desk.choices.sheets[0].columns[1] = None;
    let sheet = desk.check().sheets.remove(0);
    let to: Vec<_> = sheet.columns.iter().map(|it| it.to.clone()).collect();
    assert_eq!(to[1..3], [ColumnTo::LeaveOut, ColumnTo::Field(amount)]);
    assert_eq!((sheet.changed, sheet.same), (0, 1));
}

#[test]
fn files_that_go_into_one_table_add_a_row_a_field_and_an_option_once() {
    let (mut desk, table) = invoices();
    give_ids(&mut desk.w, &table, "APP");
    let state = field(&mut desk.w, &table, "State", FieldKind::Select);
    option(&mut desk.w, &table, &state, "Open");
    let before = desk.rows(&table);
    let january = "ID;No.;Amount;Note;State\nAPP-1;INV-201;5;1;Late\nAPP-9;INV-9;1;2;Open\nAPP-10;INV-10;1;3;Late\n";
    let february = "ID;No.;Amount;note;State\nAPP-1;INV-201;6;x;late\nAPP-9;INV-9;1;2;Open\nAPP-11;INV-11;2;;Lost\n";
    desk.drop_on(&table, &[("jan.csv", january), ("feb.csv", february)]);
    let check = desk.check();
    let [first, second] = check.sheets.as_slice() else {
        panic!("{check:?}")
    };
    assert_eq!((first.new, first.changed, first.same), (2, 1, 0));
    assert_eq!((second.new, second.changed, second.same), (1, 1, 1));
    assert!(first.clashes.is_empty());
    assert_eq!(second.clashes, ["INV-201"]);
    let told = second.changes[0].cells.iter();
    let told: Vec<_> = told
        .map(|it| (it.field.as_str(), it.old.as_str(), it.new.as_str()))
        .collect();
    assert_eq!(told, [("Amount", "€5.00", "€6.00"), ("Note", "1", "x")]);
    let options = check.sheets.iter().map(|it| it.columns[4].options.clone());
    assert_eq!(options.collect::<Vec<_>>(), [["Late"], ["Lost"]]);
    desk.import();
    let numbers = ["INV-201", "INV-202", "INV-203", "INV-9", "INV-10", "INV-11"];
    assert_eq!(desk.texts(&table, "No."), numbers);
    let amounts = desk.column_of(&table, "Amount");
    assert_eq!(amounts[0], Some(Cell::Number(6.0)));
    assert_eq!(desk.texts(&table, "Note"), ["x", "", "", "2", "3", ""]);
    let states = ["Late", "", "", "Open", "Late", "Lost"];
    assert_eq!(desk.texts(&table, "State"), states);
    let fields: Vec<String> = desk.fields(&table).into_iter().map(|it| it.0).collect();
    let wanted = [
        "ID", "No.", "Customer", "Amount", "Due", "Paid", "State", "Note",
    ];
    assert_eq!(fields, wanted);
    let database = desk.w.database(&table).unwrap().unwrap();
    let options = database.fields[6].options.iter();
    let options: Vec<&str> = options.map(|it| it.name.as_str()).collect();
    assert_eq!(options, ["Open", "Late", "Lost"]);
    desk.w.undo(&owner()).unwrap().unwrap();
    assert_eq!(desk.rows(&table), before);
}

#[test]
fn a_time_of_day_does_not_hide_which_way_a_day_reads() {
    let (mut desk, table) = invoices();
    let text = "No.;Due\nINV-7;13/04/2026 10:00\nINV-8;03/04/2026 10:00\n";
    desk.aim(&table, text);
    let due = desk.check().sheets.remove(0).columns.remove(1);
    assert_eq!(
        (due.day_first, due.kind.unsure, due.misfit),
        (true, false, None)
    );
    desk.import();
    let days = desk.texts(&table, "Due");
    assert_eq!(
        days[3..],
        ["2026-04-13", "2026-04-03"]
            .map(|day| format!("{day}T10:00[{}]", liquid_core::device_zone()))
    );
    desk.aim(&table, "No.;Due\nINV-9;03/04/2026 10:00\n");
    let due = desk.check().sheets.remove(0).columns.remove(1);
    assert!(due.kind.unsure);
    desk.aim(
        &table,
        "Due;Amount\n13/04/2026 10:00;5\n09/04/2026 08:30;6\n",
    );
    desk.choices.sheets[0].same = Some(SameRows::By(desk.field(&table, "Due")));
    let sheet = desk.check().sheets.remove(0);
    assert_eq!((sheet.new, sheet.changed), (0, 2));
}

#[test]
fn the_history_names_the_tables_of_an_import_and_counts_their_rows() {
    let title = |desk: &mut Desk| entries(&mut desk.w)[0].title.clone();
    let (mut desk, table) = invoices();
    let told = "Imported “Invoices.csv” into the new Table “Invoices”: 3 rows added";
    assert_eq!(title(&mut desk), told);
    desk.aim(&table, "No.;Amount\nINV-201;5\nINV-8;6\nINV-9;6\n");
    desk.import();
    let told = title(&mut desk);
    assert!(
        told.contains("“Invoices”: 2 rows added, 1 changed"),
        "{told}"
    );
}

#[test]
fn an_id_comes_first_as_the_field_that_names_a_row() {
    let (mut desk, table) = invoices();
    give_ids(&mut desk.w, &table, "APP");
    let ids = desk.texts(&table, "ID");
    let text = format!("No.;ID;Amount\nINV-X;{};7\n;;8\nINV-Y;APP-99;9\n", ids[1]);
    desk.aim(&table, &text);
    let sheet = desk.check().sheets.remove(0);
    let id = desk.field(&table, "ID");
    assert_eq!(sheet.same_by, Some(id));
    assert_eq!((sheet.new, sheet.changed), (2, 1));
    assert_eq!((sheet.unnamed, sheet.unknown), (1, 1));
    desk.import();
    assert_eq!(
        desk.texts(&table, "No."),
        ["INV-201", "INV-X", "INV-203", "", "INV-Y"]
    );
}

#[test]
fn rows_with_the_same_value_in_a_field_picked_by_hand_are_left_alone() {
    let (mut desk, table) = invoices();
    let rows = desk.rows(&table);
    let customer = desk.field(&table, "Customer");
    set_cell(
        &mut desk.w,
        &table,
        &rows[2].id,
        &customer,
        Cell::Text("Lopez".into()),
    );
    let before = desk.rows(&table);
    desk.aim(&table, "Customer;Amount\nLopez;1\nNordwind;2\n");
    desk.choices.sheets[0].same = Some(SameRows::By(customer));
    let sheet = desk.check().sheets.remove(0);
    assert_eq!((sheet.new, sheet.changed, sheet.left), (0, 1, 1));
    assert_eq!(sheet.several, ["Lopez"]);
    desk.import();
    let after = desk.rows(&table);
    assert_eq!((&after[0], &after[2]), (&before[0], &before[2]));
    assert_ne!(after[1], before[1]);
}

#[test]
fn unknown_names_and_options_come_along_and_fields_that_fill_themselves_stay() {
    let (mut desk, table) = invoices();
    let customers = table_in_area(&mut desk.w, &desk.area.clone(), "Clients");
    let name = desk.field(&customers, "Name");
    filled_row(&mut desk.w, &customers, &name, Cell::Text("Lopez".into()));
    let client = field(&mut desk.w, &table, "Client", FieldKind::Link);
    set_field_link(&mut desk.w, &table, &client, &customers);
    let state = field(&mut desk.w, &table, "State", FieldKind::Select);
    option(&mut desk.w, &table, &state, "Open");
    let total = field(&mut desk.w, &table, "Total", FieldKind::Formula);
    desk.aim(
        &table,
        "No.,Client,State,Total\nINV-8,Lopez,open,5\nINV-9,Maier,Late,6\n",
    );
    let sheet = desk.check().sheets.remove(0);
    let missing = sheet.columns[1].misfit.clone().unwrap();
    assert_eq!((missing.count, missing.answer), (1, ImportMisfit::AddRows));
    assert_eq!(sheet.columns[2].options, ["Late"]);
    assert_eq!(sheet.columns[3].to, ColumnTo::LeaveOut);
    assert_eq!(sheet.columns[3].fills_itself, Some(total));
    desk.import();
    assert_eq!(desk.texts(&customers, "Name"), ["Lopez", "Maier"]);
    assert_eq!(desk.texts(&table, "State")[3..], ["Open", "Late"]);
    desk.w.undo(&owner()).unwrap().unwrap();
    assert_eq!(desk.texts(&customers, "Name"), ["Lopez"]);
    filled_row(&mut desk.w, &customers, &name, Cell::Text("Lopez".into()));
    desk.aim(&table, "No.,Client\nINV-8,Lopez\nINV-9,Maier\n");
    let missing = desk.check().sheets.remove(0).columns.remove(1).misfit;
    let missing = missing.unwrap();
    assert_eq!((missing.count, missing.answer), (2, ImportMisfit::AddRows));
    assert_eq!(missing.as_text.as_deref(), Some("Client (text)"));
    desk.import();
    assert_eq!(desk.texts(&table, "Client (text)")[3..], ["Lopez", ""]);
}

#[test]
fn a_file_without_a_name_of_the_table_adds_nothing_and_a_name_two_fields_share_is_said() {
    let (mut desk, table) = invoices();
    let before = desk.rows(&table);
    for text in ["Total,Client\n5,Lopez\n", "INV-9,Lopez,5\nINV-10,Aster,6\n"] {
        desk.drop_on(&table, &[("a.csv", text)]);
        let done = desk.import();
        assert!(
            done.applied.is_none() && done.check.sheets[0].unmatched,
            "{text}"
        );
    }
    assert_eq!(desk.rows(&table), before);
    field(&mut desk.w, &table, "amount", FieldKind::Text);
    let alike = |desk: &mut Desk, text: &str| {
        desk.aim(&table, text);
        desk.check().sheets[0].columns[1].alike
    };
    assert_eq!(alike(&mut desk, "No.,Amount\nINV-9,5\n"), 1);
    assert_eq!(alike(&mut desk, "No.,AMOUNT\nINV-9,5\n"), 2);
}

#[test]
fn an_import_names_the_automations_it_does_not_start_and_leaves_them_on() {
    let (mut desk, table) = invoices();
    let state = field(&mut desk.w, &table, "State", FieldKind::Select);
    let open = option(&mut desk.w, &table, &state, "Open");
    let amount = desk.field(&table, "Amount");
    let change = ChangeRows {
        table: table.clone(),
        filters: vec![filter(&state, Match::Is(Cell::Select(open)))],
        cells: vec![(amount, CellChange::Set(CellInput::Value(Cell::Number(0.0))))],
    };
    let steps = vec![Step::ChangeRows(Box::new(change))];
    let setup = rule("Clear open ones", Trigger::RowAdded(table.clone()), steps);
    automate(&mut desk.w, setup);
    let kept = desk.w.automations().unwrap();
    assert!(kept[0].on);
    let before = desk.rows(&table);
    let text = "No.,State,Amount,Note\nINV-201,Late,a lot,x\nINV-7,Open,5,y\n";
    desk.aim(&table, text);
    assert_eq!(desk.import().check.automations, ["Clear open ones"]);
    assert_eq!(desk.texts(&table, "State")[0], "Late");
    assert_eq!(desk.column_of(&table, "Amount")[3], Some(Cell::Number(5.0)));
    let after = desk.w.automations().unwrap().remove(0);
    assert!(after.on && after.attention.is_none());
    assert_eq!(after.setup, kept[0].setup);
    desk.w.undo(&owner()).unwrap().unwrap();
    assert_eq!(desk.rows(&table), before);
    assert_eq!(desk.w.automations().unwrap(), kept);
}

#[test]
fn a_file_too_long_or_without_rows_says_so_and_nothing_is_written() {
    for (first, fits) in [("7", false), ("No.", true)] {
        let numbers = format!("{first}{}", "\n7".repeat(20_000));
        let check = desk(&[("log.csv", &numbers)]).check();
        assert_eq!((check.sheets[0].total, check.fits), (20_001, fits));
        assert_eq!(check.sheets[0].new, if fits { 20_000 } else { 0 });
    }
    let sevens = "7,7,7,7,7,7,7,7,7,7\n";
    for (first, fits) in [(sevens, false), ("a,b,c,d,e,f,g,h,i,j\n", true)] {
        let wide = format!("{first}{}", sevens.repeat(20_000));
        assert_eq!(desk(&[("log.csv", &wide)]).check().fits, fits);
    }
    let long = "a,b\n".repeat(20_002);
    let mut long = desk(&[("log.csv", &long)]);
    let check = long.check();
    assert_eq!((check.sheets[0].total, check.fits), (20_002, false));
    assert_eq!(long.import().applied, None);
    let mut empty = desk(&[("Notes.csv", "\n\n"), ("Customers.csv", CUSTOMERS)]);
    let check = empty.check();
    assert_eq!(
        (check.sheets[0].rows, check.sheets[0].columns.len()),
        (0, 0)
    );
    empty.import();
    assert_eq!(table_id_of(&mut empty.w, "Notes"), None);
    let customers = empty.table("Customers");
    assert_eq!(empty.rows(&customers).len(), 3);
}

#[test]
fn a_file_that_ends_inside_a_quoted_text_is_not_imported_nor_are_the_others() {
    let cut = "Name,City\nMira,Graz\nJon,\"Li";
    let mut desk = desk(&[("Customers.csv", CUSTOMERS), ("People.csv", cut)]);
    assert_eq!(desk.import().applied, None);
    assert_eq!(table_id_of(&mut desk.w, "Customers"), None);
}

#[test]
fn a_canceled_import_leaves_nothing_behind_and_can_be_done_again() {
    let mut desk = desk(&[("Invoices.csv", INVOICES), ("Customers.csv", CUSTOMERS)]);
    let before = desk.w.history(None, 100).unwrap().len();
    let progress = ImportProgress::default();
    progress.cancel();
    let canceled = desk.import_with(Some(&progress));
    assert!(matches!(canceled, Err(Error::Canceled)), "{canceled:?}");
    assert!(desk.w.pages(&desk.area.clone()).unwrap().is_empty());
    assert_eq!(table_id_of(&mut desk.w, "Invoices"), None);
    assert_eq!(desk.w.history(None, 100).unwrap().len(), before);
    let progress = ImportProgress::default();
    assert!(desk.import_with(Some(&progress)).unwrap().applied.is_some());
    assert_eq!(progress.rows(), (6, 6));
    let table = desk.table("Invoices");
    assert_eq!(desk.rows(&table).len(), 3);
}

#[test]
fn a_page_takes_the_imported_tables_as_blocks_in_their_order() {
    let mut desk = desk(&[("Invoices.csv", INVOICES), ("Customers.csv", CUSTOMERS)]);
    let page: PageId = page(&mut desk.w, &desk.area.clone(), "Books");
    desk.place = Some(ImportPlace::Page {
        page: page.clone(),
        after: None,
    });
    desk.import();
    let views = desk.w.views(&page, 0, 10).unwrap();
    let titles: Vec<&str> = views.iter().map(|view| view.title.as_str()).collect();
    assert_eq!(titles, ["Invoices", "Customers"]);
    assert_eq!(desk.w.pages(&desk.area.clone()).unwrap().len(), 1);
}

#[test]
fn imported_rows_keep_their_creator_and_only_edits_change_the_editor() {
    let (mut desk, table) = invoices();
    let added = desk
        .w
        .add_found_field(owner(), Origin::Ui, &table)
        .unwrap()
        .field;
    desk.w
        .choose_found_kind(
            owner(),
            Origin::Ui,
            &table,
            &added,
            (FieldKind::CreatedBy, None),
            &region(),
        )
        .unwrap();
    let latest = field(&mut desk.w, &table, "Last edited by", FieldKind::EditedBy);
    let schema = desk.w.table_header(&table).unwrap().unwrap();
    assert!(
        schema
            .fields
            .iter()
            .any(|f| f.id == added && f.name == "Created by")
    );
    let first = desk.rows(&table)[0].id.clone();
    let due = desk.field(&table, "Due");
    set_cell(
        &mut desk.w,
        &table,
        &first,
        &due,
        Cell::Date("2026-03-01".into()),
    );
    let rows = desk.rows(&table);
    let imported = Some(&Cell::Text("Import".into()));
    assert_eq!(rows[0].cell(&added), imported);
    assert_eq!(rows[0].cell(&latest), Some(&Cell::Text("You".into())));
    assert_eq!(rows[1].cell(&latest), imported);
    let page = desk.w.row_page(&table, &rows[1].id).unwrap();
    let before = desk.w.page_edit_details(&page, false).unwrap().unwrap();
    assert_eq!(before.2.as_deref(), Some("Import"));
    apply(
        &mut desk.w,
        Mutation::AddComment {
            page: page.clone(),
            text: "Check this".into(),
            id: None,
            answers: None,
        },
    )
    .unwrap();
    assert_eq!(
        desk.w.page_edit_details(&page, false).unwrap(),
        Some(before)
    );
    assert_eq!(desk.rows(&table)[1].cell(&latest), imported);
    section(&mut desk.w, &page, None, "Checked");
    assert_eq!(
        desk.rows(&table)[1].cell(&latest),
        Some(&Cell::Text("You".into()))
    );
    assert_eq!(
        apply(
            &mut desk.w,
            cell_change(&table, &first, &added, Cell::Empty)
        )
        .unwrap_err(),
        Error::WrongKind
    );
}

#[test]
#[cfg(feature = "test-clock")]
fn an_import_starts_no_date_automation() {
    let (mut desk, table) = invoices();
    let due = desk.field(&table, "Due");
    let steps = vec![Step::Notify {
        message: "Due".into(),
    }];
    let setup = rule("Remind", Trigger::DateComes(table.clone(), due, 540), steps);
    let automation = automate(&mut desk.w, setup);
    apply(&mut desk.w, switch_on(&automation)).unwrap();
    assert!(desk.w.run_due().unwrap().is_empty());
    let day = jiff::Timestamp::now() + jiff::SignedDuration::from_hours(48);
    let day = jiff::tz::TimeZone::UTC
        .to_datetime(day)
        .strftime("%Y-%m-%d")
        .to_string();
    let text = format!("No.;Due\nINV-8;{day}\nINV-9;{day}\n");
    desk.aim(&table, &text);
    desk.import();
    let mut w = Workspace::open(desk.w.into_store()).unwrap();
    assert!(w.due_after(5 * 1440).unwrap().is_empty());
}

#[test]
fn imported_offsets_are_instants_in_the_device_zone() {
    let text = "Name;At\nA;2026-04-20T10:30:00Z\nB;2026-04-20T12:30:00+02:00\n";
    let mut d = desk(&[("Stripe.csv", text)]);
    d.import();
    let table = d.table("Stripe");
    let day = liquid_core::local_minute("2026-04-20T10:30[UTC]").unwrap();
    assert_eq!(
        d.texts(&table, "At"),
        vec![format!("{day}[{}]", liquid_core::device_zone()); 2]
    );
}

#[test]
fn import_matching_by_amount_keeps_the_regional_target() {
    let mut d = desk(&[("Sales.csv", "Name;Amount\nSmall;1.234\nLarge;1234\n")]);
    let table = d.import().tables[0].table.clone();
    let amount = d.field(&table, "Amount");
    d.aim(&table, "Name;Amount\nChanged;1,234\nOther;,5\n");
    d.choices.sheets[0].same = Some(SameRows::By(amount));
    d.import();
    assert_eq!(d.texts(&table, "Name")[0], "Small");
}

#[test]
fn a_wide_tail_refuses_instead_of_importing_a_prefix() {
    for width in [3, 500] {
        let tail = vec!["x"; width].join(",");
        let csv = format!("Name,City\n{}{tail}\nEnd,Paris\n", "Jo,Rome\n".repeat(500));
        let mut d = desk(&[("People.csv", &csv)]);
        d.choices = d.import.by_name(None);
        let done = d.import();
        if width == 3 {
            assert_eq!(done.tables[0].added, 502);
        } else {
            assert!(!done.check.fits);
            assert!(done.applied.is_none());
        }
    }
}

#[test]
fn repeating_a_misfit_reuses_its_text() {
    let (mut desk, table) = invoices();
    let file = "No.,Amount\nINV-201,unknown\n";
    desk.aim(&table, file);
    desk.import();
    desk.aim(&table, file);
    assert_eq!(desk.check().sheets[0].changed, 0);
}

#[test]
fn adding_a_link_keeps_the_known_namesake() {
    let (mut desk, table) = invoices();
    let customers = table_in_area(&mut desk.w, &desk.area.clone(), "Clients");
    let name = desk.field(&customers, "Name");
    let client = field(&mut desk.w, &table, "Client", FieldKind::Link);
    set_field_link(&mut desk.w, &table, &client, &customers);
    let [first, other] = ["Lopez", "Maier"]
        .map(|it| filled_row(&mut desk.w, &customers, &name, Cell::Text(it.into())));
    desk.aim(&table, "No.,Client\nINV-201,Lopez\n");
    desk.import();
    filled_row(&mut desk.w, &customers, &name, Cell::Text("Lopez".into()));
    desk.aim(&table, "No.,Client\nINV-201,\"Lopez, Maier\"\n");
    desk.import();
    assert_eq!(
        desk.column_of(&table, "Client")[0],
        Some(Cell::Links(vec![first, other]))
    );
}
