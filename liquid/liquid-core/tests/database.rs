#![allow(clippy::unwrap_used)]

mod common;

use common::*;
use liquid_core::{
    Applied, BlockId, Cell, Changed, Created, Database, Error, FieldId, FieldKind, Filter,
    MAX_FIELDS, MAX_FILTER_TEXT, MAX_OPTIONS, Match, Mutation, NumberFormat, NumberStyle, OptionId,
    PageId, Place, RowId, RowQuery, Rows, Sort, TabId, ViewId,
};

struct Sheet {
    workspace: Workspace,
    page: PageId,
    block: BlockId,
}

impl Sheet {
    fn new() -> Self {
        let (mut workspace, _, page) = private_page("Household budget");
        let (block, _) = table(&mut workspace, &page, "Expenses");
        Self {
            workspace,
            page,
            block,
        }
    }

    fn edit(&mut self, mutation: Mutation) -> Result<Applied, Error> {
        apply(&mut self.workspace, mutation)
    }

    fn database(&mut self) -> Database {
        self.workspace.database(&self.block).unwrap().unwrap()
    }

    fn name_field(&mut self) -> FieldId {
        self.database().fields[0].id.clone()
    }

    fn field(&mut self, name: &str, kind: FieldKind) -> FieldId {
        field(&mut self.workspace, &self.block, name, kind)
    }

    fn add_row(&mut self, place: Place<RowId>) -> RowId {
        let Created::Row(row) = created(
            &mut self.workspace,
            Mutation::AddRow {
                block: self.block.clone(),
                place,
                cells: Vec::new(),
            },
        ) else {
            panic!("a row")
        };
        row
    }

    fn row(&mut self, after: Option<&RowId>) -> RowId {
        self.add_row(after.map_or(Place::First, |after| Place::After(after.clone())))
    }

    fn set(&mut self, row: &RowId, field: &FieldId, value: Cell) -> Result<Applied, Error> {
        self.edit(Mutation::SetCell {
            block: self.block.clone(),
            row: row.clone(),
            field: field.clone(),
            value,
        })
    }

    fn rows(&mut self, query: &RowQuery) -> Rows {
        self.workspace.rows(&self.block, query).unwrap()
    }

    fn ids(&mut self, query: &RowQuery) -> Vec<RowId> {
        self.rows(query)
            .rows
            .into_iter()
            .map(|row| row.id)
            .collect()
    }

    fn cells(&mut self, query: &RowQuery, field: &FieldId) -> Vec<Cell> {
        self.rows(query)
            .rows
            .into_iter()
            .map(|row| row.cell(field).cloned().unwrap_or(Cell::Empty))
            .collect()
    }

    fn tab(&mut self, view: &ViewId) -> TabId {
        self.workspace
            .view(&self.page, view)
            .unwrap()
            .unwrap()
            .tabs
            .first()
            .map(|tab| tab.id.clone())
            .unwrap_or_default()
    }

    fn set_sort(&mut self, view: &ViewId, sorts: Vec<Sort>) -> Result<Applied, Error> {
        let tab = self.tab(view);
        self.edit(Mutation::SetTabSort {
            page: self.page.clone(),
            view: view.clone(),
            tab,
            sorts,
        })
    }

    fn set_filter(
        &mut self,
        view: &ViewId,
        field: &FieldId,
        matches: Match,
    ) -> Result<Applied, Error> {
        let tab = self.tab(view);
        self.edit(Mutation::SetTabFilter {
            page: self.page.clone(),
            view: view.clone(),
            tab,
            filters: vec![Filter {
                field: field.clone(),
                matches,
            }],
        })
    }
}

fn sorted_by(field: &FieldId, descending: bool) -> RowQuery {
    RowQuery {
        sorts: vec![Sort {
            field: field.clone(),
            descending,
        }],
        ..all()
    }
}

#[test]
fn a_new_database_has_a_name_field_and_no_rows() {
    let mut sheet = Sheet::new();
    let database = sheet.database();
    assert_eq!(database.name, "Expenses");
    assert_eq!(
        database
            .fields
            .iter()
            .map(|field| (field.name.as_str(), field.kind))
            .collect::<Vec<_>>(),
        [("Name", FieldKind::Text)]
    );
    let rows = sheet.rows(&all());
    assert_eq!(rows.count, 0);
    assert!(rows.rows.is_empty());
    assert_eq!(sheet.workspace.view_count(&sheet.page).unwrap(), 1);
}

