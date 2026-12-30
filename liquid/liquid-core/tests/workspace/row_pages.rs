use liquid_core::{
    ActionId, AgentProfileId, AreaId, BlockId, Cell, ChartKind, ChartSetup, ChartSource,
    ChartValue, Dependent, Document, EntryQuery, Error, FieldId, FieldKind, Filter, Found, Grant,
    Match, MemoryStore, Mutation, Origin, PageId, Permission, Place, Purge, Request, RowId,
    RowPlace, RowVersion, Store, Target, Template, Write,
};

use super::entries;
use crate::common::*;

struct Tickets {
    w: Workspace,
    area: AreaId,
    board: PageId,
    table: BlockId,
    name: FieldId,
    row: RowId,
}

fn tickets() -> Tickets {
    let (mut w, area, board) = private_page("Ticket board");
    let (tickets, _) = table(&mut w, &board, "Tickets");
    let name = w.database(&tickets).unwrap().unwrap().fields[0].id.clone();
    let bug = row(&mut w, &tickets);
    set_cell(
        &mut w,
        &tickets,
        &bug,
        &name,
        Cell::Text("CSV export breaks".into()),
    );
    Tickets {
        w,
        area,
        board,
        table: tickets,
        name,
        row: bug,
    }
}

fn marked(w: &mut Workspace, table: &BlockId) -> Vec<bool> {
    let rows = w.rows(table, &all()).unwrap().rows;
    rows.into_iter().map(|row| row.page).collect()
}

fn found(w: &mut Workspace, text: &str) -> usize {
    w.search(text, Found::Text, 10).unwrap().len()
}

fn chunks(w: &mut Workspace, page: &PageId) -> Vec<Vec<u8>> {
    let mut store = w.replace_store(MemoryStore::default());
    let chunks = store.chunks(&Document::Page(page.clone())).unwrap();
    w.replace_store(store);
    chunks
}

#[test]
fn a_row_page_comes_into_being_with_its_first_block() {
    let mut t = tickets();
    let page = t.w.row_page(&t.table, &t.row).unwrap();
    let before = entries(&mut t.w).len();
    assert!(texts(&mut t.w, &page).is_empty());
    assert_eq!(chunks(&mut t.w, &page), Vec::<Vec<u8>>::new());
    assert_eq!(entries(&mut t.w).len(), before);
    assert_eq!(marked(&mut t.w, &t.table), [false]);

    let mut w = Workspace::open(t.w.into_store()).unwrap();
    section(&mut w, &page, None, "Fields with commas break.");
    assert_eq!(marked(&mut w, &t.table), [true]);
    assert_eq!(found(&mut w, "commas"), 1);
    assert_eq!(w.pages(&t.area).unwrap().len(), 1);

    let mut w = Workspace::open(w.into_store()).unwrap();
    assert_eq!(w.row_page(&t.table, &t.row).unwrap(), page);
    assert_eq!(w.row_of(&page).unwrap(), Some((t.table.clone(), t.row)));
    assert_eq!(texts(&mut w, &page), [["Fields with commas break."]]);
    assert_eq!(marked(&mut w, &t.table), [true]);
}

#[test]
fn two_devices_that_begin_at_the_same_time_end_with_one_page() {
    let t = tickets();
    let store = t.w.into_store();
    let mut desk = Workspace::open(store.clone()).unwrap();
    let mut laptop = Workspace::open(store).unwrap();
    let page = desk.row_page(&t.table, &t.row).unwrap();
    assert_eq!(laptop.row_page(&t.table, &t.row).unwrap(), page);
    section(&mut desk, &page, None, "From the desk.");
    section(&mut laptop, &page, None, "From the laptop.");
    let sent = chunks(&mut laptop, &page);
    let mut store = desk.into_store();
    let writes: Vec<Write> = sent
        .into_iter()
        .map(|chunk| Write::Append {
            document: Document::Page(page.clone()),
            chunk,
        })
        .collect();
    store.migrate(&writes).unwrap();
    let mut desk = Workspace::open(store).unwrap();
    let mut both = texts(&mut desk, &page).concat();
    both.sort();
    assert_eq!(both, ["From the desk.", "From the laptop."]);
}

#[test]
fn an_emptied_row_page_counts_as_not_written_until_undo() {
    let mut t = tickets();
    let page = t.w.row_page(&t.table, &t.row).unwrap();
    let (_, view) = section(&mut t.w, &page, None, "Steps");
    t.w.undo(&owner()).unwrap().unwrap();
    assert_eq!(marked(&mut t.w, &t.table), [false]);
    t.w.redo(&owner()).unwrap().unwrap();
    assert_eq!(marked(&mut t.w, &t.table), [true]);
    let empty = Mutation::RemoveView {
        page: page.clone(),
        view,
    };
    apply(&mut t.w, empty).unwrap();
    assert_eq!(marked(&mut t.w, &t.table), [false]);
    t.w.undo(&owner()).unwrap().unwrap();
    assert_eq!(marked(&mut t.w, &t.table), [true]);
    assert_eq!(texts(&mut t.w, &page), [["Steps"]]);
}

#[test]
fn reverting_the_first_block_keeps_the_mark_of_what_came_later() {
    let mut t = tickets();
    let page = t.w.row_page(&t.table, &t.row).unwrap();
    let (_, first) = section(&mut t.w, &page, None, "First");
    let begun = entries(&mut t.w)[0].actions.clone();
    let code = Mutation::AddCalculationBlock {
        id: None,
        page: page.clone(),
        after: Some(first),
    };
    apply(&mut t.w, code).unwrap();
    t.w.revert(&owner(), &begun).unwrap();
    assert_eq!(texts(&mut t.w, &page), [["Calculation"]]);
    assert_eq!(marked(&mut t.w, &t.table), [true]);
}

