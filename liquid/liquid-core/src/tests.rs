use std::collections::HashSet;

use automerge::transaction::Transactable;
use automerge::{AutoCommit, ROOT, ReadDoc};

use crate::history::Header;
use crate::{
    Action, ActionId, Actor, AgentProfileId, Applied, AreaId, AttachmentId, BlockId, BlockKind,
    Cell, Commit, Created, Document, Error, FieldId, FieldKind, Found, Layout, LineSetup,
    LineStyle, MemoryStore, Mutation, Origin, PageId, Permission, PersonId, Place, ProposalId,
    Purge, Request, RowId, SectionEdit, Store, ViewId, Workspace, Write,
};
use crate::{Allows, Grant, RoleId, RoleSetup, Sensitive, Target, Template};

fn changes(doc: &mut AutoCommit) -> Vec<(automerge::ChangeHash, Option<Header>)> {
    doc.get_changes(&[])
        .iter()
        .map(|change| {
            let header = change
                .message()
                .and_then(|message| serde_json::from_str(message).ok());
            (change.hash(), header)
        })
        .collect()
}

fn apply<S: Store>(workspace: &mut Workspace<S>, mutation: Mutation) -> Result<Applied, Error> {
    workspace.apply(Request {
        actor: Actor::Person(PersonId::new("benni")),
        origin: Origin::Ui,
        mutation,
    })
}

fn created<S: Store>(workspace: &mut Workspace<S>, mutation: Mutation) -> Created {
    apply(workspace, mutation).unwrap().created.unwrap()
}

fn new_page<S: Store>(workspace: &mut Workspace<S>) -> (AreaId, PageId) {
    let Created::Area(area) = created(
        workspace,
        Mutation::CreateArea {
            name: "Trips".into(),
        },
    ) else {
        panic!("an area")
    };
    let Created::Page(page) = created(
        workspace,
        Mutation::CreatePage {
            area: area.clone(),
            parent: None,
            title: "Lisbon".into(),
        },
    ) else {
        panic!("a Page")
    };
    (area, page)
}

fn add_text<S: Store>(
    workspace: &mut Workspace<S>,
    page: &PageId,
    after: Option<ViewId>,
    text: &str,
) -> (BlockId, ViewId) {
    let Created::Block { block, view } = created(
        workspace,
        Mutation::AddSection {
            page: page.clone(),
            after,
            text: text.into(),
        },
    ) else {
        panic!("a Section")
    };
    (block, view)
}

fn edit_text(page: &PageId, block: &BlockId) -> Mutation {
    Mutation::EditSection {
        page: page.clone(),
        block: block.clone(),
        edits: vec![crate::SectionEdit::Splice {
            at: 1,
            delete: 0,
            insert: "Our ".into(),
        }],
    }
}

fn text_of<S: Store>(
    workspace: &mut Workspace<S>,
    page: &PageId,
    block: &BlockId,
) -> Option<String> {
    let paragraphs = workspace.section(page, block).unwrap()?;
    let lines: Vec<String> = paragraphs.iter().map(crate::Paragraph::text).collect();
    Some(lines.join("\n"))
}

#[derive(Default)]
struct Flaky {
    inner: MemoryStore,
    failing: bool,
    index_failing: bool,
    indexed_failing: bool,
    history_failing: bool,
    unreadable: Option<Document>,
    discarded: Vec<String>,
    written_index: Vec<crate::IndexWrite>,
}

impl Store for Flaky {
    fn chunks(&mut self, document: &Document) -> Result<Vec<Vec<u8>>, Error> {
        if self.unreadable.as_ref() == Some(document) {
            return Err(Error::Storage("unreadable".into()));
        }
        self.inner.chunks(document)
    }

    fn commit(&mut self, commit: &Commit<'_>) -> Result<(), Error> {
        if self.failing {
            return Err(Error::Storage("disk full".into()));
        }
        self.written_index.extend(commit.index.iter().cloned());
        self.inner.commit(commit)
    }

    fn migrate(&mut self, writes: &[crate::Write]) -> Result<(), Error> {
        self.inner.migrate(writes)
    }

    fn history(&mut self, before: Option<&ActionId>, limit: usize) -> Result<Vec<Action>, Error> {
        self.inner.history(before, limit)
    }

    fn history_of(
        &mut self,
        documents: &[Document],
        before: Option<&ActionId>,
        limit: usize,
    ) -> Result<Vec<Action>, Error> {
        if self.history_failing {
            return Err(Error::Storage("disk full".into()));
        }
        self.inner.history_of(documents, before, limit)
    }

    fn history_strict(
        &mut self,
        documents: Option<&[Document]>,
        before: Option<&ActionId>,
        limit: usize,
    ) -> Result<Vec<Action>, Error> {
        match documents {
            None => self.inner.history(before, limit),
            Some(documents) => self.history_of(documents, before, limit),
        }
    }

    fn unreadable_after(&mut self, actions: &[ActionId]) -> Result<bool, Error> {
        self.inner.unreadable_after(actions)
    }

    fn put_part(&mut self, upload: &str, index: u64, bytes: &[u8]) -> Result<(), Error> {
        if self.failing {
            return Err(Error::Storage("disk full".into()));
        }
        self.inner.put_part(upload, index, bytes)
    }

    fn finish_upload(
        &mut self,
        upload: &str,
        attachment: &AttachmentId,
        size: u64,
        parts: u64,
    ) -> Result<(), Error> {
        self.inner.finish_upload(upload, attachment, size, parts)
    }

    fn discard_upload(&mut self, upload: &str) -> Result<(), Error> {
        self.discarded.push(upload.to_string());
        self.inner.discard_upload(upload)
    }

    fn forget(&mut self, attachment: &AttachmentId) -> Result<(), Error> {
        self.inner.forget(attachment)
    }

    fn attachment_size(&mut self, attachment: &AttachmentId) -> Result<Option<u64>, Error> {
        self.inner.attachment_size(attachment)
    }

    fn part(&mut self, attachment: &AttachmentId, index: u64) -> Result<Option<Vec<u8>>, Error> {
        self.inner.part(attachment, index)
    }

    fn remembered(&mut self, key: &str) -> Result<Option<String>, Error> {
        self.inner.remembered(key)
    }

    fn remember(&mut self, key: &str, value: Option<&str>, most: usize) -> Result<(), Error> {
        self.inner.remember(key, value, most)
    }

    fn source_path(&mut self, source: &crate::SourceId) -> Result<Option<String>, Error> {
        self.inner.source_path(source)
    }

    fn locate(&mut self, source: &crate::SourceId, path: Option<&str>) -> Result<(), Error> {
        self.inner.locate(source, path)
    }

    fn index(&mut self, writes: &[crate::IndexWrite], version: Option<u32>) -> Result<(), Error> {
        if self.index_failing {
            return Err(Error::Storage("disk full".into()));
        }
        self.inner.index(writes, version)
    }

    fn index_version(&mut self) -> Result<u32, Error> {
        self.inner.index_version()
    }

    fn indexed(&mut self, found: Found, id: &str) -> Result<Vec<(String, String)>, Error> {
        if self.indexed_failing {
            return Err(Error::Storage("index unreadable".into()));
        }
        self.inner.indexed(found, id)
    }

    fn search(
        &mut self,
        words: &[String],
        found: crate::Found,
        limit: usize,
    ) -> Result<Vec<crate::Hit>, Error> {
        self.inner.search(words, found, limit)
    }
}

#[test]
fn every_change_of_every_document_belongs_to_a_recorded_action() {
    let mut workspace = Workspace::create(PersonId::new("benni"), MemoryStore::default()).unwrap();
    let (_, page) = new_page(&mut workspace);
    let (block, view) = add_text(&mut workspace, &page, None, "Five days");
    apply(&mut workspace, edit_text(&page, &block)).unwrap();
    apply(&mut workspace, Mutation::RemoveView { page, view }).unwrap();

    let history = workspace.history(None, usize::MAX).unwrap();
    let recorded: HashSet<_> = history
        .iter()
        .flat_map(|action| {
            let header = Header::of(action);
            action.changes.iter().map(move |(document, hash)| {
                (
                    document.clone(),
                    *hash,
                    serde_json::to_string(&header).unwrap(),
                )
            })
        })
        .collect();
    let mut stored = HashSet::new();
    let documents: Vec<Document> = workspace.docs.keys().cloned().collect();
    assert_eq!(documents.len(), 3, "the Workspace, one area and one Page");
    for document in documents {
        let chunks = workspace.store.chunks(&document).unwrap();
        let mut doc = AutoCommit::load(&chunks.concat()).unwrap();
        for (hash, header) in changes(&mut doc) {
            let header = header.expect("every change names its Action");
            stored.insert((
                document.clone(),
                hash,
                serde_json::to_string(&header).unwrap(),
            ));
        }
    }
    assert_eq!(stored, recorded);
    assert_eq!(history.len(), 6);
}

#[test]
fn a_write_the_store_refuses_is_not_acknowledged_and_leaves_no_trace() {
    let mut workspace = Workspace::create(PersonId::new("benni"), Flaky::default()).unwrap();
    let (area, page) = new_page(&mut workspace);
    let (block, _) = add_text(&mut workspace, &page, None, "Five days");
    let recorded = workspace.history(None, usize::MAX).unwrap().len();

    workspace.store.failing = true;
    let edit = edit_text(&page, &block);
    let rename = Mutation::RenamePage {
        page: page.clone(),
        title: "Porto".into(),
    };
    let second_page = Mutation::CreatePage {
        area: area.clone(),
        parent: None,
        title: "Porto".into(),
    };
    for mutation in [edit.clone(), rename, second_page] {
        let refused = apply(&mut workspace, mutation);
        assert_eq!(refused.unwrap_err(), Error::Storage("disk full".into()));
    }
    assert_eq!(text_of(&mut workspace, &page, &block).unwrap(), "Five days");
    let titles: Vec<_> = workspace
        .pages(&area)
        .unwrap()
        .into_iter()
        .map(|entry| entry.title)
        .collect();
    assert_eq!(titles, ["Lisbon"]);
    assert_eq!(workspace.history(None, usize::MAX).unwrap().len(), recorded);

    workspace.store.failing = false;
    apply(&mut workspace, edit).unwrap();
    assert_eq!(
        text_of(&mut workspace, &page, &block).unwrap(),
        "Our Five days"
    );
}