#[test]
fn fields_and_rows_keep_their_order_and_cells_their_values() {
    let mut sheet = Sheet::new();
    let name = sheet.name_field();
    let amount = sheet.field("Amount", FieldKind::Number);
    let paid = sheet.field("Paid", FieldKind::Checkbox);
    let date = sheet.field("Date", FieldKind::Date);
    let rent = sheet.row(None);
    let food = sheet.row(Some(&rent));
    let train = sheet.row(Some(&rent));
    for (row, item, euros) in [
        (&rent, "Rent", 950.0),
        (&food, "Groceries", 84.2),
        (&train, "Train", 42.5),
    ] {
        sheet.set(row, &name, Cell::Text(item.into())).unwrap();
        sheet.set(row, &amount, Cell::Number(euros)).unwrap();
    }
    sheet.set(&rent, &paid, Cell::Checkbox(true)).unwrap();
    sheet
        .set(&train, &date, Cell::Date("2026-10-28".into()))
        .unwrap();

    assert_eq!(
        sheet
            .database()
            .fields
            .iter()
            .map(|field| field.name.as_str())
            .collect::<Vec<_>>(),
        ["Name", "Amount", "Paid", "Date"]
    );
    assert_eq!(
        sheet.cells(&all(), &name),
        [
            Cell::Text("Rent".into()),
            Cell::Text("Train".into()),
            Cell::Text("Groceries".into())
        ]
    );
    let rows = sheet.rows(&all()).rows;
    assert_eq!(rows[0].cell(&paid), Some(&Cell::Checkbox(true)));
    assert_eq!(rows[1].cell(&date), Some(&Cell::Date("2026-10-28".into())));
    assert_eq!(rows[2].cell(&paid), None);

    sheet.set(&rent, &paid, Cell::Empty).unwrap();
    assert_eq!(sheet.set(&rent, &paid, Cell::Empty), Err(Error::NoChange));
    assert_eq!(sheet.rows(&all()).rows[0].cell(&paid), None);
}

#[test]
fn a_cell_takes_only_values_of_its_field_s_kind() {
    let mut sheet = Sheet::new();
    let amount = sheet.field("Amount", FieldKind::Number);
    let date = sheet.field("Date", FieldKind::Date);
    let category = sheet.field("Category", FieldKind::Select);
    let rent = sheet.row(None);
    let refused = [
        (&amount, Cell::Text("950".into())),
        (&amount, Cell::Number(f64::NAN)),
        (&amount, Cell::Number(f64::INFINITY)),
        (&date, Cell::Date("28.10.2026".into())),
        (&date, Cell::Date("2026-02-30".into())),
        (&date, Cell::Date("2026-10-28T09:30".into())),
    ];
    for (field, value) in refused {
        assert_eq!(
            sheet.set(&rent, field, value.clone()),
            Err(Error::WrongKind),
            "{value:?}"
        );
    }
    let Created::Option(home) = created(
        &mut sheet.workspace,
        Mutation::AddOption {
            block: sheet.block.clone(),
            field: category.clone(),
            name: "Home".into(),
            color: 2,
        },
    ) else {
        panic!("an option")
    };
    let unknown = liquid_core::OptionId::parse(&"0".repeat(32)).unwrap();
    assert_eq!(
        sheet.set(&rent, &category, Cell::Select(unknown)),
        Err(Error::NotFound)
    );
    sheet
        .set(&rent, &category, Cell::Select(home.clone()))
        .unwrap();
    sheet
        .set(&rent, &date, Cell::Date("2024-02-29".into()))
        .unwrap();
    let database = sheet.database();
    let options = &database
        .fields
        .iter()
        .find(|field| field.id == category)
        .unwrap()
        .options;
    assert_eq!(options.len(), 1);
    assert_eq!(
        (
            options[0].id.clone(),
            options[0].name.as_str(),
            options[0].color
        ),
        (home, "Home", 2)
    );
}

#[test]
fn rows_sort_by_each_sort_in_turn_and_keep_only_rows_matching_every_filter() {
    let mut sheet = Sheet::new();
    let name = sheet.name_field();
    let amount = sheet.field("Amount", FieldKind::Number);
    let paid = sheet.field("Paid", FieldKind::Checkbox);
    for (item, euros, ticked) in [
        ("Rent", 900.0, true),
        ("Gift", 50.0, false),
        ("Food", 50.0, true),
        ("Bus", 20.0, true),
    ] {
        let added = sheet.row(None);
        sheet.set(&added, &name, Cell::Text(item.into())).unwrap();
        sheet.set(&added, &amount, Cell::Number(euros)).unwrap();
        sheet.set(&added, &paid, Cell::Checkbox(ticked)).unwrap();
    }
    let names = |cells: Vec<Cell>| -> Vec<String> {
        cells
            .into_iter()
            .map(|cell| match cell {
                Cell::Text(text) => text,
                other => panic!("{other:?}"),
            })
            .collect()
    };
    let by_amount_then_name = RowQuery {
        sorts: vec![
            Sort {
                field: amount.clone(),
                descending: false,
            },
            Sort {
                field: name.clone(),
                descending: true,
            },
        ],
        ..all()
    };
    assert_eq!(
        names(sheet.cells(&by_amount_then_name, &name)),
        ["Bus", "Gift", "Food", "Rent"]
    );
    let paid_over_thirty = RowQuery {
        filters: vec![
            Filter {
                field: paid.clone(),
                matches: Match::Is(Cell::Checkbox(true)),
            },
            Filter {
                field: amount.clone(),
                matches: Match::Above(Cell::Number(30.0)),
            },
        ],
        sorts: vec![Sort {
            field: amount.clone(),
            descending: false,
        }],
        ..all()
    };
    assert_eq!(sheet.rows(&paid_over_thirty).count, 2);
    assert_eq!(
        names(sheet.cells(&paid_over_thirty, &name)),
        ["Food", "Rent"]
    );
}

