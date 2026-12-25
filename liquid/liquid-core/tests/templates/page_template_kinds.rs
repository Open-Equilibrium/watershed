use super::brought_templates::{as_template, page};
use super::*;
use liquid_core::{Filter, Match, TextStyle};

struct Table {
    w: Workspace,
    area: AreaId,
    table: BlockId,
    draft: PageId,
}

impl Table {
    fn new(name: &str) -> Self {
        let (mut w, area, _) = private_page("Notes");
        let table = table_in_area(&mut w, &area, name);
        let draft = page(&mut w, &area, None, name);
        Self {
            w,
            area,
            table,
            draft,
        }
    }

    fn set(&mut self) {
        let template = as_template(&mut self.w, &self.draft, Copied::default());
        let set = page_template::sets(&self.table, Some(&template));
        apply(&mut self.w, set).unwrap();
    }

    fn row(&mut self) -> PageId {
        let row = common::row(&mut self.w, &self.table);
        self.w.row_page(&self.table, &row).unwrap()
    }
}

#[test]
fn the_page_of_every_project_shows_its_own_tasks_and_their_sum() {
    let mut t = Table::new("Projects");
    let tasks = table_in_area(&mut t.w, &t.area, "Tasks");
    let hours = field(&mut t.w, &tasks, "Hours", Kind::Number);
    let project = field(&mut t.w, &tasks, "Project", Kind::Link);
    let link = SetFieldLink {
        block: tasks.clone(),
        field: project.clone(),
        table: Some(t.table.clone()),
    };
    apply(&mut t.w, link).unwrap();
    let filters = vec![Filter {
        field: project.clone(),
        matches: Match::ThisRow,
    }];
    let chart = chart_block(&mut t.w, &t.draft);
    let sum = SetChart {
        page: t.draft.clone(),
        block: chart,
        setup: liquid_core::ChartSetup {
            source: Some(ChartSource::Table(tasks.clone())),
            value: ChartValue::Sum(hours.clone()),
            filters,
            ..Default::default()
        },
    };
    apply(&mut t.w, sum).unwrap();
    t.set();
    let mut pages = Vec::new();
    for spent in [2.0, 5.0] {
        let row = common::row(&mut t.w, &t.table);
        let task = common::row(&mut t.w, &tasks);
        set_cell(&mut t.w, &tasks, &task, &hours, Cell::Number(spent));
        set_cell(
            &mut t.w,
            &tasks,
            &task,
            &project,
            Cell::Links(vec![row.clone()]),
        );
        pages.push((t.w.row_page(&t.table, &row).unwrap(), spent));
    }
    for written in [false, true] {
        for (page, spent) in &pages {
            if written {
                section(&mut t.w, page, None, "Kick-off on Friday");
            }
            let views = t.w.views(page, 0, 10).unwrap().into_iter();
            let mut charts = views.filter(|view| view.kind == BlockKind::Chart);
            let block = charts.next().unwrap().block;
            let chart = t.w.chart(page, &block).unwrap().unwrap();
            let sum: f64 = chart.points.iter().map(|point| point.value).sum();
            assert!((sum - spent).abs() < f64::EPSILON);
        }
    }
}

#[test]
fn every_meeting_begins_with_its_agenda_as_boxes_to_tick() {
    let mut t = Table::new("Meetings");
    let (block, _) = section(&mut t.w, &t.draft, None, "Last week");
    let ticked = |page: &PageId, block: &BlockId, done| EditSection {
        page: page.clone(),
        block: block.clone(),
        edits: vec![SectionEdit::Style {
            at: 0,
            style: TextStyle::Todo { done },
        }],
    };
    let box_to_tick = ticked(&t.draft, &block, false);
    apply(&mut t.w, box_to_tick).unwrap();
    let shown = t.w.section(&t.draft, &block).unwrap();
    t.set();
    let (monday, tuesday) = (t.row(), t.row());
    let first = |w: &mut Workspace, page: &PageId| {
        let block = w.views(page, 0, 1).unwrap()[0].block.clone();
        (w.section(page, &block).unwrap(), block)
    };
    let (text, block) = first(&mut t.w, &monday);
    assert_eq!(text, shown);
    let tick = ticked(&monday, &block, true);
    apply(&mut t.w, tick).unwrap();
    assert_ne!(first(&mut t.w, &monday).0, shown);
    assert_eq!(first(&mut t.w, &tuesday).0, shown);
}

#[test]
fn every_recipe_counts_its_own_amounts() {
    let mut t = Table::new("Recipes");
    let (block, line) = calculation(&mut t.w, &t.draft);
    let amount = |page: &PageId, block: &BlockId, value: &str| SetLine {
        page: page.clone(),
        block: block.clone(),
        line: line.clone(),
        setup: LineSetup {
            label: "Flour".into(),
            formula: value.into(),
            ..LineSetup::default()
        },
    };
    let set = amount(&t.draft, &block, "250 * 2");
    apply(&mut t.w, set).unwrap();
    t.set();
    let (bread, cake) = (t.row(), t.row());
    let mut flour = |page: &PageId, change: Option<&str>| {
        let block = t.w.views(page, 0, 1).unwrap()[0].block.clone();
        if let Some(value) = change {
            let line = t.w.calculation(page, &block).unwrap().unwrap().lines;
            let SetLine { setup, .. } = amount(page, &block, value) else {
                unreachable!()
            };
            let change = SetLine {
                page: page.clone(),
                block: block.clone(),
                line: line[0].id.clone(),
                setup,
            };
            apply(&mut t.w, change).unwrap();
        }
        let shown = t.w.calculation(page, &block).unwrap().unwrap();
        shown.lines[0].value.to_string()
    };
    assert_eq!(flour(&bread, None), "500");
    assert_eq!(flour(&bread, Some("250 * 3")), "750");
    assert_eq!(flour(&cake, None), "500");
}
