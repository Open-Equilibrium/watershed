use automerge::{AutoCommit, ChangeHash, ReadDoc};
use std::collections::HashMap;

use crate::database::{CELLS, FIELDS, FORMULA, ROWS};
use crate::model::{BLOCKS, NAME, PAGES, TABLES, TITLE, VIEWS};
use crate::revision_changes::{object, written_by};
use crate::tab::{TABS, TOTALS};
use crate::{
    BlockId, Document, Error, FieldId, FieldTotal, Mutation, RowId, Store, TabTarget, Workspace,
    calculation, values,
};

pub(crate) struct Checked {
    window: u32,
    start: usize,
    end: usize,
    on: Document,
    scope: Vec<String>,
    writes: HashMap<Vec<String>, Vec<ChangeHash>>,
}

fn refused() -> Error {
    Error::Refused("the value changed in the meantime".into())
}

impl<S: Store> Workspace<S> {
    pub fn writing_from(&mut self, window: u32) {
        self.window = window;
        self.range_version = 0;
    }

    pub fn protect_range(&mut self, version: i64) {
        self.range_version = version;
    }

    pub fn edit_revision(&self) -> i64 {
        self.writers.len() as i64 + 1
    }

    pub fn check_cell_edit(
        &mut self,
        version: i64,
        table: &BlockId,
        row: &RowId,
        field: &FieldId,
    ) -> Result<(), Error> {
        let (row, field) = (row.as_str(), field.as_str());
        let path = [BLOCKS, table.as_str(), ROWS, row, CELLS, field];
        self.check_written(version, &Document::Table(table.clone()), &path, None)
    }

    pub fn check_edit(
        &mut self,
        version: i64,
        edit: &mut Mutation,
        part: Option<&str>,
    ) -> Result<(), Error> {
        if version == 0 || version == self.edit_revision() {
            return Ok(());
        }
        let (on, path): (_, &[&str]) = match edit {
            Mutation::SetCell {
                block, row, field, ..
            } => return self.check_cell_edit(version, block, row, field),
            Mutation::RenameDatabase { block, .. } => {
                (Document::Workspace, &[TABLES, block.as_str(), NAME])
            }
            Mutation::RenamePage { page, .. } => (
                Document::Area(self.area_of(page)?),
                &[PAGES, page.as_str(), TITLE],
            ),
            Mutation::RenameView { page, view, .. } => {
                (Document::Page(page.clone()), &[VIEWS, view.as_str(), TITLE])
            }
            Mutation::SetLine {
                page,
                block,
                line,
                setup,
            } => {
                let on = Document::Page(page.clone());
                let mut path = vec![BLOCKS, block.as_str(), calculation::LINES, line.as_str()];
                if let Some(part) = part {
                    calculation::keep_other_parts(self.doc(&on)?, block, line, setup, part)?;
                    path.push(part);
                }
                return self.check_written(version, &on, &path, None);
            }
            Mutation::SetFieldFormula { block, field, .. } => (
                Document::Table(block.clone()),
                &[BLOCKS, block.as_str(), FIELDS, field.as_str(), FORMULA],
            ),
            Mutation::SetTab {
                target,
                tab,
                change,
            } => {
                let (on, map, id) = match target {
                    TabTarget::View { page, view } => {
                        (Document::Page(page.clone()), VIEWS, view.as_str())
                    }
                    TabTarget::Table { block } => {
                        (Document::Table(block.clone()), BLOCKS, block.as_str())
                    }
                };
                let path = [map, id, TABS, tab.as_str(), TOTALS];
                let set = change.totals.set.iter().map(|t| &t.field);
                for field in set.chain(&change.totals.gone) {
                    self.check_written(version, &on, &path, Some(field))?;
                }
                return Ok(());
            }
            _ => return Ok(()),
        };
        self.check_written(version, &on, path, None)
    }

