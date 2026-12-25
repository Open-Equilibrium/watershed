use std::collections::{BTreeMap, BTreeSet, HashSet};

use automerge::transaction::Transactable;
use automerge::{AutoCommit, Change, ChangeHash, PatchAction, Prop, ROOT, ReadDoc};

use crate::copies::Held;
use crate::database;
use crate::model::{self, BLOCKS, DELETED, SORT, VIEWS, WRITTEN};
use crate::order::Order;
use crate::page_begun::{Begun, Entry, Part, begin, is_begun};
use crate::role::Scope;
use crate::root_map::seed;
use crate::row_page::{CLOSED, has_content, holder};
use crate::section::{set_value, value_runs};
use crate::sort_key::as_placed;
use crate::store::Store;
use crate::template::Names;
use crate::template_read::Threads;
use crate::workspace::{Workspace, Written};
use crate::workspace_table::table_changed;
use crate::{
    BlockId, BlockKind, Changed, Document, Error, Mutation, PageId, Permission, RowId, Used, View,
};

const MAX_PAGES_STARTED_AGAIN: usize = 100;
const MAX_BLOCKS_STARTED_AGAIN: usize = 2_000;

const OTHER_TEMPLATE: &str = "The Table shows another Page template than when this was proposed. Deny it and start the Pages again yourself.";
const NO_LONGER_READ: &str = "This would write a Page template that its agent may not read. Deny it and start the Pages again yourself.";
const NOT_WRITTEN: &str =
    "Nobody has written on these Pages yet, so they already show the template.";
const SETTING: &str = "page-template";
const MOST_BLOCKS: usize = 200;
const OWN_TABLES: &str = "Every row would get its own copy of the Tables and Apps of this template. Keep one Table and show it on the template, filtered by \u{201c}this row\u{201d}.";
const WAY_OUT: &str =
    "Somebody who may read it can write on the Page first, or let this Role read the template.";
const TOO_MANY: &str = "A template with more than 200 Blocks cannot be shown on the Pages of rows.";

type Version = (PageId, Vec<ChangeHash>);

#[derive(Default)]
pub(crate) struct Follows {
    checked: Option<u64>,
    template: Option<Version>,
    pub(crate) shows: Option<PageId>,
    unstored: Vec<(Option<Entry>, Change)>,
    tied: bool,
    pub(crate) valued: BTreeMap<BlockId, Option<BTreeSet<Used>>>,
}

pub(crate) fn fixed_id(page: &PageId, part: &str) -> String {
    let digest = u128::from_be_bytes(seed(&format!("page-template/{page}/{part}")));
    format!("{digest:032x}")
}

fn id_in(page: &PageId, part: &str, again: Option<usize>) -> String {
    match again {
        Some(again) => fixed_id(page, &format!("{again}/{part}")),
        None => fixed_id(page, part),
    }
}

pub(crate) fn set(doc: &mut AutoCommit, table: &BlockId, template: &PageId) -> Result<(), Error> {
    let entry = database::entry(doc, table)?;
    doc.put(&entry, SETTING, template.as_str())?;
    Ok(())
}

pub(crate) fn setting(doc: &AutoCommit, table: &BlockId) -> Option<PageId> {
    let entry = database::entry(doc, table).ok()?;
    let id = model::string(doc, &entry, SETTING)?;
    (!id.is_empty()).then(|| PageId::stored(&id))
}

pub(crate) fn setting_at(
    doc: &AutoCommit,
    table: &BlockId,
    heads: &[ChangeHash],
) -> Option<PageId> {
    let entry = database::entry(doc, table).ok()?;
    let (value, _) = doc.get_at(&entry, SETTING, heads).ok()??;
    let id = value.as_str().filter(|id| !id.is_empty())?;
    Some(PageId::stored(id))
}

fn refused(sentence: &str) -> Error {
    Error::Refused(sentence.into())
}

fn copies_block(view: &View) -> bool {
    !matches!(view.kind, BlockKind::Database | BlockKind::App)
}

fn entries_of(view: &View, name: impl Fn(&str) -> String) -> Vec<Entry> {
    let mut entries = vec![(VIEWS, name(view.id.as_str()))];
    if copies_block(view) {
        entries.push((BLOCKS, name(view.block.as_str())));
    }
    entries
}

