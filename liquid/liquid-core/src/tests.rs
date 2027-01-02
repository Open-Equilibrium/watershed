use automerge::transaction::Transactable;
use automerge::{AutoCommit, ROOT, ReadDoc};

use crate::{
    Action, ActionId, Actor, AgentProfileId, Applied, AreaId, AttachmentId, BlockId, BlockKind,
    Commit, Created, Document, Error, FieldId, FieldKind, Found, Layout, MemoryStore, Mutation,
    Origin, PageId, Permission, PersonId, Place, Purge, Request, Store, ViewId, Workspace,
};
use crate::{Allows, Grant, RoleId, RoleSetup, Sensitive, Target, Template};

macro_rules! id_of {
    ($kind:ident, $created:expr) => {
        match $created {
            crate::Created::$kind(id) => id,
            other => panic!("{other:?}"),
        }
    };
}

mod changes;
mod page_edit;
mod proposed;

use changes::*;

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

fn started<S: Store + Default>() -> (Workspace<S>, AreaId, PageId) {
    let mut workspace = Workspace::create(PersonId::new("benni"), S::default()).unwrap();
    let (area, page) = new_page(&mut workspace);
    (workspace, area, page)
}

fn new_page<S: Store>(workspace: &mut Workspace<S>) -> (AreaId, PageId) {
    let create = Mutation::CreateArea {
        id: None,
        name: "Trips".into(),
    };
    let area = id_of!(Area, created(workspace, create));
    let page = id_of!(Page, created(workspace, create_page(&area, None, "Lisbon")));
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

fn text_of<S: Store>(
    workspace: &mut Workspace<S>,
    page: &PageId,
    block: &BlockId,
) -> Option<String> {
    let paragraphs = workspace.section(page, block).unwrap()?;
    let lines: Vec<String> = paragraphs.iter().map(crate::Paragraph::text).collect();
    Some(lines.join("\n"))
}

mod address_kinds;
mod agent_link;
mod commands;
mod damaged;
mod denied_files;
mod embeds;
mod file_reads;
mod fill_model;
mod forked_undo;
mod growing_markdown;
mod history_entries;
mod holders;
mod linked_from;
mod mention;
mod moved_rows;
mod moving_dates;
mod order_key;
mod past;
mod remembered_reads;
mod revert_undone;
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

#[derive(Default)]
struct Flaky {
    inner: MemoryStore,
    failing: bool,
    writes_left: Option<usize>,
    failing_once: bool,
    damaged: bool,
    read_fails_in: Option<usize>,
    index_failing: bool,
    indexed_failing: bool,
    history_failing: bool,
    device_failing: bool,
    unreadable: Option<Document>,
    unreadable_once: Option<Document>,
    discarded: Vec<String>,
    written_index: Vec<crate::IndexWrite>,
    actions_found: Vec<ActionId>,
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

    fn failure(&self, message: &str) -> Error {
        if self.damaged {
            Error::Unopened(crate::Unopened::Damaged)
        } else {
            Error::Storage(message.into())
        }
    }

    fn write(&mut self) -> Result<(), Error> {
        if std::mem::take(&mut self.failing_once) {
            return Err(self.failure("disk busy"));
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
    fn stored_pages(&mut self) -> Result<Vec<PageId>, Error> {
        self.read()?;
        self.inner.stored_pages()
    }

    fn chunks(&mut self, document: &Document) -> Result<Vec<Vec<u8>>, Error> {
        self.read()?;
        let once = self.unreadable_once.take_if(|known| known == document);
        if once.is_some() || self.unreadable.as_ref() == Some(document) {
            return Err(self.failure("unreadable"));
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

    fn begin_trial(&mut self) -> Result<(), Error> {
        self.inner.begin_trial()
    }

    fn end_trial(&mut self, keeps: bool) -> Result<(), Error> {
        if self.writes_left == Some(0) {
            self.inner.end_trial(false)?;
            return Err(Error::Storage("disk full".into()));
        }
        self.inner.end_trial(keeps)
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
        self.inner.history(before, limit)
    }

    fn action(&mut self, id: &ActionId) -> Result<Option<Action>, Error> {
        self.actions_found.push(id.clone());
        self.read()?;
        self.inner.action(id)
    }

    fn actions(&mut self, ids: &[ActionId]) -> Result<Vec<Action>, Error> {
        self.read()?;
        self.inner.actions(ids)
    }

    fn targeting(&mut self, ids: &[ActionId]) -> Result<Vec<Action>, Error> {
        self.read()?;
        self.inner.targeting(ids)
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
        self.inner.history_of(documents, before, limit)
    }

    fn newest_of(
        &mut self,
        documents: &[Document],
        before: &ActionId,
    ) -> Result<Vec<(Document, Action)>, Error> {
        if self.history_failing {
            return Err(Error::Storage("disk full".into()));
        }
        self.inner.newest_of(documents, before)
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
        if self.device_failing {
            return Err(Error::Storage("disk full".into()));
        }
        self.inner.kept_under(kind, prefix)
    }

    fn keeps_under(&mut self, kind: crate::KeptKind, prefix: &str) -> Result<bool, Error> {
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

    fn excerpt(
        &mut self,
        words: &[String],
        found: Found,
        texts: &[(String, String)],
    ) -> Result<Option<String>, Error> {
        self.texts_read += 1;
        self.inner.excerpt(words, found, texts)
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
    let (mut workspace, area, page) = started::<Flaky>();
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
fn a_restore_that_fails_after_its_patches_leaves_the_page_as_it_was() {
    let (mut workspace, _, page) = started::<Flaky>();
    let point = apply(&mut workspace, new_section(&page, "Five days"))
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
    let (mut workspace, area, page) = started::<Flaky>();
    let within = Document::Area(area.clone());
    workspace.docs.remove(&within);
    workspace.store.unreadable_once = Some(within.clone());
    assert_eq!(workspace.area_of(&page), Ok(area.clone()));
    apply(&mut workspace, Mutation::DeletePage { page: page.clone() }).unwrap();
    workspace.docs.remove(&within);
    workspace.store.unreadable_once = Some(within);
    assert_eq!(workspace.area_of(&page), Err(Error::NotFound));

    let kept = commands::page_in(&mut workspace, &area, "Report");
    let name = "Work".into();
    let work = Mutation::CreateArea { id: None, name };
    let work = id_of!(Area, created(&mut workspace, work));
    workspace.docs.remove(&Document::Area(work.clone()));
    workspace.store.unreadable = Some(Document::Area(work));
    let rename = rename_page(&kept, "Summary");
    apply(&mut workspace, rename).unwrap();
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
fn what_lives_again_is_no_longer_marked_as_waiting() {
    use crate::model::{self, BLOCK, VIEWS};

    let mut here = new_page_document();
    model::insert(&mut here, VIEWS, "v", &[(BLOCK, "b")]).unwrap();
    let mut there = here.fork();
    let views = model::child(&here, &ROOT, VIEWS).unwrap();
    let shown = model::child(&here, &views, "v").unwrap();
    model::mark_deleted(&mut here, &shown).unwrap();
    let deleted = here.commit().unwrap();
    model::mark_lost(&mut there, &shown, true).unwrap();
    here.merge(&mut there).unwrap();

    let deletion = here.get_change_by_hash(&deleted).unwrap();
    let (page, gone) = (Document::Page(PageId::stored("p")), Default::default());
    let others = crate::inverse_staying::Others::default();
    let copies = crate::copies::Copies::none();
    let changes: (&[_], &[_]) = (&[deletion], &[]);
    let taken = (&others, &copies, &Default::default());
    let taken = crate::inverse::take_back(&mut here, (&page, &gone), changes, taken, false);
    assert!(taken.unwrap().is_ok());
    model::mark_deleted(&mut here, &shown).unwrap();
    assert!(!model::is_lost(&here, &shown));
}

#[test]
fn an_undo_that_cannot_read_an_area_keeps_every_view_connected() {
    let (mut workspace, area, page) = started::<Flaky>();
    let table = new_table(&mut workspace, &area, "Costs");
    let add = show_table(&page, &table);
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

#[test]
fn a_repository_two_replicas_chose_at_once_is_refused_as_already_added() {
    let (mut workspace, area, _) = started::<MemoryStore>();
    let repository = |name: &str| crate::SourceRepository {
        owner: "studio-north".into(),
        name: name.into(),
    };
    let create = Mutation::AddRepositories {
        area,
        parent: None,
        repositories: vec![repository("brand"), repository("site")],
    };
    let sources = id_of!(Sources, created(&mut workspace, create));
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
fn first_tabs_on_two_devices_share_the_original_and_keep_both_additions() {
    let mut w = Workspace::create(PersonId::new("benni"), MemoryStore::default()).unwrap();
    let (area, _) = new_page(&mut w);
    let block = new_table(&mut w, &area, "Trips");
    let doc = Document::Table(block.clone());
    let target = crate::TabTarget::Table {
        block: block.clone(),
    };
    let first = w.own_tabs(&block).unwrap()[0].id.clone();
    let base = saved(&mut w, &doc);
    let replicas = [Layout::Board, Layout::Calendar].map(|layout| {
        replica_of(&mut w, &doc, &base);
        created(
            &mut w,
            Mutation::AddTab {
                target: target.clone(),
                after: Some(first.clone()),
                setup: Box::new(crate::TabSetup::of(layout)),
            },
        );
        saved(&mut w, &doc)
    });
    let [a, b] = replicas;
    for mut combined in [merged(&a, &b), merged(&b, &a)] {
        replica_of(&mut w, &doc, &combined.save());
        let tabs = w.own_tabs(&block).unwrap();
        assert_eq!(tabs.len(), 3);
        assert_eq!(tabs[0].id, first);
        for layout in [Layout::Board, Layout::Calendar] {
            assert!(tabs.iter().any(|tab| tab.setup.layout == layout));
        }
    }
}

#[test]
fn two_replicas_that_each_remove_a_different_tab_leave_the_view_one_tab() {
    let (mut workspace, _, page) = started::<MemoryStore>();
    let Created::Block { view, .. } = created(&mut workspace, table_block(&page, "Bills")) else {
        panic!("a Table")
    };
    created(
        &mut workspace,
        Mutation::AddTab {
            target: (page.clone(), view.clone()).into(),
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
            target: (page.clone(), view.clone()).into(),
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
    assert!(matches!(
        apply(&mut w, request("new")),
        Err(Error::Limit(crate::Limit {
            value: crate::MAX_AGENT_GRANTS,
            ..
        }))
    ));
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
    let is_full = |refused| matches!(refused, Err(Error::Refused(_)));
    add(doc, &pdf, box_on(0)).unwrap();
    assert!(is_full(add(doc, &pdf, box_on(0))));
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
            assert!(is_full(add(doc, &pdf, line(0, 1))));
        }
    }
    assert!(is_full(add(doc, &pdf, line(boards, 1))));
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

#[test]
fn pages_left_out_of_a_read_follow_in_the_next() {
    use crate::{MAX_BOARD_POINTS, MAX_POINTS, drawing, model};
    let doc = &mut new_page_document();
    let pdf = BlockId::new().unwrap();
    let entry = model::insert(doc, model::BLOCKS, pdf.as_str(), &[(model::KIND, "media")]).unwrap();
    drawing::begin(doc, &entry).unwrap();
    let strokes = MAX_BOARD_POINTS / MAX_POINTS;
    for page in [0, 2, 3] {
        let dense = vec![stroke(page, MAX_POINTS, |at| [at as f32, 1.0, 0.5]); strokes * 2 / 3];
        drawing::edit(doc, &pdf, &dense, &[], &[]).unwrap();
    }
    let (mut from, mut pages) = (0, Vec::new());
    while from < 5 {
        let read = drawing::read(doc, &pdf, from..5).unwrap().unwrap();
        assert!(read.until > from);
        pages.extend(read.elements.iter().map(|(_, element)| element.doc_page));
        from = read.until;
    }
    pages.dedup();
    assert_eq!(pages, [0, 2, 3]);
}

#[test]
fn erasing_makes_room_until_the_stored_history_is_full() {
    use crate::{MAX_BOARD_POINTS, MAX_POINTS, drawing};
    let doc = &mut new_page_document();
    let board = BlockId::new().unwrap();
    drawing::create(doc, &board).unwrap();
    let line = |points| stroke(0, points, |at| [at as f32, 1.0, 0.5]);
    let filled = vec![line(MAX_POINTS); MAX_BOARD_POINTS / MAX_POINTS];
    let is_full = |refused| matches!(refused, Err(Error::Refused(_)));
    let mut shown = Vec::new();
    for _ in 0..3 {
        shown = drawing::edit(doc, &board, &filled, &[], &shown).unwrap();
        assert!(is_full(drawing::edit(doc, &board, &[line(1)], &[], &[])));
    }
    drawing::edit(doc, &board, &[], &[], &shown).unwrap();
    assert!(is_full(drawing::edit(doc, &board, &[line(1)], &[], &[])));
}

fn new_table<S: Store>(workspace: &mut Workspace<S>, area: &AreaId, name: &str) -> BlockId {
    let create = create_table(area, name);
    id_of!(Table, created(workspace, create))
}

fn linked_table<S: Store>(
    workspace: &mut Workspace<S>,
    area: &AreaId,
    name: &str,
    target: &BlockId,
) -> (BlockId, FieldId) {
    let table = new_table(workspace, area, name);
    let add = new_field(&table, "Place", FieldKind::Link);
    let field = id_of!(Field, created(workspace, add));
    apply(workspace, link_change(&table, &field, target)).unwrap();
    (table, field)
}

#[test]
fn a_failed_index_leaves_an_obsolete_hit_that_the_next_open_removes() {
    use crate::{IndexEntry, IndexWrite, block_of};

    let (mut workspace, _, page) = started::<MemoryStore>();
    let add = new_section(&page, "World");
    let Created::Block { block, .. } = created(&mut workspace, add) else {
        panic!("a Section")
    };
    let mut store = workspace.into_store();
    let obsolete = IndexWrite {
        found: Found::Text,
        id: "obsolete#0".into(),
        entry: Some(IndexEntry {
            page: Some(page),
            table: None,
            text: "World".into(),
        }),
    };
    store.index(&[obsolete], Some(0)).unwrap();
    let found = |index_failing, inner| {
        let flaky = Flaky {
            inner,
            index_failing,
            ..Flaky::default()
        };
        let mut workspace = Workspace::open(flaky).unwrap();
        let hits = workspace.search("world", Found::Text, 10).unwrap();
        let blocks: Vec<String> = hits.iter().map(|hit| block_of(&hit.id).into()).collect();
        (blocks, workspace.into_store().inner)
    };
    let (left, store) = found(true, store);
    assert!(left.contains(&"obsolete".into()));
    assert_eq!(found(false, store).0, [block.as_str()]);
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

fn newest(limit: usize) -> crate::EntryQuery {
    crate::EntryQuery {
        page: None,
        actor: None,
        origin: None,
        before: None,
        block: None,
        agents: false,
        to_review: false,
        limit,
    }
}

fn unreadable_grants<S: Store>(workspace: &mut Workspace<S>, role: &RoleId, name: &str) {
    let doc = workspace.doc(&Document::Workspace).unwrap();
    let roles = crate::model::child(doc, &ROOT, "roles").unwrap();
    crate::model::insert_in(
        doc,
        &roles,
        role.as_str(),
        &[
            ("name", name),
            ("grants", "not a list"),
            ("sensitive", "not a list"),
        ],
    )
    .unwrap();
}

#[test]
fn a_role_whose_grants_cannot_be_decoded_grants_nothing() {
    let (mut workspace, area, _) = started::<MemoryStore>();
    let create = Mutation::CreateRole {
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
    };
    let writer = id_of!(Role, created(&mut workspace, create));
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
        assert_eq!(found.setup.sensitive, Sensitive::ALL);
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
    let (mut workspace, area, page) = started::<MemoryStore>();
    let block = unknown_block(&mut workspace, &page, "future");
    let view = workspace
        .views(&page, 0, usize::MAX)
        .unwrap()
        .into_iter()
        .find(|view| view.block == block)
        .expect("the unknown Block has a View");
    assert_eq!(view.kind, unknown);

    let create = create_page(&area, None, "Porto");
    let target = id_of!(Page, created(&mut workspace, create));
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

    let duplicate = created(&mut workspace, duplicate_page(&page, false));
    let copied_page = id_of!(Page, duplicate);
    assert_eq!(
        shown_kinds(&mut workspace, &copied_page),
        vec![unknown.clone()]
    );

    let added = apply(&mut workspace, new_section(&page, "Lisbon"))
        .unwrap()
        .action;
    let removed = view.id;
    apply(&mut workspace, remove_view(&page, &removed)).unwrap();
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
        .apply(request_by(actor, Origin::Cli, mutation))
        .map(drop)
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
        draft: String::new(),
        number: 2,
        confirm: true,
    };
    let restore_version = Mutation::RestoreAppVersion {
        page: page.clone(),
        block: app.clone(),
        action: Some(action.clone()),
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
                    vec![crate::proposal::Staged::of(apply_version)],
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
    let (mut workspace, area, _) = started::<MemoryStore>();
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
    let page = create_page(&area, None, "Trips");
    assert_eq!(apply_as(&mut workspace, &actor, page), Err(Error::NotFound));
    let read = workspace.cli(actor, "pages", serde_json::json!({}));
    assert_eq!(read.unwrap_err().code, "not_found");
}

#[test]
fn one_action_of_several_steps_names_every_loss_and_changes_nothing_unseen() {
    let (mut workspace, area, _) = started::<Flaky>();
    let create = create_table(&area, "People");
    let table = id_of!(Table, created(&mut workspace, create));
    let [phone, zip] = ["Phone", "Zip"].map(|name| {
        let field = new_field(&table, name, FieldKind::Text);
        id_of!(Field, created(&mut workspace, field))
    });
    let cells = [&phone, &zip].map(|field| (field.clone(), crate::Cell::Text("0660".into())));
    created(&mut workspace, new_row(&table, cells.into()));
    let steps = [&phone, &zip]
        .map(|field| crate::proposal::Staged::of(kind_change(&table, field, FieldKind::Number)));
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
    workspace.docs.clear();
    workspace.store.damaged = true;
    workspace.store.unreadable_once = Some(Document::Table(table.clone()));
    assert!(matches!(
        workspace.proposed_loss(&proposal),
        Err(Error::Unopened(crate::Unopened::Damaged))
    ));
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
    let (mut workspace, area, page) = started::<MemoryStore>();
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
    let (mut workspace, area, page) = started::<Flaky>();
    add_text(&mut workspace, &page, None, "Five days");
    let mut store = workspace.into_store();
    store.unreadable = Some(Document::Page(page.clone()));
    let mut workspace = Workspace::open(store).unwrap();
    let duplicate = duplicate_page(&page, false);
    let import = Mutation::ImportMarkdown {
        roots: Vec::new(),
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
    let (mut workspace, _, page) = started::<MemoryStore>();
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
    let (mut workspace, area, _) = started::<MemoryStore>();
    let create = Mutation::AddRepositories {
        area: area.clone(),
        parent: None,
        repositories: vec![crate::SourceRepository {
            owner: "Open-Equilibrium".into(),
            name: "watershed".into(),
        }],
    };
    let added = id_of!(Sources, created(&mut workspace, create));
    let source = added[0].clone();
    let mut other = Workspace::create(PersonId::new("benni"), MemoryStore::default()).unwrap();
    for document in [
        Document::Workspace,
        Document::Area(area),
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
            setup: open.setup,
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
    let (mut workspace, area, _) = started::<Flaky>();
    let add = Mutation::AddRepositories {
        area: area.clone(),
        parent: None,
        repositories: vec![crate::SourceRepository {
            owner: "owner".into(),
            name: "repo".into(),
        }],
    };
    let sources = id_of!(Sources, created(&mut workspace, add));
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
    let (mut workspace, area, _) = started::<Flaky>();
    let add = Mutation::AddRepositories {
        area,
        parent: None,
        repositories: vec![crate::SourceRepository {
            owner: "owner".into(),
            name: "repo".into(),
        }],
    };
    let sources = id_of!(Sources, created(&mut workspace, add));
    let source = sources[0].clone();
    let owner = Actor::Person(workspace.owner().clone());
    workspace
        .set_read_through(&owner, &source, Some("build-box"))
        .unwrap();
    workspace.store.locate(&source, "/home/benni/repo").unwrap();
    let within = Document::Source(source.clone());
    workspace.docs.remove(&within);
    workspace.store.unreadable_once = Some(within);
    let rename = Mutation::RenameSource {
        source: source.clone(),
        name: "renamed".into(),
    };
    let refused = apply(&mut workspace, rename);
    assert_eq!(refused, Err(Error::Storage("unreadable".into())));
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
    let mut export = |limit| workspace.export_within(limit).unwrap_err();
    assert_eq!(export(1_000), Error::Storage("unreadable".into()));
    assert_eq!(export(50), Error::TooLarge);
}

#[test]
fn export_does_not_read_the_code_of_a_removed_server() {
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
    let mut store = workspace.into_store();
    store.unreadable = Some(Document::Code(github));
    let mut workspace = Workspace::open(store).unwrap();
    let export = workspace.export_capabilities().unwrap();
    assert!(export.mcp_servers.is_empty());
}

#[test]
fn a_table_that_cannot_be_read_is_not_taken_for_a_row_that_is_gone() {
    let (mut workspace, area, _) = started::<Flaky>();
    let table = new_table(&mut workspace, &area, "Tasks");
    let row = id_of!(Row, created(&mut workspace, new_row(&table, Vec::new())));
    let page = workspace.row_page(&table, &row).unwrap();
    let mut store = workspace.into_store();
    store.unreadable = Some(Document::Table(table));
    let mut workspace = Workspace::open(store).unwrap();
    let unreadable = Err(Error::Storage("unreadable".into()));
    assert_eq!(workspace.row_place(&page), unreadable);
}

struct Varied {
    workspace: Workspace<Flaky>,
    mutations: Vec<Mutation>,
}

fn varied() -> Varied {
    let (mut workspace, area, page) = started::<Flaky>();
    let (block, first) = add_text(&mut workspace, &page, None, "one two");
    let (_, second) = add_text(&mut workspace, &page, Some(first.clone()), "three");
    let table = |workspace: &mut Workspace<Flaky>, name: &str| {
        let block = commands::table_on(workspace, &page, name);
        let field = workspace.database(&block).unwrap().unwrap().fields[0]
            .id
            .clone();
        (block, field)
    };
    let row = |workspace: &mut Workspace<Flaky>, table: &BlockId, cells| {
        let add = new_row(table, cells);
        id_of!(Row, created(workspace, add))
    };
    let text = |text: &str| crate::Cell::Text(text.into());
    let source = Mutation::AddSource {
        area: area.clone(),
        parent: None,
        name: "Bank".into(),
        kind: crate::SourceKind::File,
    };
    apply(&mut workspace, source).unwrap();
    let (costs, name) = table(&mut workspace, "Costs");
    let rent = row(&mut workspace, &costs, vec![(name.clone(), text("Rent"))]);
    let food = row(&mut workspace, &costs, vec![(name.clone(), text("Food"))]);
    let (deals, deal) = table(&mut workspace, "Deals");
    let add = new_field(&deals, "Cost", FieldKind::Link);
    let link = id_of!(Field, created(&mut workspace, add));
    apply(&mut workspace, link_change(&deals, &link, &costs)).unwrap();
    for (name, linked) in [("Flat", &rent), ("Dinner", &food)] {
        let cells = vec![
            (deal.clone(), text(name)),
            (link.clone(), crate::Cell::Links(vec![linked.clone()])),
        ];
        row(&mut workspace, &deals, cells);
    }
    let cell = |value| cell_change(&costs, &rent, &name, value);
    let mutations = vec![
        Mutation::EditSection {
            page: page.clone(),
            block: block.clone(),
            edits: vec![
                letters(4, 2, "x"),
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
        remove_row(&costs, &rent),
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
            block,
            edits: vec![
                crate::SectionEdit::Indent { at: 3, level: 1 },
                crate::SectionEdit::Split {
                    at: 8,
                    style: crate::TextStyle::Bullet,
                },
                letters(3, 6, ""),
            ],
        },
        remove_view(&page, &second),
        Mutation::TurnIntoCode {
            page: page.clone(),
            view: first,
            at: 0,
            id: None,
        },
        rename_page(&page, "Porto"),
        create_page(&area, None, "Faro"),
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

fn without_table_hint(w: &mut Workspace<Flaky>, page: &PageId) {
    let mut entries = w.page_text(page).unwrap();
    for write in &mut entries {
        if let Some(entry) = &mut write.entry {
            entry.table = None;
        }
    }
    w.store.index(&entries, None).unwrap();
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
    let Mutation::EditSection { page, .. } = &mutations[0] else {
        panic!("a Page")
    };
    let save = duplicate_page(page, true);
    let area = workspace.area_of(page).unwrap();
    let template = id_of!(Page, created(&mut workspace, save));
    let views = workspace.views(&template, 0, usize::MAX).unwrap();
    let mut views = views.into_iter();
    let shown = views.find(|view| view.kind == BlockKind::Database);
    let table = shown.expect("a Table").block;
    let row = id_of!(Row, created(&mut workspace, new_row(&table, Vec::new())));
    let about = workspace.row_page(&table, &row).unwrap();
    add_text(&mut workspace, &about, None, "Contract");
    let mut states = vec![agrees(&mut workspace, "the template")];
    let make = Mutation::CreatePageFrom {
        title: None,
        id: None,
        area,
        parent: None,
        template: template.clone(),
    };
    apply(&mut workspace, make).unwrap();
    states.push(agrees(&mut workspace, "a Page from it"));
    workspace.undo(&owner).unwrap().unwrap();
    assert_eq!(agrees(&mut workspace, "undoing it"), states[0]);
    workspace.redo(&owner).unwrap().unwrap();
    assert_eq!(agrees(&mut workspace, "redoing it"), states[1]);
    let Created::Block { block: to, .. } = created(&mut workspace, table_block(&template, "Done"))
    else {
        panic!()
    };
    apply(&mut workspace, moved_rows(&table, vec![row], &to)).unwrap();
    apply(&mut workspace, Mutation::DeletePage { page: template }).unwrap();
    agrees(&mut workspace, "deleting a template after a move");
}

#[test]
fn a_revert_of_a_cell_indexes_only_its_row() {
    let Varied {
        mut workspace,
        mutations,
    } = varied();
    let Mutation::SetCell { block, row, .. } = &mutations[2] else {
        panic!("a cell")
    };
    let action = apply(&mut workspace, mutations[2].clone()).unwrap().action;
    workspace.store.written_index.clear();
    let owner = Actor::Person(PersonId::new("benni"));
    workspace.revert(&owner, &[action]).unwrap();
    let own = crate::workspace_index::row_key(block, row);
    let mut written = workspace.store.written_index.iter();
    assert!(written.all(|write| write.found != Found::Row
        || !write.id.starts_with(block.as_str())
        || write.id == own));
    let text = Mutation::AddSection {
        id: None,
        page: workspace.row_page(block, row).unwrap(),
        after: None,
        text: "Contract".into(),
    };
    apply(&mut workspace, text).unwrap();
    workspace.store.written_index.clear();
    workspace.undo(&owner).unwrap().unwrap();
    let mut written = workspace.store.written_index.iter();
    assert!(written.all(|write| write.found != Found::Row
        || !write.id.starts_with(block.as_str())
        || write.id == own));
    apply(&mut workspace, new_field(block, "Later", FieldKind::Text)).unwrap();
    workspace.store.written_index.clear();
    workspace.undo(&owner).unwrap().unwrap();
    let mut written = workspace.store.written_index.iter();
    assert!(written.all(|write| write.found != Found::Row));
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
    let write = |text: &str| new_section(&page, text);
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
    let (mut workspace, area, _) = started::<Flaky>();
    for number in 0..300 {
        let add = create_page(&area, None, &format!("Page {number}"));
        created(&mut workspace, add);
    }
    let all = workspace.entries(&newest(1_000)).unwrap();
    assert_eq!((all.entries.len(), all.more), (303, false));
    for limit in [1, 63, 64, 65, 200] {
        let read = workspace.entries(&newest(limit)).unwrap();
        assert_eq!(read.entries, all.entries[..limit]);
        assert!(read.more);
    }
}

#[test]
fn a_revert_is_named_after_the_change_it_reverted_however_old() {
    let owner = Actor::Person(PersonId::new("benni"));
    let (mut workspace, _, page) = started::<Flaky>();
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
    let query = newest(3);
    let entries = workspace.entries(&query).unwrap().entries;
    let titles: Vec<&str> = entries.iter().map(|entry| entry.title.as_str()).collect();
    for (title, action) in titles.iter().zip(["Redo", "Undo", "Revert"]) {
        assert!(title.contains(action) && title.contains("Porto"));
    }
}

#[test]
fn a_long_chain_of_reverts_is_named_up_to_a_bound_and_each_action_read_once() {
    let owner = Actor::Person(PersonId::new("benni"));
    let (mut workspace, _, page) = started::<Flaky>();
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
    let query = newest(2);
    workspace.store.actions_found.clear();
    let entries = workspace.entries(&query).unwrap().entries;
    let titles: Vec<&str> = entries.iter().map(|entry| entry.title.as_str()).collect();
    assert!(titles[0].contains("Undo"));
    assert_eq!(titles[0].matches("Revert").count(), 31);
    assert_eq!(titles[1].matches("Revert").count(), 32);
    let found = &workspace.store.actions_found;
    let once: std::collections::HashSet<&ActionId> = found.iter().collect();
    assert!(!found.is_empty() && found.len() == once.len() && found.len() <= 32);
}

#[test]
fn the_history_of_an_import_knows_the_last_edit() {
    for pages in [3, 60] {
        let (mut workspace, area, _) = started::<Flaky>();
        let files = (0..pages).map(|number| crate::MarkdownFile {
            path: format!("Trip {number}.md"),
            text: "Porto".into(),
        });
        let import = Mutation::ImportMarkdown {
            roots: Vec::new(),
            area,
            parent: None,
            files: files.collect(),
            images: Vec::new(),
        };
        let page = id_of!(Page, created(&mut workspace, import));
        let title = "Lisbon".into();
        let rename = Mutation::RenamePage {
            page: page.clone(),
            title,
        };
        apply(&mut workspace, rename).unwrap();
        let query = |page: Option<&PageId>| crate::EntryQuery {
            page: page.cloned(),
            ..newest(10)
        };
        workspace.retain_loaded(|_| false);
        let entries = workspace.entries(&query(None)).unwrap().entries;
        let (first, later) = entries.split_last().unwrap();
        assert!(later.len() == 4 && later.iter().all(|entry| entry.revertable));
        assert!(!first.revertable);

        let newest = &workspace.entries(&query(Some(&page))).unwrap().entries[0];
        let expected = (newest.at, newest.actor.clone());
        assert_eq!(workspace.last_edit(&page).unwrap(), Some(expected));
    }
}

#[test]
fn the_indexed_text_of_a_section_is_its_paragraphs_as_shown() {
    let (mut workspace, _, page) = started::<MemoryStore>();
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
            letters(5, 0, "\u{fffc}"),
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
    let (mut workspace, area, page) = started::<Flaky>();
    let tables: Vec<BlockId> = (0..tables)
        .map(|nth| {
            let table = create_table(&area, &format!("Table {nth}"));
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
        let table = create_table(area.as_ref().unwrap(), "More");
        let table = id_of!(Table, created(&mut shown.workspace, table));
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
    let earlier = Purge::Page(page.clone());
    shown.workspace.purge(&owner, &earlier).unwrap();
    shown.delete(&tables[2]).unwrap();
    assert_eq!(shown.shows(), tables[..1]);
    shown.delete(&tables[0]).unwrap();
    let view = shown.view.clone();
    shown.workspace.show_without_table(&page, &view).unwrap();
    apply(&mut shown.workspace, Mutation::RemoveView { page, view }).unwrap();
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

    fn try_choice(&mut self, tables: &[BlockId]) -> Option<ActionId> {
        match self.choose(tables) {
            Ok(made) => Some(made.action),
            Err(Error::NoChange | Error::NotFound) => None,
            Err(error) => panic!("unexpected choice error {error:?}"),
        }
    }

    fn chosen_at_once(&mut self, here: &[BlockId], there: &[BlockId]) {
        let document = Document::Page(self.page.clone());
        self.workspace.view(&self.page, &self.view).unwrap();
        let before = saved(&mut self.workspace, &document);
        self.try_choice(here);
        let chunks = self.workspace.docs[&document].chunks;
        let doc = crate::model::load(&before, &automerge::ActorId::random()).unwrap();
        let loaded = crate::workspace::Loaded::new(doc, chunks);
        self.workspace.docs.insert(document.clone(), loaded);
        self.try_choice(there);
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
                    versions.extend(shown.try_choice(&chosen));
                    "choose"
                }
                3 => {
                    let (here, there) = (chance.some_of(&live), chance.some_of(&live));
                    shown.chosen_at_once(&here, &there);
                    "merge"
                }
                4 => {
                    if let Err(error) = shown.workspace.undo(&owner) {
                        assert!(matches!(error, Error::Purged | Error::Conflict));
                    }
                    "undo"
                }
                5 if !versions.is_empty() => {
                    let version = &versions[chance.below(versions.len())];
                    if let Err(error) = shown.workspace.restore(&owner, &page, version) {
                        assert!(
                            matches!(error, Error::NoChange | Error::NotFound | Error::Purged),
                            "{error:?}"
                        );
                    }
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
fn a_number_given_after_two_devices_reserved_at_once_is_kept() {
    use crate::database::{self, Index};
    use crate::numbering::{GIVEN, given};

    let table = BlockId::stored("requests");
    let mut desk = new_page_document();
    database::create(&mut desk, &table).unwrap();
    database::add_field(&mut desk, &table, Place::Last, "ID", FieldKind::Id).unwrap();
    let entry = database::entry(&desk, &table).unwrap();
    let mut laptop = crate::model::load(&desk.save(), &automerge::ActorId::random()).unwrap();
    for doc in [&mut desk, &mut laptop] {
        doc.put(&entry, GIVEN, 200_u64).unwrap();
    }
    let mut both = merged(&desk.save(), &laptop.save());
    let mut index = Index::read(&both, &table).unwrap();
    database::add_row(&mut both, &mut index, &table, Place::Last).unwrap();
    assert_eq!(given(&both, &entry), Some(201));
}

fn section_text<S: Store>(workspace: &mut Workspace<S>, page: &PageId, block: &BlockId) -> String {
    let section = workspace.section(page, block).unwrap().unwrap();
    let lines: Vec<String> = section.iter().map(crate::Paragraph::text).collect();
    lines.join("\n")
}

fn typed_on_two_devices(seed: u64) {
    let owner = Actor::Person(PersonId::new("benni"));
    let (mut workspace, _, page) = started::<MemoryStore>();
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
            1 | 2 => letters(at, below(4).min(length + 1 - at), ""),
            _ => letters(at, 0, &own),
        };
        let edit = section_edit(&page, &block, edit);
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
                let edit = letters(1 + below(other.length(&text)), 0, &typed);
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
    let (own, others) = split(end);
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
fn written_minute_belongs_to_the_written_day() {
    use crate::{Cell, Match, database::valid_date, database_query::matches};
    let date = "2026-03-29T02:30[Europe/Vienna]";
    assert!(valid_date(date));
    assert!(!valid_date("2026-03-29T24:30[Europe/Vienna]"));
    assert!(!valid_date("2026-03-29T02:30[Unknown/Place]"));
    let held = Cell::Date(date.into());
    let day = "2026-03-29";
    assert!(matches(Some(&held), &Match::Is(Cell::Date(day.into()))));
    assert!(matches(
        Some(&held),
        &Match::Between(day.into(), day.into())
    ));
    assert!(!matches(Some(&held), &Match::Above(Cell::Date(day.into()))));
}

#[test]
fn written_minute_fires_once_after_sleep_and_not_before_switching_on() {
    use crate::{AutomationSetup, Cell, Repeat, Step, Trigger, clock::fixed};
    let due = crate::zone::instant("2026-03-29T02:30[Europe/Vienna]")
        .unwrap()
        .as_second();
    assert_eq!(
        due,
        crate::zone::instant("2026-03-29T01:30[UTC]")
            .unwrap()
            .as_second()
    );
    assert_eq!(
        crate::zone::instant("2026-10-25T02:30[Europe/Vienna]"),
        crate::zone::instant("2026-10-25T00:30[UTC]")
    );
    fixed::set(due - 120);
    let (mut w, area, _) = started::<MemoryStore>();
    w.stand_in("UTC");
    let table = new_table(&mut w, &area, "Invoices");
    let Created::Field(field) = created(
        &mut w,
        Mutation::AddField {
            block: table.clone(),
            name: "Due".into(),
            kind: FieldKind::Date,
            place: Place::Last,
        },
    ) else {
        panic!()
    };
    for minute in ["01:27", "01:30"] {
        created(
            &mut w,
            Mutation::AddRow {
                block: table.clone(),
                place: Place::Last,
                cells: vec![(
                    field.clone(),
                    Cell::Date(format!("2026-03-29T{minute}[UTC]")),
                )],
            },
        );
    }
    for trigger in [
        Trigger::DateComes(table.clone(), field, 540),
        Trigger::TimeComes(table, 540, Repeat::Daily),
    ] {
        let setup = AutomationSetup {
            name: "Remind".into(),
            trigger: Some(trigger),
            conditions: vec![],
            steps: vec![
                Step::Notify {
                    message: "Due".into(),
                }
                .into(),
            ],
            outside: false,
        };
        let Created::Automation(automation) = created(
            &mut w,
            Mutation::CreateAutomation {
                setup: Box::new(setup),
            },
        ) else {
            panic!()
        };
        assert!(!w.automation(&automation).unwrap().on);
        apply(
            &mut w,
            Mutation::SetAutomationOn {
                automation,
                on: true,
            },
        )
        .unwrap();
    }
    assert!(w.run_due().unwrap().is_empty());
    assert_eq!(w.few_due(17).unwrap().2, Some(due));
    fixed::set(due + 3 * 86400);
    let ran = w.run_due().unwrap();
    assert_eq!(ran.len(), 2, "{ran:?}");
    assert!(
        ran.iter()
            .all(|r| r.outcome.is_ok() && r.notices[0] == "Due"),
        "{ran:?}"
    );
    let (again, _, next) = w.few_due(17).unwrap();
    assert!(again.is_empty());
    assert_eq!(next, Some(due + 3 * 86400 + 7 * 3600 + 1800));
}

#[test]
fn inserting_over_a_blank_section_checks_it_again_and_reverts_as_one_action() {
    let (mut w, _, page) = started::<MemoryStore>();
    let owner = Actor::Person(w.owner().clone());
    let (_, end) = add_text(&mut w, &page, None, "After");
    let (block, blank) = add_text(&mut w, &page, None, "");
    let insert = || {
        request_by(
            &owner,
            Origin::Ui,
            Mutation::AddCalculationBlock {
                page: page.clone(),
                after: None,
                id: None,
            },
        )
    };
    let views = |w: &mut Workspace<MemoryStore>| {
        w.views(&page, 0, 10)
            .unwrap()
            .into_iter()
            .map(|v| v.id)
            .collect::<Vec<_>>()
    };
    let made = w.insert(insert(), Some(&blank)).unwrap();
    let added = views(&mut w);
    assert_eq!(added.len(), 2);
    assert_ne!(added[0], blank);
    assert_eq!(added[1], end);
    w.undo(&owner).unwrap().unwrap();
    assert_eq!(views(&mut w), [blank.clone(), end.clone()]);
    w.redo(&owner).unwrap().unwrap();
    assert_eq!(views(&mut w), added);
    w.revert(&owner, &[made.action]).unwrap();
    assert_eq!(views(&mut w), [blank.clone(), end.clone()]);
    let doc = w.page_doc(&page).unwrap();
    let mut other = doc.fork();
    let text = crate::model::section_object(&other, block.as_str()).unwrap();
    crate::section::edit(&mut other, &text, &letters(1, 0, "Other device")).unwrap();
    doc.merge(&mut other).unwrap();
    w.insert(insert(), Some(&blank)).unwrap();
    let kept = views(&mut w);
    assert_eq!(kept.len(), 3);
    assert_eq!((&kept[0], &kept[2]), (&blank, &end));
    assert_eq!(section_text(&mut w, &page, &block), "Other device");
    apply(&mut w, remove_view(&page, &blank)).unwrap();
    let before = views(&mut w);
    w.insert(insert(), Some(&blank)).unwrap();
    assert_eq!(views(&mut w)[1..], before);
}
