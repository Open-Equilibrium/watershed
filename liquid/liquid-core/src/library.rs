use std::collections::{BTreeSet, HashMap, HashSet};

use serde::{Deserialize, Serialize};

use crate::app::OWNING_APP;
use crate::model::{self, APPS, PAGE, PAGES, PARENT, PLACES, TABLES};
use crate::store::Store;
use crate::workspace::{Workspace, Written};
use crate::{
    Applied, AreaId, BlockId, Changed, Document, Error, Mutation, PageId, Place, Request, sort_key,
};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum LibraryItem {
    Page(PageId),
    Table(BlockId),
}

impl LibraryItem {
    pub(crate) fn id(&self) -> &str {
        match self {
            Self::Page(page) => page.as_str(),
            Self::Table(table) => table.as_str(),
        }
    }
}

impl<S: Store> Workspace<S> {
    pub fn library(&mut self, area: &AreaId) -> Result<Vec<(LibraryItem, Option<PageId>)>, Error> {
        let doc = self.doc(&Document::Area(area.clone()))?;
        let pages = model::sorted(doc, PAGES);
        let mut parents: HashMap<_, _> = model::page_tree(&pages)
            .into_iter()
            .map(|p| (p.id, p.parent))
            .collect();
        let mut items: Vec<_> = pages
            .into_iter()
            .map(|entry| {
                let id = PageId::stored(&entry.id);
                let parent = parents.remove(&id).flatten();
                (LibraryItem::Page(id), parent, entry)
            })
            .collect();
        let mut places: HashMap<_, _> = model::sorted(doc, PLACES)
            .into_iter()
            .map(|e| (BlockId::stored(&e.id), e))
            .collect();
        let mut owned = Vec::new();
        for table in self.every_table()?.into_iter().filter(|t| t.area == *area) {
            let item = LibraryItem::Table(table.id.clone());
            if let Some(entry) = places.remove(&table.id) {
                let parent = self.live_home(area, entry.get(PARENT))?;
                items.push((item, parent, entry));
            } else {
                owned.push((item, self.app_home(&table.area, &table.id)?));
            }
        }
        items.sort_by(|a, b| sort_key::order(&a.2, &b.2));
        Ok(items
            .into_iter()
            .map(|(item, parent, _)| (item, parent))
            .chain(owned)
            .collect())
    }

    fn live_home(&mut self, area: &AreaId, parent: Option<&str>) -> Result<Option<PageId>, Error> {
        let Some(id) = parent else { return Ok(None) };
        let page = PageId::stored(id);
        let doc = self.doc(&Document::Area(area.clone()))?;
        if model::live(doc, PAGES, id).is_some()
            || self.live_row_page(&page)?.is_some() && self.area_of(&page)? == *area
        {
            return Ok(Some(page));
        }
        Ok(None)
    }

    pub(crate) fn table_parent(
        &mut self,
        table: &crate::TableEntry,
    ) -> Result<Option<PageId>, Error> {
        self.parent_in(&table.id, &table.area)
    }

    pub(crate) fn parent_in(
        &mut self,
        table: &BlockId,
        area: &AreaId,
    ) -> Result<Option<PageId>, Error> {
        let doc = self.doc(&Document::Area(area.clone()))?;
        let Some(entry) = model::live(doc, PLACES, table.as_str()) else {
            return self.app_home(area, table);
        };
        let parent = model::string(doc, &entry, PARENT);
        self.live_home(area, parent.as_deref())
    }

    fn app_home(&mut self, area: &AreaId, table: &BlockId) -> Result<Option<PageId>, Error> {
        let doc = self.doc(&Document::Workspace)?;
        let entry = model::live(doc, TABLES, table.as_str()).ok_or(Error::NotFound)?;
        let Some(app) = model::string(doc, &entry, OWNING_APP) else {
            return Ok(None);
        };
        let Some(entry) = model::live(doc, APPS, &app) else {
            return Ok(None);
        };
        let page = model::string(doc, &entry, PAGE);
        if let Some(home) = self.live_home(area, page.as_deref())? {
            return Ok(Some(home));
        }
        for (_, page) in self.app_views(&BlockId::stored(&app))? {
            if let Some(home) = self.live_home(area, Some(page.as_str()))? {
                return Ok(Some(home));
            }
        }
        Ok(None)
    }

    pub(crate) fn independent_table(&mut self, table: &BlockId) -> Result<AreaId, Error> {
        let area = self.live_table_area(table)?;
        if self.app_home(&area, table)?.is_some() {
            return Err(Error::NotAllowed);
        }
        Ok(area)
    }