fn changed_between(
    doc: &mut AutoCommit,
    then: &[ChangeHash],
    now: &[ChangeHash],
) -> Option<BTreeSet<String>> {
    if !then
        .iter()
        .all(|hash| doc.get_change_by_hash(hash).is_some())
    {
        return None;
    }
    let mut changed = BTreeSet::new();
    for patch in doc.diff(then, now) {
        let key = match (patch.path.get(1), &patch.action) {
            (Some((_, Prop::Map(id))), _) => id.clone(),
            (None, PatchAction::PutMap { key, .. } | PatchAction::DeleteMap { key })
                if patch.path.len() == 1 =>
            {
                key.clone()
            }
            _ => return None,
        };
        changed.insert(key);
    }
    Some(changed)
}

fn valued_in(doc: &AutoCommit) -> BTreeSet<BlockId> {
    let views = Order::read(doc).window(0, usize::MAX).into_iter();
    let sections = views.filter(|view| view.kind == BlockKind::Section);
    sections
        .map(|view| view.block)
        .filter(|block| {
            let text = model::section_object(doc, block.as_str());
            text.is_some_and(|text| value_runs(doc, &text).is_ok_and(|runs| !runs.is_empty()))
        })
        .collect()
}

fn without_values(doc: &mut AutoCommit) -> Result<(), Error> {
    for block in valued_in(doc) {
        let text = model::section_object(doc, block.as_str()).ok_or(Error::NotFound)?;
        for run in value_runs(doc, &text)? {
            set_value(doc, &text, &run, "")?;
        }
    }
    Ok(())
}

impl Follows {
    pub(crate) fn take_unstored(&mut self) -> Vec<Change> {
        let unstored = std::mem::take(&mut self.unstored).into_iter();
        unstored.map(|(_, change)| change).collect()
    }

    pub(crate) fn holds_unstored(&self) -> bool {
        !self.unstored.is_empty()
    }

    pub(crate) fn stay_until(&mut self, now: u64) {
        self.checked = Some(now);
    }

    pub(crate) fn check_again(&mut self) {
        self.checked = None;
    }

    fn begun(&self) -> Begun {
        let mut begun = Begun::new();
        for (entry, change) in &self.unstored {
            if let Some(entry) = entry {
                begun.entry(entry.clone()).or_default().push(change.clone());
            }
        }
        begun
    }
}

fn hidden(table: &str) -> String {
    format!(
        "This Page shows the Page template of \u{201c}{table}\u{201d}, which this Role may not read."
    )
}

pub(crate) fn fits(mut blocks: Vec<usize>) -> Result<(), Error> {
    blocks.sort_unstable_by(|one, other| other.cmp(one));
    let mut sum = 0;
    let within = blocks.iter().take_while(|blocks| {
        sum += **blocks;
        sum <= MAX_BLOCKS_STARTED_AGAIN
    });
    let most = within.count().clamp(1, MAX_PAGES_STARTED_AGAIN);
    if blocks.len() <= most {
        return Ok(());
    }
    let why = match blocks.first() == blocks.last() {
        _ if most == MAX_PAGES_STARTED_AGAIN => String::new(),
        true => format!(": each has {} Blocks", blocks[0]),
        false => ": together they have more than 2,000 Blocks".to_owned(),
    };
    let pages = format!("At most {most} of these Pages at once{why}.");
    Err(Error::Refused(pages))
}

impl<S: Store> Workspace<S> {
    pub(crate) fn place_scope(&mut self, page: &PageId) -> Result<Scope, Error> {
        let row = self.row_of(page)?;
        Ok(row.map_or_else(
            || Scope::Page(page.clone()),
            |(table, _)| Scope::Table(table),
        ))
    }

    pub(crate) fn hidden_template(
        &mut self,
        permission: &Permission,
        page: &PageId,
    ) -> Result<Option<String>, Error> {
        if matches!(permission, Permission::Owner) || self.row_of(page)?.is_none() {
            return Ok(None);
        }
        self.page_doc(page)?;
        let loaded = &self.docs[&Document::Page(page.clone())];
        let Some(template) = loaded.follows.shows.clone() else {
            return Ok(None);
        };
        let place = self.place_scope(page)?;
        let template = Scope::Page(template);
        if !self.permission_allows(permission, &place)?.read
            || self.permission_allows(permission, &template)?.read
        {
            return Ok(None);
        }
        Ok(Some(hidden(&self.scope_name(&place)?)))
    }

