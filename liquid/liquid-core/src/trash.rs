use std::collections::{HashMap, HashSet};

use automerge::{AutoCommit, ChangeHash, ObjId, ROOT, ReadDoc, Value};

use crate::history::Header;
use crate::model::{
    self, APPS, DELETED, ICON, NAME, PAGE, PAGES, PARENT, PLACES, PURGED, TABLES, TITLE,
};
use crate::source::SOURCES;
use crate::{
    ActionId, Actor, Applied, Area, BlockId, Document, Error, Mutation, Operation, PageId, Purge,
    SourceId, Store, ViewId, Workspace,
};

pub struct Trashed {
    pub action: ActionId,
    pub(crate) reverts: Vec<ActionId>,
    pub(crate) by_version: bool,
    pub original: ActionId,
    pub actor: Actor,
    pub at: i64,
    pub review: bool,
    pub area: Area,
    pub path: Vec<String>,
    pub fallback: bool,
    pub item: TrashItem,
    pub below: Vec<TrashItem>,
}

impl Trashed {
    pub fn restore_blocker(&self) -> Option<&'static str> {
        if self.item.unreadable || self.below.iter().any(|item| item.unreadable) {
            Some("This deletion includes unreadable data and cannot be restored.")
        } else if matches!(self.item.target, Purge::App(_))
            && self.fallback
            && self.item.parent.is_some()
        {
            Some("Restore the Page that held this App first.")
        } else {
            None
        }
    }
}

pub struct TrashItem {
    pub target: Purge,
    pub name: String,
    pub icon: String,
    pub parent: Option<PageId>,
    pub template: bool,
    pub unreadable: bool,
}

impl Purge {
    pub(crate) fn document(&self) -> Document {
        match self {
            Self::Page(id) => Document::Page(id.clone()),
            Self::Table(id) => Document::Table(id.clone()),
            Self::Source(id) => Document::Source(id.clone()),
            Self::App(id) => Document::App(id.clone()),
        }
    }
}

fn deletion(doc: &AutoCommit, obj: &ObjId) -> Option<(ActionId, Actor, i64)> {
    if model::string(doc, obj, PURGED).is_some() || model::is_undone(doc, obj) {
        return None;
    }
    deleted_by(doc, doc.get(obj, DELETED).ok()??)
}

fn deleted_by(doc: &AutoCommit, (value, by): (Value, ObjId)) -> Option<(ActionId, Actor, i64)> {
    if !value.as_bool()? {
        return None;
    }
    let change = doc.get_change_by_hash(&doc.hash_for_opid(&by)?)?;
    let header = serde_json::from_str::<Header>(change.message()?).ok()?;
    Some((
        header.action,
        header.actor,
        change.timestamp().saturating_mul(1000),
    ))
}

