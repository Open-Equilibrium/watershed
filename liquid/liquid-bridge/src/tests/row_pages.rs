use super::automation::{step, when};
use super::space::{Space, all_of, cell, every_entry, mutation, query, written};
use super::workspace::{section_edit, typed};
use crate::api::automation::{BridgeStep, BridgeStepKind, BridgeTriggerKind};
use crate::api::chart::{BridgeChartKind, BridgeChartSetup, BridgeChartValue};
use crate::api::database::{
    BridgeCell, BridgeCellKind, BridgeFieldKind, BridgeFilter, BridgeLinkedRow, BridgeMatch,
};
use crate::api::history::{BridgeEntryQuery, BridgeRowVersion};
use crate::api::section::{BridgeSectionEdit, BridgeSectionEditKind};
use crate::api::workspace::{BridgeFound, BridgeResource, BridgeResourceKind, BridgeRowPage};

struct Epics {
    space: Space,
    epics: String,
    tickets: String,
    name: String,
    epic: String,
    exports: String,
    page: String,
}

fn reliable() -> BridgeCell {
    written(BridgeCellKind::Text, "Reliable exports")
}

fn epics(name: &str) -> Epics {
    let space = Space::new(name);
    let (epics, tickets) = (space.table("Epics"), space.table("Tickets"));
    let database = space.find(query!(Database, block = &epics)).database;
    let name = database.unwrap().fields.remove(0).id;
    let epic = space.field(&tickets, "Epic", BridgeFieldKind::Link);
    let to = mutation!(SetFieldLink, block = &tickets, field = &epic, link = &epics);
    space.make(to);
    let exports = space.row(&epics);
    space.fill(&epics, &exports, &name, reliable());
    let place = space.find(query!(RowPage, block = &epics, row = &exports));
    let page = place.row_page.unwrap().page;
    Epics {
        space,
        epics,
        tickets,
        name,
        epic,
        exports,
        page,
    }
}

#[test]
fn an_open_page_of_a_row_hears_what_changes_on_the_page_template_it_shows() {
    let e = epics("page-template");
    let saved = mutation!(DuplicatePage, page = &e.space.page, on = true);
    let template = e.space.make(saved).page.unwrap();
    let shown = || e.space.find(query!(Views, page = &e.page)).views;
    let heard = e.space.hear(
        1,
        BridgeResource {
            page: Some(e.page.clone()),
            ..all_of(BridgeResourceKind::Views)
        },
    );
    let count = || heard.lock().unwrap().len();
    let set = |template: Option<String>| {
        e.space.make(mutation!(
            SetPageTemplate,
            block = &e.epics,
            template = template
        ))
    };

    let before = count();
    set(Some(template.clone()));
    assert!(count() > before);
    let database = e.space.find(query!(Database, block = &e.epics)).database;
    assert_eq!(database.unwrap().page_template.as_ref(), Some(&template));
    assert_eq!(shown().len(), 1);
    assert_eq!(
        e.space.tables_showing(template.clone()).unwrap(),
        std::slice::from_ref(&e.epics)
    );
    let block = shown().remove(0).block;
    let section = BridgeResource {
        page: Some(e.page.clone()),
        block: Some(block),
        ..all_of(BridgeResourceKind::Block)
    };
    let words = e.space.hear(2, section);

    let views = e.space.find(query!(Views, page = &template)).views;
    let (texts, blocks) = (words.lock().unwrap().len(), count());
    e.space.make(typed(&template, &views[0].block, 1, "Plan "));
    assert_eq!(words.lock().unwrap().len(), texts + 1);
    e.space
        .make(mutation!(AddSection, page = &template, text = "Next steps"));
    assert!(count() > blocks);
    assert_eq!(shown().len(), 2);

    let before = count();
    set(None);
    assert!(count() > before);
    assert!(shown().is_empty());
}

