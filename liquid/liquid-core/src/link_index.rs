use std::collections::{BTreeSet, HashSet};

use automerge::transaction::Transactable;
use automerge::{AutoCommit, ObjId, ROOT, ReadDoc};

use crate::database;
use crate::model;
use crate::section_value::may_be_read_later;
use crate::store::{Store, Write};
use crate::workspace::Workspace;
use crate::{BlockId, Document, Error};

pub(crate) const LINKS: &str = "links";
const LINKERS: &str = "linkers";

fn key(target: &BlockId, linker: &BlockId) -> String {
    format!("{target}/{linker}")
}

fn by(key: &str) -> Option<&str> {
    key.split_once('/').map(|(_, linker)| linker)
}

pub(crate) fn linkers(doc: &AutoCommit, target: &BlockId) -> Vec<BlockId> {
    let Some(links) = model::child(doc, &ROOT, LINKS) else {
        return Vec::new();
    };
    let within = format!("{target}/")..format!("{target}0");
    doc.map_range(&links, within)
        .filter_map(|item| Some(BlockId::stored(by(&item.key)?)))
        .collect()
}

pub(crate) fn relink(
    doc: &mut AutoCommit,
    linker: &BlockId,
    targets: &[BlockId],
) -> Result<(), Error> {
    let links = model::top(doc, LINKS)?;
    let kept = targets.iter().map(|target| key(target, linker)).collect();
    let mut held: BTreeSet<String> = doc.keys(&links).collect();
    held.retain(|key| by(key) == Some(linker.as_str()));
    reconcile(doc, &links, &held, &kept)
}

fn reconcile(
    doc: &mut AutoCommit,
    links: &ObjId,
    held: &BTreeSet<String>,
    kept: &BTreeSet<String>,
) -> Result<(), Error> {
    for gone in held.difference(kept) {
        doc.delete(links, gone.as_str())?;
    }
    for new in kept.difference(held) {
        doc.put(links, new.as_str(), true)?;
    }
    Ok(())
}

impl<S: Store> Workspace<S> {
    pub(crate) fn relink_table(&mut self, table: &BlockId) -> Result<(), Error> {
        let targets = if self.table_name(table)?.is_some() {
            database::link_targets(self.doc(&Document::Table(table.clone()))?, table)?
        } else {
            Vec::new()
        };
        relink(self.doc(&Document::Workspace)?, table, &targets)
    }

    pub(crate) fn migrate_links(&mut self) -> Result<bool, Error> {
        let mut kept = BTreeSet::new();
        let mut unread = HashSet::new();
        let mut complete = true;
        for table in self.every_table()? {
            let document = Document::Table(table.id.clone());
            let read = self.visiting(document.clone(), |w| {
                database::link_targets(w.doc(&document)?, &table.id)
            });
            match read {
                Ok(targets) => kept.extend(targets.iter().map(|target| key(target, &table.id))),
                Err(error) => {
                    complete &= !may_be_read_later(&error);
                    unread.insert(table.id.to_string());
                }
            }
        }
        let doc = self.doc(&Document::Workspace)?;
        if doc.get(ROOT, LINKERS)?.is_some() {
            doc.delete(ROOT, LINKERS)?;
        }
        let links = model::top(doc, LINKS)?;
        let mut held: BTreeSet<String> = doc.keys(&links).collect();
        held.retain(|key| !by(key).is_some_and(|linker| unread.contains(linker)));
        reconcile(doc, &links, &held, &kept)?;
        if doc.pending_ops() > 0 {
            let snapshot = doc.save();
            self.docs.remove(&Document::Workspace);
            self.store.migrate(&[Write::Replace {
                document: Document::Workspace,
                snapshot,
            }])?;
        }
        Ok(complete)
    }
}
