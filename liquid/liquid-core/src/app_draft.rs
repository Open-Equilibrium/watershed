use std::collections::{BTreeMap, BTreeSet, HashMap};

use automerge::transaction::Transactable;
use automerge::{AutoCommit, ChangeHash, ObjId, ObjType, ROOT, ReadDoc, ValueRef};
use sha2::{Digest, Sha256};

use crate::Limit;
use crate::app::{CONNECTIONS, ENTRY, check_files, put_connections, read_connections};
use crate::app_files::{AppAsset, AppFiles, put_files, read_files};
use crate::app_tables::AppDrops;
use crate::id;
use crate::model;
use crate::store::Store;

use crate::text_diff::{DiffLine, changed_lines};
use crate::workspace::{Workspace, Written};
use crate::{ActionId, Actor, BlockId, Created, Document, Error, Mutation, PageId};

pub use liquid_channel::MAX_SUMMARY_BYTES;

pub(crate) const DRAFTS: &str = "drafts";
const CHECK: &str = "check";
const CHECKED: &str = "checked";
const REMOVED: &str = "";
const AUTHOR: &str = "author";
const THREAD: &str = "thread";
pub(crate) const VERSIONS: &str = "versions";
const SUMMARY: &str = "summary";
const IN_USE: &str = "version";
const FIRST: &str = "First version";