#[test]
fn the_view_order_index_matches_the_page_document() {
    let mut workspace = Workspace::create(PersonId::new("benni"), MemoryStore::default()).unwrap();
    let (_, page) = new_page(&mut workspace);
    let mut views: Vec<ViewId> = Vec::new();
    for round in 0..60usize {
        let count = workspace.view_count(&page).unwrap();
        if round % 5 == 4 && count > 0 {
            let view = workspace
                .views(&page, round % count, 1)
                .unwrap()
                .remove(0)
                .id;
            apply(
                &mut workspace,
                Mutation::RemoveView {
                    page: page.clone(),
                    view,
                },
            )
            .unwrap();
            continue;
        }
        let after =
            (round % 3 > 0 && !views.is_empty()).then(|| views[round % views.len()].clone());
        let (_, view) = add_text(&mut workspace, &page, after, &format!("Block {round}"));
        views.push(view);
        views.retain(|view| {
            workspace
                .views(&page, 0, usize::MAX)
                .unwrap()
                .iter()
                .any(|shown| &shown.id == view)
        });
    }

    let kept = workspace.views(&page, 0, usize::MAX).unwrap();
    let loaded = &workspace.docs[&Document::Page(page)];
    let read = crate::order::Order::read(&loaded.doc).window(0, usize::MAX);
    assert_eq!(kept, read);
    assert!(kept.len() > 30);
}

#[test]
fn a_closed_page_leaves_memory_and_loads_again_unchanged() {
    let mut workspace = Workspace::create(PersonId::new("benni"), MemoryStore::default()).unwrap();
    let (_, page) = new_page(&mut workspace);
    let (block, _) = add_text(&mut workspace, &page, None, "Five days");

    workspace.close_page(&page);
    assert!(!workspace.docs.contains_key(&Document::Page(page.clone())));
    assert_eq!(workspace.view_count(&page).unwrap(), 1);
    assert_eq!(text_of(&mut workspace, &page, &block).unwrap(), "Five days");
}

#[test]
fn a_block_of_an_unknown_kind_is_neither_read_nor_changed_as_text() {
    use automerge::transaction::Transactable;

    let mut workspace = Workspace::create(PersonId::new("benni"), MemoryStore::default()).unwrap();
    let (_, page) = new_page(&mut workspace);
    let (block, view) = add_text(&mut workspace, &page, None, "Five days");
    let (porto, below) = add_text(&mut workspace, &page, Some(view.clone()), "Porto");
    let loaded = workspace
        .docs
        .get_mut(&Document::Page(page.clone()))
        .unwrap();
    let entry = crate::model::live(&loaded.doc, crate::model::BLOCKS, block.as_str()).unwrap();
    loaded.doc.put(&entry, crate::model::KIND, "chart").unwrap();
    loaded.doc.commit();

    assert_eq!(text_of(&mut workspace, &page, &block), None);
    let broken = Mutation::BreakSection {
        page: page.clone(),
        view,
        at: 1,
    };
    let join = Mutation::JoinSection {
        page: page.clone(),
        view: below,
    };
    for refused in [edit_text(&page, &block), broken, join] {
        assert!(matches!(
            apply(&mut workspace, refused),
            Err(Error::NotFound | Error::WrongKind | Error::SectionBoundary)
        ),);
    }
    assert_eq!(text_of(&mut workspace, &page, &porto).unwrap(), "Porto");
}

#[test]
fn an_upload_whose_part_the_store_refused_never_finishes() {
    let owner = Actor::Person(PersonId::new("benni"));
    let mut workspace = Workspace::create(PersonId::new("benni"), Flaky::default()).unwrap();
    let part = vec![7; crate::PART];
    let mut upload = workspace
        .begin_upload(&owner, 2 * crate::PART as u64)
        .unwrap();
    workspace.store.failing = true;
    assert!(workspace.upload(&mut upload, &part).is_err());
    workspace.store.failing = false;
    assert!(
        workspace.upload(&mut upload, &part).is_err(),
        "a failed upload takes no more"
    );
    assert!(workspace.finish_upload(upload).is_err());
}

#[test]
fn an_upload_whose_last_part_the_store_refuses_discards_its_parts() {
    let owner = Actor::Person(PersonId::new("benni"));
    let mut workspace = Workspace::create(PersonId::new("benni"), Flaky::default()).unwrap();
    let mut upload = workspace
        .begin_upload(&owner, crate::PART as u64 + 1)
        .unwrap();
    workspace
        .upload(&mut upload, &vec![7; crate::PART])
        .unwrap();
    workspace.store.failing = true;
    workspace.upload(&mut upload, &[7]).unwrap();
    assert!(workspace.finish_upload(upload).is_err());
    assert_eq!(workspace.store.discarded.len(), 1);
}

#[test]
fn a_failed_index_version_write_leaves_a_created_workspace_usable() {
    let store = Flaky {
        index_failing: true,
        ..Flaky::default()
    };
    let workspace = Workspace::create(PersonId::new("benni"), store).unwrap();
    let mut store = workspace.store;
    store.index_failing = false;
    let mut reopened = Workspace::open(store).unwrap();
    assert_eq!(
        reopened.store.index_version().unwrap(),
        crate::INDEX_VERSION
    );
}

#[test]
fn a_write_to_an_unrelated_block_recalculates_no_section_value() {
    let mut workspace = Workspace::create(PersonId::new("benni"), MemoryStore::default()).unwrap();
    let (_, page) = new_page(&mut workspace);
    let (sum, _) = add_text(&mut workspace, &page, None, "Sum: ");
    apply(
        &mut workspace,
        Mutation::EditSection {
            page: page.clone(),
            block: sum.clone(),
            edits: vec![crate::SectionEdit::Value {
                at: 5,
                formula: "2+2".into(),
            }],
        },
    )
    .unwrap();
    let (plain, _) = add_text(&mut workspace, &page, None, "Five days");
    crate::section_value::RECALCULATED.with(|count| count.set(0));
    apply(&mut workspace, edit_text(&page, &plain)).unwrap();
    assert_eq!(
        crate::section_value::RECALCULATED.with(|count| count.get()),
        0
    );
    apply(&mut workspace, edit_text(&page, &sum)).unwrap();
    assert_eq!(
        crate::section_value::RECALCULATED.with(|count| count.get()),
        1,
        "a Section with values is recalculated when it is itself written"
    );
}

#[test]
fn an_edit_writes_only_the_search_chunks_it_touches() {
    let mut workspace = Workspace::create(PersonId::new("benni"), Flaky::default()).unwrap();
    let (_, page) = new_page(&mut workspace);
    let paragraph = "the quiet harbour holds boats and ferries all day long ".repeat(12);
    let text = [paragraph.as_str(), &paragraph, &paragraph].join("\n");
    let (block, _) = add_text(&mut workspace, &page, None, &text);
    workspace.store.written_index.clear();
    let third = 2 * paragraph.len() + 3;
    apply(
        &mut workspace,
        Mutation::EditSection {
            page,
            block: block.clone(),
            edits: vec![crate::SectionEdit::Insert {
                at: third,
                text: "lantern ".into(),
                marks: Vec::new(),
            }],
        },
    )
    .unwrap();
    let rewritten: Vec<String> = workspace
        .store
        .written_index
        .iter()
        .filter(|write| write.found == Found::Text)
        .map(|write| write.id.clone())
        .collect();
    assert_eq!(rewritten, [format!("{block}#2")]);
}

#[test]
fn a_section_is_indexed_in_chunks_split_at_paragraphs_and_words() {
    let long = "quiet ".repeat(200);
    let chunks = crate::search::section_chunks(&format!("first line\n{long}\nlast"));
    assert_eq!(chunks.len(), 3);
    assert!(chunks.iter().all(|chunk| chunk.chars().count() <= 1000));
    assert_eq!(chunks[0], "first line");
    assert!(chunks[1].ends_with("quiet") && chunks[1].chars().count() > 900);
    assert!(chunks[2].ends_with("\nlast"));
    let paragraphs = ["a".repeat(400), "b".repeat(400), "c".repeat(400)];
    assert_eq!(
        crate::search::section_chunks(&paragraphs.join("\n")),
        [
            format!("{}\n{}", paragraphs[0], paragraphs[1]),
            paragraphs[2].clone()
        ]
    );
}

#[test]
fn a_run_whose_later_step_fails_leaves_no_row_of_an_earlier_one() {
    use automerge::transaction::Transactable;
    use automerge::{ROOT, ReadDoc};

    let owner = PersonId::new("benni");
    let mut workspace = Workspace::create(owner.clone(), MemoryStore::default()).unwrap();
    let Created::Area(area) = created(
        &mut workspace,
        Mutation::CreateArea {
            name: "Private".into(),
        },
    ) else {
        panic!("an area")
    };
    let Created::Table(table) = created(
        &mut workspace,
        Mutation::CreateTable {
            area,
            name: "Bills".into(),
        },
    ) else {
        panic!("a Table")
    };
    let Created::Field(category) = created(
        &mut workspace,
        Mutation::AddField {
            block: table.clone(),
            place: crate::Place::Last,
            name: "Category".into(),
            kind: crate::FieldKind::Select,
        },
    ) else {
        panic!("a field")
    };
    let setup = crate::AutomationSetup {
        name: "Copy".into(),
        trigger: Some(crate::Trigger::RowAdded(table.clone())),
        conditions: Vec::new(),
        steps: vec![crate::Step::AddRow {
            table: table.clone(),
            cells: Vec::new(),
        }],
    };
    let Created::Automation(automation) = created(
        &mut workspace,
        Mutation::CreateAutomation {
            setup: Box::new(setup.clone()),
        },
    ) else {
        panic!("an Automation")
    };
    let broken = crate::AutomationSetup {
        steps: vec![
            setup.steps[0].clone(),
            crate::Step::Set {
                field: category,
                value: crate::Cell::Select(crate::OptionId::stored(&"e".repeat(32))),
            },
        ],
        ..setup
    };
    let doc = workspace.doc(&Document::Workspace).unwrap();
    let map = match doc.get(ROOT, "automations").unwrap() {
        Some((_, map)) => map,
        None => panic!("the automations map"),
    };
    let entry = match doc.get(&map, automation.as_str()).unwrap() {
        Some((_, entry)) => entry,
        None => panic!("the Automation"),
    };
    doc.put(&entry, "setup", serde_json::to_string(&broken).unwrap())
        .unwrap();
    doc.commit();

    let ran = apply(
        &mut workspace,
        Mutation::AddRow {
            block: table.clone(),
            place: crate::Place::Last,
            cells: Vec::new(),
        },
    )
    .unwrap()
    .ran;
    assert_eq!(ran[0].outcome, Err(Error::NotFound));
    let rows = workspace
        .rows(
            &table,
            &crate::RowQuery {
                sorts: Vec::new(),
                filters: Vec::new(),
                unit: crate::GroupUnit::default(),
                within: None,
                start: 0,
                limit: usize::MAX,
                search: None,
                totals: Vec::new(),
            },
        )
        .unwrap();
    assert_eq!(rows.count, 1);
}