#[test]
fn an_open_page_of_a_row_hears_a_cell_that_turns_a_number_in_its_text() {
    let e = epics("page-template-values");
    let saved = mutation!(DuplicatePage, page = &e.space.page, on = true);
    let template = e.space.make(saved).page.unwrap();
    let chart = e
        .space
        .make(mutation!(AddChartBlock, page = &template))
        .block;
    let chart = chart.unwrap();
    let on_this_row = BridgeFilter {
        field: e.epic.clone(),
        matches: BridgeMatch::ThisRow,
        value: None,
        until: None,
        moving: None,
    };
    let setup = BridgeChartSetup {
        kind: BridgeChartKind::Bar,
        table: Some(e.tickets.clone()),
        page: None,
        block: None,
        source: None,
        group: None,
        value: BridgeChartValue::Count,
        field: None,
        filters: vec![on_this_row],
        unit: None,
        from: None,
        to: None,
        over_time: false,
        even: false,
    };
    let set = mutation!(SetChart, page = &template, block = &chart, chart = setup);
    e.space.make(set);
    let first = e
        .space
        .find(query!(Views, page = &template))
        .views
        .remove(1);
    let value = BridgeSectionEdit {
        text: format!("SUM({{{template}.{chart}}})"),
        ..section_edit(BridgeSectionEditKind::Value, 1, 1)
    };
    let edits = vec![value];
    e.space.make(mutation!(
        EditSection,
        page = &template,
        block = &first.block,
        edits = edits
    ));
    e.space.make(mutation!(
        SetPageTemplate,
        block = &e.epics,
        template = Some(template)
    ));
    let block = e
        .space
        .find(query!(Views, page = &e.page))
        .views
        .remove(1)
        .block;
    let text = || {
        let read = query!(Section, page = &e.page, block = &block);
        format!("{:?}", e.space.find(read).section)
    };
    let shown = text();
    let words = e.space.hear(
        1,
        BridgeResource {
            page: Some(e.page.clone()),
            block: Some(block.clone()),
            ..all_of(BridgeResourceKind::Block)
        },
    );
    let ticket = e.space.row(&e.tickets);
    let before = words.lock().unwrap().len();
    let of = BridgeCell {
        links: vec![BridgeLinkedRow {
            id: e.exports.clone(),
            name: String::new(),
            page: false,
            shown_id: None,
            table: None,
            moved: None,
        }],
        ..cell(BridgeCellKind::Links)
    };
    e.space.fill(&e.tickets, &ticket, &e.epic, of);
    assert_ne!(text(), shown);
    assert_eq!(words.lock().unwrap().len(), before + 1);
}

#[test]
fn a_row_names_its_page_and_shows_that_it_is_written() {
    let e = epics("row-page");
    let place = |written| BridgeRowPage {
        page: e.page.clone(),
        area: e.space.area.clone(),
        table: e.epics.clone(),
        row: e.exports.clone(),
        title: "Reliable exports".into(),
        written,
        moved_to: None,
        starts_again: false,
    };
    let asked = || e.space.find(query!(RowPage, page = &e.page));
    assert_eq!((asked().row_page, asked().text), (Some(place(false)), None));
    let ordinary = e.space.find(query!(RowPage, page = &e.space.page));
    assert_eq!(ordinary.row_page, None);

    let link = |epic: &str| BridgeCell {
        links: vec![BridgeLinkedRow {
            id: epic.into(),
            name: String::new(),
            page: false,
            shown_id: None,
            table: None,
            moved: None,
        }],
        ..cell(BridgeCellKind::Links)
    };
    let linking = e.space.row(&e.tickets);
    let billing = e.space.row(&e.epics);
    let elsewhere = e.space.row(&e.tickets);
    for (ticket, epic) in [(&linking, &e.exports), (&elsewhere, &billing)] {
        e.space.fill(&e.tickets, ticket, &e.epic, link(epic));
    }
    e.space.row(&e.tickets);
    let text = "Customers cannot open the file";
    e.space
        .make(mutation!(AddSection, page = &e.page, text = text));
    assert_eq!(
        (asked().row_page, asked().text),
        (Some(place(true)), Some(text.into()))
    );
    let one = e
        .space
        .find(query!(Rows, block = &e.epics, row = &e.exports));
    assert_eq!(one.rows.len(), 1);
    assert!(one.rows[0].page);

    let filter = BridgeFilter {
        field: e.epic.clone(),
        matches: BridgeMatch::ThisRow,
        value: None,
        until: None,
        moving: None,
    };
    let related = query!(
        Rows,
        block = &e.tickets,
        page = &e.page,
        filters = vec![filter]
    );
    let rows = e.space.find(related).rows;
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].id, linking);
    let shown = rows[0].cells.iter().find(|cell| cell.field == e.epic);
    assert!(shown.unwrap().value.links[0].page);

    for (search, found) in [
        ("Reliable", BridgeFound::Row),
        ("Customers", BridgeFound::Text),
    ] {
        let hits = e.space.find(query!(Search, search = search)).hits;
        let place = Some(place(true));
        assert!(
            hits.iter()
                .any(|hit| hit.found == found && hit.row_page == place)
        );
    }
    let dependents = e.space.find(query!(TableDependents, block = &e.epics));
    assert_eq!(dependents.count, 1);
    let of_row = query!(TableDependents, block = &e.epics, row = &e.exports);
    assert!(e.space.find(of_row).dependents.is_empty());
}