#[test]
fn deleting_a_row_takes_its_page_and_undo_brings_both_back() {
    let mut t = tickets();
    let page = t.w.row_page(&t.table, &t.row).unwrap();
    section(&mut t.w, &page, None, "Fields with commas break.");
    let (shown, view) = table_view(&mut t.w, &page, &t.table);
    assert_eq!(shown, t.table);
    let remove = Mutation::RemoveRow {
        block: t.table.clone(),
        row: t.row.clone(),
    };
    apply(&mut t.w, remove).unwrap();
    assert_eq!(found(&mut t.w, "commas"), 0);
    let views = t.w.table_views(&t.table).unwrap();
    assert!(views.iter().all(|(_, shown)| *shown != view));
    let gone = Mutation::AddSection {
        id: None,
        page: page.clone(),
        after: None,
        text: "late".into(),
    };
    assert_eq!(apply(&mut t.w, gone.clone()), Err(Error::NotFound));
    assert_eq!(t.w.row_page(&t.table, &t.row), Err(Error::NotFound));

    t.w.undo(&owner()).unwrap().unwrap();
    assert_eq!(found(&mut t.w, "commas"), 1);
    assert_eq!(marked(&mut t.w, &t.table), [true]);
    apply(&mut t.w, gone).unwrap();

    let delete = Mutation::DeleteTable {
        block: t.table.clone(),
    };
    apply(&mut t.w, delete).unwrap();
    assert_eq!(found(&mut t.w, "commas"), 0);
    t.w.undo(&owner()).unwrap().unwrap();
    assert_eq!(found(&mut t.w, "commas"), 1);
    assert_eq!(marked(&mut t.w, &t.table), [true]);
    let mut store = t.w.into_store();
    let indexed = store.indexed_of(Found::Text).unwrap().len();
    store.index(&[], Some(0)).unwrap();
    let mut w = Workspace::open(store).unwrap();
    assert_eq!(found(&mut w, "commas"), 1);
    assert_eq!(
        w.into_store().indexed_of(Found::Text).unwrap().len(),
        indexed
    );
}

#[test]
fn a_row_page_cannot_be_treated_as_a_page_of_the_explorer() {
    let mut t = tickets();
    let page = t.w.row_page(&t.table, &t.row).unwrap();
    section(&mut t.w, &page, None, "Steps");
    let board = t.board.clone();
    for mutation in [
        Mutation::RenamePage {
            page: page.clone(),
            title: "Other".into(),
        },
        Mutation::SetPageIcon {
            page: page.clone(),
            icon: "bug".into(),
        },
        Mutation::MovePage {
            page: page.clone(),
            parent: None,
            place: liquid_core::Place::Last,
        },
        Mutation::MovePage {
            page: board,
            parent: Some(page.clone()),
            place: liquid_core::Place::Last,
        },
        Mutation::DeletePage { page: page.clone() },
        Mutation::DuplicatePage {
            id: None,
            page: page.clone(),
            template: false,
        },
        Mutation::ProtectPage {
            page: page.clone(),
            roles: Vec::new(),
        },
        Mutation::UnprotectPage { page: page.clone() },
    ] {
        let refused = apply(&mut t.w, mutation);
        assert!(
            matches!(&refused, Err(Error::Refused(text)) if text.contains("belongs to a row")),
            "{refused:?}"
        );
    }
}

#[test]
fn an_id_an_ordinary_page_holds_is_never_a_row_page() {
    let mut t = tickets();
    let page = t.w.row_page(&t.table, &t.row).unwrap();
    let take = Mutation::CreatePage {
        table: None,
        id: Some(page),
        area: t.area.clone(),
        parent: None,
        title: "Mine".into(),
    };
    assert!(matches!(
        apply(&mut t.w, take.clone()),
        Err(Error::Refused(_))
    ));
    let mut w = Workspace::open(t.w.into_store()).unwrap();
    apply(&mut w, take).unwrap();
    assert!(matches!(
        w.row_page(&t.table, &t.row),
        Err(Error::Refused(_))
    ));
}

fn table_view(w: &mut Workspace, page: &PageId, table: &BlockId) -> (BlockId, liquid_core::ViewId) {
    block(
        w,
        Mutation::AddTableView {
            page: page.clone(),
            after: None,
            table: table.clone(),
            title: String::new(),
            tabs: Vec::new(),
        },
    )
}

#[test]
fn a_linked_row_says_that_it_has_a_page() {
    let mut t = tickets();
    let epics = table_in_area(&mut t.w, &t.area, "Epics");
    let epic = row(&mut t.w, &epics);
    let link = field(&mut t.w, &t.table, "Epic", FieldKind::Link);
    set_field_link(&mut t.w, &t.table, &link, &epics);
    let linked = Cell::Links(vec![epic.clone()]);
    set_cell(&mut t.w, &t.table, &t.row, &link, linked);
    let shown = |w: &mut Workspace| {
        let links = &w.rows(&t.table, &all()).unwrap().rows[0].links;
        (links[0].1[0].id.clone(), links[0].1[0].page)
    };
    assert_eq!(shown(&mut t.w), (epic.clone(), false));
    let page = t.w.row_page(&epics, &epic).unwrap();
    section(&mut t.w, &page, None, "Goal");
    assert_eq!(shown(&mut t.w), (epic, true));
    let _ = &t.name;
}