#[test]
fn an_undo_the_store_refuses_leaves_the_text_as_it_was() {
    let mut workspace = Workspace::create(PersonId::new("benni"), Flaky::default()).unwrap();
    let (_, page) = new_page(&mut workspace);
    let (block, _) = add_text(&mut workspace, &page, None, "Five days");
    apply(&mut workspace, edit_text(&page, &block)).unwrap();

    workspace.store.failing = true;
    let owner = Actor::Person(PersonId::new("benni"));
    assert_eq!(
        workspace.undo(&owner).unwrap_err(),
        Error::Storage("disk full".into())
    );
    assert_eq!(
        text_of(&mut workspace, &page, &block).unwrap(),
        "Our Five days"
    );
}

#[test]
fn a_restore_that_fails_after_its_patches_leaves_the_page_as_it_was() {
    let mut workspace = Workspace::create(PersonId::new("benni"), Flaky::default()).unwrap();
    let (_, page) = new_page(&mut workspace);
    let point = apply(
        &mut workspace,
        Mutation::AddSection {
            page: page.clone(),
            after: None,
            text: "Five days".into(),
        },
    )
    .unwrap()
    .action;
    let (later, _) = add_text(&mut workspace, &page, None, "Later");
    workspace.store.indexed_failing = true;
    let owner = Actor::Person(PersonId::new("benni"));
    assert_eq!(
        workspace.restore(&owner, &page, &point).unwrap_err(),
        Error::Storage("index unreadable".into())
    );
    workspace.store.indexed_failing = false;
    assert_eq!(text_of(&mut workspace, &page, &later).unwrap(), "Later");
}

#[test]
fn a_purge_that_fails_keeps_the_page_s_history() {
    let mut workspace = Workspace::create(PersonId::new("benni"), Flaky::default()).unwrap();
    let (_, page) = new_page(&mut workspace);
    let (block, _) = add_text(&mut workspace, &page, None, "Five days");
    let typed = apply(&mut workspace, edit_text(&page, &block))
        .unwrap()
        .action;

    workspace.store.history_failing = true;
    let owner = Actor::Person(PersonId::new("benni"));
    assert!(
        workspace
            .purge(&owner, &crate::Purge::Page(page.clone()))
            .is_err()
    );
    workspace.store.history_failing = false;
    workspace.revert(&owner, &[typed]).unwrap();
    assert_eq!(text_of(&mut workspace, &page, &block).unwrap(), "Five days");
}

#[test]
fn a_replica_without_its_index_builds_it_once_opened() {
    let mut workspace = Workspace::create(PersonId::new("benni"), MemoryStore::default()).unwrap();
    let (_, page) = new_page(&mut workspace);
    add_text(&mut workspace, &page, None, "We fly on 12 November.");
    let mut store = workspace.into_store();
    store.drop_index();
    let mut workspace = Workspace::open(store).unwrap();
    assert_eq!(workspace.search("novem", Found::Text, 10).unwrap().len(), 1);
    assert_eq!(workspace.search("lisb", Found::Page, 10).unwrap().len(), 1);
    let long = "x".repeat(crate::MAX_FILTER_TEXT + 1);
    assert_eq!(
        workspace.search(&long, Found::Text, 10),
        Err(Error::TooLong)
    );
}

#[test]
fn an_unreadable_page_neither_stops_the_open_nor_the_rest_of_the_index() {
    let mut workspace = Workspace::create(PersonId::new("benni"), MemoryStore::default()).unwrap();
    let (area, trip) = new_page(&mut workspace);
    add_text(&mut workspace, &trip, None, "We fly on 12 November.");
    let Created::Page(broken) = created(
        &mut workspace,
        Mutation::CreatePage {
            area,
            parent: None,
            title: "Broken".into(),
        },
    ) else {
        panic!("a Page")
    };
    add_text(&mut workspace, &broken, None, "Never read");
    let mut store = workspace.into_store();
    store.drop_index();
    store.spoil(&Document::Page(broken));
    let mut workspace = Workspace::open(store).unwrap();
    assert_eq!(workspace.search("novem", Found::Text, 10).unwrap().len(), 1);
    let mut store = workspace.into_store();
    assert_eq!(
        store.index_version().unwrap(),
        0,
        "the next open tries again"
    );
}

#[test]
fn a_replica_without_its_index_finds_its_table_rows_once_opened() {
    let mut workspace = Workspace::create(PersonId::new("benni"), MemoryStore::default()).unwrap();
    let (_, page) = new_page(&mut workspace);
    let Created::Block { block: table, .. } = created(
        &mut workspace,
        Mutation::AddDatabaseBlock {
            page,
            after: None,
            name: "Expenses".into(),
            layout: Layout::Table,
        },
    ) else {
        panic!("a Table")
    };
    let name = workspace.database(&table).unwrap().unwrap().fields[0]
        .id
        .clone();
    let Created::Row(row) = created(
        &mut workspace,
        Mutation::AddRow {
            block: table.clone(),
            place: Place::Last,
            cells: Vec::new(),
        },
    ) else {
        panic!("a row")
    };
    apply(
        &mut workspace,
        Mutation::SetCell {
            block: table.clone(),
            row: row.clone(),
            field: name,
            value: crate::Cell::Text("Dinner".into()),
        },
    )
    .unwrap();
    let mut store = workspace.into_store();
    store.drop_index();
    let mut workspace = Workspace::open(store).unwrap();
    let hits = workspace.search("dinner", Found::Row, 10).unwrap();
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].id, format!("{table}/{row}"));
    assert_eq!(hits[0].text, "Dinner");
}

#[test]
fn an_unreadable_area_does_not_hide_a_page_in_another_area() {
    let mut workspace = Workspace::create(PersonId::new("benni"), MemoryStore::default()).unwrap();
    let (broken, _) = new_page(&mut workspace);
    let Created::Area(area) = created(
        &mut workspace,
        Mutation::CreateArea {
            name: "Work".into(),
        },
    ) else {
        panic!("an area")
    };
    let Created::Page(page) = created(
        &mut workspace,
        Mutation::CreatePage {
            area,
            parent: None,
            title: "Report".into(),
        },
    ) else {
        panic!("a page")
    };
    let mut store = workspace.into_store();
    store.spoil(&Document::Area(broken));
    let mut workspace = Workspace::open(store).unwrap();
    apply(
        &mut workspace,
        Mutation::RenamePage {
            page,
            title: "Summary".into(),
        },
    )
    .unwrap();
}

#[test]
fn an_unreadable_area_does_not_stop_the_open() {
    let mut workspace = Workspace::create(PersonId::new("benni"), MemoryStore::default()).unwrap();
    let (area, _) = new_page(&mut workspace);
    let mut store = workspace.into_store();
    store.drop_index();
    store.spoil(&Document::Area(area));
    let workspace = Workspace::open(store).unwrap();
    let mut store = workspace.into_store();
    assert_eq!(
        store.index_version().unwrap(),
        0,
        "the next open tries again"
    );
}

#[test]
fn removing_a_table_view_whose_table_cannot_load_is_refused_whole() {
    let mut workspace = Workspace::create(PersonId::new("benni"), Flaky::default()).unwrap();
    let (_, page) = new_page(&mut workspace);
    let Created::Block { block, view } = created(
        &mut workspace,
        Mutation::AddDatabaseBlock {
            page: page.clone(),
            after: None,
            name: "Bills".into(),
            layout: crate::Layout::Table,
        },
    ) else {
        panic!("a Table")
    };
    let mut store = workspace.into_store();
    store.unreadable = Some(Document::Table(block));
    let mut workspace = Workspace::open(store).unwrap();
    assert_eq!(
        apply(&mut workspace, Mutation::RemoveView { page, view }).map(|_| ()),
        Err(Error::Storage("unreadable".into()))
    );
}

fn saved<S: Store>(workspace: &mut Workspace<S>, document: &Document) -> Vec<u8> {
    workspace.docs.get_mut(document).unwrap().doc.save()
}

fn replica_of<S: Store>(workspace: &mut Workspace<S>, document: &Document, from: &[u8]) {
    workspace.docs.get_mut(document).unwrap().doc =
        crate::model::load(from, &automerge::ActorId::random()).unwrap();
}

fn merged(first: &[u8], second: &[u8]) -> AutoCommit {
    let mut merged = crate::model::load(first, &automerge::ActorId::random()).unwrap();
    let mut other = crate::model::load(second, &automerge::ActorId::random()).unwrap();
    merged.merge(&mut other).unwrap();
    merged
}

#[test]
fn two_replicas_that_each_make_a_table_keep_both() {
    use crate::model::{self, NAME, TABLES};

    let mut workspace = Workspace::create(PersonId::new("benni"), MemoryStore::default()).unwrap();
    let (area, _) = new_page(&mut workspace);
    let base = saved(&mut workspace, &Document::Workspace);
    let mut replicas = Vec::new();
    for name in ["Bills", "Trips"] {
        replica_of(&mut workspace, &Document::Workspace, &base);
        workspace.write_create_table(&area, name, None).unwrap();
        replicas.push(saved(&mut workspace, &Document::Workspace));
    }
    let both = merged(&replicas[0], &replicas[1]);
    let names: Vec<_> = model::sorted(&both, TABLES)
        .iter()
        .map(|entry| entry.get(NAME).unwrap_or_default().to_string())
        .collect();
    assert_eq!(names.len(), 2, "{names:?}");
}