#[test]
fn an_earlier_version_of_a_row_page_returns_its_text_or_its_fields() {
    let e = epics("row-version");
    e.space
        .make(mutation!(AddSection, page = &e.page, text = "First"));
    let of_page = BridgeEntryQuery {
        page: Some(e.page.clone()),
        ..every_entry()
    };
    let to = e.space.entries(of_page).remove(0).actions.remove(0);
    let renamed = written(BridgeCellKind::Text, "Exports");
    e.space.fill(&e.epics, &e.exports, &e.name, renamed);
    let version = || e.space.row_version(e.page.clone(), to.clone()).unwrap();
    let differ = |text, fields| BridgeRowVersion { text, fields };
    assert_eq!(version(), differ(false, true));
    e.space
        .make(mutation!(AddSection, page = &e.page, text = "Second"));
    assert_eq!(version(), differ(true, true));
    let text = || {
        let export = e.space.export_markdown(e.page.clone(), false);
        export.unwrap().files.remove(0).text
    };
    let before = text();
    e.space.restore_fields(e.page.clone(), to.clone()).unwrap();
    assert_eq!(version(), differ(true, false));
    let row = query!(Rows, block = &e.epics, row = &e.exports);
    let cells = e.space.find(row).rows.remove(0).cells;
    assert_eq!(cells[0].value, reliable());
    assert_eq!(text(), before.replace("# Exports", "# Reliable exports"));
}

#[test]
fn a_row_that_is_gone_has_no_page_and_is_no_error() {
    let e = epics("row-gone");
    let remove = mutation!(RemoveRow, block = &e.epics, row = &e.exports);
    e.space.make(remove);
    let by_row = query!(RowPage, block = &e.epics, row = &e.exports);
    let by_page = query!(RowPage, page = &e.page);
    for query in [by_row, by_page] {
        assert_eq!(e.space.find(query).row_page, None);
    }
}

#[test]
fn a_step_that_fills_the_row_itself_is_read_as_it_was_saved() {
    let e = epics("row-step");
    let template = mutation!(CreatePage, area = &e.space.area, text = "Report");
    let template = e.space.make(template).page.unwrap();
    let as_template = mutation!(DuplicatePage, page = &template, on = true);
    let template = e.space.make(as_template).page.unwrap();
    let fill = BridgeStep {
        template: Some(template),
        area: Some(e.space.area.clone()),
        row: true,
        ..step(BridgeStepKind::CreatePage)
    };
    let setup = when(BridgeTriggerKind::RowAdded, &e.epics, None, vec![fill]);
    let create = mutation!(CreateAutomation, automation_setup = setup.clone());
    e.space.make(create);
    let kept = e.space.find(query!(Automations)).automations.remove(0);
    assert_eq!(kept.setup.steps, setup.steps);
}
