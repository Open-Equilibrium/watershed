#![allow(clippy::unwrap_used)]

mod common;

use common::*;
use liquid_core::{
    Answers, AreaId, BlockId, Cell, CellRange, Clipboard, Created, Error, FieldChange, FieldId,
    FieldKind, Limit, MAX_PASTED_BYTES, MAX_PASTED_CELLS, MAX_PASTED_ROWS, Misfit, Mutation,
    NumberFormat, NumberStyle, Paste, PasteAnswer, PasteReport, PasteTarget, Pasted, Question,
    RangeRow, RangeTable, Region, RowChange, RowId, TableChange,
};

struct Sheet {
    w: Workspace,
    area: AreaId,
    table: BlockId,
    fields: Vec<FieldId>,
    rows: Vec<RowId>,
}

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

fn copied(text: &str) -> Clipboard {
    Clipboard {
        text: Some(text.into()),
        ..Clipboard::default()
    }
}

fn sheet(fields: &[(&str, FieldKind)], rows: usize) -> Sheet {
    let mut w = workspace();
    let area = area(&mut w, "Private");
    let table = table_in_area(&mut w, &area, "Invoices");
    let mut ids = vec![w.database(&table).unwrap().unwrap().fields[0].id.clone()];
    ids.extend(
        fields
            .iter()
            .map(|(name, kind)| field(&mut w, &table, name, *kind)),
    );
    let rows = (0..rows).map(|_| row(&mut w, &table)).collect();
    Sheet {
        w,
        area,
        table,
        fields: ids,
        rows,
    }
}

impl Sheet {
    fn target(&self, row: usize, field: usize) -> PasteTarget {
        let rows = self.rows[row..].iter().map(|row| RangeRow {
            table: 0,
            row: row.clone(),
        });
        PasteTarget {
            range: CellRange {
                tables: vec![RangeTable {
                    table: self.table.clone(),
                    fields: self.fields[field..].iter().cloned().map(Some).collect(),
                }],
                rows: rows.collect(),
            },
            height: 1,
            width: 1,
            grows: true,
            fill: Vec::new(),
        }
    }

    fn paste(
        &mut self,
        target: PasteTarget,
        clipboard: Clipboard,
        answers: Option<Answers>,
    ) -> Pasted {
        let paste = Paste {
            clipboard,
            target,
            region: region(),
            answers,
        };
        self.w
            .paste_cells(owner(), liquid_core::Origin::Ui, &paste)
            .unwrap()
    }

    fn written(&mut self, target: PasteTarget, text: &str) -> PasteReport {
        match self.paste(target, copied(text), None) {
            Pasted::Written(report) => *report,
            asked => panic!("{asked:?}"),
        }
    }

    fn asked(&mut self, target: PasteTarget, text: &str) -> (String, Vec<Question>) {
        match self.paste(target, copied(text), None) {
            Pasted::Asked {
                asked, questions, ..
            } => (asked, questions),
            written => panic!("{written:?}"),
        }
    }

    fn answered(
        &mut self,
        target: PasteTarget,
        text: &str,
        answers: Vec<PasteAnswer>,
    ) -> PasteReport {
        let (asked, _) = self.asked(target.clone(), text);
        match self.paste(target, copied(text), Some(Answers { asked, answers })) {
            Pasted::Written(report) => *report,
            asked => panic!("{asked:?}"),
        }
    }

    fn set(&mut self, row: usize, field: usize, value: Cell) {
        let (row, field) = (self.rows[row].clone(), self.fields[field].clone());
        set_cell(&mut self.w, &self.table, &row, &field, value);
    }

    fn link(&mut self, field: usize, target: &BlockId) {
        let link = Mutation::SetFieldLink {
            block: self.table.clone(),
            field: self.fields[field].clone(),
            table: Some(target.clone()),
        };
        apply(&mut self.w, link).unwrap();
    }

    fn customers(&mut self, names: &[&str]) -> (BlockId, FieldId, Vec<RowId>) {
        let area = self.area.clone();
        let table = table_in_area(&mut self.w, &area, "Customers");
        let name = self.w.database(&table).unwrap().unwrap().fields[0]
            .id
            .clone();
        let rows = names.iter().map(|text| {
            let added = row(&mut self.w, &table);
            let text = Cell::Text((*text).into());
            set_cell(&mut self.w, &table, &added, &name, text);
            added
        });
        let rows = rows.collect();
        (table, name, rows)
    }

    fn texts(&mut self) -> Vec<Vec<String>> {
        texts_of(&mut self.w, &self.table)
    }

    fn names(&mut self) -> Vec<(String, FieldKind)> {
        let fields = self.w.database(&self.table).unwrap().unwrap().fields;
        fields.into_iter().map(|it| (it.name, it.kind)).collect()
    }
}

fn texts_of(w: &mut Workspace, table: &BlockId) -> Vec<Vec<String>> {
    let fields = w.database(table).unwrap().unwrap().fields;
    let rows = w.rows(table, &all()).unwrap().rows;
    let text = |row: &liquid_core::Row, field: &liquid_core::Field| {
        if let Some((_, linked)) = row.links.iter().find(|(id, _)| *id == field.id) {
            let names: Vec<&str> = linked.iter().map(|row| row.name.as_str()).collect();
            return names.join(" + ");
        }
        match row.cell(&field.id) {
            None | Some(Cell::Empty) => String::new(),
            Some(Cell::Text(text) | Cell::Date(text)) => text.clone(),
            Some(Cell::Number(number)) => number.to_string(),
            Some(Cell::Checkbox(ticked)) => ticked.to_string(),
            Some(Cell::Select(id)) => name_of(field, id),
            Some(Cell::Options(ids)) => {
                let names: Vec<String> = ids.iter().map(|id| name_of(field, id)).collect();
                names.join(" + ")
            }
            Some(other) => format!("{other:?}"),
        }
    };
    rows.iter()
        .map(|row| fields.iter().map(|field| text(row, field)).collect())
        .collect()
}

fn name_of(field: &liquid_core::Field, id: &liquid_core::OptionId) -> String {
    let option = field.options.iter().find(|option| option.id == *id);
    option.unwrap().name.clone()
}

