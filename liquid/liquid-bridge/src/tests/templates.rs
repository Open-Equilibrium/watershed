use super::space::{Space, all_of, mutation, query, written};
use crate::api::database::BridgeCellKind;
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
    let left = automations().pop().unwrap();
    assert_eq!(
        (left.id, left.came_with, left.on),
        (brought.id, None, false)
    );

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
    let database = space.find(query!(Database, block = &table)).database;
    let title = database.unwrap().fields.remove(0).id;
    let row = space.row(&table);
    let lunch = written(BridgeCellKind::Text, "A distinctive lunch");
    space.fill(&table, &row, &title, lunch.clone());
    space.make(mutation!(
        AddTableView,
        page = &space.page,
        block = &table,
        text = ""
    ));
    let choices = space.template_choices(space.page.clone()).unwrap();
    let choice = choices.parts.iter().find(|part| part.id == table);
    let choice = choice.unwrap();
    assert_eq!((choice.own, choice.always, choice.rows), (true, false, 1));
    for rows in [false, true] {
        let copied = BridgeCopied {
            pages: false,
            parts: vec![BridgeCopiedPart {
                id: table.clone(),
                app: false,
                rows,
            }],
        };
        let brought = space
            .template_along(space.page.clone(), copied.clone())
            .unwrap();
        assert!(brought.automations.is_empty() && brought.templates.is_empty());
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
            .filter(|known| known.template.as_ref() == Some(&template))
            .collect();
        assert_eq!(own.len(), 1);
        assert_eq!(own[0].name, "Expenses");
        let kept = space.find(query!(Rows, block = &own[0].id)).rows;
        let kept: Vec<_> = kept.iter().map(|row| &row.cells[0].value).collect();
        assert_eq!(kept, vec![&lunch; usize::from(rows)]);
    }
}