fn titles(w: &mut Workspace, page: &PageId) -> Vec<String> {
    let query = EntryQuery {
        page: Some(page.clone()),
        actor: None,
        origin: None,
        before: None,
        block: None,
        agents: false,
        to_review: false,
        limit: 50,
    };
    let entries = w.entries(&query).unwrap().entries;
    entries.into_iter().map(|entry| entry.title).collect()
}

#[test]
fn the_history_of_a_row_page_lists_the_row_and_its_text() {
    let mut t = tickets();
    let other = row(&mut t.w, &t.table);
    set_cell(
        &mut t.w,
        &t.table,
        &other,
        &t.name,
        Cell::Text("Other".into()),
    );
    let page = t.w.row_page(&t.table, &t.row).unwrap();
    assert_eq!(
        titles(&mut t.w, &page),
        ["Changed a cell of “Tickets”", "Added a row to “Tickets”"]
    );
    let (text, _) = section(&mut t.w, &page, None, "Steps");
    let then = entries(&mut t.w)[0].actions[0].clone();
    assert_eq!(
        titles(&mut t.w, &page)[0],
        "Edited text on “CSV export breaks”"
    );
    apply(&mut t.w, splice(&page, &text, 5, 0, " to see it")).unwrap();
    let words = Cell::Text("Commas break the export".into());
    set_cell(&mut t.w, &t.table, &t.row, &t.name, words);
    let both = t.w.row_version(&page, &then).unwrap();
    assert!(both.text && both.fields);
    assert!(!t.w.versions(&page).unwrap().is_empty());
    let mut old = t.w.preview(&page, &then).unwrap();
    assert_eq!(texts_of(&mut old, &page), ["Steps"]);
    let cells = old.rows(&t.table, &all()).unwrap().rows[0].cells.clone();
    assert_eq!(cells[0].1, Cell::Text("CSV export breaks".into()));

    t.w.restore(&owner(), &page, &then).unwrap();
    assert_eq!(texts(&mut t.w, &page), [["Steps"]]);
    let left = t.w.row_version(&page, &then).unwrap();
    assert!(!left.text && left.fields);
    let name = |w: &mut Workspace| w.rows(&t.table, &all()).unwrap().rows[0].cells[0].1.clone();
    assert_eq!(name(&mut t.w), Cell::Text("Commas break the export".into()));
    t.w.restore_fields(&owner(), &page, &then).unwrap();
    assert_eq!(name(&mut t.w), Cell::Text("CSV export breaks".into()));
    assert_eq!(texts(&mut t.w, &page), [["Steps"]]);
    assert_eq!(
        t.w.restore_fields(&owner(), &page, &then),
        Err(Error::NoChange)
    );
}

#[test]
fn an_earlier_version_still_shows_the_rows_its_tables_link_to() {
    let mut t = tickets();
    let epics = table_in_area(&mut t.w, &t.area.clone(), "Epics");
    let title = t.w.database(&epics).unwrap().unwrap().fields[0].id.clone();
    let exports = row(&mut t.w, &epics);
    let named = Cell::Text("Reliable exports".into());
    set_cell(&mut t.w, &epics, &exports, &title, named);
    let epic = field(&mut t.w, &t.table, "Epic", FieldKind::Link);
    set_field_link(&mut t.w, &t.table, &epic, &epics);
    let link = Cell::Links(vec![exports.clone()]);
    set_cell(&mut t.w, &t.table, &t.row, &epic, link);
    let then = entries(&mut t.w)[0].actions[0].clone();
    let renamed = Cell::Text("Exports".into());
    set_cell(&mut t.w, &epics, &exports, &title, renamed);
    let page = t.w.row_page(&t.table, &t.row).unwrap();
    for page in [page, t.board] {
        let mut old = t.w.preview(&page, &then).unwrap();
        let rows = old.rows(&t.table, &all()).unwrap().rows;
        let (field, linked) = &rows[0].links[0];
        let earlier = (&linked[0].id, linked[0].name.as_str());
        assert_eq!((field, earlier), (&epic, (&exports, "Reliable exports")));
    }
}

fn texts_of(w: &mut Workspace, page: &PageId) -> Vec<String> {
    texts(w, page).concat()
}

#[test]
fn restoring_a_row_page_from_before_its_first_block_empties_it() {
    let mut t = tickets();
    let before = entries(&mut t.w)[0].actions[0].clone();
    let page = t.w.row_page(&t.table, &t.row).unwrap();
    section(&mut t.w, &page, None, "Steps");
    let differs = t.w.row_version(&page, &before).unwrap();
    assert!(differs.text && !differs.fields);
    let mut old = t.w.preview(&page, &before).unwrap();
    assert!(texts(&mut old, &page).is_empty());
    t.w.restore(&owner(), &page, &before).unwrap();
    assert!(texts(&mut t.w, &page).is_empty());
    assert_eq!(marked(&mut t.w, &t.table), [false]);
}

#[test]
fn a_restored_table_brings_its_rows_back_with_their_pages() {
    let mut t = tickets();
    let page = t.w.row_page(&t.table, &t.row).unwrap();
    let added = entries(&mut t.w)
        .into_iter()
        .find(|entry| entry.title.starts_with("Added a row"))
        .unwrap();
    section(&mut t.w, &page, None, "Fields with commas break.");
    let then = entries(&mut t.w)[0].actions[0].clone();
    t.w.revert(&owner(), &added.actions).unwrap();
    assert_eq!(found(&mut t.w, "commas"), 0);
    assert_eq!(t.w.row_page(&t.table, &t.row), Err(Error::NotFound));
    t.w.restore(&owner(), &t.board, &then).unwrap();
    assert_eq!(marked(&mut t.w, &t.table), [true]);
    assert_eq!(found(&mut t.w, "commas"), 1);
    assert_eq!(texts(&mut t.w, &page), [["Fields with commas break."]]);
}

