#![allow(clippy::unwrap_used)]

mod common;

use common::*;
use liquid_core::{
    AreaId, BlockId, Cell, Created, Document, Error, FieldKind, Found, Hit, Layout, MemoryStore,
    Mutation, PageId, Purge, RowId, Store, ViewId,
};

struct Home {
    workspace: Workspace,
    area: AreaId,
}

impl Home {
    fn new() -> Self {
        let mut workspace = workspace();
        let Created::Area(area) = created(
            &mut workspace,
            Mutation::CreateArea {
                name: "Private".into(),
            },
        ) else {
            panic!("an area")
        };
        Self { workspace, area }
    }

    fn page(&mut self, title: &str) -> PageId {
        let Created::Page(page) = created(
            &mut self.workspace,
            Mutation::CreatePage {
                area: self.area.clone(),
                parent: None,
                title: title.into(),
            },
        ) else {
            panic!("a Page")
        };
        page
    }

    fn text(&mut self, page: &PageId, text: &str) -> (BlockId, ViewId) {
        let Created::Block { block, view } = created(
            &mut self.workspace,
            Mutation::AddSection {
                page: page.clone(),
                after: None,
                text: text.into(),
            },
        ) else {
            panic!("a Section")
        };
        (block, view)
    }

    fn edit(&mut self, mutation: Mutation) -> Result<(), Error> {
        apply(&mut self.workspace, mutation).map(|_| ())
    }

    fn found(&mut self, query: &str, found: Found) -> Vec<Hit> {
        self.workspace.search(query, found, 10).unwrap()
    }

    fn ids(&mut self, query: &str, found: Found) -> Vec<String> {
        self.found(query, found)
            .into_iter()
            .map(|hit| hit.id)
            .collect()
    }
}

#[test]
fn titles_names_and_text_are_found_by_the_start_of_their_words() {
    let mut home = Home::new();
    let trip = home.page("Trip to Lisbon");
    let budget = home.page("Household budget");
    let (block, _) = home.text(&trip, "We expect rain on Tuesday.");
    let Created::Block { block: table, .. } = created(
        &mut home.workspace,
        Mutation::AddDatabaseBlock {
            page: budget,
            after: None,
            name: "Expenses".into(),
            layout: Layout::Table,
        },
    ) else {
        panic!("a Table")
    };
    assert_eq!(home.ids("lis", Found::Page), [trip.to_string()]);
    assert_eq!(home.ids("exp", Found::Table), [table.to_string()]);
    let text = home.found("exp", Found::Text);
    assert_eq!(text.len(), 1);
    assert_eq!(
        (text[0].id.as_str(), text[0].page.as_ref()),
        (block.as_str(), Some(&trip))
    );
    assert!(text[0].text.contains("expect"));
    assert!(
        home.ids("pect", Found::Text).is_empty(),
        "words match from their start"
    );
    assert_eq!(home.ids("RAIN tues", Found::Text), [block.to_string()]);
    assert!(home.ids("rain monday", Found::Text).is_empty());
    assert!(home.ids("  ", Found::Page).is_empty());
    assert!(home.ids("\"", Found::Page).is_empty());
}

#[test]
fn edits_renames_and_removals_keep_the_index_current() {
    let mut home = Home::new();
    let trip = home.page("Trip to Lisbon");
    let (block, view) = home.text(&trip, "Book the flat");
    home.edit(splice(&trip, &block, 14, 0, " in Alfama"))
        .unwrap();
    assert_eq!(home.ids("alfama", Found::Text), [block.to_string()]);
    home.edit(Mutation::EditSection {
        page: trip.clone(),
        block: block.clone(),
        edits: vec![
            liquid_core::SectionEdit::Split {
                at: 5,
                style: liquid_core::TextStyle::Paragraph,
            },
            liquid_core::SectionEdit::Mark {
                start: 6,
                end: 10,
                mark: liquid_core::TextMark::Bold,
            },
        ],
    })
    .unwrap();
    let hits = home.found("alfama", Found::Text);
    assert_eq!(hits[0].text, "Book\n the flat in Alfama");
    home.edit(Mutation::RenamePage {
        page: trip.clone(),
        title: "Trip to Porto".into(),
    })
    .unwrap();
    assert!(home.ids("lisbon", Found::Page).is_empty());
    assert_eq!(home.ids("porto", Found::Page), [trip.to_string()]);
    home.edit(Mutation::RemoveView { page: trip, view })
        .unwrap();
    assert!(home.ids("alfama", Found::Text).is_empty());
}

