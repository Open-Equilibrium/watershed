use super::space::{Space, cell, mutation, query, written};
use crate::api::database::{
    BridgeCell, BridgeCellKind, BridgeFieldKind, BridgeLinkedRow, BridgeRegroup, BridgeSubGrouping,
};

fn link(row: &str) -> BridgeCell {
    BridgeCell {
        links: vec![BridgeLinkedRow {
            id: row.into(),
            name: String::new(),
            page: false,
            shown_id: None,
            table: None,
            moved: None,
        }],
        ..cell(BridgeCellKind::Links)
    }
}

struct Board {
    space: Space,
    table: String,
    status: String,
    doing: BridgeCell,
    epics: String,
    epic: String,
    themes: [String; 2],
    ticket: String,
}

fn board(name: &str) -> Board {
    let space = Space::new(name);
    let epics = space.table("Epics");
    let title = |theme: &str| {
        let row = space.row(&epics);
        let first = space.find(query!(Database, block = &epics)).database;
        let first = first.unwrap().fields[0].id.clone();
        space.fill(&epics, &row, &first, written(BridgeCellKind::Text, theme));
        row
    };
    let themes = ["Import", "Sign-in"].map(title);
    let table = space.table("Tickets");
    let status = space.field(&table, "Status", BridgeFieldKind::Select);
    let doing = mutation!(AddOption, block = &table, field = &status, text = "Doing");
    let doing = space.make(doing).option.unwrap();
    let epic = space.field(&table, "Epic", BridgeFieldKind::Link);
    space.make(mutation!(
        SetFieldLink,
        block = &table,
        field = &epic,
        link = &epics
    ));
    let ticket = space.row(&table);
    space.fill(&table, &ticket, &epic, link(&themes[0]));
    Board {
        doing: written(BridgeCellKind::Select, &doing),
        space,
        table,
        status,
        epics,
        epic,
        themes,
        ticket,
    }
}

impl Board {
    fn lanes(&self, folded: Vec<BridgeCell>) -> Vec<(String, i64, usize)> {
        let sub = BridgeSubGrouping {
            field: self.epic.clone(),
            folded,
            hidden: Vec::new(),
            most: 1,
        };
        let asked = query!(
            Groups,
            block = &self.table,
            field = &self.status,
            limit = 5,
            sub = sub
        );
        let found = self.space.find(asked);
        assert_eq!(found.count, 0);
        let lanes = found.subs.into_iter().map(|sub| {
            let linked = &sub.group.value.links[0];
            assert_eq!(linked.table.as_ref(), Some(&self.epics));
            let cell = &sub.cells[0];
            assert_eq!((sub.group.count, cell.count), (1, 1));
            (linked.name.clone(), cell.at, cell.rows.len())
        });
        lanes.collect()
    }
}

#[test]
fn a_drop_across_a_sub_group_changes_both_fields_with_and_without_a_place() {
    let board = board("sub-groups");
    let lane = |name: &str, at, rows| vec![(name.to_owned(), at, rows)];
    assert_eq!(board.lanes(Vec::new()), lane("Import", 0, 1));
    let to = |theme: usize, from: usize| BridgeRegroup {
        field: board.epic.clone(),
        value: link(&board.themes[theme]),
        from: Some(link(&board.themes[from])),
    };
    board.space.make(mutation!(
        MoveRow,
        block = &board.table,
        row = &board.ticket,
        last = true,
        field = &board.status,
        cell = board.doing.clone(),
        sub = to(1, 0)
    ));
    assert_eq!(board.lanes(Vec::new()), lane("Sign-in", 0, 1));
    let none = crate::api::database::BridgeFieldCell {
        field: board.status.clone(),
        value: cell(BridgeCellKind::Empty),
    };
    board.space.make(mutation!(
        ChangeValues,
        block = &board.table,
        row = &board.ticket,
        cells = vec![none],
        sub = to(0, 1)
    ));
    assert_eq!(board.lanes(Vec::new()), lane("Import", 0, 1));
    let folded = vec![link(&board.themes[0])];
    assert_eq!(board.lanes(folded), lane("Import", 0, 0));
}
