#![allow(clippy::unwrap_used)]

mod common;

use common::*;
use liquid_core::{
    AreaId, AutomationSetup, BlockId, Cell, CellChange, CellInput, ChangeRows, ColumnChoice,
    ColumnTo, Created, Error, FieldId, FieldKind, Filter, FoundKind, ImportCheck, ImportChoices,
    ImportMisfit, ImportPlace, ImportProgress, Imported, ImportedFile, Match, Mutation,
    NumberStyle, Origin, PageId, PasteMisfit, Region, Row, RowId, SameRows, SheetChoices, Step,
    TableImport, Trigger,
};

const INVOICES: &str = "No.;Customer;Amount;Due;Paid\n\
    INV-201;Lopez;1.240,00 €;03.04.2026;yes\n\
    INV-202;Nordwind;860,00 €;09.04.2026;no\n\
    INV-203;Aster;1.380,50 €;21.04.2026;yes\n";
const CUSTOMERS: &str = "Name,City\nLopez,Lisbon\nNordwind,Kiel\nAster,Wien\n";

fn region() -> Region {
    Region {
        decimal: '.',
        group: ',',
        day_first: false,
        currency: "USD".into(),
        language: "en".into(),
        months: Vec::new(),
    }
}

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

fn choice(to: Option<ColumnTo>, kind: Option<FieldKind>) -> ColumnChoice {
    ColumnChoice {
        to,
        kind: kind.map(FoundKind::from),
        ..ColumnChoice::default()
    }
}

impl Desk {
    fn check(&mut self) -> ImportCheck {
        let place = self.place.as_ref();
        (self.w)
            .check_import(&mut self.import, place, &self.choices, &region())
            .unwrap()
    }

    fn import(&mut self) -> Imported {
        let checked = self.check().digest;
        self.import_checked(&checked)
    }

    fn import_checked(&mut self, checked: &str) -> Imported {
        let (place, choices) = (self.place.as_ref(), &self.choices);
        (self.w)
            .import_tables(
                (owner(), Origin::Ui),
                &mut self.import,
                (place, choices),
                (&region(), checked),
                None,
            )
            .unwrap()
    }

    fn aim(&mut self, table: &BlockId, text: &str) {
        self.import = import(&[("invoices-may.csv", text)]);
        self.place = None;
        self.choices = ImportChoices {
            sheets: vec![SheetChoices {
                into: Some(table.clone()),
                ..SheetChoices::default()
            }],
            starts: false,
        };
    }

