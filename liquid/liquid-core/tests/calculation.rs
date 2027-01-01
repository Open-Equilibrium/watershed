use crate::common;

use common::*;
use liquid_core::{
    BlockId, Cell, Changed, ChartKind, ChartSetup, ChartSource, ChartValue, Created, Error,
    FieldId, FieldKind, LineId, LineSetup,
    LineStyle::{self, *},
    MAX_DEPTH, MAX_FORMULA, MAX_NESTING,
    Mutation::{self, *},
    PageId, SectionEdit, Used,
};

fn budget() -> (Workspace, PageId, PageId, BlockId, FieldId) {
    let (mut w, area, first) = private_page("Budget");
    let other = page(&mut w, &area, "Review");
    let (table, _) = table(&mut w, &first, "Expenses");
    let amount = field(&mut w, &table, "Amount", FieldKind::Number);
    for value in [900.0, 384.5] {
        filled_row(&mut w, &table, &amount, Cell::Number(value));
    }
    (w, first, other, table, amount)
}

fn line(label: &str, formula: &str, style: LineStyle) -> LineSetup {
    LineSetup {
        label: label.into(),
        formula: formula.into(),
        style,
    }
}

struct Report {
    page: PageId,
    block: BlockId,
    first: LineId,
}

impl Report {
    fn new(w: &mut Workspace, page: &PageId) -> Self {
        let (block, first) = calculation(w, page);
        Self {
            page: page.clone(),
            block,
            first,
        }
    }

    fn reference(&self, id: &LineId) -> String {
        format!("{{{}.{}.{id}}}", self.page, self.block)
    }

    fn read(&self, w: &mut Workspace) -> liquid_core::Calculation {
        w.calculation(&self.page, &self.block).unwrap().unwrap()
    }

    fn set(&self, w: &mut Workspace, id: &LineId, setup: LineSetup) {
        apply(w, line_change(&self.page, &self.block, id, setup)).unwrap();
    }

    fn add(&self, w: &mut Workspace, after: &LineId, line: LineSetup) -> Result<LineId, Error> {
        match apply(
            w,
            AddLine {
                page: self.page.clone(),
                block: self.block.clone(),
                after: Some(after.clone()),
                line,
            },
        )?
        .created
        {
            Some(Created::Line(line)) => Ok(line),
            other => panic!("a line, got {other:?}"),
        }
    }

    fn append(&self, w: &mut Workspace, lines: impl IntoIterator<Item = LineSetup>) -> Vec<LineId> {
        let mut ids = vec![self.first.clone()];
        for setup in lines {
            ids.push(self.add(w, ids.last().unwrap(), setup).unwrap());
        }
        ids
    }
}

#[test]
fn subtotals_and_cross_page_references_follow_edits_and_report_cycles_and_deleted_lines() {
    let (mut w, page, other, table, amount) = budget();
    let r = Report::new(&mut w, &page);
    r.set(&mut w, &r.first, line("Income", "", Heading));
    let ids = r.append(
        &mut w,
        [
            line("Salary", "3200", Plain),
            line("Side project", "450", Plain),
            line("Total income", "SUM(ABOVE)", Subtotal),
            line("Spending", "", Heading),
            line("Expenses", &format!("SUM({{{table}.{amount}}})"), Plain),
            line("Savings plan", "500", Plain),
            line("Total spending", "SUM(ABOVE)", Subtotal),
        ],
    );
    let balance = format!("{} − {}", r.reference(&ids[3]), r.reference(&ids[7]));
    let left = r
        .add(&mut w, &ids[7], line("Left over", &balance, Total))
        .unwrap();
    let lines = r.read(&mut w).lines;
    let shown: Vec<_> = lines
        .iter()
        .map(|line| (line.label.as_str(), line.value.to_string()))
        .collect();
    assert_eq!(
        shown,
        [
            ("Income", ""),
            ("Salary", "3200"),
            ("Side project", "450"),
            ("Total income", "3650"),
            ("Spending", ""),
            ("Expenses", "1284.5"),
            ("Savings plan", "500"),
            ("Total spending", "1784.5"),
            ("Left over", "1865.5")
        ]
        .map(|(name, value)| (name, value.to_owned()))
    );
    assert_eq!(lines[5].references, [Some("Expenses.Amount".into())]);
    assert_eq!(
        lines[8].references,
        [Some("Total income".into()), Some("Total spending".into())]
    );
    filled_row(&mut w, &table, &amount, Cell::Number(15.5));
    r.set(&mut w, &ids[3], line("Earned", "SUM(ABOVE)", Subtotal));
    let copy = Report::new(&mut w, &other);
    copy.set(
        &mut w,
        &copy.first,
        line("Left, twice", &format!("{} * 2", r.reference(&left)), Plain),
    );
    assert_eq!(copy.read(&mut w).lines[0].value.to_string(), "3700");
    apply(
        &mut w,
        RemoveLine {
            page,
            block: r.block.clone(),
            line: ids[7].clone(),
        },
    )
    .unwrap();
    r.set(
        &mut w,
        &ids[2],
        line("Side project", &r.reference(&left), Plain),
    );
    let lines = r.read(&mut w).lines;
    assert_eq!(lines.len(), 8);
    assert_eq!(lines[2].value.to_string(), "#REF!");
    assert_eq!(lines[7].value.to_string(), "#REF!");
    assert_eq!(lines[7].references, [Some("Earned".into()), None]);
}