impl<S: Store> Workspace<S> {
    pub(crate) fn deletion_groups(
        &mut self,
        purging: Option<&Purge>,
    ) -> Result<Vec<Trashed>, Error> {
        let mut groups = HashMap::<ActionId, Vec<(Area, TrashItem)>>::new();
        let mut stamps = HashMap::new();
        let areas = self.areas()?;
        for area in &areas {
            let at = Document::Area(area.id.clone());
            match self.doc(&at) {
                Err(Error::Document(_) | Error::NotFound) => continue,
                Err(error @ Error::Storage(_)) => {
                    if let Some(Purge::Page(page)) = purging
                        && let Some((table, _)) = self.row_of(page)?
                        && self.table_area(&table)?.is_some_and(|home| home != area.id)
                    {
                        continue;
                    }
                    return Err(error);
                }
                result => {
                    result?;
                }
            }
            for map in [PAGES, PLACES, SOURCES] {
                for (id, obj) in model::children(self.doc(&at)?, map) {
                    let doc = self.doc(&at)?;
                    let Some((action, actor, at_ms)) = deletion(doc, &obj) else {
                        continue;
                    };

                    let parent = model::string(doc, &obj, PARENT).map(|id| PageId::stored(&id));
                    let mut item = TrashItem {
                        target: Purge::Page(PageId::stored(&id)),
                        name: String::new(),
                        icon: String::new(),
                        parent,
                        template: false,
                        unreadable: false,
                    };
                    match map {
                        PAGES => {
                            item.name = model::string(doc, &obj, TITLE).unwrap_or_default();
                            item.icon = model::string(doc, &obj, ICON).unwrap_or_default();
                            item.template = model::string(doc, &obj, model::TEMPLATE).as_deref()
                                == Some("true");
                        }
                        PLACES => {
                            let doc = self.doc(&Document::Workspace)?;
                            let Some(entry) = model::child(doc, &ROOT, TABLES)
                                .and_then(|top| model::child(doc, &top, &id))
                            else {
                                continue;
                            };
                            if deletion(doc, &entry).map(|d| d.0).as_ref() != Some(&action) {
                                continue;
                            }
                            item.name = model::string(doc, &entry, NAME).unwrap_or_default();
                            item.icon = model::string(doc, &entry, ICON).unwrap_or_default();
                            item.target = Purge::Table(BlockId::stored(&id));
                        }
                        _ => {
                            item.target = Purge::Source(SourceId::stored(&id));
                        }
                    }
                    stamps.insert(action.clone(), (actor, at_ms));
                    groups.entry(action).or_default().push((area.clone(), item));
                }
            }
        }
        for (id, obj) in model::children(self.doc(&Document::Workspace)?, APPS) {
            let doc = self.doc(&Document::Workspace)?;
            let Some((action, actor, at_ms)) = deletion(doc, &obj) else {
                continue;
            };
            let app = BlockId::stored(&id);
            let item = TrashItem {
                target: Purge::App(app),
                name: model::string(doc, &obj, NAME).unwrap_or_default(),
                icon: String::new(),
                parent: model::string(doc, &obj, PAGE).map(|id| PageId::stored(&id)),
                template: false,
                unreadable: false,
            };
            let home = item
                .parent
                .as_ref()
                .and_then(|page| self.area_with(page).ok().flatten());
            let area = areas.iter().find(|area| Some(&area.id) == home.as_ref());
            if let Some(area) = area.or_else(|| areas.first()) {
                let area = area.clone();
                stamps.insert(action.clone(), (actor, at_ms));
                groups.entry(action).or_default().push((area, item));
            }
        }
        let mut found = Vec::new();
        let mut joined = Vec::new();
        let ids = groups.keys().cloned().collect::<Vec<_>>();
        let actions = self.store.actions(&ids)?;
        let mut ordered: Vec<_> = actions
            .into_iter()
            .filter_map(|a| {
                let items = groups.remove(&a.id)?;
                Some((a.id.clone(), items, Some(a)))
            })
            .collect();
        ordered.extend(groups.into_iter().map(|(id, items)| (id, items, None)));
        for (action, mut items, current) in ordered {
            let missing = current.is_none();
            let (mut actor, mut at) = stamps.remove(&action).ok_or(Error::NotFound)?;
            if let Some(current) = &current {
                at = current.at;
            }
            let mut pending_actions: Vec<_> = current.into_iter().collect();
            let mut reverts = Vec::new();
            let mut seen = HashSet::new();
            let mut elsewhere = None;
            let mut purged = false;
            let root = loop {
                let Some(original) = pending_actions.pop() else {
                    break None;
                };
                if !seen.insert(original.id.clone()) {
                    continue;
                }
                let root = match &original.operation {
                    Operation::Revert {
                        reverted,
                        purged: false,
                        ..
                    } => {
                        reverts.push(original.id);
                        pending_actions.extend(self.store.actions(reverted)?);
                        continue;
                    }
                    Operation::Mutation(Mutation::DeletePage { page }) => Purge::Page(page.clone()),
                    Operation::Mutation(Mutation::DeleteTable { block }) => {
                        Purge::Table(block.clone())
                    }
                    Operation::Mutation(Mutation::RemoveSource { source }) => {
                        Purge::Source(source.clone())
                    }
                    Operation::Restore { .. }
                    | Operation::Mutation(Mutation::AddAppView { .. }) => {
                        let on = |(on, _): &&(Document, _)| *on == Document::Workspace;
                        let app = items.iter().find_map(|(_, item)| match &item.target {
                            Purge::App(app) => Some(app.clone()),
                            _ => None,
                        });
                        let (Some(app), Some((_, hash))) = (app, original.changes.iter().find(on))
                        else {
                            continue;
                        };
                        let doc = self.doc(&Document::Workspace)?;
                        let top = model::top(doc, APPS)?;
                        let entry = model::child(doc, &top, app.as_str()).ok_or(Error::NotFound)?;
                        let before = doc
                            .get_change_by_hash(hash)
                            .map(|made| made.deps().to_vec());
                        let by = |at: &[ChangeHash]| {
                            deleted_by(doc, doc.get_at(&entry, DELETED, at).ok()??).map(|by| by.0)
                        };
                        if by(&[*hash]).as_ref() != Some(&original.id) {
                            let earlier: Vec<_> =
                                before.and_then(|at| by(&at)).into_iter().collect();
                            pending_actions.extend(self.store.actions(&earlier)?);
                            reverts.push(original.id);
                            continue;
                        }
                        Purge::App(app)
                    }
                    Operation::Mutation(
                        Mutation::RemoveView { .. } | Mutation::RemoveViews { .. },
                    ) => {
                        let Some((_, app)) = items
                            .iter()
                            .find(|(_, item)| matches!(item.target, Purge::App(_)))
                        else {
                            continue;
                        };
                        app.target.clone()
                    }
                    Operation::Purged { .. } => {
                        purged = true;
                        continue;
                    }
                    _ => continue,
                };
                if let Some(index) = items.iter().position(|(_, item)| item.target == root) {
                    break Some((original, index));
                }
                elsewhere = Some(root);
            };
            elsewhere = elsewhere.filter(|_| root.is_none());
            let mut by_version = false;
            let (original, index) = match root {
                Some((original, index)) => {
                    actor = original.actor;
                    by_version = matches!(original.operation, Operation::Restore { .. });
                    (original.id, index)
                }
                None if missing || purged || elsewhere.is_some() => {
                    let is_app = |(_, item): &(_, TrashItem)| matches!(item.target, Purge::App(_));
                    let index = items.iter().position(is_app).unwrap_or(0);
                    (action.clone(), index)
                }
                None => continue,
            };
            let (area, mut item) = items.remove(index);
            item.unreadable |= missing;
            joined.extend(elsewhere.map(|root| (root, action.clone())));
            found.push(Trashed {
                action,
                reverts,
                by_version,
                review: false,
                original,
                actor,
                at,
                area,
                path: Vec::new(),
                fallback: false,
                item,
                below: items.into_iter().map(|(_, item)| item).collect(),
            });
        }
        for (root, action) in joined {
            let Some(index) = found.iter().position(|entry| entry.action == action) else {
                continue;
            };
            let part = found.remove(index);
            match found.iter_mut().find(|entry| entry.item.target == root) {
                Some(entry) => entry
                    .below
                    .extend(std::iter::once(part.item).chain(part.below)),
                None => found.push(part),
            }
        }
        found.sort_by_key(|entry| std::cmp::Reverse(entry.at));
        Ok(found)
    }

