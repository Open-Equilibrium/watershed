use liquid_core::FieldKind;

use super::automation::assign_when;
use super::space::{
    Space, all_of, cell, every_entry, filter, links_to, mutation, number, query, written,
};
use crate::api::automation::{BridgeStartState, BridgeTriggerKind};
use crate::api::database::{
    BridgeCellKind, BridgeFieldCell, BridgeMatch, BridgeRegroup, BridgeSubGrouping,
};
use crate::api::moving::{BridgeFieldMove, BridgeMoveHow};
use crate::api::several_rows::{
    BridgeAgentsAnswer, BridgeNamedStart, BridgeRowsChange, BridgeRowsEdit, BridgeRowsMove,
    BridgeRowsShown,
};
use crate::api::workspace::BridgeResourceKind;

pub(super) fn every(table: &str) -> BridgeRowsShown {
    BridgeRowsShown {
        query: query!(Rows, block = table),
        groups: Vec::new(),
    }
}

pub(super) fn asks(agreed: Option<Vec<BridgeNamedStart>>, confirmed: i64) -> BridgeAgentsAnswer {
    BridgeAgentsAnswer {
        ask_above: 5,
        agreed,
        confirmed,
    }
}

#[test]
fn rows_move_between_sub_groups_alone_and_together() {
    let space = Space::new("several-rows");
    let epics = space.table("Epics");
    let title = super::database::first_field(&space, &epics);
    let [import, login] = ["Import", "Sign-in"].map(|name| {
        let row = space.row(&epics);
        space.fill(&epics, &row, &title, written(BridgeCellKind::Text, name));
        row
    });
    let table = space.table("Tickets");
    let part = space.linked_field(&table, "Epic", &epics);
    let status = space.field(&table, "Status", FieldKind::Select);
    let option = mutation!(AddOption, block = &table, field = &status, text = "Doing");
    let doing = written(BridgeCellKind::Select, &space.make(option).option.unwrap());
    let ticket = space.row(&table);
    space.fill(&table, &ticket, &part, links_to(&import));
    let lane = |folded, name: &str, rows| {
        let sub = BridgeSubGrouping {
            field: part.clone(),
            folded,
            hidden: vec![],
            most: 1,
        };
        let asked = query!(
            Groups,
            block = &table,
            field = &status,
            limit = 5,
            sub = sub
        );
        let found = space.find(asked);
        assert_eq!((found.count, found.subs.len()), (0, 1));
        let sub = &found.subs[0];
        let linked = &sub.group.value.links[0];
        assert_eq!(
            (linked.table.as_ref(), linked.name.as_str()),
            (Some(&epics), name)
        );
        let cell = &sub.cells[0];
        assert_eq!(
            (sub.group.count, cell.count, cell.at, cell.rows.len()),
            (1, 1, 0, rows)
        );
    };
    let regroup = |to: &str, from: &str| BridgeRegroup {
        field: part.clone(),
        value: links_to(to),
        from: Some(links_to(from)),
    };
    lane(vec![], "Import", 1);
    space.make(mutation!(
        MoveRow,
        block = &table,
        row = &ticket,
        last = true,
        field = &status,
        cell = doing,
        sub = regroup(&login, &import)
    ));
    lane(vec![], "Sign-in", 1);
    let none = BridgeFieldCell {
        field: status.clone(),
        value: cell(BridgeCellKind::Empty),
    };
    space.make(mutation!(
        ChangeValues,
        block = &table,
        row = &ticket,
        cells = vec![none],
        sub = regroup(&import, &login)
    ));
    lane(vec![], "Import", 1);
    lane(vec![links_to(&import)], "Import", 0);

    let first = space.make(mutation!(AddRow, block = &table)).row.unwrap();
    let second = space.row(&table);
    space.fill(&table, &ticket, &part, links_to(&login));
    let picked = vec![second.clone(), first.clone()];
    let linked = links_to(&import);
    let edit = BridgeRowsEdit {
        table: table.clone(),
        rows: vec![BridgeRowsChange {
            rows: picked.clone(),
            changes: vec![BridgeRegroup {
                field: part.clone(),
                value: linked,
                from: None,
            }],
        }],
        placed: true,
        after: None,
        carried: false,
    };
    let done = space.edit_rows(edit, every(&table), asks(None, 0)).unwrap();
    assert_eq!((done.applied.is_some(), done.asked), (true, None));
    let shown = space.find(query!(Rows, block = &table)).rows;
    let order: Vec<&str> = shown.iter().map(|row| row.id.as_str()).collect();
    assert_eq!(order, [&second, &first, &ticket]);
    let left = shown[2]
        .cells
        .iter()
        .find(|cell| cell.field == part)
        .unwrap();
    assert_eq!(left.value.links[0].id, login);
    let held = space.held_in_rows(table, picked);
    let held = held.unwrap().fields;
    let held = held.iter().find(|held| held.field == part).unwrap();
    assert_eq!((held.values, held.parts[0].rows), (1, 2));
    assert_eq!(held.same.as_ref().unwrap().links[0].name, "Import");
}

