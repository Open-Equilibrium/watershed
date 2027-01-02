use crate::common;

use common::*;
use liquid_core::{
    AreaId, BlockId, Cell, Error, FieldId, FieldKind, ImportPlace, ImportedFile, Mutation,
    NumberFormat, NumberStyle, Origin, Permission, TableExport, TableImport, read_csv,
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
    let formula = formula_change(&desk.table, &double, &format!("{{{euro}}} * 3"));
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
    let zone = if liquid_core::device_zone() == "Pacific/Auckland" {
        "UTC"
    } else {
        "Pacific/Auckland"
    };
    for at in 0..8 {
        let mut day = format!("2026-04-0{}", at + 1);
        if at == 0 {
            day.push_str(&format!("T10:00[{zone}]"));
        }
        desk.row(&[
            (&name, text(&format!("=Row; {at}"))),
            (&euro, Cell::Number(f64::from(at) * 1234.5)),
            (&share, Cell::Number(f64::from(at) / 8.0)),
            (&due, Cell::Date(day)),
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
    let check = desk.w.check_import(&import, None, &choices, &german());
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
        &german(),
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

#[test]
fn joined_exports_identify_the_table_of_each_row() {
    let mut desk = desk();
    let title = desk.title();
    desk.row(&[(&title, text("Same"))]);
    let (mut range, mut names) = desk.w.whole_table(&desk.table).unwrap();
    let other = table_in_area(&mut desk.w, &desk.area, "Receipts");
    row(&mut desk.w, &other);
    let (second, _) = desk.w.whole_table(&other).unwrap();
    range.tables.extend(second.tables);
    range.rows.push(liquid_core::RangeRow {
        table: 1,
        row: second.rows[0].row.clone(),
    });
    let hidden = desk
        .w
        .export_cells(&Permission::Owner, &range, &names)
        .unwrap();
    assert_eq!(hidden.fields, names.len());
    for table in &mut range.tables {
        table.fields.insert(1, None);
    }
    names.insert(1, "Table".into());
    let mut part = || desk.w.export_part(&Permission::Owner, &range).unwrap();
    let csv = part()
        .write(&range, &names, liquid_core::ExportFormat::Csv)
        .unwrap()
        .0;
    assert_eq!(csv.fields, names.len());
    let lines = read_csv(csv.text.as_bytes(), Some(','), 10).rows;
    assert!(lines[1].contains(&"Invoices".into()));
    assert!(lines[2].contains(&"Receipts".into()));
    let book = part()
        .write(
            &range,
            &names,
            liquid_core::ExportFormat::Excel("All".into()),
        )
        .unwrap()
        .1
        .unwrap();
    let xml = sheet(&book, "xl/worksheets/sheet1.xml");
    assert!(xml.contains("Invoices") && xml.contains("Receipts"));
    for table in &mut range.tables {
        table.fields[1] = Some(FieldId::parse("00000000000000000000000000000001").unwrap());
    }
    for headers in [Some(names.as_slice()), None] {
        let copy = desk.w.copy_cells(&range, headers, &region()).unwrap();
        for source in ["Invoices", "Receipts"] {
            assert!(copy.text.as_ref().unwrap().contains(source));
            assert!(copy.html.as_ref().unwrap().contains(source));
        }
    }
}

#[test]
fn workbook_keeps_untrusted_text_inert_and_dates_civil() {
    let mut desk = desk();
    let title = desk.title();
    let date = desk.field("Date", FieldKind::Date);
    let paid = desk.field("Paid", FieldKind::Checkbox);
    let amount = desk.field("Amount", FieldKind::Number);
    desk.format(&amount, NumberStyle::Currency("EUR".into()), Some(2));
    let rate = desk.field("Rate", FieldKind::Number);
    desk.format(&rate, NumberStyle::Percent, Some(1));
    for day in [
        "1899-12-31",
        "1900-02-28",
        "1900-03-01",
        "2024-01-01T00:15[Asia/Tokyo]",
    ] {
        desk.row(&[
            (&title, text("=1+1<&_x0041_😀שלום")),
            (&date, Cell::Date(day.into())),
            (&amount, Cell::Number(1240.25)),
            (&rate, Cell::Number(0.125)),
            (&paid, Cell::Checkbox(true)),
        ]);
    }
    desk.row(&[(&title, text("Open"))]);
    let (range, names) = desk.w.whole_table(&desk.table).unwrap();
    let bytes = desk
        .w
        .export_part(&Permission::Owner, &range)
        .unwrap()
        .write(
            &range,
            &names,
            liquid_core::ExportFormat::Excel("'a/b'".into()),
        )
        .unwrap()
        .1
        .unwrap();
    let xml = sheet(&bytes, "xl/worksheets/sheet1.xml");
    let styles = sheet(&bytes, "xl/styles.xml");
    assert!(styles.contains("EUR") && styles.contains("0.0%"));
    assert!(xml.contains("<v>1240.25</v>") && xml.contains("<v>0.125</v>"));
    assert!(xml.contains("1899-12-31"));
    assert!(!xml.contains("<f>") && !xml.contains(r#""preserve"></t>"#));
    let quoted =
        r#" s="2" t="inlineStr"><is><t xml:space="preserve">=1+1&lt;&amp;_x005F_x0041_😀שלום"#;
    assert!(xml.contains(quoted) && styles.contains("quotePrefix"));
    for serial in ["59", "61", "45292.010416666"] {
        assert!(xml.contains(&format!("<v>{serial}")), "{xml}");
    }
    assert!(xml.contains("t=\"b\"><v>1</v>"));
    assert!(sheet(&bytes, "xl/workbook.xml").contains("name=\"a-b\""));
}

fn sheet(mut bytes: &[u8], name: &str) -> String {
    use std::io::Read;
    while bytes.starts_with(b"PK\x03\x04") {
        let size = u32::from_le_bytes(bytes[18..22].try_into().unwrap()) as usize;
        let length = usize::from(u16::from_le_bytes(bytes[26..28].try_into().unwrap()));
        let start = 30 + length;
        if &bytes[30..start] == name.as_bytes() {
            let mut xml = String::new();
            flate2::read::DeflateDecoder::new(&bytes[start..start + size])
                .read_to_string(&mut xml)
                .unwrap();
            return xml;
        }
        bytes = &bytes[start + size..];
    }
    panic!("missing {name}")
}

#[test]
fn workbook_refuses_numbers_outside_excel_storage() {
    let mut desk = desk();
    let amount = desk.field("Amount", FieldKind::Number);
    desk.row(&[(&amount, Cell::Number(1e-310))]);
    desk.row(&[(&amount, Cell::Number(1e308))]);
    let (mut range, names) = desk.w.whole_table(&desk.table).unwrap();
    for row in std::mem::take(&mut range.rows) {
        range.rows = vec![row];
        let result = desk
            .w
            .export_part(&Permission::Owner, &range)
            .unwrap()
            .write(
                &range,
                &names,
                liquid_core::ExportFormat::Excel("Orders".into()),
            );
        assert!(result.is_err_and(|reason| reason.contains("CSV")));
    }
}

#[test]
fn tiny_automatic_numbers_do_not_display_as_zero() {
    let mut desk = desk();
    let amount = desk.field("Amount", FieldKind::Number);
    desk.row(&[(&amount, Cell::Number(1e-17))]);
    let (range, names) = desk.w.whole_table(&desk.table).unwrap();
    let (_, bytes) = desk
        .w
        .export_part(&Permission::Owner, &range)
        .unwrap()
        .write(
            &range,
            &names,
            liquid_core::ExportFormat::Excel("Orders".into()),
        )
        .unwrap();
    let bytes = bytes.unwrap();
    let xml = sheet(&bytes, "xl/worksheets/sheet1.xml");
    assert!(xml.contains(r#"<c r="B2" s="3"><v>0.00000000000000001</v></c>"#));
    assert!(sheet(&bytes, "xl/styles.xml").contains("E+00"));
}

#[test]
fn workbook_omits_a_link_to_an_unreadable_table() {
    let mut desk = desk();
    let (other, title) = titled_table(&mut desk.w, &desk.area, "Private");
    let hidden = filled_row(&mut desk.w, &other, &title, text("Withheld"));
    let who = desk.field("Customer", FieldKind::Link);
    set_field_link(&mut desk.w, &desk.table, &who, &other);
    desk.row(&[(&who, Cell::Links(vec![hidden]))]);
    let grants = vec![grant(liquid_core::Target::Table(desk.table.clone()), EDIT)];
    let reader = Permission::Role(role(&mut desk.w, grants, Vec::new()));
    let (range, names) = desk.w.whole_table(&desk.table).unwrap();
    let (_, bytes) = desk
        .w
        .export_part(&reader, &range)
        .unwrap()
        .write(
            &range,
            &names,
            liquid_core::ExportFormat::Excel("Orders".into()),
        )
        .unwrap();
    let xml = sheet(&bytes.unwrap(), "xl/worksheets/sheet1.xml");
    assert!(!xml.contains("Customer") && !xml.contains("Withheld"));
}

#[test]
fn no_exportable_columns_omit_widths() {
    let mut desk = desk();
    let button = desk.field("Do it", FieldKind::Button);
    let (mut range, _) = desk.w.whole_table(&desk.table).unwrap();
    range.tables[0].fields = vec![Some(button)];
    let (_, bytes) = desk
        .w
        .export_part(&Permission::Owner, &range)
        .unwrap()
        .write(
            &range,
            &["Do it".into()],
            liquid_core::ExportFormat::Excel("Orders".into()),
        )
        .unwrap();
    let xml = sheet(&bytes.unwrap(), "xl/worksheets/sheet1.xml");
    assert!(!xml.contains("<cols>") && xml.contains("<sheetData>"));
}

#[test]
fn csv_keeps_a_single_empty_field() {
    let mut d = desk();
    let title = d.title();
    d.row(&[(&title, text("First"))]);
    d.row(&[]);
    d.row(&[(&title, text("Last"))]);
    let csv = d.whole();
    assert_eq!(csv.rows, 3);
    assert_eq!(
        &read_csv(csv.text.as_bytes(), None, 10).rows[1..],
        [["First"], [""], ["Last"]]
    );
}

#[test]
fn clipboard_uses_excel_days_before_march_1900() {
    let mut d = desk();
    let date = d.field("Date", FieldKind::Date);
    for day in ["1900-03-01", "1900-02-28"] {
        d.row(&[(&date, Cell::Date(day.into()))]);
    }
    let (range, _) = d.w.whole_table(&d.table).unwrap();
    let copy = d.w.copy_cells(&range, None, &region()).unwrap();
    let html = copy.html.unwrap();
    assert!(html.contains("x:num=\"61\""));
    assert!(html.contains("x:num=\"59\""));
    assert!(html.contains(r#""3":60}"#));
}
