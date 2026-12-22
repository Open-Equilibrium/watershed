use automerge::transaction::Transactable;
use automerge::{AutoCommit, ObjId, ObjType, ROOT, ReadDoc};

use crate::database;
use crate::model;
use crate::store::{Store, Write};
use crate::workspace::Workspace;
use crate::{BlockId, Document, Error};

const LINKERS: &str = "linkers";

fn keys(doc: &AutoCommit, map: &ObjId) -> Vec<String> {
    doc.map_range(map, ..)
        .map(|item| item.key.to_string())
        .collect()
}

pub(crate) fn linkers(doc: &AutoCommit, target: &BlockId) -> Vec<BlockId> {
    let Some(map) = model::child(doc, &ROOT, LINKERS) else {
        return Vec::new();
    };
    let Some(found) = model::child(doc, &map, target.as_str()) else {
        return Vec::new();
    };
    keys(doc, &found)
        .iter()
        .map(|linker| BlockId::stored(linker))
        .collect()
}

pub(crate) fn are_linked(doc: &AutoCommit, one: &BlockId, other: &BlockId) -> bool {
    let links = |target: &BlockId, linker: &BlockId| {
        model::child(doc, &ROOT, LINKERS)
            .and_then(|map| model::child(doc, &map, target.as_str()))
            .is_some_and(|found| matches!(doc.get(&found, linker.as_str()), Ok(Some(_))))
    };
    links(one, other) || links(other, one)
}

pub(crate) fn relink(
    doc: &mut AutoCommit,
    linker: &BlockId,
    targets: &[BlockId],
) -> Result<(), Error> {
    if targets.is_empty() && model::child(doc, &ROOT, LINKERS).is_none() {
        return Ok(());
    }
    let map = model::ensure_map(doc, LINKERS)?;
    for target in keys(doc, &map) {
        let Some(found) = model::child(doc, &map, &target) else {
            continue;
        };
        let kept = targets.iter().any(|known| known.as_str() == target);
        if !kept && doc.get(&found, linker.as_str())?.is_some() {
            doc.delete(&found, linker.as_str())?;
        }
    }
    for target in targets {
        let found = match model::child(doc, &map, target.as_str()) {
            Some(found) => found,
            None => doc.put_object(&map, target.as_str(), ObjType::Map)?,
        };
        if doc.get(&found, linker.as_str())?.is_none() {
            doc.put(&found, linker.as_str(), true)?;
        }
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
        if model::child(self.doc(&Document::Workspace)?, &ROOT, LINKERS).is_some() {
            return Ok(());
        }
        let mut edges = Vec::new();
        for table in self.tables()? {
            let doc = self.doc(&Document::Table(table.id.clone()))?;
            edges.push((table.id.clone(), database::link_targets(doc, &table.id)?));
        }
        let doc = self.doc(&Document::Workspace)?;
        model::ensure_map(doc, LINKERS)?;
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