#[test]
fn a_block_fills_the_rows_adds_the_missing_ones_and_goes_back_in_one_step() {
    let mut s = sheet(
        &[
            ("Amount", FieldKind::Number),
            ("Due", FieldKind::Date),
            ("Status", FieldKind::Select),
        ],
        2,
    );
    option(&mut s.w, &s.table, &s.fields[3], "Paid");
    s.set(1, 0, Cell::Text("Nordwind".into()));
    let before = (s.texts(), s.w.database(&s.table).unwrap());
    let report = s.written(
        s.target(1, 0),
        "Nordwind\t2,050\t02.05.2026\tpaid\tPaid by card\n\
         Aster\t135.5\t09.05.2026\tDisputed\tCall on Monday\n",
    );
    assert_eq!((report.rows, report.changed, report.added), (2, 1, 1));
    assert_eq!(report.fields, ["Column 5"]);
    assert_eq!(report.options, ["Disputed"]);
    assert_eq!(
        s.texts(),
        [
            ["", "", "", "", ""],
            ["Nordwind", "2050", "2026-05-02", "Paid", "Paid by card"],
            ["Aster", "135.5", "2026-05-09", "Disputed", "Call on Monday"],
        ]
    );
    s.w.undo(&owner()).unwrap().unwrap();
    assert_eq!((s.texts(), s.w.database(&s.table).unwrap()), before);
}

#[test]
fn one_value_fills_the_selection_and_a_block_repeats_only_when_it_fits_evenly() {
    let select = |s: &Sheet, height, width| PasteTarget {
        height,
        width,
        ..s.target(0, 0)
    };
    let cases: [(&str, usize, usize, [[&str; 2]; 4]); 5] = [
        ("a", 3, 2, [["a", "a"], ["a", "a"], ["a", "a"], ["", ""]]),
        ("a\nb", 4, 1, [["a", ""], ["b", ""], ["a", ""], ["b", ""]]),
        ("a\nb", 3, 1, [["a", ""], ["b", ""], ["", ""], ["", ""]]),
        ("a\tb", 3, 1, [["a", "b"], ["a", "b"], ["a", "b"], ["", ""]]),
        ("a\nb", 1, 1, [["a", ""], ["b", ""], ["", ""], ["", ""]]),
    ];
    for (text, height, width, shown) in cases {
        let mut s = sheet(&[("Note", FieldKind::Text)], 4);
        s.written(select(&s, height, width), text);
        assert_eq!(s.texts(), shown, "{text:?} into {height} × {width}");
    }
}

#[test]
fn cells_that_fill_themselves_stay_and_the_columns_beside_them_keep_their_place() {
    let mut s = sheet(
        &[
            ("Total", FieldKind::Formula),
            ("Do", FieldKind::Button),
            ("Agent", FieldKind::Agent),
            ("Note", FieldKind::Text),
        ],
        1,
    );
    let id = give_ids(&mut s.w, &s.table, "INV");
    s.fields.insert(0, id);
    let report = s.written(s.target(0, 0), "ABC-7\tAster\t=1+1\tgo\trobot\tkept\n");
    assert_eq!((report.changed, report.added), (1, 0));
    let row = s.w.rows(&s.table, &all()).unwrap().rows.remove(0);
    let text = |at: usize| row.cell(&s.fields[at]).cloned();
    assert_eq!(text(1), Some(Cell::Text("Aster".into())));
    assert_eq!(text(5), Some(Cell::Text("kept".into())));
    assert!(matches!(text(0), Some(Cell::Id(id)) if id.to_string() == "INV-1"));
    assert_eq!((text(2), text(3), text(4)), (None, None, None));
}

#[test]
fn text_that_looks_like_a_formula_stays_text() {
    let mut s = sheet(&[], 1);
    let report = s.written(s.target(0, 0), "=SUM(1,2)\t=1+1\n");
    assert_eq!(report.fields, ["Column 2"]);
    assert_eq!(s.texts(), [["=SUM(1,2)", "=1+1"]]);
    assert_eq!(s.names()[1].1, FieldKind::Text);
}

#[test]
fn only_the_named_rows_change_however_many_lie_between_them() {
    let mut s = sheet(&[], 4);
    for at in 0..4 {
        s.set(at, 0, Cell::Text("old".into()));
    }
    let mut target = s.target(0, 0);
    target.range.rows.retain(|row| row.row != s.rows[1]);
    target.range.rows.insert(1, target.range.rows[0].clone());
    s.written(target, "a\nb");
    assert_eq!(s.texts(), [["a"], ["old"], ["b"], ["old"]]);
    let gone = Mutation::RemoveRow {
        block: s.table.clone(),
        row: s.rows[3].clone(),
    };
    let target = s.target(2, 0);
    apply(&mut s.w, gone).unwrap();
    let paste = Paste {
        clipboard: copied("c\nd"),
        target,
        region: region(),
        answers: None,
    };
    let refused = s.w.paste_cells(owner(), liquid_core::Origin::Ui, &paste);
    assert_eq!(refused, Err(Error::NotFound));
    assert_eq!(s.texts(), [["a"], ["old"], ["b"]]);
}

#[test]
fn a_line_with_the_field_names_is_skipped_and_names_an_empty_table() {
    let mut s = sheet(&[("Amount", FieldKind::Number)], 1);
    let report = s.written(s.target(0, 0), "name\tAMOUNT\nAster\t5\n");
    assert!(report.names_skipped);
    assert_eq!(s.texts(), [["Aster", "5"]]);

    let mut s = sheet(&[], 0);
    let report = s.written(
        s.target(0, 0),
        "Day\tAmount\n2026-04-20\t5%\n2026-04-21\t7%\n",
    );
    assert_eq!((report.changed, report.added), (0, 2));
    assert_eq!(
        s.names(),
        [
            ("Day".into(), FieldKind::Date),
            ("Amount".into(), FieldKind::Number)
        ]
    );
    assert_eq!(s.texts(), [["2026-04-20", "0.05"], ["2026-04-21", "0.07"]]);

    let mut s = sheet(&[], 0);
    s.written(s.target(0, 0), "Aster\tVienna\nLopez\tGraz\n");
    assert_eq!(s.texts(), [["Aster", "Vienna"], ["Lopez", "Graz"]]);
}

