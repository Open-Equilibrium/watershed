use super::automation::{new_thread, step, when};
use super::space::{Space, all_of, cell, every_entry, mutation, number, query, written};
use crate::api::automation::{BridgeStartState, BridgeStep, BridgeStepKind, BridgeTriggerKind};
use crate::api::database::{
    BridgeCell, BridgeCellKind, BridgeFieldKind, BridgeFilter, BridgeLinkedRow, BridgeMatch,
    BridgeRegroup,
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
fn several_rows_change_together_and_tell_what_they_hold() {
    let space = Space::new("several-rows");
    let epics = space.table("Epics");
    let epic = space.row(&epics);
    let title = space.find(query!(Database, block = &epics)).database;
    let title = title.unwrap().fields[0].id.clone();
    space.fill(
        &epics,
        &epic,
        &title,
        written(BridgeCellKind::Text, "Import"),
    );
    let table = space.table("Tickets");
    let part = space.field(&table, "Epic", BridgeFieldKind::Link);
    space.make(mutation!(
        SetFieldLink,
        block = &table,
        field = &part,
        link = &epics
    ));
    let rows = [(); 3].map(|()| space.row(&table));
    let linked = BridgeCell {
        links: vec![BridgeLinkedRow {
            id: epic.clone(),
            name: String::new(),
            page: false,
            shown_id: None,
            table: None,
            moved: None,
        }],
        ..cell(BridgeCellKind::Links)
    };
    let edit = BridgeRowsEdit {
        table: table.clone(),
        rows: vec![BridgeRowsChange {
            rows: vec![rows[2].clone(), rows[0].clone()],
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
    assert_eq!(order, [&rows[2], &rows[0], &rows[1]]);
    let held = space
        .workspace
        .held_in_rows(table, vec![rows[2].clone(), rows[0].clone()]);
    let held = held.unwrap().fields;
    let held = held.iter().find(|held| held.field == part).unwrap();
    assert_eq!((held.values, held.parts[0].rows), (1, 2));
    assert_eq!(held.same.as_ref().unwrap().links[0].name, "Import");
}

fn assign_when(space: &Space, kind: BridgeTriggerKind, table: &str, field: Option<&str>) -> String {
    let assign = BridgeStep {
        assign: Some(new_thread(space)),
        ..step(BridgeStepKind::Assign)
    };
    let setup = when(kind, table, field, vec![assign]);
    let create = mutation!(CreateAutomation, automation_setup = setup);
    let automation = space.make(create).automation.unwrap();
    space.make(mutation!(
        SetAutomationOn,
        automation = &automation,
        on = true
    ));
    automation
}

#[test]
fn a_question_about_many_agents_leaves_nothing_on_the_disk() {
    let space = Space::new("many-agents");
    let table = space.table("Tickets");
    let note = space.field(&table, "Note", BridgeFieldKind::Text);
    let rows: Vec<String> = (0..6).map(|_| space.row(&table)).collect();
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
    assert_eq!((&named, asked.by[0].rows), (&rows, 6));
    assert_eq!(left(), (0, 0));
    assert_eq!(heard.lock().unwrap().len(), told, "nobody hears of it");
    let agreed = asks(Some(asked.starts), 5);
    let done = space.edit_rows(edit, every(&table), agreed).unwrap();
    assert_eq!((done.applied.is_some(), done.asked), (true, None));
    assert_eq!(left(), (6, 5));
    assert_eq!(space.rows_shown(every(&table)).unwrap(), rows);
}

#[test]
fn move_picked_asks_for_visible_rows_before_assigning_them_at_the_destination() {
    let space = Space::new("move-picked");
    let (table, to) = (space.table("Requests"), space.table("Tickets"));
    let points = space.field(&table, "Points", BridgeFieldKind::Number);
    let weight = space.field(&to, "Weight", BridgeFieldKind::Number);
    let rows = [5.0, 1.0, 8.0].map(|value| {
        let row = space.row(&table);
        space.fill(&table, &row, &points, number(value));
        row
    });
    let automation = assign_when(&space, BridgeTriggerKind::RowAdded, &to, None);
    let mut shown = every(&table);
    shown.query.filters.push(BridgeFilter {
        field: points.clone(),
        matches: BridgeMatch::Above,
        value: Some(number(2.0)),
        until: None,
        moving: None,
    });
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
