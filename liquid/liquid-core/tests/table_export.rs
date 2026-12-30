use crate::common;

use common::*;
use liquid_core::{
    AreaId, BlockId, Cell, Error, FieldId, FieldKind, ImportPlace, ImportedFile, Mutation,
    NumberFormat, NumberStyle, Origin, Permission, Region, TableExport, TableImport, read_csv,
};

struct Desk {
    w: Workspace,
    area: AreaId,
    table: BlockId,
}

fn desk() -> Desk {
    let mut w = workspace();
    let area = area(&mut w, "Office");
    let table = table_in_area(&mut w, &area, "Invoices");
    Desk { w, area, table }
}

impl Desk {
    fn title(&mut self) -> FieldId {
        let database = self.w.database(&self.table).unwrap().unwrap();
        database.title().unwrap().id.clone()
    }

    fn field(&mut self, name: &str, kind: FieldKind) -> FieldId {
        field(&mut self.w, &self.table, name, kind)
    }

    fn format(&mut self, field: &FieldId, style: NumberStyle, decimals: Option<u8>) {
        let format = Mutation::SetFieldFormat {
            block: self.table.clone(),
            field: field.clone(),
            format: NumberFormat {
                style,
                decimals,
                thousands: true,
            },
        };
        apply(&mut self.w, format).unwrap();
    }

    fn row(&mut self, cells: &[(&FieldId, Cell)]) -> liquid_core::RowId {
        let row = row(&mut self.w, &self.table);
        for (field, cell) in cells {
            set_cell(&mut self.w, &self.table, &row, field, cell.clone());
        }
        row
    }

    fn whole(&mut self) -> TableExport {
        let (range, names) = self.w.whole_table(&self.table).unwrap();
        let owner = Permission::Owner;
        self.w.export_cells(&owner, &range, &names).unwrap()
    }

    fn lines(&mut self) -> Vec<Vec<String>> {
        read_csv(self.whole().text.as_bytes(), Some(','), 100).rows
    }
}

fn text(text: &str) -> Cell {
    Cell::Text(text.into())
}

