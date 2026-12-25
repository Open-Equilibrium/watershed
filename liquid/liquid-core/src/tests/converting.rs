use automerge::transaction::Transactable;
use automerge::{ActorId, AutoCommit, ObjType, ROOT, ReadDoc};

use super::{
    Flaky, add_heading_and_paragraph, apply, created, new_page, new_table, not_yet_converted,
};
use crate::model::{self, APPS, ROW_FILTER, ROW_SORT, VIEWS};
use crate::{
    Actor, BlockId, BlockKind, Created, Document, Error, FieldId, Filter, KeptKind, Match,
    MemoryStore, Mutation, PageId, PersonId, Place, Sort, Store, Workspace, Write, app, app_draft,
    app_files, entry_map, root_map, section, tab,
};

const OLD_FILE: &str = "app.ts";

fn begun<S: Store + Default>() -> Workspace<S> {
    Workspace::create(PersonId::new("benni"), S::default()).unwrap()
}

fn put(store: &mut impl Store, document: &Document, doc: &mut AutoCommit) {
    let document = document.clone();
    let snapshot = doc.save();
    store
        .migrate(&[Write::Replace { document, snapshot }])
        .unwrap();
}

fn held(store: &mut impl Store, document: &Document) -> AutoCommit {
    let bytes = store.chunks(document).unwrap().concat();
    model::load(&bytes, &ActorId::random()).unwrap()
}

fn is_converted(store: &mut impl Store) -> bool {
    store.kept(KeptKind::Converted, "all").unwrap().is_some()
}

fn old_page() -> AutoCommit {
    let mut doc = root_map::document(root_map::PAGE, &ActorId::random());
    add_heading_and_paragraph(&mut doc);
    doc
}

fn is_old_page(store: &mut impl Store, page: &PageId) -> bool {
    let doc = held(store, &Document::Page(page.clone()));
    section::any_legacy(&doc, ["old-heading", "old-paragraph"].into_iter())
}

fn old_app() -> AutoCommit {
    let mut doc = root_map::document(root_map::APP, &ActorId::random());
    let draft = doc
        .put_object(ROOT, app_draft::DRAFT, ObjType::Map)
        .unwrap();
    let files = doc
        .put_object(&draft, app_files::FILES, ObjType::Map)
        .unwrap();
    let file = doc.put_object(&files, OLD_FILE, ObjType::Text).unwrap();
    doc.splice_text(&file, 0, 0, "draw()").unwrap();
    let connections = doc
        .put_object(&draft, app::CONNECTIONS, ObjType::Map)
        .unwrap();
    doc.put(&connections, "trips", "trips-table").unwrap();
    doc
}

fn list_app(workspace: &mut AutoCommit, app: &str, deleted: bool) -> Document {
    let entry = model::insert(workspace, APPS, app, &[]).unwrap();
    if deleted {
        model::mark_deleted(workspace, &entry).unwrap();
    }
    Document::App(BlockId::stored(app))
}

#[test]
fn drafts_of_every_app_move_to_their_present_place_at_the_first_open() {
    let mut store = begun::<MemoryStore>().into_store();
    let mut listed = held(&mut store, &Document::Workspace);
    let apps = [("shown", false), ("deleted", true)].map(|(app, deleted)| {
        let app = list_app(&mut listed, app, deleted);
        put(&mut store, &app, &mut old_app());
        app
    });
    put(&mut store, &Document::Workspace, &mut listed);
    not_yet_converted(&mut store);

    let mut store = Workspace::open(store).unwrap().into_store();
    for app in apps {
        let doc = held(&mut store, &app);
        assert!(doc.get(ROOT, app_draft::DRAFT).unwrap().is_none());
        let draft = app_draft::draft(&doc).unwrap();
        let files = app_files::read_files(&doc, &draft).unwrap();
        assert_eq!(files.texts[OLD_FILE], "draw()");
        let own = model::child(&doc, &draft, app::CONNECTIONS).unwrap();
        assert_eq!(doc.keys(&own).collect::<Vec<_>>(), ["trips"]);
    }
    assert!(is_converted(&mut store));
}

#[test]
fn a_deleted_page_and_the_page_of_a_row_are_converted_like_any_other() {
    let mut w = begun::<MemoryStore>();
    let (area, gone) = new_page(&mut w);
    let table = new_table(&mut w, &area, "Trips");
    let add = Mutation::AddRow {
        block: table.clone(),
        place: Place::Last,
        cells: Vec::new(),
    };
    let Created::Row(row) = created(&mut w, add) else {
        panic!("a row")
    };
    let of_row = w.row_page(&table, &row).unwrap();
    let text = Mutation::AddSection {
        id: None,
        page: of_row.clone(),
        after: None,
        text: "Later".into(),
    };
    apply(&mut w, text).unwrap();
    apply(&mut w, Mutation::DeletePage { page: gone.clone() }).unwrap();
    let mut store = w.into_store();
    for page in [&gone, &of_row] {
        put(&mut store, &Document::Page(page.clone()), &mut old_page());
        assert!(is_old_page(&mut store, page));
    }
    not_yet_converted(&mut store);

    let mut store = Workspace::open(store).unwrap().into_store();
    for page in [&gone, &of_row] {
        assert!(!is_old_page(&mut store, page));
    }
    assert!(is_converted(&mut store));
    let mut w = Workspace::open(store).unwrap();
    w.undo(&Actor::Person(PersonId::new("benni")))
        .unwrap()
        .unwrap();
    for page in [&gone, &of_row] {
        let views = w.views(page, 0, 9).unwrap();
        assert_eq!(views.len(), 1);
        assert_eq!(views[0].kind, BlockKind::Section);
        let text = w.section(page, &views[0].block).unwrap().unwrap();
        let text: Vec<_> = text.iter().map(|one| one.text()).collect();
        assert_eq!(text, ["Hello", "World"]);
    }
}

