use std::collections::HashSet;

use automerge::{AutoCommit, ChangeHash};

use crate::app_run::renamed;
use crate::model::BLOCKS;
use crate::proposal::Staged as Step;
use crate::store::Store;
use crate::workspace::Workspace;
use crate::{BlockId, Changed, Created, Document, Error, Mutation, RowId, database, numbering};

pub(crate) type Made = Vec<(RowId, RowId)>;

#[derive(Default)]
pub(crate) struct Staged {
    pub(crate) documents: Vec<Staging>,
    pub(crate) made: Made,
    pub(crate) changed: Vec<Changed>,
}

pub(crate) struct Staging {
    pub(crate) document: Document,
    pub(crate) doc: AutoCommit,
    pub(crate) hash: ChangeHash,
}

impl Staging {
    fn rows(&mut self, table: &BlockId) -> Option<Vec<RowId>> {
        let mut rows = HashSet::new();
        for path in crate::revision_changes::written_paths(&mut self.doc, &self.hash) {
            match path.iter().map(String::as_str).collect::<Vec<_>>()[..] {
                [BLOCKS, own, database::ROWS, row, ..] if own == table.as_str() => {
                    rows.insert(RowId::stored(row));
                }
                [BLOCKS, own, key] if own == table.as_str() && numbering::is_number(key) => {}
                _ => return None,
            }
        }
        Some(rows.into_iter().collect())
    }
}

fn add_new<T: PartialEq>(known: &mut Vec<T>, found: Vec<T>) {
    for item in found {
        if !known.contains(&item) {
            known.push(item);
        }
    }
}

impl<S: Store> Workspace<S> {
    pub(crate) fn dry_run<Seen, T>(
        &mut self,
        steps: &[Step],
        seen: &mut Seen,
        before: impl Fn(&mut Self, &Mutation, &Made, &mut Seen) -> Result<(), Error>,
        then: impl FnOnce(&mut Self, &mut Seen, &mut Staged) -> Result<T, Error>,
    ) -> Result<T, Error> {
        let mut staged = Staged::default();
        let staging = self.stage_all(steps, |workspace, mutation, made| {
            before(workspace, mutation, made, seen)
        });
        let found = staging.and_then(|staging| {
            staged = staging;
            then(self, seen, &mut staged)
        });
        self.unstage(staged.documents)?;
        found
    }

    fn stage_all(
        &mut self,
        steps: &[Step],
        mut before: impl FnMut(&mut Self, &Mutation, &Made) -> Result<(), Error>,
    ) -> Result<Staged, Error> {
        let (mut touched, mut changed) = (Vec::new(), Vec::new());
        let mut made = Made::new();
        for step in steps {
            let mut mutation = step.mutation.clone();
            for (from, to) in &made {
                renamed(&mut mutation, from, to);
            }
            before(self, &mutation, &made)?;
            let written = self.write(&mutation, false)?;
            add_new(&mut touched, written.touched);
            add_new(&mut changed, written.changed);
            if let (Some(from), Some(Created::Row(to))) = (&step.made, written.created) {
                made.push((from.clone(), to));
            }
        }
        let documents = touched.into_iter().filter_map(|document| {
            let mut doc = self.docs.get(&document)?.doc.clone();
            let hash = doc.commit()?;
            Some(Staging {
                document,
                doc,
                hash,
            })
        });
        Ok(Staged {
            documents: documents.collect(),
            made,
            changed,
        })
    }

    fn unstage(&mut self, staged: Vec<Staging>) -> Result<(), Error> {
        let mut kept = Vec::new();
        for mut staging in staged {
            if let Document::Table(table) = &staging.document.clone()
                && let Some(loaded) = self.docs.get_mut(&staging.document)
                && let Some(index) = loaded.databases.remove(table)
                && let Some(rows) = staging.rows(table)
            {
                kept.push((staging.document, table.clone(), index, rows));
            }
        }
        self.rollback();
        for (document, table, mut index, rows) in kept {
            if let Some(loaded) = self.docs.get_mut(&document) {
                index.reread(&loaded.doc, &table, &rows)?;
                loaded.databases.insert(table, index);
            }
        }
        Ok(())
    }
}