#[test]
fn two_replicas_that_each_add_a_tab_to_a_duplicated_table_keep_both() {
    let mut workspace = Workspace::create(PersonId::new("benni"), MemoryStore::default()).unwrap();
    let (_, page) = new_page(&mut workspace);
    let Created::Block { block, .. } = created(
        &mut workspace,
        Mutation::AddDatabaseBlock {
            page: page.clone(),
            after: None,
            name: "Bills".into(),
            layout: crate::Layout::Table,
        },
    ) else {
        panic!("a Table")
    };
    let Created::Block { view, .. } = created(
        &mut workspace,
        Mutation::DuplicateTable {
            page: page.clone(),
            after: None,
            table: block,
            name: "Copy".into(),
            tabs: Vec::new(),
        },
    ) else {
        panic!("a Table")
    };
    let document = Document::Page(page.clone());
    let base = saved(&mut workspace, &document);
    let mut replicas = Vec::new();
    for name in ["Porto", "Lisbon"] {
        replica_of(&mut workspace, &document, &base);
        let add = Mutation::AddTab {
            page: page.clone(),
            view: view.clone(),
            after: None,
            setup: Box::new(crate::TabSetup {
                name: name.into(),
                ..crate::TabSetup::of(crate::Layout::Table)
            }),
        };
        apply(&mut workspace, add).unwrap();
        replicas.push(saved(&mut workspace, &document));
    }
    let both = merged(&replicas[0], &replicas[1]);
    let entry = crate::model::live(&both, crate::model::VIEWS, view.as_str()).unwrap();
    let names: Vec<_> = crate::tab::read(&both, &entry, view.as_str())
        .into_iter()
        .map(|tab| tab.setup.name)
        .collect();
    assert_eq!(names.len(), 3, "{names:?}");
}

#[test]
fn two_replicas_that_each_remove_a_different_tab_leave_the_view_one_tab() {
    let mut workspace = Workspace::create(PersonId::new("benni"), MemoryStore::default()).unwrap();
    let (_, page) = new_page(&mut workspace);
    let Created::Block { view, .. } = created(
        &mut workspace,
        Mutation::AddDatabaseBlock {
            page: page.clone(),
            after: None,
            name: "Bills".into(),
            layout: crate::Layout::Table,
        },
    ) else {
        panic!("a Table")
    };
    created(
        &mut workspace,
        Mutation::AddTab {
            page: page.clone(),
            view: view.clone(),
            after: None,
            setup: Box::new(crate::TabSetup::of(crate::Layout::Board)),
        },
    );
    let document = Document::Page(page.clone());
    let tabs: Vec<_> = workspace
        .view(&page, &view)
        .unwrap()
        .unwrap()
        .tabs
        .into_iter()
        .map(|tab| tab.id)
        .collect();
    let base = saved(&mut workspace, &document);
    let mut replicas = Vec::new();
    for tab in tabs {
        replica_of(&mut workspace, &document, &base);
        let remove = Mutation::RemoveTab {
            page: page.clone(),
            view: view.clone(),
            tab,
        };
        apply(&mut workspace, remove).unwrap();
        replicas.push(saved(&mut workspace, &document));
    }
    let mut both = merged(&replicas[0], &replicas[1]);
    let entry = crate::model::live(&both, crate::model::VIEWS, view.as_str()).unwrap();
    let read = crate::tab::read(&both, &entry, view.as_str());
    assert_eq!(read.len(), 1, "{read:?}");
    assert_eq!(read[0].id, crate::TabId::stored(view.as_str()));

    let before = read[0].setup.clone();
    let renamed = crate::TabSetup {
        name: "All".into(),
        ..before.clone()
    };
    crate::tab::keep(&mut both, &entry, view.as_str()).unwrap();
    crate::tab::set(&mut both, &entry, &read[0].id, &before, &renamed).unwrap();
    assert_eq!(
        crate::tab::read(&both, &entry, view.as_str())[0].setup.name,
        "All"
    );
}

#[test]
fn a_stored_anchor_outside_the_board_loads_as_unbound_and_its_arrow_stays_editable() {
    use automerge::transaction::Transactable;

    use crate::model;
    use crate::{
        Anchor, Binding, BlockKind, Content, Element, ElementChange, ElementId, Frame, InkColor,
        Shape,
    };

    let mut workspace = Workspace::create(PersonId::new("benni"), MemoryStore::default()).unwrap();
    let (_, page) = new_page(&mut workspace);
    let Created::Block { block, .. } = created(
        &mut workspace,
        Mutation::AddWhiteboardBlock {
            page: page.clone(),
            after: None,
        },
    ) else {
        panic!("a Whiteboard Block")
    };
    let arrow = Element {
        frame: Frame {
            x: 0.0,
            y: 0.0,
            width: 10.0,
            height: 10.0,
            rotation: 0.0,
        },
        color: InkColor::Data1,
        width: 1,
        doc_page: 0,
        content: Content::Shape {
            shape: Shape::Line { arrowhead: true },
            seed: 1,
        },
        binding: Binding {
            start: Some(Anchor {
                target: ElementId::stored("target"),
                x: 0.5,
                y: 0.5,
            }),
            end: None,
            centred_in: None,
        },
        replaces: None,
    };
    let added = apply(
        &mut workspace,
        Mutation::EditDrawing {
            page: page.clone(),
            block: block.clone(),
            add: vec![arrow],
            change: vec![],
            remove: vec![],
        },
    )
    .unwrap()
    .created;
    let Some(Created::Elements(ids)) = added else {
        panic!("the arrow")
    };

    let loaded = workspace
        .docs
        .get_mut(&Document::Page(page.clone()))
        .unwrap();
    let entry = model::of_kind(&loaded.doc, block.as_str(), BlockKind::Whiteboard).unwrap();
    let elements = model::child(&loaded.doc, &entry, "elements").unwrap();
    let obj = model::child(&loaded.doc, &elements, ids[0].as_str()).unwrap();
    loaded.doc.put(&obj, "binding-start-x", 3.0_f64).unwrap();
    loaded.doc.commit();

    let (id, element) = workspace
        .drawing(&page, &block, 0..1)
        .unwrap()
        .unwrap()
        .elements
        .remove(0);
    assert_eq!(element.binding.start, None);
    let change = ElementChange {
        id,
        frame: element.frame,
        color: element.color,
        width: element.width,
        text: None,
        arrowhead: Some(false),
        binding: element.binding,
    };
    let edited = apply(
        &mut workspace,
        Mutation::EditDrawing {
            page,
            block,
            add: vec![],
            change: vec![change],
            remove: vec![],
        },
    );
    assert!(edited.is_ok(), "{edited:?}");
}

fn readers_on<S: Store>(
    workspace: &mut Workspace<S>,
    page: &PageId,
    chart: &BlockId,
) -> Vec<String> {
    let doc = workspace.doc(&Document::Page(page.clone())).unwrap();
    let entry = crate::model::of_kind(doc, chart.as_str(), BlockKind::Chart).unwrap();
    doc.map_range(&entry, ..)
        .map(|item| item.key.to_string())
        .filter(|key| key.starts_with("readers:"))
        .collect()
}

#[test]
fn removing_a_calculation_block_takes_its_readers_of_a_chart_and_undo_restores_them() {
    let mut workspace = Workspace::create(PersonId::new("benni"), MemoryStore::default()).unwrap();
    let (_, page) = new_page(&mut workspace);
    let Created::Block { block: chart, .. } = created(
        &mut workspace,
        Mutation::AddChartBlock {
            page: page.clone(),
            after: None,
        },
    ) else {
        panic!("a Chart")
    };
    let Created::Block {
        block: calculation,
        view,
    } = created(
        &mut workspace,
        Mutation::AddCalculationBlock {
            page: page.clone(),
            after: None,
        },
    )
    else {
        panic!("a Calculation Block")
    };
    let line = workspace
        .calculation(&page, &calculation)
        .unwrap()
        .unwrap()
        .lines[0]
        .id
        .clone();
    apply(
        &mut workspace,
        Mutation::SetLine {
            page: page.clone(),
            block: calculation.clone(),
            line,
            setup: LineSetup {
                label: "Chart".into(),
                formula: format!("{{{page}.{chart}}}"),
                style: LineStyle::Plain,
            },
        },
    )
    .unwrap();
    assert_eq!(readers_on(&mut workspace, &page, &chart).len(), 1);

    apply(
        &mut workspace,
        Mutation::RemoveView {
            page: page.clone(),
            view,
        },
    )
    .unwrap();
    assert!(readers_on(&mut workspace, &page, &chart).is_empty());
    workspace
        .undo(&Actor::Person(PersonId::new("benni")))
        .unwrap()
        .unwrap();
    assert_eq!(readers_on(&mut workspace, &page, &chart).len(), 1);
}

#[test]
fn deleting_a_table_takes_its_formula_readers_of_a_chart_and_undo_restores_them() {
    let mut workspace = Workspace::create(PersonId::new("benni"), MemoryStore::default()).unwrap();
    let (_, page) = new_page(&mut workspace);
    let Created::Block { block: chart, .. } = created(
        &mut workspace,
        Mutation::AddChartBlock {
            page: page.clone(),
            after: None,
        },
    ) else {
        panic!("a Chart")
    };
    let Created::Block { block: table, .. } = created(
        &mut workspace,
        Mutation::AddDatabaseBlock {
            page: page.clone(),
            after: None,
            name: "Costs".into(),
            layout: Layout::Table,
        },
    ) else {
        panic!("a Table")
    };
    let Created::Field(field) = created(
        &mut workspace,
        Mutation::AddField {
            block: table.clone(),
            place: Place::Last,
            name: "Share".into(),
            kind: FieldKind::Formula,
        },
    ) else {
        panic!("a field")
    };
    apply(
        &mut workspace,
        Mutation::SetFieldFormula {
            block: table.clone(),
            field,
            formula: format!("{{{page}.{chart}}}"),
        },
    )
    .unwrap();
    assert_eq!(readers_on(&mut workspace, &page, &chart).len(), 1);

    apply(&mut workspace, Mutation::DeleteTable { block: table }).unwrap();
    assert!(readers_on(&mut workspace, &page, &chart).is_empty());
    workspace
        .undo(&Actor::Person(PersonId::new("benni")))
        .unwrap()
        .unwrap();
    assert_eq!(readers_on(&mut workspace, &page, &chart).len(), 1);
}