#[test]
fn rows_sort_and_filter_in_windows() {
    let mut sheet = Sheet::new();
    let name = sheet.name_field();
    let amount = sheet.field("Amount", FieldKind::Number);
    let mut last = None;
    for (item, euros) in [
        ("rent", Some(950.0)),
        ("Groceries", Some(84.2)),
        ("Cinema", Some(111.8)),
        ("Gift", None),
        ("Train", Some(42.5)),
    ] {
        let added = sheet.row(last.as_ref());
        sheet.set(&added, &name, Cell::Text(item.into())).unwrap();
        if let Some(euros) = euros {
            sheet.set(&added, &amount, Cell::Number(euros)).unwrap();
        }
        last = Some(added);
    }
    let names = |cells: Vec<Cell>| -> Vec<String> {
        cells
            .into_iter()
            .map(|cell| match cell {
                Cell::Text(text) => text,
                other => panic!("{other:?}"),
            })
            .collect()
    };
    assert_eq!(
        names(sheet.cells(&sorted_by(&amount, false), &name)),
        ["Train", "Groceries", "Cinema", "rent", "Gift"]
    );
    assert_eq!(
        names(sheet.cells(&sorted_by(&amount, true), &name)),
        ["rent", "Cinema", "Groceries", "Train", "Gift"]
    );
    assert_eq!(
        names(sheet.cells(&sorted_by(&name, false), &name)),
        ["Cinema", "Gift", "Groceries", "rent", "Train"]
    );

    let window = RowQuery {
        start: 1,
        limit: 2,
        ..sorted_by(&name, false)
    };
    assert_eq!(sheet.rows(&window).count, 5);
    assert_eq!(names(sheet.cells(&window, &name)), ["Gift", "Groceries"]);

    let filtered = |matches| RowQuery {
        filters: vec![Filter {
            field: amount.clone(),
            matches,
        }],
        ..sorted_by(&name, false)
    };
    assert_eq!(names(sheet.cells(&filtered(Match::Empty), &name)), ["Gift"]);
    assert_eq!(sheet.rows(&filtered(Match::NotEmpty)).count, 4);
    assert_eq!(
        names(sheet.cells(&filtered(Match::Is(Cell::Number(42.5))), &name)),
        ["Train"]
    );
    let contains = RowQuery {
        filters: vec![Filter {
            field: name.clone(),
            matches: Match::Contains("R".into()),
        }],
        ..sorted_by(&name, false)
    };
    assert_eq!(
        names(sheet.cells(&contains, &name)),
        ["Groceries", "rent", "Train"]
    );
}

#[test]
fn a_column_that_kept_text_after_a_conversion_sorts_numbers_first() {
    let mut sheet = Sheet::new();
    let amount = sheet.field("Amount", FieldKind::Text);
    let mut last = None;
    for value in ["5", "pending", "1", "x"] {
        let added = sheet.row(last.as_ref());
        sheet
            .set(&added, &amount, Cell::Text(value.into()))
            .unwrap();
        last = Some(added);
    }
    sheet
        .edit(Mutation::SetFieldKind {
            block: sheet.block.clone(),
            field: amount.clone(),
            kind: FieldKind::Number,
        })
        .unwrap();
    assert_eq!(
        sheet.cells(&sorted_by(&amount, false), &amount),
        [
            Cell::Number(1.0),
            Cell::Number(5.0),
            Cell::Text("pending".into()),
            Cell::Text("x".into()),
        ]
    );
    assert_eq!(
        sheet.cells(&sorted_by(&amount, true), &amount),
        [
            Cell::Text("x".into()),
            Cell::Text("pending".into()),
            Cell::Number(5.0),
            Cell::Number(1.0),
        ]
    );
}

