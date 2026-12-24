use super::brought_templates::{as_template, page};
use super::page_template::{Customers, sets, told_on};
use super::*;
use liquid_core::{Changed, ChartSetup, Dependent, Document, Filter, Found, Match, Purge, Store};

const READ_AT_ONCE: usize = 64;

struct Spending {
    c: Customers,
    deals: BlockId,
    cost: FieldId,
    chart: BlockId,
    page: PageId,
    shown: BlockId,
    notes: PageId,
}

fn charts(w: &mut Workspace, page: &PageId) -> Vec<BlockId> {
    let views = w.views(page, 0, 20).unwrap().into_iter();
    let charts = views.filter(|view| view.kind == BlockKind::Chart);
    charts.map(|view| view.block).collect()
}

fn section_of(w: &mut Workspace, page: &PageId, block: &BlockId) -> String {
    paragraphs(w, page, block).unwrap().concat()
}

fn with_value(w: &mut Workspace, page: &PageId, words: &str, formula: String) -> BlockId {
    let (block, _) = section(w, page, None, words);
    let edits = vec![SectionEdit::Value {
        at: words.encode_utf16().count() + 1,
        formula,
    }];
    let value = EditSection {
        page: page.clone(),
        block: block.clone(),
        edits,
    };
    apply(w, value).unwrap();
    block
}

impl Spending {
    fn new() -> Self {
        let mut c = Customers::new();
        let (area, template) = (c.area.clone(), c.template.clone());
        let deals = table_in_area(&mut c.w, &area, "Deals");
        let cost = field(&mut c.w, &deals, "Cost", Kind::Number);
        for spent in [3.0, 4.0] {
            let deal = common::row(&mut c.w, &deals);
            set_cell(&mut c.w, &deals, &deal, &cost, Cell::Number(spent));
        }
        let source = ChartSource::Table(deals.clone());
        let chart = common::chart(&mut c.w, &template, source, ChartValue::Count);
        let notes = page(&mut c.w, &area, None, "Notes");
        let page = c.page();
        let shown = charts(&mut c.w, &page).remove(0);
        Self {
            c,
            deals,
            cost,
            chart,
            page,
            shown,
            notes,
        }
    }

    fn formula(&self) -> String {
        format!("SUM({{{}.{}}})", self.page, self.shown)
    }

    fn sums(&self) -> Mutation {
        SetChart {
            page: self.c.template.clone(),
            block: self.chart.clone(),
            setup: ChartSetup {
                source: Some(ChartSource::Table(self.deals.clone())),
                value: ChartValue::Sum(self.cost.clone()),
                ..ChartSetup::default()
            },
        }
    }

    fn drops_the_chart(&mut self) -> Mutation {
        let template = self.c.template.clone();
        let mut views = self.c.w.views(&template, 0, 20).unwrap();
        views.retain(|view| view.block == self.chart);
        RemoveView {
            page: template,
            view: views.remove(0).id,
        }
    }

    fn reads_the_chart(&mut self) -> (BlockId, LineId) {
        let (block, line) = calculation(&mut self.c.w, &self.notes);
        let set = SetLine {
            page: self.notes.clone(),
            block: block.clone(),
            line: line.clone(),
            setup: LineSetup {
                formula: self.formula(),
                ..LineSetup::default()
            },
        };
        apply(&mut self.c.w, set).unwrap();
        (block, line)
    }

    fn readers(&mut self) -> usize {
        let chart = self.c.w.chart(&self.page, &self.shown).unwrap();
        chart.unwrap().used_by.len()
    }
}

#[test]
fn a_number_in_the_text_of_another_page_follows_the_template_whose_chart_it_reads() {
    let mut s = Spending::new();
    let (notes, table, template) = (s.notes.clone(), s.c.table.clone(), s.c.template.clone());
    let area = s.c.area.clone();
    let formula = s.formula();
    let text = with_value(&mut s.c.w, &notes, "Total ", formula);
    let bare = page(&mut s.c.w, &area, None, "Bare");
    section(&mut s.c.w, &bare, None, "Nothing here");
    let bare = as_template(&mut s.c.w, &bare, Copied::default());
    let steps = [
        (s.sums(), "Total 7"),
        (s.drops_the_chart(), "Total #REF!"),
        (sets(&table, None), "Total #REF!"),
        (sets(&table, Some(&bare)), "Total #REF!"),
        (DeletePage { page: template }, "Total #REF!"),
    ];
    assert_eq!(section_of(&mut s.c.w, &notes, &text), "Total 2");
    for (step, expected) in steps {
        let done = apply(&mut s.c.w, step).unwrap();
        assert_eq!(section_of(&mut s.c.w, &notes, &text), expected);
        s.c.w.revert(&owner(), &[done.action]).unwrap();
        assert_eq!(section_of(&mut s.c.w, &notes, &text), "Total 2");
    }
    let sums = s.sums();
    apply(&mut s.c.w, sums).unwrap();
    let hits = s.c.w.search("7", Found::Text, 20).unwrap().into_iter();
    let hits: Vec<_> = hits.filter_map(|hit| hit.page).collect();
    assert!(hits.contains(&notes));
}

#[test]
fn an_open_page_hears_when_the_chart_changes_that_its_own_text_reads() {
    let mut s = Spending::new();
    let customer = field(&mut s.c.w, &s.deals, "Customer", Kind::Link);
    let link = SetFieldLink {
        block: s.deals.clone(),
        field: customer.clone(),
        table: Some(s.c.table.clone()),
    };
    apply(&mut s.c.w, link).unwrap();
    let deals = s.c.w.rows(&s.deals, &all()).unwrap().rows;
    let of = Cell::Links(vec![s.c.row.clone()]);
    set_cell(&mut s.c.w, &s.deals, &deals[1].id, &customer, of);
    let on_this_row = |value: ChartValue| SetChart {
        page: s.c.template.clone(),
        block: s.chart.clone(),
        setup: ChartSetup {
            source: Some(ChartSource::Table(s.deals.clone())),
            value,
            filters: vec![Filter {
                field: customer.clone(),
                matches: Match::ThisRow,
            }],
            ..ChartSetup::default()
        },
    };
    let (counts, sums) = (
        on_this_row(ChartValue::Count),
        on_this_row(ChartValue::Sum(s.cost.clone())),
    );
    apply(&mut s.c.w, counts).unwrap();
    let (template, open) = (s.c.template.clone(), s.page.clone());
    let formula = format!("SUM({{{template}.{}}})", s.chart);
    with_value(&mut s.c.w, &template, "Spent ", formula);
    let text = s.c.w.views(&open, 0, 1).unwrap()[0].block.clone();
    assert_eq!(section_of(&mut s.c.w, &open, &text), "Spent 1");
    let done = apply(&mut s.c.w, sums).unwrap();
    let told = told_on(&mut s.c.w, &open, &done.changed);
    assert!(told.contains(&Changed::Block(open.clone(), text.clone())));
    assert_eq!(section_of(&mut s.c.w, &open, &text), "Spent 4");
}