#[test]
fn a_section_value_stored_as_marked_text_opens_as_one_character_per_value() {
    use automerge::ScalarValue;
    use automerge::marks::{ExpandMark, Mark};
    use automerge::transaction::Transactable;

    let mut workspace = Workspace::create(PersonId::new("benni"), MemoryStore::default()).unwrap();
    let (area, page) = new_page(&mut workspace);
    let Created::Block { block, .. } = created(
        &mut workspace,
        Mutation::AddSection {
            page: page.clone(),
            after: None,
            text: "Spent: 1284.5 and 3".into(),
        },
    ) else {
        panic!("a Section")
    };
    let mut store = workspace.into_store();
    let mut doc = crate::model::load(
        &store
            .chunks(&Document::Page(page.clone()))
            .unwrap()
            .concat(),
        &automerge::ActorId::random(),
    )
    .unwrap();
    let text = crate::model::section_object(&doc, block.as_str()).unwrap();
    for (start, end, formula) in [(8, 14, "1284.5"), (19, 20, "3")] {
        doc.mark(
            &text,
            Mark::new(
                "value".to_owned(),
                ScalarValue::Str(formula.into()),
                start,
                end,
            ),
            ExpandMark::None,
        )
        .unwrap();
    }
    let legacy = MemoryStore::holding(vec![
        (
            Document::Workspace,
            store.chunks(&Document::Workspace).unwrap().concat(),
        ),
        (
            Document::Area(area.clone()),
            store
                .chunks(&Document::Area(area.clone()))
                .unwrap()
                .concat(),
        ),
        (Document::Page(page.clone()), doc.save()),
    ]);

    let values = |workspace: &mut Workspace<MemoryStore>| {
        let paragraphs = workspace.section(&page, &block).unwrap().unwrap();
        assert_eq!(paragraphs[0].text(), "Spent: 1284.5 and 3");
        paragraphs[0]
            .runs
            .iter()
            .filter(|run| run.text == "\u{fffc}")
            .map(|run| run.marks.clone())
            .collect::<Vec<_>>()
    };
    let expected = vec![
        vec![crate::TextMark::Value {
            formula: "1284.5".into(),
            shown: "1284.5".into(),
        }],
        vec![crate::TextMark::Value {
            formula: "3".into(),
            shown: "3".into(),
        }],
    ];
    let mut opened = Workspace::open(legacy).unwrap();
    assert_eq!(values(&mut opened), expected);
    let mut reopened = Workspace::open(opened.into_store()).unwrap();
    assert_eq!(
        values(&mut reopened),
        expected,
        "stored as one character each"
    );
}

#[test]
fn a_replica_in_the_old_source_layout_moves_each_source_into_its_own_document_once() {
    use automerge::ObjType;
    use automerge::transaction::Transactable;

    use crate::model::{self, DELETED, KIND, NAME, SORT};

    let mut workspace = Workspace::create(PersonId::new("benni"), MemoryStore::default()).unwrap();
    let (area, page) = new_page(&mut workspace);
    let mut store = workspace.into_store();
    let mut area_doc = model::load(
        &store
            .chunks(&Document::Area(area.clone()))
            .unwrap()
            .concat(),
        &automerge::ActorId::random(),
    )
    .unwrap();
    let sources = area_doc
        .put_object(automerge::ROOT, "sources", ObjType::Map)
        .unwrap();
    for (id, name, deleted) in [("live", "bank.csv", false), ("gone", "old.txt", true)] {
        let entry = area_doc.put_object(&sources, id, ObjType::Map).unwrap();
        area_doc.put(&entry, KIND, "file").unwrap();
        area_doc.put(&entry, NAME, name).unwrap();
        area_doc.put(&entry, SORT, "a0").unwrap();
        area_doc.put(&entry, DELETED, deleted).unwrap();
        area_doc.put(&entry, "used:chart", page.as_str()).unwrap();
    }
    let legacy = MemoryStore::holding(vec![
        (
            Document::Workspace,
            store.chunks(&Document::Workspace).unwrap().concat(),
        ),
        (Document::Area(area.clone()), area_doc.save()),
        (
            Document::Page(page.clone()),
            store
                .chunks(&Document::Page(page.clone()))
                .unwrap()
                .concat(),
        ),
    ]);

    let mut opened = Workspace::open(legacy).unwrap();
    let listed = opened.sources(&area).unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(
        (listed[0].id.as_str(), listed[0].name.as_str()),
        ("live", "bank.csv")
    );
    assert_eq!(opened.search("bank", Found::Source, 10).unwrap().len(), 1);

    let mut store = opened.into_store();
    let migrated = model::load(
        &store
            .chunks(&Document::Area(area.clone()))
            .unwrap()
            .concat(),
        &automerge::ActorId::random(),
    )
    .unwrap();
    let map = model::child(&migrated, &automerge::ROOT, "sources").unwrap();
    let live = model::child(&migrated, &map, "live").unwrap();
    assert_eq!(model::string(&migrated, &live, NAME), None);
    let content = |store: &mut MemoryStore, id: &str| {
        model::load(
            &store
                .chunks(&Document::Source(crate::SourceId::stored(id)))
                .unwrap()
                .concat(),
            &automerge::ActorId::random(),
        )
        .unwrap()
    };
    let live_content = content(&mut store, "live");
    assert_eq!(
        model::string(&live_content, &automerge::ROOT, NAME).as_deref(),
        Some("bank.csv")
    );
    assert_eq!(
        model::string(&live_content, &automerge::ROOT, "used:chart").as_deref(),
        Some(page.as_str())
    );
    let gone = content(&mut store, "gone");
    assert_eq!(
        model::string(&gone, &automerge::ROOT, NAME).as_deref(),
        Some("old.txt")
    );

    let documents = [
        Document::Workspace,
        Document::Area(area.clone()),
        Document::Page(page.clone()),
        Document::Source(crate::SourceId::stored("live")),
        Document::Source(crate::SourceId::stored("gone")),
    ];
    let before: Vec<Vec<Vec<u8>>> = documents
        .iter()
        .map(|document| store.chunks(document).unwrap())
        .collect();
    store.drop_index();
    let reopened = Workspace::open(store).unwrap();
    let mut store = reopened.into_store();
    let after: Vec<Vec<Vec<u8>>> = documents
        .iter()
        .map(|document| store.chunks(document).unwrap())
        .collect();
    assert_eq!(before, after);
    assert_eq!(store.index_version().unwrap(), crate::INDEX_VERSION);
}

#[test]
fn a_workspace_from_before_the_link_list_gets_it_when_migrated() {
    let mut workspace = Workspace::create(PersonId::new("benni"), MemoryStore::default()).unwrap();
    let (area, _) = new_page(&mut workspace);
    let Created::Table(places) = created(
        &mut workspace,
        Mutation::CreateTable {
            area: area.clone(),
            name: "Places".into(),
        },
    ) else {
        panic!("a Table")
    };
    let Created::Table(trips) = created(
        &mut workspace,
        Mutation::CreateTable {
            area,
            name: "Trips".into(),
        },
    ) else {
        panic!("a Table")
    };
    let Created::Field(link) = created(
        &mut workspace,
        Mutation::AddField {
            block: trips.clone(),
            place: Place::Last,
            name: "Place".into(),
            kind: FieldKind::Link,
        },
    ) else {
        panic!("a Field")
    };
    apply(
        &mut workspace,
        Mutation::SetFieldLink {
            block: trips.clone(),
            field: link,
            table: Some(places.clone()),
        },
    )
    .unwrap();
    assert_eq!(
        workspace.link_dependents(&places).unwrap(),
        vec![trips.clone()]
    );

    workspace
        .doc(&Document::Workspace)
        .unwrap()
        .delete(ROOT, "linkers")
        .unwrap();
    assert!(workspace.link_dependents(&places).unwrap().is_empty());
    workspace.migrate_links().unwrap();
    assert_eq!(workspace.link_dependents(&places).unwrap(), [trips]);
}

#[test]
fn restoring_a_table_deleted_since_lists_it_as_linking_nowhere() {
    let mut workspace = Workspace::create(PersonId::new("benni"), MemoryStore::default()).unwrap();
    let (_, page) = new_page(&mut workspace);
    let Created::Block { block: places, .. } = created(
        &mut workspace,
        Mutation::AddDatabaseBlock {
            page: page.clone(),
            after: None,
            name: "Places".into(),
            layout: Layout::Table,
        },
    ) else {
        panic!("a Table")
    };
    let Created::Block { block: trips, .. } = created(
        &mut workspace,
        Mutation::AddDatabaseBlock {
            page: page.clone(),
            after: None,
            name: "Trips".into(),
            layout: Layout::Table,
        },
    ) else {
        panic!("a Table")
    };
    let Created::Field(link) = created(
        &mut workspace,
        Mutation::AddField {
            block: trips.clone(),
            place: Place::Last,
            name: "Place".into(),
            kind: FieldKind::Link,
        },
    ) else {
        panic!("a Field")
    };
    let linked = apply(
        &mut workspace,
        Mutation::SetFieldLink {
            block: trips.clone(),
            field: link,
            table: Some(places.clone()),
        },
    )
    .unwrap()
    .action;
    created(
        &mut workspace,
        Mutation::AddRow {
            block: trips.clone(),
            place: Place::Last,
            cells: Vec::new(),
        },
    );
    apply(&mut workspace, Mutation::DeleteTable { block: trips }).unwrap();

    workspace
        .restore(&Actor::Person(PersonId::new("benni")), &page, &linked)
        .unwrap();
    assert!(workspace.link_dependents(&places).unwrap().is_empty());
}

struct OldForm {
    store: MemoryStore,
    page: PageId,
    section: BlockId,
    expenses: BlockId,
    amount: FieldId,
    rent: RowId,
    formula: String,
}

