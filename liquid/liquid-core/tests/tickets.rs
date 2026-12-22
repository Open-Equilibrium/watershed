#![allow(clippy::unwrap_used)]

mod common;

use common::*;
use liquid_core::{
    Access, Assign, Assignee, Cell, Created, FieldKind, Layout, ModelPick, Mutation, NewThread,
    Step, Template, ThreadPermissions, Trigger,
};

#[test]
fn tickets_come_as_one_undoable_entry_with_their_automation_off() {
    let mut w = workspace();
    let area = area(&mut w, "Product");
    let assign = Assign {
        host: "desk".into(),
        host_name: "This Mac".into(),
        to: Assignee::Thread(Box::new(NewThread {
            root: "/code/acme-api".into(),
            project: "acme-api".into(),
            model: ModelPick {
                instance: "claude".into(),
                model: "opus".into(),
                options: Vec::new(),
                toggles: Vec::new(),
            },
            permissions: ThreadPermissions::Supervised,
            access: Some(Access {
                role: Template::CanEdit.id(),
                area: Some(area.clone()),
            }),
        })),
        task: String::new(),
        field: None,
    };
    let create = Mutation::CreateTickets {
        area: area.clone(),
        assign: Box::new(assign),
        id: None,
    };
    let Created::Page(page) = created(&mut w, create) else {
        panic!("a Page")
    };

    let known = |w: &mut Workspace| -> Vec<String> {
        w.tables()
            .unwrap()
            .into_iter()
            .map(|table| table.name)
            .collect()
    };
    assert_eq!(known(&mut w), ["Epics", "Tickets"]);
    let tickets = w.tables().unwrap()[1].id.clone();
    let database = w.database(&tickets).unwrap().unwrap();
    let fields: Vec<_> = database
        .fields
        .iter()
        .map(|field| (field.name.as_str(), field.kind.clone()))
        .collect();
    assert_eq!(
        fields,
        [
            ("Title", FieldKind::Text),
            ("Status", FieldKind::Select),
            ("Priority", FieldKind::Select),
            ("Epic", FieldKind::Link),
            ("Due", FieldKind::Date),
            ("Agent", FieldKind::Agent),
            ("Assign", FieldKind::Button),
        ]
    );
    let states: Vec<_> = database.fields[1]
        .options
        .iter()
        .map(|option| option.name.as_str())
        .collect();
    assert_eq!(
        states,
        ["Backlog", "Ready", "In progress", "In review", "Done"]
    );
    assert_eq!(w.rows(&tickets, &all()).unwrap().rows.len(), 2);

    let views = w.views(&page, 0, 10).unwrap();
    let layouts: Vec<_> = views[0].tabs.iter().map(|tab| tab.setup.layout).collect();
    assert_eq!(layouts, [Layout::Board, Layout::Table, Layout::Calendar]);
    assert_eq!(
        views[0].tabs[0].setup.group.as_ref(),
        Some(&database.fields[1].id)
    );

    let automation = w.automations().unwrap().remove(0);
    assert!(!automation.on);
    assert_eq!(automation.setup.name, "Assign a ticket");
    assert_eq!(
        automation.setup.trigger,
        Some(Trigger::Clicked(
            tickets.clone(),
            database.fields[6].id.clone()
        ))
    );
    let [
        Step::Assign(assign),
        Step::Set {
            field,
            value: Cell::Select(doing),
        },
    ] = automation.setup.steps.as_slice()
    else {
        panic!("two steps")
    };
    assert_eq!(assign.field.as_ref(), Some(&database.fields[5].id));
    assert!(assign.task.contains(database.fields[0].id.as_str()));
    assert_eq!(
        (field, doing),
        (&database.fields[1].id, &database.fields[1].options[2].id)
    );

    assert_eq!(
        entries(&mut w)[0].title,
        "Created “Ticket board” from the template “Tickets”"
    );
    w.undo(&owner()).unwrap();
    assert!(known(&mut w).is_empty());
    assert!(w.automations().unwrap().is_empty());
    assert!(w.pages(&area).unwrap().is_empty());
}