#[test]
fn a_question_about_many_agents_leaves_nothing_on_the_disk() {
    for n in [6, 70] {
        let space = Space::new("many-agents");
        let table = space.table("Tickets");
        let note = space.field(&table, "Note", FieldKind::Text);
        let rows: Vec<String> = (0..n).map(|_| space.row(&table)).collect();
        assign_when(&space, BridgeTriggerKind::FieldChanged, &table, Some(&note));
        let heard = space.hear(9, all_of(BridgeResourceKind::Starts));
        let told = heard.lock().unwrap().len();
        let edit = BridgeRowsEdit {
            table: table.clone(),
            rows: vec![BridgeRowsChange {
                rows: rows.clone(),
                changes: vec![BridgeRegroup {
                    field: note,
                    value: written(BridgeCellKind::Text, "Taken"),
                    from: None,
                }],
            }],
            placed: false,
            after: None,
            carried: false,
        };
        let left = || {
            let shown = space.find(query!(Rows, block = &table)).rows;
            let cells = shown.iter().map(|row| row.cells.len()).sum::<usize>();
            (cells, space.starts().unwrap().len())
        };
        let done = space.edit_rows(edit.clone(), every(&table), asks(None, 0));
        let done = done.unwrap();
        assert_eq!((done.applied, done.ran, done.left_out), (None, vec![], 0));
        let asked = done.asked.unwrap();
        let named: Vec<_> = asked.starts.iter().map(|start| start.row.clone()).collect();
        assert_eq!((&named, asked.by[0].rows), (&rows, n));
        assert_eq!(left(), (0, 0));
        assert_eq!(heard.lock().unwrap().len(), told, "nobody hears of it");
        let incomplete = asks(Some(asked.starts[1..].to_vec()), 5);
        let again = space
            .edit_rows(edit.clone(), every(&table), incomplete)
            .unwrap();
        assert_eq!(again.asked.as_ref(), Some(&asked));
        assert_eq!(left(), (0, 0));
        let agreed = asks(Some(asked.starts), 5);
        let done = space.edit_rows(edit, every(&table), agreed).unwrap();
        assert_eq!((done.applied.is_some(), done.asked), (true, None));
        assert_eq!(left(), (n as usize, 5));
        assert_eq!(space.rows_shown(every(&table)).unwrap(), rows);
    }
}

#[test]
fn move_picked_asks_for_visible_rows_before_assigning_them_at_the_destination() {
    let space = Space::new("move-picked");
    let (table, to) = (space.table("Requests"), space.table("Tickets"));
    let points = space.field(&table, "Points", FieldKind::Number);
    let weight = space.field(&to, "Weight", FieldKind::Number);
    let rows = [5.0, 1.0, 8.0].map(|value| {
        let row = space.row(&table);
        space.fill(&table, &row, &points, number(value));
        row
    });
    let automation = assign_when(&space, BridgeTriggerKind::RowAdded, &to, None);
    let mut shown = every(&table);
    let above = filter(&points, BridgeMatch::Above, Some(number(2.0)));
    shown.query.filters.push(above);
    let moved = BridgeRowsMove {
        table: table.clone(),
        rows: rows.to_vec(),
        to: to.clone(),
        moves: vec![BridgeFieldMove {
            field: points,
            how: BridgeMoveHow::Into,
            into: Some(weight.clone()),
            options: vec![],
        }],
        apart: false,
    };
    let read = |table: &str| space.find(query!(Rows, block = table)).rows;
    let before = read(&table);
    let history = space.entries(every_entry());
    let ask = BridgeAgentsAnswer {
        ask_above: 1,
        ..asks(None, 0)
    };
    let pending = space
        .move_picked(moved.clone(), shown.clone(), ask)
        .unwrap();
    assert_eq!((pending.applied, pending.left_out), (None, 1));
    let asked = pending.asked.unwrap();
    let named: Vec<_> = asked.starts.iter().map(|start| &start.row).collect();
    assert_eq!(named, [&rows[0], &rows[2]]);
    assert_eq!(asked.by[0].automation, automation);
    assert_eq!(read(&table), before);
    assert!(read(&to).is_empty());
    assert!(space.starts().unwrap().is_empty());
    assert_eq!(space.entries(every_entry()), history);

    let agreed = asks(Some(asked.starts), 1);
    let done = space.move_picked(moved, shown, agreed).unwrap();
    assert_eq!(
        (done.applied.is_some(), done.asked, done.left_out),
        (true, None, 1)
    );
    assert_eq!(read(&table), before[1..2]);
    let landed = read(&to);
    assert_eq!(landed.len(), 2);
    for (row, value) in landed.iter().zip([5.0, 8.0]) {
        let cell = row.cells.iter().find(|cell| cell.field == weight).unwrap();
        assert_eq!(cell.value, number(value));
    }
    let starts = space.starts().unwrap();
    assert_eq!(starts.len(), 1);
    assert_eq!(starts[0].state, BridgeStartState::Ready);
    let start = starts[0].row.as_ref().unwrap();
    assert_eq!((&start.table, &start.row), (&to, &landed[0].id));
}