fn attached(w: &mut Workspace, page: &PageId, bytes: &[u8]) -> liquid_core::AttachmentId {
    let mut upload = w.begin_upload(&owner(), bytes.len() as u64).unwrap();
    w.upload(&mut upload, bytes).unwrap();
    let attachment = w.finish_upload(upload).unwrap().id;
    let media = Mutation::AddMediaBlock {
        id: None,
        page: page.clone(),
        after: None,
        name: "Screen.png".into(),
        media_type: "image/png".into(),
        attachment: attachment.clone(),
    };
    apply(w, media).unwrap();
    attachment
}

fn kept(w: &mut Workspace, page: &PageId, attachment: &liquid_core::AttachmentId) -> (bool, bool) {
    let written = !chunks(w, page).is_empty();
    (written, w.attachment_size(attachment).unwrap().is_some())
}

#[test]
fn deleting_a_table_or_its_versions_for_good_takes_the_pages_of_the_rows_that_are_gone() {
    let mut t = tickets();
    let other = row(&mut t.w, &t.table);
    let stays = t.w.row_page(&t.table, &t.row).unwrap();
    let goes = t.w.row_page(&t.table, &other).unwrap();
    section(&mut t.w, &goes, None, "hunter2");
    let stays_file = attached(&mut t.w, &stays, b"kept");
    let goes_file = attached(&mut t.w, &goes, b"gone");
    let remove = Mutation::RemoveRow {
        block: t.table.clone(),
        row: other,
    };
    apply(&mut t.w, remove).unwrap();
    let mut w = Workspace::open(t.w.into_store()).unwrap();
    w.purge(&owner(), &Purge::Page(t.board.clone())).unwrap();
    assert_eq!(kept(&mut w, &goes, &goes_file), (true, true));
    let then = latest(&mut w);
    w.purge(&owner(), &Purge::Table(t.table.clone())).unwrap();
    assert!(!w.row_version(&stays, &then).unwrap().fields);
    assert_eq!(kept(&mut w, &goes, &goes_file), (false, false));
    assert_eq!(kept(&mut w, &stays, &stays_file), (true, true));
    let listed = format!("{:?}", w.history(None, 100).unwrap());
    assert!(!listed.contains("hunter2"));

    let delete = Mutation::DeleteTable {
        block: t.table.clone(),
    };
    apply(&mut w, delete).unwrap();
    w.purge(&owner(), &Purge::Table(t.table.clone())).unwrap();
    assert_eq!(kept(&mut w, &stays, &stays_file), (false, false));

    let after = page(&mut w, &t.area, "After");
    let named = table(&mut w, &after, "Later").0;
    let mut w = Workspace::open(w.into_store()).unwrap();
    assert_eq!(w.database(&named).unwrap().unwrap().name, "Later");
}

#[test]
fn deleting_the_versions_of_a_row_page_keeps_what_it_shows() {
    let mut t = tickets();
    let page = t.w.row_page(&t.table, &t.row).unwrap();
    let nothing = t.w.purge(&owner(), &Purge::Page(page.clone()));
    assert_eq!(nothing.unwrap_err(), Error::NoChange);
    let (_, view) = section(&mut t.w, &page, None, "hunter2");
    section(&mut t.w, &page, None, "Steps");
    let remove = Mutation::RemoveView {
        page: page.clone(),
        view,
    };
    apply(&mut t.w, remove).unwrap();
    t.w.purge(&owner(), &Purge::Page(page.clone())).unwrap();
    let mut w = Workspace::open(t.w.into_store()).unwrap();
    assert_eq!(w.row_of(&page).unwrap(), Some((t.table.clone(), t.row)));
    assert_eq!(texts(&mut w, &page), [["Steps"]]);
    assert_eq!(marked(&mut w, &t.table), [true]);
    let listed = format!("{:?}", w.history(None, 100).unwrap());
    assert!(!listed.contains("hunter2"));
}

#[test]
fn a_row_page_whose_versions_were_deleted_is_not_taken_as_empty_before_that() {
    let mut t = tickets();
    let page = t.w.row_page(&t.table, &t.row).unwrap();
    section(&mut t.w, &page, None, "Steps");
    set_cell(&mut t.w, &t.table, &t.row, &t.name, text_cell("Renamed"));
    let then = latest(&mut t.w);
    t.w.purge(&owner(), &Purge::Page(page.clone())).unwrap();
    set_cell(&mut t.w, &t.table, &t.row, &t.name, text_cell("Again"));
    let _ = t.w.restore(&owner(), &page, &then);
    assert_eq!(texts(&mut t.w, &page), [["Steps"]]);
    let fields = RowVersion {
        text: false,
        fields: true,
    };
    assert_eq!(t.w.row_version(&page, &then).unwrap(), fields);
    let shown = t.w.preview(&page, &then).map(drop);
    assert_eq!(shown.unwrap_err(), Error::Purged);
}

#[test]
fn a_duplicated_table_has_copies_of_the_pages() {
    let mut t = tickets();
    row(&mut t.w, &t.table);
    let page = t.w.row_page(&t.table, &t.row).unwrap();
    section(&mut t.w, &page, None, "Steps");
    let copy = Mutation::DuplicateTable {
        page: t.board.clone(),
        after: None,
        table: t.table.clone(),
        name: "Tickets copy".into(),
        tabs: Vec::new(),
        id: None,
    };
    let (copy, _) = block(&mut t.w, copy);
    assert_eq!(marked(&mut t.w, &copy), [true, false]);
    let copied = t.w.row_page(&copy, &t.row).unwrap();
    assert_ne!(copied, page);
    assert_eq!(texts(&mut t.w, &copied), [["Steps"]]);
    section(&mut t.w, &copied, None, "Only in the copy");
    let mut w = Workspace::open(t.w.into_store()).unwrap();
    assert_eq!(texts(&mut w, &page), [["Steps"]]);
    assert_eq!(texts(&mut w, &copied).len(), 2);
}

