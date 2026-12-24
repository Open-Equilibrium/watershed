use std::collections::{BTreeMap, BTreeSet};

use automerge::{AutoCommit, ObjId, ROOT, ReadDoc};

use crate::app::{put_connections, read_connections};
use crate::app_draft::{DRAFTS, connect};
use crate::connection::{self, Connection};
use crate::joined::Joined;
use crate::model::{self, APP, BLOCKS, TABLE, VIEWS};
use crate::store::Store;
use crate::template::{Names, Staying};
use crate::template_read::{Threads, VIEW, taken};
use crate::workspace::{Workspace, Written};
use crate::workspace_table::table_changed;
use crate::{BlockId, BlockKind, Changed, Document, Error, PageId, View, database, joined, patch};

fn drafts(doc: &AutoCommit) -> Vec<ObjId> {
    let drafts = model::child(doc, &ROOT, DRAFTS);
    let drafts = drafts.iter().flat_map(|drafts| doc.map_range(drafts, ..));
    drafts.map(|item| item.id()).collect()
}

impl<S: Store> Workspace<S> {
    pub(crate) fn apps_without_view(
        &mut self,
        staying: &Staying,
    ) -> Result<BTreeSet<BlockId>, Error> {
        let mut away = BTreeSet::new();
        for page in &staying.pages {
            for view in self.views(page, 0, usize::MAX)? {
                if view.kind == BlockKind::App && staying.names.renames(view.block.as_str()) {
                    away.insert(view.block);
                }
            }
        }
        let mut gone = BTreeSet::new();
        for app in away {
            let views = self.app_views(&app)?;
            if views.iter().all(|(_, page)| staying.pages.contains(page)) {
                gone.insert(app);
            }
        }
        Ok(gone)
    }

    pub(crate) fn rename_staying(&mut self, staying: &Staying) -> Result<Written, Error> {
        let names = &staying.names;
        let mut written = Written::default();
        let mut left = Vec::new();
        for page in &staying.pages {
            written.absorb(self.rename_on_page(page, names, &mut left)?);
        }
        for table in &staying.tables {
            written.absorb(self.rename_in_table(table, names)?);
        }
        for (table, template) in &staying.shows {
            crate::page_template::set(self.table_doc(table)?, table, template)?;
            written.absorb(table_changed(table, None));
        }
        for app in &staying.apps {
            written.absorb(self.rename_in_app(app, names)?);
        }
        written.absorb(self.rename_automations(&staying.automations)?);
        let mut last = BTreeSet::new();
        for (page, app) in left {
            match self.leave_app(&page, &app)? {
                Some(registry) => written.absorb(registry),
                None => drop(last.insert(app)),
            }
        }
        for app in last {
            written.absorb(self.delete_app_tables(&app)?);
        }
        Ok(written)
    }

    fn turn_connections(
        &mut self,
        mut before: Vec<Connection>,
        mut after: Vec<Connection>,
        written: &mut Written,
    ) -> Result<(), Error> {
        let kept = |known: &Connection, others: &[Connection]| others.contains(known);
        let left = before
            .extract_if(.., |known| !kept(known, &after))
            .collect();
        after.retain(|known| !kept(known, &before));
        let turned = [
            connection::disconnect(self, left)?,
            connection::connect(self, after)?,
        ];
        for (touched, changed) in turned {
            written.touched.extend(touched);
            written.changed.extend(changed);
        }
        Ok(())
    }

    fn joined_renamed(
        &mut self,
        page: &PageId,
        view: &View,
        names: &Names,
    ) -> Result<Option<Joined>, Error> {
        let Some(joined) = &view.joined else {
            return Ok(None);
        };
        let mut whole = Joined::clone(joined);
        let turns = |table: &BlockId| names.renames(table.as_str());
        if joined.tables.iter().any(turns)
            && let Some(held) = self.whole_joined(page, view)?
        {
            let turns = |key: &str| key.split_once('/').is_some_and(|(id, _)| names.renames(id));
            let fields = held.fields.into_iter().filter(|(key, _)| turns(key));
            whole.fields.extend(fields);
            let options = held.options.into_iter().filter(|(key, _)| turns(key));
            whole.options.extend(options);
        }
        let renamed = whole.renamed(names)?;
        Ok((renamed != **joined).then_some(renamed))
    }