#[test]
fn values_that_do_not_fit_are_asked_about_once_and_nothing_is_written_before() {
    let mut s = sheet(
        &[("Amount", FieldKind::Number), ("Due", FieldKind::Date)],
        2,
    );
    s.set(0, 1, Cell::Number(9.0));
    let before = s.texts();
    let text = "a\topen\t2026-01-01\nb\tca. 300\tsoon\nc\t5\t\nd\topen\t\n";
    let (_, questions) = s.asked(s.target(0, 0), text);
    let question = |field: &str, problem, count, examples: &[&str], as_text: &str| Question {
        field: field.into(),
        problem,
        count,
        examples: examples.iter().map(|&text| text.to_owned()).collect(),
        as_text: Some(as_text.into()),
    };
    assert_eq!(
        questions,
        [
            question(
                "Amount",
                Misfit::NoNumber,
                3,
                &["open", "ca. 300"],
                "Amount (text)"
            ),
            question("Due", Misfit::NoDate, 1, &["soon"], "Due (text)"),
        ]
    );
    assert_eq!(s.texts(), before);
    let answers = vec![PasteAnswer::AsText, PasteAnswer::Empty];
    let report = s.answered(s.target(0, 0), text, answers);
    assert_eq!(report.fields, ["Amount (text)"]);
    assert_eq!(
        s.texts(),
        [
            ["a", "", "2026-01-01", "open"],
            ["b", "", "", "ca. 300"],
            ["c", "5", "", ""],
            ["d", "", "", "open"],
        ]
    );
    s.w.undo(&owner()).unwrap().unwrap();
    assert_eq!(s.texts(), before);
}

#[test]
fn an_answer_counts_only_for_what_was_asked() {
    let mut s = sheet(&[("Amount", FieldKind::Number)], 2);
    let text = "a\topen";
    let changes: [fn(&mut Sheet); 3] = [
        |s| {
            let rename = Mutation::RenameField {
                block: s.table.clone(),
                field: s.fields[1].clone(),
                name: "Sum".into(),
            };
            apply(&mut s.w, rename).unwrap();
        },
        |s| {
            field(&mut s.w, &s.table, "Sum (text)", FieldKind::Text);
        },
        |s| {
            s.rows.remove(0);
        },
    ];
    for change in changes {
        let (asked, _) = s.asked(s.target(0, 0), text);
        change(&mut s);
        let before = s.texts();
        let answers = vec![PasteAnswer::AsText];
        let again = s.paste(
            s.target(0, 0),
            copied(text),
            Some(Answers {
                asked: asked.clone(),
                answers,
            }),
        );
        assert!(
            matches!(&again, Pasted::Asked { asked: now, .. } if *now != asked),
            "{again:?}"
        );
        assert_eq!(s.texts(), before);
    }
}

#[test]
fn a_link_finds_rows_by_name_or_id_and_asks_about_missing_and_double_names() {
    let mut s = sheet(&[("Customer", FieldKind::Link)], 1);
    let (customers, _, rows) = s.customers(&["Aster", "Miller", "Miller"]);
    give_ids(&mut s.w, &customers, "CUS");
    s.link(1, &customers);
    let report = s.written(s.target(0, 0), "a\tAster, CUS-3\n");
    assert_eq!(report.changed, 1);
    assert_eq!(s.texts(), [["a", "Aster + Miller"]]);
    let linked = |s: &mut Sheet| -> Vec<Option<Cell>> {
        let shown = s.w.rows(&s.table, &all()).unwrap().rows;
        let field = &s.fields[1];
        shown.iter().map(|row| row.cell(field).cloned()).collect()
    };
    let first = Cell::Links(vec![rows[0].clone(), rows[2].clone()]);
    assert_eq!(linked(&mut s), [Some(first.clone())]);

    let text = "a\tFjord\nb\tMiller\nc\tFjord, Aster, Lund\n";
    let (_, questions) = s.asked(s.target(0, 0), text);
    let labels = ["CUS-2, Miller", "CUS-3, Miller"].map(str::to_owned);
    let mut several: Vec<_> = rows[1..].iter().cloned().zip(labels).collect();
    several.sort();
    assert_eq!(
        questions[0].problem,
        Misfit::Missing {
            table: "Customers".into(),
            may_add: true
        }
    );
    assert_eq!((questions[0].count, &questions[0].as_text), (2, &None));
    assert_eq!(questions[0].examples, ["Fjord", "Lund"]);
    assert_eq!(questions[1].examples, ["Miller"]);
    assert_eq!(
        questions[1].problem,
        Misfit::Several {
            table: "Customers".into(),
            rows: several
        }
    );
    let answers = vec![PasteAnswer::AddRows, PasteAnswer::Row(rows[1].clone())];
    let report = s.answered(s.target(0, 0), text, answers);
    assert_eq!(report.linked, [("Customers".to_owned(), 2)]);
    assert_eq!(
        s.texts(),
        [
            ["a", "Fjord"],
            ["b", "Miller"],
            ["c", "Fjord + Aster + Lund"]
        ]
    );
    let chosen = Cell::Links(vec![rows[1].clone()]);
    assert_eq!(linked(&mut s)[1], Some(chosen));
    assert_eq!(texts_of(&mut s.w, &customers).len(), 5);
    s.w.undo(&owner()).unwrap().unwrap();
    assert_eq!(linked(&mut s), [Some(first)]);
    assert_eq!(texts_of(&mut s.w, &customers).len(), 3);
    assert_eq!(s.texts(), [["a", "Aster + Miller"]]);
    let answers = vec![PasteAnswer::Empty, PasteAnswer::Empty];
    s.answered(s.target(0, 0), text, answers);
    assert_eq!(s.texts(), [["a", ""], ["b", ""], ["c", "Aster"]]);
}

#[test]
fn a_field_with_several_values_splits_at_commas_and_a_single_one_keeps_the_text() {
    let mut s = sheet(
        &[("Labels", FieldKind::Select), ("City", FieldKind::Select)],
        1,
    );
    let several = Mutation::SetFieldSeveral {
        block: s.table.clone(),
        field: s.fields[1].clone(),
        several: true,
        rest: None,
    };
    apply(&mut s.w, several).unwrap();
    let report = s.written(
        s.target(0, 0),
        "a\tRed, blue, red\tGraz, Austria\nb\tBLUE\t\n",
    );
    assert_eq!(report.options, ["Red", "blue", "Graz, Austria"]);
    assert_eq!(
        s.texts(),
        [["a", "Red + blue", "Graz, Austria"], ["b", "blue", ""]]
    );
}