    pub(crate) fn views_taken(
        &mut self,
        page: &PageId,
        app: &BlockId,
        by: &ActionId,
    ) -> Result<Vec<(ViewId, ObjId)>, Error> {
        let doc = self.doc(&Document::Page(page.clone()))?;
        let mut views = model::children(doc, model::VIEWS);
        views.retain(|(_, view)| {
            model::string(doc, view, model::APP).as_deref() == Some(app.as_str())
                && (doc.get(view, DELETED).ok().flatten())
                    .and_then(|made| deleted_by(doc, made))
                    .is_some_and(|(action, ..)| action == *by)
        });
        let views = views.into_iter();
        Ok(views
            .map(|(id, view)| (ViewId::stored(&id), view))
            .collect())
    }

    pub fn trash(&mut self) -> Result<Vec<Trashed>, Error> {
        let mut entries = self.deletion_groups(None)?;
        let pending: HashSet<_> = self.store.review_ids()?.into_iter().collect();
        for entry in &mut entries {
            entry.review = pending.contains(&entry.original);
            self.describe_deletion(entry)?;
        }
        Ok(entries)
    }

    fn unreadable(&mut self, at: Document) -> Result<bool, Error> {
        match self.visiting(at.clone(), |w| w.doc(&at).map(|_| ())) {
            Err(Error::Document(_) | Error::NotFound) => Ok(true),
            result => result.map(|_| false),
        }
    }