#[test]
fn a_row_page_saved_as_a_template_takes_the_name_of_the_row() {
    let mut t = tickets();
    let page = t.w.row_page(&t.table, &t.row).unwrap();
    section(&mut t.w, &page, None, "Steps");
    let template = Mutation::DuplicatePage {
        id: None,
        page,
        template: true,
    };
    apply(&mut t.w, template).unwrap();
    let made =
        t.w.pages(&t.area)
            .unwrap()
            .into_iter()
            .find(|page| page.template)
            .unwrap();
    assert_eq!(made.title, "CSV export breaks");
    assert_eq!(texts(&mut t.w, &made.id), [["Steps"]]);
}

#[test]
fn exporting_writes_one_file_per_written_row_page() {
    let mut t = tickets();
    let severity = field(&mut t.w, &t.table, "Severity", FieldKind::Text);
    set_cell(
        &mut t.w,
        &t.table,
        &t.row,
        &severity,
        Cell::Text("High".into()),
    );
    row(&mut t.w, &t.table);
    let page = t.w.row_page(&t.table, &t.row).unwrap();
    section(&mut t.w, &page, None, "Fields with commas break.");
    let paths = |export: liquid_core::Export| -> Vec<String> {
        export.files.into_iter().map(|file| file.path).collect()
    };
    let alone = t.w.export_markdown(&t.board, false).unwrap();
    assert_eq!(paths(alone), ["Ticket board.md"]);
    let all = t.w.export_markdown(&t.board, true).unwrap();
    assert_eq!(
        all.files[1].text,
        "# CSV export breaks\n\n| Severity |\n| --- |\n| High |\n\nFields with commas break.\n"
    );
    assert_eq!(
        paths(all),
        [
            "Ticket board.md",
            "Ticket board/Tickets/CSV export breaks.md"
        ]
    );
    let own = t.w.export_markdown(&page, false).unwrap();
    assert_eq!(paths(own), ["CSV export breaks.md"]);
}

#[test]
fn a_view_on_a_row_page_shows_the_rows_that_link_to_this_row() {
    let mut t = tickets();
    let epics = table_in_area(&mut t.w, &t.area, "Epics");
    let link = field(&mut t.w, &t.table, "Epic", FieldKind::Link);
    set_field_link(&mut t.w, &t.table, &link, &epics);
    let [billing, export] = [(); 2].map(|()| row(&mut t.w, &epics));
    let both = Cell::Links(vec![billing.clone(), export.clone()]);
    set_cell(&mut t.w, &t.table, &t.row, &link, both);
    let other = row(&mut t.w, &t.table);
    let one = Cell::Links(vec![billing.clone()]);
    set_cell(&mut t.w, &t.table, &other, &link, one);

    let page = t.w.row_page(&epics, &export).unwrap();
    let (_, view) = table_view(&mut t.w, &page, &t.table);
    let tab = t.w.view(&page, &view).unwrap().unwrap().tabs[0].id.clone();
    let this_row = Filter {
        field: link,
        matches: Match::ThisRow,
    };
    let filter = Mutation::SetTab {
        page: page.clone(),
        view,
        tab,
        change: tab_change(|it| it.filters = Some(vec![this_row.clone()])),
    };
    apply(&mut t.w, filter).unwrap();
    let query = liquid_core::RowQuery {
        filters: vec![this_row],
        ..all()
    };
    let mut shown = |page: Option<&PageId>| -> Vec<RowId> {
        let query = t.w.on_page(page, &t.table, query.clone()).unwrap();
        let rows = t.w.rows(&t.table, &query).unwrap().rows;
        rows.into_iter().map(|row| row.id).collect()
    };
    assert_eq!(shown(Some(&page)), [t.row.clone()]);
    assert!(shown(None).is_empty());
    assert!(shown(Some(&t.board)).is_empty());
    let first = t.w.row_page(&epics, &billing).unwrap();
    let query = t.w.on_page(Some(&first), &t.table, query).unwrap();
    assert_eq!(t.w.rows(&t.table, &query).unwrap().rows.len(), 2);
}

#[test]
fn a_chart_on_a_row_page_depends_on_the_table_it_reads() {
    let mut t = tickets();
    let costs = table_in_area(&mut t.w, &t.area, "Costs");
    let page = t.w.row_page(&t.table, &t.row).unwrap();
    let add = Mutation::AddChartBlock {
        id: None,
        page: page.clone(),
        after: None,
    };
    let (chart, _) = block(&mut t.w, add);
    for table in [&costs, &t.table] {
        let set = Mutation::SetChart {
            page: page.clone(),
            block: chart.clone(),
            setup: ChartSetup {
                kind: ChartKind::Bar,
                source: Some(ChartSource::Table(table.clone())),
                value: ChartValue::Count,
                ..Default::default()
            },
        };
        apply(&mut t.w, set).unwrap();
        let expected = usize::from(*table == costs);
        assert_eq!(t.w.table_dependents(table).unwrap().len(), expected);
    }
}

