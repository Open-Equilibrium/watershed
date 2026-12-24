#![allow(clippy::unwrap_used)]

mod common;

use common::*;
use liquid_core::{
    BlockId, Cell, Changed, ChartSetup, ChartSource, ChartValue, Created, Error, FieldId,
    FieldKind, LineId, LineSetup,
    LineStyle::{self, *},
    MAX_DEPTH, MAX_FORMULA, MAX_NESTING,
    Mutation::{self, *},
    PageId, Purge, SectionEdit, Shown, Used,
};

fn budget() -> (Workspace, PageId, PageId, BlockId, FieldId) {
    let (mut w, area, first) = private_page("Budget");
    let other = page(&mut w, &area, "Review");
    let (table, _) = table(&mut w, &first, "Expenses");
    let amount = field(&mut w, &table, "Amount", FieldKind::Number);
    for value in [900.0, 384.5] {
        let id = row(&mut w, &table);
        set_cell(&mut w, &table, &id, &amount, Cell::Number(value));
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
        apply(
            w,
            SetLine {
                page: self.page.clone(),
                block: self.block.clone(),
                line: id.clone(),
                setup,
            },
        )
        .unwrap();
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
    let extra = row(&mut w, &table);
    set_cell(&mut w, &table, &extra, &amount, Cell::Number(15.5));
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
        let below = &chain[chain.len() - 1];
        let plot = chart_block(&mut w, &page);
        let setup = ChartSetup {
            source: Some(ChartSource::Calculation {
                page: page.clone(),
                block: below.block.clone(),
            }),
            ..Default::default()
        };
        apply(
            &mut w,
            SetChart {
                page: page.clone(),
                block: plot.clone(),
                setup,
            },
        )
        .unwrap();
        let above = Report::new(&mut w, &page);
        let sum = line("Sum", &format!("SUM({{{page}.{plot}}})"), Plain);
        above.set(&mut w, &above.first, sum);
        chain.push(above);
    }
    let shown = |w: &mut Workspace, at: usize| chain[at].read(w).lines[0].value.to_string();
    let steps_per_link = 2;
    let deepest = (MAX_DEPTH - 1) / steps_per_link;
    assert_eq!(shown(&mut w, deepest), "1");
    assert_eq!(shown(&mut w, deepest + 1), "#REF!");
    assert_eq!(shown(&mut w, MAX_DEPTH), "#REF!");
    assert_eq!(shown(&mut w, 0), "1");

    let twice = Report::new(&mut w, &page);
    let ids = twice.append(&mut w, [line("", "", Plain)]);
    let cut = &chain[deepest + 1];
    let fallback = format!("IFERROR({}, 7)", cut.reference(&cut.first));
    twice.set(&mut w, &ids[1], line("", &fallback, Plain));
    let read = twice.reference(&ids[1]);
    twice.set(
        &mut w,
        &twice.first,
        line("", &format!("{read} + {read}"), Plain),
    );
    let values: Vec<_> = twice
        .read(&mut w)
        .lines
        .iter()
        .map(|line| line.value.to_string())
        .collect();
    assert_eq!(values, ["14", "7"]);
}

#[test]
fn charts_group_table_values_and_plot_plain_lines_and_track_formula_readers() {
    let (mut w, page, other, table, amount) = budget();
    let paid = field(&mut w, &table, "Paid", FieldKind::Checkbox);
    let id = w.rows(&table, &all()).unwrap().rows[0].id.clone();
    set_cell(&mut w, &table, &id, &paid, Cell::Checkbox(true));
    let chart = chart_block(&mut w, &page);
    let read = |w: &mut Workspace| w.chart(&page, &chart).unwrap().unwrap();
    let draw = |w: &mut Workspace, setup| {
        apply(
            w,
            SetChart {
                page: page.clone(),
                block: chart.clone(),
                setup,
            },
        )
    };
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
            group: Some(amount.clone()),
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
            kind: liquid_core::ChartKind::Pie,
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
    let formula = SetFieldFormula {
        block: table.clone(),
        field: doubled,
        formula: reference,
    };
    let told = apply(&mut w, formula).unwrap().changed;
    assert!(told.contains(&Changed::Block(page.clone(), chart.clone())));
    let mut expected = vec![Used::Table(table), Used::Block(other, reader.block)];
    expected.sort();
    assert_eq!(read(&mut w).used_by, expected);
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
    let edit = EditSection {
        page: page.clone(),
        block: block.clone(),
        edits: vec![value],
    };
    apply(w, edit).unwrap();
    block
}

