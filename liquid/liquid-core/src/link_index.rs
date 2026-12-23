use std::collections::BTreeSet;

use automerge::transaction::Transactable;
use automerge::{AutoCommit, ROOT, ReadDoc};

use crate::database;
use crate::model;
use crate::store::{Store, Write};
use crate::workspace::Workspace;
use crate::{BlockId, Document, Error};

pub(crate) const LINKS: &str = "links";
const LINKERS: &str = "linkers";

fn key(target: &BlockId, linker: &BlockId) -> String {
    format!("{target}/{linker}")
}

pub(crate) fn linkers(doc: &AutoCommit, target: &BlockId) -> Vec<BlockId> {
    let Some(links) = model::child(doc, &ROOT, LINKS) else {
        return Vec::new();
    };
    let within = format!("{target}/")..format!("{target}0");
    doc.map_range(&links, within)
        .filter_map(|item| Some(BlockId::stored(item.key.split_once('/')?.1)))
        .collect()
}

pub(crate) fn relink(
    doc: &mut AutoCommit,
    linker: &BlockId,
    targets: &[BlockId],
) -> Result<(), Error> {
    let links = model::top(doc, LINKS)?;
    let kept: BTreeSet<String> = targets.iter().map(|target| key(target, linker)).collect();
    let by_linker = |key: &String| {
        let by = key.split_once('/').map(|(_, by)| by);
        by == Some(linker.as_str())
    };
    let held: BTreeSet<String> = doc.keys(&links).filter(by_linker).collect();
    for gone in held.difference(&kept) {
        doc.delete(&links, gone.as_str())?;
    }
    for new in kept.difference(&held) {
        doc.put(&links, new.as_str(), true)?;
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

    pub(crate) fn migrate_links(&mut self) -> Result<(), Error> {
        if !self.lacks(&Document::Workspace, LINKS)? {
            return Ok(());
        }
        let mut edges = Vec::new();
        for table in self.every_table()? {
            let doc = self.doc(&Document::Table(table.id.clone()))?;
            edges.push((table.id.clone(), database::link_targets(doc, &table.id)?));
        }
        let doc = self.doc(&Document::Workspace)?;
        if doc.get(ROOT, LINKERS)?.is_some() {
            doc.delete(ROOT, LINKERS)?;
        }
        for (linker, targets) in &edges {
            relink(doc, linker, targets)?;
        }
        let snapshot = doc.save();
        self.store.migrate(&[Write::Replace {
            document: Document::Workspace,
            snapshot,
        }])?;
        self.docs.remove(&Document::Workspace);
        Ok(())
    }
}