#[test]
fn removed_rows_and_fields_disappear_and_renames_show() {
    let mut sheet = Sheet::new();
    let amount = sheet.field("Amount", FieldKind::Number);
    let first = sheet.row(None);
    let second = sheet.row(Some(&first));
    sheet.set(&second, &amount, Cell::Number(3.0)).unwrap();
    for mutation in [
        Mutation::RemoveRow {
            block: sheet.block.clone(),
            row: first.clone(),
        },
        Mutation::RemoveField {
            block: sheet.block.clone(),
            field: amount.clone(),
        },
        Mutation::RenameDatabase {
            block: sheet.block.clone(),
            name: "Spending".into(),
        },
    ] {
        sheet.edit(mutation).unwrap();
    }
    assert_eq!(sheet.ids(&all()), std::slice::from_ref(&second));
    assert_eq!(sheet.rows(&all()).rows[0].cell(&amount), None);
    let filtered = RowQuery {
        filters: vec![Filter {
            field: amount.clone(),
            matches: Match::NotEmpty,
        }],
        ..all()
    };
    assert_eq!(
        sheet.rows(&filtered).count,
        1,
        "a removed field filters nothing"
    );
    let database = sheet.database();
    assert_eq!(database.name, "Spending");
    assert_eq!(database.fields.len(), 1);
    assert_eq!(
        sheet.set(&second, &amount, Cell::Number(1.0)),
        Err(Error::NotFound)
    );
    let name = database.fields[0].id.clone();
    assert_eq!(
        sheet.set(&first, &name, Cell::Text("x".into())),
        Err(Error::NotFound)
    );
}

#[test]
fn a_database_takes_no_text_writes() {
    let mut sheet = Sheet::new();
    let applied = sheet
        .edit(Mutation::AddRow {
            block: sheet.block.clone(),
            place: Place::First,
            cells: Vec::new(),
        })
        .unwrap();
    assert_eq!(applied.changed, [Changed::Table(sheet.block.clone())]);
    assert_eq!(
        paragraphs(&mut sheet.workspace, &sheet.page, &sheet.block),
        None
    );
    assert_eq!(
        sheet.edit(Mutation::EditText {
            page: sheet.page.clone(),
            block: sheet.block.clone(),
            at: 0,
            delete: 0,
            insert: "x".into(),
        }),
        Err(Error::NotFound)
    );
    assert_eq!(
        sheet.edit(splice(&sheet.page, &sheet.block, 1, 0, "x")),
        Err(Error::NotFound)
    );
}

#[test]
fn rows_read_the_same_after_their_page_is_loaded_again() {
    let mut sheet = Sheet::new();
    let name = sheet.name_field();
    let first = sheet.row(None);
    let second = sheet.row(Some(&first));
    sheet.set(&first, &name, Cell::Text("Rent".into())).unwrap();
    sheet
        .set(&second, &name, Cell::Text("Food".into()))
        .unwrap();
    let before = sheet.rows(&all());
    sheet.workspace.close_page(&sheet.page);
    sheet.workspace.retain_loaded(|_| false);
    assert_eq!(sheet.rows(&all()), before);
    let third = sheet.row(Some(&first));
    assert_eq!(sheet.ids(&all()), [first, third, second]);
}

#[test]
fn zero_is_one_value_whatever_its_sign() {
    let mut sheet = Sheet::new();
    let amount = sheet.field("Amount", FieldKind::Number);
    let first = sheet.row(None);
    let second = sheet.row(Some(&first));
    sheet.set(&first, &amount, Cell::Number(0.0)).unwrap();
    sheet.set(&second, &amount, Cell::Number(-0.0)).unwrap();
    assert_eq!(
        sheet.set(&first, &amount, Cell::Number(-0.0)),
        Err(Error::NoChange)
    );
    let sorted = sorted_by(&amount, false);
    let order = sheet.ids(&sorted);
    assert_eq!(order, [first.clone(), second.clone()]);
    let zero = RowQuery {
        filters: vec![Filter {
            field: amount.clone(),
            matches: Match::Is(Cell::Number(-0.0)),
        }],
        ..all()
    };
    assert_eq!(sheet.rows(&zero).count, 2);
    assert_eq!(sheet.ids(&sorted), order);
}

#[test]
fn a_database_holds_a_bounded_number_of_fields_and_options() {
    let mut sheet = Sheet::new();
    let block = sheet.block.clone();
    for number in 1..MAX_FIELDS {
        sheet
            .edit(Mutation::AddField {
                block: block.clone(),
                place: Place::First,
                name: format!("Field {number}"),
                kind: FieldKind::Select,
            })
            .unwrap();
    }
    let one_more = Mutation::AddField {
        block: block.clone(),
        place: Place::First,
        name: "One more".into(),
        kind: FieldKind::Text,
    };
    assert_eq!(sheet.edit(one_more.clone()), Err(Error::TooMany));
    let fields = sheet.database().fields;
    assert_eq!(fields.len(), MAX_FIELDS);
    sheet
        .edit(Mutation::RemoveField {
            block: block.clone(),
            field: fields[0].id.clone(),
        })
        .unwrap();
    sheet.edit(one_more).unwrap();

    let select = fields[1].id.clone();
    let option = |number: usize| Mutation::AddOption {
        block: block.clone(),
        field: select.clone(),
        name: format!("Option {number}"),
        color: 0,
    };
    for number in 0..MAX_OPTIONS {
        sheet.edit(option(number)).unwrap();
    }
    assert_eq!(sheet.edit(option(MAX_OPTIONS)), Err(Error::TooMany));
}