#[test]
fn a_row_tells_where_its_page_is_and_what_else_reads_it() {
    let mut t = tickets();
    let page = t.w.row_page(&t.table, &t.row).unwrap();
    let place = |written| RowPlace {
        page: page.clone(),
        area: t.area.clone(),
        table: t.table.clone(),
        row: t.row.clone(),
        title: "CSV export breaks".into(),
        written,
        moved_to: None,
    };
    assert_eq!(t.w.row_place(&page).unwrap(), Some(place(false)));
    assert_eq!(t.w.row_place(&t.board).unwrap(), None);
    assert_eq!(t.w.page_excerpt(&page).unwrap(), None);
    section(&mut t.w, &page, None, "Fields with commas break.\nMore");
    assert_eq!(t.w.row_place(&page).unwrap(), Some(place(true)));
    let excerpt = t.w.page_excerpt(&page).unwrap();
    assert_eq!(excerpt.as_deref(), Some("Fields with commas break."));
    let one = t.w.one_row(&t.table, &t.row).unwrap();
    assert_eq!((one.count, one.rows[0].page), (1, true));
    assert_eq!(one.rows, t.w.rows(&t.table, &all()).unwrap().rows);

    let add = Mutation::AddChartBlock {
        id: None,
        page: page.clone(),
        after: None,
    };
    let (chart, _) = block(&mut t.w, add);
    let (sums, view) = block(
        &mut t.w,
        Mutation::AddCalculationBlock {
            id: None,
            page: t.board.clone(),
            after: None,
        },
    );
    let title = Mutation::RenameView {
        page: t.board.clone(),
        view,
        title: "Sums".into(),
    };
    apply(&mut t.w, title).unwrap();
    assert!(t.w.row_dependents(&t.table, &t.row).unwrap().is_empty());
    let line = Mutation::AddLine {
        page: t.board.clone(),
        block: sums,
        after: None,
        line: liquid_core::LineSetup {
            label: "Total".into(),
            formula: format!("SUM({{{page}.{chart}}})"),
            style: liquid_core::LineStyle::Plain,
        },
    };
    apply(&mut t.w, line).unwrap();
    assert_eq!(
        t.w.row_dependents(&t.table, &t.row).unwrap(),
        [Dependent::Calculation("Sums".into())]
    );
    let other = row(&mut t.w, &t.table);
    let both = [&other, &t.row, &t.row].map(|row| liquid_core::RangeRow {
        table: 0,
        row: row.clone(),
    });
    let range = |rows: &[liquid_core::RangeRow]| liquid_core::CellRange {
        tables: vec![liquid_core::RangeTable {
            table: t.table.clone(),
            fields: vec![None],
        }],
        rows: rows.to_vec(),
    };
    let sums = [Dependent::Calculation("Sums".into())];
    assert_eq!(t.w.rows_dependents(&range(&both)).unwrap(), sums);
    assert!(t.w.rows_dependents(&range(&both[..1])).unwrap().is_empty());
    let remove = Mutation::RemoveRow {
        block: t.table.clone(),
        row: t.row.clone(),
    };
    apply(&mut t.w, remove).unwrap();
    assert_eq!(t.w.row_place(&page).unwrap(), None);
}

fn names(w: &mut Workspace, table: &BlockId) -> Vec<Cell> {
    let rows = w.rows(table, &all()).unwrap().rows;
    rows.into_iter().map(|row| row.cells[0].1.clone()).collect()
}

fn text_cell(text: &str) -> Cell {
    Cell::Text(text.into())
}

fn latest(w: &mut Workspace) -> ActionId {
    w.history(None, 1).unwrap()[0].id.clone()
}

#[test]
fn restoring_the_text_of_a_row_page_leaves_every_table_it_shows_alone() {
    let mut t = tickets();
    let other = row(&mut t.w, &t.table);
    set_cell(&mut t.w, &t.table, &other, &t.name, text_cell("Other"));
    let tasks = table_in_area(&mut t.w, &t.area, "Tasks");
    let title = t.w.database(&tasks).unwrap().unwrap().fields[0].id.clone();
    let task = row(&mut t.w, &tasks);
    let page = t.w.row_page(&t.table, &t.row).unwrap();
    for shown in [&t.table, &tasks] {
        table_view(&mut t.w, &page, shown);
    }
    let (text, _) = section(&mut t.w, &page, None, "Steps");
    let then = latest(&mut t.w);
    apply(&mut t.w, splice(&page, &text, 5, 0, " to see it")).unwrap();
    set_cell(&mut t.w, &t.table, &t.row, &t.name, text_cell("Renamed"));
    set_cell(&mut t.w, &t.table, &other, &t.name, text_cell("Also"));
    set_cell(&mut t.w, &tasks, &task, &title, text_cell("Call"));
    t.w.restore(&owner(), &page, &then).unwrap();
    let left = t.w.row_version(&page, &then).unwrap();
    let differ = RowVersion {
        text: false,
        fields: true,
    };
    assert_eq!(left, differ);
    let both = [text_cell("Renamed"), text_cell("Also")];
    assert_eq!(names(&mut t.w, &t.table), both);
    assert_eq!(names(&mut t.w, &tasks), [text_cell("Call")]);
}

#[test]
fn a_version_from_before_a_page_or_its_row_existed_restores_nothing() {
    let mut t = tickets();
    let before = latest(&mut t.w);
    let added = row(&mut t.w, &t.table);
    set_cell(&mut t.w, &t.table, &added, &t.name, text_cell("Late"));
    let own = t.w.row_page(&t.table, &added).unwrap();
    section(&mut t.w, &own, None, "Steps");
    let ordinary = page(&mut t.w, &t.area, "Later");
    table_view(&mut t.w, &ordinary, &t.table);
    let now = latest(&mut t.w);
    let nothing = RowVersion {
        text: false,
        fields: false,
    };
    assert_eq!(t.w.row_version(&own, &before).unwrap(), nothing);
    let refused = [
        t.w.restore_fields(&owner(), &own, &before),
        t.w.restore(&owner(), &own, &before),
        t.w.restore(&owner(), &ordinary, &before),
    ];
    for refused in refused {
        assert_eq!(refused, Err(Error::NotFound));
    }
    assert_eq!(latest(&mut t.w), now);
    let kept = [text_cell("CSV export breaks"), text_cell("Late")];
    assert_eq!(names(&mut t.w, &t.table), kept);
    assert_eq!(texts(&mut t.w, &own), [["Steps"]]);
}