fn old_form() -> OldForm {
    use automerge::ScalarValue;
    use automerge::marks::{ExpandMark, Mark};

    let mut workspace = Workspace::create(PersonId::new("benni"), MemoryStore::default()).unwrap();
    let (_, page) = new_page(&mut workspace);
    let Created::Block {
        block: expenses, ..
    } = created(
        &mut workspace,
        Mutation::AddDatabaseBlock {
            page: page.clone(),
            after: None,
            name: "Expenses".into(),
            layout: Layout::Table,
        },
    )
    else {
        panic!("a Table")
    };
    let Created::Field(amount) = created(
        &mut workspace,
        Mutation::AddField {
            block: expenses.clone(),
            place: Place::Last,
            name: "Amount".into(),
            kind: FieldKind::Number,
        },
    ) else {
        panic!("a Field")
    };
    let Created::Row(rent) = created(
        &mut workspace,
        Mutation::AddRow {
            block: expenses.clone(),
            place: Place::Last,
            cells: Vec::new(),
        },
    ) else {
        panic!("a row")
    };
    apply(
        &mut workspace,
        Mutation::SetCell {
            block: expenses.clone(),
            row: rent.clone(),
            field: amount.clone(),
            value: Cell::Number(900.0),
        },
    )
    .unwrap();
    let Created::Block { block: section, .. } = created(
        &mut workspace,
        Mutation::AddSection {
            page: page.clone(),
            after: None,
            text: "Spent: 900 total".into(),
        },
    ) else {
        panic!("a Section")
    };
    let formula = format!("SUM({{{expenses}.{amount}}})");
    let mut store = workspace.into_store();
    let mut doc = crate::model::load(
        &store
            .chunks(&Document::Page(page.clone()))
            .unwrap()
            .concat(),
        &automerge::ActorId::random(),
    )
    .unwrap();
    let text = crate::model::section_object(&doc, section.as_str()).unwrap();
    doc.mark(
        &text,
        Mark::new(
            "value".to_owned(),
            ScalarValue::Str(formula.clone().into()),
            8,
            11,
        ),
        ExpandMark::None,
    )
    .unwrap();
    store
        .migrate(&[Write::Replace {
            document: Document::Page(page.clone()),
            snapshot: doc.save(),
        }])
        .unwrap();
    OldForm {
        store,
        page,
        section,
        expenses,
        amount,
        rent,
        formula,
    }
}

fn value_marks<S: Store>(
    workspace: &mut Workspace<S>,
    page: &PageId,
    block: &BlockId,
) -> Vec<Vec<crate::TextMark>> {
    let paragraphs = workspace.section(page, block).unwrap().unwrap();
    paragraphs[0]
        .runs
        .iter()
        .filter(|run| run.text == "\u{fffc}")
        .map(|run| run.marks.clone())
        .collect()
}

#[test]
fn a_section_value_restored_in_its_old_form_is_migrated_and_follows_its_table() {
    let old = old_form();
    let mut workspace = Workspace::open(old.store).unwrap();
    let before_migration = apply(
        &mut workspace,
        Mutation::AddSection {
            page: old.page.clone(),
            after: None,
            text: "Later".into(),
        },
    )
    .unwrap()
    .action;
    let mut store = workspace.into_store();
    store.drop_index();
    let mut workspace = Workspace::open(store).unwrap();
    let value = vec![vec![crate::TextMark::Value {
        formula: old.formula.clone(),
        shown: "900".into(),
    }]];
    assert_eq!(value_marks(&mut workspace, &old.page, &old.section), value);

    workspace
        .restore(
            &Actor::Person(PersonId::new("benni")),
            &old.page,
            &before_migration,
        )
        .unwrap();
    assert_eq!(value_marks(&mut workspace, &old.page, &old.section), value);
    apply(
        &mut workspace,
        Mutation::SetCell {
            block: old.expenses,
            row: old.rent,
            field: old.amount,
            value: Cell::Number(50.0),
        },
    )
    .unwrap();
    assert_eq!(
        text_of(&mut workspace, &old.page, &old.section).as_deref(),
        Some("Spent: 50 total")
    );
}

#[test]
fn an_undo_that_brings_back_a_section_value_in_its_old_form_migrates_it_and_follows_its_table() {
    let old = old_form();
    let mut workspace = Workspace::open(old.store).unwrap();
    apply(
        &mut workspace,
        Mutation::EditSection {
            page: old.page.clone(),
            block: old.section.clone(),
            edits: vec![SectionEdit::Splice {
                at: 8,
                delete: 3,
                insert: String::new(),
            }],
        },
    )
    .unwrap();
    let mut store = workspace.into_store();
    store.drop_index();
    let mut workspace = Workspace::open(store).unwrap();
    workspace
        .undo(&Actor::Person(PersonId::new("benni")))
        .unwrap()
        .expect("an undo");
    assert_eq!(
        value_marks(&mut workspace, &old.page, &old.section),
        vec![vec![crate::TextMark::Value {
            formula: old.formula.clone(),
            shown: "900".into(),
        }]]
    );
    apply(
        &mut workspace,
        Mutation::SetCell {
            block: old.expenses.clone(),
            row: old.rent.clone(),
            field: old.amount.clone(),
            value: Cell::Number(50.0),
        },
    )
    .unwrap();
    assert_eq!(
        text_of(&mut workspace, &old.page, &old.section).as_deref(),
        Some("Spent: 50 total")
    );
}

fn unreadable_grants<S: Store>(workspace: &mut Workspace<S>, role: &RoleId, name: &str) {
    let doc = workspace.doc(&Document::Workspace).unwrap();
    let roles = crate::model::child(doc, &ROOT, "roles").unwrap();
    crate::model::insert_in(
        doc,
        &roles,
        role.as_str(),
        &[("name", name), ("grants", "not a list")],
    )
    .unwrap();
}

#[test]
fn a_role_whose_grants_cannot_be_decoded_grants_nothing() {
    let mut workspace = Workspace::create(PersonId::new("benni"), MemoryStore::default()).unwrap();
    let (area, _) = new_page(&mut workspace);
    let Created::Role(writer) = created(
        &mut workspace,
        Mutation::CreateRole {
            setup: RoleSetup {
                name: "Writer".into(),
                grants: vec![Grant {
                    target: Target::Workspace,
                    allows: Allows {
                        read: true,
                        apply: true,
                        ..Allows::default()
                    },
                }],
                sensitive: Sensitive::ALL.into(),
            },
        },
    ) else {
        panic!("a Role")
    };
    let templates = [
        (Template::CanManage, "Can manage"),
        (Template::CanEdit, "Can edit"),
        (Template::CanView, "Can view"),
    ];
    for (template, name) in templates {
        unreadable_grants(&mut workspace, &template.id(), name);
    }
    unreadable_grants(&mut workspace, &writer, "Writer");

    let listed = workspace.roles().unwrap();
    for role in templates
        .map(|(template, _)| template.id())
        .into_iter()
        .chain([writer])
    {
        let found = listed
            .iter()
            .find(|found| found.id == role)
            .expect("the Role is still listed");
        assert!(found.setup.grants.is_empty());
        assert_eq!(
            workspace.allows_area(&role, &area).unwrap(),
            Allows::default()
        );
    }
}

fn unknown_block<S: Store>(workspace: &mut Workspace<S>, page: &PageId, kind: &str) -> BlockId {
    let doc = workspace.page_doc(page).unwrap();
    let block = BlockId::new().unwrap();
    let view = ViewId::new().unwrap();
    let sort =
        crate::model::sort_after(&crate::model::sorted(doc, crate::model::VIEWS), None).unwrap();
    crate::model::insert(
        doc,
        crate::model::BLOCKS,
        block.as_str(),
        &[(crate::model::KIND, kind)],
    )
    .unwrap();
    crate::model::insert(
        doc,
        crate::model::VIEWS,
        view.as_str(),
        &[
            (crate::model::BLOCK, block.as_str()),
            (crate::model::SORT, &sort),
        ],
    )
    .unwrap();
    block
}

fn stored_kind<S: Store>(
    workspace: &mut Workspace<S>,
    page: &PageId,
    block: &BlockId,
) -> Option<String> {
    let doc = workspace.page_doc(page).unwrap();
    let entry = crate::model::live(doc, crate::model::BLOCKS, block.as_str())?;
    crate::model::string(doc, &entry, crate::model::KIND)
}

fn shown_kinds<S: Store>(workspace: &mut Workspace<S>, page: &PageId) -> Vec<BlockKind> {
    workspace
        .views(page, 0, usize::MAX)
        .unwrap()
        .into_iter()
        .map(|view| view.kind)
        .collect()
}

#[test]
fn an_unknown_block_keeps_its_kind_name_through_copies_templates_duplication_restore_and_undo() {
    let unknown = BlockKind::Unknown("future".into());
    let actor = Actor::Person(PersonId::new("benni"));
    let mut workspace = Workspace::create(PersonId::new("benni"), MemoryStore::default()).unwrap();
    let (area, page) = new_page(&mut workspace);
    let block = unknown_block(&mut workspace, &page, "future");
    let view = workspace
        .views(&page, 0, usize::MAX)
        .unwrap()
        .into_iter()
        .find(|view| view.block == block)
        .expect("the unknown Block has a View");
    assert_eq!(view.kind, unknown);

    let Created::Page(target) = created(
        &mut workspace,
        Mutation::CreatePage {
            area: area.clone(),
            parent: None,
            title: "Porto".into(),
        },
    ) else {
        panic!("a Page")
    };
    let Created::Block { block: copy, .. } = created(
        &mut workspace,
        Mutation::CopyBlock {
            page: target.clone(),
            after: None,
            source: page.clone(),
            view: view.id.clone(),
        },
    ) else {
        panic!("a Block")
    };
    assert_eq!(
        stored_kind(&mut workspace, &target, &copy).as_deref(),
        Some("future")
    );
    assert_eq!(shown_kinds(&mut workspace, &target), vec![unknown.clone()]);

    apply(
        &mut workspace,
        Mutation::InsertTemplate {
            page: target.clone(),
            after: None,
            template: page.clone(),
        },
    )
    .unwrap();
    assert_eq!(
        shown_kinds(&mut workspace, &target),
        vec![unknown.clone(); 2]
    );

    let duplicate = created(
        &mut workspace,
        Mutation::DuplicatePage {
            page: page.clone(),
            template: false,
        },
    );
    let Created::Page(copied_page) = duplicate else {
        panic!("a Page")
    };
    assert_eq!(
        shown_kinds(&mut workspace, &copied_page),
        vec![unknown.clone()]
    );

    let added = apply(
        &mut workspace,
        Mutation::AddSection {
            page: page.clone(),
            after: None,
            text: "Lisbon".into(),
        },
    )
    .unwrap()
    .action;
    let removed = view.id.clone();
    apply(
        &mut workspace,
        Mutation::RemoveView {
            page: page.clone(),
            view: removed,
        },
    )
    .unwrap();
    assert_eq!(shown_kinds(&mut workspace, &page), vec![BlockKind::Section]);
    workspace.undo(&actor).unwrap();
    assert!(shown_kinds(&mut workspace, &page).contains(&unknown));
    workspace.restore(&actor, &page, &added).unwrap();
    assert!(shown_kinds(&mut workspace, &page).contains(&unknown));
    assert_eq!(
        stored_kind(&mut workspace, &page, &block).as_deref(),
        Some("future")
    );
}