    pub(crate) fn write_move_table(
        &mut self,
        table: &BlockId,
        parent: Option<&PageId>,
        place: Place<&LibraryItem>,
    ) -> Result<Written, Error> {
        let area = self.independent_table(table)?;
        let doc = self.doc(&Document::Area(area.clone()))?;
        model::live_parent(doc, parent)?;
        if self.template_above(parent)? != self.table_template(table)? {
            return Err(Error::NotAllowed);
        }
        let doc = self.doc(&Document::Area(area.clone()))?;
        let map = model::top(doc, PLACES)?;
        let id = table.as_str();
        match model::child(doc, &map, id) {
            Some(entry) if model::deleted(doc, &entry) => model::revive(doc, &entry)?,
            None => {
                model::insert_in(doc, &map, id, &[])?;
            }
            _ => {}
        }
        let parent = parent.map(PageId::as_str);
        model::move_under(doc, &map, id, parent, place.map(LibraryItem::id))?;
        let mut written = Written::pages(&area);
        written.changed.push(Changed::Tables);
        Ok(written)
    }

    pub(crate) fn under_pages(
        &mut self,
        area: &AreaId,
        pages: &HashSet<PageId>,
    ) -> Result<Vec<BlockId>, Error> {
        let doc = self.doc(&Document::Area(area.clone()))?;
        let mut under: Vec<_> = model::placements(doc, PLACES)
            .into_iter()
            .filter_map(|(id, parent, gone)| {
                (!gone && pages.contains(&PageId::stored(&parent?))).then(|| BlockId::stored(&id))
            })
            .collect();
        let templates = pages
            .iter()
            .any(|id| model::any_page(doc, id).is_some_and(|p| p.template));
        let doc = self.doc(&Document::Workspace)?;
        under.retain(|table| model::live(doc, TABLES, table.as_str()).is_some());
        if templates {
            for table in model::tables(doc) {
                if table.template.is_some_and(|id| pages.contains(&id))
                    && !under.contains(&table.id)
                {
                    under.push(table.id);
                }
            }
        }
        Ok(under)
    }

    pub(crate) fn delete_under(
        &mut self,
        area: &AreaId,
        pages: &[PageId],
        written: &mut Written,
    ) -> Result<(), Error> {
        if !pages.is_empty() {
            for table in self.under_pages(area, &pages.iter().cloned().collect())? {
                if self.table_name(&table)?.is_some() {
                    written.absorb(self.write_delete_table(&table)?);
                }
            }
        }
        Ok(())
    }

    pub fn apply_named(&mut self, request: Request, named: &[String]) -> Result<Applied, Error> {
        let changed = || Error::Refused("the value changed in the meantime".into());
        let check = |held: &[&str]| {
            if named == held {
                Ok(())
            } else {
                Err(changed())
            }
        };
        match &request.mutation {
            Mutation::RenamePage { page, .. } => {
                let (_, title) = self.any_page(page).ok_or(Error::NotFound)?;
                check(&[&title])?;
            }
            Mutation::RenameView { page, view, .. } => {
                let view = self.view(page, view)?.ok_or(Error::NotFound)?;
                check(&[&view.title])?;
            }
            Mutation::SetLine {
                page, block, line, ..
            } => {
                let kept = crate::calculation::line_setup(self.page_doc(page)?, block, line)?;
                check(&[&kept.label, &kept.formula, kept.style.word()])?;
            }
            Mutation::SetFieldFormula { block, field, .. } => {
                let database = self.database(block)?.ok_or(Error::NotFound)?;
                check(&[&database.field(field)?.formula])?;
            }
            Mutation::SetTab { target, tab, .. } => {
                let [field, _] = named else {
                    return Err(changed());
                };
                let setup = self.stored_tab_setup(target, tab)?;
                let held = setup.totals.iter().find(|t| t.field.as_str() == field);
                let formula = match held.map(|t| &t.total) {
                    Some(crate::Total::Formula(text)) => text.as_str(),
                    _ => "",
                };
                check(&[field, formula])?;
            }
            Mutation::SetFieldSeveral {
                block,
                field,
                several: false,
                ..
            }
            | Mutation::RemoveOption { block, field, .. }
            | Mutation::RenameField { block, field, .. }
            | Mutation::RemoveField { block, field } => {
                let narrowing = matches!(request.mutation, Mutation::SetFieldSeveral { .. });
                let confirmed = match named {
                    [mark] => *mark == self.field_mark(block, field, narrowing)?,
                    [id, name] if !narrowing => {
                        let database = self.database(block)?.ok_or(Error::NotFound)?;
                        let known = database.field(field)?;
                        if let Mutation::RemoveOption { option, .. } = &request.mutation {
                            option.as_str() == id
                                && known
                                    .options
                                    .iter()
                                    .any(|o| o.id == *option && o.name == *name)
                        } else {
                            field.as_str() == id && known.name == *name
                        }
                    }
                    _ => false,
                };
                if !confirmed {
                    return Err(Error::NoChange);
                }
            }
            Mutation::SetAutomationOn {
                automation,
                on: true,
            } => {
                let stored = self.automation(automation)?;
                if stored.setup.sets_to_work() && named != [crate::fingerprint(&stored)?] {
                    return Err(Error::NoChange);
                }
            }
            Mutation::ApplyAppDraft { page, block, .. }
            | Mutation::RestoreAppVersion { page, block, .. } => {
                let version = match &request.mutation {
                    Mutation::RestoreAppVersion { action, .. } => {
                        Some(action.as_ref().ok_or(Error::NotFound)?)
                    }
                    Mutation::ApplyAppDraft { draft, .. } => {
                        crate::app_draft::shown_draft(self.app_doc(block)?, draft, "apply")?;
                        None
                    }
                    _ => None,
                };
                let drops = self.app_drops(page, block, version)?;
                if !drops.lost.is_empty() && named != [drops.mark] {
                    return Err(Error::NoChange);
                }
            }
            _ => {}
        }
        let mut taken = Vec::new();
        if let Mutation::DeletePage { page } = &request.mutation {
            let area = self.area_of(page)?;
            taken.extend(self.branch(&area, page)?.iter().map(ToString::to_string));
        }
        let tables = self.tables_taken(&request.mutation)?;
        taken.extend(tables.iter().map(ToString::to_string));
        let named: HashSet<&String> = named.iter().collect();
        match taken.iter().all(|id| named.contains(id)) {
            true => self.apply(request),
            false => Err(Error::NoChange),
        }
    }