#[test]
fn rows_and_fields_added_last_go_after_all_others_when_applied() {
    let mut sheet = Sheet::new();
    let name = sheet.name_field();
    let a = sheet.add_row(Place::Last);
    sheet.set(&a, &name, Cell::Text("A".into())).unwrap();
    let b = sheet.add_row(Place::Last);
    sheet.set(&b, &name, Cell::Text("B".into())).unwrap();
    let c = sheet.add_row(Place::After(a.clone()));
    sheet.set(&c, &name, Cell::Text("C".into())).unwrap();
    let d = sheet.add_row(Place::Last);
    sheet.set(&d, &name, Cell::Text("D".into())).unwrap();
    let e = sheet.add_row(Place::First);
    sheet.set(&e, &name, Cell::Text("E".into())).unwrap();
    assert_eq!(
        sheet.cells(&all(), &name),
        ["E", "A", "C", "B", "D"].map(|text| Cell::Text(text.into())),
    );

    sheet.field("Amount", FieldKind::Number);
    apply(
        &mut sheet.workspace,
        Mutation::AddField {
            block: sheet.block.clone(),
            place: Place::First,
            name: "Paid".into(),
            kind: FieldKind::Checkbox,
        },
    )
    .unwrap();
    sheet.field("Date", FieldKind::Date);
    let names: Vec<_> = sheet
        .database()
        .fields
        .into_iter()
        .map(|field| field.name)
        .collect();
    assert_eq!(names, ["Paid", "Name", "Amount", "Date"]);
}

fn read_as_stored(mutation: Mutation, variant: &str, after: serde_json::Value) -> Mutation {
    let mut stored = serde_json::to_value(mutation).unwrap();
    let fields = stored[variant].as_object_mut().unwrap();
    fields.remove("place");
    fields.insert("after".into(), after);
    serde_json::from_value(stored).unwrap()
}

#[test]
fn actions_stored_before_places_still_read() {
    let mut sheet = Sheet::new();
    let row = sheet.add_row(Place::Last);
    let block = sheet.block.clone();
    for (after, place) in [
        (serde_json::Value::Null, Place::First),
        (
            serde_json::json!(row.to_string()),
            Place::After(row.clone()),
        ),
    ] {
        let read = read_as_stored(
            Mutation::AddRow {
                block: block.clone(),
                place: Place::Last,
                cells: Vec::new(),
            },
            "AddRow",
            after,
        );
        assert_eq!(
            read,
            Mutation::AddRow {
                block: block.clone(),
                place,
                cells: Vec::new(),
            }
        );
    }
    let name = sheet.name_field();
    for (after, place) in [
        (serde_json::Value::Null, Place::First),
        (
            serde_json::json!(name.to_string()),
            Place::After(name.clone()),
        ),
    ] {
        let add = |place| Mutation::AddField {
            block: block.clone(),
            place,
            name: "Amount".into(),
            kind: FieldKind::Number,
        };
        assert_eq!(
            read_as_stored(add(Place::Last), "AddField", after),
            add(place)
        );
    }
}

#[test]
fn a_view_takes_only_a_sort_and_filter_its_table_can_answer() {
    let mut sheet = Sheet::new();
    let amount = sheet.field("Amount", FieldKind::Number);
    let note = sheet.field("Note", FieldKind::Text);
    let files = sheet.field("Files", FieldKind::File);
    apply(
        &mut sheet.workspace,
        Mutation::AddSection {
            page: sheet.page.clone(),
            after: None,
            text: "Above".into(),
        },
    )
    .unwrap();
    let [paragraph, table] =
        <[_; 2]>::try_from(sheet.workspace.views(&sheet.page, 0, 2).unwrap()).unwrap();
    let id = table.id;
    let on = |field: &FieldId| Sort {
        field: field.clone(),
        descending: false,
    };
    assert_eq!(
        sheet
            .set_sort(&paragraph.id, vec![on(&amount)])
            .unwrap_err(),
        Error::WrongKind
    );
    assert_eq!(
        sheet.set_sort(&id, vec![on(&files)]).unwrap_err(),
        Error::WrongKind
    );
    let refused = [
        (&amount, Match::Is(Cell::Text("5".into())), Error::WrongKind),
        (&amount, Match::Is(Cell::Number(f64::NAN)), Error::WrongKind),
        (&amount, Match::Is(Cell::Empty), Error::WrongKind),
        (&amount, Match::Contains("5".into()), Error::WrongKind),
        (&files, Match::Contains("x".into()), Error::WrongKind),
        (
            &note,
            Match::Contains("x".repeat(MAX_FILTER_TEXT + 1)),
            Error::TooLong,
        ),
    ];
    for (field, matches, error) in refused {
        assert_eq!(sheet.set_filter(&id, field, matches).unwrap_err(), error);
    }
    sheet.set_filter(&id, &files, Match::NotEmpty).unwrap();
    sheet
        .set_filter(&id, &files, Match::Is(Cell::Files(Vec::new())))
        .unwrap();
    sheet
        .set_filter(&id, &note, Match::Contains("x".into()))
        .unwrap();
}