fn app_runtime_workspace() -> Workspace<MemoryStore> {
    let mut workspace = Workspace::create(PersonId::new("benni"), MemoryStore::default()).unwrap();
    set_app_runtime(&mut workspace);
    workspace
}

fn set_app_runtime<S: Store>(workspace: &mut Workspace<S>) {
    let program = std::env::current_exe()
        .unwrap()
        .parent()
        .and_then(std::path::Path::parent)
        .unwrap()
        .join("liquid-app-worker");
    let confinement = if cfg!(target_os = "macos") {
        liquid_app_runtime::Confinement::Seatbelt
    } else {
        liquid_app_runtime::Confinement::UnconfinedForTests
    };
    workspace.set_app_runtime(crate::AppRuntime {
        program,
        confinement,
    });
}

#[test]
fn two_replicas_that_each_apply_a_draft_keep_both_versions_numbered_by_time() {
    let mut workspace = app_runtime_workspace();
    let (_, page) = new_page(&mut workspace);
    let (app, _, _) = app_with_worker(&mut workspace, &page);
    let source = "import { app, query, action } from \"liquid:app\";\n\nexport default app({ tables: {}, queries: { ping: query(() => 1) }, actions: {} });\n";
    let base = saved(&mut workspace, &Document::App(app.clone()));
    let mut replicas = Vec::new();
    for (summary, text) in [("Says one", "one"), ("Says two", "two")] {
        replica_of(&mut workspace, &Document::App(app.clone()), &base);
        let edited = source.replace("() => 1", &format!("() => \"{text}\""));
        for mutation in [
            Mutation::SetAppDraftFile {
                page: page.clone(),
                block: app.clone(),
                path: "app.ts".into(),
                text: edited,
            },
            Mutation::SetAppDraftSummary {
                page: page.clone(),
                block: app.clone(),
                summary: summary.into(),
            },
            Mutation::SetAppDraftCheck {
                page: page.clone(),
                block: app.clone(),
                summary: "Checked".into(),
            },
            Mutation::ApplyAppDraft {
                page: page.clone(),
                block: app.clone(),
                number: 2,
                confirm: false,
            },
        ] {
            apply(&mut workspace, mutation).unwrap();
        }
        replicas.push(saved(&mut workspace, &Document::App(app.clone())));
    }
    let both = merged(&replicas[0], &replicas[1]);
    workspace
        .docs
        .get_mut(&Document::App(app.clone()))
        .unwrap()
        .doc = both;
    let (_, versions) = workspace.app_state(&page, &app).unwrap();
    assert_eq!(
        versions
            .iter()
            .map(|version| (version.number, version.summary.as_str()))
            .collect::<Vec<_>>(),
        [(1, "First version"), (2, "Says one"), (3, "Says two")]
    );
    assert_eq!(versions.iter().filter(|version| version.in_use).count(), 1);
}

#[test]
fn replicas_that_receive_the_same_drafts_in_opposite_orders_number_the_versions_the_same() {
    let mut base = app_runtime_workspace();
    let (_, page) = new_page(&mut base);
    let (app, _, _) = app_with_worker(&mut base, &page);
    let store = base.into_store();
    let source = "import { app, query, action } from \"liquid:app\";\n\nexport default app({ tables: {}, queries: { ping: query(() => 1) }, actions: {} });\n";
    let mut forks = Vec::new();
    for (summary, text) in [("Says one", "one"), ("Says two", "two")] {
        let mut fork = Workspace::open(store.clone()).unwrap();
        set_app_runtime(&mut fork);
        let edited = source.replace("() => 1", &format!("() => \"{text}\""));
        for mutation in [
            Mutation::SetAppDraftFile {
                page: page.clone(),
                block: app.clone(),
                path: "app.ts".into(),
                text: edited,
            },
            Mutation::SetAppDraftSummary {
                page: page.clone(),
                block: app.clone(),
                summary: summary.into(),
            },
            Mutation::SetAppDraftCheck {
                page: page.clone(),
                block: app.clone(),
                summary: "Checked".into(),
            },
            Mutation::ApplyAppDraft {
                page: page.clone(),
                block: app.clone(),
                number: 2,
                confirm: false,
            },
        ] {
            apply(&mut fork, mutation).unwrap();
        }
        let doc = saved(&mut fork, &Document::App(app.clone()));
        let mut store = fork.into_store();
        let action = store.history(None, 1).unwrap().remove(0);
        forks.push((store, action, doc));
    }
    let (mut first, first_action, first_doc) = forks.remove(0);
    let (mut second, second_action, second_doc) = forks.remove(0);
    let mut both = merged(&first_doc, &second_doc);
    let mut other = merged(&second_doc, &first_doc);
    for (store, action, snapshot) in [
        (&mut first, &second_action, both.save()),
        (&mut second, &first_action, other.save()),
    ] {
        store
            .commit(&Commit {
                action,
                writes: vec![Write::Replace {
                    document: Document::App(app.clone()),
                    snapshot,
                }],
                index: Vec::new(),
                redact: Vec::new(),
            })
            .unwrap();
    }
    let mut ordered = [
        (first_action.at, first_action.id.clone(), "Says one"),
        (second_action.at, second_action.id.clone(), "Says two"),
    ];
    ordered.sort_by(|left, right| (left.0, &left.1).cmp(&(right.0, &right.1)));
    let expected = vec![
        (1, "First version".to_owned()),
        (2, ordered[0].2.to_owned()),
        (3, ordered[1].2.to_owned()),
    ];
    for store in [first, second] {
        let mut replica = Workspace::open(store).unwrap();
        let (_, versions) = replica.app_state(&page, &app).unwrap();
        assert_eq!(
            versions
                .iter()
                .map(|version| (version.number, version.summary.clone()))
                .collect::<Vec<_>>(),
            expected
        );
    }
}

fn owner_call() -> crate::AppCall {
    crate::AppCall {
        actor: Actor::Person(PersonId::new("benni")),
        permission: crate::Permission::Owner,
        origin: Origin::Ui,
    }
}

fn app_with_worker<S: Store>(
    workspace: &mut Workspace<S>,
    page: &PageId,
) -> (BlockId, ActionId, ViewId) {
    let source = "import { app, query } from \"liquid:app\";\n\nexport default app({ tables: {}, queries: { ping: query(() => 1) }, actions: {} });\n";
    let files = std::collections::BTreeMap::from([("app.ts".to_owned(), source.to_owned())]);
    let applied = apply(
        workspace,
        Mutation::CreateApp {
            page: page.clone(),
            after: None,
            name: String::new(),
            entry: "app.ts".into(),
            files,
        },
    )
    .unwrap();
    let Some(Created::Block { block, view }) = applied.created else {
        panic!("an App Block")
    };
    workspace
        .run_query(page, &block, &owner_call(), "ping")
        .unwrap();
    assert!(workspace.app_hosts.contains_key(&block));
    (block, applied.action, view)
}

#[test]
fn an_app_keeps_one_worker_process_across_calls_and_releases_it_when_its_block_goes() {
    let mut workspace = app_runtime_workspace();
    let (_, page) = new_page(&mut workspace);
    let (app, _, view) = app_with_worker(&mut workspace, &page);
    let pid = workspace.app_hosts[&app].worker.pid();
    workspace
        .run_query(&page, &app, &owner_call(), "ping")
        .unwrap();
    assert_eq!(workspace.app_hosts[&app].worker.pid(), pid);
    apply(
        &mut workspace,
        Mutation::RemoveViews {
            page,
            first: view.clone(),
            last: view,
        },
    )
    .unwrap();
    assert!(!workspace.app_hosts.contains_key(&app));
}

#[test]
fn an_app_worker_is_released_when_its_page_is_deleted() {
    let mut workspace = app_runtime_workspace();
    let (_, page) = new_page(&mut workspace);
    let (app, _, _) = app_with_worker(&mut workspace, &page);
    apply(&mut workspace, Mutation::DeletePage { page }).unwrap();
    assert!(!workspace.app_hosts.contains_key(&app));
}

#[test]
fn an_app_worker_is_released_when_undo_or_revert_removes_its_block() {
    let mut workspace = app_runtime_workspace();
    let (_, page) = new_page(&mut workspace);
    let actor = Actor::Person(PersonId::new("benni"));
    let (undone, _, _) = app_with_worker(&mut workspace, &page);
    workspace.undo(&actor).unwrap();
    assert!(!workspace.app_hosts.contains_key(&undone));
    let (reverted, action, _) = app_with_worker(&mut workspace, &page);
    workspace.revert(&actor, &[action]).unwrap();
    assert!(!workspace.app_hosts.contains_key(&reverted));
}

#[test]
fn a_query_lease_keeps_its_warm_worker_over_a_duplicate_started_while_it_was_out() {
    let mut workspace = app_runtime_workspace();
    let (_, page) = new_page(&mut workspace);
    let (app, _, _) = app_with_worker(&mut workspace, &page);
    let mut first = workspace
        .lease_query(&page, &app, &owner_call(), "ping", serde_json::Value::Null)
        .unwrap();
    let mut first_worker = first.prepare().unwrap();
    let warm = first_worker.pid();
    let mut second = workspace
        .lease_query(&page, &app, &owner_call(), "ping", serde_json::Value::Null)
        .unwrap();
    let mut second_worker = second.prepare().unwrap();
    assert_ne!(second_worker.pid(), warm);
    let second_outcome = second_worker.call("queries.ping", &[]);
    workspace
        .finish_query(second, Some(second_worker), second_outcome)
        .unwrap();
    let first_outcome = first_worker.call("queries.ping", &[]);
    workspace
        .finish_query(first, Some(first_worker), first_outcome)
        .unwrap();
    assert_eq!(workspace.app_hosts[&app].worker.pid(), warm);
}

#[test]
fn a_query_finished_after_its_app_was_released_does_not_host_it_again() {
    let mut workspace = app_runtime_workspace();
    let (_, page) = new_page(&mut workspace);
    let (app, _, _) = app_with_worker(&mut workspace, &page);
    let mut lease = workspace
        .lease_query(&page, &app, &owner_call(), "ping", serde_json::Value::Null)
        .unwrap();
    let mut worker = lease.prepare().unwrap();
    let outcome = worker.call("queries.ping", &[]);
    workspace.release_app(&app);
    workspace
        .finish_query(lease, Some(worker), outcome)
        .unwrap();
    assert!(!workspace.app_hosts.contains_key(&app));
}