    pub fn tables_taken(&mut self, mutation: &Mutation) -> Result<BTreeSet<BlockId>, Error> {
        let mut pages = HashMap::<AreaId, HashSet<PageId>>::new();
        let mut removed = Vec::new();
        let mut add_rows = |block: &BlockId, rows: &[crate::RowId]| -> Result<(), Error> {
            if !rows.is_empty() {
                let set = pages.entry(self.live_table_area(block)?).or_default();
                for row in rows {
                    set.insert(crate::row_page::page_of(self.table_doc(block)?, block, row));
                }
            }
            Ok(())
        };
        match mutation {
            Mutation::DeletePage { page } => {
                let area = self.area_of(page)?;
                let branch = self.branch(&area, page)?;
                pages.insert(area, branch.into_iter().collect());
            }
            Mutation::DeleteTable { block } => {
                let area = self.live_table_area(block)?;
                pages.insert(area, self.table_index(block)?.1.pages(block).collect());
            }
            Mutation::RemoveRow { block, row } => add_rows(block, std::slice::from_ref(row))?,
            Mutation::RemoveRows { block, rows } => add_rows(block, rows)?,
            Mutation::ChangeTables { tables } | Mutation::ImportTables { tables, .. } => {
                for change in tables {
                    add_rows(&change.table, &change.removed)?;
                }
            }
            Mutation::RemoveView { page, view: first }
            | Mutation::RemoveViews { page, first, .. } => {
                let last = match mutation {
                    Mutation::RemoveViews { last, .. } => last,
                    _ => first,
                };
                removed = self.page(page)?.1.run(first, last).ok_or(Error::NotFound)?;
                removed.retain(|view| view.kind == crate::BlockKind::App);
            }
            _ => return Ok(BTreeSet::new()),
        }
        let mut taken = BTreeSet::new();
        if pages.is_empty() && removed.is_empty() {
            return Ok(taken);
        }
        let apps = self.apps()?;
        loop {
            let mut next = BTreeSet::new();
            for (area, set) in &pages {
                next.extend(self.under_pages(area, set)?);
            }
            let goes = |page: &PageId| pages.values().any(|set| set.contains(page));
            for app in &apps {
                let views = self.app_views(&app.id)?;
                if !views.is_empty()
                    && views
                        .iter()
                        .all(|(id, page)| goes(page) || removed.iter().any(|v| v.id == *id))
                {
                    next.extend(self.owned_tables(&app.id)?.into_iter().map(|(id, _)| id));
                }
            }
            let mut more = false;
            for id in next {
                if taken.insert(id.clone()) {
                    let area = self.live_table_area(&id)?;
                    let set = pages.entry(area).or_default();
                    let before = set.len();
                    set.extend(self.table_index(&id)?.1.pages(&id));
                    more |= set.len() != before;
                }
            }
            if !more {
                break;
            }
        }
        Ok(taken)
    }
}