    fn check_written(
        &mut self,
        version: i64,
        on: &Document,
        path: &[&str],
        total: Option<&FieldId>,
    ) -> Result<(), Error> {
        if version == 0 {
            return Ok(());
        }
        let start = usize::try_from(version).map_err(|_| refused())? - 1;
        let writers = self.writers.get(start..).ok_or_else(refused)?;
        let window = self.window;
        let other = |&writer: &u32| writer == 0 || writer != window;
        let Some(first) = writers.iter().position(other) else {
            return Ok(());
        };
        let start = start + first;
        let (scope, key) = path.split_at(match path {
            [BLOCKS, _, ROWS, ..] => 3,
            _ => path.len() - 1,
        });
        let checked = if let Some(checked) = &self.checked
            && checked.start == start
            && checked.window == window
            && &checked.on == on
            && checked.scope == scope
            && !self.writers[checked.end..].iter().any(other)
        {
            checked
        } else {
            let checked = Checked {
                window,
                start,
                end: self.writers.len(),
                on: on.clone(),
                scope: scope.iter().map(|s| s.to_string()).collect(),
                writes: HashMap::new(),
            };
            let writes = self.other_writes(checked, key.len())?;
            self.checked.insert(writes)
        };
        let key: Vec<_> = key.iter().map(|s| s.to_string()).collect();
        if let Some(changes) = checked.writes.get(&key) {
            let Some(field) = total else {
                return Err(refused());
            };
            for hash in changes.clone() {
                if total_changed(self.doc(on)?, &hash, path, field)? {
                    return Err(refused());
                }
            }
        }
        Ok(())
    }

    fn other_writes(&mut self, mut checked: Checked, depth: usize) -> Result<Checked, Error> {
        let count = checked.end - checked.start;
        let mut before = None;
        let mut reading = Default::default();
        for offset in (0..count).step_by(64) {
            let limit = (count - offset).min(64);
            let actions = self.store.history_strict(None, before.as_ref(), limit)?;
            if actions.len() != limit {
                return Err(refused());
            }
            before = actions.last().map(|action| action.id.clone());
            for (i, action) in actions.iter().enumerate() {
                let writer = self.writers[checked.end - 1 - offset - i];
                if writer != 0 && writer == checked.window {
                    continue;
                }
                for (document, hash) in &action.changes {
                    if document != &checked.on {
                        continue;
                    }
                    if !written_by(self.doc(document)?, hash, &mut reading, |map, key, _| {
                        if let Some(rest) = map.strip_prefix(checked.scope.as_slice())
                            && rest.len() + usize::from(key.is_some()) >= depth
                        {
                            let name = rest
                                .iter()
                                .map(String::as_str)
                                .chain(key.map(values::field_of))
                                .take(depth)
                                .map(str::to_owned)
                                .collect();
                            let changes = checked.writes.entry(name).or_default();
                            if key == Some(TOTALS) {
                                changes.push(*hash);
                            }
                        }
                    }) {
                        return Err(refused());
                    }
                }
            }
        }
        Ok(checked)
    }
}

fn total_changed(
    doc: &mut AutoCommit,
    hash: &ChangeHash,
    path: &[&str],
    field: &FieldId,
) -> Result<bool, Error> {
    let entry = object(doc, &path[..4]).ok_or_else(refused)?;
    let deps = doc
        .get_change_meta_by_hash(hash)
        .ok_or_else(refused)?
        .deps
        .to_vec();
    let total = |heads: &[ChangeHash]| -> Result<_, Error> {
        let Some((value, _)) = doc.get_at(&entry, TOTALS, heads)? else {
            return Ok(None);
        };
        let totals: Vec<FieldTotal> =
            serde_json::from_str(value.as_str().ok_or_else(refused)?).map_err(|_| refused())?;
        Ok(totals.into_iter().find(|t| &t.field == field))
    };
    Ok(total(&deps)? != total(&[*hash])?)
}
