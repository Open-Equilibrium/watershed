use std::collections::{HashMap, HashSet};

use crate::database::{self, Indexed, Named};
use crate::model::{self, ICON, PAGES, TITLE};
use crate::revision::HISTORY_BATCH;
use crate::revision_changes::written_paths;
use crate::store::Store;
use crate::version_changes::{PageThen, VersionChanges};
use crate::version_table::{VersionCell, is_kept, value};
use crate::version_text;
use crate::{
    Action, Actor, BlockId, Cell, Database, Document, Error, Field, FieldId, PageId, RowId, Run,
    Tile, ViewId, Workspace,
};

#[derive(Default)]
struct RowThen {
    read: Option<Database>,
    held: Option<Indexed>,
    gone: HashSet<BlockId>,
}

impl RowThen {
    fn fields(&self) -> &[Field] {
        self.read.as_ref().map_or(&[], |read| &read.fields)
    }

    fn title(&self) -> Option<&FieldId> {
        Some(&self.read.as_ref()?.title()?.id)
    }

    fn titled(&self) -> String {
        let title = self.read.as_ref().and_then(Database::title);
        let shown = title.zip(self.held.as_ref()).and_then(|(title, row)| {
            let cell = row.cells.get(title.id.as_str())?;
            Some(cell.text(title))
        });
        shown.unwrap_or_default()
    }
}

fn plain(text: &str) -> Vec<Run> {
    vec![Run {
        text: text.to_owned(),
        marks: Vec::new(),
    }]
}

fn paired<'a>(old: &'a [Field], new: &'a [Field]) -> Vec<(Option<&'a Field>, Option<&'a Field>)> {
    let mut left: Vec<&Field> = old.iter().collect();
    let mut pairs = Vec::new();
    for field in new {
        let same = left.iter().position(|was| was.id == field.id);
        let same = same.or_else(|| left.iter().position(|was| was.name == field.name));
        pairs.push((same.map(|at| left.remove(at)), Some(field)));
    }
    pairs.extend(left.into_iter().map(|was| (Some(was), None)));
    pairs
}

impl<S: Store> Workspace<S> {
    pub(crate) fn compare_heads(
        &mut self,
        (old, new): (&PageThen, &PageThen),
        changes: &mut VersionChanges,
    ) -> Result<(), Error> {
        let page = &new.page;
        let (was, now) = if self.row_of(page)?.is_some() {
            let was = self.row_page_at(page, &old.action)?;
            let now = self.row_page_at(page, &new.action)?;
            changes.fields = self.compare_fields(&was, &now)?;
            (was.titled(), now.titled())
        } else {
            let (was, icon) = self.title_at(page, &old.action)?;
            let (now, icon_now) = self.title_at(page, &new.action)?;
            if icon != icon_now {
                changes.notes.push("Icon changed".to_owned());
            }
            if icon != icon_now || was != now {
                changes.titled_by = self.titled_by(page, &old.action, &new.action)?;
            }
            (was, now)
        };
        changes.title = version_text::compare(&plain(&was), &plain(&now)).pieces;
        let tiles = |then: &PageThen| -> HashMap<ViewId, Option<Tile>> {
            let views = then.views.iter();
            views.map(|view| (view.id.clone(), view.tile)).collect()
        };
        let now = tiles(new);
        let moved = |(view, tile): (ViewId, _)| now.get(&view).is_some_and(|now| *now != tile);
        if tiles(old).into_iter().any(moved) {
            changes.notes.push("Layout changed".to_owned());
        }
        Ok(())
    }

    fn title_at(&mut self, page: &PageId, action: &Action) -> Result<(String, String), Error> {
        let area = Document::Area(self.area_of(page)?);
        let heads = self.heads_at(std::slice::from_ref(&area), action)?.pop();
        let doc = self.doc(&area)?;
        let then = match heads {
            Some((_, heads)) if model::has_all(doc, &heads) => {
                let then = model::earlier(doc, &heads)?;
                model::any_page(&then, page)
            }
            _ => None,
        };
        let shown = then.or_else(|| model::any_page(doc, page));
        Ok(shown.map_or_else(Default::default, |shown| (shown.title, shown.icon)))
    }

    fn titled_by(
        &mut self,
        page: &PageId,
        old: &Action,
        new: &Action,
    ) -> Result<Option<Actor>, Error> {
        let area = Document::Area(self.area_of(page)?);
        let documents = [area.clone(), Document::Page(page.clone())];
        let mut listed = vec![new.clone()];
        while let Some(last) = listed.last().map(|action| action.id.clone()) {
            for action in listed {
                if action.id == old.id || action.at < old.started() {
                    return Ok(None);
                }
                let mut changed = action.changes.iter();
                let changed = changed.find(|(document, _)| *document == area);
                if action.actor == new.actor {
                    continue;
                }
                if let Some((_, hash)) = changed
                    && titles(&written_paths(self.doc(&area)?, hash), page)
                {
                    return Ok(Some(action.actor));
                }
            }
            listed = self
                .store
                .history_of(&documents, Some(&last), HISTORY_BATCH)?;
        }
        Ok(None)
    }

    fn row_page_at(&mut self, page: &PageId, action: &Action) -> Result<RowThen, Error> {
        let then = match self.row_then(page, action) {
            Err(Error::Purged) => None,
            then => then?,
        };
        let Some(((table, row), doc)) = then else {
            return Ok(RowThen::default());
        };
        let read = database::live(&doc, &table)?;
        Ok(RowThen {
            held: database::any_indexed(&doc, &table, &row, &read.fields),
            gone: self.unseen_targets(&[&doc], &table)?,
            read: Some(read),
        })
    }

    fn compare_fields(&mut self, old: &RowThen, new: &RowThen) -> Result<Vec<VersionCell>, Error> {
        let name = &mut |table: &BlockId, row: &RowId| self.change_name(&Named::Row(table, row));
        let mut cells = Vec::new();
        for (was, now) in paired(old.fields(), new.fields()) {
            let title = |side: &RowThen, field: Option<&Field>| {
                field.is_some_and(|field| side.title() == Some(&field.id))
            };
            let Some(field) = now.or(was).filter(|field| is_kept(field)) else {
                continue;
            };
            if title(new, now) || now.is_none() && title(old, was) {
                continue;
            }
            let before = value(old.held.as_ref(), was, &old.gone, name)?;
            let after = value(new.held.as_ref(), now, &new.gone, name)?;
            if before.cell != Cell::Empty || after.cell != Cell::Empty {
                cells.push(VersionCell {
                    field: field.clone(),
                    before,
                    after,
                });
            }
        }
        Ok(cells)
    }
}

fn titles(written: &HashSet<Vec<String>>, page: &PageId) -> bool {
    written.iter().any(|path| match &path[..] {
        [map, on, key, ..] => {
            map == PAGES && on == page.as_str() && [TITLE, ICON].contains(&key.as_str())
        }
        _ => false,
    })
}