    fn rename_on_page(
        &mut self,
        page: &PageId,
        names: &Names,
        left: &mut Vec<(PageId, BlockId)>,
    ) -> Result<Written, Error> {
        let views = self.views(page, 0, usize::MAX)?;
        let mut turned = Vec::new();
        for view in &views {
            turned.push(self.joined_renamed(page, view, names)?);
        }
        let doc = self.page_doc(page)?;
        let before = connection::of_page(doc, page);
        let mut changed = Vec::new();
        for (view, turned) in views.iter().zip(turned) {
            let entry = model::live(doc, VIEWS, view.id.as_str()).ok_or(Error::NotFound)?;
            let mut shown = patch::rename(doc, &entry, Some(VIEW), names)?;
            shown |= patch::rename(doc, &entry, Some(&[TABLE, APP]), names)?;
            if let Some(turned) = turned {
                joined::write(doc, &entry, view.joined.as_deref(), &turned)?;
                shown = true;
            }
            if shown {
                changed.push(Changed::Views(page.clone()));
            }
            match view.kind {
                BlockKind::App if names.renames(view.block.as_str()) => {
                    left.push((page.clone(), view.block.clone()));
                    continue;
                }
                BlockKind::Database | BlockKind::App => continue,
                _ => {}
            }
            let block = model::live(doc, BLOCKS, view.block.as_str()).ok_or(Error::NotFound)?;
            let keys = taken(&view.kind, Threads::LeftOut);
            if patch::rename(doc, &block, keys, names)? {
                changed.push(Changed::Block(page.clone(), view.block.clone()));
            }
        }
        if changed.is_empty() {
            return Ok(Written::default());
        }
        let after = connection::of_page(doc, page);
        let document = Document::Page(page.clone());
        if let Some(loaded) = self.docs.get_mut(&document) {
            loaded.order = None;
        }
        let mut written = Written {
            touched: vec![document],
            changed,
            ..Written::default()
        };
        self.turn_connections(before, after, &mut written)?;
        written.absorb(self.register_page_apps(page)?);
        Ok(written)
    }

    fn rename_in_table(&mut self, table: &BlockId, names: &Names) -> Result<Written, Error> {
        let doc = self.table_doc(table)?;
        let before = connection::of_table(table, &database::live(doc, table)?.fields);
        let turned = database::rename(doc, table, names)?;
        if !turned.changed {
            return Ok(Written::default());
        }
        let after = connection::of_table(table, &database::live(doc, table)?.fields);
        if turned.emptied
            && let Some(loaded) = self.docs.get_mut(&Document::Table(table.clone()))
        {
            loaded.databases.remove(table);
        }
        self.relink_table(table)?;
        let mut written = table_changed(table, None).also(vec![Document::Workspace]);
        self.turn_connections(before, after, &mut written)?;
        Ok(written)
    }

    fn rename_in_app(&mut self, app: &BlockId, names: &Names) -> Result<Written, Error> {
        let doc = self.app_doc(app)?;
        let renamed = |known: BTreeMap<String, BlockId>| -> BTreeMap<String, BlockId> {
            let new = |table: BlockId| BlockId::stored(&names.of(table.as_str()));
            known
                .into_iter()
                .map(|(alias, table)| (alias, new(table)))
                .collect()
        };
        let turned = |doc: &AutoCommit, at: &ObjId| {
            let held = read_connections(doc, at);
            let new = renamed(held.clone());
            (new != held).then_some(new)
        };
        let root = turned(doc, &ROOT);
        if let Some(root) = &root {
            connect(doc, root)?;
        }
        let mut changed = root.is_some();
        for draft in drafts(doc) {
            if let Some(own) = turned(doc, &draft) {
                put_connections(doc, &draft, &own)?;
                changed = true;
            }
        }
        if !changed {
            return Ok(Written::default());
        }
        self.end_checks(app);
        Ok(Written::app(app))
    }
}