#[test]
fn a_workspace_held_as_a_version_finds_its_pages_once_opened() {
    let mut home = Home::new();
    let trip = home.page("Trip to Lisbon");
    let documents = [
        Document::Workspace,
        Document::Area(home.area.clone()),
        Document::Page(trip.clone()),
    ];
    let mut store = home.workspace.into_store();
    let held = documents.map(|document| {
        let bytes = store.chunks(&document).unwrap().concat();
        (document, bytes)
    });
    let mut opened = Workspace::open(MemoryStore::holding(held.to_vec())).unwrap();
    assert_eq!(
        opened.search("lisbon", Found::Page, 10).unwrap()[0].id,
        trip.to_string()
    );
}

#[test]
fn a_long_section_is_named_once_and_its_chunks_do_not_crowd_out_other_sections() {
    let mut home = Home::new();
    let trip = home.page("Trip to Lisbon");
    let filler = "the quiet harbour holds boats and ferries all day long ".repeat(12);
    let (long, _) = home.text(
        &trip,
        &[filler.as_str(), &filler, &format!("{filler} lantern")].join("\n"),
    );
    let (short, _) = home.text(&trip, "A harbour walk");
    let mut named = home.ids("harbour", Found::Text);
    named.sort();
    let mut both = [long.to_string(), short.to_string()];
    both.sort();
    assert_eq!(named, both, "each Section is named once");
    assert_eq!(
        home.workspace
            .search("harbour", Found::Text, 1)
            .unwrap()
            .len(),
        1,
        "the limit counts Sections, not chunks"
    );
    let lantern = home.found("lantern", Found::Text);
    assert_eq!(lantern.len(), 1);
    assert_eq!(lantern[0].id, long.to_string());
    assert!(lantern[0].text.contains("lantern"));
}

#[test]
fn a_section_whose_words_are_in_different_chunks_is_found_once() {
    let mut home = Home::new();
    let trip = home.page("Trip");
    let filler = "the quiet harbour holds boats and ferries all day long ".repeat(12);
    let (section, _) = home.text(
        &trip,
        &[format!("lisbon {filler}"), format!("{filler}lantern")].join("\n"),
    );
    assert_eq!(
        home.ids("lisbon lantern", Found::Text),
        [section.to_string()],
        "each word may be in any chunk of the Section"
    );
    assert!(home.ids("lisbon zebra", Found::Text).is_empty());
    let found = home.found("lantern lisbon", Found::Text);
    assert_eq!(found.len(), 1);
    assert!(found[0].text.contains("lantern") || found[0].text.contains("lisbon"));
}

fn name_field(workspace: &mut Workspace, table: &BlockId) -> liquid_core::FieldId {
    workspace.database(table).unwrap().unwrap().fields[0]
        .id
        .clone()
}

fn assert_same(mut found: Vec<String>, expected: [String; 2]) {
    found.sort();
    let mut expected = expected.to_vec();
    expected.sort();
    assert_eq!(found, expected);
}

fn row_key(table: &BlockId, row: &RowId) -> String {
    format!("{table}/{row}")
}

#[test]
fn table_rows_are_found_by_their_cells_as_shown() {
    let mut home = Home::new();
    let trip = home.page("Trip to Lisbon");
    let (trips, _) = table(&mut home.workspace, &trip, "Trips");
    let trip_name = name_field(&mut home.workspace, &trips);
    let lisbon = row(&mut home.workspace, &trips);
    set_cell(
        &mut home.workspace,
        &trips,
        &lisbon,
        &trip_name,
        Cell::Text("Lisbon".into()),
    );
    let (expenses, _) = table(&mut home.workspace, &trip, "Expenses");
    let item = name_field(&mut home.workspace, &expenses);
    let kind = field(&mut home.workspace, &expenses, "Kind", FieldKind::Select);
    let groceries = option(&mut home.workspace, &expenses, &kind, "Groceries");
    let link = field(&mut home.workspace, &expenses, "Trip", FieldKind::Link);
    home.edit(Mutation::SetFieldLink {
        block: expenses.clone(),
        field: link.clone(),
        table: Some(trips.clone()),
    })
    .unwrap();
    let dinner = row(&mut home.workspace, &expenses);
    set_cell(
        &mut home.workspace,
        &expenses,
        &dinner,
        &item,
        Cell::Text("Dinner".into()),
    );
    set_cell(
        &mut home.workspace,
        &expenses,
        &dinner,
        &kind,
        Cell::Select(groceries),
    );
    set_cell(
        &mut home.workspace,
        &expenses,
        &dinner,
        &link,
        Cell::Links(vec![lisbon]),
    );

    let key = row_key(&expenses, &dinner);
    let hits = home.found("dinner", Found::Row);
    assert_eq!(hits.len(), 1);
    assert_eq!(
        (hits[0].id.as_str(), hits[0].page.as_ref()),
        (key.as_str(), None)
    );
    assert_eq!(hits[0].text, "Dinner, Groceries, Lisbon");
    assert!(home.ids("groceries", Found::Row).contains(&key));
    assert!(home.ids("lisbon", Found::Row).contains(&key));
    assert!(home.ids("pect", Found::Row).is_empty());
    assert!(home.ids("dinner", Found::Text).is_empty());
}