#[test]
fn one_sort_or_filter_of_a_tab_becomes_a_list() {
    let mut doc = root_map::document(root_map::PAGE, &ActorId::random());
    let view = model::insert(&mut doc, VIEWS, "v", &[("table", "t")]).unwrap();
    tab::keep(&mut doc, &view, "v").unwrap();
    let entry = model::child(&doc, &view, tab::TABS).unwrap();
    let entry = model::child(&doc, &entry, "v").unwrap();
    let field = FieldId::stored("f");
    let sort = Sort {
        field: field.clone(),
        descending: true,
    };
    let filter = Filter {
        field,
        matches: Match::NotEmpty,
    };
    let (one_sort, one_filter) = (
        serde_json::to_string(&sort).unwrap(),
        serde_json::to_string(&filter).unwrap(),
    );
    doc.put(&entry, ROW_SORT, one_sort).unwrap();
    doc.put(&entry, ROW_FILTER, one_filter).unwrap();

    assert!(entry_map::complete(&mut doc).unwrap());
    let sorts = model::string(&doc, &entry, ROW_SORT).unwrap();
    let filters = model::string(&doc, &entry, ROW_FILTER).unwrap();
    assert_eq!(serde_json::from_str::<Vec<Sort>>(&sorts).unwrap(), [sort]);
    assert_eq!(
        serde_json::from_str::<Vec<Filter>>(&filters).unwrap(),
        [filter]
    );
    assert!(!entry_map::complete(&mut doc).unwrap());
}

#[test]
fn a_workspace_is_converted_once_and_a_new_one_never() {
    let mut w = begun::<MemoryStore>();
    let (_, page) = new_page(&mut w);
    let mut store = w.into_store();
    assert!(is_converted(&mut store));
    put(&mut store, &Document::Page(page.clone()), &mut old_page());
    let mut store = Workspace::open(store).unwrap().into_store();
    assert!(is_old_page(&mut store, &page));
    not_yet_converted(&mut store);
    let mut store = Workspace::open(store).unwrap().into_store();
    assert!(!is_old_page(&mut store, &page));
    assert!(is_converted(&mut store));
}

#[test]
fn a_page_that_cannot_be_read_now_is_converted_at_a_later_open() {
    let mut w = begun::<Flaky>();
    let (_, unread) = new_page(&mut w);
    let (_, other) = new_page(&mut w);
    let mut store = w.into_store();
    for page in [&unread, &other] {
        put(&mut store, &Document::Page(page.clone()), &mut old_page());
    }
    not_yet_converted(&mut store);
    store.unreadable = Some(Document::Page(unread.clone()));
    let mut store = Workspace::open(store).unwrap().into_store();
    assert!(!is_converted(&mut store));
    assert!(!is_old_page(&mut store, &other));

    store.unreadable = None;
    let mut store = Workspace::open(store).unwrap().into_store();
    assert!(!is_old_page(&mut store, &unread));
    assert!(is_converted(&mut store));
}

#[test]
fn an_area_that_cannot_be_read_now_does_not_hold_up_the_others() {
    for unread_first in [true, false] {
        let mut w = begun::<Flaky>();
        let (one, on_one) = new_page(&mut w);
        let (two, on_two) = new_page(&mut w);
        let (unread, held_up, other) = match unread_first {
            true => (one, on_one, on_two),
            false => (two, on_two, on_one),
        };
        let mut store = w.into_store();
        for page in [&held_up, &other] {
            put(&mut store, &Document::Page(page.clone()), &mut old_page());
        }
        not_yet_converted(&mut store);
        store.unreadable = Some(Document::Area(unread));
        let mut store = Workspace::open(store).unwrap().into_store();
        assert!(!is_converted(&mut store));
        assert!(!is_old_page(&mut store, &other));

        store.unreadable = None;
        let mut store = Workspace::open(store).unwrap().into_store();
        assert!(!is_old_page(&mut store, &held_up));
        assert!(is_converted(&mut store));
    }
}

#[test]
fn a_damaged_page_does_not_keep_the_others_from_being_converted_for_good() {
    let mut w = begun::<MemoryStore>();
    let (_, damaged) = new_page(&mut w);
    let (_, other) = new_page(&mut w);
    let mut store = w.into_store();
    put(&mut store, &Document::Page(other.clone()), &mut old_page());
    store.spoil(&Document::Page(damaged.clone()));
    not_yet_converted(&mut store);

    let mut w = Workspace::open(store).unwrap();
    let read = w.views(&damaged, 0, 9);
    assert!(matches!(read, Err(Error::Document(_))), "{read:?}");
    let mut store = w.into_store();
    assert!(!is_old_page(&mut store, &other));
    assert!(is_converted(&mut store));
}
