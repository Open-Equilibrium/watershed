use super::space::{Space, cell, mutation, number, query};
use crate::api::database::{BridgeCell, BridgeCellKind, BridgeFieldKind, BridgeLinkedRow};
use crate::api::moving::{BridgeMoveHow, BridgeSince};
use crate::api::workspace::BridgeMutation;

struct Desk {
    space: Space,
    tickets: String,
    requests: String,
    row: String,
    weight: String,
}

fn desk(name: &str) -> Desk {
    let space = Space::new(name);
    let (tickets, requests) = (space.table("Tickets"), space.table("Requests"));
    let points = space.field(&tickets, "Points", BridgeFieldKind::Number);
    let weight = space.field(&requests, "points", BridgeFieldKind::Number);
    let row = space.row(&tickets);
    space.fill(&tickets, &row, &points, number(5.0));
    Desk {
        space,
        tickets,
        requests,
        row,
        weight,
    }
}

impl Desk {
    fn moving(&self) -> BridgeMutation {
        let rows = vec![self.row.clone()];
        let offer = self
            .space
            .move_offer(self.tickets.clone(), rows.clone(), self.requests.clone())
            .unwrap();
        assert_eq!(offer.fields[0].how.how, BridgeMoveHow::Into);
        assert_eq!(offer.fields[0].how.into.as_ref(), Some(&self.weight));
        assert_eq!(offer.fields[0].shown, "5");
        let moves: Vec<_> = offer.fields.into_iter().map(|field| field.how).collect();
        mutation!(
            MoveRows,
            block = &self.tickets,
            table = &self.requests,
            rows = rows,
            moves = moves
        )
    }
}

#[test]
fn a_row_moves_with_what_was_offered_and_links_tell_where_it_is() {
    let desk = desk("moving");
    let space = &desk.space;
    let epics = space.table("Epics");
    let link = space.field(&epics, "Ticket", BridgeFieldKind::Link);
    space.make(mutation!(
        SetFieldLink,
        block = &epics,
        field = &link,
        link = &desk.tickets
    ));
    let epic = space.row(&epics);
    let linked = BridgeLinkedRow {
        id: desk.row.clone(),
        name: String::new(),
        page: false,
        shown_id: None,
        table: None,
        moved: None,
    };
    let linked = BridgeCell {
        links: vec![linked],
        ..cell(BridgeCellKind::Links)
    };
    space.fill(&epics, &epic, &link, linked);

    let moved = space.make(desk.moving()).rows;
    assert_eq!(moved.len(), 1);
    let there = space.find(query!(Rows, block = &desk.requests)).rows;
    let weight = there[0].cells.iter().find(|cell| cell.field == desk.weight);
    assert_eq!(
        (&there[0].id, &weight.unwrap().value),
        (&moved[0], &number(5.0))
    );
    let rows = space.find(query!(Rows, block = &epics)).rows;
    let shown = rows[0].cells.iter().find(|cell| cell.field == link);
    let shown = &shown.unwrap().value.links[0];
    assert_eq!(shown.moved.as_ref(), Some(&desk.requests));
    assert!(
        space
            .stays_behind(desk.requests.clone())
            .unwrap()
            .is_empty()
    );
    space.make(mutation!(
        RemoveRow,
        block = &desk.requests,
        row = &moved[0]
    ));
    let stays = space.stays_behind(desk.requests).unwrap();
    assert_eq!(stays[0].table.as_deref(), Some("Tickets"));
}

#[test]
fn taking_a_move_back_too_late_offers_the_way_back() {
    let desk = desk("move-back");
    let space = &desk.space;
    let applied = space.make(desk.moving());
    space.fill(&desk.requests, &applied.rows[0], &desk.weight, number(8.0));
    let answer = space.revert(vec![applied.action], None).unwrap();
    assert_eq!(answer.action, None);
    let since = answer.moved.unwrap();
    assert_eq!(since.since, BridgeSince::Changed);
    assert_eq!(since.what.as_deref(), Some("points"));
    let back = since.back.unwrap();
    assert_eq!((back.from, back.to), (desk.requests, desk.tickets));
    assert_eq!(back.rows, applied.rows);
}
