use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use automerge::{AutoCommit, ChangeHash, ObjType, ReadDoc, ScalarValue, Value};

use crate::automation::AUTOMATIONS;
use crate::database::FIELDS;
use crate::model::{DELETED, SORT, VIEWS};
use crate::patch::is_mark_key;
use crate::review_lines::thread_of;
use crate::review_stand::{CELL, Found, Heads, Path, cell_of, is_gone, of_cell, read, value_in};
use crate::revision::batch_after;
use crate::revision_changes::written_paths;
use crate::store::Store;
use crate::workspace::Workspace;
use crate::{Action, ActionId, Actor, Document, Error, Mutation, Operation};

pub(crate) type Id = u128;

pub(crate) struct Mention {
    pub(crate) id: ActionId,
    pub(crate) by: Actor,
    changes: Vec<(Document, ChangeHash)>,
}

pub(crate) struct Use {
    pub(crate) mention: Arc<Mention>,
    pub(crate) document: Document,
    pub(crate) place: Path,
}

type Brought = Vec<(Path, HashSet<Id>)>;

#[derive(Default)]
pub(crate) struct Mentions {
    read: HashSet<ActionId>,
    oldest: Option<ActionId>,
    of: HashMap<Id, Vec<Arc<Mention>>>,
    untold: Vec<Arc<Mention>>,
    brought: HashMap<ChangeHash, Arc<Brought>>,
}

pub(crate) fn ids_in(text: &str) -> impl Iterator<Item = Id> {
    let words = text.split(|letter: char| !letter.is_ascii_hexdigit());
    let ids = words.filter(|word| word.len() == 32);
    ids.filter_map(|id| Id::from_str_radix(id, 16).ok())
}

fn place_of(path: &[String]) -> Path {
    if let Some((_, field)) = cell_of(path) {
        return of_cell(path, field);
    }
    let of_field = path.get(2).is_some_and(|key| key == FIELDS);
    path[..path.len().min(if of_field { 4 } else { 2 })].to_vec()
}

fn ids_told(operation: &Operation) -> Option<HashSet<Id>> {
    let told = match operation {
        Operation::Mutation(mutation) => match mutation {
            Mutation::DuplicatePage { .. }
            | Mutation::CreatePageFrom { .. }
            | Mutation::InsertTemplate { .. }
            | Mutation::EditTemplate { .. }
            | Mutation::CopyBlock { .. }
            | Mutation::DuplicateTable { .. }
            | Mutation::ApplyAppDraft { .. }
            | Mutation::RestoreAppVersion { .. } => return None,
            Mutation::SetCell { value, .. } | Mutation::SetFirstCell { value, .. } => {
                serde_json::to_string(value)
            }
            Mutation::SetCells { cells, .. } => serde_json::to_string(cells),
            Mutation::ChangeValues { cells, values, .. } => serde_json::to_string(&(cells, values)),
            mutation => serde_json::to_string(mutation),
        },
        Operation::App { .. } | Operation::Restore { .. } => return None,
        operation => serde_json::to_string(operation),
    };
    Some(ids_in(&told.unwrap_or_default()).collect())
}

fn scalar_ids(value: &ScalarValue) -> impl Iterator<Item = Id> {
    let text = match value {
        ScalarValue::Str(text) => text.as_str(),
        _ => "",
    };
    ids_in(text)
}

fn ids_held(doc: &AutoCommit, (value, id): &Found, heads: Heads) -> HashSet<Id> {
    match value {
        Value::Scalar(value) => scalar_ids(value).collect(),
        Value::Object(ObjType::Text) => {
            let marks = match heads {
                Some(heads) => doc.marks_at(id, heads),
                None => doc.marks(id),
            };
            let marks = marks.unwrap_or_default();
            let ids = marks.iter().flat_map(|mark| scalar_ids(mark.value()));
            ids.collect()
        }
        Value::Object(ObjType::List) => {
            let count = heads.map_or_else(|| doc.length(id), |heads| doc.length_at(id, heads));
            let items = (0..count).filter_map(|at| read(doc, id, at, heads));
            let mut found = HashSet::new();
            for (value, item) in items {
                if let Value::Scalar(value) = &value {
                    found.extend(scalar_ids(value));
                    continue;
                }
                let keys: Vec<String> = match heads {
                    Some(heads) => doc.keys_at(&item, heads).collect(),
                    None => doc.keys(&item).collect(),
                };
                for key in keys {
                    if let Some((Value::Scalar(value), _)) = read(doc, &item, key, heads) {
                        found.extend(scalar_ids(&value));
                    }
                }
            }
            found
        }
        Value::Object(_) => HashSet::new(),
    }
}

fn ids_at(doc: &AutoCommit, path: &[String], heads: Heads) -> HashSet<Id> {
    let Some(found) = value_in(doc, path, heads) else {
        return HashSet::new();
    };
    let mut ids = ids_held(doc, &found, heads);
    let key = path.get(CELL).filter(|_| cell_of(path).is_some());
    let key = key.and_then(|key| key.split_once('/'));
    ids.extend(key.into_iter().flat_map(|(_, id)| ids_in(id)));
    ids
}