#[test]
fn lines_are_checked_before_they_are_written() {
    let (mut w, _, page) = private_page("Budget");
    let r = Report::new(&mut w, &page);
    for (setup, error) in [
        (line("Line", "SUM(1,", Plain), Error::Formula { at: 6 }),
        (line(&"x".repeat(1_001), "", Plain), Error::TooLong),
        (
            line("", &"1".repeat(MAX_FORMULA + 1), Plain),
            Error::TooLong,
        ),
    ] {
        assert_eq!(r.add(&mut w, &r.first, setup), Err(error));
    }
    let table = table(&mut w, &page, "Expenses").0;
    assert_eq!(
        apply(
            &mut w,
            AddLine {
                page,
                block: table,
                after: None,
                line: line("", "", Plain)
            }
        ),
        Err(Error::NotFound)
    );
}

#[test]
fn chains_that_read_too_deep_or_too_nested_stop_with_an_error() {
    let depth = MAX_NESTING - 1;
    for (extra, nested, width, back, value) in [
        (MAX_DEPTH + 40, false, 1, 1, "1"),
        (MAX_DEPTH, true, 1, 2, "1"),
        (MAX_DEPTH, false, 2, 3, "2"),
    ] {
        let (mut w, _, page) = private_page("Chain");
        let r = Report::new(&mut w, &page);
        let ids = r.append(&mut w, std::iter::repeat_n(line("", "1", Plain), extra));
        for chain in ids.windows(width + 1) {
            let next = r.reference(&chain[1]);
            let formula = if nested {
                format!("{}{next}{}", "SUM(".repeat(depth), ")".repeat(depth))
            } else if width == 2 {
                format!("{next} + {}", r.reference(&chain[2]))
            } else {
                format!("{next} + 1")
            };
            r.set(&mut w, &chain[0], line("", &formula, Plain));
        }
        let lines = r.read(&mut w).lines;
        assert_eq!(lines[0].value.to_string(), "#REF!");
        assert_eq!(lines[lines.len() - back].value.to_string(), value);
    }
}

#[test]
fn a_chain_through_charts_counts_toward_the_same_depth() {
    let (mut w, _, page) = private_page("Chain");
    let last = Report::new(&mut w, &page);
    last.set(&mut w, &last.first, line("End", "1", Plain));
    let mut chain = vec![last];
    for _ in 0..MAX_DEPTH {
        let source = ChartSource::Calculation {
            page: page.clone(),
            block: chain[chain.len() - 1].block.clone(),
        };
        let plot = chart(&mut w, &page, source, ChartValue::Count);
        let above = Report::new(&mut w, &page);
        let sum = line("Sum", &format!("SUM({{{page}.{plot}}})"), Plain);
        above.set(&mut w, &above.first, sum);
        chain.push(above);
    }
    let steps_per_link = 2;
    let deepest = (MAX_DEPTH - 1) / steps_per_link;
    let value = chain[deepest + 1].read(&mut w).lines[0].value.to_string();
    assert_eq!(value, "#REF!");
}