#[test]
fn a_link_to_a_deleted_row_does_not_keep_the_other_fields_from_coming_back() {
    let mut t = tickets();
    let epics = table_in_area(&mut t.w, &t.area, "Epics");
    let link = field(&mut t.w, &t.table, "Epic", FieldKind::Link);
    set_field_link(&mut t.w, &t.table, &link, &epics);
    let [billing, export] = [(); 2].map(|()| row(&mut t.w, &epics));
    let to_row = |row: &RowId| Cell::Links(vec![row.clone()]);
    set_cell(&mut t.w, &t.table, &t.row, &link, to_row(&billing));
    let then = latest(&mut t.w);
    set_cell(&mut t.w, &t.table, &t.row, &t.name, text_cell("Renamed"));
    set_cell(&mut t.w, &t.table, &t.row, &link, to_row(&export));
    let remove = Mutation::RemoveRow {
        block: epics,
        row: billing,
    };
    apply(&mut t.w, remove).unwrap();
    let page = t.w.row_page(&t.table, &t.row).unwrap();
    t.w.restore_fields(&owner(), &page, &then).unwrap();
    let cells = t.w.rows(&t.table, &all()).unwrap().rows.remove(0).cells;
    let value = |field: &FieldId| cells.iter().find(|(id, _)| id == field).unwrap().1.clone();
    assert_eq!(value(&t.name), text_cell("CSV export breaks"));
    assert_eq!(value(&link), to_row(&export));
    assert!(!t.w.row_version(&page, &then).unwrap().fields);
}

#[test]
fn review_marks_of_a_row_page_are_about_its_own_row() {
    let mut t = tickets();
    let [other, gone] = [(); 2].map(|()| row(&mut t.w, &t.table));
    let on_area = Grant {
        target: Target::Area(t.area.clone()),
        allows: EDIT,
    };
    let role = role(&mut t.w, vec![on_area], Vec::new());
    allow_role(&mut t.w, role);
    let profile = AgentProfileId::new("scribe");
    let scribe =
        t.w.agent_actor("desk", "t", Some(&profile), &mut vec![])
            .unwrap();
    let page = t.w.row_page(&t.table, &t.row).unwrap();
    let set = |row: &RowId| Mutation::SetCell {
        block: t.table.clone(),
        row: row.clone(),
        field: t.name.clone(),
        value: text_cell("By the agent"),
    };
    let changes = [
        set(&t.row),
        set(&other),
        Mutation::AddRow {
            block: t.table.clone(),
            place: Place::Last,
            cells: Vec::new(),
        },
        Mutation::RemoveRow {
            block: t.table.clone(),
            row: gone,
        },
    ];
    for mutation in changes {
        let request = Request {
            actor: scribe.clone(),
            origin: Origin::Cli,
            mutation,
        };
        t.w.apply(request).unwrap();
    }
    let marks = t.w.review_marks(&page).unwrap();
    let rows: Vec<&RowId> = marks.cells.iter().map(|(_, row, _, _)| row).collect();
    assert_eq!(rows, [&t.row]);
    assert!(marks.rows.is_empty() && marks.removed.is_empty());
    table_view(&mut t.w, &page, &t.table);
    let marks = t.w.review_marks(&page).unwrap();
    let counts = (marks.cells.len(), marks.rows.len(), marks.removed.len());
    assert_eq!(counts, (2, 1, 1));
}

#[test]
fn exported_files_and_folders_never_share_a_name_and_links_name_their_page() {
    let mut t = tickets();
    let table = Mutation::RenameDatabase {
        block: t.table.clone(),
        name: "Tasks.md".into(),
    };
    apply(&mut t.w, table).unwrap();
    let under = Mutation::CreatePage {
        table: None,
        id: None,
        area: t.area.clone(),
        parent: Some(t.board.clone()),
        title: "Tasks".into(),
    };
    created(&mut t.w, under);
    let second = row(&mut t.w, &t.table);
    set_cell(&mut t.w, &t.table, &second, &t.name, text_cell("Login"));
    let page = t.w.row_page(&t.table, &t.row).unwrap();
    let login = t.w.row_page(&t.table, &second).unwrap();
    section(&mut t.w, &login, None, "Steps");
    let (_, view) = section(&mut t.w, &page, None, "");
    let paste = Mutation::PasteMarkdown {
        page: page.clone(),
        view,
        at: 1,
        delete: 0,
        text: format!("see [it](liquid://page/{login})"),
    };
    apply(&mut t.w, paste).unwrap();
    let all = t.w.export_markdown(&t.board, true).unwrap();
    let paths: Vec<&str> = all.files.iter().map(|file| file.path.as_str()).collect();
    let expected = [
        "Ticket board.md",
        "Ticket board/Tasks.md",
        "Ticket board/Tasks.md 2/CSV export breaks.md",
        "Ticket board/Tasks.md 2/Login.md",
    ];
    assert_eq!(paths, expected);
    let linked = "# CSV export breaks\n\nsee [it](Login.md)\n";
    assert_eq!(all.files[2].text, linked);
    let alone = t.w.export_markdown(&page, false).unwrap();
    assert_eq!(alone.files[0].text, linked);
}