    fn describe_deletion(&mut self, entry: &mut Trashed) -> Result<(), Error> {
        for item in std::iter::once(&mut entry.item).chain(&mut entry.below) {
            match &item.target {
                Purge::Source(source) => {
                    item.name = self.any_source_name(source).unwrap_or_else(|| {
                        item.unreadable = true;
                        "Unreadable Source".into()
                    });
                }
                Purge::App(app) => {
                    for table in self.app_tables(app)? {
                        item.unreadable |= self.unreadable(Document::Table(table))?;
                    }
                    match self.app_area(app) {
                        Ok(id) => {
                            if let Some(area) = self.areas()?.into_iter().find(|a| a.id == id) {
                                entry.area = area;
                            } else {
                                item.unreadable = true;
                            }
                        }
                        Err(Error::Document(_) | Error::NotFound) => {
                            item.unreadable = true;
                            if item.name.is_empty() {
                                item.name = "Unreadable App".into();
                            }
                        }
                        Err(error) => return Err(error),
                    }
                }
                _ => {
                    item.unreadable |= self.unreadable(item.target.document())?;
                }
            }
        }
        let mut parent = entry.item.parent.clone();
        let mut seen = HashSet::new();
        while let Some(page) = parent {
            if !seen.insert(page.clone()) {
                break;
            }
            let doc = match self.doc(&Document::Area(entry.area.id.clone())) {
                Err(Error::Document(_) | Error::NotFound) => {
                    entry.item.unreadable = true;
                    break;
                }
                result => result?,
            };
            if let Some(p) = model::page(doc, page.as_str()) {
                entry.path.push(p.title);
                parent = p.parent;
                continue;
            }
            let library = model::any_page(doc, &page).is_some();
            let purged = model::is_purged(doc, PAGES, page.as_str());
            if !library && self.live_row_page(&page).ok().flatten().is_some() {
                entry.path.push(
                    self.row_page_title(&page)
                        .ok()
                        .flatten()
                        .unwrap_or_default(),
                );
                break;
            }
            entry.fallback = entry.path.is_empty();
            if entry.fallback && (purged || !library && !self.is_stored(&Document::Page(page))?) {
                entry.item.parent = None;
            }
            break;
        }
        entry.path.reverse();
        if entry.by_version
            && !entry.fallback
            && let (Purge::App(app), Some(page)) = (&entry.item.target, &entry.item.parent)
            && self.views_taken(page, app, &entry.action)?.is_empty()
        {
            (entry.path, entry.fallback, entry.item.parent) = (Vec::new(), true, None);
        }
        Ok(())
    }

    pub fn restore_trash(&mut self, actor: &Actor, action: &ActionId) -> Result<Applied, Error> {
        self.permit(actor)?;
        let mut entry = self
            .deletion_groups(None)?
            .into_iter()
            .find(|e| &e.action == action)
            .ok_or(Error::NotFound)?;
        self.describe_deletion(&mut entry)?;
        if let Some(reason) = entry.restore_blocker() {
            return Err(Error::Refused(reason.into()));
        }
        self.restore_deletion(actor, entry)
    }

    pub fn purge_trash(&mut self, actor: &Actor, action: &ActionId) -> Result<Applied, Error> {
        self.permit(actor)?;
        let groups = self.deletion_groups(None)?;
        let entry = groups
            .iter()
            .find(|e| &e.action == action)
            .ok_or(Error::NotFound)?;
        self.purge_group(actor, &entry.item.target, Some(entry), &groups)
    }
}

impl<S: Store> Workspace<S> {
    pub(crate) fn require_trashed_table(&mut self, table: &BlockId) -> Result<(), Error> {
        let doc = self.doc(&Document::Workspace)?;
        let entry = model::child(doc, &ROOT, TABLES)
            .and_then(|top| model::child(doc, &top, table.as_str()))
            .ok_or(Error::NotFound)?;
        deletion(doc, &entry).ok_or(Error::NotFound)?;
        Ok(())
    }

    pub fn trash_table(
        &mut self,
        table: &BlockId,
        start: usize,
    ) -> Result<Vec<Vec<String>>, Error> {
        self.require_trashed_table(table)?;
        let schema = self.table_setup(table)?.ok_or(Error::NotFound)?;
        let names = schema
            .fields
            .iter()
            .flat_map(|f| &f.options)
            .map(|option| (option.id.to_string(), option.name.clone()))
            .collect();
        let mut rows = vec![
            schema
                .fields
                .iter()
                .map(|field| field.name.clone())
                .collect(),
        ];
        let (_, index) = self.database_index(table)?;
        for (_, cells) in index.entries().skip(start).take(100) {
            rows.push(
                schema
                    .fields
                    .iter()
                    .map(|field| {
                        cells
                            .get(field.id.as_str())
                            .map(|cell| crate::database::display(cell, &names))
                            .unwrap_or_default()
                    })
                    .collect(),
            );
        }
        Ok(rows)
    }
}
