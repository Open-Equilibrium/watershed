#![allow(clippy::unwrap_used)]

mod apps;
mod automations;
mod brought_rights;
mod brought_templates;
mod choices;
#[path = "../common/mod.rs"]
mod common;
mod copies;
mod from_liquid;
mod in_place;
mod in_place_upkeep;
mod later;
mod leaving;
mod liq;
mod one_order;
mod own_tables;
mod page_template;
mod page_template_again;
mod page_template_alone;
mod page_template_copies;
mod page_template_edges;
mod page_template_edits;
mod page_template_files;
mod page_template_kinds;
mod page_template_open;
mod page_template_rights;
mod page_template_told;
mod page_template_walk;
mod rows;
mod wandering;

use common::*;
use liquid_core::{
    Applied, AreaId, BlockId, BlockKind, Cell, ChartSource, ChartValue, Copied, CopiedPart,
    Created, Error, FieldId, FieldKind as Kind, Layout, LineId, LineSetup, Mutation, Mutation::*,
    PAGE_LINK, PageId, RowId, SectionEdit, TextMark, Trigger, ViewId,
};

struct Board {
    w: Workspace,
    area: AreaId,
    page: PageId,
    guide: PageId,
    tickets: BlockId,
    epics: BlockId,
    title: FieldId,
    status: FieldId,
    epic: FieldId,
    first_epic: RowId,
}

fn page_of(created: Created) -> PageId {
    match created {
        Created::Page(page) => page,
        other => panic!("a Page, not {other:?}"),
    }
}

fn copied(tables: &[(&BlockId, bool)], pages: bool) -> Copied {
    Copied {
        pages,
        tables: tables
            .iter()
            .map(|(table, rows)| CopiedPart {
                part: (*table).clone(),
                rows: *rows,
            })
            .collect(),
        apps: Vec::new(),
    }
}

fn show(w: &mut Workspace, page: &PageId, table: &BlockId) {
    let show = AddTableView {
        page: page.clone(),
        after: None,
        table: table.clone(),
        title: String::new(),
        tabs: Vec::new(),
    };
    apply(w, show).unwrap();
}

fn link_to(w: &mut Workspace, page: &PageId, to: &PageId) {
    let (block, _) = section(w, page, None, "See there");
    let mark = SectionEdit::Mark {
        start: 1,
        end: 4,
        mark: TextMark::Link(format!("{PAGE_LINK}{to}")),
    };
    let edits = vec![mark];
    let page = page.clone();
    apply(w, EditSection { page, block, edits }).unwrap();
}

impl Board {
    fn new() -> Self {
        let (w, area, page) = private_page("Ticket board");
        Self::on(w, area, page)
    }