#[test]
fn table_row_entries_follow_edits_and_removals() {
    let mut home = Home::new();
    let trip = home.page("Trip to Lisbon");
    let (expenses, _) = table(&mut home.workspace, &trip, "Expenses");
    let item = name_field(&mut home.workspace, &expenses);
    let kind = field(&mut home.workspace, &expenses, "Kind", FieldKind::Select);
    let groceries = option(&mut home.workspace, &expenses, &kind, "Groceries");
    let dinner = row(&mut home.workspace, &expenses);
    set_cell(
        &mut home.workspace,
        &expenses,
        &dinner,
        &item,
        Cell::Text("Dinner".into()),
    );
    set_cell(
        &mut home.workspace,
        &expenses,
        &dinner,
        &kind,
        Cell::Select(groceries.clone()),
    );
    let key = row_key(&expenses, &dinner);
    assert_eq!(home.ids("dinner", Found::Row), std::slice::from_ref(&key));

    set_cell(
        &mut home.workspace,
        &expenses,
        &dinner,
        &item,
        Cell::Text("Lunch".into()),
    );
    assert!(home.ids("dinner", Found::Row).is_empty());
    assert_eq!(home.ids("lunch", Found::Row), std::slice::from_ref(&key));

    home.edit(Mutation::SetOption {
        block: expenses.clone(),
        field: kind.clone(),
        option: groceries,
        name: "Food".into(),
        color: 0,
    })
    .unwrap();
    assert!(home.ids("groceries", Found::Row).is_empty());
    assert_eq!(home.ids("food", Found::Row), std::slice::from_ref(&key));

    home.edit(Mutation::RemoveField {
        block: expenses.clone(),
        field: kind,
    })
    .unwrap();
    assert!(home.ids("food", Found::Row).is_empty());
    assert_eq!(home.ids("lunch", Found::Row), std::slice::from_ref(&key));

    home.edit(Mutation::RemoveRow {
        block: expenses,
        row: dinner,
    })
    .unwrap();
    assert!(home.ids("lunch", Found::Row).is_empty());
}

#[test]
fn a_deleted_table_leaves_its_rows_and_undo_brings_them_back() {
    let mut home = Home::new();
    let trip = home.page("Trip to Lisbon");
    let (expenses, _) = table(&mut home.workspace, &trip, "Expenses");
    let item = name_field(&mut home.workspace, &expenses);
    let dinner = row(&mut home.workspace, &expenses);
    set_cell(
        &mut home.workspace,
        &expenses,
        &dinner,
        &item,
        Cell::Text("Dinner".into()),
    );
    let key = row_key(&expenses, &dinner);

    home.edit(Mutation::DeleteTable {
        block: expenses.clone(),
    })
    .unwrap();
    assert!(home.ids("dinner", Found::Row).is_empty());
    assert!(home.ids("expenses", Found::Table).is_empty());

    home.workspace.undo(&owner()).unwrap();
    assert_eq!(home.ids("dinner", Found::Row), std::slice::from_ref(&key));
    assert_eq!(home.ids("expenses", Found::Table), [expenses.to_string()]);
}