type VersionFiles = (String, AppFiles, BTreeMap<String, BlockId>);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppDraft {
    pub content: String,
    pub files: AppFiles,
    pub summary: Option<String>,
    pub check: Option<String>,
    pub author: Option<Actor>,
    pub thread: Option<String>,
    pub changes: Vec<DraftChange>,
    pub connections: Vec<DraftConnection>,
    pub(crate) bindings: BTreeMap<String, BlockId>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DraftConnection {
    pub alias: String,
    pub table: Option<BlockId>,
    pub table_name: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DraftChange {
    pub path: String,
    pub kind: ChangeKind,
    pub lines: Vec<DiffLine>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChangeKind {
    Added,
    Changed,
    Removed,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppVersion {
    pub number: u32,
    pub action: ActionId,
    pub at: i64,
    pub author: Option<Actor>,
    pub summary: String,
    pub in_use: bool,
}

pub fn actor_label(actor: &Actor) -> String {
    match actor {
        Actor::Person(person) => person.as_str().to_owned(),
        Actor::Automation(_) => "an Automation".to_owned(),
        Actor::Agent {
            profile,
            for_person,
            ..
        } => format!("{profile} for {}", for_person.as_str()),
        Actor::App { .. } => "an App".to_owned(),
    }
}

fn one_line(text: &str) -> Result<String, Error> {
    if text.trim().is_empty() || text.contains(['\n', '\r']) {
        return Err(Error::App("a version summary is one line".into()));
    }
    if text.len() > MAX_SUMMARY_BYTES {
        return Err(Error::Limit(Limit {
            name: "MAX_SUMMARY_BYTES",
            value: MAX_SUMMARY_BYTES,
        }));
    }
    Ok(text.trim().to_owned())
}

fn stored_versions(doc: &AutoCommit, app: &ObjId) -> Vec<(ActionId, String)> {
    let Some(versions) = model::child(doc, app, VERSIONS) else {
        return Vec::new();
    };
    doc.map_range(&versions, ..)
        .filter_map(|item| {
            let key = item.key.to_string();
            let version = model::child(doc, &versions, &key)?;
            Some((
                ActionId::stored(&key),
                model::string(doc, &version, SUMMARY).unwrap_or_default(),
            ))
        })
        .collect()
}

fn changes(current: &AppFiles, draft: &AppFiles) -> Vec<DraftChange> {
    let (current, draft) = (current.described(), draft.described());
    let paths: BTreeSet<&String> = current.keys().chain(draft.keys()).collect();
    paths
        .into_iter()
        .filter_map(|path| {
            let (kind, old, new) = match (current.get(path), draft.get(path)) {
                (Some(old), Some(new)) if old == new => return None,
                (Some(old), Some(new)) => (ChangeKind::Changed, old.as_str(), new.as_str()),
                (None, Some(new)) => (ChangeKind::Added, "", new.as_str()),
                (Some(old), None) => (ChangeKind::Removed, old.as_str(), ""),
                (None, None) => return None,
            };
            Some(DraftChange {
                path: path.clone(),
                kind,
                lines: changed_lines(old, new, 3),
            })
        })
        .collect()
}

fn derived_summary(changes: &[DraftChange]) -> String {
    match changes {
        [] => "Changed the App".to_owned(),
        [one] => format!("Changed {}", one.path),
        many => format!("Changed {} files", many.len()),
    }
}

fn connection_changes(
    applied: &BTreeMap<String, BlockId>,
    bindings: &BTreeMap<String, BlockId>,
) -> Vec<(String, Option<BlockId>)> {
    let aliases: BTreeSet<&String> = applied.keys().chain(bindings.keys()).collect();
    aliases
        .into_iter()
        .filter_map(|alias| match (applied.get(alias), bindings.get(alias)) {
            (old, Some(new)) if old != Some(new) => Some((alias.clone(), Some(new.clone()))),
            (Some(_), None) => Some((alias.clone(), None)),
            _ => None,
        })
        .collect()
}

pub(crate) fn current_bindings(doc: &AutoCommit) -> BTreeMap<String, BlockId> {
    match draft(doc) {
        Some(draft) => draft_bindings(doc, &draft),
        None => read_connections(doc, &ROOT),
    }
}

pub(crate) fn draft_bindings(doc: &AutoCommit, draft: &ObjId) -> BTreeMap<String, BlockId> {
    let mut bindings = read_connections(doc, &ROOT);
    let own = read_connections(doc, draft);
    for (alias, table) in own {
        if table.as_str() == REMOVED {
            bindings.remove(&alias);
        } else {
            bindings.insert(alias, table);
        }
    }
    bindings
}

fn own_choice(table: Option<BlockId>) -> BlockId {
    table.unwrap_or_else(|| BlockId::stored(REMOVED))
}

fn bind(
    doc: &mut AutoCommit,
    draft: &ObjId,
    alias: &str,
    table: Option<&BlockId>,
) -> Result<(), Error> {
    let mut own = read_connections(doc, draft);
    if read_connections(doc, &ROOT).get(alias) == table {
        own.remove(alias);
    } else {
        own.insert(alias.to_owned(), own_choice(table.cloned()));
    }
    put_connections(doc, draft, &own)
}

pub(crate) fn connect(
    doc: &mut AutoCommit,
    connections: &BTreeMap<String, BlockId>,
) -> Result<(), Error> {
    put_connections(doc, &ROOT, connections)
}

fn content(doc: &AutoCommit, draft: &ObjId) -> Result<String, Error> {
    let content = (draft_source(doc, draft)?, draft_bindings(doc, draft));
    let text = serde_json::to_vec(&content).map_err(|error| Error::Document(error.to_string()))?;
    let hash = Sha256::digest(text);
    Ok(hash.iter().map(|byte| format!("{byte:02x}")).collect())
}

fn check_of(doc: &AutoCommit, draft: &ObjId, content: &str) -> Option<String> {
    let checked = model::string(doc, draft, CHECKED)?;
    (checked == content).then(|| model::string(doc, draft, CHECK))?
}

fn first_draft(doc: &AutoCommit) -> Option<(String, ObjId)> {
    let drafts = model::child(doc, &ROOT, DRAFTS)?;
    doc.map_range(&drafts, ..).find_map(|item| {
        matches!(item.value, ValueRef::Object(_)).then(|| (item.key.to_string(), item.id()))
    })
}

pub(crate) fn other_begun_since(doc: &AutoCommit, own: &str, then: &[ChangeHash]) -> bool {
    model::child(doc, &ROOT, DRAFTS).is_some_and(|drafts| {
        doc.keys(&drafts)
            .any(|id| id != own && !matches!(doc.get_at(&drafts, id, then), Ok(Some(_))))
    })
}

pub(crate) fn draft(doc: &AutoCommit) -> Option<ObjId> {
    first_draft(doc).map(|(_, draft)| draft)
}

fn start_draft(doc: &mut AutoCommit) -> Result<ObjId, Error> {
    let drafts = model::top(doc, DRAFTS)?;
    let draft = doc.put_object(&drafts, id::fresh()?, ObjType::Map)?;
    doc.put_object(&draft, CONNECTIONS, ObjType::Map)?;
    Ok(draft)
}

fn end_draft(doc: &mut AutoCommit) -> Result<(), Error> {
    let (id, _) = first_draft(doc).ok_or(Error::NoChange)?;
    let drafts = model::top(doc, DRAFTS)?;
    Ok(doc.delete(&drafts, id)?)
}

fn existing_draft(doc: &AutoCommit, action: &str) -> Result<ObjId, Error> {
    draft(doc).ok_or_else(|| Error::App(format!("the App has no draft to {action}")))
}

pub(crate) fn shown_draft(doc: &AutoCommit, shown: &str, action: &str) -> Result<ObjId, Error> {
    let draft = existing_draft(doc, action)?;
    if content(doc, &draft)? != shown {
        return Err(Error::DraftChanged);
    }
    Ok(draft)
}

fn draft_source(doc: &AutoCommit, draft: &ObjId) -> Result<(String, AppFiles), Error> {
    Ok((
        model::string(doc, &ROOT, ENTRY).unwrap_or_default(),
        read_files(doc, draft)?,
    ))
}

fn draft_of(doc: &mut AutoCommit) -> Result<ObjId, Error> {
    if let Some(draft) = draft(doc) {
        return Ok(draft);
    }
    let draft = start_draft(doc)?;
    let files = read_files(doc, &ROOT)?;
    put_files(doc, &draft, &files)?;
    Ok(draft)
}

impl<S: Store> Workspace<S> {
    pub(crate) fn app_versions(&mut self, block: &BlockId) -> Result<Vec<AppVersion>, Error> {
        let doc = self.app_doc(block)?;
        let in_use = model::string(doc, &ROOT, IN_USE);
        let mut stored = stored_versions(doc, &ROOT);
        let ids: Vec<_> = stored.iter().map(|(id, _)| id.clone()).collect();
        let mut known: HashMap<_, _> = self
            .store
            .actions(&ids)?
            .into_iter()
            .map(|action| (action.id, (action.at, action.actor)))
            .collect();
        stored.sort_by(|(a, _), (b, _)| {
            known
                .get(a)
                .map(|(at, _)| (at, a))
                .cmp(&known.get(b).map(|(at, _)| (at, b)))
        });
        stored
            .into_iter()
            .enumerate()
            .map(|(index, (action, summary))| {
                let made = known.remove(&action);
                Ok(AppVersion {
                    number: u32::try_from(index + 1).map_err(|_| Error::TooMany)?,
                    at: made.as_ref().map_or(0, |(at, _)| *at),
                    author: made.map(|(_, actor)| actor),
                    in_use: in_use.as_deref() == Some(action.as_str()),
                    action,
                    summary,
                })
            })
            .collect()
    }

    pub(crate) fn app_draft(&mut self, block: &BlockId) -> Result<Option<AppDraft>, Error> {
        let doc = self.app_doc(block)?;
        let Some(draft) = draft(doc) else {
            return Ok(None);
        };
        let files = read_files(doc, &draft)?;
        let current = read_files(doc, &ROOT)?;
        let bindings = draft_bindings(doc, &draft);
        let connections = connection_changes(&read_connections(doc, &ROOT), &bindings);
        let content = content(doc, &draft)?;
        let mut draft = AppDraft {
            changes: changes(&current, &files),
            files,
            summary: model::string(doc, &draft, SUMMARY),
            check: check_of(doc, &draft, &content),
            content,
            author: model::string(doc, &draft, AUTHOR)
                .and_then(|text| serde_json::from_str(&text).ok()),
            thread: model::string(doc, &draft, THREAD).filter(|thread| !thread.is_empty()),
            connections: Vec::new(),
            bindings,
        };
        for (alias, table) in connections {
            let table_name = match &table {
                Some(table) => self.table_name(table)?,
                None => None,
            };
            draft.connections.push(DraftConnection {
                alias,
                table,
                table_name,
            });
        }
        Ok(Some(draft))
    }

    fn editing(&mut self, page: &PageId, block: &BlockId) -> Result<&mut AutoCommit, Error> {
        self.end_checks(block);
        self.app_on(page, block)?;
        self.app_doc(block)
    }

    pub(crate) fn write_set_app_draft_file(
        &mut self,
        page: &PageId,
        block: &BlockId,
        path: &str,
        text: &str,
    ) -> Result<Written, Error> {
        self.change_draft_files(page, block, path, |files| {
            files.texts.insert(path.to_owned(), text.to_owned());
        })
    }

    pub(crate) fn write_set_app_draft_asset(
        &mut self,
        page: &PageId,
        block: &BlockId,
        path: &str,
        asset: &AppAsset,
    ) -> Result<Written, Error> {
        self.check_stored(path, asset)?;
        self.change_draft_files(page, block, path, |files| {
            files.assets.insert(path.to_owned(), asset.clone());
        })
    }

    fn change_draft_files(
        &mut self,
        page: &PageId,
        block: &BlockId,
        path: &str,
        change: impl FnOnce(&mut AppFiles),
    ) -> Result<Written, Error> {
        if path.is_empty() {
            return Err(Error::App("a file needs a name".into()));
        }
        let doc = self.editing(page, block)?;
        let draft = draft_of(doc)?;
        let mut files = read_files(doc, &draft)?;
        change(&mut files);
        files.check()?;
        put_files(doc, &draft, &files)?;
        Ok(Written::app(block))
    }

    pub(crate) fn write_remove_app_draft_file(
        &mut self,
        page: &PageId,
        block: &BlockId,
        path: &str,
    ) -> Result<Written, Error> {
        let doc = self.editing(page, block)?;
        let draft = draft_of(doc)?;
        let mut files = read_files(doc, &draft)?;
        if files.texts.remove(path).is_none() && files.assets.remove(path).is_none() {
            return Err(Error::NoChange);
        }
        put_files(doc, &draft, &files)?;
        Ok(Written::app(block))
    }

    pub(crate) fn write_set_app_draft_connection(
        &mut self,
        page: &PageId,
        block: &BlockId,
        alias: &str,
        table: &BlockId,
    ) -> Result<Written, Error> {
        self.app_on(page, block)?;
        self.table_doc(table)?;
        let template = self.app_template(block)?;
        self.stays_in_template(table, template.as_ref())?;
        let (entry, files) = {
            let doc = self.app_doc(block)?;
            let draft = draft_of(doc)?;
            draft_source(doc, &draft)?
        };
        let declaration = self.open_app(&entry, &files)?;
        declaration.require_connection(alias)?;
        self.end_checks(block);
        let doc = self.app_doc(block)?;
        let draft = draft_of(doc)?;
        bind(doc, &draft, alias, Some(table))?;
        Ok(Written::app(block))
    }

    pub(crate) fn write_remove_app_draft_connection(
        &mut self,
        page: &PageId,
        block: &BlockId,
        alias: &str,
    ) -> Result<Written, Error> {
        let doc = self.editing(page, block)?;
        let bound = current_bindings(doc);
        if !bound.contains_key(alias) {
            return Err(Error::NoChange);
        }
        let draft = draft_of(doc)?;
        bind(doc, &draft, alias, None)?;
        Ok(Written::app(block))
    }

    pub(crate) fn write_app_draft_check(
        &mut self,
        page: &PageId,
        block: &BlockId,
        summary: &str,
    ) -> Result<Written, Error> {
        self.write_draft_note(page, block, CHECK, summary)
    }

    pub(crate) fn write_discard_app_draft(
        &mut self,
        page: &PageId,
        block: &BlockId,
        shown: &str,
    ) -> Result<Written, Error> {
        let doc = self.editing(page, block)?;
        shown_draft(doc, shown, "discard")?;
        end_draft(doc)?;
        Ok(Written::app(block))
    }

    pub(crate) fn write_app_draft_summary(
        &mut self,
        page: &PageId,
        block: &BlockId,
        summary: &str,
    ) -> Result<Written, Error> {
        self.write_draft_note(page, block, SUMMARY, summary)
    }

    fn write_draft_note(
        &mut self,
        page: &PageId,
        block: &BlockId,
        key: &str,
        text: &str,
    ) -> Result<Written, Error> {
        let summary = one_line(text)?;
        self.app_on(page, block)?;
        let doc = self.app_doc(block)?;
        existing_draft(doc, if key == CHECK { "check" } else { "summarize" })?;
        let draft = draft_of(doc)?;
        doc.put(&draft, key, summary)?;
        if key == CHECK {
            let content = content(doc, &draft)?;
            doc.put(&draft, CHECKED, content)?;
        }
        Ok(Written::app(block))
    }

    pub fn app_drops(
        &mut self,
        page: &PageId,
        block: &BlockId,
        version: Option<&ActionId>,
    ) -> Result<AppDrops, Error> {
        let (entry, files) = self.source_to_apply(page, block, version)?;
        let declaration = self.open_app(&entry, &files)?;
        self.drops_of(block, &declaration)
    }

    pub(crate) fn source_to_apply(
        &mut self,
        page: &PageId,
        block: &BlockId,
        version: Option<&ActionId>,
    ) -> Result<(String, AppFiles), Error> {
        if let Some(version) = version {
            let (entry, files, _) = self.version_files(page, block, version)?;
            return Ok((entry, files));
        }
        self.app_on(page, block)?;
        let doc = self.app_doc(block)?;
        draft_source(doc, &existing_draft(doc, "apply")?)
    }

    pub(crate) fn write_apply_app_draft(
        &mut self,
        page: &PageId,
        block: &BlockId,
        shown: &str,
        number: u32,
        confirm: bool,
    ) -> Result<Written, Error> {
        self.end_checks(block);
        let area = self.app_area(block)?;
        self.app_on(page, block)?;
        let next =
            u32::try_from(self.app_versions(block)?.len() + 1).map_err(|_| Error::TooMany)?;
        let doc = self.app_doc(block)?;
        let draft = shown_draft(doc, shown, "apply")?;
        if check_of(doc, &draft, shown).is_none() {
            return Err(Error::NoCheck);
        }
        let (entry, files) = draft_source(doc, &draft)?;
        check_files(&entry, &files)?;
        if number != next {
            return Err(Error::App(format!("the next version is v{next}")));
        }
        let mut bindings = draft_bindings(doc, &draft);
        let declaration = self.open_app(&entry, &files)?;
        bindings.retain(|alias, _| declaration.connections.contains(alias));
        connect(self.app_doc(block)?, &bindings)?;
        let mut written = Written::app(block);
        let template = self.app_template(block)?;
        let tables = self.reconcile_app(block, &area, &declaration, confirm, template.as_ref())?;
        written.absorb(tables);
        Ok(written)
    }

    pub(crate) fn write_restore_app_version(
        &mut self,
        page: &PageId,
        block: &BlockId,
        (action, number): (&ActionId, u32),
        confirm: bool,
    ) -> Result<Written, Error> {
        self.end_checks(block);
        let area = self.app_area(block)?;
        let (entry, files, mut connections) = self.version_files(page, block, action)?;
        let doc = self.app_doc(block)?;
        if model::string(doc, &ROOT, IN_USE).as_deref() == Some(action.as_str()) {
            return Err(Error::NoChange);
        }
        let declaration = self.open_app(&entry, &files)?;
        connections.retain(|alias, _| declaration.connections.contains(alias));
        for (alias, table) in &connections {
            if self.table_name(table)?.is_none() {
                return Err(Error::App(format!(
                    "version v{number} binds {alias} to a Table that no longer exists"
                )));
            }
        }
        let doc = self.app_doc(block)?;
        doc.put(ROOT, ENTRY, entry.as_str())?;
        put_files(doc, &ROOT, &files)?;
        connect(doc, &connections)?;
        doc.put(ROOT, IN_USE, action.to_string())?;
        let mut written = Written::app(block);
        let template = self.app_template(block)?;
        let tables = self.reconcile_app(block, &area, &declaration, confirm, template.as_ref())?;
        written.absorb(tables);
        Ok(written)
    }

    fn version_files(
        &mut self,
        page: &PageId,
        block: &BlockId,
        action: &ActionId,
    ) -> Result<VersionFiles, Error> {
        self.app_on(page, block)?;
        let versions = stored_versions(self.app_doc(block)?, &ROOT);
        if !versions.iter().any(|(version, _)| version == action) {
            return Err(Error::NotFound);
        }
        let shown = Document::App(block.clone());
        let applied = self.target(action)?;
        let target = self
            .heads_at(std::slice::from_ref(&shown), &applied)?
            .into_iter()
            .next()
            .map(|(_, heads)| heads)
            .ok_or(Error::NotFound)?;
        let doc = self.doc(&shown)?;
        if !crate::model::has_all(doc, &target) {
            return Err(Error::Purged);
        }
        let then = model::earlier(doc, &target)?;
        let files = read_files(&then, &ROOT)?;
        Ok((
            model::string(&then, &ROOT, ENTRY).unwrap_or_default(),
            files,
            read_connections(&then, &ROOT),
        ))
    }

    pub(crate) fn stamp_new_apps(&mut self, action: &ActionId) -> Result<(), Error> {
        let made = self
            .docs
            .iter()
            .filter_map(|(document, loaded)| match document {
                Document::App(app) if loaded.chunks == 0 => Some(app.clone()),
                _ => None,
            });
        for app in made.collect::<Vec<_>>() {
            self.record_version(&app, action, FIRST)?;
        }
        Ok(())
    }

    pub(crate) fn stamp_app(
        &mut self,
        mutation: &Mutation,
        created: Option<&Created>,
        action: &ActionId,
        actor: &Actor,
    ) -> Result<(), Error> {
        match mutation {
            Mutation::CreateApp { .. } => {
                let Some(Created::Block { block, .. }) = created else {
                    return Err(Error::NotFound);
                };
                self.record_version(block, action, FIRST)
            }
            Mutation::CopyBlock { .. }
            | Mutation::DuplicatePage { .. }
            | Mutation::CreatePageFrom { .. }
            | Mutation::InsertTemplate { .. } => self.stamp_new_apps(action),
            Mutation::ApplyAppDraft { page, block, .. } => {
                self.app_on(page, block)?;
                let doc = self.app_doc(block)?;
                let draft = draft(doc).ok_or(Error::NotFound)?;
                let files = read_files(doc, &draft)?;
                let summary = match model::string(doc, &draft, SUMMARY) {
                    Some(summary) => summary,
                    None => derived_summary(&changes(&read_files(doc, &ROOT)?, &files)),
                };
                put_files(doc, &ROOT, &files)?;
                end_draft(doc)?;
                self.record_version(block, action, &summary)
            }
            Mutation::SetAppDraftFile { page, block, .. }
            | Mutation::SetAppDraftAsset { page, block, .. }
            | Mutation::RemoveAppDraftFile { page, block, .. }
            | Mutation::SetAppDraftConnection { page, block, .. }
            | Mutation::RemoveAppDraftConnection { page, block, .. }
            | Mutation::SetAppDraftCheck { page, block, .. }
            | Mutation::SetAppDraftSummary { page, block, .. } => {
                self.app_on(page, block)?;
                let doc = self.app_doc(block)?;
                if let Some(draft) = draft(doc) {
                    doc.put(
                        &draft,
                        AUTHOR,
                        serde_json::to_string(actor).unwrap_or_default(),
                    )?;
                    let thread = match actor {
                        Actor::Agent { thread, .. } => thread.as_str(),
                        _ => "",
                    };
                    doc.put(&draft, THREAD, thread)?;
                }
                Ok(())
            }
            _ => Ok(()),
        }
    }

    fn record_version(
        &mut self,
        block: &BlockId,
        action: &ActionId,
        summary: &str,
    ) -> Result<(), Error> {
        let doc = self.app_doc(block)?;
        let versions = model::top(doc, VERSIONS)?;
        let version = doc.put_object(&versions, action.to_string(), ObjType::Map)?;
        doc.put(&version, SUMMARY, summary)?;
        doc.put(ROOT, IN_USE, action.to_string())?;
        Ok(())
    }
}