    fn on(mut w: Workspace, area: AreaId, page: PageId) -> Self {
        let guide = page_of(created(
            &mut w,
            CreatePage {
                table: None,
                id: None,
                area: area.clone(),
                parent: Some(page.clone()),
                title: "How we triage".into(),
            },
        ));
        let epics = table_in_area(&mut w, &area, "Epics");
        let name = w.database(&epics).unwrap().unwrap().fields[0].id.clone();
        let first_epic = common::row(&mut w, &epics);
        set_cell(
            &mut w,
            &epics,
            &first_epic,
            &name,
            Cell::Text("Exports".into()),
        );
        let (tickets, view) = table(&mut w, &page, "Tickets");
        let title = w.database(&tickets).unwrap().unwrap().fields[0].id.clone();
        let status = field(&mut w, &tickets, "Status", Kind::Select);
        let ready = option(&mut w, &tickets, &status, "Ready");
        let epic = field(&mut w, &tickets, "Epic", Kind::Link);
        apply(
            &mut w,
            SetFieldLink {
                block: tickets.clone(),
                field: epic.clone(),
                table: Some(epics.clone()),
            },
        )
        .unwrap();
        let count = field(&mut w, &tickets, "All tickets", Kind::Formula);
        apply(
            &mut w,
            SetFieldFormula {
                block: tickets.clone(),
                field: count,
                formula: format!("COUNTA({{{tickets}.{title}}})"),
            },
        )
        .unwrap();
        let row = common::row(&mut w, &tickets);
        set_cell(
            &mut w,
            &tickets,
            &row,
            &title,
            Cell::Text("CSV breaks".into()),
        );
        set_cell(&mut w, &tickets, &row, &status, Cell::Select(ready));
        set_cell(
            &mut w,
            &tickets,
            &row,
            &epic,
            Cell::Links(vec![first_epic.clone()]),
        );
        let tab = w.view(&page, &view).unwrap().unwrap().tabs[0].id.clone();
        apply(
            &mut w,
            SetTabLayout {
                page: page.clone(),
                view: view.clone(),
                tab: tab.clone(),
                layout: Layout::Board,
            },
        )
        .unwrap();
        apply(
            &mut w,
            SetTabGroup {
                page: page.clone(),
                view: view.clone(),
                tab,
                group: Some(status.clone()),
            },
        )
        .unwrap();
        let (calculation, line) = calculation(&mut w, &page);
        apply(
            &mut w,
            SetLine {
                page: page.clone(),
                block: calculation.clone(),
                line: line.clone(),
                setup: LineSetup {
                    label: "Open".into(),
                    formula: format!("COUNTA({{{tickets}.{title}}})"),
                    ..LineSetup::default()
                },
            },
        )
        .unwrap();
        chart(
            &mut w,
            &page,
            ChartSource::Table(tickets.clone()),
            ChartValue::Count,
        );
        let (text, _) = section(&mut w, &page, None, "Read the guide: ");
        let edits = vec![
            SectionEdit::Mark {
                start: 1,
                end: 5,
                mark: TextMark::Link(format!("{PAGE_LINK}{guide}")),
            },
            SectionEdit::Value {
                at: 17,
                formula: format!("{{{page}.{calculation}.{line}}}"),
            },
        ];
        apply(
            &mut w,
            EditSection {
                page: page.clone(),
                block: text.clone(),
                edits,
            },
        )
        .unwrap();
        Self {
            w,
            area,
            page,
            guide,
            tickets,
            epics,
            title,
            status,
            epic,
            first_epic,
        }
    }

    fn save(&mut self, with: Copied) -> PageId {
        page_of(created(
            &mut self.w,
            DuplicatePage {
                id: None,
                page: self.page.clone(),
                template: true,
                with,
            },
        ))
    }

    fn whole(&self) -> Copied {
        copied(&[(&self.tickets, true), (&self.epics, true)], true)
    }

    fn from(&mut self, template: &PageId) -> PageId {
        page_of(self.make(template).created.unwrap())
    }

    fn make(&mut self, template: &PageId) -> Applied {
        apply(
            &mut self.w,
            CreatePageFrom {
                title: None,
                id: None,
                area: self.area.clone(),
                parent: None,
                template: template.clone(),
            },
        )
        .unwrap()
    }

    fn shown(&mut self, page: &PageId, kind: BlockKind) -> BlockId {
        let views = self.w.views(page, 0, usize::MAX).unwrap();
        let shown = views.into_iter().find(|view| view.kind == kind);
        shown.expect("a Block of that kind").block
    }

    fn linked(&mut self, table: &BlockId) -> Option<BlockId> {
        let fields = self.w.database(table).unwrap().unwrap().fields;
        let epic = self.epic.clone();
        let field = fields.into_iter().find(|field| field.id == epic);
        field.unwrap().link
    }

    fn cells(&mut self, table: &BlockId, field: &FieldId) -> Vec<Cell> {
        let rows = self.w.rows(table, &all()).unwrap().rows;
        rows.iter()
            .map(|row| row.cell(field).cloned().unwrap_or(Cell::Empty))
            .collect()
    }

    fn children(&mut self, page: &PageId) -> Vec<(PageId, String)> {
        let pages = self.w.pages(&self.area).unwrap();
        pages
            .into_iter()
            .filter(|entry| entry.parent.as_ref() == Some(page))
            .map(|entry| (entry.id, entry.title))
            .collect()
    }
}