    fn column(&mut self, sheet: usize, at: usize, choice: ColumnChoice) {
        let sheets = &mut self.choices.sheets;
        sheets.resize_with(sheets.len().max(sheet + 1), SheetChoices::default);
        let columns = &mut sheets[sheet].columns;
        columns.resize_with(columns.len().max(at + 1), ColumnChoice::default);
        columns[at] = choice;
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

fn applied(imported: &Imported) -> &liquid_core::Applied {
    match imported {
        Imported::Done { applied, .. } => applied,
        Imported::Changed(check) => panic!("{check:?}"),
    }
}

fn invoices() -> (Desk, BlockId) {
    let mut desk = desk(&[("Invoices.csv", INVOICES)]);
    desk.import();
    let table = desk.table("Invoices");
    (desk, table)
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
fn a_file_becomes_a_page_with_its_table_and_one_undo_takes_all_back() {
    let mut desk = desk(&[("Invoices.csv", INVOICES)]);
    let imported = desk.import();
    let Some(Created::Page(page)) = applied(&imported).created.clone() else {
        panic!("a Page")
    };
    let pages = desk.w.pages(&desk.area.clone()).unwrap();
    assert_eq!(
        (pages[0].id.clone(), pages[0].title.as_str()),
        (page, "Invoices")
    );
    let table = desk.table("Invoices");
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
        assert_eq!(check.rows, 6);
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
fn an_empty_page_takes_the_tables_as_blocks() {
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
fn a_few_values_that_do_not_fit_are_shown_and_kept_as_text_unless_told_otherwise() {
    let mut text = String::from("No.,Amount\n");
    for at in 0..60 {
        text += &format!("INV-{at},{}\n", at * 7 + 1);
    }
    text += "INV-60,open\nINV-61,ca. 300\n";
    let file = [("Invoices.csv", text.as_str())];
    let mut kept = desk(&file);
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

    let mut empty = desk(&file);
    let answer = ColumnChoice {
        misfits: Some(ImportMisfit::Empty),
        ..ColumnChoice::default()
    };
    empty.column(0, 1, answer);
    empty.import();
    let table = empty.table("Invoices");
    assert_eq!(empty.fields(&table).len(), 2);

    let mut as_text = desk(&file);
    as_text.column(0, 1, choice(None, Some(FieldKind::Text)));
    assert_eq!(as_text.check().sheets[0].columns[1].misfit, None);
    as_text.import();
    let table = as_text.table("Invoices");
    assert_eq!(
        as_text.texts(&table, "Amount")[59..],
        ["414", "open", "ca. 300"]
    );
}

#[test]
fn error_values_and_times_are_said_and_a_column_can_be_left_out_or_renamed() {
    let text = "Name,Rate,Seen,Note\nA,1.5,2026-04-03 14:30,x\nB,#N/A,2026-04-04T09:00:00Z,\n\
        C,#DIV/0!,2026-04-05 07:15:01,y\n";
    let mut desk = desk(&[("Rates.csv", text)]);
    let check = desk.check();
    let columns = &check.sheets[0].columns;
    assert_eq!(
        (columns[1].kind.kind, columns[1].errors),
        (FieldKind::Number, 2)
    );
    assert_eq!(
        (columns[2].kind.kind, columns[2].times),
        (FieldKind::Text, 3)
    );
    desk.column(0, 2, choice(None, Some(FieldKind::Date)));
    desk.column(0, 3, choice(Some(ColumnTo::LeaveOut), None));
    let renamed = ColumnChoice {
        name: Some("Price".into()),
        ..ColumnChoice::default()
    };
    desk.column(0, 1, renamed);
    assert_eq!(desk.check().sheets[0].columns[2].misfit, None);
    desk.import();
    let table = desk.table("Rates");
    let wanted = [
        ("Name".into(), FieldKind::Text),
        ("Price".into(), FieldKind::Number),
        ("Seen".into(), FieldKind::Date),
    ];
    assert_eq!(desk.fields(&table), wanted);
    assert_eq!(
        desk.column_of(&table, "Price"),
        [Some(Cell::Number(1.5)), None, None]
    );
    assert_eq!(
        desk.texts(&table, "Seen"),
        ["2026-04-03", "2026-04-04", "2026-04-05"]
    );
}

#[test]
fn a_column_turned_into_numbers_by_hand_keeps_their_currency() {
    let text = "Name,Amount\nA,open\nB,\"1.240,00 €\"\nC,\"860,00 €\"\nD,none\n";
    let mut desk = desk(&[("Rates.csv", text)]);
    assert_eq!(desk.check().sheets[0].columns[1].kind.kind, FieldKind::Text);
    desk.column(0, 1, choice(None, Some(FieldKind::Number)));
    let amount = desk.check().sheets[0].columns[1].clone();
    let euro = NumberStyle::Currency("EUR".into());
    assert_eq!(amount.kind.format.style, euro);
    assert_eq!(amount.misfit.unwrap().examples, ["open", "none"]);
}

#[test]
fn a_day_that_can_be_read_two_ways_is_said_and_can_be_turned() {
    let mut desk = desk(&[("Days.csv", "Name,Due\nA,03/04/2026\nB,05/06/2026\n")]);
    let due = desk.check().sheets[0].columns[1].clone();
    assert!(due.kind.unsure);
    assert_eq!((due.kind.kind, due.day_first), (FieldKind::Date, false));
    let turned = ColumnChoice {
        turned: true,
        ..ColumnChoice::default()
    };
    desk.column(0, 1, turned);
    assert!(desk.check().sheets[0].columns[1].day_first);
    desk.import();
    let table = desk.table("Days");
    assert_eq!(desk.texts(&table, "Due"), ["2026-04-03", "2026-06-05"]);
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
    assert_eq!(check.rows, 2);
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
}

fn refused(desk: &mut Desk) -> String {
    let (import, choices) = (&mut desk.import, &desk.choices);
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
    let into_amount = || choice(Some(ColumnTo::Field(amount.clone())), None);
    desk.column(0, 1, into_amount());
    desk.column(0, 2, into_amount());
    let told = "Two columns go into “Amount”. Leave one of them out.";
    assert_eq!(refused(&mut desk), told);
    desk.column(0, 1, ColumnChoice::default());
    let sheet = desk.check().sheets.remove(0);
    let to: Vec<_> = sheet.columns.iter().map(|it| it.to.clone()).collect();
    assert_eq!(to[1..3], [ColumnTo::LeaveOut, ColumnTo::Field(amount)]);
    assert_eq!((sheet.changed, sheet.same), (0, 1));
}

impl Desk {
    fn aim_all(&mut self, table: &BlockId, files: &[(&str, &str)]) {
        self.import = import(files);
        self.place = None;
        let sheet = SheetChoices {
            into: Some(table.clone()),
            ..SheetChoices::default()
        };
        self.choices = ImportChoices {
            sheets: vec![sheet; files.len()],
            starts: false,
        };
    }
}

#[test]
fn files_that_go_into_one_table_add_a_row_a_field_and_an_option_once() {
    let (mut desk, table) = invoices();
    let state = field(&mut desk.w, &table, "State", FieldKind::Select);
    option(&mut desk.w, &table, &state, "Open");
    let before = desk.rows(&table);
    let january = "No.;Amount;Note;State\nINV-201;5;1;Late\nINV-9;1;2;Open\nINV-10;1;3;Late\n";
    let february = "No.;Amount;note;State\nINV-201;6;x;late\nINV-9;1;2;Open\nINV-11;2;;Lost\n";
    desk.aim_all(&table, &[("jan.csv", january), ("feb.csv", february)]);
    let check = desk.check();
    let [first, second] = check.sheets.as_slice() else {
        panic!("{check:?}")
    };
    assert_eq!((first.new, first.changed, first.same), (2, 1, 0));
    assert_eq!((second.new, second.changed, second.same), (1, 1, 1));
    assert_eq!((check.rows, first.clashes.len()), (4, 0));
    assert_eq!(second.clashes, ["INV-201"]);
    let told = second.changes[0].cells.iter();
    let told: Vec<_> = told
        .map(|it| (it.field.as_str(), it.old.as_str(), it.new.as_str()))
        .collect();
    assert_eq!(told, [("Amount", "€5.00", "€6.00"), ("Note", "1", "x")]);
    let options = check.sheets.iter().map(|it| it.columns[3].options.clone());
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
    let wanted = ["No.", "Customer", "Amount", "Due", "Paid", "State", "Note"];
    assert_eq!(fields, wanted);
    let database = desk.w.database(&table).unwrap().unwrap();
    let options = database.fields[5].options.iter();
    let options: Vec<&str> = options.map(|it| it.name.as_str()).collect();
    assert_eq!(options, ["Open", "Late", "Lost"]);
    desk.w.undo(&owner()).unwrap().unwrap();
    assert_eq!(desk.rows(&table), before);
}

#[test]
fn a_cell_of_ten_megabytes_is_checked_at_once() {
    let prose = "Tuesday to Thursday, ".repeat(500_000);
    let text = format!("Name,Text\nA,\"{prose}\"\nB,b\nC,c\n");
    let mut desk = desk(&[("Notes.csv", &text)]);
    let start = std::time::Instant::now();
    let check = desk.check();
    let took = start.elapsed();
    assert!(took.as_secs() < 5, "{took:?}");
    let column = &check.sheets[0].columns[1];
    assert_eq!(column.kind.kind, FieldKind::Text);
    assert!(column.samples[0].len() < 1_000);
}

fn german() -> Region {
    Region {
        decimal: ',',
        group: '.',
        day_first: true,
        currency: "EUR".into(),
        language: "de".into(),
        months: Vec::new(),
    }
}

#[test]
fn values_of_known_rows_tell_which_way_a_column_reads() {
    let weights = "Name,Weight\nA,1.234\nB,2.375\nC,5.5\n";
    let mut desk = desk(&[("Parts.csv", weights)]);
    desk.import();
    let table = desk.table("Parts");
    let read = |desk: &mut Desk, text: &str| {
        desk.aim(&table, text);
        let (import, choices) = (&mut desk.import, &desk.choices);
        let check = desk.w.check_import(import, None, choices, &german());
        check.unwrap().sheets.remove(0)
    };
    let sheet = read(&mut desk, "Name,Weight\nA,1.234\nB,2.375\nD,3.125\n");
    let weight = &sheet.columns[1];
    assert_eq!((weight.decimal, weight.kind.unsure), ('.', false));
    assert_eq!((sheet.new, sheet.changed, sheet.same), (1, 0, 2));
    let sheet = read(&mut desk, "Name,Weight\nA,1.250\nB,2.500\n");
    let weight = &sheet.columns[1];
    assert_eq!((weight.decimal, weight.kind.unsure), (',', true));
    desk.column(
        0,
        1,
        ColumnChoice {
            turned: true,
            ..ColumnChoice::default()
        },
    );
    let (import, choices) = (&mut desk.import, &desk.choices);
    let check = desk.w.check_import(import, None, choices, &german());
    let weight = check.unwrap().sheets[0].columns[1].clone();
    assert_eq!((weight.decimal, weight.kind.unsure), ('.', true));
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
    assert_eq!(days[3..], ["2026-04-13", "2026-04-03"]);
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
fn a_page_made_by_an_import_is_found_by_its_title() {
    let mut desk = desk(&[("Invoices.csv", INVOICES)]);
    desk.import();
    let (told, _) = desk
        .w
        .cli(owner(), "pages", serde_json::json!({"search": "Invoices"}))
        .unwrap();
    assert!(told.to_string().contains("Invoices"), "{told}");
}

#[test]
fn a_link_to_a_file_that_is_left_out_counts_as_not_chosen() {
    let files = [("Customers.csv", CUSTOMERS), ("Invoices.csv", INVOICES)];
    let mut desk = desk(&files);
    let customers = desk.check().sheets[0].id.clone();
    let link = FoundKind {
        table: BlockId::parse(&customers),
        ..FieldKind::Link.into()
    };
    let chosen = ColumnChoice {
        kind: Some(link),
        ..ColumnChoice::default()
    };
    desk.column(1, 1, chosen);
    let kind = |desk: &mut Desk| desk.check().sheets[1].columns[1].kind.kind;
    assert_eq!(kind(&mut desk), FieldKind::Link);
    desk.choices.sheets[0].skip = true;
    assert_eq!(kind(&mut desk), FieldKind::Text);
    desk.import();
    let invoices = desk.table("Invoices");
    assert_eq!(desk.rows(&invoices).len(), 3);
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
    let text = format!("No.;ID;Amount\nINV-X;{};7\n;;8\n", ids[1]);
    desk.aim(&table, &text);
    let sheet = desk.check().sheets.remove(0);
    let id = desk.field(&table, "ID");
    assert_eq!(sheet.same_by, Some(id));
    assert_eq!((sheet.new, sheet.changed, sheet.unnamed), (1, 1, 1));
    desk.import();
    assert_eq!(
        desk.texts(&table, "No."),
        ["INV-201", "INV-X", "INV-203", ""]
    );
    assert_eq!(desk.texts(&table, "ID").len(), 4);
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
    let known = row(&mut desk.w, &customers);
    set_cell(
        &mut desk.w,
        &customers,
        &known,
        &name,
        Cell::Text("Lopez".into()),
    );
    let client = field(&mut desk.w, &table, "Client", FieldKind::Link);
    let link = Mutation::SetFieldLink {
        block: table.clone(),
        field: client,
        table: Some(customers.clone()),
    };
    apply(&mut desk.w, link).unwrap();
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
}

#[test]
fn automations_start_only_when_told_to() {
    for starts in [false, true] {
        let (mut desk, table) = invoices();
        let log = table_in_area(&mut desk.w, &desk.area.clone(), "Log");
        let setup = AutomationSetup {
            name: "Log it".into(),
            trigger: Some(Trigger::RowAdded(table.clone())),
            conditions: Vec::new(),
            steps: vec![
                Step::AddRow {
                    table: log.clone(),
                    cells: Vec::new(),
                }
                .into(),
            ],
            outside: false,
        };
        let create = Mutation::CreateAutomation {
            setup: Box::new(setup),
        };
        apply(&mut desk.w, create).unwrap();
        desk.aim(&table, "No.\nINV-201\nINV-7\nINV-8\n");
        desk.choices.sheets[0].same = Some(SameRows::By(desk.field(&table, "No.")));
        desk.choices.starts = starts;
        let check = desk.check();
        let [would] = check.automations.as_slice() else {
            panic!("{check:?}")
        };
        assert_eq!(
            (would.name.as_str(), would.rows, would.at_most),
            ("Log it", 2, false)
        );
        desk.import();
        assert_eq!(desk.rows(&log).len(), if starts { 2 } else { 0 });
    }
}

#[test]
fn an_automation_that_changes_rows_stays_on_through_an_import_and_its_undo() {
    for starts in [false, true] {
        let (mut desk, table) = invoices();
        let state = field(&mut desk.w, &table, "State", FieldKind::Select);
        let open = option(&mut desk.w, &table, &state, "Open");
        let amount = desk.field(&table, "Amount");
        let change = ChangeRows {
            table: table.clone(),
            filters: vec![Filter {
                field: state,
                matches: Match::Is(Cell::Select(open)),
            }],
            cells: vec![(amount, CellChange::Set(CellInput::Value(Cell::Number(0.0))))],
        };
        let setup = AutomationSetup {
            name: "Clear open ones".into(),
            trigger: Some(Trigger::RowAdded(table.clone())),
            conditions: Vec::new(),
            steps: vec![Step::ChangeRows(Box::new(change)).into()],
            outside: false,
        };
        let create = Mutation::CreateAutomation {
            setup: Box::new(setup),
        };
        apply(&mut desk.w, create).unwrap();
        let kept = desk.w.automations().unwrap();
        assert!(kept[0].on);
        let before = desk.rows(&table);
        let text = "No.,State,Amount,Note\nINV-201,Late,a lot,x\nINV-7,Open,5,y\n";
        desk.aim(&table, text);
        desk.choices.starts = starts;
        assert_eq!(desk.check().automations.len(), 1);
        desk.import();
        assert_eq!(desk.texts(&table, "State")[0], "Late");
        let paid = if starts { 0.0 } else { 5.0 };
        assert_eq!(
            desk.column_of(&table, "Amount")[3],
            Some(Cell::Number(paid))
        );
        let after = desk.w.automations().unwrap().remove(0);
        assert!(after.on && after.attention.is_none());
        assert_eq!(after.setup, kept[0].setup);
        if !starts {
            desk.w.undo(&owner()).unwrap().unwrap();
            assert_eq!(desk.rows(&table), before);
            assert_eq!(desk.w.automations().unwrap(), kept);
        }
    }
}

#[test]
fn a_table_that_changed_since_the_check_is_checked_again() {
    let (mut desk, table) = invoices();
    desk.aim(&table, "No.;Amount\nINV-201;5\nINV-202;6\n");
    let checked = desk.check().digest;
    let rows = desk.rows(&table);
    let amount = desk.field(&table, "Amount");
    set_cell(&mut desk.w, &table, &rows[0].id, &amount, Cell::Number(5.0));
    let before = desk.rows(&table);
    let Imported::Changed(again) = desk.import_checked(&checked) else {
        panic!("asks again")
    };
    assert_eq!((again.sheets[0].changed, again.sheets[0].same), (1, 1));
    assert_eq!(desk.rows(&table), before);
    applied(&desk.import_checked(&again.digest));
}

#[test]
fn a_file_too_long_or_without_rows_says_so_and_nothing_is_written() {
    for (first, fits) in [("7", false), ("No.", true)] {
        let numbers = format!("{first}{}", "\n7".repeat(20_000));
        let check = desk(&[("log.csv", &numbers)]).check();
        assert_eq!((check.sheets[0].total, check.fits), (20_001, fits));
        assert_eq!(check.rows, if fits { 20_000 } else { 0 });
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
    let refused = long.w.import_tables(
        (owner(), Origin::Ui),
        &mut long.import,
        (long.place.as_ref(), &long.choices),
        (&region(), &check.digest),
        None,
    );
    assert!(matches!(refused, Err(Error::Limit(_))), "{refused:?}");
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
fn a_canceled_import_leaves_nothing_behind_and_can_be_done_again() {
    let mut desk = desk(&[("Invoices.csv", INVOICES), ("Customers.csv", CUSTOMERS)]);
    let digest = desk.check().digest;
    let before = desk.w.history(None, 100).unwrap().len();
    let progress = ImportProgress::default();
    progress.cancel();
    let canceled = desk.w.import_tables(
        (owner(), Origin::Ui),
        &mut desk.import,
        (desk.place.as_ref(), &desk.choices),
        (&region(), &digest),
        Some(&progress),
    );
    assert!(matches!(canceled, Err(Error::Canceled)), "{canceled:?}");
    assert!(desk.w.pages(&desk.area.clone()).unwrap().is_empty());
    assert_eq!(table_id_of(&mut desk.w, "Invoices"), None);
    assert_eq!(desk.w.history(None, 100).unwrap().len(), before);
    let progress = ImportProgress::default();
    let done = desk.w.import_tables(
        (owner(), Origin::Ui),
        &mut desk.import,
        (desk.place.as_ref(), &desk.choices),
        (&region(), &digest),
        Some(&progress),
    );
    applied(&done.unwrap());
    assert_eq!(progress.rows(), (6, 6));
    let table = desk.table("Invoices");
    assert_eq!(desk.rows(&table).len(), 3);
}