#[test]
fn options_over_the_limit_are_asked_about() {
    let mut s = sheet(&[("Status", FieldKind::Select)], 1);
    let texts: Vec<String> = (0..=liquid_core::MAX_OPTIONS)
        .map(|at| format!("v{at}"))
        .collect();
    let (_, questions) = s.asked(s.target(0, 1), &texts.join("\n"));
    assert_eq!(questions[0].problem, Misfit::TooManyOptions);
    assert_eq!(questions[0].count, 1);

    let several = Mutation::SetFieldSeveral {
        block: s.table.clone(),
        field: s.fields[1].clone(),
        several: true,
        rest: None,
    };
    apply(&mut s.w, several).unwrap();
    let mut texts = texts[..liquid_core::MAX_OPTIONS - 1].to_vec();
    texts.push("one, two".into());
    texts.push("three".into());
    let (_, questions) = s.asked(s.target(0, 1), &texts.join("\n"));
    assert_eq!((questions.len(), questions[0].count), (1, 1));
    assert_eq!(questions[0].examples, ["one, two"]);
}

#[test]
fn an_amount_in_another_currency_does_not_fit() {
    let mut s = sheet(&[("Amount", FieldKind::Number)], 1);
    let format = NumberFormat {
        style: NumberStyle::Currency("EUR".into()),
        ..NumberFormat::default()
    };
    let set = Mutation::SetFieldFormat {
        block: s.table.clone(),
        field: s.fields[1].clone(),
        format,
    };
    apply(&mut s.w, set).unwrap();
    s.written(s.target(0, 1), "€5\n7\n");
    let (_, questions) = s.asked(s.target(0, 1), "$5");
    assert_eq!(questions[0].problem, Misfit::OtherCurrency);
}

#[test]
fn a_target_that_cannot_grow_leaves_the_rest_out_and_says_so() {
    let mut s = sheet(&[], 1);
    let target = PasteTarget {
        grows: false,
        ..s.target(0, 0)
    };
    let report = s.written(target, "a\tb\tc\nd\te\tf\n");
    assert_eq!((report.columns_left, report.rows_left), (2, 1));
    assert_eq!((report.rows, report.columns), (1, 1));
    assert_eq!(s.texts(), [["a"]]);
}

#[test]
fn a_row_below_the_pasted_ones_may_be_gone_already() {
    let mut s = sheet(&[], 3);
    let target = s.target(0, 0);
    let remove = Mutation::RemoveRow {
        block: s.table.clone(),
        row: s.rows[2].clone(),
    };
    apply(&mut s.w, remove).unwrap();
    let report = s.written(target.clone(), "a\tb\nc\td\n");
    assert_eq!((report.rows, report.columns), (2, 2));
    let paste = Paste {
        clipboard: copied("1\n2\n3\n"),
        target,
        region: region(),
        answers: None,
    };
    let refused = s.w.paste_cells(owner(), liquid_core::Origin::Ui, &paste);
    assert!(matches!(refused, Err(Error::NotFound)));
}

#[test]
fn new_rows_hold_what_the_view_asks_for_unless_it_was_pasted() {
    let mut s = sheet(&[("City", FieldKind::Text)], 0);
    let fill = vec![
        (s.fields[0].clone(), Cell::Text("never".into())),
        (s.fields[1].clone(), Cell::Text("Vienna".into())),
    ];
    let target = PasteTarget {
        fill,
        ..s.target(0, 0)
    };
    s.written(target, "a\nb");
    assert_eq!(s.texts(), [["a", "Vienna"], ["b", "Vienna"]]);
}

#[test]
fn a_view_over_several_tables_changes_each_row_in_its_own_table() {
    let mut s = sheet(&[], 2);
    let (customers, name, rows) = s.customers(&["Aster"]);
    let mut target = PasteTarget {
        height: 3,
        grows: false,
        ..s.target(0, 0)
    };
    target.range.tables.push(RangeTable {
        table: customers.clone(),
        fields: vec![Some(name)],
    });
    let other = RangeRow {
        table: 1,
        row: rows[0].clone(),
    };
    target.range.rows.insert(1, other);
    s.written(target, "a\nb\nc");
    assert_eq!(s.texts(), [["a"], ["c"]]);
    assert_eq!(texts_of(&mut s.w, &customers), [["b"]]);
    s.w.undo(&owner()).unwrap().unwrap();
    assert_eq!(s.texts(), [[""], [""]]);
    assert_eq!(texts_of(&mut s.w, &customers), [["Aster"]]);
}

#[test]
fn copied_cells_come_back_with_the_very_same_values() {
    let mut s = sheet(
        &[
            ("Amount", FieldKind::Number),
            ("Due", FieldKind::Date),
            ("Status", FieldKind::Select),
            ("Customer", FieldKind::Link),
            ("Done", FieldKind::Checkbox),
        ],
        3,
    );
    let (customers, _, rows) = s.customers(&["Miller, Jr", "Miller, Jr"]);
    s.link(4, &customers);
    let open = option(&mut s.w, &s.table, &s.fields[3], "Open");
    option(&mut s.w, &s.table, &s.fields[3], "open");
    let values = [
        Cell::Text("two\nlines \"x\"".into()),
        Cell::Number(1240.0625),
        Cell::Date("2026-04-03".into()),
        Cell::Select(open),
        Cell::Links(vec![rows[1].clone()]),
        Cell::Checkbox(true),
    ];
    for (at, value) in values.iter().enumerate() {
        s.set(0, at, value.clone());
    }
    let mut range = s.target(0, 0).range;
    range.rows.truncate(1);
    let german = Region {
        decimal: ',',
        group: '.',
        ..region()
    };
    let clipboard = s.w.copy_cells(&range, None, &german).unwrap();
    let text =
        "\"two\nlines \"\"x\"\"\"\t1240,0625\t2026-04-03\tOpen\t\"\"\"Miller, Jr\"\"\"\ttrue\n";
    assert_eq!(clipboard.text.as_deref(), Some(text));
    let held = |s: &mut Sheet, at: usize| {
        let rows = s.w.rows(&s.table, &all()).unwrap().rows;
        let cells = s.fields.iter().map(|field| rows[at].cell(field).cloned());
        cells.collect::<Option<Vec<_>>>()
    };
    let target = s.target(1, 0);
    assert!(matches!(
        s.paste(target, clipboard.clone(), None),
        Pasted::Written(_)
    ));
    assert_eq!(held(&mut s, 1), Some(values.to_vec()));

    let html = Clipboard {
        html: clipboard.html,
        ..Clipboard::default()
    };
    let narrow = PasteTarget {
        range: CellRange {
            tables: vec![RangeTable {
                table: s.table.clone(),
                fields: s.fields[..4].iter().cloned().map(Some).collect(),
            }],
            ..s.target(2, 0).range
        },
        grows: false,
        ..s.target(2, 0)
    };
    s.paste(narrow, html, None);
    let row = s.w.rows(&s.table, &all()).unwrap().rows.remove(2);
    assert_eq!(row.cell(&s.fields[1]), Some(&values[1]));
    assert_eq!(row.cell(&s.fields[2]), Some(&values[2]));
}