fn is_reference(document: &Document, path: &[String]) -> bool {
    let told = |key: &String| key == SORT || key == DELETED || is_mark_key(key);
    let first = path.first().map(String::as_str);
    !path.last().is_some_and(told)
        && match document {
            Document::Workspace => first == Some(AUTOMATIONS),
            Document::Table(_) | Document::App(_) => first != Some(VIEWS),
            _ => true,
        }
}

impl Mentions {
    fn keep(&mut self, action: Action) {
        #[cfg(test)]
        crate::tests::worked(1);
        self.read.insert(action.id.clone());
        let by = action.approver.unwrap_or(action.actor);
        if action.changes.is_empty() || matches!(thread_of(&by), Actor::Agent { .. }) {
            return;
        }
        let ids = ids_told(&action.operation);
        let mention = Arc::new(Mention {
            id: action.id,
            by,
            changes: action.changes,
        });
        match ids {
            Some(ids) => ids
                .into_iter()
                .for_each(|id| self.of.entry(id).or_default().push(mention.clone())),
            None => self.untold.push(mention),
        }
    }

    fn naming(&self, ids: &HashSet<Id>) -> Vec<Arc<Mention>> {
        let mut seen = HashSet::new();
        let named = ids.iter().filter_map(|id| self.of.get(id)).flatten();
        let all = named.chain(&self.untold);
        all.filter(|mention| seen.insert(&mention.id))
            .cloned()
            .collect()
    }
}

impl<S: Store> Workspace<S> {
    pub(crate) fn read_mentions(&mut self, back_to: &ActionId) -> Result<(), Error> {
        let oldest = self.reviewed.mentions.oldest.clone();
        let mut newer: Vec<Action> = Vec::new();
        let mut from: Option<ActionId> = None;
        while let Some(oldest) = &oldest {
            let page = self
                .store
                .history(from.as_ref(), batch_after(newer.len()))?;
            let known = &self.reviewed.mentions.read;
            let count = newer.len() + page.len();
            newer.extend(
                page.into_iter()
                    .take_while(|action| !known.contains(&action.id)),
            );
            from = newer.last().map(|action| action.id.clone());
            if newer.len() < count || from.is_none() {
                from = Some(oldest.clone());
                break;
            }
        }
        let mentions = &mut self.reviewed.mentions;
        newer.into_iter().for_each(|action| mentions.keep(action));
        let mut count = 0;
        while !self.reviewed.mentions.read.contains(back_to) {
            let page = self.store.history(from.as_ref(), batch_after(count))?;
            let Some(last) = page.last() else {
                break;
            };
            count += page.len();
            from = Some(last.id.clone());
            let mentions = &mut self.reviewed.mentions;
            mentions.oldest.clone_from(&from);
            page.into_iter().for_each(|action| mentions.keep(action));
        }
        Ok(())
    }

    fn references_in(
        &mut self,
        document: &Document,
        hash: &ChangeHash,
    ) -> Result<Arc<Brought>, Error> {
        if let Some(known) = self.reviewed.mentions.brought.get(hash) {
            return Ok(known.clone());
        }
        let doc = self.doc(document)?;
        let before = doc.get_change_meta_by_hash(hash);
        let before = before
            .map(|change| change.deps.to_vec())
            .unwrap_or_default();
        let mut found = Brought::new();
        for path in written_paths(doc, hash) {
            if is_reference(document, &path) {
                let mut ids = ids_at(doc, &path, Some(&[*hash]));
                if !ids.is_empty() {
                    let held = ids_at(doc, &path, Some(&before));
                    ids.retain(|id| !held.contains(id));
                    found.push((path, ids));
                }
            }
        }
        found.retain(|(_, ids)| !ids.is_empty());
        let found = Arc::new(found);
        let mentions = &mut self.reviewed.mentions;
        mentions.brought.insert(*hash, found.clone());
        Ok(found)
    }

    fn lives(&mut self, document: &Document) -> Result<bool, Error> {
        match document {
            Document::Page(page) => self.page_lives(page),
            Document::Table(table) => Ok(self.table_name(table)?.is_some()),
            Document::App(app) => {
                let views = match self.app_views(app) {
                    Err(Error::NotFound) => Vec::new(),
                    views => views?,
                };
                for (_, page) in views {
                    if self.page_lives(&page)? {
                        return Ok(true);
                    }
                }
                Ok(false)
            }
            _ => Ok(true),
        }
    }

    pub(crate) fn uses_of(&mut self, ids: &HashSet<Id>) -> Result<Vec<Use>, Error> {
        let mut found = Vec::new();
        for mention in self.reviewed.mentions.naming(ids) {
            for (document, hash) in &mention.changes {
                let brought = match self.references_in(document, hash) {
                    Err(Error::NotFound) => continue,
                    brought => brought?,
                };
                for (path, new) in brought.iter() {
                    if new.is_disjoint(ids) || !self.lives(document)? {
                        continue;
                    }
                    let doc = self.doc(document)?;
                    if !is_gone(doc, path) && !ids_at(doc, path, None).is_disjoint(ids) {
                        found.push(Use {
                            mention: mention.clone(),
                            document: document.clone(),
                            place: place_of(path),
                        });
                    }
                }
            }
        }
        Ok(found)
    }
}
