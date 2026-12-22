use super::space::{Space, all_of, mutation, query};
use crate::api::templates::{BridgeCopied, BridgeCopiedPart, BridgeMissing};
use crate::api::workspace::BridgeResourceKind;

#[test]
fn a_template_of_liquid_shows_what_it_brings_and_says_what_came_along() {
    let space = Space::new("templates");
    let changes = space.hear(1, all_of(BridgeResourceKind::Templates));
    let listed = space.templates().unwrap();
    let board = listed.iter().find(|entry| entry.title == "Ticket board");
    let board = board.unwrap();
    assert_eq!((board.area.as_ref(), board.removed), (None, false));
    let shown = space.template_preview(board.id.clone()).unwrap();
    let tables: Vec<_> = shown
        .tables
        .iter()
        .map(|table| (table.name.as_str(), table.fields))
        .collect();
    assert_eq!(tables, [("Tickets", 7), ("Epics", 4)]);
    assert_eq!(
        shown.automations[0].missing,
        [BridgeMissing::Project, BridgeMissing::Access]
    );

    let from = mutation!(CreatePageFrom, area = &space.area, template = &board.id);
    let page = space.make(from).page.unwrap();
    let automations = || space.find(query!(Automations)).automations;
    let brought = automations().pop().unwrap();
    assert_eq!(
        (brought.came_with.as_ref(), brought.on),
        (Some(&page), false)
    );
    assert_eq!(
        brought.missing,
        [BridgeMissing::Project, BridgeMissing::Access]
    );
    space.make(mutation!(LeaveAutomationsOff, page = &page));
    assert_eq!(automations().pop().unwrap().came_with, None);

    let heard = changes.lock().unwrap().len();
    space.make(mutation!(
        SetTemplateRemoved,
        template = &board.id,
        on = true
    ));
    assert!(space.templates().unwrap().iter().any(|entry| entry.removed));
    assert!(changes.lock().unwrap().len() > heard);
}

#[test]
fn saving_a_page_as_a_template_copies_what_was_chosen() {
    let space = Space::new("saving a template");
    let table = space.table("Expenses");
    space.make(mutation!(
        AddTableView,
        page = &space.page,
        block = &table,
        text = ""
    ));
    let choices = space.template_choices(space.page.clone()).unwrap();
    let choice = choices.parts.iter().find(|part| part.id == table);
    assert!(choice.unwrap().own);
    let copied = BridgeCopied {
        pages: false,
        parts: vec![BridgeCopiedPart {
            id: table,
            app: false,
            rows: false,
        }],
    };
    assert!(
        space
            .template_automations(copied.clone())
            .unwrap()
            .is_empty()
    );
    let save = mutation!(
        DuplicatePage,
        page = &space.page,
        on = true,
        copied = copied
    );
    let template = space.make(save).page.unwrap();
    let tables = space.find(query!(Tables)).tables;
    let own: Vec<_> = tables
        .iter()
        .filter(|known| known.template.is_some())
        .collect();
    assert_eq!(own.len(), 1);
    assert_eq!(
        (own[0].name.as_str(), own[0].template.as_ref()),
        ("Expenses", Some(&template))
    );
}