#[test]
fn an_unticked_filter_finds_boxes_never_ticked() {
    let mut sheet = Sheet::new();
    let paid = sheet.field("Paid", FieldKind::Checkbox);
    let never = sheet.row(None);
    let ticked = sheet.row(None);
    sheet.set(&ticked, &paid, Cell::Checkbox(true)).unwrap();
    let query = RowQuery {
        filters: vec![Filter {
            field: paid,
            matches: Match::Is(Cell::Checkbox(false)),
        }],
        ..all()
    };
    let rows = sheet.workspace.rows(&sheet.block, &query).unwrap().rows;
    assert_eq!(rows.iter().map(|row| &row.id).collect::<Vec<_>>(), [&never]);
}

#[test]
fn a_select_option_takes_a_new_name_and_color_and_its_cells_keep_it() {
    let mut sheet = Sheet::new();
    let status = sheet.field("Status", FieldKind::Select);
    let done = option(&mut sheet.workspace, &sheet.block, &status, "Done");
    let row = sheet.row(None);
    sheet
        .set(&row, &status, Cell::Select(done.clone()))
        .unwrap();
    let block = sheet.block.clone();
    let edit = |field: &FieldId, option: &OptionId, name: &str, color: u8| Mutation::SetOption {
        block: block.clone(),
        field: field.clone(),
        option: option.clone(),
        name: name.into(),
        color,
    };
    let title = sheet.name_field();
    assert_eq!(
        sheet.edit(edit(&title, &done, "Finished", 4)).unwrap_err(),
        Error::WrongKind
    );
    let unknown = OptionId::parse(&"0".repeat(32)).unwrap();
    assert_eq!(
        sheet
            .edit(edit(&status, &unknown, "Finished", 4))
            .unwrap_err(),
        Error::NotFound
    );
    sheet.edit(edit(&status, &done, "Finished", 4)).unwrap();
    let options = sheet
        .database()
        .fields
        .into_iter()
        .find(|field| field.id == status)
        .unwrap()
        .options;
    assert_eq!(
        (
            options.len(),
            options[0].id.clone(),
            options[0].name.clone(),
            options[0].color
        ),
        (1, done.clone(), "Finished".to_string(), 4)
    );
    assert_eq!(sheet.cells(&all(), &status), [Cell::Select(done)]);
}

#[test]
fn a_number_field_keeps_its_format_and_refuses_a_bad_one() {
    let mut sheet = Sheet::new();
    let amount = sheet.field("Amount", FieldKind::Number);
    let text = sheet.name_field();
    let format = NumberFormat {
        style: NumberStyle::Currency("EUR".into()),
        decimals: Some(2),
        thousands: true,
    };
    let block = sheet.block.clone();
    let set = |field: &FieldId, format: NumberFormat| Mutation::SetFieldFormat {
        block: block.clone(),
        field: field.clone(),
        format,
    };
    sheet.edit(set(&amount, format.clone())).unwrap();
    let stored = |sheet: &mut Sheet| {
        sheet
            .database()
            .fields
            .into_iter()
            .find(|field| field.id == amount)
            .unwrap()
            .format
    };
    assert_eq!(stored(&mut sheet), format);
    assert_eq!(
        sheet.edit(set(&text, format.clone())).unwrap_err(),
        Error::WrongKind
    );
    let too_precise = NumberFormat {
        decimals: Some(9),
        ..format.clone()
    };
    assert_eq!(
        sheet.edit(set(&amount, too_precise)).unwrap_err(),
        Error::WrongKind
    );
    let lower_case = NumberFormat {
        style: NumberStyle::Currency("eur".into()),
        ..format.clone()
    };
    assert_eq!(
        sheet.edit(set(&amount, lower_case)).unwrap_err(),
        Error::WrongKind
    );
    assert_eq!(stored(&mut sheet), format);
}

