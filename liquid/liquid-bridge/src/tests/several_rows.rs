use super::space::{Space, cell, mutation, query, written};
use crate::api::database::{
    BridgeCell, BridgeCellKind, BridgeFieldKind, BridgeLinkedRow, BridgeRegroup,
};
use crate::api::several_rows::{BridgeRowsChange, BridgeRowsEdit};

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
    assert_eq!(space.workspace.agents_for_edit(edit.clone()).unwrap(), []);
    space.workspace.edit_rows(edit, Vec::new()).unwrap();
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
