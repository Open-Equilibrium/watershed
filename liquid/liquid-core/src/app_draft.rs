use std::collections::{BTreeMap, BTreeSet, HashMap};

use automerge::transaction::Transactable;
use automerge::{AutoCommit, ObjId, ObjType, ReadDoc};

use crate::app::{ENTRY, check_files, check_size, put_files, read_files};
use crate::model;
use crate::revision_restore::has_all;
use crate::store::Store;
use crate::text_diff;
use crate::workspace::{Workspace, Written};
use crate::{
    Action, ActionId, Actor, BlockId, BlockKind, Created, Document, Error, Mutation, PageId,
};

pub const MAX_SUMMARY_BYTES: usize = 200;

const DRAFT: &str = "draft";
const CHECK: &str = "check";
const AUTHOR: &str = "author";
const VERSIONS: &str = "versions";
const SUMMARY: &str = "summary";
const IN_USE: &str = "version";
const FIRST: &str = "First version";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppDraft {
    pub files: BTreeMap<String, String>,
    pub check: Option<String>,
    pub author: String,
    pub changes: Vec<DraftChange>,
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
    pub author: String,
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
        Actor::App { .. } => "an App".to_owned(),
    }
}

fn one_line(text: &str) -> Result<String, Error> {
    if text.trim().is_empty() || text.contains(['\n', '\r']) {
        return Err(Error::App("a version summary is one line".into()));
    }
    if text.len() > MAX_SUMMARY_BYTES {
        return Err(Error::TooLong);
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
        let recent = self.reaching(&ids)?;
        let rank: HashMap<ActionId, usize> = recent
            .iter()
            .enumerate()
            .map(|(rank, action)| (action.id.clone(), rank))
            .collect();
        let mut known: HashMap<ActionId, Action> = recent
            .into_iter()
            .map(|action| (action.id.clone(), action))
            .collect();
        let mut stored = stored;
        stored.sort_by_key(|(action, _)| std::cmp::Reverse(rank.get(action).copied()));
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
        let doc = self.page_doc(page)?;
        let app = model::of_kind(doc, block.as_str(), BlockKind::App).ok_or(Error::NotFound)?;
        let in_use = model::string(doc, &app, IN_USE);
        let draft = match model::child(doc, &app, DRAFT) {
            Some(draft) => {
                let files = read_files(doc, &draft)?;
                let current = read_files(doc, &app)?;
                Some(AppDraft {
                    changes: changes(&current, &files),
                    files,
                    check: model::string(doc, &draft, CHECK),
                    author: model::string(doc, &draft, AUTHOR).unwrap_or_default(),
                })
            }
            None => None,
        };
        let stored = stored_versions(doc, &app);
        let versions = self
            .numbered(stored)?
            .into_iter()
            .map(|version| AppVersion {
                number: version.number,
                at: version.made.as_ref().map_or(0, |made| made.at),
                author: version
                    .made
                    .as_ref()
                    .map_or_else(String::new, |made| actor_label(&made.actor)),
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
        if path.is_empty() {
            return Err(Error::App("a file needs a name".into()));
        }
        let doc = self.page_doc(page)?;
        let app = model::of_kind(doc, block.as_str(), BlockKind::App).ok_or(Error::NotFound)?;
        let draft = draft_of(doc, &app)?;
        let mut files = read_files(doc, &draft)?;
        files.insert(path.to_owned(), text.to_owned());
        check_size(&files)?;
        put_files(doc, &draft, &files)?;
        clear_check(doc, &draft)?;
        Ok(Written::block(page, block))
    }

    pub(crate) fn write_remove_app_draft_file(
        &mut self,
        page: &PageId,
        block: &BlockId,
        path: &str,
    ) -> Result<Written, Error> {
        let doc = self.page_doc(page)?;
        let app = model::of_kind(doc, block.as_str(), BlockKind::App).ok_or(Error::NotFound)?;
        let draft = model::child(doc, &app, DRAFT).ok_or(Error::NoChange)?;
        let mut files = read_files(doc, &draft)?;
        if files.remove(path).is_none() {
            return Err(Error::NoChange);
        }
        put_files(doc, &draft, &files)?;
        clear_check(doc, &draft)?;
        Ok(Written::block(page, block))
    }

    pub(crate) fn write_app_draft_check(
        &mut self,
        page: &PageId,
        block: &BlockId,
        summary: &str,
    ) -> Result<Written, Error> {
        let summary = one_line(summary)?;
        let doc = self.page_doc(page)?;
        let app = model::of_kind(doc, block.as_str(), BlockKind::App).ok_or(Error::NotFound)?;
        let draft = model::child(doc, &app, DRAFT)
            .ok_or_else(|| Error::App("the App has no draft to check".into()))?;
        doc.put(&draft, CHECK, summary)?;
        Ok(Written::block(page, block))
    }

    pub(crate) fn write_discard_app_draft(
        &mut self,
        page: &PageId,
        block: &BlockId,
    ) -> Result<Written, Error> {
        let doc = self.page_doc(page)?;
        let app = model::of_kind(doc, block.as_str(), BlockKind::App).ok_or(Error::NotFound)?;
        if model::child(doc, &app, DRAFT).is_none() {
            return Err(Error::NoChange);
        }
        doc.delete(&app, DRAFT)?;
        Ok(Written::block(page, block))
    }

    pub(crate) fn write_app_draft_summary(
        &mut self,
        page: &PageId,
        block: &BlockId,
        summary: &str,
    ) -> Result<Written, Error> {
        let summary = one_line(summary)?;
        let doc = self.page_doc(page)?;
        let app = model::of_kind(doc, block.as_str(), BlockKind::App).ok_or(Error::NotFound)?;
        let draft = model::child(doc, &app, DRAFT)
            .ok_or_else(|| Error::App("the App has no draft to summarize".into()))?;
        doc.put(&draft, SUMMARY, summary)?;
        Ok(Written::block(page, block))
    }

    pub(crate) fn write_apply_app_draft(
        &mut self,
        page: &PageId,
        block: &BlockId,
        number: u32,
        confirm: bool,
    ) -> Result<Written, Error> {
        let area = self.area_of(page)?;
        let stored = {
            let doc = self.page_doc(page)?;
            let app = model::of_kind(doc, block.as_str(), BlockKind::App).ok_or(Error::NotFound)?;
            stored_versions(doc, &app)
        };
        let next = u32::try_from(self.numbered(stored)?.len() + 1).map_err(|_| Error::TooMany)?;
        let doc = self.page_doc(page)?;
        let app = model::of_kind(doc, block.as_str(), BlockKind::App).ok_or(Error::NotFound)?;
        let draft = model::child(doc, &app, DRAFT)
            .ok_or_else(|| Error::App("the App has no draft to apply".into()))?;
        let files = read_files(doc, &draft)?;
        let entry = model::string(doc, &app, ENTRY).unwrap_or_default();
        check_files(&entry, &files)?;
        if number != next {
            return Err(Error::App(format!("the next version is v{next}")));
        }
        let (_, declaration) = self.open_app(&entry, files)?;
        let mut written = Written::block(page, block);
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
        let area = self.area_of(page)?;
        let (action, entry, files) = self.version_files(page, block, number)?;
        let doc = self.page_doc(page)?;
        let app = model::of_kind(doc, block.as_str(), BlockKind::App).ok_or(Error::NotFound)?;
        if model::string(doc, &app, IN_USE).as_deref() == Some(action.to_string().as_str()) {
            return Err(Error::NoChange);
        }
        let (_, declaration) = self.open_app(&entry, files.clone())?;
        let doc = self.page_doc(page)?;
        doc.put(&app, ENTRY, entry.as_str())?;
        put_files(doc, &app, &files)?;
        doc.put(&app, IN_USE, action.to_string())?;
        let mut written = Written::block(page, block);
        written.absorb(self.reconcile_app(block, &area, &declaration, confirm)?);
        Ok(written)
    }

    fn version_files(
        &mut self,
        page: &PageId,
        block: &BlockId,
        number: u32,
    ) -> Result<(ActionId, String, BTreeMap<String, String>), Error> {
        let stored = {
            let doc = self.page_doc(page)?;
            let app = model::of_kind(doc, block.as_str(), BlockKind::App).ok_or(Error::NotFound)?;
            stored_versions(doc, &app)
        };
        let action = self
            .numbered(stored)?
            .into_iter()
            .find(|version| version.number == number)
            .map(|version| version.action)
            .ok_or_else(|| Error::App(format!("the App has no version v{number}")))?;
        let shown = Document::Page(page.clone());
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
        let app = model::of_kind(&then, block.as_str(), BlockKind::App).ok_or(Error::NotFound)?;
        Ok((
            action,
            model::string(&then, &app, ENTRY).unwrap_or_default(),
            read_files(&then, &app)?,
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
            Mutation::CreateApp { page, .. } => {
                let Some(Created::Block { block, .. }) = created else {
                    return Err(Error::NotFound);
                };
                self.record_version(page, block, action, FIRST)
            }
            Mutation::ApplyAppDraft { page, block, .. } => {
                let doc = self.page_doc(page)?;
                let app =
                    model::of_kind(doc, block.as_str(), BlockKind::App).ok_or(Error::NotFound)?;
                let draft = model::child(doc, &app, DRAFT).ok_or(Error::NotFound)?;
                let files = read_files(doc, &draft)?;
                let summary = match model::string(doc, &draft, SUMMARY) {
                    Some(summary) => summary,
                    None => derived_summary(&changes(&read_files(doc, &app)?, &files)),
                };
                put_files(doc, &app, &files)?;
                doc.delete(&app, DRAFT)?;
                self.record_version(page, block, action, &summary)
            }
            Mutation::SetAppDraftFile { page, block, .. }
            | Mutation::RemoveAppDraftFile { page, block, .. }
            | Mutation::SetAppDraftCheck { page, block, .. }
            | Mutation::SetAppDraftSummary { page, block, .. } => {
                let doc = self.page_doc(page)?;
                let app =
                    model::of_kind(doc, block.as_str(), BlockKind::App).ok_or(Error::NotFound)?;
                if let Some(draft) = model::child(doc, &app, DRAFT) {
                    doc.put(&draft, AUTHOR, actor_label(actor))?;
                }
                Ok(())
            }
            _ => Ok(()),
        }
    }

    fn record_version(
        &mut self,
        page: &PageId,
        block: &BlockId,
        action: &ActionId,
        summary: &str,
    ) -> Result<(), Error> {
        let doc = self.page_doc(page)?;
        let app = model::of_kind(doc, block.as_str(), BlockKind::App).ok_or(Error::NotFound)?;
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
