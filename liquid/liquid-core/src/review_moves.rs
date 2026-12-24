use std::collections::{HashMap, HashSet};

use automerge::legacy::OpType;
use automerge::{AutoCommit, ChangeHash, ReadDoc, ScalarValue};

use crate::model::{BLOCKS, DELETED, TEXT};
use crate::review_lines::thread_of;
use crate::review_stand::{Path, value_in};
use crate::review_work::is_work;
use crate::revision::batch_after;
use crate::revision_changes::{written_by, written_paths};
use crate::store::Store;
use crate::workspace::Workspace;
use crate::{ActionId, Actor, Document, Error, Operation};

const OBJECT: char = '\u{fffc}';

fn text_before(doc: &mut AutoCommit, hash: &ChangeHash, block: &str) -> Option<String> {
    let before = doc.get_change_meta_by_hash(hash)?.deps.to_vec();
    let path = [BLOCKS, block, TEXT].map(str::to_owned);
    let (_, text) = value_in(doc, &path, Some(&before))?;
    let text = doc.text_at(&text, &before).ok()?;
    Some(text.replace(OBJECT, ""))
}

pub(crate) fn blocks_written(paths: &[Path]) -> HashSet<&str> {
    let blocks = paths.iter().filter_map(|path| match path.as_slice() {
        [blocks, block, ..] if blocks == BLOCKS => Some(block.as_str()),
        _ => None,
    });
    blocks.collect()
}

pub(crate) fn moves_of(doc: &mut AutoCommit, hash: &ChangeHash) -> HashMap<String, Vec<String>> {
    let mut put: HashMap<String, String> = HashMap::new();
    let mut cut: HashSet<String> = HashSet::new();
    written_by(doc, hash, |map, key, action| match (map, key, action) {
        ([blocks, block, text], None, OpType::Put(ScalarValue::Str(typed)))
            if blocks == BLOCKS && text == TEXT =>
        {
            put.entry(block.clone()).or_default().push_str(typed);
        }
        ([blocks, block, text], None, OpType::Delete) if blocks == BLOCKS && text == TEXT => {
            cut.insert(block.clone());
        }
        ([blocks, block], Some(DELETED), OpType::Put(ScalarValue::Boolean(true)))
            if blocks == BLOCKS =>
        {
            cut.insert(block.clone());
        }
        _ => {}
    });
    let held = cut.into_iter().filter_map(|block| {
        let held = text_before(doc, hash, &block).filter(|held| !held.is_empty())?;
        Some((block, held))
    });
    let held: Vec<(String, String)> = held.collect();
    let moves = put.into_iter().filter_map(|(into, put)| {
        let from = held.iter().filter(|(block, held)| {
            *block != into && (held.contains(&put) || put.contains(held.as_str()))
        });
        let from: Vec<String> = from.map(|(block, _)| block.clone()).collect();
        (!from.is_empty()).then_some((into, from))
    });
    moves.collect()
}

impl<S: Store> Workspace<S> {
    pub(crate) fn person_behind(
        &mut self,
        page: &Document,
        moved: &ActionId,
        from: Vec<String>,
    ) -> Result<Option<(ActionId, Actor)>, Error> {
        let mut from: HashSet<String> = from.into_iter().collect();
        let mut before = moved.clone();
        let mut count = 0;
        while !from.is_empty() {
            let limit = batch_after(count);
            let actions =
                self.store
                    .history_of(std::slice::from_ref(page), Some(&before), limit)?;
            let Some(last) = actions.last() else {
                break;
            };
            before = last.id.clone();
            count += actions.len();
            for action in actions {
                if matches!(action.operation, Operation::Revert { .. }) {
                    continue;
                }
                let by = action.approver.unwrap_or(action.actor);
                let is_agent = matches!(thread_of(&by), Actor::Agent { .. });
                for (_, hash) in action.changes.iter().filter(|(known, _)| known == page) {
                    let doc = self.doc(page)?;
                    let paths: Vec<Path> = written_paths(doc, hash).into_iter().collect();
                    let written = blocks_written(&paths);
                    let held: Vec<&str> = written
                        .iter()
                        .copied()
                        .filter(|block| from.contains(*block))
                        .collect();
                    let typed = paths.iter().any(|path| {
                        held.iter().any(|block| {
                            path.get(1).is_some_and(|known| known == block)
                                && path.last().is_some_and(|key| key != DELETED)
                                && is_work(path, &path[..2])
                        })
                    });
                    if typed && !is_agent {
                        return Ok(Some((action.id, by)));
                    }
                    let mut moves = match held.is_empty() || written.len() == 1 {
                        true => HashMap::new(),
                        false => moves_of(doc, hash),
                    };
                    for block in held {
                        from.extend(moves.remove(block).into_iter().flatten());
                        if paths.iter().any(|path| path.len() == 2 && path[1] == block) {
                            from.remove(block);
                        }
                    }
                }
            }
        }
        Ok(None)
    }
}