    pub(crate) fn check_shown(
        &mut self,
        permission: &Permission,
        page: &PageId,
    ) -> Result<(), Error> {
        match self.hidden_template(permission, page)? {
            Some(told) => Err(refused(&format!("{told} {WAY_OUT}"))),
            None => Ok(()),
        }
    }

    pub(crate) fn told_of_template(
        &mut self,
        permission: &Permission,
        page: &PageId,
    ) -> Result<Option<String>, Error> {
        if let Some(told) = self.hidden_template(permission, page)? {
            return Ok(Some(told));
        }
        self.page_doc(page)?;
        let loaded = &self.docs[&Document::Page(page.clone())];
        let shows = loaded.follows.shows.clone();
        let title = shows.and_then(|template| self.any_page(&template));
        Ok(title.map(|(_, title)| {
            format!("From the Page template \u{201c}{title}\u{201d}, not written yet.")
        }))
    }

    pub(crate) fn follow(&mut self, page: &PageId) -> Result<(), Error> {
        let document = Document::Page(page.clone());
        let now = self.changes;
        let Some(loaded) = self.docs.get_mut(&document) else {
            return Ok(());
        };
        if loaded.follows.checked == Some(now) || loaded.doc.pending_ops() > 0 {
            return Ok(());
        }
        loaded.follows.checked = Some(now);
        if holder(&loaded.doc, page).is_none() {
            return Ok(());
        }
        if loaded.follows.unstored.is_empty() && loaded.chunks > 0 {
            let order = loaded.order.get_or_insert_with(|| Order::read(&loaded.doc));
            if is_begun(&loaded.doc) || has_content(&loaded.doc, order) {
                loaded.follows = Follows {
                    checked: Some(now),
                    ..Follows::default()
                };
                return Ok(());
            }
        }
        let followed = self.show_template(page, now);
        if followed.is_err() {
            self.docs.remove(&document);
        }
        followed
    }

    fn show_template(&mut self, page: &PageId, now: u64) -> Result<(), Error> {
        let document = Document::Page(page.clone());
        let template = self.template_on(page)?;
        let version = match &template {
            Some(template) => {
                let doc = self.page_doc(template)?;
                let heads = match doc.pending_ops() {
                    0 => doc.get_heads(),
                    _ => Vec::new(),
                };
                Some((template.clone(), heads))
            }
            None => None,
        };
        let Some(loaded) = self.docs.get_mut(&document) else {
            return Ok(());
        };
        let settled = version.as_ref().is_none_or(|(_, heads)| !heads.is_empty());
        if settled && loaded.follows.template == version {
            return Ok(());
        }
        let mut before = std::mem::take(&mut loaded.follows);
        let mut loaded = self.begun_doc(&document)?;
        loaded.follows = Follows {
            checked: Some(now),
            template: version,
            ..Follows::default()
        };
        if let Some(template) = template {
            let part = self.template_part(&template, page, &before, None)?;
            let mut base = self.unwritten_row_page(page)?.doc;
            let first = match loaded.chunks {
                0 => loaded.doc.get_changes(&[]),
                _ => Vec::new(),
            };
            loaded.follows.tied = part.tied;
            let stays = |block: &BlockId| part.kept.contains_key(&(BLOCKS, block.to_string()));
            before.valued.retain(|block, _| stays(block));
            #[cfg(debug_assertions)]
            let reused = !part.kept.is_empty();
            let mut changes = begin(&mut loaded.doc, &mut base, part)?;
            #[cfg(debug_assertions)]
            if reused {
                self.check_reused(&template, page, &changes)?;
            }
            if !changes.is_empty() {
                changes.splice(0..0, first.into_iter().map(|change| (None, change)));
            }
            loaded.follows.unstored = changes;
            let valued = valued_in(&loaded.doc).into_iter();
            loaded.follows.valued = valued
                .map(|block| (block.clone(), before.valued.remove(&block).flatten()))
                .collect();
            loaded.follows.shows = Some(template);
        }
        self.docs.insert(document, loaded);
        Ok(())
    }