#[test]
fn a_copied_table_and_a_renamed_link_target_keep_their_rows_current() {
    let mut home = Home::new();
    let trip = home.page("Trip to Lisbon");
    let (trips, _) = table(&mut home.workspace, &trip, "Trips");
    let trip_name = name_field(&mut home.workspace, &trips);
    let lisbon = row(&mut home.workspace, &trips);
    set_cell(
        &mut home.workspace,
        &trips,
        &lisbon,
        &trip_name,
        Cell::Text("Lisbon".into()),
    );
    let (expenses, _) = table(&mut home.workspace, &trip, "Expenses");
    let link = field(&mut home.workspace, &expenses, "Trip", FieldKind::Link);
    home.edit(Mutation::SetFieldLink {
        block: expenses.clone(),
        field: link.clone(),
        table: Some(trips.clone()),
    })
    .unwrap();
    let dinner = row(&mut home.workspace, &expenses);
    set_cell(
        &mut home.workspace,
        &expenses,
        &dinner,
        &link,
        Cell::Links(vec![lisbon.clone()]),
    );
    let key = row_key(&expenses, &dinner);
    assert_eq!(
        home.ids("lisbon", Found::Row),
        [row_key(&trips, &lisbon), key.clone()]
    );

    set_cell(
        &mut home.workspace,
        &trips,
        &lisbon,
        &trip_name,
        Cell::Text("Porto".into()),
    );
    assert!(home.ids("lisbon", Found::Row).is_empty());
    assert_same(
        home.ids("porto", Found::Row),
        [row_key(&trips, &lisbon), key.clone()],
    );

    let Created::Block { block: copy, .. } = created(
        &mut home.workspace,
        Mutation::DuplicateTable {
            page: trip,
            after: None,
            table: expenses.clone(),
            name: "Expenses copy".into(),
            tabs: Vec::new(),
        },
    ) else {
        panic!("a copy")
    };
    let found = home.ids("porto", Found::Row);
    assert_eq!(found.len(), 3);
    assert_eq!(
        found
            .iter()
            .filter(|id| id.starts_with(&format!("{copy}/")))
            .count(),
        1
    );
}

#[test]
fn media_file_names_are_found_and_leave_with_their_block() {
    let mut home = Home::new();
    let trip = home.page("Trip to Lisbon");
    let mut upload = home.workspace.begin_upload(&owner(), 7).unwrap();
    home.workspace.upload(&mut upload, b"%PDF-1.").unwrap();
    let attachment = home.workspace.finish_upload(upload).unwrap();
    let Created::Block { block, view } = created(
        &mut home.workspace,
        Mutation::AddMediaBlock {
            page: trip.clone(),
            after: None,
            name: "Rental agreement.pdf".into(),
            media_type: "application/pdf".into(),
            attachment: attachment.id,
        },
    ) else {
        panic!("a Media Block")
    };
    let hits = home.found("agreement", Found::Media);
    assert_eq!(hits.len(), 1);
    assert_eq!(
        (
            hits[0].id.as_str(),
            hits[0].page.as_ref(),
            hits[0].text.as_str()
        ),
        (block.as_str(), Some(&trip), "Rental agreement.pdf")
    );
    assert!(home.ids("agreement", Found::Text).is_empty());

    home.edit(Mutation::RemoveView { page: trip, view })
        .unwrap();
    assert!(home.ids("agreement", Found::Media).is_empty());
}

#[test]
fn a_deleted_page_s_media_names_leave_search_until_undo_and_for_good_after_purge() {
    let mut home = Home::new();
    let trip = home.page("Trip to Lisbon");
    let mut upload = home.workspace.begin_upload(&owner(), 7).unwrap();
    home.workspace.upload(&mut upload, b"%PDF-1.").unwrap();
    let attachment = home.workspace.finish_upload(upload).unwrap();
    created(
        &mut home.workspace,
        Mutation::AddMediaBlock {
            page: trip.clone(),
            after: None,
            name: "Rental agreement.pdf".into(),
            media_type: "application/pdf".into(),
            attachment: attachment.id,
        },
    );
    assert_eq!(home.ids("agreement", Found::Media).len(), 1);

    home.edit(Mutation::DeletePage { page: trip.clone() })
        .unwrap();
    assert!(home.ids("agreement", Found::Media).is_empty());

    home.workspace.undo(&owner()).unwrap().unwrap();
    assert_eq!(home.ids("agreement", Found::Media).len(), 1);
    home.workspace.redo(&owner()).unwrap().unwrap();
    assert!(home.ids("agreement", Found::Media).is_empty());

    home.workspace.purge(&owner(), &Purge::Page(trip)).unwrap();
    assert!(home.ids("agreement", Found::Media).is_empty());
}

#[test]
fn renaming_a_row_nothing_links_to_loads_no_other_table() {
    let mut home = Home::new();
    let trip = home.page("Trip to Lisbon");
    let (trips, _) = table(&mut home.workspace, &trip, "Trips");
    let trip_name = name_field(&mut home.workspace, &trips);
    let lisbon = row(&mut home.workspace, &trips);
    set_cell(
        &mut home.workspace,
        &trips,
        &lisbon,
        &trip_name,
        Cell::Text("Lisbon".into()),
    );
    let (packing, _) = table(&mut home.workspace, &trip, "Packing");
    let item = name_field(&mut home.workspace, &packing);
    let shirts = row(&mut home.workspace, &packing);
    set_cell(
        &mut home.workspace,
        &packing,
        &shirts,
        &item,
        Cell::Text("Shirts".into()),
    );
    home.workspace.retain_loaded(|_| false);

    home.edit(Mutation::SetCell {
        block: trips.clone(),
        row: lisbon.clone(),
        field: trip_name,
        value: Cell::Text("Porto".into()),
    })
    .unwrap();
    assert!(!home.workspace.is_table_loaded(&packing));
    assert_eq!(home.ids("porto", Found::Row), [row_key(&trips, &lisbon)]);
}