fn region() -> Region {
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
fn values_are_written_the_same_way_in_every_language() {
    let mut desk = desk();
    let name = desk.title();
    let euro = desk.field("Amount", FieldKind::Number);
    desk.format(&euro, NumberStyle::Currency("EUR".into()), None);
    let share = desk.field("Share", FieldKind::Number);
    desk.format(&share, NumberStyle::Percent, Some(0));
    let short = desk.field("Short", FieldKind::Number);
    desk.format(&short, NumberStyle::Plain, Some(1));
    let due = desk.field("Due", FieldKind::Date);
    let paid = desk.field("Paid", FieldKind::Checkbox);
    let double = desk.field("Double", FieldKind::Formula);
    let formula = Mutation::SetFieldFormula {
        block: desk.table.clone(),
        field: double,
        formula: format!("{{{euro}}} * 3"),
    };
    apply(&mut desk.w, formula).unwrap();
    desk.field("Do it", FieldKind::Button);
    desk.row(&[
        (&name, text("A, \"b\"")),
        (&euro, Cell::Number(1240.0)),
        (&share, Cell::Number(0.125)),
        (&short, Cell::Number(2.25)),
        (&due, Cell::Date("2026-04-03".into())),
        (&paid, Cell::Checkbox(true)),
    ]);
    desk.row(&[(&euro, Cell::Number(-0.1)), (&paid, Cell::Checkbox(false))]);
    let export = desk.whole();
    assert_eq!(
        export.text,
        "\u{feff}Name,Amount,Share,Short,Due,Paid,Double\r\n\
        \"A, \"\"b\"\"\",1240.00,0.125,2.25,2026-04-03,true,3720\r\n\
        ,-0.10,,,,false,-0.3\r\n"
    );
    assert_eq!((export.rows, export.fields), (2, 7));
    let (range, names) = desk.w.whole_table(&desk.table).unwrap();
    let owner = Permission::Owner;
    let few = desk.w.export_cells(&owner, &range, &names[..1]);
    assert!(matches!(few, Err(Error::OutOfRange)), "{few:?}");
}

#[test]
fn a_text_excel_would_run_gets_an_apostrophe_that_the_import_takes_off() {
    let mut desk = desk();
    let name = desk.title();
    let texts = [
        "=HYPERLINK(\"http://x\")",
        "@SUM(A1)",
        "-2+3",
        "\t=1",
        "＝1+1",
        "'=1",
        "'+43 660",
        "Ana;=cmd|' /C calc'!A0",
        "Ana\n=SUM(A1)",
        "Ana;'=SUM(A1)",
        "+43 (660) 12-3",
        "-5,50",
        "- milk\n- bread",
        "'n Abend",
    ];
    for shown in texts {
        desk.row(&[(&name, text(shown))]);
    }
    let export = desk.whole().text;
    for (at, line) in [
        "\"'=HYPERLINK(\"\"http://x\"\")\"",
        "'@SUM(A1)",
        "'-2+3",
        "\"'\t=1\"",
        "'＝1+1",
        "''=1",
        "''+43 660",
        "\"Ana;'=cmd|' /C calc'!A0\"",
        "\"Ana\n'=SUM(A1)\"",
        "\"Ana;''=SUM(A1)\"",
        "+43 (660) 12-3",
        "\"-5,50\"",
        "\"'- milk\n- bread\"",
        "'n Abend",
    ]
    .into_iter()
    .enumerate()
    {
        let line = format!("\r\n{line}\r\n");
        assert!(export.contains(&line), "{at}: {line:?} in {export:?}");
    }
    let read: Vec<String> = desk
        .lines()
        .into_iter()
        .skip(1)
        .map(|mut row| row.remove(0))
        .collect();
    assert_eq!(read, texts);
}

#[test]
fn an_export_that_comes_back_changes_nothing() {
    let mut desk = desk();
    let name = desk.title();
    let euro = desk.field("Amount", FieldKind::Number);
    desk.format(&euro, NumberStyle::Currency("EUR".into()), None);
    let share = desk.field("Share", FieldKind::Number);
    desk.format(&share, NumberStyle::Percent, None);
    let due = desk.field("Due", FieldKind::Date);
    let paid = desk.field("Paid", FieldKind::Checkbox);
    let state = desk.field("State", FieldKind::Select);
    let options = ["Open", "a;b"].map(|it| option(&mut desk.w, &desk.table, &state, it));
    for at in 0..8 {
        desk.row(&[
            (&name, text(&format!("=Row; {at}"))),
            (&euro, Cell::Number(f64::from(at) * 1234.5)),
            (&share, Cell::Number(f64::from(at) / 8.0)),
            (&due, Cell::Date(format!("2026-04-0{}", at + 1))),
            (&paid, Cell::Checkbox(at % 2 == 0)),
            (&state, Cell::Select(options[at as usize % 2].clone())),
        ]);
    }
    let export = desk.whole().text;
    let file = || ImportedFile {
        name: "Invoices.csv".into(),
        bytes: export.clone().into_bytes(),
    };
    let import = TableImport::of(vec![file()]).unwrap();
    let mut choices = import.by_name(Some(desk.table.clone()));
    choices.sheets[0].same = None;
    let check = desk.w.check_import(&import, None, &choices, &region());
    let sheet = check.unwrap().sheets.remove(0);
    assert_eq!(
        (sheet.new, sheet.changed, sheet.same),
        (0, 0, 8),
        "{sheet:?}"
    );
    assert_eq!((sheet.separator, sheet.others.len()), (Some(','), 0));

    let place = ImportPlace::Area {
        area: desk.area.clone(),
        parent: None,
    };
    let done = desk.w.import_tables(
        (owner(), Origin::Ui),
        &import,
        (Some(&place), &import.by_name(None)),
        &region(),
        None,
    );
    let tables = done.unwrap().tables;
    let before = desk.lines();
    desk.table = tables[0].table.clone();
    assert_eq!(desk.lines(), before);
}

#[test]
fn a_file_held_by_two_rows_counts_once() {
    let mut desk = desk();
    let papers = desk.field("Papers", FieldKind::File);
    let held = Cell::Files(vec![file(&mut desk.w, "a.pdf")]);
    desk.row(&[(&papers, held.clone())]);
    desk.row(&[(&papers, held)]);
    assert_eq!(desk.whole().files, 1);
}

#[test]
fn a_linked_name_with_a_comma_is_written_in_quotes() {
    let mut desk = desk();
    let name = desk.title();
    let who = desk.field("Who", FieldKind::Link);
    set_field_link(&mut desk.w, &desk.table, &who, &desk.table);
    let linked = ["Lopez, Ana", "Maier"].map(|named| desk.row(&[(&name, text(named))]));
    desk.row(&[(&who, Cell::Links(linked.to_vec()))]);
    assert_eq!(desk.lines()[3][1], "\"Lopez, Ana\", Maier");
}
