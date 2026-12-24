#![allow(clippy::unwrap_used)]

mod common;

use common::*;
use liquid_core::{
    Actor, AgentProfileId, Allows, BlockId, Cell, Error, FieldId, FieldKind, Filter, Grant, Layout,
    Match, Mutation, PageId, RowId, TabId, Target, ViewId,
};
use serde_json::{Value, json};

struct Desk {
    w: Workspace,
    page: PageId,
    tickets: BlockId,
    requests: BlockId,
    epics: BlockId,
    themes: BlockId,
    single: ViewId,
    joined: ViewId,
    gone: RowId,
    agent: Actor,
}

fn titled(w: &mut Workspace, table: &BlockId, title: &str) -> RowId {
    let row = row(w, table);
    let first = w.database(table).unwrap().unwrap().fields[0].id.clone();
    set_cell(w, table, &row, &first, Cell::Text(title.into()));
    row
}

fn linked(w: &mut Workspace, table: &BlockId, to: &BlockId) -> FieldId {
    let link = field(w, table, "Ticket", FieldKind::Link);
    let target = Mutation::SetFieldLink {
        block: table.clone(),
        field: link.clone(),
        table: Some(to.clone()),
    };
    apply(w, target).unwrap();
    link
}

fn desk() -> Desk {
    let (mut w, area, page) = private_page("Release");
    let tickets = table_in_area(&mut w, &area, "Tickets");
    let requests = table_in_area(&mut w, &area, "Requests");
    let gone = titled(&mut w, &tickets, "Secret export");
    let stays = titled(&mut w, &tickets, "Sign-in");
    let (epics, single) = table(&mut w, &page, "Epics");
    let (themes, joined) = table(&mut w, &page, "Themes");
    for (table, name) in [(&epics, "Epic"), (&themes, "Theme")] {
        let link = linked(&mut w, table, &tickets);
        let held = [vec![&gone], vec![&gone, &stays], vec![&stays], vec![]];
        for (at, rows) in held.into_iter().enumerate() {
            let row = titled(&mut w, table, &format!("{name} {at}"));
            if !rows.is_empty() {
                let rows = rows.into_iter().cloned().collect();
                set_cell(&mut w, table, &row, &link, Cell::Links(rows));
            }
        }
    }
    let choose = Mutation::SetViewTables {
        page: page.clone(),
        view: joined.clone(),
        tables: vec![epics.clone(), themes.clone()],
    };
    apply(&mut w, choose).unwrap();
    let reads = [&tickets, &epics, &themes].map(|table| Target::Table(table.clone()));
    let reads = reads.into_iter().chain([Target::Page(page.clone())]);
    let reads = reads.map(|target| Grant {
        target,
        allows: Allows {
            read: true,
            ..Allows::default()
        },
    });
    let narrow = role(&mut w, reads.collect(), Vec::new());
    allow_role(&mut w, narrow);
    let scribe = AgentProfileId::new("scribe");
    let agent = w.agent_actor("desk", "t", Some(&scribe), &mut Vec::new());
    let agent = agent.unwrap();
    Desk {
        w,
        page,
        tickets,
        requests,
        epics,
        themes,
        single,
        joined,
        gone,
        agent,
    }
}

impl Desk {
    fn link_in(&mut self, view: &ViewId) -> FieldId {
        let owner = liquid_core::Permission::Owner;
        let shown = self.w.joined_tables(&owner, &self.page, view).unwrap();
        let mut columns = shown.columns.iter();
        let link = columns.find(|column| column.field.name == "Ticket");
        link.unwrap().field.id.clone()
    }

    fn tab(&mut self, view: &ViewId) -> TabId {
        let views = self.w.views(&self.page, 0, 9).unwrap();
        let shown = views.iter().find(|shown| shown.id == *view).unwrap();
        shown.tabs[0].id.clone()
    }

    fn show(&mut self, view: &ViewId, matches: Option<Match>) {
        let (field, tab) = (self.link_in(view), self.tab(view));
        let filters = matches.map(|matches| Filter {
            field: field.clone(),
            matches,
        });
        let (page, view) = (self.page.clone(), view.clone());
        let steps = [
            Mutation::SetTabLayout {
                page: page.clone(),
                view: view.clone(),
                tab: tab.clone(),
                layout: Layout::Board,
            },
            Mutation::SetTabGroup {
                page: page.clone(),
                view: view.clone(),
                tab: tab.clone(),
                group: Some(field),
            },
            Mutation::SetTabFilter {
                page,
                view,
                tab,
                filters: filters.into_iter().collect(),
            },
        ];
        for step in steps {
            let done = apply(&mut self.w, step);
            assert!(matches!(done, Ok(_) | Err(Error::NoChange)));
        }
    }

    fn asked(&mut self, by: &Actor, command: &str, args: Value) -> (String, Value) {
        let name = format!("{command} {args}");
        let answer = self.w.cli(by.clone(), command, args);
        (name, answer.unwrap().0)
    }

    fn answers(&mut self, by: &Actor) -> Vec<(String, Value)> {
        let mut found = Vec::new();
        for table in [self.epics.clone(), self.themes.clone()] {
            let totals = ["Ticket:empty", "Ticket:filled", "Ticket:count"];
            for asked in [
                json!({}),
                json!({"where": ["Ticket=Sign-in"]}),
                json!({"total": totals}),
                json!({"total": totals, "limit": 1}),
                json!({"search": "Secret"}),
            ] {
                let mut asked = asked;
                asked["table"] = json!(table.to_string());
                found.push(self.asked(by, "table rows", asked));
            }
        }
        let tables = [&self.epics, &self.themes, &self.tickets];
        for table in tables.map(ToString::to_string) {
            found.push(self.asked(by, "table read", json!({"table": table})));
        }
        for view in [self.single.clone(), self.joined.clone()] {
            for matches in [None, Some(Match::Empty), Some(Match::NotEmpty)] {
                self.show(&view, matches);
                let tab = json!({"view": view.to_string(), "tab": "Table"});
                found.push(self.asked(by, "view rows", tab));
                let epics = json!({"table": self.epics.to_string()});
                found.push(self.asked(by, "table read", epics));
            }
        }
        let page = json!({"page": self.page.to_string()});
        let (asked, mut read) = self.asked(by, "page read", page);
        assert!(read["version"].take().is_string());
        found.push((asked, read));
        found
    }
}

#[test]
fn a_row_moved_out_of_sight_answers_every_read_like_a_deleted_one() {
    let mut desk = desk();
    let agent = desk.agent.clone();
    let before = desk.answers(&agent);
    let moving = Mutation::MoveRows {
        from: desk.tickets.clone(),
        rows: vec![desk.gone.clone()],
        to: desk.requests.clone(),
        fields: Vec::new(),
        apart: false,
    };
    let action = apply(&mut desk.w, moving).unwrap().action;
    let moved = desk.answers(&agent);
    let all = desk.answers(&owner());
    desk.w.revert(&owner(), &[action]).unwrap();
    let removing = Mutation::RemoveRow {
        block: desk.tickets.clone(),
        row: desk.gone.clone(),
    };
    apply(&mut desk.w, removing).unwrap();
    let deleted = desk.answers(&agent);
    let mut differing = Vec::new();
    for ((asked, moved), (_, deleted)) in moved.iter().zip(&deleted) {
        if moved != deleted || moved.to_string().contains("Secret") {
            differing.push(format!("{asked}\n  moved   {moved}\n  deleted {deleted}"));
        }
    }
    assert!(differing.is_empty(), "{}", differing.join("\n"));
    assert_ne!(moved, before);
    assert_ne!(moved, all);
}
