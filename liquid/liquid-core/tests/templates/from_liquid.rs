use super::*;
use liquid_core::{Missing, TemplateEntry};

impl Board {
    fn shipped(&mut self, title: &str) -> TemplateEntry {
        let mut listed = self.w.templates().unwrap();
        listed.retain(|entry| entry.title == title);
        assert_eq!(listed.len(), 1, "{listed:?}");
        listed.remove(0)
    }

    fn edit(&mut self, template: &PageId) -> PageId {
        let edit = EditTemplate {
            template: template.clone(),
            area: self.area.clone(),
            id: None,
        };
        page_of(created(&mut self.w, edit))
    }
}

#[test]
fn a_template_of_liquid_is_there_without_anything_stored_and_makes_a_whole_page() {
    let mut b = Board::new();
    let before = b.w.history(None, 100).unwrap().len();
    let board = b.shipped("Ticket board");
    assert_eq!((board.area.clone(), board.removed), (None, false));
    let preview = b.w.template_preview(&board.id).unwrap();
    assert!(preview.about.contains("one click"));
    let tables: Vec<_> = preview
        .tables
        .iter()
        .map(|table| (table.name.as_str(), table.fields, table.links.join(", ")))
        .collect();
    assert_eq!(
        tables,
        [("Tickets", 7, "Epics".into()), ("Epics", 4, String::new())]
    );
    let views: Vec<_> = preview
        .views
        .iter()
        .map(|view| (view.name.as_str(), view.by.as_deref()))
        .collect();
    assert_eq!(
        views,
        [
            ("Board", Some("Status")),
            ("Table", None),
            ("Calendar", Some("Due"))
        ]
    );
    assert_eq!(
        preview.automations,
        [(
            "Assign a ticket".to_owned(),
            vec![Missing::Project, Missing::Access]
        )]
    );
    let ready = &preview.board[1];
    assert_eq!((ready.0.name.as_str(), ready.1.len()), ("Ready", 2));
    assert_eq!(b.w.history(None, 100).unwrap().len(), before);

    let page = b.from(&board.id);
    let tickets = b.shown(&page, BlockKind::Database);
    let names: Vec<_> =
        b.w.tables()
            .unwrap()
            .into_iter()
            .map(|table| table.name)
            .collect();
    assert_eq!(names, ["Epics", "Tickets", "Tickets 2", "Epics 2"]);
    let own = b.w.automations().unwrap().remove(0);
    assert_eq!(own.came_with, Some(page));
    assert_eq!(own.setup.trigger.as_ref().unwrap().table(), &tickets);
    assert_eq!(b.w.history(None, 100).unwrap().len(), before + 1);
}

#[test]
fn a_changed_template_takes_the_place_of_the_one_from_liquid() {
    let mut b = Board::new();
    let shipped = b.shipped("Ticket board");
    let own = b.edit(&shipped.id);
    let listed = b.shipped("Ticket board");
    assert_eq!(
        (listed.id.clone(), listed.area),
        (own.clone(), Some(b.area.clone()))
    );
    let rename = RenamePage {
        page: own.clone(),
        title: "Bugs".into(),
    };
    apply(&mut b.w, rename).unwrap();
    let page = b.from(&shipped.id);
    let pages = b.w.pages(&b.area).unwrap();
    let made = pages.iter().find(|entry| entry.id == page).unwrap();
    assert_eq!(
        made.title, "Bugs",
        "an Automation that names it gets the changed one"
    );

    let deleted = apply(&mut b.w, DeletePage { page: own.clone() }).unwrap();
    assert!(b.shipped("Ticket board").removed);
    b.w.revert(&owner(), &[deleted.action]).unwrap();
    assert_eq!(b.shipped("Bugs").id, own);
}

#[test]
fn a_removed_template_stays_away_until_it_is_brought_back() {
    let mut b = Board::new();
    let shipped = b.shipped("Ticket board").id;
    let set = |removed| SetTemplateRemoved {
        template: shipped.clone(),
        removed,
    };
    apply(&mut b.w, set(true)).unwrap();
    assert!(b.shipped("Ticket board").removed);
    assert_eq!(apply(&mut b.w, set(true)).unwrap_err(), Error::NoChange);
    let from = CreatePageFrom {
        id: None,
        area: b.area.clone(),
        parent: None,
        template: shipped.clone(),
    };
    assert_eq!(apply(&mut b.w, from.clone()).unwrap_err(), Error::NotFound);
    apply(&mut b.w, set(false)).unwrap();
    assert!(!b.shipped("Ticket board").removed);
    apply(&mut b.w, from).unwrap();
}
