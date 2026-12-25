use automerge::transaction::Transactable;
use automerge::{AutoCommit, ROOT, ReadDoc};

use crate::{
    Action, ActionId, Actor, AgentProfileId, Applied, AreaId, AttachmentId, BlockId, BlockKind,
    Commit, Created, Document, Error, FieldId, FieldKind, Found, Layout, MemoryStore, Mutation,
    Origin, PageId, Permission, PersonId, Place, Purge, Request, Store, ViewId, Workspace,
};
use crate::{Allows, Grant, MAX_GRANTS, RoleId, RoleSetup, Sensitive, Target, Template};

mod page_edit;
mod proposed;

thread_local! {
    static WORK: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

pub(crate) fn worked(steps: usize) {
    WORK.set(WORK.get() + steps);
}

fn work_of<T>(run: impl FnOnce() -> T) -> (T, usize) {
    WORK.set(0);
    (run(), WORK.get())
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

fn new_page_document() -> AutoCommit {
    crate::root_map::document(crate::root_map::PAGE, &automerge::ActorId::random())
}

fn new_page<S: Store>(workspace: &mut Workspace<S>) -> (AreaId, PageId) {
    let Created::Area(area) = created(
        workspace,
        Mutation::CreateArea {
            id: None,
            name: "Trips".into(),
        },
    ) else {
        panic!("an area")
    };
    let Created::Page(page) = created(
        workspace,
        Mutation::CreatePage {
            table: None,
            id: None,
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
            id: None,
            page: page.clone(),
            after,
            text: text.into(),
        },
    ) else {
        panic!("a Section")
    };
    (block, view)
}

fn run_apps<S: Store>(workspace: &mut Workspace<S>) {
    workspace.set_app_runtime(crate::AppRuntime {
        program: worker::worker_program(),
        confinement: worker::confinement(),
    });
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

mod agent_link;
#[path = "../tests/common/before.rs"]
mod before;
mod commands;
mod comments;
mod damaged;
mod denied_files;
mod file_reads;
mod fill_model;
mod forked_undo;
mod growing_markdown;
mod history_entries;
mod holders;
mod mention;
mod moved_rows;
mod moving_dates;
mod order_key;
mod past;
mod people_moves;
mod people_work;
mod references;
mod review_marks;
mod review_reads;
mod root_map;
mod search;
mod sorted_reads;
mod start;
mod table_index;
mod table_reads;
mod template;
mod tidy;
mod told_names;
mod typing;
mod typing_fill;
mod typing_rows;
mod value_links;
mod wander;
#[path = "../tests/common/worker.rs"]
mod worker;

#[derive(Default)]
struct Flaky {
    inner: MemoryStore,
    failing: bool,
    writes_left: Option<usize>,
    failing_once: bool,
    read_fails_in: Option<usize>,
    index_failing: bool,
    indexed_failing: bool,
    history_failing: bool,
    device_failing: bool,
    unreadable: Option<Document>,
    unreadable_once: Option<Document>,
    discarded: Vec<String>,
    written_index: Vec<crate::IndexWrite>,
    actions_read: usize,
    actions_found: Vec<ActionId>,
    targeted: usize,
    chunk_reads: usize,
    kept_asked: Vec<String>,
    migrated: usize,
    texts_read: usize,
    crowd: Option<(usize, BlockId)>,
}

impl Flaky {
    fn read(&mut self) -> Result<(), Error> {
        let Some(left) = &mut self.read_fails_in else {
            return Ok(());
        };
        if *left > 0 {
            *left -= 1;
            return Ok(());
        }
        self.read_fails_in = None;
        Err(Error::Storage("a read failed".into()))
    }

    fn write(&mut self) -> Result<(), Error> {
        if std::mem::take(&mut self.failing_once) {
            return Err(Error::Storage("disk busy".into()));
        }
        match &mut self.writes_left {
            Some(0) => Err(Error::Storage("disk full".into())),
            Some(left) => {
                *left -= 1;
                Ok(())
            }
            None => Ok(()),
        }
    }
}

impl Store for Flaky {
    fn chunks(&mut self, document: &Document) -> Result<Vec<Vec<u8>>, Error> {
        self.chunk_reads += 1;
        self.read()?;
        let once = self.unreadable_once.take_if(|known| known == document);
        if once.is_some() || self.unreadable.as_ref() == Some(document) {
            return Err(Error::Storage("unreadable".into()));
        }
        self.inner.chunks(document)
    }

    fn commit(&mut self, commit: &Commit<'_>) -> Result<(), Error> {
        if self.failing {
            return Err(Error::Storage("disk full".into()));
        }
        self.write()?;
        self.written_index.extend(commit.index.iter().cloned());
        self.inner.commit(commit)
    }

    fn clear_log(&mut self) -> Result<(), Error> {
        self.write()?;
        self.inner.clear_log()
    }

    fn write_indexed(
        &mut self,
        writes: &[crate::Write],
        index: &[crate::IndexWrite],
    ) -> Result<(), Error> {
        if self.index_failing && !index.is_empty() {
            return Err(Error::Storage("disk full".into()));
        }
        self.write()?;
        self.migrated += 1;
        self.inner.write_indexed(writes, index)
    }

    fn replace(
        &mut self,
        document: &Document,
        chunks: &[Vec<u8>],
        snapshot: Vec<u8>,
    ) -> Result<Option<usize>, Error> {
        self.write()?;
        self.inner.replace(document, chunks, snapshot)
    }

    fn loose(&mut self) -> Result<Vec<Document>, Error> {
        self.inner.loose()
    }

    fn tidy(&mut self) -> Result<bool, Error> {
        self.write()?;
        self.inner.tidy()
    }

    fn history(&mut self, before: Option<&ActionId>, limit: usize) -> Result<Vec<Action>, Error> {
        self.read()?;
        let read = self.inner.history(before, limit)?;
        self.actions_read += read.len();
        Ok(read)
    }

    fn action(&mut self, id: &ActionId) -> Result<Option<Action>, Error> {
        self.actions_found.push(id.clone());
        self.read()?;
        self.inner.action(id)
    }

    fn actions(&mut self, ids: &[ActionId]) -> Result<Vec<Action>, Error> {
        self.read()?;
        let read = self.inner.actions(ids)?;
        self.actions_read += read.len();
        Ok(read)
    }

    fn targeting(&mut self, ids: &[ActionId]) -> Result<Vec<Action>, Error> {
        self.read()?;
        self.targeted += 1;
        let read = self.inner.targeting(ids)?;
        self.actions_read += read.len();
        Ok(read)
    }

    fn review_ids(&mut self) -> Result<Vec<ActionId>, Error> {
        self.read()?;
        self.inner.review_ids()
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
        self.read()?;
        let read = self.inner.history_of(documents, before, limit)?;
        self.actions_read += read.len();
        Ok(read)
    }

    fn newest_of(
        &mut self,
        documents: &[Document],
        before: &ActionId,
    ) -> Result<Vec<(Document, Action)>, Error> {
        if self.history_failing {
            return Err(Error::Storage("disk full".into()));
        }
        let read = self.inner.newest_of(documents, before)?;
        self.actions_read += read.len();
        Ok(read)
    }

    fn history_strict(
        &mut self,
        documents: Option<&[Document]>,
        before: Option<&ActionId>,
        limit: usize,
    ) -> Result<Vec<Action>, Error> {
        match documents {
            None => self.history(before, limit),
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
        self.write()?;
        self.inner.put_part(upload, index, bytes)
    }

    fn finish_upload(
        &mut self,
        upload: &str,
        attachment: &AttachmentId,
        size: u64,
        parts: u64,
    ) -> Result<(), Error> {
        self.write()?;
        self.inner.finish_upload(upload, attachment, size, parts)
    }

    fn discard_upload(&mut self, upload: &str) -> Result<(), Error> {
        self.discarded.push(upload.to_string());
        self.write()?;
        self.inner.discard_upload(upload)
    }

    fn forget(&mut self, attachment: &AttachmentId) -> Result<(), Error> {
        self.write()?;
        self.inner.forget(attachment)
    }

    fn attachment_size(&mut self, attachment: &AttachmentId) -> Result<Option<u64>, Error> {
        self.inner.attachment_size(attachment)
    }

    fn part(&mut self, attachment: &AttachmentId, index: u64) -> Result<Option<Vec<u8>>, Error> {
        self.inner.part(attachment, index)
    }

    fn remembered(&mut self, key: &str) -> Result<Option<String>, Error> {
        if self.device_failing {
            return Err(Error::Storage("disk full".into()));
        }
        self.inner.remembered(key)
    }

    fn remembered_under(&mut self, prefix: &str) -> Result<Vec<(String, String)>, Error> {
        self.inner.remembered_under(prefix)
    }

    fn remember(&mut self, key: &str, value: Option<&str>, most: usize) -> Result<(), Error> {
        self.write()?;
        self.inner.remember(key, value, most)
    }

    fn kept(&mut self, kind: crate::KeptKind, id: &str) -> Result<Option<String>, Error> {
        if self.device_failing {
            return Err(Error::Storage("disk full".into()));
        }
        self.read()?;
        self.inner.kept(kind, id)
    }

    fn kept_under(
        &mut self,
        kind: crate::KeptKind,
        prefix: &str,
    ) -> Result<Vec<(String, String)>, Error> {
        if kind == crate::KeptKind::Run {
            self.kept_asked.push(prefix.to_owned());
        }
        if self.device_failing {
            return Err(Error::Storage("disk full".into()));
        }
        self.inner.kept_under(kind, prefix)
    }

    fn keeps_under(&mut self, kind: crate::KeptKind, prefix: &str) -> Result<bool, Error> {
        if kind == crate::KeptKind::Run {
            self.kept_asked.push(prefix.to_owned());
        }
        if self.device_failing {
            return Err(Error::Storage("disk full".into()));
        }
        self.inner.keeps_under(kind, prefix)
    }

    fn source_path(&mut self, source: &crate::SourceId) -> Result<Option<String>, Error> {
        self.inner.source_path(source)
    }

    fn locate(&mut self, source: &crate::SourceId, path: &str) -> Result<(), Error> {
        self.write()?;
        self.inner.locate(source, path)
    }

    fn read_through(&mut self, source: &crate::SourceId) -> Result<Option<String>, Error> {
        self.inner.read_through(source)
    }

    fn set_read_through(
        &mut self,
        source: &crate::SourceId,
        host: Option<&str>,
    ) -> Result<(), Error> {
        self.write()?;
        self.inner.set_read_through(source, host)
    }

    fn index(&mut self, writes: &[crate::IndexWrite], version: Option<u32>) -> Result<(), Error> {
        if self.index_failing {
            return Err(Error::Storage("disk full".into()));
        }
        self.write()?;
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

    fn indexed_of(&mut self, found: Found) -> Result<Vec<(String, Option<crate::PageId>)>, Error> {
        self.inner.indexed_of(found)
    }

    fn matched(
        &mut self,
        words: &[String],
        kinds: &[Found],
        limit: usize,
    ) -> Result<Vec<(Found, crate::IndexMatch)>, Error> {
        self.inner.matched(words, kinds, limit)
    }

    fn every_match(
        &mut self,
        words: &[String],
        found: Found,
    ) -> Result<Vec<crate::IndexMatch>, Error> {
        let mut hits = Vec::new();
        if let Some((many, table)) = &self.crowd {
            hits.extend((0..*many).map(|at| crate::IndexMatch {
                id: format!("{at:032x}"),
                page: PageId::parse(&format!("{at:032x}")),
                table: Some(table.clone()),
            }));
        }
        hits.extend(self.inner.every_match(words, found)?);
        Ok(hits)
    }

    fn matched_text(
        &mut self,
        words: &[String],
        found: Found,
        id: &str,
    ) -> Result<Option<String>, Error> {
        self.texts_read += 1;
        self.inner.matched_text(words, found, id)
    }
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
fn a_write_that_joins_sections_on_a_page_whose_area_cannot_be_read_is_rolled_back() {
    let mut workspace = Workspace::create(PersonId::new("benni"), Flaky::default()).unwrap();
    let (area, page) = new_page(&mut workspace);
    let (_, above) = add_text(&mut workspace, &page, None, "Alfama");
    let table = Mutation::AddDatabaseBlock {
        id: None,
        page: page.clone(),
        after: Some(above),
        name: "Costs".into(),
        layout: Layout::Table,
    };
    let Created::Block { block: table, view } = created(&mut workspace, table) else {
        panic!("a Table")
    };
    add_text(&mut workspace, &page, Some(view), "Belem");
    let mut store = workspace.into_store();
    store.unreadable = Some(Document::Area(area));
    let mut workspace = Workspace::open(store).unwrap();
    let delete = Mutation::DeleteTable { block: table };
    assert_eq!(
        apply(&mut workspace, delete.clone()),
        Err(Error::Storage("unreadable".into()))
    );
    let shown = |workspace: &mut Workspace<Flaky>| {
        let views = workspace.views(&page, 0, usize::MAX).unwrap();
        views.len()
    };
    assert_eq!(shown(&mut workspace), 3);
    workspace.store.unreadable = None;
    apply(&mut workspace, delete).unwrap();
    assert_eq!(shown(&mut workspace), 1);
    let hits = workspace.search("Belem", Found::Text, 10).unwrap();
    assert_eq!(hits.len(), 1);
}

#[test]
fn an_undo_past_many_steps_without_effect_reads_the_history_once() {
    let owner = Actor::Person(PersonId::new("benni"));
    let mut workspace = Workspace::create(PersonId::new("benni"), Flaky::default()).unwrap();
    let (_, page) = new_page(&mut workspace);
    let (block, _) = add_text(&mut workspace, &page, None, "one");
    let edit = |edit| Mutation::EditSection {
        page: page.clone(),
        block: block.clone(),
        edits: vec![edit],
    };
    for number in 0..150 {
        let link = crate::SectionEdit::Mark {
            start: 1,
            end: 4,
            mark: crate::TextMark::Link(format!("https://{number}.example")),
        };
        apply(&mut workspace, edit(link)).unwrap();
    }
    let clear = Request {
        actor: owner.clone(),
        origin: Origin::Cli,
        mutation: edit(crate::SectionEdit::Splice {
            at: 1,
            delete: 3,
            insert: String::new(),
        }),
    };
    workspace.apply(clear).unwrap();
    let all = workspace.history(None, 1_000).unwrap().len();
    workspace.store.actions_read = 0;
    workspace.undo(&owner).unwrap().unwrap();
    assert_eq!(workspace.section(&page, &block).unwrap(), None);
    let read = workspace.store.actions_read;
    assert!(read <= all, "{read} of {all}");
}

#[test]
fn a_cell_and_the_mark_beside_it_stay_together_when_one_of_them_was_changed_since() {
    let owner = Actor::Person(PersonId::new("benni"));
    let mut workspace = Workspace::create(PersonId::new("benni"), MemoryStore::default()).unwrap();
    let (_, page) = new_page(&mut workspace);
    let table = Mutation::AddDatabaseBlock {
        id: None,
        page,
        after: None,
        name: "Costs".into(),
        layout: Layout::Table,
    };
    let Created::Block { block: table, .. } = created(&mut workspace, table) else {
        panic!("a Table")
    };
    let fields = ["One", "Two", "Three"].map(|name| {
        let add = Mutation::AddField {
            block: table.clone(),
            place: Place::Last,
            name: name.into(),
            kind: FieldKind::Checkbox,
        };
        let Created::Field(field) = created(&mut workspace, add) else {
            panic!("a field")
        };
        field
    });
    let add = Mutation::AddRow {
        block: table.clone(),
        place: Place::Last,
        cells: Vec::new(),
    };
    let Created::Row(row) = created(&mut workspace, add) else {
        panic!("a row")
    };
    let document = Document::Table(table.clone());
    let entry = |workspace: &mut Workspace<MemoryStore>| {
        let doc = workspace.doc(&document).unwrap();
        let path = ["blocks", table.as_str(), "rows", row.as_str()];
        let mut path = path.iter();
        path.try_fold(ROOT, |map, key| crate::model::child(doc, &map, key))
            .unwrap()
    };
    let mark = |field: &crate::FieldId| format!("ai.{field}");
    let set = |field: &crate::FieldId, value| Mutation::SetCell {
        block: table.clone(),
        row: row.clone(),
        field: field.clone(),
        value: crate::Cell::Checkbox(value),
    };
    let mut run = fields
        .each_ref()
        .map(|field| apply(&mut workspace, set(field, true)).unwrap().action)
        .to_vec();
    let held = entry(&mut workspace);
    let doc = workspace.doc(&document).unwrap();
    for field in &fields {
        doc.put(&held, mark(field), "made").unwrap();
    }
    let add = Mutation::AddField {
        block: table.clone(),
        place: Place::Last,
        name: "Note".into(),
        kind: FieldKind::Text,
    };
    run.push(apply(&mut workspace, add).unwrap().action);
    let doc = workspace.doc(&document).unwrap();
    let cells = crate::model::child(doc, &held, "cells").unwrap();
    doc.put(&cells, fields[0].as_str(), false).unwrap();
    doc.delete(&held, mark(&fields[1])).unwrap();
    let add = Mutation::AddRow {
        block: table.clone(),
        place: Place::Last,
        cells: Vec::new(),
    };
    apply(&mut workspace, add).unwrap();
    let reverted = workspace.revert(&owner, &run).unwrap();
    assert_eq!(reverted.left.cells, 2);
    let held = entry(&mut workspace);
    let doc = workspace.doc(&document).unwrap();
    let marked = fields
        .each_ref()
        .map(|field| crate::model::string(doc, &held, &mark(field)).is_some());
    assert_eq!(marked, [true, false, false]);
    let database = workspace.rows(&table, &row_query()).unwrap();
    let shown = fields
        .each_ref()
        .map(|field| database.rows[0].cell(field).cloned());
    assert_eq!(
        shown,
        [
            Some(crate::Cell::Checkbox(false)),
            Some(crate::Cell::Checkbox(true)),
            None
        ]
    );
}

#[test]
fn a_restore_that_fails_after_its_patches_leaves_the_page_as_it_was() {
    let mut workspace = Workspace::create(PersonId::new("benni"), Flaky::default()).unwrap();
    let (_, page) = new_page(&mut workspace);
    let point = apply(
        &mut workspace,
        Mutation::AddSection {
            id: None,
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
fn an_area_that_cannot_be_read_for_a_moment_loses_no_page() {
    let mut workspace = Workspace::create(PersonId::new("benni"), Flaky::default()).unwrap();
    let (area, page) = new_page(&mut workspace);
    let within = Document::Area(area.clone());
    workspace.docs.remove(&within);
    workspace.store.unreadable_once = Some(within.clone());
    assert_eq!(workspace.area_of(&page), Ok(area));
    apply(&mut workspace, Mutation::DeletePage { page: page.clone() }).unwrap();
    workspace.docs.remove(&within);
    workspace.store.unreadable_once = Some(within);
    assert_eq!(workspace.area_of(&page), Err(Error::NotFound));
}

#[test]
fn an_unreadable_area_does_not_hide_a_page_in_another_area() {
    let mut workspace = Workspace::create(PersonId::new("benni"), MemoryStore::default()).unwrap();
    let (broken, _) = new_page(&mut workspace);
    let Created::Area(area) = created(
        &mut workspace,
        Mutation::CreateArea {
            id: None,
            name: "Work".into(),
        },
    ) else {
        panic!("an area")
    };
    let Created::Page(page) = created(
        &mut workspace,
        Mutation::CreatePage {
            table: None,
            id: None,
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
fn an_undo_that_cannot_read_an_area_keeps_every_view_connected() {
    let mut workspace = Workspace::create(PersonId::new("benni"), Flaky::default()).unwrap();
    let (area, page) = new_page(&mut workspace);
    let table = new_table(&mut workspace, &area, "Costs");
    let add = Mutation::AddTableView {
        page: page.clone(),
        after: None,
        table: table.clone(),
        title: String::new(),
        tabs: Vec::new(),
    };
    let Created::Block { view, .. } = created(&mut workspace, add) else {
        panic!("a View")
    };
    apply(&mut workspace, Mutation::RemoveView { page, view }).unwrap();
    let mut store = workspace.into_store();
    store.unreadable = Some(Document::Area(area));
    let mut workspace = Workspace::open(store).unwrap();
    let owner = Actor::Person(PersonId::new("benni"));
    let refused = workspace.undo(&owner);
    assert!(matches!(refused, Err(Error::Storage(_))), "{refused:?}");
    workspace.store.unreadable = None;
    workspace.undo(&owner).unwrap().unwrap();
    assert_eq!(workspace.table_views(&table).unwrap().len(), 1);
}

fn saved<S: Store>(workspace: &mut Workspace<S>, document: &Document) -> Vec<u8> {
    workspace.docs.get_mut(document).unwrap().doc.save()
}

fn replica_of<S: Store>(workspace: &mut Workspace<S>, document: &Document, from: &[u8]) {
    let doc = crate::model::load(from, &automerge::ActorId::random()).unwrap();
    match workspace.docs.get_mut(document) {
        Some(loaded) => loaded.doc = doc,
        None => {
            workspace
                .docs
                .insert(document.clone(), crate::workspace::Loaded::new(doc, 0));
        }
    }
}

fn merged(first: &[u8], second: &[u8]) -> AutoCommit {
    let mut merged = crate::model::load(first, &automerge::ActorId::random()).unwrap();
    let mut other = crate::model::load(second, &automerge::ActorId::random()).unwrap();
    merged.merge(&mut other).unwrap();
    merged
}

#[test]
fn what_lives_again_is_no_longer_marked_as_undone_or_waiting() {
    let mut here = new_page_document();
    let views = crate::model::VIEWS;
    crate::model::insert(&mut here, views, "v", &[(crate::model::BLOCK, "b")]).unwrap();
    here.commit();
    let mut there = here.fork();
    let entry = |doc: &AutoCommit| {
        let views = crate::model::child(doc, &ROOT, views).unwrap();
        crate::model::child(doc, &views, "v").unwrap()
    };
    let shown = entry(&here);
    crate::model::mark_deleted(&mut here, &shown).unwrap();
    let deleted = here.commit().unwrap();
    crate::model::mark_lost(&mut there, &shown, true).unwrap();
    crate::model::mark_undone(&mut there, &shown).unwrap();
    here.merge(&mut there).unwrap();

    let deletion = here.get_change_by_hash(&deleted).unwrap();
    let (page, gone) = (Document::Page(PageId::stored("p")), Default::default());
    let others = crate::inverse_staying::Others::default();
    let copies = crate::copies::Copies::none();
    let taken = (&others, &copies);
    let taken =
        crate::inverse::take_back(&mut here, (&page, &gone), (&[deletion], &[]), taken, false);
    assert!(taken.unwrap().is_ok());
    let shown = entry(&here);
    assert!(!crate::model::deleted(&here, &shown));
    crate::model::mark_deleted(&mut here, &shown).unwrap();
    assert!(!crate::model::is_undone(&here, &shown));
    assert!(!crate::model::is_lost(&here, &shown));
}

#[test]
fn a_repository_two_replicas_chose_at_once_is_refused_as_already_added() {
    let mut workspace = Workspace::create(PersonId::new("benni"), MemoryStore::default()).unwrap();
    let (area, _) = new_page(&mut workspace);
    let repository = |name: &str| crate::Repository {
        owner: "studio-north".into(),
        name: name.into(),
    };
    let Created::Sources(sources) = created(
        &mut workspace,
        Mutation::AddRepositories {
            area,
            parent: None,
            repositories: vec![repository("brand"), repository("site")],
        },
    ) else {
        panic!("Sources")
    };
    let document = Document::Source(sources[1].clone());
    workspace.source_content(&sources[1]).unwrap();
    let mut other = AutoCommit::load(&saved(&mut workspace, &document)).unwrap();
    other.put(ROOT, crate::model::NAME, "brand").unwrap();
    replica_of(&mut workspace, &document, &other.save());

    for name in ["brand", "Brand"] {
        let again = Mutation::ChangeRepository {
            source: sources[1].clone(),
            repository: repository(name),
        };
        assert_eq!(
            apply(&mut workspace, again),
            Err(Error::Refused("Already added".into()))
        );
    }
}

#[test]
fn two_replicas_that_each_remove_a_different_tab_leave_the_view_one_tab() {
    let mut workspace = Workspace::create(PersonId::new("benni"), MemoryStore::default()).unwrap();
    let (_, page) = new_page(&mut workspace);
    let Created::Block { view, .. } = created(
        &mut workspace,
        Mutation::AddDatabaseBlock {
            id: None,
            page: page.clone(),
            after: None,
            name: "Bills".into(),
            layout: Layout::Table,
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
fn denials_survive_capacity_pressure() {
    let mut w = Workspace::create(PersonId::new("benni"), MemoryStore::default()).unwrap();
    for i in 1..crate::MAX_AGENT_GRANTS {
        w.write_agent_grant(
            "desk",
            &i.to_string(),
            true,
            &[("profile", "scribe"), ("state", "denied")],
        )
        .unwrap();
    }
    let request = |thread: &str| Mutation::RequestAgentGrant {
        host: "desk".into(),
        thread: thread.into(),
        profile: AgentProfileId::new("scribe"),
    };
    apply(&mut w, request("last")).unwrap();
    apply(
        &mut w,
        Mutation::DenyAgentGrant {
            host: "desk".into(),
            thread: "last".into(),
        },
    )
    .unwrap();
    let before = w.agent_grants().unwrap();
    assert_eq!(before.len(), crate::MAX_AGENT_GRANTS);
    assert!(
        before
            .iter()
            .all(|grant| grant.state == crate::GrantState::Denied)
    );
    assert_eq!(apply(&mut w, request("new")), Err(Error::TooMany));
    assert_eq!(w.agent_grants().unwrap(), before);
}

fn leave_one_slot(doc: &mut AutoCommit, map: &automerge::ObjId, limit: usize) {
    for i in doc.length(map)..limit - 1 {
        crate::model::insert_in(
            doc,
            map,
            &format!("{i:032x}"),
            &[("sort", "a0"), ("kind", "text"), ("name", "Item")],
        )
        .unwrap();
    }
}

#[test]
fn fields_and_options_are_bounded_and_removal_frees_capacity() {
    use crate::{database, model};
    let doc = &mut new_page_document();
    let table = BlockId::new().unwrap();
    database::create(doc, &table).unwrap();
    let entry = model::live(doc, model::BLOCKS, table.as_str()).unwrap();
    let fields = model::child(doc, &entry, "fields").unwrap();
    leave_one_slot(doc, &fields, crate::MAX_FIELDS);
    let add = |doc: &mut AutoCommit| {
        database::add_field(doc, &table, Place::First, "Category", FieldKind::Select)
    };
    let field = add(doc).unwrap();
    assert_eq!(
        database::read(doc, &table).unwrap().unwrap().fields.len(),
        crate::MAX_FIELDS
    );
    assert_eq!(add(doc), Err(Error::TooMany));
    database::remove_field(doc, &table, &field).unwrap();
    let field = add(doc).unwrap();
    let entry = database::field(doc, &table, &field).unwrap().0;
    let options = model::child(doc, &entry, database::OPTIONS).unwrap();
    leave_one_slot(doc, &options, crate::MAX_OPTIONS);
    database::add_option(doc, &table, &field, "Last", 0).unwrap();
    assert_eq!(
        database::add_option(doc, &table, &field, "Extra", 0),
        Err(Error::TooMany)
    );
}

#[test]
fn calculation_lines_stop_at_capacity() {
    use crate::{calculation, model};
    let doc = &mut new_page_document();
    let report = BlockId::new().unwrap();
    calculation::create(doc, &report).unwrap();
    let entry = model::live(doc, model::BLOCKS, report.as_str()).unwrap();
    let lines = model::child(doc, &entry, "lines").unwrap();
    leave_one_slot(doc, &lines, crate::MAX_LINES);
    let line = crate::LineSetup {
        label: "Last".into(),
        formula: "1".into(),
        style: crate::LineStyle::Plain,
    };
    calculation::add_line(doc, &report, None, &line).unwrap();
    assert_eq!(
        calculation::add_line(doc, &report, None, &line),
        Err(Error::TooMany)
    );
}

#[test]
fn annotation_limits_apply_per_page_per_document_and_per_read() {
    use crate::{
        Content, MAX_BOARD_POINTS, MAX_DOC_PAGES, MAX_DRAWING_POINTS, MAX_ELEMENTS, MAX_POINTS,
        drawing, model,
    };
    let doc = &mut new_page_document();
    let media = |doc: &mut AutoCommit| {
        let id = BlockId::new().unwrap();
        let entry =
            model::insert(doc, model::BLOCKS, id.as_str(), &[(model::KIND, "media")]).unwrap();
        drawing::begin(doc, &entry).unwrap();
        (id, entry)
    };
    let line = |page, points| stroke(page, points, |at| [at as f32, 1.0, 0.5]);
    let (pdf, entry) = media(doc);
    let elements = model::child(doc, &entry, "elements").unwrap();
    leave_one_slot(doc, &elements, MAX_ELEMENTS);
    let add = |doc: &mut AutoCommit, block: &BlockId, element| {
        drawing::edit(doc, block, &[element], &[], &[])
    };
    add(doc, &pdf, box_on(0)).unwrap();
    assert_eq!(add(doc, &pdf, box_on(0)), Err(Error::TooMany));
    add(doc, &pdf, box_on(1)).unwrap();
    assert_eq!(add(doc, &pdf, box_on(MAX_DOC_PAGES)), Err(Error::WrongKind));
    let board = BlockId::new().unwrap();
    drawing::create(doc, &board).unwrap();
    assert_eq!(add(doc, &board, box_on(1)), Err(Error::WrongKind));

    let (pdf, _) = media(doc);
    assert_eq!(add(doc, &pdf, line(0, MAX_POINTS + 1)), Err(Error::TooMany));
    let boards = (MAX_DRAWING_POINTS / MAX_BOARD_POINTS) as u32;
    let strokes = MAX_BOARD_POINTS / MAX_POINTS;
    for page in 0..boards {
        let full = vec![line(page, MAX_POINTS); strokes];
        drawing::edit(doc, &pdf, &full, &[], &[]).unwrap();
        if page == 0 {
            assert_eq!(add(doc, &pdf, line(0, 1)), Err(Error::TooMany));
        }
    }
    assert_eq!(add(doc, &pdf, line(boards, 1)), Err(Error::TooMany));
    let read = drawing::read(doc, &pdf, 0..2).unwrap().unwrap();
    let points: Vec<_> = read
        .elements
        .iter()
        .map(|(_, element)| match &element.content {
            Content::Stroke { points, .. } => (element.doc_page, points.len() / 12),
            _ => (element.doc_page, 0),
        })
        .collect();
    assert_eq!(points, vec![(0, MAX_POINTS); strokes]);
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
fn deleting_a_table_takes_its_formula_readers_of_a_chart_and_undo_restores_them() {
    let mut workspace = Workspace::create(PersonId::new("benni"), MemoryStore::default()).unwrap();
    let (_, page) = new_page(&mut workspace);
    let Created::Block { block: chart, .. } = created(
        &mut workspace,
        Mutation::AddChartBlock {
            id: None,
            page: page.clone(),
            after: None,
        },
    ) else {
        panic!("a Chart")
    };
    let Created::Block { block: table, .. } = created(
        &mut workspace,
        Mutation::AddDatabaseBlock {
            id: None,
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
            id: None,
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
            id: None,
        }],
        vec![crate::TextMark::Value {
            formula: "3".into(),
            shown: "3".into(),
            id: None,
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
        if deleted {
            area_doc.put(&entry, KIND, "folder").unwrap();
        }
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
        model::string(&live_content, &automerge::ROOT, KIND).as_deref(),
        Some("file"),
        "an old Source without a kind is a file"
    );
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
    assert_eq!(
        model::string(&gone, &automerge::ROOT, KIND).as_deref(),
        Some("folder")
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

fn new_table<S: Store>(workspace: &mut Workspace<S>, area: &AreaId, name: &str) -> BlockId {
    let create = Mutation::CreateTable {
        id: None,
        area: area.clone(),
        name: name.into(),
    };
    let Created::Table(table) = created(workspace, create) else {
        panic!("a Table")
    };
    table
}

fn linked_table<S: Store>(
    workspace: &mut Workspace<S>,
    area: &AreaId,
    name: &str,
    target: &BlockId,
) -> (BlockId, FieldId) {
    let table = new_table(workspace, area, name);
    let add = Mutation::AddField {
        block: table.clone(),
        place: Place::Last,
        name: "Place".into(),
        kind: FieldKind::Link,
    };
    let Created::Field(field) = created(workspace, add) else {
        panic!("a Field")
    };
    let link = Mutation::SetFieldLink {
        block: table.clone(),
        field: field.clone(),
        table: Some(target.clone()),
    };
    apply(workspace, link).unwrap();
    (table, field)
}

fn with_links_from_before(mut store: MemoryStore, target: &BlockId) -> MemoryStore {
    let bytes = store.chunks(&Document::Workspace).unwrap().concat();
    let old = before::from_before(&bytes, &["links"]);
    let mut doc = crate::model::load(&old, &automerge::ActorId::random()).unwrap();
    let linkers = doc
        .put_object(ROOT, "linkers", automerge::ObjType::Map)
        .unwrap();
    doc.put_object(&linkers, target.as_str(), automerge::ObjType::Map)
        .unwrap();
    let write = crate::Write::Replace {
        document: Document::Workspace,
        snapshot: doc.save(),
    };
    store.migrate(&[write]).unwrap();
    store.index(&[], Some(0)).unwrap();
    store
}

#[test]
fn a_workspace_from_before_the_link_list_gets_it_when_migrated() {
    let mut workspace = Workspace::create(PersonId::new("benni"), MemoryStore::default()).unwrap();
    let (area, _) = new_page(&mut workspace);
    let places = new_table(&mut workspace, &area, "Places");
    let (trips, _) = linked_table(&mut workspace, &area, "Trips", &places);
    assert_eq!(
        workspace.link_dependents(&places).unwrap(),
        vec![trips.clone()]
    );

    let store = with_links_from_before(workspace.into_store(), &places);
    let mut workspace = Workspace::open(store).unwrap();
    assert_eq!(workspace.link_dependents(&places).unwrap(), [trips]);
    let doc = workspace.doc(&Document::Workspace).unwrap();
    assert!(doc.get(ROOT, "linkers").unwrap().is_none());
}

#[test]
fn an_unfinished_link_list_is_finished_by_a_later_open() {
    let mut workspace = Workspace::create(PersonId::new("benni"), MemoryStore::default()).unwrap();
    let (area, _) = new_page(&mut workspace);
    let places = new_table(&mut workspace, &area, "Places");
    let (trips, _) = linked_table(&mut workspace, &area, "Trips", &places);
    let (notes, _) = linked_table(&mut workspace, &area, "Notes", &places);
    let store = Flaky {
        inner: with_links_from_before(workspace.into_store(), &places),
        unreadable: Some(Document::Table(notes.clone())),
        ..Flaky::default()
    };
    let mut workspace = Workspace::open(store).unwrap();
    assert_eq!(
        workspace.link_dependents(&places).unwrap(),
        std::slice::from_ref(&trips)
    );
    let role = Mutation::CreateRole {
        setup: RoleSetup {
            name: "Reviewer".into(),
            grants: Vec::new(),
            sensitive: Vec::new(),
        },
    };
    apply(&mut workspace, role).unwrap();
    let mut store = workspace.into_store();
    store.unreadable = None;
    let mut workspace = Workspace::open(store).unwrap();
    let mut linked = workspace.link_dependents(&places).unwrap();
    linked.sort_by(|a, b| a.as_str().cmp(b.as_str()));
    let mut both = vec![trips, notes];
    both.sort_by(|a, b| a.as_str().cmp(b.as_str()));
    assert_eq!(linked, both);
}

fn legacy_heading_and_paragraph() -> (MemoryStore, PageId) {
    let mut workspace = Workspace::create(PersonId::new("benni"), MemoryStore::default()).unwrap();
    let (area, page) = new_page(&mut workspace);
    let mut store = workspace.into_store();
    let mut doc = legacy_page(&mut store, &page);
    add_heading_and_paragraph(&mut doc);
    let legacy = MemoryStore::holding(vec![
        (
            Document::Workspace,
            store.chunks(&Document::Workspace).unwrap().concat(),
        ),
        (
            Document::Area(area.clone()),
            store.chunks(&Document::Area(area)).unwrap().concat(),
        ),
        (Document::Page(page.clone()), doc.save()),
    ]);
    (legacy, page)
}

fn add_heading_and_paragraph(doc: &mut AutoCommit) {
    use automerge::marks::{ExpandMark, Mark};
    use automerge::{ObjType, ScalarValue};

    use crate::model::{self, BLOCK, BLOCKS, KIND, SORT, STYLE, TEXT, VIEWS};

    for (block, style, text, sort) in [
        ("old-heading", "heading1", "Hello", "a0"),
        ("old-paragraph", "paragraph", "World", "a1"),
    ] {
        let entry = model::insert(doc, BLOCKS, block, &[(KIND, "text"), (STYLE, style)]).unwrap();
        let content = doc.put_object(&entry, TEXT, ObjType::Text).unwrap();
        doc.splice_text(&content, 0, 0, text).unwrap();
        if block == "old-heading" {
            doc.mark(
                &content,
                Mark::new("bold".to_owned(), ScalarValue::Boolean(true), 0, 2),
                ExpandMark::None,
            )
            .unwrap();
        }
        model::insert(
            doc,
            VIEWS,
            &format!("{block}-view"),
            &[(BLOCK, block), (SORT, sort)],
        )
        .unwrap();
    }
}

#[test]
fn adjacent_text_blocks_from_before_sections_open_as_one_section_keeping_style_and_marks() {
    use crate::{Paragraph, TextMark, TextStyle};

    let (legacy, page) = legacy_heading_and_paragraph();
    let mut opened = Workspace::open(legacy).unwrap();
    let views = opened.views(&page, 0, 10).unwrap();
    assert_eq!(views.len(), 1, "one Section replaces both text Blocks");
    assert_eq!(views[0].kind, BlockKind::Section);
    let paragraphs: Vec<Paragraph> = opened.section(&page, &views[0].block).unwrap().unwrap();
    let texts: Vec<String> = paragraphs.iter().map(Paragraph::text).collect();
    assert_eq!(texts, ["Hello", "World"]);
    assert_eq!(paragraphs[0].style, TextStyle::Heading(1));
    assert_eq!(paragraphs[1].style, TextStyle::Paragraph);
    assert_eq!(paragraphs[0].runs[0].text, "He");
    assert_eq!(paragraphs[0].runs[0].marks, [TextMark::Bold]);
}

#[test]
fn text_that_only_an_absorbed_legacy_block_had_finds_the_section_once_until_removed() {
    use crate::{IndexEntry, IndexWrite, SectionEdit, block_of};

    let (mut legacy, page) = legacy_heading_and_paragraph();
    let indexed = |text: &str| IndexEntry {
        page: Some(page.clone()),
        table: None,
        text: text.into(),
    };
    legacy
        .index(
            &[
                IndexWrite {
                    found: Found::Text,
                    id: "old-heading#0".into(),
                    entry: Some(indexed("Hello")),
                },
                IndexWrite {
                    found: Found::Text,
                    id: "old-paragraph#0".into(),
                    entry: Some(indexed("World")),
                },
            ],
            Some(0),
        )
        .unwrap();

    let mut opened = Workspace::open(legacy).unwrap();
    let section = opened.views(&page, 0, 10).unwrap()[0].block.clone();
    let hits: Vec<String> = opened
        .search("world", Found::Text, 10)
        .unwrap()
        .iter()
        .map(|hit| block_of(&hit.id).to_owned())
        .collect();
    assert_eq!(hits, [section.as_str()]);

    apply(
        &mut opened,
        Mutation::EditSection {
            page: page.clone(),
            block: section,
            edits: vec![SectionEdit::Splice {
                at: 7,
                delete: 5,
                insert: String::new(),
            }],
        },
    )
    .unwrap();
    assert!(opened.search("world", Found::Text, 10).unwrap().is_empty());
}

#[test]
fn an_interrupted_section_migration_drops_the_absorbed_search_entries_on_the_next_open() {
    use crate::{IndexEntry, IndexWrite, block_of};

    fn words_found(workspace: &mut Workspace<Flaky>) -> Vec<String> {
        workspace
            .search("world", Found::Text, 10)
            .unwrap()
            .iter()
            .map(|hit| block_of(&hit.id).to_owned())
            .collect()
    }

    let (mut legacy, page) = legacy_heading_and_paragraph();
    let indexed = |text: &str| IndexEntry {
        page: Some(page.clone()),
        table: None,
        text: text.into(),
    };
    legacy
        .index(
            &[
                IndexWrite {
                    found: Found::Text,
                    id: "old-heading#0".into(),
                    entry: Some(indexed("Hello")),
                },
                IndexWrite {
                    found: Found::Text,
                    id: "old-paragraph#0".into(),
                    entry: Some(indexed("World")),
                },
            ],
            Some(0),
        )
        .unwrap();

    let mut interrupted = Workspace::open(Flaky {
        inner: legacy,
        index_failing: true,
        ..Flaky::default()
    })
    .unwrap();
    assert_eq!(
        words_found(&mut interrupted),
        ["old-paragraph"],
        "the interrupted open left the absorbed entry behind"
    );

    let mut store = interrupted.into_store();
    store.index_failing = false;
    let mut opened = Workspace::open(store).unwrap();
    let section = opened.views(&page, 0, 10).unwrap()[0].block.clone();
    assert_eq!(
        words_found(&mut opened),
        [section.as_str()],
        "the next open finds only the Section that absorbed those Blocks"
    );
}

#[test]
fn a_page_whose_database_cannot_migrate_does_not_keep_another_pages_absorbed_search_entries() {
    use crate::model::{self, BLOCK, BLOCKS, KIND, SORT, VIEWS};
    use crate::{IndexEntry, IndexWrite, block_of};

    let mut workspace = Workspace::create(PersonId::new("benni"), MemoryStore::default()).unwrap();
    let (_, page) = new_page(&mut workspace);
    let (_, broken_page) = new_page(&mut workspace);
    let mut store = workspace.into_store();
    let mut doc = legacy_page(&mut store, &page);
    add_heading_and_paragraph(&mut doc);
    let mut broken = legacy_page(&mut store, &broken_page);
    model::insert(&mut broken, BLOCKS, "broken", &[(KIND, "database")]).unwrap();
    model::insert(
        &mut broken,
        VIEWS,
        "broken-view",
        &[(BLOCK, "broken"), (SORT, "a0")],
    )
    .unwrap();
    let mut legacy = legacy_store(store, vec![(page.clone(), doc), (broken_page, broken)]);
    legacy
        .index(
            &[IndexWrite {
                found: Found::Text,
                id: "old-paragraph#0".into(),
                entry: Some(IndexEntry {
                    page: Some(page.clone()),
                    table: None,
                    text: "World".into(),
                }),
            }],
            Some(0),
        )
        .unwrap();

    let interrupted = Workspace::open(Flaky {
        inner: legacy,
        index_failing: true,
        ..Flaky::default()
    })
    .unwrap();
    let mut store = interrupted.into_store();
    store.index_failing = false;
    let mut opened = Workspace::open(store).unwrap();
    let section = opened.views(&page, 0, 10).unwrap()[0].block.clone();
    let found: Vec<String> = opened
        .search("world", Found::Text, 10)
        .unwrap()
        .iter()
        .map(|hit| block_of(&hit.id).to_owned())
        .collect();
    assert_eq!(
        found,
        [section.as_str()],
        "the absorbed entry survived a reopen while another Page could not migrate"
    );
}

#[test]
fn a_fully_bold_legacy_block_does_not_spread_its_bold_into_the_next_paragraph() {
    use automerge::marks::{ExpandMark, Mark};
    use automerge::{ObjType, ScalarValue};

    use crate::model::{self, BLOCK, BLOCKS, KIND, SORT, STYLE, TEXT, VIEWS};
    use crate::{Paragraph, TextMark};

    let mut workspace = Workspace::create(PersonId::new("benni"), MemoryStore::default()).unwrap();
    let (_, page) = new_page(&mut workspace);
    let mut store = workspace.into_store();
    let mut doc = legacy_page(&mut store, &page);
    for (block, text, bold, sort) in [
        ("old-bold", "Hello", true, "a0"),
        ("old-plain", "World", false, "a1"),
    ] {
        let entry = model::insert(
            &mut doc,
            BLOCKS,
            block,
            &[(KIND, "text"), (STYLE, "paragraph")],
        )
        .unwrap();
        let content = doc.put_object(&entry, TEXT, ObjType::Text).unwrap();
        doc.splice_text(&content, 0, 0, text).unwrap();
        if bold {
            doc.mark(
                &content,
                Mark::new("bold".to_owned(), ScalarValue::Boolean(true), 0, 5),
                ExpandMark::None,
            )
            .unwrap();
        }
        model::insert(
            &mut doc,
            VIEWS,
            &format!("{block}-view"),
            &[(BLOCK, block), (SORT, sort)],
        )
        .unwrap();
    }
    let legacy = legacy_store(store, vec![(page.clone(), doc)]);

    let mut opened = Workspace::open(legacy).unwrap();
    let views = opened.views(&page, 0, 10).unwrap();
    assert_eq!(views.len(), 1, "one Section replaces both text Blocks");
    let paragraphs: Vec<Paragraph> = opened.section(&page, &views[0].block).unwrap().unwrap();
    let runs: Vec<Vec<(String, Vec<TextMark>)>> = paragraphs
        .iter()
        .map(|paragraph| {
            paragraph
                .runs
                .iter()
                .map(|run| (run.text.clone(), run.marks.clone()))
                .collect()
        })
        .collect();
    assert_eq!(
        runs,
        [
            vec![("Hello".to_owned(), vec![TextMark::Bold])],
            vec![("World".to_owned(), Vec::new())],
        ]
    );
}

#[test]
fn a_database_block_from_before_tables_opens_as_a_table_view_with_its_rows() {
    use automerge::ActorId;

    use crate::model::{self, BLOCK, BLOCKS, NAME, SORT, VIEWS};
    use crate::{Cell, GroupUnit, RowQuery};

    let mut source = Workspace::create(PersonId::new("benni"), MemoryStore::default()).unwrap();
    let (area, _) = new_page(&mut source);
    let Created::Table(table) = created(
        &mut source,
        Mutation::CreateTable {
            id: None,
            area: area.clone(),
            name: "Trips".into(),
        },
    ) else {
        panic!("a Table")
    };
    let Created::Field(city) = created(
        &mut source,
        Mutation::AddField {
            block: table.clone(),
            place: Place::Last,
            name: "City".into(),
            kind: FieldKind::Text,
        },
    ) else {
        panic!("a Field")
    };
    let cells = vec![(city.clone(), Cell::Text("Lisbon".into()))];
    apply(
        &mut source,
        Mutation::AddRow {
            block: table.clone(),
            place: Place::Last,
            cells,
        },
    )
    .unwrap();
    let mut source = source.into_store();
    let table_doc = model::load(
        &source
            .chunks(&Document::Table(table.clone()))
            .unwrap()
            .concat(),
        &ActorId::random(),
    )
    .unwrap();

    let mut workspace = Workspace::create(PersonId::new("benni"), MemoryStore::default()).unwrap();
    let (area, page) = new_page(&mut workspace);
    let mut store = workspace.into_store();
    let mut doc = model::load(
        &store
            .chunks(&Document::Page(page.clone()))
            .unwrap()
            .concat(),
        &ActorId::random(),
    )
    .unwrap();
    let old = BlockId::stored("old-trips");
    let mut names = crate::template::Names::default();
    names.set(table.as_str(), old.as_str());
    let kept = Some(&[][..]);
    crate::database::copy(&table_doc, &table, &mut doc, &old, kept, &names).unwrap();
    let entry = model::live(&doc, BLOCKS, old.as_str()).unwrap();
    doc.put(&entry, NAME, "Trips").unwrap();
    model::insert(
        &mut doc,
        VIEWS,
        "old-trips-view",
        &[(BLOCK, old.as_str()), (SORT, "a0")],
    )
    .unwrap();
    let legacy = MemoryStore::holding(vec![
        (
            Document::Workspace,
            store.chunks(&Document::Workspace).unwrap().concat(),
        ),
        (
            Document::Area(area.clone()),
            store.chunks(&Document::Area(area)).unwrap().concat(),
        ),
        (Document::Page(page.clone()), doc.save()),
    ]);

    let mut opened = Workspace::open(legacy).unwrap();
    let tables = opened.tables().unwrap();
    assert_eq!(tables.len(), 1, "the Block becomes one Table");
    assert_eq!(tables[0].name, "Trips");
    let views = opened.views(&page, 0, 10).unwrap();
    assert_eq!(views.len(), 1);
    assert_eq!(views[0].kind, BlockKind::Database);
    assert_eq!(views[0].block, tables[0].id);
    let query = RowQuery {
        sorts: Vec::new(),
        filters: Vec::new(),
        unit: GroupUnit::default(),
        within: Vec::new(),
        start: 0,
        limit: 10,
        search: None,
        totals: Vec::new(),
        empty_groups: None,
    };
    let rows = opened.rows(&tables[0].id, &query).unwrap().rows;
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].cells, vec![(city, Cell::Text("Lisbon".into()))]);
}

fn legacy_page(store: &mut MemoryStore, page: &PageId) -> AutoCommit {
    crate::model::load(
        &store
            .chunks(&Document::Page(page.clone()))
            .unwrap()
            .concat(),
        &automerge::ActorId::random(),
    )
    .unwrap()
}

fn legacy_store(mut store: MemoryStore, pages: Vec<(PageId, AutoCommit)>) -> MemoryStore {
    let writes: Vec<crate::Write> = pages
        .into_iter()
        .map(|(page, mut doc)| crate::Write::Replace {
            document: Document::Page(page),
            snapshot: doc.save(),
        })
        .collect();
    store.migrate(&writes).unwrap();
    store.index(&[], Some(0)).unwrap();
    store
}

fn copy_database(
    source: &mut MemoryStore,
    table: &BlockId,
    name: &str,
    page: &mut AutoCommit,
    view: &str,
    sort: &str,
) {
    use crate::model::{self, BLOCK, BLOCKS, NAME, SORT, VIEWS};

    let table_doc = model::load(
        &source
            .chunks(&Document::Table(table.clone()))
            .unwrap()
            .concat(),
        &automerge::ActorId::random(),
    )
    .unwrap();
    let kept = Some(&[][..]);
    let same = crate::template::Names::default();
    crate::database::copy(&table_doc, table, page, table, kept, &same).unwrap();
    let entry = model::live(page, BLOCKS, table.as_str()).unwrap();
    page.put(&entry, NAME, name).unwrap();
    model::insert(page, VIEWS, view, &[(BLOCK, table.as_str()), (SORT, sort)]).unwrap();
}

#[test]
fn a_legacy_database_that_cannot_be_copied_leaves_its_page_and_the_other_pages_migrate() {
    use crate::model::{self, BLOCK, BLOCKS, KIND, SORT, VIEWS};

    let mut source = Workspace::create(PersonId::new("benni"), MemoryStore::default()).unwrap();
    let (area, _) = new_page(&mut source);
    let Created::Table(trips) = created(
        &mut source,
        Mutation::CreateTable {
            id: None,
            area: area.clone(),
            name: "Trips".into(),
        },
    ) else {
        panic!("a Table")
    };
    let Created::Table(places) = created(
        &mut source,
        Mutation::CreateTable {
            id: None,
            area,
            name: "Places".into(),
        },
    ) else {
        panic!("a Table")
    };
    let mut source = source.into_store();

    let mut workspace = Workspace::create(PersonId::new("benni"), MemoryStore::default()).unwrap();
    let (_, broken_page) = new_page(&mut workspace);
    let (_, other_page) = new_page(&mut workspace);
    let mut store = workspace.into_store();
    let mut broken = legacy_page(&mut store, &broken_page);
    copy_database(
        &mut source,
        &trips,
        "Trips",
        &mut broken,
        "trips-view",
        "a0",
    );
    model::insert(&mut broken, BLOCKS, "broken", &[(KIND, "database")]).unwrap();
    model::insert(
        &mut broken,
        VIEWS,
        "broken-view",
        &[(BLOCK, "broken"), (SORT, "a1")],
    )
    .unwrap();
    let mut other = legacy_page(&mut store, &other_page);
    copy_database(
        &mut source,
        &places,
        "Places",
        &mut other,
        "places-view",
        "a0",
    );
    let legacy = legacy_store(
        store,
        vec![(broken_page.clone(), broken), (other_page, other)],
    );

    let mut opened = Workspace::open(legacy).unwrap();
    let names = |workspace: &mut Workspace<MemoryStore>| -> Vec<String> {
        workspace
            .tables()
            .unwrap()
            .into_iter()
            .map(|table| table.name)
            .collect()
    };
    assert_eq!(names(&mut opened), ["Places"]);
    let area = opened.areas().unwrap()[0].id.clone();
    created(
        &mut opened,
        Mutation::CreateTable {
            id: None,
            area,
            name: "Later".into(),
        },
    );
    assert_eq!(names(&mut opened), ["Places", "Later"]);
}

#[test]
fn two_views_of_one_legacy_database_migrate_to_one_table_that_both_show() {
    use crate::Cell;
    use crate::model::{self, BLOCK, SORT, VIEWS};

    let mut source = Workspace::create(PersonId::new("benni"), MemoryStore::default()).unwrap();
    let (area, _) = new_page(&mut source);
    let Created::Table(trips) = created(
        &mut source,
        Mutation::CreateTable {
            id: None,
            area,
            name: "Trips".into(),
        },
    ) else {
        panic!("a Table")
    };
    let Created::Field(city) = created(
        &mut source,
        Mutation::AddField {
            block: trips.clone(),
            place: Place::Last,
            name: "City".into(),
            kind: FieldKind::Text,
        },
    ) else {
        panic!("a Field")
    };
    apply(
        &mut source,
        Mutation::AddRow {
            block: trips.clone(),
            place: Place::Last,
            cells: vec![(city.clone(), Cell::Text("Lisbon".into()))],
        },
    )
    .unwrap();
    let mut source = source.into_store();

    let mut workspace = Workspace::create(PersonId::new("benni"), MemoryStore::default()).unwrap();
    let (_, page) = new_page(&mut workspace);
    let mut store = workspace.into_store();
    let mut legacy_doc = legacy_page(&mut store, &page);
    copy_database(
        &mut source,
        &trips,
        "Trips",
        &mut legacy_doc,
        "first-view",
        "a0",
    );
    model::insert(
        &mut legacy_doc,
        VIEWS,
        "second-view",
        &[(BLOCK, trips.as_str()), (SORT, "a1")],
    )
    .unwrap();
    let legacy = legacy_store(store, vec![(page.clone(), legacy_doc)]);

    let mut opened = Workspace::open(legacy).unwrap();
    let tables = opened.tables().unwrap();
    assert_eq!(tables.len(), 1, "both views share one migrated Table");
    assert_eq!(tables[0].id, trips);
    let views = opened.views(&page, 0, 10).unwrap();
    assert_eq!(views.len(), 2);
    for view in &views {
        assert_eq!(view.kind, BlockKind::Database);
        assert_eq!(view.block, trips);
    }
    let rows = opened.rows(&trips, &row_query()).unwrap().rows;
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].cells, vec![(city, Cell::Text("Lisbon".into()))]);
}

fn row_query() -> crate::RowQuery {
    crate::RowQuery {
        sorts: Vec::new(),
        filters: Vec::new(),
        unit: crate::GroupUnit::default(),
        within: Vec::new(),
        start: 0,
        limit: 10,
        search: None,
        totals: Vec::new(),
        empty_groups: None,
    }
}

struct Legacy {
    store: MemoryStore,
    page: PageId,
    spent: BlockId,
    places: BlockId,
    trips: BlockId,
    place: crate::FieldId,
    visits: crate::FieldId,
    lisbon: crate::RowId,
}

fn legacy_linked_tables() -> Legacy {
    use automerge::ScalarValue;
    use automerge::marks::{ExpandMark, Mark};
    use automerge::transaction::Transactable;

    use crate::Cell;

    let mut source = Workspace::create(PersonId::new("benni"), MemoryStore::default()).unwrap();
    let (area, _) = new_page(&mut source);
    let Created::Table(places) = created(
        &mut source,
        Mutation::CreateTable {
            id: None,
            area: area.clone(),
            name: "Places".into(),
        },
    ) else {
        panic!("a Table")
    };
    let Created::Field(visits) = created(
        &mut source,
        Mutation::AddField {
            block: places.clone(),
            place: Place::Last,
            name: "Visits".into(),
            kind: FieldKind::Number,
        },
    ) else {
        panic!("a Field")
    };
    let Created::Row(lisbon) = created(
        &mut source,
        Mutation::AddRow {
            block: places.clone(),
            place: Place::Last,
            cells: vec![(visits.clone(), Cell::Number(42.0))],
        },
    ) else {
        panic!("a Row")
    };
    let Created::Table(trips) = created(
        &mut source,
        Mutation::CreateTable {
            id: None,
            area,
            name: "Trips".into(),
        },
    ) else {
        panic!("a Table")
    };
    let Created::Field(place) = created(
        &mut source,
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
        &mut source,
        Mutation::SetFieldLink {
            block: trips.clone(),
            field: place.clone(),
            table: Some(places.clone()),
        },
    )
    .unwrap();
    apply(
        &mut source,
        Mutation::AddRow {
            block: trips.clone(),
            place: Place::Last,
            cells: vec![(place.clone(), Cell::Links(vec![lisbon.clone()]))],
        },
    )
    .unwrap();
    let mut source = source.into_store();

    let mut workspace = Workspace::create(PersonId::new("benni"), MemoryStore::default()).unwrap();
    let (_, page) = new_page(&mut workspace);
    let Created::Block { block: spent, .. } = created(
        &mut workspace,
        Mutation::AddSection {
            id: None,
            page: page.clone(),
            after: None,
            text: "Spent: 42".into(),
        },
    ) else {
        panic!("a Section")
    };
    let mut store = workspace.into_store();
    let mut doc = legacy_page(&mut store, &page);
    let text = crate::model::section_object(&doc, spent.as_str()).unwrap();
    let formula = format!("SUM({{{}.{}}})", places.as_str(), visits.as_str());
    doc.mark(
        &text,
        Mark::new(
            "value".to_owned(),
            ScalarValue::Str(formula.as_str().into()),
            8,
            10,
        ),
        ExpandMark::None,
    )
    .unwrap();
    copy_database(
        &mut source,
        &places,
        "Places",
        &mut doc,
        "places-view",
        "a1",
    );
    copy_database(&mut source, &trips, "Trips", &mut doc, "trips-view", "a2");
    Legacy {
        store: legacy_store(store, vec![(page.clone(), doc)]),
        page,
        spent,
        places,
        trips,
        place,
        visits,
        lisbon,
    }
}

#[test]
fn legacy_databases_keep_their_ids_so_links_and_formulas_still_resolve() {
    use crate::Cell;

    let Legacy {
        store,
        page,
        spent,
        places,
        trips,
        place,
        lisbon,
        ..
    } = legacy_linked_tables();
    let mut opened = Workspace::open(store).unwrap();
    let ids: Vec<BlockId> = opened
        .tables()
        .unwrap()
        .into_iter()
        .map(|table| table.id)
        .collect();
    assert_eq!(
        ids.len(),
        2,
        "one Table per legacy database, no second copy"
    );
    assert!(ids.contains(&places) && ids.contains(&trips));
    let shown = |workspace: &mut Workspace<MemoryStore>| {
        workspace.section(&page, &spent).unwrap().unwrap()[0].text()
    };
    assert_eq!(shown(&mut opened), "Spent: 42");
    let rows = opened.rows(&trips, &row_query()).unwrap().rows;
    assert_eq!(
        rows[0].cells,
        vec![(place.clone(), Cell::Links(vec![lisbon.clone()]))]
    );
    let mut reopened = Workspace::open(opened.into_store()).unwrap();
    assert_eq!(reopened.tables().unwrap().len(), 2);
}

#[test]
fn a_migrated_section_follows_later_edits_to_the_legacy_database_on_its_page() {
    use crate::Cell;

    let Legacy {
        store,
        page,
        spent,
        places,
        visits,
        lisbon,
        ..
    } = legacy_linked_tables();
    let mut opened = Workspace::open(store).unwrap();
    let shown = |workspace: &mut Workspace<MemoryStore>| {
        workspace.section(&page, &spent).unwrap().unwrap()[0].text()
    };
    assert_eq!(shown(&mut opened), "Spent: 42");
    apply(
        &mut opened,
        Mutation::SetCell {
            block: places,
            row: lisbon,
            field: visits,
            value: Cell::Number(50.0),
        },
    )
    .unwrap();
    assert_eq!(shown(&mut opened), "Spent: 50");
}

#[test]
fn a_migrated_section_follows_a_legacy_database_on_a_later_page() {
    use crate::Cell;
    use automerge::ScalarValue;
    use automerge::marks::{ExpandMark, Mark};
    use automerge::transaction::Transactable;

    let mut source = Workspace::create(PersonId::new("benni"), MemoryStore::default()).unwrap();
    let (area, _) = new_page(&mut source);
    let Created::Table(places) = created(
        &mut source,
        Mutation::CreateTable {
            id: None,
            area: area.clone(),
            name: "Places".into(),
        },
    ) else {
        panic!("a Table")
    };
    let Created::Field(visits) = created(
        &mut source,
        Mutation::AddField {
            block: places.clone(),
            place: Place::Last,
            name: "Visits".into(),
            kind: FieldKind::Number,
        },
    ) else {
        panic!("a Field")
    };
    let Created::Row(lisbon) = created(
        &mut source,
        Mutation::AddRow {
            block: places.clone(),
            place: Place::Last,
            cells: vec![(visits.clone(), Cell::Number(42.0))],
        },
    ) else {
        panic!("a Row")
    };
    let mut source = source.into_store();

    let mut workspace = Workspace::create(PersonId::new("benni"), MemoryStore::default()).unwrap();
    let (area, first) = new_page(&mut workspace);
    let Created::Page(second) = created(
        &mut workspace,
        Mutation::CreatePage {
            table: None,
            id: None,
            area,
            parent: None,
            title: "Places".into(),
        },
    ) else {
        panic!("a Page")
    };
    let Created::Block { block: spent, .. } = created(
        &mut workspace,
        Mutation::AddSection {
            id: None,
            page: first.clone(),
            after: None,
            text: "Spent: 42".into(),
        },
    ) else {
        panic!("a Section")
    };
    let mut store = workspace.into_store();
    let mut first_doc = legacy_page(&mut store, &first);
    let text = crate::model::section_object(&first_doc, spent.as_str()).unwrap();
    let formula = format!("SUM({{{}.{}}})", places.as_str(), visits.as_str());
    first_doc
        .mark(
            &text,
            Mark::new(
                "value".to_owned(),
                ScalarValue::Str(formula.as_str().into()),
                8,
                10,
            ),
            ExpandMark::None,
        )
        .unwrap();
    let mut second_doc = legacy_page(&mut store, &second);
    copy_database(
        &mut source,
        &places,
        "Places",
        &mut second_doc,
        "places-view",
        "a0",
    );
    let legacy = legacy_store(
        store,
        vec![(first.clone(), first_doc), (second, second_doc)],
    );

    let mut opened = Workspace::open(legacy).unwrap();
    let shown = |workspace: &mut Workspace<MemoryStore>| {
        workspace.section(&first, &spent).unwrap().unwrap()[0].text()
    };
    assert_eq!(shown(&mut opened), "Spent: 42");
    apply(
        &mut opened,
        Mutation::SetCell {
            block: places,
            row: lisbon,
            field: visits,
            value: Cell::Number(50.0),
        },
    )
    .unwrap();
    assert_eq!(shown(&mut opened), "Spent: 50");
}

#[test]
fn a_legacy_database_on_a_protected_page_migrates_to_a_table_with_the_same_write_access() {
    let mut source = Workspace::create(PersonId::new("benni"), MemoryStore::default()).unwrap();
    let (area, _) = new_page(&mut source);
    let Created::Table(trips) = created(
        &mut source,
        Mutation::CreateTable {
            id: None,
            area: area.clone(),
            name: "Trips".into(),
        },
    ) else {
        panic!("a Table")
    };
    let mut source = source.into_store();

    let mut workspace = Workspace::create(PersonId::new("benni"), MemoryStore::default()).unwrap();
    let (area, page) = new_page(&mut workspace);
    apply(
        &mut workspace,
        Mutation::ProtectPage {
            page: page.clone(),
            roles: Vec::new(),
        },
    )
    .unwrap();
    let Created::Role(area_writer) = created(
        &mut workspace,
        Mutation::CreateRole {
            setup: RoleSetup {
                name: "Area writer".into(),
                grants: vec![Grant {
                    target: Target::Area(area),
                    allows: Allows {
                        read: true,
                        apply: true,
                        ..Allows::default()
                    },
                }],
                sensitive: Vec::new(),
            },
        },
    ) else {
        panic!("a Role")
    };
    let Created::Role(page_writer) = created(
        &mut workspace,
        Mutation::CreateRole {
            setup: RoleSetup {
                name: "Page writer".into(),
                grants: vec![Grant {
                    target: Target::Page(page.clone()),
                    allows: Allows {
                        read: true,
                        apply: true,
                        ..Allows::default()
                    },
                }],
                sensitive: Vec::new(),
            },
        },
    ) else {
        panic!("a Role")
    };
    let mut store = workspace.into_store();
    let mut doc = legacy_page(&mut store, &page);
    copy_database(&mut source, &trips, "Trips", &mut doc, "trips-view", "a0");
    let legacy = legacy_store(store, vec![(page, doc)]);

    let mut opened = Workspace::open(legacy).unwrap();
    let scribe = AgentProfileId::new("scribe");
    let row = || Mutation::AddRow {
        block: trips.clone(),
        place: Place::Last,
        cells: Vec::new(),
    };
    let as_agent = |thread: &str| Actor::Agent {
        profile: scribe.clone(),
        for_person: PersonId::new("benni"),
        host: "desk".into(),
        host_name: String::new(),
        thread: thread.into(),
    };
    for (thread, role) in [("area", &area_writer), ("page", &page_writer)] {
        apply(
            &mut opened,
            Mutation::AllowAgentGrant {
                host: "desk".into(),
                thread: thread.into(),
                profile: scribe.clone(),
                role: role.clone(),
                area: None,
                expires: None,
            },
        )
        .unwrap();
        apply(
            &mut opened,
            Mutation::SetAgentRole {
                agent: scribe.clone(),
                role: role.clone(),
            },
        )
        .unwrap();
        let written = apply_as(&mut opened, &as_agent(thread), row());
        assert_eq!(written.is_ok(), *role == page_writer, "{thread}");
    }
}

fn migrated_trips(
    protected: bool,
    grants: impl FnOnce(&PageId) -> Vec<Vec<Grant>>,
) -> (Workspace<MemoryStore>, BlockId, PageId, Vec<RoleId>) {
    let mut source = Workspace::create(PersonId::new("benni"), MemoryStore::default()).unwrap();
    let (area, _) = new_page(&mut source);
    let Created::Table(trips) = created(
        &mut source,
        Mutation::CreateTable {
            id: None,
            area,
            name: "Trips".into(),
        },
    ) else {
        panic!("a Table")
    };
    let mut source = source.into_store();

    let mut workspace = Workspace::create(PersonId::new("benni"), MemoryStore::default()).unwrap();
    let (_, page) = new_page(&mut workspace);
    if protected {
        apply(
            &mut workspace,
            Mutation::ProtectPage {
                page: page.clone(),
                roles: Vec::new(),
            },
        )
        .unwrap();
    }
    let roles = grants(&page)
        .into_iter()
        .map(|grants| {
            let setup = RoleSetup {
                name: "Role".into(),
                grants,
                sensitive: Vec::new(),
            };
            let Created::Role(role) = created(&mut workspace, Mutation::CreateRole { setup })
            else {
                panic!("a Role")
            };
            role
        })
        .collect();
    let mut store = workspace.into_store();
    let mut doc = legacy_page(&mut store, &page);
    copy_database(&mut source, &trips, "Trips", &mut doc, "trips-view", "a0");
    let legacy = legacy_store(store, vec![(page.clone(), doc)]);
    (Workspace::open(legacy).unwrap(), trips, page, roles)
}

#[test]
fn a_role_with_a_direct_grant_on_an_unprotected_page_keeps_access_to_the_migrated_table() {
    let (mut opened, trips, _, roles) = migrated_trips(false, |page| {
        vec![vec![Grant {
            target: Target::Page(page.clone()),
            allows: Allows {
                read: true,
                apply: true,
                ..Allows::default()
            },
        }]]
    });

    assert_eq!(
        opened.allows(&roles[0], &trips).unwrap(),
        Allows {
            read: true,
            apply: true,
            ..Allows::default()
        },
    );
}

#[test]
fn two_direct_grants_on_a_protected_page_combine_on_its_migrated_table() {
    let (mut opened, trips, _, roles) = migrated_trips(true, |page| {
        vec![vec![
            Grant {
                target: Target::Page(page.clone()),
                allows: Allows {
                    read: true,
                    ..Allows::default()
                },
            },
            Grant {
                target: Target::Page(page.clone()),
                allows: Allows {
                    apply: true,
                    ..Allows::default()
                },
            },
        ]]
    });

    assert_eq!(
        opened.allows(&roles[0], &trips).unwrap(),
        Allows {
            read: true,
            apply: true,
            ..Allows::default()
        },
    );
}

#[test]
fn a_role_at_the_grant_limit_leaves_its_page_unmigrated_and_stays_editable() {
    let (mut opened, _, _, roles) = migrated_trips(false, |page| {
        vec![
            (1..MAX_GRANTS)
                .map(|_| Grant {
                    target: Target::Workspace,
                    allows: Allows::default(),
                })
                .chain([Grant {
                    target: Target::Page(page.clone()),
                    allows: Allows {
                        read: true,
                        ..Allows::default()
                    },
                }])
                .collect(),
        ]
    });

    assert!(
        opened.tables().unwrap().is_empty(),
        "a Role at the grant limit cannot take the migrated grant, so its Page stays unmigrated"
    );
    let role = opened.role(&roles[0]).unwrap();
    assert_eq!(role.setup.grants.len(), MAX_GRANTS);
    apply(
        &mut opened,
        Mutation::SetRole {
            role: role.id.clone(),
            setup: RoleSetup {
                name: "Renamed".into(),
                ..role.setup
            },
        },
    )
    .unwrap();
}

#[test]
fn a_migrated_table_is_listed_as_the_linker_of_the_table_it_links_to() {
    let Legacy {
        store,
        places,
        trips,
        ..
    } = legacy_linked_tables();
    let mut opened = Workspace::open(store).unwrap();
    assert_eq!(opened.link_dependents(&places).unwrap(), [trips]);
}

#[test]
fn a_legacy_database_view_keeps_its_sort_and_filter_as_its_table_view() {
    use automerge::transaction::Transactable;

    use crate::model::{self, ROW_FILTER, ROW_SORT, VIEWS};

    let mut source = Workspace::create(PersonId::new("benni"), MemoryStore::default()).unwrap();
    let (area, _) = new_page(&mut source);
    let Created::Table(trips) = created(
        &mut source,
        Mutation::CreateTable {
            id: None,
            area,
            name: "Trips".into(),
        },
    ) else {
        panic!("a Table")
    };
    let Created::Field(amount) = created(
        &mut source,
        Mutation::AddField {
            block: trips.clone(),
            place: Place::Last,
            name: "Amount".into(),
            kind: FieldKind::Number,
        },
    ) else {
        panic!("a Field")
    };
    let mut source = source.into_store();

    let mut workspace = Workspace::create(PersonId::new("benni"), MemoryStore::default()).unwrap();
    let (_, page) = new_page(&mut workspace);
    let mut store = workspace.into_store();
    let mut doc = legacy_page(&mut store, &page);
    copy_database(&mut source, &trips, "Trips", &mut doc, "trips-view", "a0");
    let view = model::live(&doc, VIEWS, "trips-view").unwrap();
    doc.put(
        &view,
        ROW_SORT,
        format!(r#"[{{"field":"{}","descending":true}}]"#, amount.as_str()),
    )
    .unwrap();
    doc.put(
        &view,
        ROW_FILTER,
        format!(
            r#"[{{"field":"{}","matches":"NotEmpty"}}]"#,
            amount.as_str()
        ),
    )
    .unwrap();
    let legacy = legacy_store(store, vec![(page.clone(), doc)]);

    let mut opened = Workspace::open(legacy).unwrap();
    let views = opened.views(&page, 0, 10).unwrap();
    assert_eq!(views.len(), 1);
    assert_eq!(views[0].kind, BlockKind::Database);
    let setup = &views[0].tabs[0].setup;
    assert_eq!(
        setup.sorts,
        vec![crate::Sort {
            field: amount.clone(),
            descending: true,
        }]
    );
    assert_eq!(setup.filters.len(), 1);
}

#[test]
fn restoring_a_revision_from_before_the_migration_shows_the_table_view_not_a_placeholder() {
    use crate::model::{self, BLOCKS};

    let mut source = Workspace::create(PersonId::new("benni"), MemoryStore::default()).unwrap();
    let (area, _) = new_page(&mut source);
    let Created::Table(trips) = created(
        &mut source,
        Mutation::CreateTable {
            id: None,
            area,
            name: "Trips".into(),
        },
    ) else {
        panic!("a Table")
    };
    let mut source = source.into_store();

    let mut workspace = Workspace::create(PersonId::new("benni"), MemoryStore::default()).unwrap();
    let (_, page) = new_page(&mut workspace);
    copy_database(
        &mut source,
        &trips,
        "Trips",
        workspace.page_doc(&page).unwrap(),
        "trips-view",
        "a0",
    );
    let point = apply(
        &mut workspace,
        Mutation::AddSection {
            id: None,
            page: page.clone(),
            after: None,
            text: "Later".into(),
        },
    )
    .unwrap()
    .action;
    let mut store = workspace.into_store();
    store.index(&[], Some(0)).unwrap();

    let mut opened = Workspace::open(store).unwrap();
    assert_eq!(opened.tables().unwrap().len(), 1);
    opened
        .restore(&Actor::Person(PersonId::new("benni")), &page, &point)
        .unwrap();
    let views = opened.views(&page, 0, 10).unwrap();
    let database: Vec<_> = views
        .iter()
        .filter(|view| view.kind == BlockKind::Database)
        .collect();
    assert_eq!(database.len(), 1);
    assert_eq!(database[0].block, trips);
    assert!(model::live(opened.page_doc(&page).unwrap(), BLOCKS, trips.as_str()).is_none());
}

#[test]
fn undoing_back_to_a_database_block_from_before_the_migration_shows_the_table_view() {
    use automerge::transaction::Transactable;

    use crate::model::{self, BLOCK, BLOCKS, KIND, NAME, SORT, TABLE, VIEWS};

    let mut workspace = Workspace::create(PersonId::new("benni"), MemoryStore::default()).unwrap();
    let (area, page) = new_page(&mut workspace);
    let Created::Table(trips) = created(
        &mut workspace,
        Mutation::CreateTable {
            id: None,
            area,
            name: "Trips".into(),
        },
    ) else {
        panic!("a Table")
    };
    let doc = workspace.page_doc(&page).unwrap();
    model::insert(
        doc,
        BLOCKS,
        trips.as_str(),
        &[(KIND, "database"), (NAME, "Trips")],
    )
    .unwrap();
    model::insert(
        doc,
        VIEWS,
        "trips-view",
        &[(BLOCK, trips.as_str()), (SORT, "a0")],
    )
    .unwrap();
    apply(
        &mut workspace,
        Mutation::AddSection {
            id: None,
            page: page.clone(),
            after: None,
            text: "Before".into(),
        },
    )
    .unwrap();
    let doc = workspace.page_doc(&page).unwrap();
    let view = model::live(doc, VIEWS, "trips-view").unwrap();
    doc.delete(&view, BLOCK).unwrap();
    doc.put(&view, TABLE, trips.as_str()).unwrap();
    let blocks = model::child(doc, &automerge::ROOT, BLOCKS).unwrap();
    doc.delete(&blocks, trips.as_str()).unwrap();
    apply(
        &mut workspace,
        Mutation::AddSection {
            id: None,
            page: page.clone(),
            after: None,
            text: "After".into(),
        },
    )
    .unwrap();

    workspace
        .undo(&Actor::Person(PersonId::new("benni")))
        .unwrap()
        .unwrap();
    let views = workspace.views(&page, 0, 10).unwrap();
    let database: Vec<_> = views
        .iter()
        .filter(|view| view.kind == BlockKind::Database)
        .collect();
    assert_eq!(database.len(), 1);
    assert_eq!(database[0].block, trips);
    assert!(model::live(workspace.page_doc(&page).unwrap(), BLOCKS, trips.as_str()).is_none());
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
        (Template::CanSuggest, "Can suggest"),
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
    let sort = crate::order::Order::read(doc).key_after(None).unwrap();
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
    let loaded = workspace.docs.get_mut(&Document::Page(page.clone()));
    loaded.unwrap().order = None;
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
            table: None,
            id: None,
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
            id: None,
            page: page.clone(),
            template: false,
            with: Default::default(),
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
            id: None,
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
    let refused = workspace.restore(&actor, &page, &added);
    assert_eq!(refused, Err(Error::NoChange));
    workspace.redo(&actor).unwrap();
    assert!(!shown_kinds(&mut workspace, &page).contains(&unknown));
    workspace.restore(&actor, &page, &added).unwrap();
    assert!(shown_kinds(&mut workspace, &page).contains(&unknown));
    assert_eq!(
        stored_kind(&mut workspace, &page, &block).as_deref(),
        Some("future")
    );
}

fn apply_as<S: Store>(
    workspace: &mut Workspace<S>,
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
fn a_proposal_whose_agent_has_no_host_is_denied_on_open() {
    let owner = PersonId::new("benni");
    let mut workspace = Workspace::create(owner.clone(), MemoryStore::default()).unwrap();
    let mut propose = |host: &str, name: &str, in_app: bool| {
        let agent = Actor::Agent {
            profile: AgentProfileId::new("scribe"),
            for_person: owner.clone(),
            host: host.into(),
            host_name: String::new(),
            thread: "t1".into(),
        };
        let actor = if in_app {
            Actor::App {
                app: BlockId::stored(&"b".repeat(32)),
                caller: Box::new(agent),
            }
        } else {
            agent
        };
        let mutation = Mutation::RenameWorkspace { name: name.into() };
        workspace
            .propose(actor, Origin::Cli, Permission::Owner, mutation)
            .unwrap();
    };
    propose("", "Old", false);
    propose("", "Old through an App", true);
    propose("desk", "New", false);
    propose("desk", "New through an App", true);
    let mut store = workspace.into_store();
    for _ in 0..2 {
        let mut opened = Workspace::open(store).unwrap();
        let kept: Vec<_> = opened
            .proposals()
            .unwrap()
            .into_iter()
            .map(|kept| kept.steps[0].mutation.clone())
            .collect();
        let named = |name: &str| Mutation::RenameWorkspace { name: name.into() };
        assert_eq!(kept, [named("New"), named("New through an App")]);
        let denied = opened.history(None, 10).unwrap();
        let denied = denied
            .iter()
            .filter(|action| matches!(action.operation, crate::Operation::Denied { .. }));
        assert_eq!(denied.count(), 2);
        store = opened.into_store();
    }
}

#[test]
fn an_agent_never_changes_history_or_an_app_version_directly_or_through_a_proposal() {
    let mut workspace = Workspace::create(PersonId::new("benni"), MemoryStore::default()).unwrap();
    apply(
        &mut workspace,
        Mutation::AllowAgentGrant {
            host: "desk".into(),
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
        host: "desk".into(),
        host_name: String::new(),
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

#[test]
fn an_agent_whose_role_this_version_does_not_know_may_do_nothing() {
    let mut workspace = Workspace::create(PersonId::new("benni"), MemoryStore::default()).unwrap();
    let (area, _) = new_page(&mut workspace);
    let agent = AgentProfileId::new("scribe");
    let allow = Mutation::AllowAgentGrant {
        host: "desk".into(),
        thread: "t1".into(),
        profile: agent.clone(),
        role: Template::CanEdit.id(),
        area: None,
        expires: None,
    };
    apply(&mut workspace, allow).unwrap();
    let edits = Mutation::SetAgentRole {
        agent: agent.clone(),
        role: Template::CanEdit.id(),
    };
    apply(&mut workspace, edits).unwrap();
    let doc = workspace.doc(&Document::Workspace).unwrap();
    let agents = crate::model::child(doc, &automerge::ROOT, "agents").unwrap();
    let entry = crate::model::live_in(doc, &agents, agent.as_str()).unwrap();
    doc.put(&entry, "role", "0000000000000000000000000000ffff")
        .unwrap();
    let actor = Actor::Agent {
        profile: agent,
        for_person: PersonId::new("benni"),
        host: "desk".into(),
        host_name: String::new(),
        thread: "t1".into(),
    };
    let page = Mutation::CreatePage {
        table: None,
        area,
        parent: None,
        title: "Trips".into(),
        id: None,
    };
    assert_eq!(apply_as(&mut workspace, &actor, page), Err(Error::NotFound));
    let read = workspace.cli(actor, "pages", serde_json::json!({}));
    assert_eq!(read.unwrap_err().code, "not_found");
}

#[test]
fn one_action_of_several_steps_names_every_loss_and_changes_nothing_unseen() {
    let mut workspace = Workspace::create(PersonId::new("benni"), MemoryStore::default()).unwrap();
    let (area, _) = new_page(&mut workspace);
    let table = Mutation::CreateTable {
        id: None,
        area,
        name: "People".into(),
    };
    let Created::Table(table) = created(&mut workspace, table) else {
        panic!("a Table")
    };
    let [phone, zip] = ["Phone", "Zip"].map(|name| {
        let field = Mutation::AddField {
            block: table.clone(),
            place: Place::Last,
            name: name.into(),
            kind: FieldKind::Text,
        };
        let Created::Field(field) = created(&mut workspace, field) else {
            panic!("a field")
        };
        field
    });
    let cells = [&phone, &zip].map(|field| (field.clone(), crate::Cell::Text("0660".into())));
    created(
        &mut workspace,
        Mutation::AddRow {
            block: table.clone(),
            place: Place::Last,
            cells: cells.into(),
        },
    );
    let steps = [&phone, &zip].map(|field| {
        crate::proposal::Staged::of(Mutation::SetFieldKind {
            block: table.clone(),
            field: field.clone(),
            kind: FieldKind::Number,
            several: false,
        })
    });
    let benni = Actor::Person(PersonId::new("benni"));
    let agent = Actor::Agent {
        profile: AgentProfileId::new("scribe"),
        for_person: PersonId::new("benni"),
        host: "desk".into(),
        host_name: String::new(),
        thread: "t1".into(),
    };
    workspace
        .propose_staged(
            agent,
            Origin::Cli,
            Permission::Owner,
            steps.into(),
            Some((BlockId::stored(&"b".repeat(32)), "run".into())),
        )
        .unwrap();
    let proposal = workspace.proposals().unwrap().remove(0);
    let loss = workspace.proposed_loss(&proposal).unwrap().unwrap();
    let names: Vec<_> = loss
        .fields
        .iter()
        .map(|field| field.name.as_str())
        .collect();
    assert_eq!(names, ["Phone", "Zip"]);
    let mut allow = |told| {
        let told = workspace.approve_told(&benni, &Permission::Owner, &proposal.id, told);
        let kinds = workspace.database(&table).unwrap().unwrap().fields;
        let numbers = kinds.iter().filter(|field| field.kind == FieldKind::Number);
        (told.map(drop), numbers.count())
    };
    assert_eq!(allow(None), (Err(Error::Loses), 0));
    assert_eq!(allow(Some(&loss.mark)), (Ok(()), 2));
}

#[test]
fn a_create_under_a_given_id_makes_that_id_once_and_otherwise_changes_nothing() {
    let mut workspace = Workspace::create(PersonId::new("benni"), MemoryStore::default()).unwrap();
    let (area, page) = new_page(&mut workspace);
    let id = PageId::parse("0123456789abcdef0123456789abcdef").unwrap();
    let create = |title: &str| Mutation::CreatePage {
        table: None,
        area: area.clone(),
        parent: None,
        title: title.into(),
        id: Some(id.clone()),
    };
    assert_eq!(
        created(&mut workspace, create("Porto")),
        Created::Page(id.clone())
    );
    let before = workspace.pages(&area).unwrap();
    assert!(matches!(
        apply(&mut workspace, create("Faro")),
        Err(Error::Refused(_))
    ));
    assert_eq!(workspace.pages(&area).unwrap(), before);

    let (_, view) = add_text(&mut workspace, &page, None, "one\ntwo\nthree");
    let id = ViewId::parse("fedcba9876543210fedcba9876543210").unwrap();
    let split = |at| Mutation::BreakSection {
        page: page.clone(),
        view: view.clone(),
        at,
        id: Some(id.clone()),
    };
    let Created::Block { view: made, .. } = created(&mut workspace, split(8)) else {
        panic!("a Section")
    };
    assert_eq!(made, id);
    let before = workspace.views(&page, 0, 10).unwrap();
    assert!(matches!(
        apply(&mut workspace, split(4)),
        Err(Error::Refused(_))
    ));
    assert_eq!(workspace.views(&page, 0, 10).unwrap(), before);
}

#[test]
fn a_duplicate_or_import_that_fails_leaves_no_page_behind() {
    let mut workspace = Workspace::create(PersonId::new("benni"), Flaky::default()).unwrap();
    let (area, page) = new_page(&mut workspace);
    add_text(&mut workspace, &page, None, "Five days");
    let mut store = workspace.into_store();
    store.unreadable = Some(Document::Page(page.clone()));
    let mut workspace = Workspace::open(store).unwrap();
    let duplicate = Mutation::DuplicatePage {
        page,
        template: false,
        with: Default::default(),
        id: None,
    };
    let import = Mutation::ImportMarkdown {
        area: area.clone(),
        parent: None,
        files: vec![crate::MarkdownFile {
            path: "Trip.md".into(),
            text: "Five days\n\n| City |\n| --- |\n| Lisbon |\n".into(),
        }],
        images: Vec::new(),
    };
    let pages = workspace.pages(&area).unwrap();
    for (indexed_failing, mutation) in [(false, &duplicate), (true, &import), (true, &duplicate)] {
        if indexed_failing {
            workspace.store.unreadable = None;
        }
        workspace.store.indexed_failing = indexed_failing;
        assert!(matches!(
            apply(&mut workspace, mutation.clone()),
            Err(Error::Storage(_))
        ));
        assert_eq!(workspace.pages(&area).unwrap(), pages);
        let mut loaded = Vec::new();
        workspace.retain_loaded(|document| {
            loaded.push(document.clone());
            true
        });
        for document in loaded {
            if let Document::Page(id) = document
                && pages.iter().all(|page| page.id != id)
            {
                assert_eq!(
                    workspace.views(&id, 0, 10),
                    Err(Error::NotFound),
                    "{mutation:?}"
                );
            }
        }
    }
}

fn annotated() -> (Workspace<MemoryStore>, PageId, BlockId) {
    use crate::Mutation::AddMediaBlock;
    let mut workspace = Workspace::create(PersonId::new("benni"), MemoryStore::default()).unwrap();
    let (_, page) = new_page(&mut workspace);
    let owner = Actor::Person(PersonId::new("benni"));
    let mut upload = workspace.begin_upload(&owner, 7).unwrap();
    workspace.upload(&mut upload, b"%PDF-1.").unwrap();
    let attachment = workspace.finish_upload(upload).unwrap();
    let media = AddMediaBlock {
        id: None,
        page: page.clone(),
        after: None,
        name: "Rental agreement.pdf".into(),
        media_type: "application/pdf".into(),
        attachment: attachment.id,
    };
    let Created::Block { block: pdf, .. } = created(&mut workspace, media) else {
        panic!("a Block")
    };
    (workspace, page, pdf)
}

fn ink(doc_page: u32, content: crate::Content) -> crate::Element {
    crate::Element {
        frame: crate::Frame {
            x: 1.0,
            y: 2.0,
            width: 3.0,
            height: 4.0,
            rotation: 0.0,
        },
        color: crate::InkColor::Text,
        width: 1,
        doc_page,
        content,
        binding: crate::Binding::default(),
        replaces: None,
    }
}

fn box_on(doc_page: u32) -> crate::Element {
    ink(
        doc_page,
        crate::Content::Shape {
            shape: crate::Shape::Rectangle,
            seed: 1,
        },
    )
}

fn stroke(
    doc_page: u32,
    points: usize,
    mut point: impl FnMut(usize) -> [f32; 3],
) -> crate::Element {
    let points = (0..points)
        .flat_map(&mut point)
        .flat_map(f32::to_le_bytes)
        .collect();
    ink(
        doc_page,
        crate::Content::Stroke {
            pen: crate::Pen::Fountain,
            points,
        },
    )
}

fn draw(
    workspace: &mut Workspace<MemoryStore>,
    page: &PageId,
    block: &BlockId,
    add: Vec<crate::Element>,
) -> Result<Applied, Error> {
    apply(
        workspace,
        Mutation::EditDrawing {
            page: page.clone(),
            block: block.clone(),
            add,
            change: Vec::new(),
            remove: Vec::new(),
        },
    )
}

#[test]
fn a_page_document_is_refused_past_its_byte_cap_and_keeps_what_it_held() {
    let (mut workspace, page, pdf) = annotated();
    workspace.page_bytes = 256 * 1024;
    let mut seed = 7u32;
    let mut noisy = |doc_page| {
        stroke(doc_page, 100, |_| {
            [0; 3].map(|_| {
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                f32::from_bits(seed & 0xBFFF_FFFF)
            })
        })
    };
    let (refused, error) = (0..100)
        .find_map(|doc_page| {
            let add = (0..20).map(|_| noisy(doc_page)).collect();
            draw(&mut workspace, &page, &pdf, add)
                .err()
                .map(|error| (doc_page, error))
        })
        .unwrap();
    assert_eq!((refused > 1, error), (true, Error::TooLarge));
    for reopened in [false, true] {
        if reopened {
            workspace.close_page(&page);
        }
        let mut count = |pages| {
            let read = workspace.drawing(&page, &pdf, pages).unwrap().unwrap();
            read.elements.len()
        };
        assert_eq!(count(refused - 1..refused), 20);
        assert_eq!(count(refused..refused + 1), 0);
    }
}

#[test]
fn view_tab_edits_made_on_two_replicas_both_survive_the_merge() {
    let mut workspace = Workspace::create(PersonId::new("benni"), MemoryStore::default()).unwrap();
    let (area, _) = new_page(&mut workspace);
    let Created::Sources(added) = created(
        &mut workspace,
        Mutation::AddRepositories {
            area: area.clone(),
            parent: None,
            repositories: vec![crate::Repository {
                owner: "Open-Equilibrium".into(),
                name: "watershed".into(),
            }],
        },
    ) else {
        panic!("Sources")
    };
    let source = added[0].clone();
    let mut other = Workspace::create(PersonId::new("benni"), MemoryStore::default()).unwrap();
    for document in [
        Document::Workspace,
        Document::Area(area.clone()),
        Document::Source(source.clone()),
    ] {
        let bytes = saved(&mut workspace, &document);
        replica_of(&mut other, &document, &bytes);
    }

    let open = workspace
        .source_tabs(&source)
        .unwrap()
        .into_iter()
        .find(|tab| tab.list == crate::SourceList::PullRequests && tab.name == "Open")
        .unwrap();
    apply(
        &mut workspace,
        Mutation::UpdateSourceTab {
            source: source.clone(),
            tab: open.id.clone(),
            name: "Open PRs".into(),
            setup: open.setup.clone(),
        },
    )
    .unwrap();
    apply(
        &mut other,
        Mutation::AddSourceTab {
            source: source.clone(),
            after: None,
            list: crate::SourceList::Issues,
            name: "Mine".into(),
            setup: crate::SourceTabSetup::default(),
        },
    )
    .unwrap();

    let mine = saved(&mut workspace, &Document::Source(source.clone()));
    let theirs = saved(&mut other, &Document::Source(source.clone()));
    let mut joined = merged(&mine, &theirs);
    replica_of(
        &mut workspace,
        &Document::Source(source.clone()),
        &joined.save(),
    );

    let names: Vec<(crate::SourceList, String)> = workspace
        .source_tabs(&source)
        .unwrap()
        .into_iter()
        .map(|tab| (tab.list, tab.name))
        .collect();
    assert!(names.contains(&(crate::SourceList::PullRequests, "Open PRs".into())));
    assert!(names.contains(&(crate::SourceList::Issues, "Mine".into())));
    assert_eq!(names.len(), 12);
}

#[test]
fn a_source_that_cannot_be_read_is_not_renamed_as_if_it_were_no_repository() {
    let mut workspace = Workspace::create(PersonId::new("benni"), Flaky::default()).unwrap();
    let (area, _) = new_page(&mut workspace);
    let add = Mutation::AddRepositories {
        area: area.clone(),
        parent: None,
        repositories: vec![crate::Repository {
            owner: "owner".into(),
            name: "repo".into(),
        }],
    };
    let Created::Sources(sources) = created(&mut workspace, add) else {
        panic!("a Source")
    };
    let source = sources[0].clone();
    let mut store = workspace.into_store();
    store.unreadable_once = Some(Document::Source(source.clone()));
    let mut workspace = Workspace::open(store).unwrap();
    let rename = Mutation::RenameSource {
        source,
        name: "renamed".into(),
    };
    let refused = apply(&mut workspace, rename);
    assert_eq!(refused, Err(Error::Storage("unreadable".into())));
    assert_eq!(workspace.sources(&area).unwrap()[0].name, "repo");
}

#[test]
fn a_refused_purge_keeps_where_the_source_is_read_from_on_this_device() {
    let mut workspace = Workspace::create(PersonId::new("benni"), Flaky::default()).unwrap();
    let (area, _) = new_page(&mut workspace);
    let add = Mutation::AddRepositories {
        area,
        parent: None,
        repositories: vec![crate::Repository {
            owner: "owner".into(),
            name: "repo".into(),
        }],
    };
    let Created::Sources(sources) = created(&mut workspace, add) else {
        panic!("a Source")
    };
    let source = sources[0].clone();
    let owner = Actor::Person(workspace.owner().clone());
    workspace
        .set_read_through(&owner, &source, Some("build-box"))
        .unwrap();
    workspace.store.locate(&source, "/home/benni/repo").unwrap();
    let remove = Mutation::RemoveSource {
        source: source.clone(),
    };
    apply(&mut workspace, remove).unwrap();
    let kept = |workspace: &mut Workspace<Flaky>| {
        let path = workspace.store.source_path(&source).unwrap();
        (path, workspace.store.read_through(&source).unwrap())
    };
    let purge = crate::Purge::Source(source.clone());
    workspace.store.failing = true;
    assert!(workspace.purge(&owner, &purge).is_err());
    let set = (Some("/home/benni/repo".into()), Some("build-box".into()));
    assert_eq!(kept(&mut workspace), set);
    workspace.store.failing = false;
    workspace.purge(&owner, &purge).unwrap();
    assert_eq!(kept(&mut workspace), (None, None));
}

#[test]
fn an_export_stops_reading_at_the_first_text_past_its_limit() {
    let mut workspace = Workspace::create(PersonId::new("benni"), Flaky::default()).unwrap();
    let texts = ["First", "Second"].map(|name| (name.to_owned(), Some("x".repeat(100))));
    let take_over = Mutation::TakeOver {
        host: "This Mac".into(),
        instructions: texts.into(),
        skills: Default::default(),
        mcp_servers: Default::default(),
        sets: Default::default(),
    };
    created(&mut workspace, Mutation::CreateCapabilities { id: None });
    apply(&mut workspace, take_over).unwrap();
    let content = workspace.capability_content().unwrap().unwrap();
    let held = content.of_kind(crate::capability::Kind::Instruction);
    let last = held.last().unwrap().id.page().unwrap().clone();
    let mut store = workspace.into_store();
    store.unreadable = Some(Document::Page(last));
    let mut workspace = Workspace::open(store).unwrap();
    let mut export = |limit| {
        workspace
            .export_within(capability_rules::Room::of(limit))
            .unwrap_err()
    };
    assert_eq!(export(1_000), Error::Storage("unreadable".into()));
    assert!(matches!(export(50), Error::Refused(reason) if reason.contains("8 MiB")));

    let mut workspace = Workspace::create(PersonId::new("benni"), Flaky::default()).unwrap();
    created(&mut workspace, Mutation::CreateCapabilities { id: None });
    let set = Mutation::CreateSet {
        name: "Hiring".into(),
        id: crate::SetId::parse(&"a".repeat(32)).unwrap(),
    };
    apply(&mut workspace, set).unwrap();
    let mut export = |limit| workspace.export_within(capability_rules::Room::of(limit));
    assert!(export(37).is_err() && export(38).is_ok());
}

#[test]
fn an_export_that_cannot_read_what_a_take_over_deleted_fails_instead_of_forgetting_it() {
    let mut workspace = Workspace::create(PersonId::new("benni"), Flaky::default()).unwrap();
    let servers = |text: Option<&str>| Mutation::TakeOver {
        host: "This Mac".into(),
        instructions: Default::default(),
        skills: Default::default(),
        mcp_servers: [("github".to_owned(), text.map(str::to_owned))].into(),
        sets: Default::default(),
    };
    created(&mut workspace, Mutation::CreateCapabilities { id: None });
    apply(&mut workspace, servers(Some("{\"command\": \"gh\"}"))).unwrap();
    let tree = workspace.capabilities().unwrap().unwrap();
    let github = tree.mcp_servers[0].code.clone();
    apply(&mut workspace, servers(None)).unwrap();
    assert_eq!(workspace.export_capabilities().unwrap().taken.len(), 1);
    let mut store = workspace.into_store();
    store.unreadable = Some(Document::Code(github));
    let mut workspace = Workspace::open(store).unwrap();
    let export = workspace.export_capabilities();
    assert_eq!(export.unwrap_err(), Error::Storage("unreadable".into()));
}

#[test]
fn a_table_that_cannot_be_read_is_never_taken_for_a_page_or_row_that_is_gone() {
    let mut workspace = Workspace::create(PersonId::new("benni"), Flaky::default()).unwrap();
    let (area, board) = new_page(&mut workspace);
    let mut tables = ["Tickets", "Tasks"].map(|name| {
        let table = Mutation::CreateTable {
            id: None,
            area: area.clone(),
            name: name.into(),
        };
        let Created::Table(table) = created(&mut workspace, table) else {
            panic!("a Table")
        };
        table
    });
    tables.sort();
    let pages = tables.clone().map(|table| {
        let add = Mutation::AddRow {
            block: table.clone(),
            place: Place::Last,
            cells: Vec::new(),
        };
        let Created::Row(row) = created(&mut workspace, add) else {
            panic!("a row")
        };
        workspace.row_page(&table, &row).unwrap()
    });
    for (page, table) in [(&board, &tables[0]), (&pages[0], &tables[1])] {
        let view = Mutation::AddTableView {
            page: page.clone(),
            after: None,
            table: table.clone(),
            title: String::new(),
            tabs: Vec::new(),
        };
        apply(&mut workspace, view).unwrap();
    }
    let mut store = workspace.into_store();
    for (page, table, other) in [
        (&pages[0], &tables[0], &tables[1]),
        (&pages[1], &tables[1], &tables[0]),
    ] {
        store.unreadable = Some(Document::Table(table.clone()));
        let mut workspace = Workspace::open(store).unwrap();
        let unreadable = Err(Error::Storage("unreadable".into()));
        assert_eq!(workspace.row_place(page), unreadable);
        let read = serde_json::json!({"page": page.to_string()});
        let owner = Actor::Person(PersonId::new("benni"));
        let failed = workspace.cli(owner, "page read", read).unwrap_err();
        assert_eq!(failed.code, "failed");
        store = workspace.into_store();
        store.unreadable = Some(Document::Table(other.clone()));
        let mut workspace = Workspace::open(store).unwrap();
        assert!(workspace.row_place(page).unwrap().is_some());
        store = workspace.into_store();
    }
    store.unreadable = Some(Document::Table(tables[0].clone()));
    let mut workspace = Workspace::open(store).unwrap();
    let owner = Actor::Person(PersonId::new("benni"));
    let read = serde_json::json!({"table": tables[1].to_string()});
    let failed = workspace.cli(owner, "table read", read).unwrap_err();
    assert_eq!(failed.code, "failed");
    assert!(!workspace.is_table_loaded(&tables[1]));
}

struct Varied {
    workspace: Workspace<Flaky>,
    mutations: Vec<Mutation>,
}

fn varied() -> Varied {
    let mut workspace = Workspace::create(PersonId::new("benni"), Flaky::default()).unwrap();
    let (area, page) = new_page(&mut workspace);
    let (block, first) = add_text(&mut workspace, &page, None, "one two");
    let (_, second) = add_text(&mut workspace, &page, Some(first.clone()), "three");
    let table = |workspace: &mut Workspace<Flaky>, name: &str| {
        let add = Mutation::AddDatabaseBlock {
            id: None,
            page: page.clone(),
            after: None,
            name: name.into(),
            layout: Layout::Table,
        };
        let Created::Block { block, .. } = created(workspace, add) else {
            panic!("a Table")
        };
        let field = workspace.database(&block).unwrap().unwrap().fields[0]
            .id
            .clone();
        (block, field)
    };
    let row = |workspace: &mut Workspace<Flaky>, table: &BlockId, cells| {
        let add = Mutation::AddRow {
            block: table.clone(),
            place: Place::Last,
            cells,
        };
        let Created::Row(row) = created(workspace, add) else {
            panic!("a row")
        };
        row
    };
    let text = |text: &str| crate::Cell::Text(text.into());
    let (costs, name) = table(&mut workspace, "Costs");
    let rent = row(&mut workspace, &costs, vec![(name.clone(), text("Rent"))]);
    let food = row(&mut workspace, &costs, vec![(name.clone(), text("Food"))]);
    let (deals, deal) = table(&mut workspace, "Deals");
    let Created::Field(link) = created(
        &mut workspace,
        Mutation::AddField {
            block: deals.clone(),
            place: Place::Last,
            name: "Cost".into(),
            kind: FieldKind::Link,
        },
    ) else {
        panic!("a field")
    };
    let link_to = Mutation::SetFieldLink {
        block: deals.clone(),
        field: link.clone(),
        table: Some(costs.clone()),
    };
    apply(&mut workspace, link_to).unwrap();
    for (name, linked) in [("Flat", &rent), ("Dinner", &food)] {
        let cells = vec![
            (deal.clone(), text(name)),
            (link.clone(), crate::Cell::Links(vec![linked.clone()])),
        ];
        row(&mut workspace, &deals, cells);
    }
    let cell = |value| Mutation::SetCell {
        block: costs.clone(),
        row: rent.clone(),
        field: name.clone(),
        value,
    };
    let mutations = vec![
        Mutation::EditSection {
            page: page.clone(),
            block: block.clone(),
            edits: vec![
                crate::SectionEdit::Splice {
                    at: 4,
                    delete: 2,
                    insert: "x".into(),
                },
                crate::SectionEdit::Split {
                    at: 3,
                    style: crate::TextStyle::Bullet,
                },
            ],
        },
        Mutation::MoveViews {
            page: page.clone(),
            first: second.clone(),
            last: second.clone(),
            after: None,
        },
        cell(text("Lease")),
        cell(crate::Cell::Empty),
        Mutation::MoveRow {
            block: costs.clone(),
            row: rent.clone(),
            place: Place::Last,
            group: None,
            from: None,
            sub: None,
        },
        Mutation::AddRow {
            block: costs.clone(),
            place: Place::First,
            cells: vec![(name.clone(), text("Travel"))],
        },
        Mutation::RemoveRow {
            block: costs.clone(),
            row: rent.clone(),
        },
        Mutation::RenameField {
            block: costs.clone(),
            field: name.clone(),
            name: "Item".into(),
        },
        Mutation::EditSection {
            page: page.clone(),
            block: block.clone(),
            edits: vec![crate::SectionEdit::Style {
                at: 3,
                style: crate::TextStyle::Quote,
            }],
        },
        Mutation::EditSection {
            page: page.clone(),
            block: block.clone(),
            edits: vec![
                crate::SectionEdit::Indent { at: 3, level: 1 },
                crate::SectionEdit::Split {
                    at: 8,
                    style: crate::TextStyle::Bullet,
                },
                crate::SectionEdit::Splice {
                    at: 3,
                    delete: 6,
                    insert: String::new(),
                },
            ],
        },
        Mutation::RemoveView {
            page: page.clone(),
            view: second.clone(),
        },
        Mutation::TurnIntoCode {
            page: page.clone(),
            view: first,
            at: 0,
            id: None,
        },
        Mutation::RenamePage {
            page: page.clone(),
            title: "Porto".into(),
        },
        Mutation::CreatePage {
            table: None,
            id: None,
            area,
            parent: None,
            title: "Faro".into(),
        },
        Mutation::RenameDatabase {
            block: deals,
            name: "Trades".into(),
        },
        Mutation::DeleteTable { block: costs },
        Mutation::DeletePage { page },
    ];
    Varied {
        workspace,
        mutations,
    }
}

fn read(workspace: &mut Workspace<Flaky>) -> (Vec<String>, String) {
    let mut shown = String::new();
    for table in workspace.tables().unwrap() {
        let rows = workspace.rows(&table.id, &row_query()).unwrap();
        shown.push_str(&format!("{table:?} {rows:?}"));
        for page in workspace.written_row_pages(&table.id).unwrap() {
            let views = workspace.views(&page, 0, usize::MAX).unwrap();
            shown.push_str(&format!("{page:?} {views:?}"));
        }
    }
    for area in workspace.areas().unwrap() {
        for page in workspace.pages(&area.id).unwrap() {
            let views = workspace.views(&page.id, 0, usize::MAX).unwrap();
            shown.push_str(&format!("{page:?} {views:?}"));
        }
    }
    (workspace.store.inner.index_entries(), shown)
}

fn agrees(workspace: &mut Workspace<Flaky>, step: &str) -> (Vec<String>, String) {
    let mut store = workspace.store.inner.clone();
    store.drop_index();
    let mut fresh = Workspace::open(Flaky {
        inner: store,
        ..Flaky::default()
    })
    .unwrap();
    let found = read(workspace);
    assert_eq!(found, read(&mut fresh), "after {step}");
    found
}

#[test]
fn undo_and_redo_leave_the_search_index_and_the_rows_as_a_fresh_read_finds_them() {
    let owner = Actor::Person(PersonId::new("benni"));
    let Varied {
        mut workspace,
        mutations,
    } = varied();
    for mutation in mutations {
        let step = format!("{mutation:?}");
        let before = agrees(&mut workspace, "the last step");
        apply(&mut workspace, mutation).unwrap();
        let after = agrees(&mut workspace, &step);
        workspace.undo(&owner).unwrap().unwrap();
        assert_eq!(agrees(&mut workspace, &format!("undoing {step}")), before);
        workspace.redo(&owner).unwrap().unwrap();
        assert_eq!(agrees(&mut workspace, &format!("redoing {step}")), after);
    }
    let Varied {
        mut workspace,
        mutations,
    } = varied();
    let mut states = vec![agrees(&mut workspace, "the start")];
    for mutation in mutations {
        apply(&mut workspace, mutation).unwrap();
        states.push(agrees(&mut workspace, "a step"));
    }
    for state in states[..states.len() - 1].iter().rev() {
        workspace.undo(&owner).unwrap().unwrap();
        assert_eq!(&agrees(&mut workspace, "one more undo"), state);
    }
    for state in &states[1..] {
        workspace.redo(&owner).unwrap().unwrap();
        assert_eq!(&agrees(&mut workspace, "one more redo"), state);
    }
}

#[test]
fn a_template_with_the_pages_of_its_rows_is_indexed_as_a_fresh_read_finds_it() {
    let owner = Actor::Person(PersonId::new("benni"));
    let Varied {
        mut workspace,
        mutations,
    } = varied();
    let (Mutation::EditSection { page, .. }, Mutation::SetCell { block, row, .. }) =
        (&mutations[0], &mutations[2])
    else {
        panic!("a Page and a cell")
    };
    let about = workspace.row_page(block, row).unwrap();
    add_text(&mut workspace, &about, None, "Contract");
    let part = |part| crate::CopiedPart { part, rows: true };
    let tables = workspace.tables().unwrap().into_iter();
    let with = crate::Copied {
        tables: tables.map(|table| part(table.id)).collect(),
        ..crate::Copied::default()
    };
    let save = Mutation::DuplicatePage {
        id: None,
        page: page.clone(),
        template: true,
        with,
    };
    let area = workspace.area_of(page).unwrap();
    let Created::Page(template) = created(&mut workspace, save) else {
        panic!("a Page")
    };
    let mut states = vec![agrees(&mut workspace, "the template")];
    let make = Mutation::CreatePageFrom {
        title: None,
        id: None,
        area,
        parent: None,
        template,
    };
    apply(&mut workspace, make).unwrap();
    states.push(agrees(&mut workspace, "a Page from it"));
    workspace.undo(&owner).unwrap().unwrap();
    assert_eq!(agrees(&mut workspace, "undoing it"), states[0]);
    workspace.redo(&owner).unwrap().unwrap();
    assert_eq!(agrees(&mut workspace, "redoing it"), states[1]);
}

#[test]
fn undo_and_redo_keep_the_page_of_a_row_as_a_fresh_read_finds_it() {
    let owner = Actor::Person(PersonId::new("benni"));
    let Varied {
        mut workspace,
        mutations,
    } = varied();
    let Mutation::SetCell { block, row, .. } = &mutations[2] else {
        panic!("a cell")
    };
    let page = workspace.row_page(block, row).unwrap();
    let write = |text: &str| Mutation::AddSection {
        id: None,
        page: page.clone(),
        after: None,
        text: text.into(),
    };
    let steps = [
        write("Contract"),
        mutations[2].clone(),
        write("Deposit"),
        mutations[4].clone(),
        mutations[6].clone(),
    ];
    let mut states = vec![agrees(&mut workspace, "the start")];
    for mutation in steps {
        let step = format!("{mutation:?}");
        let before = states.last().unwrap().clone();
        apply(&mut workspace, mutation).unwrap();
        let after = agrees(&mut workspace, &step);
        workspace.store.written_index.clear();
        workspace.undo(&owner).unwrap().unwrap();
        let rows = workspace.store.written_index.iter();
        let others = rows
            .filter(|write| write.found == crate::Found::Row)
            .filter(|write| write.id.starts_with(block.as_str()))
            .filter(|write| write.id != crate::workspace_index::row_key(block, row));
        assert_eq!(others.count(), 0, "undoing {step}");
        assert_eq!(agrees(&mut workspace, &format!("undoing {step}")), before);
        workspace.redo(&owner).unwrap().unwrap();
        assert_eq!(agrees(&mut workspace, &format!("redoing {step}")), after);
        states.push(after);
    }
    for (at, state) in states[..states.len() - 1].iter().enumerate().rev() {
        workspace.undo(&owner).unwrap().unwrap();
        assert_eq!(&agrees(&mut workspace, &format!("undoing to {at}")), state);
    }
}

#[test]
fn a_revert_on_the_page_of_a_row_marks_only_that_row() {
    let owner = Actor::Person(PersonId::new("benni"));
    let Varied {
        mut workspace,
        mutations,
    } = varied();
    let Mutation::SetCell { block, row, .. } = &mutations[2] else {
        panic!("a cell")
    };
    let page = workspace.row_page(block, row).unwrap();
    let views = ["Contract", "Deposit"].map(|text| {
        let made = Mutation::AddSection {
            id: None,
            page: page.clone(),
            after: None,
            text: text.into(),
        };
        let Created::Block { view, .. } = created(&mut workspace, made) else {
            panic!("a Section")
        };
        view
    });
    let mut remove = |view: &ViewId| {
        let gone = Mutation::RemoveView {
            page: page.clone(),
            view: view.clone(),
        };
        apply(&mut workspace, gone).unwrap().action
    };
    let actions = views.map(|view| remove(&view));
    agrees(&mut workspace, "removing both");
    workspace.store.written_index.clear();
    workspace.revert(&owner, &actions[..1]).unwrap();
    let written: Vec<&String> = workspace
        .store
        .written_index
        .iter()
        .filter(|write| write.found == Found::Row && write.id.starts_with(block.as_str()))
        .map(|write| &write.id)
        .collect();
    let own = crate::workspace_index::row_key(block, row);
    assert!(written.iter().all(|id| **id == own), "{written:?}");
    agrees(&mut workspace, "reverting the first");
    let rows = workspace.database_index(block).unwrap().1;
    let marked = rows.rows.iter().filter(|row| row.written);
    assert_eq!(marked.map(|row| &row.id).collect::<Vec<_>>(), [row]);
}

#[test]
fn undoing_a_cell_writes_the_search_entry_of_its_row_alone() {
    let owner = Actor::Person(PersonId::new("benni"));
    let Varied {
        mut workspace,
        mut mutations,
    } = varied();
    let rename = mutations.swap_remove(2);
    let Mutation::SetCell { block, row, .. } = &rename else {
        panic!("a cell")
    };
    let row = crate::workspace_index::row_key(block, row);
    apply(&mut workspace, rename.clone()).unwrap();
    workspace.store.written_index.clear();
    workspace.undo(&owner).unwrap().unwrap();
    let written: Vec<&str> = workspace
        .store
        .written_index
        .iter()
        .filter_map(|write| Some(write.entry.as_ref()?.text.as_str()))
        .collect();
    assert_eq!(workspace.store.written_index[0].id, row);
    assert_eq!(written, ["Rent", "Flat, Rent"]);
}

#[test]
fn the_patches_of_a_change_match_a_comparison_of_the_whole_document() {
    let owner = Actor::Person(PersonId::new("benni"));
    let Varied {
        mut workspace,
        mutations,
    } = varied();
    for mutation in mutations {
        apply(&mut workspace, mutation).unwrap();
        workspace.undo(&owner).unwrap().unwrap();
        workspace.redo(&owner).unwrap().unwrap();
    }
    let mut compared = 0;
    for action in workspace.history(None, usize::MAX).unwrap() {
        for (document, hash) in &action.changes {
            let doc = workspace.doc(document).unwrap();
            let change = doc.get_change_by_hash(hash).unwrap();
            let deps = change.deps().to_vec();
            assert_eq!(
                crate::patch::of_change(doc, &change),
                doc.diff(&deps, [*hash]),
            );
            compared += 1;
        }
    }
    assert!(compared > 20);
}

#[test]
fn the_newest_entries_are_read_without_the_whole_history() {
    let mut workspace = Workspace::create(PersonId::new("benni"), Flaky::default()).unwrap();
    let (area, _) = new_page(&mut workspace);
    for number in 0..300 {
        let add = Mutation::CreatePage {
            table: None,
            id: None,
            area: area.clone(),
            parent: None,
            title: format!("Page {number}"),
        };
        created(&mut workspace, add);
    }
    let query = |limit| crate::EntryQuery {
        page: None,
        actor: None,
        origin: None,
        before: None,
        block: None,
        agents: false,
        to_review: false,
        limit,
    };
    let all = workspace.entries(&query(1_000)).unwrap();
    assert_eq!((all.entries.len(), all.more), (303, false));
    for limit in [1, 63, 64, 65, 200] {
        let read = workspace.entries(&query(limit)).unwrap();
        assert_eq!(read.entries, all.entries[..limit]);
        assert!(read.more);
    }
    workspace.store.actions_read = 0;
    workspace.entries(&query(1)).unwrap();
    assert_eq!(workspace.store.actions_read, 64);
}

#[test]
fn a_revert_is_named_after_the_change_it_reverted_however_old() {
    let owner = Actor::Person(PersonId::new("benni"));
    let mut workspace = Workspace::create(PersonId::new("benni"), Flaky::default()).unwrap();
    let (_, page) = new_page(&mut workspace);
    let (_, other) = new_page(&mut workspace);
    let rename = |page: &PageId, title: String| Mutation::RenamePage {
        page: page.clone(),
        title,
    };
    let first = apply(&mut workspace, rename(&page, "Porto".into())).unwrap();
    for number in 0..300 {
        apply(&mut workspace, rename(&other, format!("Trip {number}"))).unwrap();
    }
    workspace
        .revert(&owner, std::slice::from_ref(&first.action))
        .unwrap();
    workspace.undo(&owner).unwrap().unwrap();
    workspace.redo(&owner).unwrap().unwrap();
    let query = crate::EntryQuery {
        page: None,
        actor: None,
        origin: None,
        before: None,
        block: None,
        agents: false,
        to_review: false,
        limit: 3,
    };
    workspace.store.actions_read = 0;
    let entries = workspace.entries(&query).unwrap().entries;
    let titles: Vec<&str> = entries.iter().map(|entry| entry.title.as_str()).collect();
    let reverted = "Reverted: Renamed a Page to “Porto”";
    assert_eq!(
        titles,
        [
            format!("Redo: {reverted}"),
            format!("Undo: {reverted}"),
            reverted.into()
        ]
    );
    assert_eq!(workspace.store.actions_read, 66);
}

#[test]
fn a_long_chain_of_reverts_is_named_up_to_a_bound_and_each_action_read_once() {
    let owner = Actor::Person(PersonId::new("benni"));
    let mut workspace = Workspace::create(PersonId::new("benni"), Flaky::default()).unwrap();
    let (_, page) = new_page(&mut workspace);
    let (_, other) = new_page(&mut workspace);
    let rename = |page: &PageId, title: String| Mutation::RenamePage {
        page: page.clone(),
        title,
    };
    let mut last = apply(&mut workspace, rename(&page, "Porto".into())).unwrap();
    for _ in 0..40 {
        last = workspace
            .revert(&owner, std::slice::from_ref(&last.action))
            .unwrap();
    }
    for number in 0..300 {
        apply(&mut workspace, rename(&other, format!("Trip {number}"))).unwrap();
    }
    workspace
        .revert(&owner, std::slice::from_ref(&last.action))
        .unwrap();
    workspace.undo(&owner).unwrap().unwrap();
    let query = crate::EntryQuery {
        page: None,
        actor: None,
        origin: None,
        before: None,
        block: None,
        agents: false,
        to_review: false,
        limit: 2,
    };
    workspace.store.actions_found.clear();
    let entries = workspace.entries(&query).unwrap().entries;
    let titles: Vec<&str> = entries.iter().map(|entry| entry.title.as_str()).collect();
    assert_eq!(
        titles,
        [
            format!("Undo: {}a change", "Reverted: ".repeat(31)),
            format!("{}a change", "Reverted: ".repeat(32)),
        ]
    );
    let found = &workspace.store.actions_found;
    let once: std::collections::HashSet<&ActionId> = found.iter().collect();
    assert!(!found.is_empty() && found.len() == once.len() && found.len() <= 32);
}

#[test]
fn the_history_of_an_import_reads_none_of_its_pages_and_knows_the_last_edit() {
    let reads = [3, 60].map(|pages| {
        let mut workspace = Workspace::create(PersonId::new("benni"), Flaky::default()).unwrap();
        let (area, _) = new_page(&mut workspace);
        let files = (0..pages).map(|number| crate::MarkdownFile {
            path: format!("Trip {number}.md"),
            text: "Porto".into(),
        });
        let import = Mutation::ImportMarkdown {
            area: area.clone(),
            parent: None,
            files: files.collect(),
            images: Vec::new(),
        };
        let Created::Page(page) = created(&mut workspace, import) else {
            panic!("a Page")
        };
        let title = "Lisbon".into();
        let rename = Mutation::RenamePage {
            page: page.clone(),
            title,
        };
        apply(&mut workspace, rename).unwrap();
        let query = |page: Option<&PageId>| crate::EntryQuery {
            page: page.cloned(),
            actor: None,
            origin: None,
            before: None,
            block: None,
            agents: false,
            to_review: false,
            limit: 10,
        };
        workspace.retain_loaded(|_| false);
        workspace.store.chunk_reads = 0;
        let entries = workspace.entries(&query(None)).unwrap().entries;
        let (first, later) = entries.split_last().unwrap();
        assert!(later.len() == 4 && later.iter().all(|entry| entry.revertable));
        assert!(!first.revertable);
        let reads = workspace.store.chunk_reads;

        let newest = &workspace.entries(&query(Some(&page))).unwrap().entries[0];
        let expected = (newest.at, newest.actor.clone());
        assert_eq!(workspace.last_edit(&page).unwrap(), Some(expected));
        reads
    });
    assert_eq!(reads[0], reads[1]);
}

#[test]
fn templates_are_listed_without_reading_every_page_for_each() {
    let read = [3, 60].map(|pages| {
        let mut workspace =
            Workspace::create(PersonId::new("benni"), MemoryStore::default()).unwrap();
        let (area, page) = new_page(&mut workspace);
        for number in 0..pages {
            let create = Mutation::CreatePage {
                id: None,
                table: None,
                area: area.clone(),
                parent: None,
                title: format!("Trip {number}"),
            };
            apply(&mut workspace, create).unwrap();
        }
        for _ in 0..4 {
            let copy = Mutation::DuplicatePage {
                page: page.clone(),
                template: true,
                with: crate::Copied::default(),
                id: None,
            };
            apply(&mut workspace, copy).unwrap();
        }
        let owner = Actor::Person(PersonId::new("benni"));
        crate::model::ENTRIES.set(0);
        let (listed, _) = workspace
            .cli(owner, "templates", serde_json::json!({}))
            .unwrap();
        assert!(listed.as_array().unwrap().len() > 5);
        crate::model::ENTRIES.get()
    });
    assert_eq!(read[1] - read[0], 3 * 57);
}

#[test]
fn a_table_linked_with_a_followed_one_stays_loaded_and_another_does_not() {
    let Varied { mut workspace, .. } = varied();
    let (_, page) = new_page(&mut workspace);
    let add = Mutation::AddDatabaseBlock {
        id: None,
        page,
        after: None,
        name: "Trips".into(),
        layout: Layout::Table,
    };
    created(&mut workspace, add);
    let tables = workspace.tables().unwrap();
    let id = |name: &str| {
        let table = tables.iter().find(|table| table.name == name).unwrap();
        table.id.clone()
    };
    let (costs, deals, trips) = (id("Costs"), id("Deals"), id("Trips"));
    let mut reads_of = |followed: &BlockId, read: &BlockId| {
        for table in [&costs, &deals, &trips] {
            workspace.rows(table, &row_query()).unwrap();
        }
        workspace.retain_loaded(
            |document| matches!(document, Document::Table(table) if table == followed),
        );
        workspace.store.chunk_reads = 0;
        workspace.rows(read, &row_query()).unwrap();
        workspace.store.chunk_reads
    };
    assert_eq!(reads_of(&deals, &deals), 0);
    assert_eq!(reads_of(&costs, &deals), 0);
    assert_eq!(reads_of(&deals, &trips), 1);
    assert_eq!(reads_of(&trips, &costs), 1);
}

#[test]
fn a_formula_column_reads_its_columns_from_the_store_once_for_all_rows() {
    let mut workspace = Workspace::create(PersonId::new("benni"), Flaky::default()).unwrap();
    let (_, page) = new_page(&mut workspace);
    let add = Mutation::AddDatabaseBlock {
        id: None,
        page: page.clone(),
        after: None,
        name: "Costs".into(),
        layout: Layout::Table,
    };
    let Created::Block { block: table, .. } = created(&mut workspace, add) else {
        panic!("a Table")
    };
    let field = |workspace: &mut Workspace<Flaky>, name: &str, kind| {
        let add = Mutation::AddField {
            block: table.clone(),
            place: Place::Last,
            name: name.into(),
            kind,
        };
        let Created::Field(field) = created(workspace, add) else {
            panic!("a field")
        };
        field
    };
    let kind = field(&mut workspace, "Kind", FieldKind::Text);
    let amount = field(&mut workspace, "Amount", FieldKind::Number);
    let shares: Vec<_> = [
        format!("{{{amount}}} / SUM({{{table}.{amount}}})"),
        format!("SUMIF({{{table}.{kind}}}, {{{kind}}}, {{{table}.{amount}}})"),
        format!("SUMIF({{{table}.{kind}}}, \"Food\", {{{table}.{amount}}})"),
        format!("COUNTIF({{{table}.{amount}}}, {{{amount}}})"),
    ]
    .into_iter()
    .map(|formula| {
        let shown = field(&mut workspace, "Shown", FieldKind::Formula);
        let set = Mutation::SetFieldFormula {
            block: table.clone(),
            field: shown.clone(),
            formula,
        };
        apply(&mut workspace, set).unwrap();
        shown
    })
    .collect();
    let mut reads = Vec::new();
    for _ in 0..2 {
        for (of, value) in [("Rent", 900.0), ("Food", 60.0), ("Food", 40.0)] {
            let add = Mutation::AddRow {
                block: table.clone(),
                place: Place::Last,
                cells: vec![
                    (kind.clone(), crate::Cell::Text(of.into())),
                    (amount.clone(), crate::Cell::Number(value)),
                ],
            };
            apply(&mut workspace, add).unwrap();
        }
        workspace.store.chunk_reads = 0;
        let rows = workspace.rows(&table, &row_query()).unwrap().rows;
        reads.push((rows.len(), workspace.store.chunk_reads));
        let times = rows.len() as f64 / 3.0;
        for (row, expected) in rows.iter().zip([
            [0.9 / times, 900.0 * times, 100.0 * times, times],
            [0.06 / times, 100.0 * times, 100.0 * times, times],
            [0.04 / times, 100.0 * times, 100.0 * times, times],
        ]) {
            let shown: Vec<_> = shares
                .iter()
                .map(|field| {
                    let computed = row.computed.iter().find(|(id, _)| id == field);
                    computed.unwrap().1.clone()
                })
                .collect();
            assert_eq!(shown, expected.map(crate::Value::Number));
        }
    }
    assert_eq!(reads[0].0 * 2, reads[1].0);
    assert_eq!(reads[0].1, reads[1].1, "{reads:?}");
}

#[test]
fn the_indexed_text_of_a_section_is_its_paragraphs_as_shown() {
    let mut workspace = Workspace::create(PersonId::new("benni"), MemoryStore::default()).unwrap();
    let (_, page) = new_page(&mut workspace);
    let (block, _) = add_text(&mut workspace, &page, None, "\u{1f6b2} one\n\ntwo\nthree");
    let value = |at, formula: &str| crate::SectionEdit::Value {
        at,
        formula: formula.into(),
    };
    let edit = Mutation::EditSection {
        page: page.clone(),
        block: block.clone(),
        edits: vec![
            value(16, "20 + 2"),
            value(13, "40 + 2"),
            value(13, "40 + 2"),
            crate::SectionEdit::Mark {
                start: 3,
                end: 15,
                mark: crate::TextMark::Bold,
            },
            value(1, "UPPER(\"a\")"),
            crate::SectionEdit::Splice {
                at: 5,
                delete: 0,
                insert: "\u{fffc}".into(),
            },
        ],
    };
    apply(&mut workspace, edit).unwrap();
    let shown = text_of(&mut workspace, &page, &block).unwrap();
    assert_eq!(shown.matches("42").count(), 2);
    assert_eq!(shown.split('\n').count(), 4);
    assert_eq!(shown.matches('\u{fffc}').count(), 1);
    let doc = workspace.doc(&Document::Page(page)).unwrap();
    assert_eq!(crate::model::section_text(doc, block.as_str()), Some(shown));
}

struct Shown {
    workspace: Workspace<Flaky>,
    page: PageId,
    view: ViewId,
    tables: Vec<BlockId>,
}

fn view_over(tables: usize) -> Shown {
    let mut workspace = Workspace::create(PersonId::new("benni"), Flaky::default()).unwrap();
    let (area, page) = new_page(&mut workspace);
    let tables: Vec<BlockId> = (0..tables)
        .map(|nth| {
            let table = Mutation::CreateTable {
                id: None,
                area: area.clone(),
                name: format!("Table {nth}"),
            };
            match created(&mut workspace, table) {
                Created::Table(table) => table,
                other => panic!("a Table, not {other:?}"),
            }
        })
        .collect();
    let view = Mutation::AddTableView {
        page: page.clone(),
        after: None,
        table: tables[0].clone(),
        title: "Everything".into(),
        tabs: Vec::new(),
    };
    let Created::Block { view, .. } = created(&mut workspace, view) else {
        panic!("a View")
    };
    Shown {
        workspace,
        page,
        view,
        tables,
    }
}

impl Shown {
    fn choose(&mut self, tables: &[BlockId]) -> Result<Applied, Error> {
        let choose = Mutation::SetViewTables {
            page: self.page.clone(),
            view: self.view.clone(),
            tables: tables.to_vec(),
        };
        apply(&mut self.workspace, choose)
    }

    fn reopened(self, change: impl FnOnce(&mut Flaky)) -> Self {
        let mut store = self.workspace.into_store();
        change(&mut store);
        Self {
            workspace: Workspace::open(store).unwrap(),
            ..self
        }
    }

    fn delete(&mut self, table: &BlockId) -> Result<Applied, Error> {
        let delete = Mutation::DeleteTable {
            block: table.clone(),
        };
        apply(&mut self.workspace, delete)
    }

    fn shows(&mut self) -> Vec<BlockId> {
        let view = self.workspace.view(&self.page, &self.view).unwrap();
        view.unwrap().tables().to_vec()
    }
}

#[test]
fn too_many_tables_are_refused_before_one_of_them_is_read() {
    let mut shown = view_over(1);
    let mut area = None;
    for known in shown.workspace.areas().unwrap() {
        area = Some(known.id);
    }
    let mut tables = shown.tables.clone();
    while tables.len() <= crate::MAX_VIEW_TABLES {
        let table = Mutation::CreateTable {
            id: None,
            area: area.clone().unwrap(),
            name: "More".into(),
        };
        let Created::Table(table) = created(&mut shown.workspace, table) else {
            panic!("a Table")
        };
        tables.push(table);
    }
    let mut shown = shown.reopened(|_| {});
    assert_eq!(shown.choose(&tables).unwrap_err(), Error::TooMany);
    assert!(!shown.workspace.is_table_loaded(&tables[1]));
}

#[test]
fn deleting_a_table_reads_only_the_pages_whose_views_show_it() {
    let mut shown = view_over(4);
    let [first, second, third, apart] = shown.tables.clone().try_into().unwrap();
    shown
        .choose(&[first.clone(), second.clone(), third.clone()])
        .unwrap();
    let (_, other) = new_page(&mut shown.workspace);
    let unreadable = [Document::Page(other), Document::Table(apart)];
    for document in unreadable {
        shown = shown.reopened(|store| store.unreadable = Some(document));
        shown.delete(&second).unwrap();
        assert_eq!(shown.shows(), [first.clone(), third.clone()]);
        shown.workspace.store.unreadable = None;
        apply_undo(&mut shown.workspace);
        assert_eq!(shown.shows().len(), 3);
    }
}

fn apply_undo<S: Store>(workspace: &mut Workspace<S>) {
    workspace
        .undo(&Actor::Person(PersonId::new("benni")))
        .unwrap();
}

#[test]
fn a_view_brought_back_or_met_by_a_new_index_still_leaves_a_deleted_table() {
    let mut shown = view_over(3);
    let tables = shown.tables.clone();
    let version = shown.choose(&tables).unwrap().action;
    let owner = Actor::Person(PersonId::new("benni"));
    let page = shown.page.clone();
    shown.choose(&tables[..1]).unwrap();
    shown.delete(&tables[1]).unwrap();
    apply_undo(&mut shown.workspace);
    assert_eq!(shown.shows(), tables[..1]);
    apply_undo(&mut shown.workspace);
    shown.delete(&tables[1]).unwrap();
    assert_eq!(shown.shows(), [tables[0].clone(), tables[2].clone()]);
    apply_undo(&mut shown.workspace);
    shown.choose(&tables[..1]).unwrap();
    shown.workspace.restore(&owner, &page, &version).unwrap();
    shown.delete(&tables[2]).unwrap();
    assert_eq!(shown.shows(), tables[..2]);
    apply_undo(&mut shown.workspace);
    let mut shown = shown.reopened(|store| store.inner.drop_index());
    shown.delete(&tables[1]).unwrap();
    assert_eq!(shown.shows(), [tables[0].clone(), tables[2].clone()]);
}

#[test]
fn a_view_on_a_page_is_found_without_reading_the_pages_of_rows() {
    let mut shown = view_over(3);
    let tables = shown.tables.clone();
    shown.choose(&tables[..2]).unwrap();
    let apart = Document::Table(tables[2].clone());
    let mut shown = shown.reopened(|store| store.unreadable = Some(apart));
    let read = serde_json::json!({"view": shown.view.to_string()});
    let owner = Actor::Person(PersonId::new("benni"));
    let (rows, _) = shown.workspace.cli(owner, "view rows", read).unwrap();
    assert_eq!(rows["count"], 0);
}

#[test]
fn a_page_without_its_earlier_versions_still_leaves_a_deleted_table() {
    let mut shown = view_over(3);
    let tables = shown.tables.clone();
    shown.choose(&tables).unwrap();
    let owner = Actor::Person(PersonId::new("benni"));
    let earlier = Purge::Page(shown.page.clone());
    shown.workspace.purge(&owner, &earlier).unwrap();
    shown.delete(&tables[1]).unwrap();
    assert_eq!(shown.shows(), [tables[0].clone(), tables[2].clone()]);
    shown.workspace.purge(&owner, &earlier).unwrap();
    shown.delete(&tables[0]).unwrap();
    assert_eq!(shown.shows(), tables[2..]);
}

#[test]
fn a_page_a_new_index_could_not_read_still_leaves_a_deleted_table() {
    let mut shown = view_over(4);
    let tables = shown.tables.clone();
    shown.choose(&tables[..3]).unwrap();
    let page = Document::Page(shown.page.clone());
    let mut shown = shown.reopened(|store| {
        store.inner.drop_index();
        store.unreadable = Some(page);
    });
    shown.delete(&tables[3]).unwrap();
    shown.workspace.store.unreadable = None;
    shown.delete(&tables[1]).unwrap();
    assert_eq!(shown.shows(), [tables[0].clone(), tables[2].clone()]);
    shown.delete(&tables[0]).unwrap();
    assert_eq!(shown.shows(), tables[2..3]);
}

#[test]
fn a_view_come_back_without_a_live_table_reads_as_no_table_and_can_be_removed() {
    let mut shown = view_over(2);
    let (page, view) = (shown.page.clone(), shown.view.clone());
    shown.choose(&shown.tables.clone()).unwrap();
    let remove = Mutation::RemoveView {
        page: page.clone(),
        view: view.clone(),
    };
    let removed = apply(&mut shown.workspace, remove.clone()).unwrap().action;
    for table in shown.tables.clone() {
        shown.delete(&table).unwrap();
    }
    let owner = Actor::Person(PersonId::new("benni"));
    shown.workspace.revert(&owner, &[removed]).unwrap();
    let views = |shown: &mut Shown| shown.workspace.views(&page, 0, usize::MAX).unwrap().len();
    let hidden = views(&mut shown);
    shown.workspace.show_without_table(&page, &view).unwrap();
    assert_eq!(views(&mut shown), hidden + 1);
    let read = shown
        .workspace
        .joined_tables(&Permission::Owner, &page, &view);
    let read = read.unwrap();
    assert!(read.tables.is_empty() && !read.incomplete);
    apply(&mut shown.workspace, remove).unwrap();
}

struct Chance(u64);

impl Chance {
    fn below(&mut self, limit: usize) -> usize {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 33) as usize % limit
    }

    fn some_of(&mut self, tables: &[BlockId]) -> Vec<BlockId> {
        let mut left = tables.to_vec();
        let count = 1 + self.below(left.len());
        (0..count)
            .map(|_| {
                let at = self.below(left.len());
                left.swap_remove(at)
            })
            .collect()
    }
}

impl Shown {
    fn live(&mut self) -> Vec<BlockId> {
        let live = self.workspace.tables().unwrap();
        live.into_iter().map(|table| table.id).collect()
    }

    fn found_by_reading(&mut self, table: &BlockId) -> Vec<(PageId, ViewId)> {
        let mut found = Vec::new();
        for area in self.workspace.areas().unwrap() {
            for page in self.workspace.pages(&area.id).unwrap() {
                for view in self.workspace.views(&page.id, 0, usize::MAX).unwrap() {
                    if view.joined.is_some() && view.tables().contains(table) {
                        found.push((page.id.clone(), view.id));
                    }
                }
            }
        }
        found.sort_unstable();
        found
    }

    fn chosen_at_once(&mut self, here: &[BlockId], there: &[BlockId]) {
        let document = Document::Page(self.page.clone());
        self.workspace.view(&self.page, &self.view).unwrap();
        let before = saved(&mut self.workspace, &document);
        self.choose(here).ok();
        let chunks = self.workspace.docs[&document].chunks;
        let doc = crate::model::load(&before, &automerge::ActorId::random()).unwrap();
        let loaded = crate::workspace::Loaded::new(doc, chunks);
        self.workspace.docs.insert(document.clone(), loaded);
        self.choose(there).ok();
        self.workspace.docs.remove(&document);
        let (mut changed, mut index) = (Vec::new(), Vec::new());
        self.workspace
            .changes_of(&document, None, &mut changed, &mut index)
            .unwrap();
        self.workspace.store.index(&index, None).unwrap();
    }
}

#[test]
fn the_views_over_a_table_are_found_and_none_with_another_table_goes_with_it() {
    for seed in 0..24 {
        let mut chance = Chance(seed);
        let mut shown = view_over(4);
        let owner = Actor::Person(PersonId::new("benni"));
        let mut versions = Vec::new();
        for step in 0..40 {
            let live = shown.live();
            let page = shown.page.clone();
            let view = shown.workspace.view(&page, &shown.view).unwrap();
            let done = match chance.below(10) {
                _ if live.is_empty() || view.is_none() => {
                    if let Err(refused) = shown.workspace.undo(&owner) {
                        assert!(matches!(refused, Error::Purged | Error::Conflict));
                        shown = view_over(4);
                        versions.clear();
                    }
                    "undo"
                }
                0..=2 => {
                    let chosen = chance.some_of(&live);
                    let made = shown.choose(&chosen).ok();
                    versions.extend(made.map(|made| made.action));
                    "choose"
                }
                3 => {
                    let (here, there) = (chance.some_of(&live), chance.some_of(&live));
                    shown.chosen_at_once(&here, &there);
                    "merge"
                }
                4 => {
                    shown.workspace.undo(&owner).ok();
                    "undo"
                }
                5 if !versions.is_empty() => {
                    let version = &versions[chance.below(versions.len())];
                    shown.workspace.restore(&owner, &page, version).ok();
                    "restore"
                }
                6 => {
                    let earlier = Purge::Page(page.clone());
                    shown.workspace.purge(&owner, &earlier).unwrap();
                    "purge"
                }
                7 => {
                    let failing = chance.below(2) == 0;
                    let unread = Document::Page(page.clone());
                    shown = shown.reopened(|store| {
                        store.inner.drop_index();
                        store.unreadable = failing.then_some(unread);
                    });
                    shown.workspace.store.unreadable = None;
                    "rebuild"
                }
                _ => {
                    let before = shown.shows();
                    let gone = live[chance.below(live.len())].clone();
                    shown.delete(&gone).unwrap();
                    let after = shown.workspace.view(&page, &shown.view).unwrap();
                    let joins = after.as_ref().is_some_and(|view| view.joins(&gone));
                    assert!(!joins, "seed {seed} step {step}");
                    let after = after.map_or_else(Vec::new, |view| view.tables().to_vec());
                    let left = |tables: Vec<BlockId>| -> Vec<BlockId> {
                        let others = tables.into_iter().filter(|known| *known != gone);
                        others.filter(|known| live.contains(known)).collect()
                    };
                    assert_eq!(left(after), left(before), "seed {seed} step {step}");
                    "delete"
                }
            };
            for table in shown.live() {
                let mut found = shown.workspace.joined_views(&table).unwrap();
                found.sort_unstable();
                let read = shown.found_by_reading(&table);
                assert_eq!(found, read, "seed {seed} step {step} {done}");
            }
        }
    }
}

#[test]
fn numbers_from_a_reserve_merge_without_touching_the_rows_there_are() {
    use crate::database::{self, Index};
    use crate::numbering::{GIVEN, NUMBER, given, number_rows};

    let table = BlockId::stored("requests");
    let mut desk = new_page_document();
    database::create(&mut desk, &table).unwrap();
    let mut index = Index::read(&desk, &table).unwrap();
    let old = database::add_row(&mut desk, &mut index, &table, Place::Last).unwrap();
    database::add_field(&mut desk, &table, Place::Last, "ID", FieldKind::Id).unwrap();
    number_rows(&mut desk, &mut index, &table, None).unwrap();
    let entry = database::entry(&desk, &table).unwrap();
    desk.put(&entry, GIVEN, 200_u64).unwrap();

    let mut laptop = crate::model::load(&desk.save(), &automerge::ActorId::random()).unwrap();
    let mut rows = Vec::new();
    for (doc, first) in [(&mut desk, 1_u64), (&mut laptop, 101)] {
        let mut index = Index::read(doc, &table).unwrap();
        let row = database::add_row(doc, &mut index, &table, Place::Last).unwrap();
        let held = database::map(doc, &entry, database::ROWS).unwrap();
        let held = crate::model::child(doc, &held, row.as_str()).unwrap();
        doc.put(&held, NUMBER, first + 1).unwrap();
        doc.put(&entry, GIVEN, 200_u64).unwrap();
        rows.push((row, Some(first + 1)));
    }
    let mut both = merged(&desk.save(), &laptop.save());
    let mut index = Index::read(&both, &table).unwrap();
    rows.push((old, Some(1)));
    for (row, number) in &rows {
        let known = index.rows.iter().find(|known| known.id == *row).unwrap();
        assert_eq!(known.number, *number);
    }
    database::add_row(&mut both, &mut index, &table, Place::Last).unwrap();
    assert_eq!(index.rows.last().unwrap().number, Some(201));
    assert_eq!(given(&both, &entry), Some(201));
}

fn section_text<S: Store>(workspace: &mut Workspace<S>, page: &PageId, block: &BlockId) -> String {
    let section = workspace.section(page, block).unwrap().unwrap();
    let lines: Vec<String> = section.iter().map(crate::Paragraph::text).collect();
    lines.join("\n")
}

fn typed_on_two_devices(seed: u64) {
    let owner = Actor::Person(PersonId::new("benni"));
    let mut workspace = Workspace::create(PersonId::new("benni"), MemoryStore::default()).unwrap();
    let (_, page) = new_page(&mut workspace);
    let (block, _) = add_text(&mut workspace, &page, None, "one two\nthree four");
    let document = Document::Page(page.clone());
    let start = section_text(&mut workspace, &page, &block);
    let mut dice = seed;
    let mut below = |end: usize| {
        dice ^= dice << 13;
        dice ^= dice >> 7;
        dice ^= dice << 17;
        dice as usize % end
    };
    let mut away: Option<AutoCommit> = None;
    let mut fresh = 0;
    let mut steps = 0;
    for _ in 0..30 {
        let length = section_text(&mut workspace, &page, &block).chars().count();
        let at = 1 + below(length + 1);
        fresh += 1;
        let own = char::from_u32(0x3400 + fresh).unwrap().to_string();
        let edit = match below(5) {
            0 => crate::SectionEdit::Split {
                at,
                style: crate::TextStyle::Bullet,
            },
            1 | 2 => crate::SectionEdit::Splice {
                at,
                delete: below(4).min(length + 1 - at),
                insert: String::new(),
            },
            _ => crate::SectionEdit::Splice {
                at,
                delete: 0,
                insert: own,
            },
        };
        let edit = Mutation::EditSection {
            page: page.clone(),
            block: block.clone(),
            edits: vec![edit],
        };
        steps += usize::from(apply(&mut workspace, edit).is_ok());
        let loaded = workspace.docs.get_mut(&document).unwrap();
        match away.take() {
            None if below(3) == 0 => away = Some(loaded.doc.fork()),
            Some(mut other) if below(3) == 0 => {
                loaded.doc.merge(&mut other).unwrap();
                loaded.order = None;
            }
            Some(mut other) => {
                let text = crate::model::section_object(&other, block.as_str()).unwrap();
                fresh += 1;
                let typed = char::from_u32(0x4E00 + fresh).unwrap().to_string();
                let edit = crate::SectionEdit::Splice {
                    at: 1 + below(other.length(&text)),
                    delete: 0,
                    insert: typed,
                };
                crate::section::edit(&mut other, &text, &edit).unwrap();
                other.commit();
                away = Some(other);
            }
            None => {}
        }
    }
    let theirs = |unit: &char| *unit as u32 >= 0x4E00;
    let split = |text: String| -> (String, String) {
        let own = text.chars().filter(|unit| !theirs(unit)).collect();
        (own, text.chars().filter(theirs).collect())
    };
    let end = section_text(&mut workspace, &page, &block);
    let (own, others) = split(end.clone());
    for _ in 0..2 {
        let mut undone = 0;
        while split(section_text(&mut workspace, &page, &block)).0 != start && undone < steps {
            workspace.undo(&owner).unwrap().unwrap();
            undone += 1;
        }
        let (mine, kept) = split(section_text(&mut workspace, &page, &block));
        assert_eq!(mine, start, "seed {seed}");
        assert!(
            others.chars().all(|unit| kept.contains(unit)),
            "seed {seed}"
        );
        let mut redone = 0;
        while redone < undone && workspace.redo(&owner).unwrap().is_some() {
            redone += 1;
        }
        let (again, kept) = split(section_text(&mut workspace, &page, &block));
        assert_eq!(again, own, "seed {seed}");
        assert!(
            others.chars().all(|unit| kept.contains(unit)),
            "seed {seed}"
        );
    }
}

#[test]
fn undoing_beside_another_device_takes_back_only_the_steps_made_here() {
    let seeds = match std::env::var("UNDO_SEEDS")
        .ok()
        .and_then(|n| n.parse::<u64>().ok())
    {
        Some(count) => 1_000..1_000 + count,
        None => 1..13,
    };
    for seed in seeds {
        typed_on_two_devices(seed);
    }
}

#[test]
fn a_new_table_is_undone_and_comes_back() {
    let mut shown = view_over(2);
    let owner = Actor::Person(PersonId::new("benni"));
    let tables = shown.live();
    apply_undo(&mut shown.workspace);
    apply_undo(&mut shown.workspace);
    assert_eq!(shown.live(), shown.tables[..1]);
    shown.workspace.redo(&owner).unwrap();
    assert_eq!(shown.live(), tables);
}
