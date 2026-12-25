use super::automation::{new_thread, step, when};
use super::space::{Space, all_of, cell, mutation, query, written};
use crate::api::automation::{BridgeStep, BridgeStepKind, BridgeTriggerKind};
use crate::api::database::{
    BridgeCell, BridgeCellKind, BridgeFieldKind, BridgeLinkedRow, BridgeRegroup,
};
use crate::api::several_rows::{
    BridgeAgentsAnswer, BridgeNamedStart, BridgeRowsChange, BridgeRowsEdit, BridgeRowsShown,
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

#[test]
fn a_question_about_many_agents_leaves_nothing_on_the_disk() {
    let space = Space::new("many-agents");
    let table = space.table("Tickets");
    let note = space.field(&table, "Note", BridgeFieldKind::Text);
    let rows: Vec<String> = (0..6).map(|_| space.row(&table)).collect();
    let assign = BridgeStep {
        assign: Some(new_thread(&space)),
        ..step(BridgeStepKind::Assign)
    };
    let steps = vec![assign];
    let setup = when(BridgeTriggerKind::FieldChanged, &table, Some(&note), steps);
    let create = mutation!(CreateAutomation, automation_setup = setup);
    let automation = space.make(create).automation.unwrap();
    space.make(mutation!(
        SetAutomationOn,
        automation = &automation,
        on = true
    ));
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