#[test]
fn reading_across_tables_leaves_nothing_loaded() {
    let mut t = tickets();
    let page = t.w.row_page(&t.table, &t.row).unwrap();
    section(&mut t.w, &page, None, "Steps");
    let costs = table_in_area(&mut t.w, &t.area, "Costs");
    let scribe = scribe(&mut t.w, Template::CanManage);
    let mut w = Workspace::open(t.w.into_store()).unwrap();
    let nothing = |w: &Workspace| {
        [&page, &t.board].iter().all(|page| !w.is_loaded(page)) && !w.is_table_loaded(&t.table)
    };
    w.table_dependents(&costs).unwrap();
    assert!(nothing(&w));
    w.export_markdown(&t.board, true).unwrap();
    assert!(nothing(&w));
    w.cli(
        scribe,
        "table read",
        serde_json::json!({"table": "Tickets"}),
    )
    .unwrap();
    assert!(nothing(&w));
    assert!(
        w.row_of(&PageId::parse(&"0".repeat(32)).unwrap())
            .unwrap()
            .is_none()
    );
    assert!(nothing(&w));
    w.rows(&t.table, &all()).unwrap();
    w.table_dependents(&costs).unwrap();
    assert!(w.is_table_loaded(&t.table));
}

#[test]
fn the_versions_of_a_row_page_that_shows_its_own_table_begin_with_the_row() {
    let (mut w, area, _) = private_page("Ticket board");
    let table = table_in_area(&mut w, &area, "Tickets");
    let scribe = scribe(&mut w, Template::CanEdit);
    let add = Mutation::AddRow {
        block: table.clone(),
        place: Place::Last,
        cells: Vec::new(),
    };
    let added = w.apply(Request {
        actor: scribe,
        origin: Origin::Cli,
        mutation: add,
    });
    let added = added.unwrap();
    let Some(liquid_core::Created::Row(bug)) = added.created else {
        panic!("a row")
    };
    let page = w.row_page(&table, &bug).unwrap();
    table_view(&mut w, &page, &table);
    let versions = w.versions(&page).unwrap();
    assert_eq!(versions.last().unwrap().after, added.action);
}

#[test]
fn a_row_that_a_version_brings_back_is_found_again_through_what_its_page_shows() {
    let mut t = tickets();
    let page = t.w.row_page(&t.table, &t.row).unwrap();
    let plans = table_in_area(&mut t.w, &t.area, "Plans");
    table_view(&mut t.w, &page, &plans);
    let then = latest(&mut t.w);
    let remove = Mutation::RemoveRow {
        block: t.table.clone(),
        row: t.row.clone(),
    };
    apply(&mut t.w, remove).unwrap();
    assert!(t.w.table_views(&plans).unwrap().is_empty());
    t.w.restore(&owner(), &t.board, &then).unwrap();
    let views = t.w.table_views(&plans).unwrap();
    assert_eq!(views.len(), 1);
    assert_eq!(views[0].0, page);
}

#[test]
fn a_row_page_offers_no_version_from_while_its_row_was_deleted() {
    let mut t = tickets();
    let page = t.w.row_page(&t.table, &t.row).unwrap();
    let scribe = scribe(&mut t.w, Template::CanEdit);
    let by_scribe = |mutation| Request {
        actor: scribe.clone(),
        origin: Origin::Cli,
        mutation,
    };
    let rename = Mutation::SetCells {
        block: t.table.clone(),
        row: t.row.clone(),
        cells: vec![(t.name.clone(), Cell::Text("CSV export fails".into()))],
    };
    let before = t.w.apply(by_scribe(rename)).unwrap().action;
    let remove = Mutation::RemoveRow {
        block: t.table.clone(),
        row: t.row.clone(),
    };
    t.w.apply(by_scribe(remove)).unwrap();
    let asked = t.w.proposals().unwrap().remove(0).id;
    let approved = t.w.approve(&owner(), &Permission::Owner, &asked);
    let removed = approved.unwrap().action;
    let back =
        t.w.revert(&owner(), std::slice::from_ref(&removed))
            .unwrap()
            .action;
    let offered = |w: &mut Workspace| -> Vec<ActionId> {
        let versions = w.versions(&page).unwrap();
        versions.into_iter().map(|version| version.after).collect()
    };
    assert_eq!(offered(&mut t.w)[..2], [back, before.clone()]);
    table_view(&mut t.w, &page, &t.table);
    let shown = latest(&mut t.w);
    let versions = offered(&mut t.w);
    assert!(!versions.contains(&removed), "{versions:?}");
    assert_eq!(versions[..2], [shown, before]);
}

#[test]
fn a_row_page_written_before_its_row_was_deleted_offers_no_version_from_then() {
    let mut t = tickets();
    let page = t.w.row_page(&t.table, &t.row).unwrap();
    table_view(&mut t.w, &page, &t.table);
    let scribe = scribe(&mut t.w, Template::CanEdit);
    let remove = Mutation::RemoveRow {
        block: t.table.clone(),
        row: t.row.clone(),
    };
    let removed = Request {
        actor: scribe,
        origin: Origin::Cli,
        mutation: remove,
    };
    t.w.apply(removed).unwrap();
    let asked = t.w.proposals().unwrap().remove(0).id;
    let approved = t.w.approve(&owner(), &Permission::Owner, &asked);
    let removed = approved.unwrap().action;
    let back = t.w.revert(&owner(), &[removed]).unwrap().action;
    let versions = t.w.versions(&page).unwrap();
    assert_eq!(versions[0].after, back);
    assert!(versions.iter().all(|version| version.actor == owner()));
}