    pub(crate) fn follow_anew(&mut self, page: &PageId) {
        if let Some(loaded) = self.docs.get_mut(&Document::Page(page.clone())) {
            loaded.follows.check_again();
        }
    }

    #[cfg(debug_assertions)]
    fn check_reused(
        &mut self,
        template: &PageId,
        page: &PageId,
        changes: &[(Option<Entry>, Change)],
    ) -> Result<(), Error> {
        let mut anew = self.begun_doc(&Document::Page(page.clone()))?.doc;
        let mut base = self.unwritten_row_page(page)?.doc;
        let part = self.template_part(template, page, &Follows::default(), None)?;
        let made = begin(&mut anew, &mut base, part)?;
        assert!(made == changes, "a Page shows what it would show anew");
        Ok(())
    }

    pub(crate) fn template_on(&mut self, page: &PageId) -> Result<Option<PageId>, Error> {
        let Some((table, row)) = self.row_of(page)? else {
            return Ok(None);
        };
        let Some(doc) = self.held(&Document::Table(table.clone()))? else {
            return Ok(None);
        };
        let entry = match database::row_exists(doc, &table, &row) {
            Ok(()) => database::any_row(doc, &table, &row),
            Err(_) => None,
        };
        let unwritten = entry.is_some_and(|entry| {
            crate::inverse::held(doc, &entry, WRITTEN, None) != Some(Held::Scalar(true.into()))
        });
        match setting(doc, &table).filter(|_| unwritten) {
            Some(template) if self.is_shown_template(&template)? => Ok(Some(template)),
            _ => Ok(None),
        }
    }

    pub(crate) fn shown_template(&mut self, page: &PageId) -> Result<Option<PageId>, Error> {
        if self.template_on(page)?.is_none() {
            return Ok(None);
        }
        self.page_doc(page)?;
        let loaded = self.docs.get(&Document::Page(page.clone()));
        Ok(loaded.and_then(|loaded| loaded.follows.shows.clone()))
    }

    fn is_shown_template(&mut self, template: &PageId) -> Result<bool, Error> {
        if !self.page_lives(template)? || self.template_of(template)?.as_ref() != Some(template) {
            return Ok(false);
        }
        let own = self.brought(template)?;
        Ok(own.tables.is_empty() && own.apps.is_empty())
    }

    pub(crate) fn table_shows(&mut self, table: &BlockId) -> Result<Option<PageId>, Error> {
        match setting(self.table_doc(table)?, table) {
            Some(template)
                if self.page_lives(&template)?
                    && self.template_of(&template)?.as_ref() == Some(&template) =>
            {
                Ok(Some(template))
            }
            _ => Ok(None),
        }
    }

    pub fn tables_showing(&mut self, template: &PageId) -> Result<Vec<BlockId>, Error> {
        let mut found = Vec::new();
        for entry in self.every_table()? {
            let table = Document::Table(entry.id.clone());
            let shows = self.visiting(table, |w| w.table_shows(&entry.id))?;
            if shows.as_ref() == Some(template) {
                found.push(entry.id);
            }
        }
        Ok(found)
    }

    pub fn outgrown(&mut self, template: &PageId) -> Result<bool, Error> {
        Ok(self.views(template, 0, MOST_BLOCKS + 1)?.len() > MOST_BLOCKS)
    }

    pub(crate) fn check_still_shown(
        &mut self,
        mutation: &Mutation,
        written: &Written,
    ) -> Result<(), Error> {
        let parts = [Changed::Tables, Changed::Apps];
        let Some(page) = mutation.page() else {
            return Ok(());
        };
        if !parts.iter().any(|part| written.changed.contains(part)) || !self.page_lives(page)? {
            return Ok(());
        }
        let Some(template) = self.template_of(page)? else {
            return Ok(());
        };
        let own = self.brought(&template)?;
        if own.tables.is_empty() && own.apps.is_empty()
            || self.tables_showing(&template)?.is_empty()
        {
            return Ok(());
        }
        Err(refused(OWN_TABLES))
    }

