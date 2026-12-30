use liquid_core::MissingPart;

use super::space::{Space, all_of, mutation, query, written};
use crate::api::database::BridgeCellKind;
use crate::api::workspace::BridgeResourceKind;

#[test]
fn a_template_of_liquid_shows_what_it_brings_and_says_what_came_along() {
    let space = Space::new("templates");
    let changes = space.hear(1, all_of(BridgeResourceKind::Templates));
    let listed = space.templates().unwrap();
    let board = listed.iter().find(|entry| entry.title == "Ticket board");
    let board = board.unwrap();
    assert_eq!((board.area.as_ref(), board.removed), (None, false));
    let shown = space.template_preview(board.id.to_string()).unwrap();
    let tables: Vec<_> = shown
        .tables
        .iter()
        .map(|table| (table.name.as_str(), table.fields))
        .collect();
    assert_eq!(tables, [("Tickets", 7), ("Epics", 4)]);
    assert_eq!(shown.automations, ["Assign a ticket"]);

    let from = mutation!(
        CreatePageFrom,
        area = &space.area,
        template = board.id.as_str()
    );
    let page = space.make(from).page.unwrap();
    let automations = || space.find(query!(Automations)).automations;
    let brought = automations().pop().unwrap();
    assert_eq!(
        (brought.came_with.as_ref(), brought.on),
        (Some(&page), false)
    );
    assert_eq!(brought.missing, [MissingPart::Project, MissingPart::Access]);
    space.make(mutation!(LeaveAutomationsOff, page = &page));
    let left = automations().pop().unwrap();
    assert_eq!(
        (left.id, left.came_with, left.on),
        (brought.id, None, false)
    );

    let heard = changes.lock().unwrap().len();
    space.make(mutation!(
        SetTemplateRemoved,
        template = board.id.as_str(),
        on = true
    ));
    assert!(space.templates().unwrap().iter().any(|entry| entry.removed));
    assert!(changes.lock().unwrap().len() > heard);
}

#[test]
fn a_saved_template_says_which_tables_are_its_own_and_which_it_shares() {
    let space = Space::new("saving a template");
    let (own, shared) = (space.table("Expenses"), space.table("People"));
    let title = |table: &String| {
        let database = space.find(query!(Database, block = table)).database;
        database.unwrap().fields.remove(0).id
    };
    let row = space.row(&own);
    let lunch = written(BridgeCellKind::Text, "A distinctive lunch");
    space.fill(&own, &row, &title(&own), lunch);
    let other = mutation!(CreatePage, area = &space.area, text = "Team");
    let other = space.make(other).page.unwrap();
    for (page, table) in [
        (&space.page, &own),
        (&space.page, &shared),
        (&other, &shared),
    ] {
        space.make(mutation!(
            AddTableView,
            page = page,
            block = table,
            text = ""
        ));
    }
    let save = mutation!(DuplicatePage, page = &space.page, on = true);
    let template = space.make(save).page.unwrap();
    let shown = space.template_preview(template.clone()).unwrap();
    let names: Vec<_> = shown.tables.iter().map(|table| &table.name).collect();
    assert_eq!(names, ["Expenses"]);
    assert_eq!(shown.shared, ["People"]);
    let tables = space.find(query!(Tables)).tables;
    let mut copies = tables.iter();
    let copy = copies.find(|known| known.template.as_ref() == Some(&template));
    let rows = space.find(query!(Rows, block = &copy.unwrap().id)).rows;
    assert!(rows.is_empty());
}