#[test]
fn renaming_a_row_refreshes_the_rows_that_link_to_it_and_no_others() {
    let mut home = Home::new();
    let trip = home.page("Trip to Lisbon");
    let (trips, _) = table(&mut home.workspace, &trip, "Trips");
    let trip_name = name_field(&mut home.workspace, &trips);
    let lisbon = row(&mut home.workspace, &trips);
    set_cell(
        &mut home.workspace,
        &trips,
        &lisbon,
        &trip_name,
        Cell::Text("Lisbon".into()),
    );
    let porto = row(&mut home.workspace, &trips);
    set_cell(
        &mut home.workspace,
        &trips,
        &porto,
        &trip_name,
        Cell::Text("Porto".into()),
    );
    let (expenses, _) = table(&mut home.workspace, &trip, "Expenses");
    let link = field(&mut home.workspace, &expenses, "Trip", FieldKind::Link);
    home.edit(Mutation::SetFieldLink {
        block: expenses.clone(),
        field: link.clone(),
        table: Some(trips.clone()),
    })
    .unwrap();
    let dinner = row(&mut home.workspace, &expenses);
    set_cell(
        &mut home.workspace,
        &expenses,
        &dinner,
        &link,
        Cell::Links(vec![lisbon.clone()]),
    );
    let taxi = row(&mut home.workspace, &expenses);
    set_cell(
        &mut home.workspace,
        &expenses,
        &taxi,
        &link,
        Cell::Links(vec![porto.clone()]),
    );

    home.edit(Mutation::SetCell {
        block: trips.clone(),
        row: lisbon.clone(),
        field: trip_name,
        value: Cell::Text("Lisboa".into()),
    })
    .unwrap();
    assert_same(
        home.ids("lisboa", Found::Row),
        [row_key(&trips, &lisbon), row_key(&expenses, &dinner)],
    );
    assert_same(
        home.ids("porto", Found::Row),
        [row_key(&trips, &porto), row_key(&expenses, &taxi)],
    );
    assert!(home.ids("lisbon", Found::Row).is_empty());
}

#[test]
fn restoring_a_link_field_makes_a_rename_refresh_the_rows_that_link_to_it() {
    let mut home = Home::new();
    let trip = home.page("Trip to Lisbon");
    let (places, _) = table(&mut home.workspace, &trip, "Places");
    let place_name = name_field(&mut home.workspace, &places);
    let lisbon = row(&mut home.workspace, &places);
    set_cell(
        &mut home.workspace,
        &places,
        &lisbon,
        &place_name,
        Cell::Text("Lisbon".into()),
    );
    let (trips, _) = table(&mut home.workspace, &trip, "Trips");
    let link = field(&mut home.workspace, &trips, "Place", FieldKind::Link);
    home.edit(Mutation::SetFieldLink {
        block: trips.clone(),
        field: link.clone(),
        table: Some(places.clone()),
    })
    .unwrap();
    let day = row(&mut home.workspace, &trips);
    let linked = apply(
        &mut home.workspace,
        Mutation::SetCell {
            block: trips.clone(),
            row: day.clone(),
            field: link.clone(),
            value: Cell::Links(vec![lisbon.clone()]),
        },
    )
    .unwrap()
    .action;
    home.edit(Mutation::RemoveField {
        block: trips.clone(),
        field: link,
    })
    .unwrap();
    home.workspace.restore(&owner(), &trip, &linked).unwrap();

    home.edit(Mutation::SetCell {
        block: places.clone(),
        row: lisbon.clone(),
        field: place_name,
        value: Cell::Text("Porto".into()),
    })
    .unwrap();
    assert_same(
        home.ids("porto", Found::Row),
        [row_key(&places, &lisbon), row_key(&trips, &day)],
    );
}

#[test]
fn text_moved_into_a_new_section_when_a_paragraph_turns_into_code_is_found() {
    let mut home = Home::new();
    let trip = home.page("Trip");
    let (_, view) = home.text(&trip, "Intro\nTurn me\nTrailing moved words");
    home.edit(Mutation::TurnIntoCode {
        page: trip,
        view,
        at: 6,
    })
    .unwrap();
    assert_eq!(home.ids("trailing", Found::Text).len(), 1);
}