    pub(crate) fn only_shown(&mut self, page: &PageId) -> Result<bool, Error> {
        if self.row_of(page)?.is_none() {
            return Ok(false);
        }
        self.page_doc(page)?;
        let loaded = &self.docs[&Document::Page(page.clone())];
        Ok(loaded.doc.pending_ops() == 0 && loaded.follows.shows.is_some())
    }

    fn template_part(
        &mut self,
        template: &PageId,
        page: &PageId,
        before: &Follows,
        again: Option<usize>,
    ) -> Result<Part, Error> {
        let mut views = self.views(template, 0, usize::MAX)?;
        let mut names = Names::default();
        names.set(template.as_str(), page.as_str());
        for view in &views {
            names.set(view.id.as_str(), &id_in(page, view.id.as_str(), again));
            if copies_block(view) {
                names.set(
                    view.block.as_str(),
                    &id_in(page, view.block.as_str(), again),
                );
            }
        }
        let named = |view: &View| entries_of(view, |id| names.of(id));
        let entries = views.iter().flat_map(named).collect();
        let doc = self.page_doc(template)?;
        let same = before
            .template
            .as_ref()
            .filter(|(known, _)| known == template);
        let changed = match same {
            Some((_, then)) if !then.is_empty() && doc.pending_ops() == 0 => {
                let now = doc.get_heads();
                changed_between(doc, then, &now)
            }
            _ => None,
        };
        let mut sorts = Vec::new();
        for view in &views {
            let entry = model::live(doc, VIEWS, view.id.as_str()).ok_or(Error::NotFound)?;
            sorts.push(model::string(doc, &entry, SORT).unwrap_or_default());
        }
        let mut placed = BTreeMap::new();
        for (view, sort) in views.iter().zip(&sorts) {
            let at = as_placed(sort, view.id.as_str(), &sorts);
            if at != *sort {
                placed.insert(view.id.clone(), at);
            }
        }
        let tied = !placed.is_empty();
        let mut kept = Begun::new();
        if let Some(changed) = changed.filter(|_| !before.tied && !tied) {
            kept = before.begun();
            let is_kept = |view: &View| {
                ![view.id.as_str(), view.block.as_str()]
                    .iter()
                    .any(|id| changed.contains(*id))
                    && named(view).iter().all(|entry| kept.contains_key(entry))
            };
            views.retain(|view| !is_kept(view));
            for entry in views.iter().flat_map(named) {
                kept.remove(&entry);
            }
        }
        let mut doc = self.page_part(template, &views, Threads::LeftOut, &names, true)?;
        without_values(&mut doc)?;
        for (view, sort) in placed {
            let shown = names.of(view.as_str());
            let entry = model::live(&doc, VIEWS, &shown).ok_or(Error::NotFound)?;
            doc.put(&entry, SORT, sort)?;
        }
        Ok(Part {
            doc,
            entries,
            kept,
            tied,
            hidden: again.is_some(),
        })
    }

    pub(crate) fn shows_values(&mut self, page: &PageId, block: &BlockId) -> bool {
        let loaded = self.docs.get(&Document::Page(page.clone()));
        loaded.is_some_and(|loaded| {
            loaded.doc.pending_ops() == 0 && loaded.follows.valued.contains_key(block)
        })
    }

    pub(crate) fn begins(&self, page: &PageId) -> bool {
        let loaded = self.docs.get(&Document::Page(page.clone()));
        loaded.is_some_and(|loaded| {
            loaded.doc.pending_ops() > 0 && !loaded.follows.unstored.is_empty()
        })
    }

    pub(crate) fn begin_page(&mut self, page: &PageId) -> Result<Written, Error> {
        let follows = &self.docs[&Document::Page(page.clone())].follows;
        let valued = follows.valued.clone();
        let placed = follows
            .unstored
            .iter()
            .filter_map(|(entry, _)| match entry {
                Some((VIEWS, view)) => Some(view.clone()),
                _ => None,
            });
        let placed: BTreeSet<String> = placed.collect();
        let mut views = self.views(page, 0, usize::MAX)?;
        views.retain(|view| placed.contains(view.id.as_str()));
        let mut written = Written::default();
        self.show_placed(&[(page.clone(), views)], &mut written)?;
        written.changed.retain(|change| match change {
            Changed::Block(on, block) if on == page => valued.contains_key(block),
            _ => true,
        });
        Ok(written)
    }