#[test]
fn charts_group_table_values_and_plot_plain_lines_and_track_formula_readers() {
    let (mut w, page, other, table, amount) = budget();
    let paid = field(&mut w, &table, "Paid", FieldKind::Checkbox);
    let id = w.rows(&table, &all()).unwrap().rows[0].id.clone();
    set_cell(&mut w, &table, &id, &paid, Cell::Checkbox(true));
    let chart = chart_block(&mut w, &page);
    let read = |w: &mut Workspace| w.chart(&page, &chart).unwrap().unwrap();
    let draw = |w: &mut Workspace, setup| apply(w, chart_change(&page, &chart, setup));
    let points = |w: &mut Workspace| {
        read(w)
            .points
            .into_iter()
            .map(|p| (p.label, p.value))
            .collect::<Vec<_>>()
    };
    let empty = read(&mut w);
    assert_eq!((empty.setup.source, empty.points.len()), (None, 0));
    let mut setup = ChartSetup {
        source: Some(ChartSource::Table(table.clone())),
        group: Some(paid.clone()),
        value: ChartValue::Sum(amount.clone()),
        ..Default::default()
    };
    draw(&mut w, setup.clone()).unwrap();
    assert_eq!(read(&mut w).source_name.as_deref(), Some("Expenses"));
    assert_eq!(
        points(&mut w),
        [("No".into(), 384.5), ("Yes".into(), 900.0)]
    );
    let r = Report::new(&mut w, &page);
    r.set(&mut w, &r.first, line("Rent", "900", Plain));
    r.append(
        &mut w,
        [
            line("Food", "384.5", Plain),
            line("Total", "SUM(ABOVE)", Total),
        ],
    );
    for refused in [
        ChartSetup {
            group: Some(amount),
            ..setup.clone()
        },
        ChartSetup {
            value: ChartValue::Sum(paid),
            ..setup.clone()
        },
        ChartSetup {
            source: Some(ChartSource::Table(r.block.clone())),
            ..setup.clone()
        },
    ] {
        assert!(draw(&mut w, refused).is_err());
    }
    draw(
        &mut w,
        ChartSetup {
            kind: ChartKind::Pie,
            source: Some(ChartSource::Calculation {
                page: page.clone(),
                block: r.block,
            }),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(
        points(&mut w),
        [("Rent".into(), 900.0), ("Food".into(), 384.5)]
    );
    setup.group = None;
    draw(
        &mut w,
        ChartSetup {
            value: ChartValue::Count,
            ..setup.clone()
        },
    )
    .unwrap();
    assert_eq!(points(&mut w), [("Expenses".into(), 2.0)]);
    draw(&mut w, setup).unwrap();
    let reader = Report::new(&mut w, &other);
    let reference = format!("{{{page}.{chart}}}");
    reader.set(
        &mut w,
        &reader.first,
        line("Spent", &format!("SUM({reference}) * 2"), Plain),
    );
    let calc = reader.read(&mut w);
    assert_eq!(calc.lines[0].value.to_string(), "2569");
    assert_eq!(
        calc.uses,
        [
            Used::Table(table.clone()),
            Used::Block(page.clone(), chart.clone())
        ]
    );
    let doubled = field(&mut w, &table, "Doubled", FieldKind::Formula);
    let formula = formula_change(&table, &doubled, &reference);
    let told = apply(&mut w, formula).unwrap().changed;
    assert!(told.contains(&Changed::Block(page.clone(), chart.clone())));
    let mut expected = vec![Used::Table(table.clone()), Used::Block(other, reader.block)];
    expected.sort();
    assert_eq!(read(&mut w).used_by, expected);
    let block = table.clone();
    apply(&mut w, DeleteTable { block }).unwrap();
    assert!(read(&mut w).uses.contains(&Used::Table(table)));
}

#[test]
fn a_chart_of_a_file_that_cannot_be_read_gives_a_formula_no_sum() {
    let (mut w, area, page) = private_page("Budget");
    let folder = Folder::new("missing-source");
    let path = folder.0.join("ledger.csv");
    std::fs::write(&path, "Date,Amount\n2026-10-24,900\n").unwrap();
    let added = w.add_source(&owner(), &area, None, path.to_str().unwrap());
    let Some(Created::Source(source)) = added.unwrap().created else {
        panic!("a Source")
    };
    let of_file = chart(
        &mut w,
        &page,
        ChartSource::Source(source),
        ChartValue::Count,
    );
    let watch = Watch::new(&mut w, &page, &[format!("SUM({{{page}.{of_file}}})")]);
    std::fs::remove_file(&path).unwrap();
    watch.cells_show(&mut w, &["#REF!"]);
}

struct Watch {
    totals: BlockId,
    page: PageId,
    stored: Vec<BlockId>,
}

impl Watch {
    fn new(w: &mut Workspace, page: &PageId, formulas: &[String]) -> Self {
        let totals = common::table(w, page, "Totals").0;
        row(w, &totals);
        for (at, formula) in formulas.iter().enumerate() {
            let set = SetFieldFormula {
                block: totals.clone(),
                field: field(w, &totals, &format!("Total {at}"), FieldKind::Formula),
                formula: formula.clone(),
            };
            apply(w, set).unwrap();
        }
        let stored = formulas.iter().map(|formula| value(w, page, formula));
        Self {
            stored: stored.collect(),
            totals,
            page: page.clone(),
        }
    }

    fn shows(&self, w: &mut Workspace, expected: &[&str]) {
        self.cells_show(w, expected);
        self.values_show(w, expected);
    }

    fn cells_show(&self, w: &mut Workspace, expected: &[&str]) {
        let computed = w.rows(&self.totals, &all()).unwrap().rows[0]
            .computed
            .clone();
        let computed = computed.iter().map(|(_, value)| value.to_string());
        assert_eq!(computed.collect::<Vec<_>>(), expected);
    }

    fn values_show(&self, w: &mut Workspace, expected: &[&str]) {
        let texts = self.stored.iter();
        let texts = texts.map(|text| paragraphs(w, &self.page, text).unwrap().concat());
        assert_eq!(texts.collect::<Vec<_>>(), expected);
    }
}

fn value(w: &mut Workspace, page: &PageId, formula: &str) -> BlockId {
    let block = section(w, page, None, "").0;
    let value = SectionEdit::Value {
        at: 1,
        formula: formula.into(),
    };
    apply(w, section_edit(page, &block, value)).unwrap();
    block
}

#[test]
fn what_is_on_a_deleted_page_reads_as_a_deleted_table_does_until_it_returns() {
    let (mut w, page, other, table, amount) = budget();
    move_to_area(&mut w, &table);
    let source = ChartSource::Table(table.clone());
    let value_of = ChartValue::Sum(amount.clone());
    let own = chart(&mut w, &page, source.clone(), value_of.clone());
    let report = Report::new(&mut w, &page);
    let spent = line("Spent", &format!("SUM({{{table}.{amount}}})"), Plain);
    report.set(&mut w, &report.first, spent);
    let lines = ChartSource::Calculation {
        page: page.clone(),
        block: report.block.clone(),
    };
    let over_lines = chart(&mut w, &other, lines, ChartValue::Count);
    let tasks = common::table(&mut w, &other, "Tasks").0;
    let task = row(&mut w, &tasks);
    let of_task = w.row_page(&tasks, &task).unwrap();
    let on_task = chart(&mut w, &of_task, source, value_of);
    let old = common::table(&mut w, &other, "Old").0;
    let cost = field(&mut w, &old, "Cost", FieldKind::Number);
    filled_row(&mut w, &old, &cost, Cell::Number(1284.5));
    let reads = [
        format!("SUM({{{page}.{own}}})"),
        report.reference(&report.first),
        format!("SUM({{{other}.{over_lines}}})"),
        format!("SUM({{{of_task}.{on_task}}})"),
        format!("SUM({{{old}.{cost}}})"),
    ];
    let beside = [&reads[0], &reads[1]].map(|read| value(&mut w, &page, read));
    let watch = Watch::new(&mut w, &other, &reads);
    let told = |page: &PageId, block: &BlockId| Changed::Block(page.clone(), block.clone());
    let sum = "1284.5";
    let gone = "#REF!";
    watch.shows(&mut w, &[sum; 5]);
    let steps = [
        (
            row_removal(&tasks, &task),
            vec![told(&of_task, &on_task)],
            [sum, sum, sum, gone, sum],
        ),
        (
            DeleteTable { block: old.clone() },
            vec![Changed::Table(old)],
            [sum, sum, sum, sum, gone],
        ),
        (
            DeletePage { page: page.clone() },
            vec![told(&page, &own), told(&page, &report.block)],
            [gone, gone, gone, sum, sum],
        ),
    ];
    for (mutation, told, shown) in steps {
        let left = apply(&mut w, mutation).unwrap();
        assert!(told.iter().all(|told| left.changed.contains(told)));
        watch.shows(&mut w, &shown);
        let back = w.undo(&owner()).unwrap().unwrap();
        assert!(told.iter().all(|told| back.changed.contains(told)));
        watch.shows(&mut w, &[sum; 5]);
    }
    apply(&mut w, DeletePage { page: page.clone() }).unwrap();
    for block in beside {
        assert_eq!(paragraphs(&mut w, &page, &block).unwrap(), [sum]);
    }
    assert_eq!(report.read(&mut w).lines[0].value.to_string(), sum);
}

#[test]
fn a_chart_groups_csv_dates_in_order_and_releases_the_source_when_repointed() {
    let (mut w, area, page) = private_page("Ledger");
    let folder = Folder::new("dated");
    let path = folder.0.join("ledger.csv");
    std::fs::write(
        &path,
        "Date,Amount\n2026-03-01,10\n2026-01-02,4\n2026-03-01,16\n",
    )
    .unwrap();
    let made = w.add_source(&owner(), &area, None, path.to_str().unwrap());
    let source = id_of!(Source, made.unwrap().created.unwrap());
    let csv = table_of(&w.source_root(&source).unwrap(), "");
    let input = ChartSource::Source(source.clone());
    let plot = chart(&mut w, &page, input.clone(), ChartValue::Count);
    let set = |value| Mutation::SetChart {
        page: page.clone(),
        block: plot.clone(),
        setup: ChartSetup {
            source: Some(input.clone()),
            group: Some(csv.columns[0].id.clone()),
            value,
            ..Default::default()
        },
    };
    assert_eq!(
        apply(&mut w, set(ChartValue::Sum(csv.columns[0].id.clone()))),
        Err(Error::WrongKind)
    );
    apply(&mut w, set(ChartValue::Average(csv.columns[1].id.clone()))).unwrap();
    assert_eq!(w.source_users(&source).unwrap()[0].block, plot);
    let read = w.chart(&page, &plot).unwrap().unwrap();
    assert_eq!(
        read.points
            .iter()
            .map(|p| (p.label.as_str(), p.value))
            .collect::<Vec<_>>(),
        [("2026-01-02", 4.), ("2026-03-01", 13.)]
    );
    apply(&mut w, chart_change(&page, &plot, ChartSetup::default())).unwrap();
    assert!(w.chart(&page, &plot).unwrap().unwrap().points.is_empty());
    assert!(w.source_users(&source).unwrap().is_empty());
}

#[test]
fn preview_calculations_read_tables_without_restoring_them() {
    let (mut w, first, page, table, amount) = budget();
    let r = Report::new(&mut w, &page);
    let sum = format!("SUM({{{table}.{amount}}})");
    r.set(&mut w, &r.first, line("Expenses", &sum, Plain));
    let at = versions(&mut w, &page)[0].clone();
    let expected = liquid_core::Value::Number(1284.5);
    assert_eq!(r.read(&mut w).lines[0].value, expected);
    let mut preview = w.preview(&page, &at).unwrap();
    assert_eq!(r.read(&mut preview).lines[0].value, expected);
    let total = Report::new(&mut w, &first);
    total.set(
        &mut w,
        &total.first,
        line("Total", &r.reference(&r.first), Plain),
    );
    let before = versions(&mut w, &first)[0].clone();
    filled_row(&mut w, &table, &amount, Cell::Number(25.0));
    r.set(&mut w, &r.first, line("Expenses", "0", Plain));
    let mut earlier = w.preview(&first, &before).unwrap();
    assert_eq!(total.read(&mut earlier).lines[0].value, expected);
    w.restore(&owner(), &page, &at).unwrap();
    assert_eq!(r.read(&mut w).lines[0].value.to_string(), "1309.5");
}

#[test]
fn a_calculation_follows_the_day_used_by_today() {
    let (mut w, _, page) = private_page("Calendar");
    let r = Report::new(&mut w, &page);
    r.set(&mut w, &r.first, line("Date", "TODAY()", Plain));
    assert_eq!(r.read(&mut w).uses, [Used::Today]);
    r.add(&mut w, &r.first, line("Time", "NOW()", Plain))
        .unwrap();
    w.on_one_day(|w| {
        let before = r.read(w);
        liquid_core::passed::on_this_thread(86_400_000);
        let after = r.read(w);
        liquid_core::passed::on_this_thread(0);
        assert_eq!(before.lines, after.lines);
    });
}

fn grouped(
    w: &mut Workspace,
    page: &PageId,
    table: &BlockId,
    value: ChartValue,
    kind: ChartKind,
) -> BlockId {
    let group = first_field(w, table);
    let plot = chart_block(w, page);
    let setup = ChartSetup {
        kind,
        source: Some(ChartSource::Table(table.clone())),
        group: Some(group),
        value,
        ..Default::default()
    };
    apply(w, chart_change(page, &plot, setup)).unwrap();
    plot
}

#[test]
fn a_pie_shows_the_first_hundred_groups_but_refuses_a_partial_sum() {
    let (mut w, _, page) = private_page("Budget");
    let (table, _) = table(&mut w, &page, "Expenses");
    let group = first_field(&mut w, &table);
    let amount = field(&mut w, &table, "Amount", FieldKind::Number);
    let plot = grouped(
        &mut w,
        &page,
        &table,
        ChartValue::Sum(amount.clone()),
        ChartKind::Pie,
    );
    let r = Report::new(&mut w, &page);
    r.set(
        &mut w,
        &r.first,
        line("Sum", &format!("SUM({{{page}.{plot}}})"), Plain),
    );
    let add = |w: &mut Workspace, i: usize, n| {
        row_with(
            w,
            &table,
            vec![
                (group.clone(), Cell::Text(format!("Group {i}"))),
                (amount.clone(), Cell::Number(n)),
            ],
        );
    };
    for i in 0..100 {
        add(&mut w, i, 1.);
    }
    assert_eq!(r.read(&mut w).lines[0].value.to_string(), "100");
    add(&mut w, 100, 1000.);
    assert_eq!(r.read(&mut w).lines[0].value.to_string(), "#REF!");
    let chart = w.chart(&page, &plot).unwrap().unwrap();
    assert!(chart.problem.unwrap().says(true).contains("101"));
    assert_eq!(chart.points.len(), 100);
    assert_eq!(chart.points[99].label, "Group 99");
}

#[test]
fn a_chart_average_omits_blank_groups_and_keeps_real_zeroes() {
    let (mut w, _, page) = private_page("Budget");
    let (table, _) = table(&mut w, &page, "Expenses");
    let group = first_field(&mut w, &table);
    let amount = field(&mut w, &table, "Amount", FieldKind::Number);
    let plot = grouped(
        &mut w,
        &page,
        &table,
        ChartValue::Average(amount.clone()),
        ChartKind::Bar,
    );
    filled_row(&mut w, &table, &amount, Cell::Number(10.));
    let b = filled_row(&mut w, &table, &group, Cell::Text("B".into()));
    let r = Report::new(&mut w, &page);
    r.set(
        &mut w,
        &r.first,
        line("Mean", &format!("AVERAGE({{{page}.{plot}}})"), Plain),
    );
    assert_eq!(r.read(&mut w).lines[0].value.to_string(), "10");
    set_cell(&mut w, &table, &b, &amount, Cell::Number(0.));
    assert_eq!(r.read(&mut w).lines[0].value.to_string(), "5");
}

#[test]
fn a_daily_csv_shows_the_latest_hundred_days() {
    let (mut w, area, page) = private_page("Ledger");
    let folder = Folder::new("review-daily");
    let path = folder.0.join("daily.csv");
    let mut text = String::from("Date,Amount\n");
    for month in (1..=6).rev() {
        for day in 1..=20 {
            text.push_str(&format!("2026-{month:02}-{day:02},1\n"));
        }
    }
    std::fs::write(&path, text).unwrap();
    let made = w.add_source(&owner(), &area, None, path.to_str().unwrap());
    let source = id_of!(Source, made.unwrap().created.unwrap());
    let csv = table_of(&w.source_root(&source).unwrap(), "");
    let plot = chart_block(&mut w, &page);
    let setup = ChartSetup {
        kind: ChartKind::Line,
        source: Some(ChartSource::Source(source)),
        group: Some(csv.columns[0].id.clone()),
        value: ChartValue::Sum(csv.columns[1].id.clone()),
        ..Default::default()
    };
    apply(&mut w, chart_change(&page, &plot, setup)).unwrap();
    let read = w.chart(&page, &plot).unwrap().unwrap();
    assert_eq!(read.points.len(), 100);
    assert_eq!(read.points[0].label, "2026-02-01");
    assert_eq!(read.points[99].label, "2026-06-20");
    assert!(read.problem.unwrap().says(true).contains("120"));
}

#[test]
fn numeric_calculation_labels_show_the_highest_hundred_in_order() {
    let (mut w, _, page) = private_page("Ledger");
    let r = Report::new(&mut w, &page);
    r.append(
        &mut w,
        (1..=105).rev().map(|n| line(&n.to_string(), "1", Plain)),
    );
    let source = ChartSource::Calculation {
        page: page.clone(),
        block: r.block,
    };
    let plot = chart(&mut w, &page, source, ChartValue::Count);
    let read = w.chart(&page, &plot).unwrap().unwrap();
    assert_eq!(read.points.len(), 100);
    assert_eq!(read.points[0].label, "6");
    assert_eq!(read.points[99].label, "105");
    assert!(read.problem.unwrap().says(true).contains("105"));
}

fn dated_sum(
    unit: liquid_core::GroupUnit,
    days: impl IntoIterator<Item = String>,
) -> (liquid_core::Chart, String) {
    let (mut w, _, page) = private_page("Ledger");
    let (table, _) = table(&mut w, &page, "Invoices");
    let date = field(&mut w, &table, "Date", FieldKind::Date);
    for day in days {
        filled_row(&mut w, &table, &date, Cell::Date(day));
    }
    let plot = chart_block(&mut w, &page);
    let setup = ChartSetup {
        kind: ChartKind::Line,
        unit,
        source: Some(ChartSource::Table(table)),
        group: Some(date),
        ..Default::default()
    };
    apply(&mut w, chart_change(&page, &plot, setup)).unwrap();
    let r = Report::new(&mut w, &page);
    r.set(
        &mut w,
        &r.first,
        line("Sum", &format!("SUM({{{page}.{plot}}})"), Plain),
    );
    let sum = r.read(&mut w).lines[0].value.to_string();
    (w.chart(&page, &plot).unwrap().unwrap(), sum)
}

#[test]
fn a_year_of_daily_rows_is_drawn_and_summed_in_full() {
    let mut day = jiff::civil::date(2025, 1, 1);
    let days = (0..365).map(|_| {
        let label = day.to_string();
        day = day.tomorrow().unwrap();
        label
    });
    let (read, sum) = dated_sum(liquid_core::GroupUnit::Day, days);
    assert_eq!(read.points.len(), 365);
    assert!(read.problem.is_none());
    assert_eq!(sum, "365");
}

#[test]
fn a_long_month_axis_reports_the_full_span_and_refuses_a_partial_count() {
    let days = ["1990-01-01".into(), "2025-12-01".into()];
    let (read, sum) = dated_sum(liquid_core::GroupUnit::Month, days);
    assert_eq!(sum, "#REF!");
    assert_eq!(read.axis.unwrap().steps.len(), 400);
    assert!(read.problem.unwrap().says(true).contains("432"));
}
