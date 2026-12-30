mod apps;
mod automations;
mod brought_rights;
mod brought_templates;
mod copies;
mod from_liquid;
mod leaving;
mod liq;
mod one_order;
mod own_tables;
mod page_template;
mod page_template_copies;
mod rows;
mod saving;
mod wandering;

use crate::common;
use common::*;
use liquid_core::{
    Applied, AreaId, BlockId, BlockKind, Cell, ChartSource, ChartValue, Created, Error, FieldId,
    FieldKind as Kind, Layout, LineId, LineSetup, Mutation, Mutation::*, PAGE_LINK, PageId, RowId,
    SectionEdit, TextMark, Trigger, ViewId,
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

fn as_template(w: &mut Workspace, page: &PageId) -> PageId {
    let save = DuplicatePage {
        id: None,
        page: page.clone(),
        template: true,
    };
    page_of(created(w, save))
}

fn doubled(w: &mut Workspace, template: &PageId) -> PageId {
    let double = DuplicatePage {
        id: None,
        page: template.clone(),
        template: false,
    };
    page_of(created(w, double))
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
            SetTab {
                page: page.clone(),
                view: view.clone(),
                tab: tab.clone(),
                change: tab_change(|it| it.layout = Some(Layout::Board)),
            },
        )
        .unwrap();
        apply(
            &mut w,
            SetTab {
                page: page.clone(),
                view: view.clone(),
                tab,
                change: tab_change(|it| it.group = Some(Some(status.clone()))),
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
                block: text,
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

    fn save(&mut self) -> PageId {
        as_template(&mut self.w, &self.page)
    }

    fn filled(&mut self) -> PageId {
        let template = self.save();
        let tickets = self.shown(&template, BlockKind::Database);
        let epics = self.linked(&tickets).unwrap();
        let name = self.w.database(&epics).unwrap().unwrap().fields[0]
            .id
            .clone();
        let epic = common::row(&mut self.w, &epics);
        let ticket = common::row(&mut self.w, &tickets);
        let cells = [
            (&epics, &epic, &name, Cell::Text("Exports".into())),
            (
                &tickets,
                &ticket,
                &self.title,
                Cell::Text("CSV breaks".into()),
            ),
            (
                &tickets,
                &ticket,
                &self.epic,
                Cell::Links(vec![epic.clone()]),
            ),
        ];
        for (table, row, field, cell) in cells {
            set_cell(&mut self.w, table, row, field, cell);
        }
        template
    }

    fn share(&mut self, tables: &[&BlockId]) -> PageId {
        let other = common::page(&mut self.w, &self.area, "Also here");
        for table in tables {
            show(&mut self.w, &other, table);
        }
        other
    }

    fn share_all(&mut self) -> PageId {
        let (tickets, epics) = (self.tickets.clone(), self.epics.clone());
        self.share(&[&tickets, &epics])
    }

    fn first_row(&mut self, table: &BlockId) -> RowId {
        let rows = self.w.rows(table, &all()).unwrap().rows;
        rows[0].id.clone()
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