    pub(crate) fn begun_blocks(&mut self, page: &PageId) -> Result<Vec<BlockId>, Error> {
        if !self.begins(page) {
            return Ok(Vec::new());
        }
        let views = self.views(page, 0, usize::MAX)?.into_iter();
        Ok(views.filter(copies_block).map(|view| view.block).collect())
    }

    pub(crate) fn check_begun(
        &mut self,
        permission: &Permission,
        touched: &[Document],
    ) -> Result<(), Error> {
        for document in touched {
            if let Document::Page(page) = document
                && self.begins(page)
            {
                self.check_shown(permission, page)?;
            }
        }
        Ok(())
    }

    pub(crate) fn check_moved(
        &mut self,
        permission: &Permission,
        mutation: &Mutation,
        to: &BlockId,
    ) -> Result<(), Error> {
        let Some(template) = self.table_shows(to)? else {
            return Ok(());
        };
        if self
            .permission_allows(permission, &Scope::Page(template))?
            .read
        {
            return Ok(());
        }
        let tried = self.write(mutation, false);
        let tried = tried.and_then(|written| self.check_begun(permission, &written.touched));
        self.rollback();
        tried
    }

    pub(crate) fn hold_as_stored(&mut self, page: &PageId) -> Result<(), Error> {
        self.page_doc(page)?;
        let document = Document::Page(page.clone());
        let follows = &self.docs[&document].follows;
        if follows.unstored.is_empty() {
            return Ok(());
        }
        let checked = follows.checked;
        let mut stored = self.begun_doc(&document)?;
        stored.follows.checked = checked;
        self.docs.insert(document, stored);
        Ok(())
    }

    pub(crate) fn hold_all_as_stored(&mut self, documents: &[Document]) -> Result<(), Error> {
        for document in documents {
            if let Document::Page(page) = document {
                self.hold_as_stored(page)?;
            }
        }
        Ok(())
    }

    pub(crate) fn holds_own(&mut self, page: &PageId) -> Result<bool, Error> {
        let doc = self.page_doc(page)?;
        if is_begun(doc) {
            let stored = self.docs[&Document::Page(page.clone())]
                .follows
                .unstored
                .is_empty();
            return Ok(stored || self.begins(page));
        }
        self.holds_content(page)
    }

    pub(crate) fn note_reader(&mut self, page: &PageId, key: String, on: bool) {
        self.noted.push((page.clone(), key, on));
    }

    pub(crate) fn write_noted(&mut self) -> Result<Vec<Document>, Error> {
        let mut touched = Vec::new();
        for (page, key, on) in std::mem::take(&mut self.noted) {
            if !self.begins(&page) {
                self.hold_as_stored(&page)?;
            }
            let doc = self.page_doc(&page)?;
            match on {
                true => doc.put(ROOT, key, "")?,
                false => doc.delete(ROOT, key)?,
            }
            touched.push(Document::Page(page));
        }
        Ok(touched)
    }

    pub(crate) fn check_still_read(
        &mut self,
        proposer: &Permission,
        table: &BlockId,
        named: Option<&PageId>,
    ) -> Result<(), Error> {
        let shown = self.table_shows(table)?;
        let Some(template) = shown.filter(|shown| named.is_none_or(|named| named == shown)) else {
            return Ok(());
        };
        match self
            .permission_allows(proposer, &Scope::Page(template))?
            .read
        {
            true => Ok(()),
            false => Err(refused(NO_LONGER_READ)),
        }
    }

