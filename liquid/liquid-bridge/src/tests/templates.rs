use liquid_core::MissingPart;

use super::space::{Space, all_of, mutation, query};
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