#[test]
fn changing_a_field_s_kind_converts_its_values_and_keeps_the_rest_as_text() {
    let mut sheet = Sheet::new();
    let amount = sheet.field("Amount", FieldKind::Text);
    let mut last = None;
    for value in ["84.2", "1,200", "about 5", "2026-11-01"] {
        let added = sheet.row(last.as_ref());
        sheet
            .set(&added, &amount, Cell::Text(value.into()))
            .unwrap();
        last = Some(added);
    }
    sheet
        .edit(Mutation::SetFieldKind {
            block: sheet.block.clone(),
            field: amount.clone(),
            kind: FieldKind::Number,
        })
        .unwrap();
    assert_eq!(
        sheet.cells(&all(), &amount),
        [
            Cell::Number(84.2),
            Cell::Number(1200.0),
            Cell::Text("about 5".into()),
            Cell::Text("2026-11-01".into()),
        ]
    );
    sheet
        .edit(Mutation::SetFieldKind {
            block: sheet.block.clone(),
            field: amount.clone(),
            kind: FieldKind::Date,
        })
        .unwrap();
    assert_eq!(
        sheet.cells(&all(), &amount),
        [
            Cell::Text("84.2".into()),
            Cell::Text("1200".into()),
            Cell::Text("about 5".into()),
            Cell::Date("2026-11-01".into()),
        ]
    );
    for kind in [FieldKind::File, FieldKind::Formula, FieldKind::Button] {
        let refused = sheet.edit(Mutation::SetFieldKind {
            block: sheet.block.clone(),
            field: amount.clone(),
            kind,
        });
        assert_eq!(refused.unwrap_err(), Error::WrongKind);
    }
}

#[test]
fn leftover_text_in_a_number_column_groups_with_the_blank_cells() {
    let mut sheet = Sheet::new();
    let amount = sheet.field("Amount", FieldKind::Text);
    let first = sheet.row(None);
    let second = sheet.row(Some(&first));
    sheet
        .set(&first, &amount, Cell::Text("84.2".into()))
        .unwrap();
    sheet
        .set(&second, &amount, Cell::Text("about 5".into()))
        .unwrap();
    sheet
        .edit(Mutation::SetFieldKind {
            block: sheet.block.clone(),
            field: amount.clone(),
            kind: FieldKind::Number,
        })
        .unwrap();
    let groups = sheet
        .workspace
        .groups(&sheet.block, &all(), &amount)
        .unwrap();
    assert_eq!(
        groups
            .iter()
            .map(|group| (group.value.clone(), group.count))
            .collect::<Vec<_>>(),
        [(Cell::Empty, 1), (Cell::Number(84.2), 1)]
    );
    assert_eq!(
        groups[0].rows.iter().map(|row| &row.id).collect::<Vec<_>>(),
        [&second]
    );
}

#[test]
fn a_text_field_with_no_values_takes_the_kind_of_its_first_value_in_one_write() {
    let mut sheet = Sheet::new();
    let note = sheet.field("Note", FieldKind::Text);
    let first = sheet.row(None);
    let second = sheet.row(Some(&first));
    sheet
        .edit(Mutation::SetFirstCell {
            block: sheet.block.clone(),
            row: first.clone(),
            field: note.clone(),
            kind: FieldKind::Number,
            value: Cell::Number(12.0),
        })
        .unwrap();
    assert_eq!(
        sheet.database().fields.last().map(|field| field.kind),
        Some(FieldKind::Number)
    );
    assert_eq!(sheet.cells(&all(), &note)[0], Cell::Number(12.0));
    sheet.set(&second, &note, Cell::Number(3.0)).unwrap();
    let refused = sheet.edit(Mutation::SetFirstCell {
        block: sheet.block.clone(),
        row: first.clone(),
        field: note.clone(),
        kind: FieldKind::Date,
        value: Cell::Date("2026-11-01".into()),
    });
    assert_eq!(refused.unwrap_err(), Error::WrongKind);
    assert_eq!(
        sheet.database().fields.last().map(|field| field.kind),
        Some(FieldKind::Number)
    );
}

#[test]
fn changing_to_select_makes_an_option_per_value_and_back_to_text_keeps_names() {
    let mut sheet = Sheet::new();
    let label = sheet.field("Label", FieldKind::Text);
    let first = sheet.row(None);
    sheet
        .set(&first, &label, Cell::Text("Home".into()))
        .unwrap();
    let second = sheet.row(None);
    sheet
        .set(&second, &label, Cell::Text("Food".into()))
        .unwrap();
    let third = sheet.row(None);
    sheet
        .set(&third, &label, Cell::Text("Home".into()))
        .unwrap();
    sheet
        .edit(Mutation::SetFieldKind {
            block: sheet.block.clone(),
            field: label.clone(),
            kind: FieldKind::Select,
        })
        .unwrap();
    let options = sheet
        .database()
        .fields
        .into_iter()
        .find(|field| field.id == label)
        .unwrap()
        .options;
    let names: Vec<_> = options.iter().map(|option| option.name.clone()).collect();
    assert_eq!(names, ["Home", "Food"]);
    let values = sheet.cells(&all(), &label);
    assert_eq!(
        values,
        [
            Cell::Select(options[0].id.clone()),
            Cell::Select(options[1].id.clone()),
            Cell::Select(options[0].id.clone()),
        ]
    );
    sheet
        .edit(Mutation::SetFieldKind {
            block: sheet.block.clone(),
            field: label.clone(),
            kind: FieldKind::Text,
        })
        .unwrap();
    assert_eq!(
        sheet.cells(&all(), &label),
        [
            Cell::Text("Home".into()),
            Cell::Text("Food".into()),
            Cell::Text("Home".into()),
        ]
    );
}