#[test]
fn what_is_on_a_deleted_page_reads_as_a_deleted_table_does_until_it_returns() {
    let (mut w, page, other, table, amount) = budget();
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
    let paid = row(&mut w, &old);
    set_cell(&mut w, &old, &paid, &cost, Cell::Number(1284.5));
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
            RemoveRow {
                block: tasks.clone(),
                row: task.clone(),
            },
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
fn a_chart_whose_table_or_source_is_deleted_has_no_sum_until_it_returns() {
    let (mut w, area, page) = private_page("Budget");
    let table = common::table(&mut w, &page, "Expenses").0;
    let amount = field(&mut w, &table, "Amount", FieldKind::Number);
    let paid = row(&mut w, &table);
    set_cell(&mut w, &table, &paid, &amount, Cell::Number(900.0));
    let folder = Folder::new("gone-source");
    let path = folder.0.join("ledger.csv");
    std::fs::write(&path, "Date,Amount\n2026-10-24,900\n").unwrap();
    let added = w.add_source(&owner(), &area, None, path.to_str().unwrap());
    let Some(Created::Source(source)) = added.unwrap().created else {
        panic!("a Source")
    };
    let Shown::Table(csv) = w.source_file(&source, "").unwrap().shown else {
        panic!("a table")
    };
    let of_table = ChartSource::Table(table.clone());
    let of_table = chart(&mut w, &page, of_table, ChartValue::Sum(amount));
    let of_source = ChartSource::Source(source.clone());
    let column = ChartValue::Sum(csv.columns[1].id.clone());
    let of_source = chart(&mut w, &page, of_source, column);
    let reads = [&of_table, &of_source].map(|chart| format!("SUM({{{page}.{chart}}})"));
    let watch = Watch::new(&mut w, &page, &reads);
    watch.shows(&mut w, &["900"; 2]);

    let delete = DeleteTable {
        block: table.clone(),
    };
    apply(&mut w, delete).unwrap();
    watch.shows(&mut w, &["#REF!", "900"]);
    let used = Used::Table(table);
    assert!(w.rows(&watch.totals, &all()).unwrap().uses.contains(&used));
    let drawn = w.chart(&page, &of_table).unwrap().unwrap();
    assert!(drawn.uses.contains(&used) && drawn.points.is_empty());
    w.undo(&owner()).unwrap().unwrap();
    watch.shows(&mut w, &["900"; 2]);

    let told = Changed::Block(page.clone(), of_source);
    let remove = RemoveSource {
        source: source.clone(),
    };
    let left = apply(&mut w, remove.clone()).unwrap();
    assert!(left.changed.contains(&told));
    watch.shows(&mut w, &["900", "#REF!"]);
    let back = w.undo(&owner()).unwrap().unwrap();
    assert!(back.changed.contains(&told));
    watch.shows(&mut w, &["900"; 2]);
    apply(&mut w, remove).unwrap();
    let purged = w.purge(&owner(), &Purge::Source(source)).unwrap();
    assert!(purged.changed.contains(&told));
}

#[test]
fn a_chart_whose_file_cannot_be_read_has_no_sum_until_the_file_is_back() {
    let (mut w, area, page) = private_page("Budget");
    let table = common::table(&mut w, &page, "Expenses").0;
    let amount = field(&mut w, &table, "Amount", FieldKind::Number);
    let paid = row(&mut w, &table);
    let pay = |w: &mut Workspace, sum| set_cell(w, &table, &paid, &amount, Cell::Number(sum));
    pay(&mut w, 5.0);
    let folder = Folder::new("missing-source");
    let path = folder.0.join("ledger.csv");
    let ledger = |sum: &str| std::fs::write(&path, format!("Date,Amount\n2026-10-24,{sum}\n"));
    ledger("900").unwrap();
    let added = w.add_source(&owner(), &area, None, path.to_str().unwrap());
    let Some(Created::Source(source)) = added.unwrap().created else {
        panic!("a Source")
    };
    let Shown::Table(csv) = w.source_file(&source, "").unwrap().shown else {
        panic!("a table")
    };
    let column = csv.columns[1].id.clone();
    let of_file = ChartSource::Source(source.clone());
    let of_file = chart(&mut w, &page, of_file, ChartValue::Sum(column.clone()));
    let report = Report::new(&mut w, &page);
    let spent = line("Spent", &format!("SUM({{{page}.{of_file}}})"), Plain);
    report.set(&mut w, &report.first, spent);
    let lines = ChartSource::Calculation {
        page: page.clone(),
        block: report.block.clone(),
    };
    let of_chart = chart(&mut w, &page, lines, ChartValue::Count);
    let reads = [
        format!("SUM({{{page}.{of_file}}})"),
        format!("SUM({{{page}.{of_chart}}})"),
        format!("SUM({{{source}.{column}}})"),
    ];
    let watch = Watch::new(&mut w, &page, &reads);
    watch.shows(&mut w, &["900"; 3]);
    let both = section(&mut w, &page, None, "").0;
    let sums = [&reads[0], &format!("SUM({{{table}.{amount}}})")];
    let edits = sums.map(|formula| SectionEdit::Value {
        at: 1,
        formula: formula.clone(),
    });
    let edit = EditSection {
        page: page.clone(),
        block: both.clone(),
        edits: edits.into(),
    };
    apply(&mut w, edit).unwrap();
    let beside = |w: &mut Workspace| paragraphs(w, &page, &both).unwrap().concat();
    assert_eq!(beside(&mut w), "5900");

    std::fs::remove_file(&path).unwrap();
    for unreadable in [false, true] {
        if unreadable {
            std::fs::create_dir(&path).unwrap();
        }
        watch.cells_show(&mut w, &["#REF!"; 3]);
        common::page(&mut w, &area, "Another");
        watch.values_show(&mut w, &["900"; 3]);
        let new = value(&mut w, &page, &reads[0]);
        assert_eq!(paragraphs(&mut w, &page, &new).unwrap(), ["#REF!"]);
    }
    pay(&mut w, 6.0);
    assert_eq!(beside(&mut w), "6900");

    std::fs::remove_dir(&path).unwrap();
    ledger("950").unwrap();
    watch.cells_show(&mut w, &["950"; 3]);
    common::page(&mut w, &area, "Later");
    watch.values_show(&mut w, &["950"; 3]);
    assert_eq!(beside(&mut w), "6950");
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
    let Some(Created::Source(source)) = w
        .add_source(&owner(), &area, None, path.to_str().unwrap())
        .unwrap()
        .created
    else {
        panic!()
    };
    let Shown::Table(csv) = w.source_file(&source, "").unwrap().shown else {
        panic!()
    };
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
    apply(
        &mut w,
        Mutation::SetChart {
            page: page.clone(),
            block: plot.clone(),
            setup: ChartSetup::default(),
        },
    )
    .unwrap();
    assert!(w.chart(&page, &plot).unwrap().unwrap().points.is_empty());
    assert!(w.source_users(&source).unwrap().is_empty());
}