#[test]
fn a_query_finished_after_its_app_view_was_removed_does_not_host_it_again() {
    let mut workspace = app_runtime_workspace();
    let (_, page) = new_page(&mut workspace);
    let (app, _, view) = app_with_worker(&mut workspace, &page);
    let mut lease = workspace
        .lease_query(&page, &app, &owner_call(), "ping", serde_json::Value::Null)
        .unwrap();
    let mut worker = lease.prepare().unwrap();
    let outcome = worker.call("queries.ping", &[]);
    apply(
        &mut workspace,
        Mutation::RemoveViews {
            page: page.clone(),
            first: view.clone(),
            last: view,
        },
    )
    .unwrap();
    workspace
        .finish_query(lease, Some(worker), outcome)
        .unwrap();
    assert!(!workspace.app_hosts.contains_key(&app));
}

const LINKED: &str = "import { app, table, text, link, connection } from \"liquid:app\";\n\nconst habits = table(\"Habits\", { name: text(), goal: link({ name: \"Goals\" }) });\nconst goals = table(\"Goals\", { title: text(), habit: link({ name: \"Habits\" }) });\n\nexport default app({ tables: { habits, goals }, connections: { tasks: connection() }, queries: {}, actions: {} });\n";

fn owned_named<S: Store>(workspace: &mut Workspace<S>, app: &BlockId, name: &str) -> BlockId {
    workspace
        .owned_tables(app)
        .unwrap()
        .into_iter()
        .find(|(_, known)| known == name)
        .map(|(table, _)| table)
        .unwrap()
}

fn link_of<S: Store>(
    workspace: &mut Workspace<S>,
    table: &BlockId,
    field: &str,
) -> Option<BlockId> {
    workspace
        .database(table)
        .unwrap()
        .unwrap()
        .fields
        .into_iter()
        .find(|known| known.name == field)
        .unwrap()
        .link
}

#[test]
fn duplicating_an_app_points_its_tables_links_and_connections_at_the_copies() {
    let mut workspace = app_runtime_workspace();
    let (_, page) = new_page(&mut workspace);
    let Created::Block { block: app, view } = created(
        &mut workspace,
        Mutation::CreateApp {
            page: page.clone(),
            after: None,
            name: String::new(),
            entry: "app.ts".into(),
            files: std::collections::BTreeMap::from([("app.ts".to_owned(), LINKED.to_owned())]),
        },
    ) else {
        panic!("an App Block")
    };
    let habits = owned_named(&mut workspace, &app, "Habits");
    let goals = owned_named(&mut workspace, &app, "Goals");
    apply(
        &mut workspace,
        Mutation::BindAppConnection {
            page: page.clone(),
            block: app.clone(),
            alias: "tasks".into(),
            table: habits.clone(),
        },
    )
    .unwrap();
    let shown = workspace.views(&page, 0, usize::MAX).unwrap()[0].id.clone();
    let Created::Block { block: copy, .. } = created(
        &mut workspace,
        Mutation::CopyBlock {
            page: page.clone(),
            after: Some(view),
            source: page.clone(),
            view: shown,
        },
    ) else {
        panic!("a copied App Block")
    };
    let habits_copy = owned_named(&mut workspace, &copy, "Habits");
    let goals_copy = owned_named(&mut workspace, &copy, "Goals");
    assert_eq!(
        link_of(&mut workspace, &habits, "goal"),
        Some(goals.clone())
    );
    assert_eq!(
        link_of(&mut workspace, &habits_copy, "goal"),
        Some(goals_copy.clone())
    );
    assert_eq!(
        link_of(&mut workspace, &goals_copy, "habit"),
        Some(habits_copy.clone())
    );
    assert_eq!(
        workspace.link_dependents(&goals_copy).unwrap(),
        std::slice::from_ref(&habits_copy)
    );
    assert_eq!(
        workspace.link_dependents(&habits_copy).unwrap(),
        std::slice::from_ref(&goals_copy)
    );
    assert_eq!(
        workspace.link_dependents(&goals).unwrap(),
        std::slice::from_ref(&habits)
    );
    assert_eq!(
        workspace.link_dependents(&habits).unwrap(),
        std::slice::from_ref(&goals)
    );
    let connections = workspace.app_summary(&page, &copy).unwrap().connections;
    assert_eq!(connections[0].table, Some(habits_copy));
}

fn stored_proposals(workspace: &mut Workspace<MemoryStore>) -> Vec<(bool, String, String, String)> {
    let doc = workspace.doc(&Document::Workspace).unwrap();
    let Some(map) = crate::model::child(doc, &ROOT, "proposals") else {
        return Vec::new();
    };
    let keys: Vec<String> = doc
        .map_range(&map, ..)
        .map(|item| item.key.to_string())
        .collect();
    keys.iter()
        .map(|key| {
            let entry = crate::model::child(doc, &map, key).unwrap();
            (
                crate::model::deleted(doc, &entry),
                crate::model::string(doc, &entry, "actor").unwrap_or_default(),
                crate::model::string(doc, &entry, "description").unwrap_or_default(),
                crate::model::string(doc, &entry, "mutation").unwrap_or_default(),
            )
        })
        .collect()
}

fn proposed_rename(workspace: &mut Workspace<MemoryStore>) -> (PageId, ProposalId) {
    let (_, page) = new_page(workspace);
    let applied = workspace
        .propose(
            Actor::Person(PersonId::new("benni")),
            Origin::Ui,
            Permission::Owner,
            Mutation::RenamePage {
                page: page.clone(),
                title: "Secret plan".into(),
            },
        )
        .unwrap();
    let Some(Created::Proposal(proposal)) = applied.created else {
        panic!("a Proposal")
    };
    (page, proposal)
}

#[test]
fn a_decided_proposal_keeps_no_content_of_its_change_only_a_deleted_entry() {
    type Decide = fn(&mut Workspace<MemoryStore>);
    let cases: [(&str, Decide); 3] = [
        ("approved", |workspace| {
            let (_, proposal) = proposed_rename(workspace);
            workspace
                .approve(
                    &Actor::Person(PersonId::new("benni")),
                    &Permission::Owner,
                    &proposal,
                )
                .unwrap();
        }),
        ("denied", |workspace| {
            let (_, proposal) = proposed_rename(workspace);
            workspace
                .deny(
                    &Actor::Person(PersonId::new("benni")),
                    &Permission::Owner,
                    &proposal,
                )
                .unwrap();
        }),
        ("forgotten with its page", |workspace| {
            let (page, _) = proposed_rename(workspace);
            apply(workspace, Mutation::DeletePage { page: page.clone() }).unwrap();
            workspace
                .purge(&Actor::Person(PersonId::new("benni")), &Purge::Page(page))
                .unwrap();
        }),
    ];
    for (decision, decide) in cases {
        let mut workspace =
            Workspace::create(PersonId::new("benni"), MemoryStore::default()).unwrap();
        decide(&mut workspace);
        assert_eq!(
            stored_proposals(&mut workspace),
            [(true, String::new(), String::new(), String::new())],
            "a {decision} proposal keeps none of its content"
        );
    }
}

fn apply_as(
    workspace: &mut Workspace<MemoryStore>,
    actor: &Actor,
    mutation: Mutation,
) -> Result<(), Error> {
    workspace
        .apply(Request {
            actor: actor.clone(),
            origin: Origin::Cli,
            mutation,
        })
        .map(drop)
}

#[test]
fn an_agent_never_changes_history_or_an_app_version_directly_or_through_a_proposal() {
    let mut workspace = Workspace::create(PersonId::new("benni"), MemoryStore::default()).unwrap();
    apply(
        &mut workspace,
        Mutation::AllowAgentGrant {
            thread: "t1".into(),
            profile: AgentProfileId::new("scribe"),
            role: Template::CanManage.id(),
            area: None,
            expires: None,
        },
    )
    .unwrap();
    let agent = Actor::Agent {
        profile: AgentProfileId::new("scribe"),
        for_person: PersonId::new("benni"),
        thread: "t1".into(),
    };
    let page = PageId::stored(&"a".repeat(32));
    let app = BlockId::stored(&"b".repeat(32));
    let action = ActionId::new().unwrap();
    let apply_version = Mutation::ApplyAppDraft {
        page: page.clone(),
        block: app.clone(),
        number: 2,
        confirm: true,
    };
    let restore_version = Mutation::RestoreAppVersion {
        page: page.clone(),
        block: app.clone(),
        number: 1,
        confirm: true,
    };
    let as_agent = Permission::Agent {
        role: Template::CanManage.id(),
        grant_role: Template::CanManage.id(),
        area: None,
    };
    let attempts = [
        ("undo", workspace.undo(&agent).map(drop)),
        ("redo", workspace.redo(&agent).map(drop)),
        (
            "revert",
            workspace
                .revert(&agent, std::slice::from_ref(&action))
                .map(drop),
        ),
        (
            "restore a Page",
            workspace.restore(&agent, &page, &action).map(drop),
        ),
        (
            "delete for good",
            workspace
                .purge(&agent, &Purge::Page(page.clone()))
                .map(drop),
        ),
        (
            "apply an App version",
            apply_as(&mut workspace, &agent, apply_version.clone()),
        ),
        (
            "restore an App version",
            apply_as(&mut workspace, &agent, restore_version.clone()),
        ),
        (
            "propose an App version",
            workspace
                .propose_staged(
                    agent.clone(),
                    Origin::Cli,
                    as_agent.clone(),
                    vec![crate::proposal::Staged::of(apply_version.clone())],
                    None,
                )
                .map(drop),
        ),
        (
            "propose a run that restores an App version",
            workspace
                .propose_staged(
                    agent.clone(),
                    Origin::Cli,
                    as_agent,
                    vec![crate::proposal::Staged::of(restore_version)],
                    Some((app, "run".into())),
                )
                .map(drop),
        ),
    ];
    for (name, attempt) in attempts {
        assert_eq!(
            attempt,
            Err(Error::NotAllowed),
            "{name} is refused to an agent"
        );
    }
    assert!(workspace.proposals().unwrap().is_empty());
}