#[test]
fn a_sort_or_filter_its_field_can_no_longer_answer_hides_nothing() {
    let mut sheet = Sheet::new();
    let amount = sheet.field("Amount", FieldKind::Text);
    for value in ["a", "b"] {
        let row = sheet.row(None);
        sheet.set(&row, &amount, Cell::Text(value.into())).unwrap();
    }
    sheet
        .edit(Mutation::SetFieldKind {
            block: sheet.block.clone(),
            field: amount.clone(),
            kind: FieldKind::Number,
        })
        .unwrap();
    let query = RowQuery {
        sorts: vec![Sort {
            field: amount.clone(),
            descending: false,
        }],
        filters: vec![Filter {
            field: amount.clone(),
            matches: Match::Contains("x".into()),
        }],
        ..all()
    };
    assert_eq!(sheet.rows(&query).count, 2);
}

#[test]
fn a_row_moved_into_another_group_takes_the_group_in_the_same_action() {
    let mut sheet = Sheet::new();
    let status = sheet.field("Status", FieldKind::Select);
    let todo = option(&mut sheet.workspace, &sheet.block, &status, "To do");
    let done = option(&mut sheet.workspace, &sheet.block, &status, "Done");
    let a = sheet.row(None);
    let b = sheet.row(Some(&a));
    sheet.set(&a, &status, Cell::Select(todo.clone())).unwrap();
    sheet.set(&b, &status, Cell::Select(done.clone())).unwrap();

    sheet
        .edit(Mutation::MoveRow {
            block: sheet.block.clone(),
            row: a.clone(),
            place: Place::After(b.clone()),
            group: Some((status.clone(), Cell::Select(done.clone()))),
        })
        .unwrap();
    assert_eq!(sheet.ids(&all()), [b.clone(), a.clone()]);
    assert_eq!(
        sheet.cells(&all(), &status),
        [Cell::Select(done.clone()), Cell::Select(done)]
    );

    sheet.workspace.undo(&owner()).unwrap().unwrap();
    assert_eq!(sheet.ids(&all()), [a.clone(), b]);
    assert_eq!(sheet.cells(&all(), &status)[0], Cell::Select(todo));
}

#[test]
fn a_moved_row_keeps_its_cells_at_its_new_place() {
    let mut sheet = Sheet::new();
    let name = sheet.name_field();
    let a = sheet.row(None);
    let b = sheet.row(Some(&a));
    let c = sheet.row(Some(&b));
    sheet.set(&c, &name, Cell::Text("Rent".into())).unwrap();
    let mut moved = |row: &RowId, place| {
        sheet.edit(Mutation::MoveRow {
            block: sheet.block.clone(),
            row: row.clone(),
            place,
            group: None,
        })
    };
    moved(&c, Place::First).unwrap();
    moved(&a, Place::After(b.clone())).unwrap();
    let missing = RowId::parse(&"0".repeat(32)).unwrap();
    assert_eq!(moved(&missing, Place::Last), Err(Error::NotFound));
    assert_eq!(sheet.ids(&all()), [c.clone(), b, a]);
    assert_eq!(sheet.cells(&all(), &name)[0], Cell::Text("Rent".into()));
}

#[test]
fn rows_moved_and_removed_among_many_keep_their_own_cells() {
    let mut sheet = Sheet::new();
    let amount = sheet.field("Amount", FieldKind::Text);
    let mut rows = Vec::new();
    for at in 0..200 {
        let row = sheet.row(rows.last());
        sheet
            .set(&row, &amount, Cell::Text(at.to_string()))
            .unwrap();
        rows.push(row);
    }
    let block = sheet.block.clone();
    sheet
        .edit(Mutation::MoveRow {
            block: block.clone(),
            row: rows[0].clone(),
            place: Place::After(rows[199].clone()),
            group: None,
        })
        .unwrap();
    sheet
        .edit(Mutation::RemoveRow {
            block: block.clone(),
            row: rows[100].clone(),
        })
        .unwrap();
    sheet
        .edit(Mutation::SetFieldKind {
            block,
            field: amount.clone(),
            kind: FieldKind::Number,
        })
        .unwrap();
    sheet.set(&rows[150], &amount, Cell::Number(-1.0)).unwrap();
    let mut expected: Vec<Cell> = (1..200)
        .filter(|at| *at != 100)
        .map(|at| Cell::Number(at as f64))
        .collect();
    expected.push(Cell::Number(0.0));
    let changed = expected
        .iter()
        .position(|cell| *cell == Cell::Number(150.0))
        .unwrap();
    expected[changed] = Cell::Number(-1.0);
    assert_eq!(sheet.cells(&all(), &amount), expected);
}