    pub(crate) fn write_start_pages_again(
        &mut self,
        table: &BlockId,
        rows: &[RowId],
        named: Option<&PageId>,
    ) -> Result<Written, Error> {
        let shown = self.table_shows(table)?;
        let Some(template) = shown else {
            return Err(refused("This Table has no Page template."));
        };
        if named.is_some_and(|named| *named != template) {
            return Err(refused(OTHER_TEMPLATE));
        }
        if !self.is_shown_template(&template)? {
            return Err(refused(OWN_TABLES));
        }
        let new = self.view_count(&template)?;
        let (mut again, mut blocks) = (Vec::new(), Vec::new());
        let mut seen = BTreeSet::new();
        for row in rows.iter().filter(|row| seen.insert(*row)) {
            if again.len() > MAX_PAGES_STARTED_AGAIN {
                break;
            }
            let page = self.row_page(table, row)?;
            if self.is_closed(&page)? {
                return Err(refused(CLOSED));
            }
            if self.is_stored(&Document::Page(page.clone()))? && self.holds_own(&page)? {
                blocks.push(self.view_count(&page)?.max(new));
                again.push(page);
            }
        }
        fits(blocks)?;
        let mut written = Written::default();
        let mut placed: Vec<(PageId, Vec<View>)> = Vec::new();
        for page in again {
            let hidden = self.bring_again(&page, &template)?;
            let views = self.views(&page, 0, usize::MAX)?;
            if let (Some(first), Some(last)) = (views.first(), views.last()) {
                written.absorb(self.write_remove_views(&page, &first.id, &last.id)?);
            }
            written.absorb(Written::views(&page));
            let loaded = self.docs.get_mut(&Document::Page(page.clone()));
            let loaded = loaded.ok_or(Error::NotFound)?;
            for (map, id) in hidden {
                let entries = model::child(&loaded.doc, &ROOT, map).ok_or(Error::NotFound)?;
                let entry = model::child(&loaded.doc, &entries, &id).ok_or(Error::NotFound)?;
                loaded.doc.put(&entry, DELETED, false)?;
            }
            loaded.order = None;
            let views = self.views(&page, 0, usize::MAX)?;
            placed.push((page, views));
        }
        self.show_placed(&placed, &mut written)?;
        match written.touched.is_empty() {
            true => Err(refused(NOT_WRITTEN)),
            false => Ok(written),
        }
    }

    fn bring_again(&mut self, page: &PageId, template: &PageId) -> Result<BTreeSet<Entry>, Error> {
        let views = self.views(template, 0, usize::MAX)?;
        let doc = self.page_doc(page)?;
        debug_assert_eq!(doc.pending_ops(), 0, "fixed changes come before the Action");
        let known: HashSet<String> = model::children(doc, VIEWS)
            .into_iter()
            .map(|(id, _)| id)
            .collect();
        let taken = |again: usize| {
            let mut ids = views
                .iter()
                .map(|view| id_in(page, view.id.as_str(), Some(again)));
            ids.any(|id| known.contains(&id))
        };
        let again = (1..).find(|again| !taken(*again)).ok_or(Error::TooMany)?;
        let part = self.template_part(template, page, &Follows::default(), Some(again))?;
        let entries = part.entries.clone();
        let mut base = self.unwritten_row_page(page)?.doc;
        let loaded = self.docs.get_mut(&Document::Page(page.clone()));
        let loaded = loaded.ok_or(Error::NotFound)?;
        let changes = begin(&mut loaded.doc, &mut base, part)?;
        let changes = changes.into_iter().map(|(_, change)| change);
        loaded.brought.extend(changes);
        Ok(entries)
    }

    pub(crate) fn write_page_template(
        &mut self,
        table: &BlockId,
        template: Option<&PageId>,
    ) -> Result<Written, Error> {
        if let Some(template) = template {
            if self.template_of(template)?.as_ref() != Some(template) {
                return Err(refused(
                    "Only a template can be shown on the Pages of rows.",
                ));
            }
            let area = self.area_of(template)?;
            let above = model::page(self.doc(&Document::Area(area))?, template.as_str());
            let above = above.and_then(|entry| entry.parent);
            if let Some(outer) = self.template_above(above.as_ref())? {
                let own = self.table_template(table)?;
                if !self.encloses(&outer, own.as_ref())? {
                    return Err(Error::NotAllowed);
                }
            }
            if !self.is_shown_template(template)? {
                return Err(refused(OWN_TABLES));
            }
            if self.outgrown(template)? {
                return Err(refused(TOO_MANY));
            }
        }
        let doc = self.table_doc(table)?;
        if setting(doc, table).as_ref() == template {
            return Err(Error::NoChange);
        }
        match template {
            Some(template) => set(doc, table, template)?,
            None => doc.delete(database::entry(doc, table)?, SETTING)?,
        }
        let mut written = table_changed(table, None);
        written.changed.push(Changed::Templates);
        Ok(written)
    }
}