#[test]
fn copied_cells_with_names_make_the_same_fields_elsewhere() {
    let mut s = sheet(
        &[("Status", FieldKind::Select), ("Sum", FieldKind::Number)],
        1,
    );
    let open = option(&mut s.w, &s.table, &s.fields[1], "Open");
    s.set(0, 0, Cell::Text("a".into()));
    s.set(0, 1, Cell::Select(open));
    s.set(0, 2, Cell::Number(5.0));
    let names = ["Name", "Status", "Sum"].map(str::to_owned);
    let range = s.target(0, 0).range;
    let clipboard = s.w.copy_cells(&range, Some(&names), &region()).unwrap();
    let area = s.area.clone();
    s.table = table_in_area(&mut s.w, &area, "Other");
    s.fields = vec![
        s.w.database(&s.table).unwrap().unwrap().fields[0]
            .id
            .clone(),
    ];
    s.rows = Vec::new();
    s.paste(s.target(0, 0), clipboard, None);
    let kinds = [FieldKind::Text, FieldKind::Select, FieldKind::Number];
    assert_eq!(s.names(), names.into_iter().zip(kinds).collect::<Vec<_>>());
    assert_eq!(s.texts(), [["a", "Open", "5"]]);
}

#[test]
fn foreign_cells_that_name_liquids_own_objects_change_nothing_they_should_not() {
    let mut s = sheet(
        &[("Status", FieldKind::Select), ("Customer", FieldKind::Link)],
        1,
    );
    let (customers, ..) = s.customers(&["Aster"]);
    s.link(2, &customers);
    let id = "0123456789abcdef0123456789abcdef";
    let own = format!(
        r#"{{"columns":[{{"name":"a","kind":"Text"}},{{"name":"b","kind":"Select"}},
        {{"name":"c","kind":"Link","link":"{customers}"}},{{"name":"d","kind":"File"}},
        {{"name":"e","kind":"Agent"}}],
        "rows":[[{{"text":"a","cell":{{"Id":{{"prefix":"X","number":1,"shared":false}}}}}},
        {{"text":"Open","cell":{{"Select":"{id}"}}}},
        {{"text":"Aster","cell":{{"Links":["{id}"]}}}},
        {{"text":"f.pdf","cell":{{"Files":[]}}}},
        {{"text":"robot"}}]]}}"#
    );
    let clipboard = Clipboard {
        own: Some(own),
        ..Clipboard::default()
    };
    let pasted = s.paste(s.target(0, 0), clipboard, None);
    assert!(matches!(pasted, Pasted::Written(_)), "{pasted:?}");
    assert_eq!(s.texts()[0][..3], ["a", "Open", "Aster"]);
    let kinds: Vec<FieldKind> = s.names().into_iter().map(|(_, kind)| kind).collect();
    assert_eq!(kinds[3..], [FieldKind::File, FieldKind::Text]);
}

#[test]
fn clearing_empties_the_cells_and_leaves_what_fills_itself() {
    let mut s = sheet(&[("Amount", FieldKind::Number)], 3);
    give_ids(&mut s.w, &s.table, "INV");
    for at in 0..3 {
        s.set(at, 0, Cell::Text("a".into()));
        s.set(at, 1, Cell::Number(at as f64));
    }
    let mut range = s.target(0, 0).range;
    range.rows.remove(1);
    s.w.clear_cells(owner(), liquid_core::Origin::Ui, &range)
        .unwrap();
    let rows = s.texts();
    assert_eq!(rows[0][1..], ["", ""]);
    assert_eq!(rows[1][1..], ["a", "1"]);
    assert_eq!(rows[2][1..], ["", ""]);
    assert_eq!(
        s.w.clear_cells(owner(), liquid_core::Origin::Ui, &range),
        Err(Error::NoChange)
    );
    s.w.undo(&owner()).unwrap().unwrap();
    assert_eq!(s.texts()[2][1..], ["a", "2"]);
}

#[test]
fn a_cut_clears_only_cells_that_still_hold_what_was_copied() {
    let mut s = sheet(&[("Amount", FieldKind::Number)], 2);
    s.set(0, 1, Cell::Number(1.0));
    let range = s.target(0, 0).range;
    let copied = s.w.copy_cells(&range, None, &region()).unwrap();
    let cut = |s: &mut Sheet| {
        let origin = liquid_core::Origin::Ui;
        s.w.cut_cells(owner(), origin, &range, &region(), &copied)
    };
    s.set(1, 1, Cell::Number(2.0));
    assert!(matches!(cut(&mut s), Err(Error::Refused(_))));
    assert_eq!(s.texts(), [["", "1"], ["", "2"]]);
    s.set(1, 1, Cell::Empty);
    cut(&mut s).unwrap();
    assert_eq!(s.texts(), [["", ""], ["", ""]]);
}

