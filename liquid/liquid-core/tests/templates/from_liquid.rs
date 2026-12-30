use super::*;
use liquid_core::{MemoryStore, Missing, Store, TemplateEntry};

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

    fn views_on(&mut self, page: &PageId) -> Vec<String> {
        let views = self.w.views(page, 0, usize::MAX).unwrap().into_iter();
        let views = views.filter(|view| view.kind != BlockKind::Section);
        let names = views.flat_map(|view| match view.tabs.is_empty() {
            true => vec![view.title],
            false => view.tabs.into_iter().map(|tab| tab.setup.name).collect(),
        });
        names.collect()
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
    assert_eq!(preview.automations, ["Assign a ticket"]);
    assert_eq!(b.w.history(None, 100).unwrap().len(), before);

    let page = b.from(&board.id);
    assert_eq!(b.views_on(&page), ["Board", "Table", "Calendar"]);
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
        title: None,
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

#[test]
fn a_crm_and_a_content_calendar_come_from_liquid_as_data() {
    let mut b = Board::new();
    let mut of = |title: &str| {
        let template = b.shipped(title).id;
        let preview = b.w.template_preview(&template).unwrap();
        let tables = preview.tables.into_iter();
        let page = b.from(&template);
        let views = b.views_on(&page);
        let mut brought = b.w.automations().unwrap();
        brought.retain(|known| known.came_with.as_ref() == Some(&page));
        let missing = brought.into_iter().map(|known| known.setup.missing());
        (
            tables
                .map(|table| (table.name, table.links.join(", ")))
                .collect::<Vec<_>>(),
            views,
            missing.collect::<Vec<_>>(),
        )
    };
    let named = |tables: &[(&str, &str)]| {
        let tables = tables.iter();
        tables
            .map(|(name, link)| ((*name).to_owned(), (*link).to_owned()))
            .collect::<Vec<_>>()
    };
    let (tables, views, missing) = of("CRM");
    let linked = [
        ("Deals", "Companies"),
        ("Companies", ""),
        ("People", "Companies"),
        ("Handovers", "Deals"),
    ];
    assert_eq!(tables, named(&linked));
    assert_eq!(
        views[..4],
        ["Board", "Open deals", "Calendar", "Value per stage"]
    );
    assert!(missing.iter().all(Vec::is_empty));

    let (tables, views, missing) = of("Content calendar");
    assert_eq!(tables, named(&[("Posts", "Campaigns"), ("Campaigns", "")]));
    assert_eq!(views[..3], ["Calendar", "Board", "Table"]);
    assert_eq!(missing[0], [Missing::Project, Missing::Access]);
}

#[test]
fn a_won_deal_gets_a_handover_that_links_to_it() {
    let mut b = Board::new();
    let crm = b.shipped("CRM").id;
    let page = b.from(&crm);
    let deals = b.shown(&page, BlockKind::Database);
    for automation in b.w.automations().unwrap() {
        let on = SetAutomationOn {
            automation: automation.id,
            on: true,
        };
        apply(&mut b.w, on).unwrap();
    }
    let field_of = |b: &mut Board, table: &BlockId, name: &str| {
        let fields = b.w.database(table).unwrap().unwrap().fields;
        fields.into_iter().find(|field| field.name == name).unwrap()
    };
    let stage = field_of(&mut b, &deals, "Stage");
    let option = |name: &str| {
        let option = stage.options.iter().find(|option| option.name == name);
        Cell::Select(option.unwrap().id.clone())
    };
    let added = common::row(&mut b.w, &deals);
    let rows = b.w.rows(&deals, &all()).unwrap().rows;
    let of = |id: &RowId| rows.iter().find(|row| row.id == *id).unwrap();
    assert_eq!(of(&added).cell(&stage.id), Some(&option("New")));

    let won = SetCell {
        block: deals.clone(),
        row: rows[0].id.clone(),
        field: stage.id.clone(),
        value: option("Won"),
    };
    let ran = apply(&mut b.w, won).unwrap().ran;
    assert_eq!(
        ran[0].notices,
        ["Your first deal is won. Its handover is ready to plan."]
    );
    let tables = b.w.tables().unwrap();
    let handovers = tables.iter().find(|table| table.name == "Handovers");
    let handovers = handovers.unwrap().id.clone();
    let deal = field_of(&mut b, &handovers, "Deal").id;
    assert_eq!(
        b.cells(&handovers, &deal),
        [Cell::Links(vec![rows[0].id.clone()])]
    );
}

#[test]
fn two_devices_that_remove_different_templates_at_once_both_keep_their_removal() {
    let mut b = Board::new();
    let removed = ["Ticket board", "CRM"].map(|title| b.shipped(title).id);
    let base = b.w.into_store();
    let workspace = liquid_core::Document::Workspace;
    let read = |store: &mut MemoryStore| {
        automerge::AutoCommit::load(&store.chunks(&workspace).unwrap().concat()).unwrap()
    };
    let [mut mine, mut theirs] = removed.map(|template| {
        let mut w = Workspace::open(base.clone()).unwrap();
        let remove = SetTemplateRemoved {
            template,
            removed: true,
        };
        apply(&mut w, remove).unwrap();
        w.into_store()
    });
    let mut both = read(&mut mine);
    both.merge(&mut read(&mut theirs)).unwrap();
    let merged = liquid_core::Write::Replace {
        document: workspace.clone(),
        snapshot: both.save(),
    };
    mine.migrate(&[merged]).unwrap();
    let mut w = Workspace::open(mine).unwrap();
    let gone = w.templates().unwrap().into_iter();
    let gone = gone.filter(|entry| entry.removed).map(|entry| entry.title);
    assert_eq!(gone.collect::<Vec<_>>(), ["Ticket board", "CRM"]);
}
