use std::collections::{BTreeMap, BTreeSet, HashMap};

use automerge::transaction::Transactable;
use automerge::{AutoCommit, ObjId, ObjType, ROOT, ReadDoc};

use crate::Limit;
use crate::app::{
    CONNECTIONS, ENTRY, check_files, check_size, put_connections, put_files, read_connections,
    read_files,
};
use crate::model;
use crate::revision_restore::has_all;
use crate::store::Store;
use crate::text_diff;
use crate::workspace::{Workspace, Written};
use crate::{Action, ActionId, Actor, BlockId, Created, Document, Error, Mutation, PageId};

pub use liquid_channel::MAX_SUMMARY_BYTES;

const DRAFT: &str = "draft";
const CHECK: &str = "check";
const AUTHOR: &str = "author";
const THREAD: &str = "thread";
const VERSIONS: &str = "versions";
const SUMMARY: &str = "summary";
const IN_USE: &str = "version";
const FIRST: &str = "First version";

type VersionFiles = (
    ActionId,
    String,
    BTreeMap<String, String>,
    BTreeMap<String, BlockId>,
);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppDraft {
    pub files: BTreeMap<String, String>,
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
    pub patch: String,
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

struct Numbered {
    number: u32,
    action: ActionId,
    summary: String,
    made: Option<Action>,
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

fn changes(
    current: &BTreeMap<String, String>,
    draft: &BTreeMap<String, String>,
) -> Vec<DraftChange> {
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
                patch: text_diff::patch(old, new),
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

pub(crate) fn draft_bindings(doc: &AutoCommit, draft: &ObjId) -> BTreeMap<String, BlockId> {
    if model::child(doc, draft, CONNECTIONS).is_some() {
        read_connections(doc, draft)
    } else {
        read_connections(doc, &ROOT)
    }
}

fn draft_connections(doc: &mut AutoCommit, draft: &ObjId) -> Result<ObjId, Error> {
    if let Some(map) = model::child(doc, draft, CONNECTIONS) {
        return Ok(map);
    }
    let applied = read_connections(doc, &ROOT);
    put_connections(doc, draft, &applied)
}

pub(crate) fn mirror_connection(
    doc: &mut AutoCommit,
    alias: &str,
    table: Option<&BlockId>,
) -> Result<(), Error> {
    let Some(draft) = model::child(doc, &ROOT, DRAFT) else {
        return Ok(());
    };
    let map = draft_connections(doc, &draft)?;
    match table {
        Some(table) => doc.put(&map, alias, table.as_str())?,
        None => {
            if model::string(doc, &map, alias).is_some() {
                doc.delete(&map, alias)?;
            }
        }
    }
    clear_check(doc, &draft)
}

fn clear_check(doc: &mut AutoCommit, draft: &ObjId) -> Result<(), Error> {
    if model::string(doc, draft, CHECK).is_some() {
        doc.delete(draft, CHECK)?;
    }
    Ok(())
}

fn draft_of(doc: &mut AutoCommit, app: &ObjId) -> Result<ObjId, Error> {
    if let Some(draft) = model::child(doc, app, DRAFT) {
        return Ok(draft);
    }
    let draft = doc.put_object(app, DRAFT, ObjType::Map)?;
    let files = read_files(doc, app)?;
    put_files(doc, &draft, &files)?;
    Ok(draft)
}

impl<S: Store> Workspace<S> {
    fn numbered(&mut self, stored: Vec<(ActionId, String)>) -> Result<Vec<Numbered>, Error> {
        let ids: Vec<ActionId> = stored.iter().map(|(action, _)| action.clone()).collect();
        let mut known: HashMap<ActionId, Action> = self
            .reaching(&ids)?
            .into_iter()
            .map(|action| (action.id.clone(), action))
            .collect();
        let mut stored = stored;
        stored.sort_by_key(|(action, _)| known.get(action).map(|made| (made.at, made.id.clone())));
        stored
            .into_iter()
            .enumerate()
            .map(|(index, (action, summary))| {
                Ok(Numbered {
                    number: u32::try_from(index + 1).map_err(|_| Error::TooMany)?,
                    made: known.remove(&action),
                    action,
                    summary,
                })
            })
            .collect()
    }

    pub(crate) fn app_state(
        &mut self,
        page: &PageId,
        block: &BlockId,
    ) -> Result<(Option<AppDraft>, Vec<AppVersion>), Error> {
        self.app_on(page, block)?;
        let doc = self.app_doc(block)?;
        let app = ROOT;
        let in_use = model::string(doc, &app, IN_USE);
        let draft = match model::child(doc, &app, DRAFT) {
            Some(draft) => {
                let files = read_files(doc, &draft)?;
                let current = read_files(doc, &app)?;
                let bindings = draft_bindings(doc, &draft);
                let connections = connection_changes(&read_connections(doc, &app), &bindings);
                Some((
                    AppDraft {
                        changes: changes(&current, &files),
                        files,
                        summary: model::string(doc, &draft, SUMMARY),
                        check: model::string(doc, &draft, CHECK),
                        author: model::string(doc, &draft, AUTHOR)
                            .and_then(|text| serde_json::from_str(&text).ok()),
                        thread: model::string(doc, &draft, THREAD)
                            .filter(|thread| !thread.is_empty()),
                        connections: Vec::new(),
                        bindings,
                    },
                    connections,
                ))
            }
            None => None,
        };
        let stored = stored_versions(doc, &app);
        let draft = match draft {
            Some((mut draft, connections)) => {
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
                Some(draft)
            }
            None => None,
        };
        let versions = self
            .numbered(stored)?
            .into_iter()
            .map(|version| AppVersion {
                number: version.number,
                at: version.made.as_ref().map_or(0, |made| made.at),
                author: version.made.as_ref().map(|made| made.actor.clone()),
                summary: version.summary,
                in_use: in_use.as_deref() == Some(version.action.to_string().as_str()),
                action: version.action,
            })
            .collect();
        Ok((draft, versions))
    }

    pub(crate) fn write_set_app_draft_file(
        &mut self,
        page: &PageId,
        block: &BlockId,
        path: &str,
        text: &str,
    ) -> Result<Written, Error> {
        self.end_checks(block);
        if path.is_empty() {
            return Err(Error::App("a file needs a name".into()));
        }
        self.app_on(page, block)?;
        let doc = self.app_doc(block)?;
        let app = ROOT;
        let draft = draft_of(doc, &app)?;
        let mut files = read_files(doc, &draft)?;
        files.insert(path.to_owned(), text.to_owned());
        check_size(&files)?;
        put_files(doc, &draft, &files)?;
        clear_check(doc, &draft)?;
        Ok(Written::app(block))
    }

    pub(crate) fn write_remove_app_draft_file(
        &mut self,
        page: &PageId,
        block: &BlockId,
        path: &str,
    ) -> Result<Written, Error> {
        self.end_checks(block);
        self.app_on(page, block)?;
        let doc = self.app_doc(block)?;
        let app = ROOT;
        let draft = model::child(doc, &app, DRAFT).ok_or(Error::NoChange)?;
        let mut files = read_files(doc, &draft)?;
        if files.remove(path).is_none() {
            return Err(Error::NoChange);
        }
        put_files(doc, &draft, &files)?;
        clear_check(doc, &draft)?;
        Ok(Written::app(block))
    }

    pub(crate) fn write_set_app_draft_connection(
        &mut self,
        page: &PageId,
        block: &BlockId,
        alias: &str,
        table: &BlockId,
    ) -> Result<Written, Error> {
        self.end_checks(block);
        self.app_on(page, block)?;
        self.table_doc(table)?;
        let (entry, files) = {
            let doc = self.app_doc(block)?;
            let draft = draft_of(doc, &ROOT)?;
            (
                model::string(doc, &ROOT, ENTRY).unwrap_or_default(),
                read_files(doc, &draft)?,
            )
        };
        let (_, declaration) = self.open_app(&entry, files)?;
        if !declaration.connections.iter().any(|known| known == alias) {
            return Err(Error::App(format!(
                "the App declares no connection named {alias}"
            )));
        }
        let doc = self.app_doc(block)?;
        let draft = model::child(doc, &ROOT, DRAFT).ok_or(Error::NotFound)?;
        let map = draft_connections(doc, &draft)?;
        doc.put(&map, alias, table.as_str())?;
        clear_check(doc, &draft)?;
        Ok(Written::app(block))
    }

    pub(crate) fn write_remove_app_draft_connection(
        &mut self,
        page: &PageId,
        block: &BlockId,
        alias: &str,
    ) -> Result<Written, Error> {
        self.end_checks(block);
        self.app_on(page, block)?;
        let doc = self.app_doc(block)?;
        let bound = match model::child(doc, &ROOT, DRAFT) {
            Some(draft) => draft_bindings(doc, &draft),
            None => read_connections(doc, &ROOT),
        };
        if !bound.contains_key(alias) {
            return Err(Error::NoChange);
        }
        let draft = draft_of(doc, &ROOT)?;
        let map = draft_connections(doc, &draft)?;
        doc.delete(&map, alias)?;
        clear_check(doc, &draft)?;
        Ok(Written::app(block))
    }

    pub(crate) fn write_app_draft_check(
        &mut self,
        page: &PageId,
        block: &BlockId,
        summary: &str,
    ) -> Result<Written, Error> {
        let summary = one_line(summary)?;
        self.app_on(page, block)?;
        let doc = self.app_doc(block)?;
        let app = ROOT;
        let draft = model::child(doc, &app, DRAFT)
            .ok_or_else(|| Error::App("the App has no draft to check".into()))?;
        doc.put(&draft, CHECK, summary)?;
        Ok(Written::app(block))
    }

    pub(crate) fn write_discard_app_draft(
        &mut self,
        page: &PageId,
        block: &BlockId,
    ) -> Result<Written, Error> {
        self.end_checks(block);
        self.app_on(page, block)?;
        let doc = self.app_doc(block)?;
        let app = ROOT;
        if model::child(doc, &app, DRAFT).is_none() {
            return Err(Error::NoChange);
        }
        doc.delete(&app, DRAFT)?;
        Ok(Written::app(block))
    }

    pub(crate) fn write_app_draft_summary(
        &mut self,
        page: &PageId,
        block: &BlockId,
        summary: &str,
    ) -> Result<Written, Error> {
        let summary = one_line(summary)?;
        self.app_on(page, block)?;
        let doc = self.app_doc(block)?;
        let app = ROOT;
        let draft = model::child(doc, &app, DRAFT)
            .ok_or_else(|| Error::App("the App has no draft to summarize".into()))?;
        doc.put(&draft, SUMMARY, summary)?;
        Ok(Written::app(block))
    }

    pub fn app_drops(
        &mut self,
        page: &PageId,
        block: &BlockId,
        version: Option<u32>,
    ) -> Result<Vec<String>, Error> {
        let (entry, files) = match version {
            Some(number) => {
                let (_, entry, files, _) = self.version_files(page, block, number)?;
                (entry, files)
            }
            None => {
                self.app_on(page, block)?;
                let doc = self.app_doc(block)?;
                let draft = model::child(doc, &ROOT, DRAFT)
                    .ok_or_else(|| Error::App("the App has no draft to apply".into()))?;
                (
                    model::string(doc, &ROOT, ENTRY).unwrap_or_default(),
                    read_files(doc, &draft)?,
                )
            }
        };
        let (_, declaration) = self.open_app(&entry, files)?;
        self.drops_of(block, &declaration)
    }

    pub(crate) fn write_apply_app_draft(
        &mut self,
        page: &PageId,
        block: &BlockId,
        number: u32,
        confirm: bool,
    ) -> Result<Written, Error> {
        self.end_checks(block);
        let area = self.app_area(block)?;
        let stored = {
            self.app_on(page, block)?;
            let doc = self.app_doc(block)?;
            let app = ROOT;
            stored_versions(doc, &app)
        };
        let next = u32::try_from(self.numbered(stored)?.len() + 1).map_err(|_| Error::TooMany)?;
        self.app_on(page, block)?;
        let doc = self.app_doc(block)?;
        let app = ROOT;
        let draft = model::child(doc, &app, DRAFT)
            .ok_or_else(|| Error::App("the App has no draft to apply".into()))?;
        if model::string(doc, &draft, CHECK).is_none() {
            return Err(Error::NoCheck);
        }
        let files = read_files(doc, &draft)?;
        let entry = model::string(doc, &app, ENTRY).unwrap_or_default();
        check_files(&entry, &files)?;
        if number != next {
            return Err(Error::App(format!("the next version is v{next}")));
        }
        let (_, declaration) = self.open_app(&entry, files)?;
        let mut written = Written::app(block);
        written.absorb(self.reconcile_app(block, &area, &declaration, confirm)?);
        Ok(written)
    }

    pub(crate) fn write_restore_app_version(
        &mut self,
        page: &PageId,
        block: &BlockId,
        number: u32,
        confirm: bool,
    ) -> Result<Written, Error> {
        self.end_checks(block);
        let area = self.app_area(block)?;
        let (action, entry, files, connections) = self.version_files(page, block, number)?;
        self.app_on(page, block)?;
        let doc = self.app_doc(block)?;
        let app = ROOT;
        if model::string(doc, &app, IN_USE).as_deref() == Some(action.to_string().as_str()) {
            return Err(Error::NoChange);
        }
        for (alias, table) in &connections {
            if self.table_name(table)?.is_none() {
                return Err(Error::App(format!(
                    "version v{number} binds {alias} to a Table that no longer exists"
                )));
            }
        }
        let (_, declaration) = self.open_app(&entry, files.clone())?;
        let doc = self.app_doc(block)?;
        let app = ROOT;
        doc.put(&app, ENTRY, entry.as_str())?;
        put_files(doc, &app, &files)?;
        put_connections(doc, &app, &connections)?;
        doc.put(&app, IN_USE, action.to_string())?;
        let mut written = Written::app(block);
        written.absorb(self.reconcile_app(block, &area, &declaration, confirm)?);
        Ok(written)
    }

    fn version_files(
        &mut self,
        page: &PageId,
        block: &BlockId,
        number: u32,
    ) -> Result<VersionFiles, Error> {
        let stored = {
            self.app_on(page, block)?;
            let doc = self.app_doc(block)?;
            let app = ROOT;
            stored_versions(doc, &app)
        };
        let action = self
            .numbered(stored)?
            .into_iter()
            .find(|version| version.number == number)
            .map(|version| version.action)
            .ok_or_else(|| Error::App(format!("the App has no version v{number}")))?;
        let shown = Document::App(block.clone());
        let target = self
            .heads_at(std::slice::from_ref(&shown), &action)?
            .into_iter()
            .next()
            .map(|(_, heads)| heads)
            .ok_or(Error::NotFound)?;
        let doc = self.doc(&shown)?;
        if !has_all(doc, &target) {
            return Err(Error::Purged);
        }
        let then = doc.fork_at(&target)?;
        Ok((
            action,
            model::string(&then, &ROOT, ENTRY).unwrap_or_default(),
            read_files(&then, &ROOT)?,
            read_connections(&then, &ROOT),
        ))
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
            Mutation::CopyBlock { .. } => match created {
                Some(Created::Block { block, .. })
                    if self.docs.contains_key(&Document::App(block.clone())) =>
                {
                    self.record_version(block, action, FIRST)
                }
                _ => Ok(()),
            },
            Mutation::ApplyAppDraft { page, block, .. } => {
                self.app_on(page, block)?;
                let doc = self.app_doc(block)?;
                let app = ROOT;
                let draft = model::child(doc, &app, DRAFT).ok_or(Error::NotFound)?;
                let files = read_files(doc, &draft)?;
                let summary = match model::string(doc, &draft, SUMMARY) {
                    Some(summary) => summary,
                    None => derived_summary(&changes(&read_files(doc, &app)?, &files)),
                };
                let bindings = draft_bindings(doc, &draft);
                put_files(doc, &app, &files)?;
                put_connections(doc, &app, &bindings)?;
                doc.delete(&app, DRAFT)?;
                self.record_version(block, action, &summary)
            }
            Mutation::SetAppDraftFile { page, block, .. }
            | Mutation::RemoveAppDraftFile { page, block, .. }
            | Mutation::SetAppDraftConnection { page, block, .. }
            | Mutation::RemoveAppDraftConnection { page, block, .. }
            | Mutation::SetAppDraftCheck { page, block, .. }
            | Mutation::SetAppDraftSummary { page, block, .. } => {
                self.app_on(page, block)?;
                let doc = self.app_doc(block)?;
                let app = ROOT;
                if let Some(draft) = model::child(doc, &app, DRAFT) {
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
        let app = ROOT;
        let versions = match model::child(doc, &app, VERSIONS) {
            Some(versions) => versions,
            None => doc.put_object(&app, VERSIONS, ObjType::Map)?,
        };
        let version = doc.put_object(&versions, action.to_string(), ObjType::Map)?;
        doc.put(&version, SUMMARY, summary)?;
        doc.put(&app, IN_USE, action.to_string())?;
        Ok(())
    }
}