#[test]
fn hostile_cells_end_as_text_or_are_refused_as_a_whole() {
    let id = "0123456789abcdef0123456789abcdef";
    let cell = |cell: &str| format!(r#"{{"text":"=1+1","cell":{cell}}}"#);
    let one =
        |column: &str, held: &str| format!(r#"{{"columns":[{column}],"rows":[[{}]]}}"#, cell(held));
    let link = format!(r#"{{"name":"x","kind":"Link","link":"{id}"}}"#);
    let deep = format!("{}{}", "[".repeat(100_000), "]".repeat(100_000));
    let wide = format!(
        r#"{{"rows":[[{}]]}}"#,
        vec![r#"{"text":"x"}"#; 100_001].join(",")
    );
    let read = [
        one(&link, &format!(r#"{{"Links":["{id}"]}}"#)),
        one(r#"{"name":"x","kind":"Formula"}"#, r#"{"Text":"=1+1"}"#),
        one(r#"{"name":"x","kind":"Button"}"#, r#""Empty""#),
        one(r#"{"name":"x","kind":"Select"}"#, r#"{"Text":"=1+1"}"#),
        one(r#"{"name":"x","kind":"Text"}"#, r#"{"Number":1e308}"#),
        one(r#"{"name":"x","kind":"Text"}"#, r#"{"Unknown":1}"#),
        format!(r#"{{"rows":[[{{"text":"=1+1","cell":{deep}}}]]}}"#),
        r#"{"rows":"x"}"#.to_owned(),
    ];
    for own in read {
        let mut s = sheet(&[], 1);
        let clipboard = Clipboard {
            own: Some(own.clone()),
            text: Some("=1+1".into()),
            html: None,
        };
        let target = PasteTarget {
            grows: true,
            ..s.target(0, 0)
        };
        let shown = own.chars().take(90).collect::<String>();
        assert!(
            matches!(s.paste(target, clipboard, None), Pasted::Written(_)),
            "{shown}"
        );
        assert_eq!(s.texts(), [["=1+1"]], "{shown}");
        let kind = s.names()[0].1;
        assert!(
            matches!(kind, FieldKind::Text | FieldKind::Select),
            "{shown}"
        );
    }
    let mut s = sheet(&[], 1);
    let (names, texts) = (s.names(), s.texts());
    let mut paste = Paste {
        clipboard: Clipboard {
            own: Some(wide),
            ..Clipboard::default()
        },
        target: s.target(0, 0),
        region: region(),
        answers: None,
    };
    let refused = s.w.paste_cells(owner(), liquid_core::Origin::Ui, &paste);
    assert!(matches!(refused, Err(Error::Limit(_))), "{refused:?}");
    assert_eq!((s.names(), s.texts()), (names, texts));
    paste.clipboard = copied(&format!("Name\t\"a\n{}\"\nx\ty\n", "b".repeat(1_000_000)));
    s.w.paste_cells(owner(), liquid_core::Origin::Ui, &paste)
        .unwrap();
    assert_eq!(s.texts(), [["x", "y"]]);
    assert_eq!(s.names()[1].0, format!("a {}", "b".repeat(198)));
}

#[test]
fn several_rows_go_and_come_back_in_one_step() {
    let mut s = sheet(&[], 4);
    for at in 0..4 {
        s.set(at, 0, Cell::Text(at.to_string()));
    }
    let mut range = s.target(1, 0).range;
    range.rows.remove(1);
    s.w.remove_rows(owner(), liquid_core::Origin::Ui, &range)
        .unwrap();
    assert_eq!(s.texts(), [["0"], ["2"]]);
    s.w.undo(&owner()).unwrap().unwrap();
    assert_eq!(s.texts(), [["0"], ["1"], ["2"], ["3"]]);
}

#[test]
fn a_summary_counts_the_cells_and_adds_up_their_numbers() {
    let mut s = sheet(&[("Amount", FieldKind::Number)], 3);
    s.set(0, 1, Cell::Number(1.0));
    s.set(1, 1, Cell::Number(2.0));
    let range = s.target(0, 0).range;
    let summary = s.w.range_summary(&range).unwrap();
    assert_eq!(summary.cells, 6);
    assert_eq!((summary.sum, summary.average), (Some(3.0), Some(1.5)));
}

#[test]
fn cells_pasted_into_a_page_make_a_table_there_in_one_step() {
    let mut s = sheet(&[("Customer", FieldKind::Link)], 1);
    let area = s.area.clone();
    let page = page(&mut s.w, &area, "Notes");
    let make = |s: &mut Sheet, clipboard: &Clipboard| {
        let ui = liquid_core::Origin::Ui;
        let place = (&page, None);
        let cells = liquid_core::cells_for_table(clipboard).unwrap();
        let made =
            s.w.paste_table(owner(), ui, place, "Table", cells, &region());
        let made = made.unwrap();
        let Some(Created::Block { block, .. }) = made.applied.created else {
            panic!("{made:?}");
        };
        s.table = block;
        made.rows
    };
    let text = "No.\tDay\tState\tOpen\n00123\t20.04.2026\tPaid\t5%\n00124\t21.04.2026\tPaid\t\n\
        00125\t22.04.2026\tPaid\t7%\n";
    assert_eq!(make(&mut s, &copied(text)), 3);
    let kinds = [
        ("No.", FieldKind::Text),
        ("Day", FieldKind::Date),
        ("State", FieldKind::Select),
        ("Open", FieldKind::Number),
    ];
    assert_eq!(s.names(), kinds.map(|(name, kind)| (name.to_owned(), kind)));
    assert_eq!(s.texts()[1], ["00124", "2026-04-21", "Paid", ""]);
    let tables = s.w.every_table().unwrap().len();
    s.w.undo(&owner()).unwrap().unwrap();
    assert_eq!(s.w.every_table().unwrap().len(), tables - 1);
    s.w.redo(&owner()).unwrap().unwrap();
    assert_eq!(s.texts()[2], ["00125", "2026-04-22", "Paid", "0.07"]);

    assert_eq!(make(&mut s, &copied("a\tb\nc\td\n")), 2);
    let names = s.names().into_iter().map(|(name, _)| name);
    assert_eq!(names.collect::<Vec<_>>(), ["Name", "Column 2"]);
    assert_eq!(s.texts(), [["a", "b"], ["c", "d"]]);
}

#[test]
fn text_never_takes_the_files_of_a_cell_away() {
    let mut s = sheet(
        &[("Receipt", FieldKind::File), ("Amount", FieldKind::Number)],
        1,
    );
    let files = Cell::Files(vec![file(&mut s.w, "tax.txt")]);
    s.set(0, 1, files.clone());
    let held = |s: &mut Sheet| {
        let row = s.w.rows(&s.table, &all()).unwrap().rows.remove(0);
        row.cell(&s.fields[1]).cloned()
    };
    let text = "Aster\tnone\t5\n";
    for (answer, columns) in [(PasteAnswer::Empty, 3), (PasteAnswer::AsText, 4)] {
        let (_, questions) = s.asked(s.target(0, 0), text);
        assert_eq!(questions.len(), 1);
        assert_eq!(questions[0].field, "Receipt");
        assert_eq!(questions[0].problem, Misfit::NoFile);
        assert_eq!(questions[0].as_text.as_deref(), Some("Receipt (text)"));
        s.answered(s.target(0, 0), text, vec![answer]);
        assert_eq!(held(&mut s).as_ref(), Some(&files));
        let texts = s.texts();
        assert_eq!((texts[0].len(), texts[0][2].as_str()), (columns, "5"));
        assert!(texts[0].get(3).is_none_or(|text| text == "none"));
        s.w.undo(&owner()).unwrap().unwrap();
    }
    s.written(s.target(0, 0), "Aster\ttax.txt\t5\n");
    assert_eq!(held(&mut s).as_ref(), Some(&files));
}

#[test]
fn a_column_that_does_not_fit_its_own_kind_arrives_in_a_page_as_text() {
    let mut s = sheet(
        &[("Amount", FieldKind::Number), ("Customer", FieldKind::Link)],
        2,
    );
    let (customers, name, rows) = s.customers(&["Aster", "Birch"]);
    s.link(2, &customers);
    s.set(0, 1, Cell::Number(5.0));
    s.set(0, 2, Cell::Links(vec![rows[0].clone()]));
    let mut range = s.target(0, 1).range;
    range.rows.truncate(1);
    range.tables.push(RangeTable {
        table: customers.clone(),
        fields: vec![Some(name.clone()), Some(name)],
    });
    range.rows.push(RangeRow {
        table: 1,
        row: rows[1].clone(),
    });
    let clipboard = s.w.copy_cells(&range, None, &region()).unwrap();
    let gone = Mutation::RemoveRow {
        block: customers,
        row: rows[0].clone(),
    };
    apply(&mut s.w, gone).unwrap();
    let area = s.area.clone();
    let page = page(&mut s.w, &area, "Notes");
    let (ui, place) = (liquid_core::Origin::Ui, (&page, None));
    let cells = liquid_core::cells_for_table(&clipboard).unwrap();
    let made =
        s.w.paste_table(owner(), ui, place, "Table", cells, &region());
    let Some(Created::Block { block, .. }) = made.unwrap().applied.created else {
        panic!("a Table")
    };
    s.table = block;
    let kinds = s.names().into_iter().map(|(_, kind)| kind);
    assert_eq!(kinds.collect::<Vec<_>>(), [FieldKind::Text; 2]);
    assert_eq!(s.texts(), [["5", "Aster"], ["Birch", "Birch"]]);
}

#[test]
fn one_value_over_more_rows_than_the_limit_is_refused() {
    let mut s = sheet(&[], 1);
    s.written(s.target(0, 0), &"a\n".repeat(MAX_PASTED_ROWS));
    row(&mut s.w, &s.table);
    let rows = s.w.rows(&s.table, &all()).unwrap().rows;
    s.rows = rows.into_iter().map(|row| row.id).collect();
    let paste = |height| Paste {
        clipboard: copied("b"),
        target: PasteTarget {
            height,
            ..s.target(0, 0)
        },
        region: region(),
        answers: None,
    };
    let pastes = [MAX_PASTED_ROWS + 1, MAX_PASTED_ROWS].map(paste);
    let ui = liquid_core::Origin::Ui;
    let refused = s.w.paste_cells(owner(), ui, &pastes[0]);
    let limit = Limit {
        name: "rows",
        value: MAX_PASTED_ROWS,
    };
    assert_eq!(refused, Err(Error::Limit(limit)));
    s.w.paste_cells(owner(), liquid_core::Origin::Ui, &pastes[1])
        .unwrap();
}

#[test]
fn added_linked_rows_count_towards_the_limit_of_one_paste() {
    let mut s = sheet(&[("Customer", FieldKind::Link)], 1);
    let (customers, ..) = s.customers(&["Aster"]);
    s.link(1, &customers);
    let paste = |s: &mut Sheet, rows: usize| {
        let lines = (0..rows).map(|at| format!("{at}\tName {at}\n"));
        let text: String = lines.collect();
        let (asked, _) = s.asked(s.target(0, 0), &text);
        let answers = vec![PasteAnswer::AddRows];
        let paste = Paste {
            clipboard: copied(&text),
            target: s.target(0, 0),
            region: region(),
            answers: Some(Answers { asked, answers }),
        };
        s.w.paste_cells(owner(), liquid_core::Origin::Ui, &paste)
    };
    let before = s.texts();
    let limit = Limit {
        name: "rows",
        value: MAX_PASTED_ROWS,
    };
    let refused = paste(&mut s, MAX_PASTED_ROWS / 2 + 1);
    assert_eq!(refused, Err(Error::Limit(limit)));
    assert_eq!(s.texts(), before);
    paste(&mut s, MAX_PASTED_ROWS / 2).unwrap();
}

#[test]
fn a_copy_of_the_most_cells_can_be_pasted_and_one_too_large_is_refused_at_once() {
    let mut s = sheet(&[], 0);
    let columns = 25;
    let rows = MAX_PASTED_CELLS / columns;
    let euros = NumberFormat {
        style: NumberStyle::Currency("CHF".into()),
        decimals: Some(2),
        thousands: true,
    };
    let fields: Vec<FieldChange> = (0..columns)
        .map(|at| FieldChange {
            field: FieldId::new().unwrap(),
            added: true,
            name: format!("Field {at}"),
            kind: [FieldKind::Number, FieldKind::Date, FieldKind::Text][at % 3],
            several: false,
            format: euros.clone(),
            link: None,
            formula: String::new(),
            found: false,
        })
        .collect();
    let change = TableChange {
        rows: (0..rows)
            .map(|_| RowChange {
                row: RowId::new().unwrap(),
                added: true,
                cells: fields
                    .iter()
                    .map(|field| {
                        let cell = match field.kind {
                            FieldKind::Number => Cell::Number(-123_456_789_012.34),
                            FieldKind::Date => Cell::Date("2026-12-24".into()),
                            _ => Cell::Text("Nordwind & Daughters, Vienna".into()),
                        };
                        (field.field.clone(), cell)
                    })
                    .collect(),
            })
            .collect(),
        fields,
        ..TableChange::of(s.table.clone())
    };
    let tables = vec![change];
    apply(&mut s.w, Mutation::ChangeTables { tables }).unwrap();
    let range = |s: &mut Sheet, rows: usize| {
        let fields = s.w.database(&s.table).unwrap().unwrap().fields;
        let shown = s.w.rows(&s.table, &all()).unwrap().rows;
        let shown = shown.into_iter().take(rows);
        CellRange {
            tables: vec![RangeTable {
                table: s.table.clone(),
                fields: fields[1..].iter().map(|it| Some(it.id.clone())).collect(),
            }],
            rows: shown
                .map(|row| RangeRow {
                    table: 0,
                    row: row.id,
                })
                .collect(),
        }
    };
    let whole = range(&mut s, rows);
    let copied = s.w.copy_cells(&whole, None, &region()).unwrap();
    let read = liquid_core::read_cells(&copied).unwrap();
    assert_eq!((read.len(), read[0].len()), (rows, columns));
    assert!(liquid_core::cells_for_table(&copied).is_some());

    let long = range(&mut s, 11);
    let rows = long.rows.iter().map(|row| RowChange {
        row: row.row.clone(),
        added: false,
        cells: vec![(
            long.tables[0].fields[2].clone().unwrap(),
            Cell::Text("a".repeat(MAX_PASTED_BYTES / 10)),
        )],
    });
    let tables = vec![TableChange {
        rows: rows.collect(),
        ..TableChange::of(s.table.clone())
    }];
    apply(&mut s.w, Mutation::ChangeTables { tables }).unwrap();
    let limit = Limit {
        name: "bytes",
        value: MAX_PASTED_BYTES,
    };
    let refused = s.w.copy_cells(&long, None, &region());
    assert_eq!(refused, Err(Error::Limit(limit)));
}

#[test]
fn missing_rows_are_added_first_when_their_table_comes_later_in_the_view() {
    let mut s = sheet(&[("Customer", FieldKind::Link)], 1);
    let (customers, name, rows) = s.customers(&["Aster"]);
    s.link(1, &customers);
    let mut target = PasteTarget {
        grows: false,
        ..s.target(0, 1)
    };
    target.range.tables.push(RangeTable {
        table: customers.clone(),
        fields: vec![Some(name)],
    });
    target.range.rows.push(RangeRow {
        table: 1,
        row: rows[0].clone(),
    });
    s.answered(target, "Fjord\nBirch\n", vec![PasteAnswer::AddRows]);
    assert_eq!(s.texts(), [["", "Fjord"]]);
    assert_eq!(texts_of(&mut s.w, &customers), [["Birch"], ["Fjord"]]);
}

#[test]
fn the_only_field_of_an_empty_table_can_become_a_link_or_hold_files() {
    for kind in [FieldKind::Link, FieldKind::File] {
        let mut s = sheet(&[("Of", kind)], 1);
        let (customers, _, rows) = s.customers(&["Aster"]);
        let cell = match kind {
            FieldKind::File => Cell::Files(vec![file(&mut s.w, "tax.txt")]),
            _ => {
                s.link(1, &customers);
                Cell::Links(vec![rows[0].clone()])
            }
        };
        s.set(0, 1, cell.clone());
        let range = s.target(0, 1).range;
        let clipboard = s.w.copy_cells(&range, None, &region()).unwrap();
        let area = s.area.clone();
        s.table = table_in_area(&mut s.w, &area, "Other");
        let field = s.w.database(&s.table).unwrap().unwrap().fields.remove(0);
        (s.fields, s.rows) = (vec![field.id], Vec::new());
        s.paste(s.target(0, 0), clipboard, None);
        assert_eq!(s.names(), [("Name".to_owned(), kind)]);
        let row = s.w.rows(&s.table, &all()).unwrap().rows.remove(0);
        assert_eq!(row.cell(&s.fields[0]), Some(&cell));
    }
}

#[test]
fn a_copied_amount_keeps_its_currency_and_all_its_decimals() {
    let fields = ["EUR", "USD", "EUR again", "Plain", "Text"];
    let mut s = sheet(
        &fields.map(|name| match name {
            "Text" => (name, FieldKind::Text),
            _ => (name, FieldKind::Number),
        }),
        1,
    );
    for (at, code) in [(1, "EUR"), (2, "USD"), (3, "EUR")] {
        let format = Mutation::SetFieldFormat {
            block: s.table.clone(),
            field: s.fields[at].clone(),
            format: NumberFormat {
                style: NumberStyle::Currency(code.into()),
                ..NumberFormat::default()
            },
        };
        apply(&mut s.w, format).unwrap();
    }
    s.set(0, 1, Cell::Number(3.456));
    let mut range = s.target(0, 1).range;
    range.tables[0].fields.truncate(1);
    let copied = s.w.copy_cells(&range, None, &region()).unwrap();
    let Pasted::Asked { questions, .. } = s.paste(s.target(0, 2), copied.clone(), None) else {
        panic!("euros are no dollars")
    };
    assert_eq!(questions[0].problem, Misfit::OtherCurrency);
    assert_eq!(questions[0].examples, ["€3.456"]);
    for at in [3, 4, 5] {
        let pasted = s.paste(s.target(0, at), copied.clone(), None);
        assert!(matches!(pasted, Pasted::Written(_)), "{pasted:?}");
    }
    assert_eq!(
        s.texts(),
        [["", "3.456", "", "3.456", "3.456", "€3.456"].map(String::from)]
    );
}

#[test]
fn a_copied_number_with_a_decimal_comma_is_one_option() {
    let mut s = sheet(
        &[("Amount", FieldKind::Number), ("Tags", FieldKind::Select)],
        1,
    );
    let several = Mutation::SetFieldSeveral {
        block: s.table.clone(),
        field: s.fields[2].clone(),
        several: true,
        rest: None,
    };
    apply(&mut s.w, several).unwrap();
    s.set(0, 1, Cell::Number(3.46));
    let german = Region {
        decimal: ',',
        group: '.',
        ..region()
    };
    let mut range = s.target(0, 1).range;
    range.tables[0].fields.truncate(1);
    let paste = Paste {
        clipboard: s.w.copy_cells(&range, None, &german).unwrap(),
        target: s.target(0, 2),
        region: german,
        answers: None,
    };
    s.w.paste_cells(owner(), liquid_core::Origin::Ui, &paste)
        .unwrap();
    assert_eq!(s.texts(), [["", "3.46", "3,46"].map(String::from)]);
}
