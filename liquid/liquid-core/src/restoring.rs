use sha2::{Digest, Sha256};

use crate::store::Store;
use crate::{
    ActionId, Actor, Applied, Document, Error, Left, ObjectChange, PageId, VersionDocuments,
    Workspace,
};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Restoring {
    pub changes: Vec<ObjectChange>,
    pub arranged: bool,
    pub mark: String,
    pub left: Option<Left>,
}

#[derive(Debug)]
pub enum Restored {
    Applied(Box<Applied>),
    Asks(Restoring),
}

fn moved_notice(moved: bool) -> Option<Left> {
    moved.then(|| Left {
        notices: vec!["Moved rows stay in their current Tables.".into()],
        ..Left::default()
    })
}

impl<S: Store> Workspace<S> {
    pub fn restore_told(
        &mut self,
        actor: &Actor,
        (page, to): (&PageId, &ActionId),
        fields: bool,
        mark: Option<&str>,
    ) -> Result<Restored, Error> {
        let mut moved = false;
        let tried = self.trying(|w| {
            let applied = w.restore_part(actor, (page, to), fields, &mut moved)?;
            let now = w.restored_list(&applied, fields, moved)?;
            Ok(match mark == Some(&now.mark) {
                true => (Restored::Applied(Box::new(applied)), true),
                false => (Restored::Asks(now), false),
            })
        });
        match tried {
            Err(Error::NotFound | Error::Purged) if fields && mark.is_none() => {
                Ok(Restored::Asks(Restoring::default()))
            }
            Err(Error::NoChange) => Ok(Restored::Asks(Restoring {
                left: moved_notice(moved),
                ..Restoring::default()
            })),
            tried => tried,
        }
    }

    pub fn compared_documents(
        &mut self,
        page: &PageId,
        to: &ActionId,
    ) -> Result<VersionDocuments, Error> {
        let actor = Actor::Person(self.owner().clone());
        self.trying(|w| {
            let is_row = w.row_of(page)?.is_some();
            let mut made = Vec::new();
            for fields in [false, true].into_iter().filter(|fields| is_row || !fields) {
                match w.restore_part(&actor, (page, to), fields, &mut false) {
                    Ok(applied) => made.insert(0, applied.action),
                    Err(Error::NoChange) => {}
                    Err(Error::NotFound | Error::Purged) if is_row => {}
                    Err(error) => return Err(error),
                }
            }
            let then = match made.first() {
                Some(id) => id.clone(),
                None => {
                    let (documents, _) = w.page_history(page)?;
                    w.store
                        .history_of(&documents, None, 1)?
                        .pop()
                        .map_or_else(|| to.clone(), |action| action.id)
                }
            };
            Ok((w.version_documents(page, &then, &made)?, false))
        })
    }

    fn restored_list(
        &mut self,
        applied: &Applied,
        fields: bool,
        moved: bool,
    ) -> Result<Restoring, Error> {
        let ids = std::slice::from_ref(&applied.action);
        let comparison = self.comparing(ids)?;
        let mut hasher = Sha256::new();
        hasher.update([u8::from(moved)]);
        for seen in &comparison.seen {
            hasher.update(format!("{seen:?}"));
        }
        for (document, hash) in &self.actions(ids)?[0].changes {
            if fields || !matches!(document, Document::Page(_) | Document::Table(_)) {
                continue;
            }
            let change = self.doc(document)?.get_change_meta_by_hash(hash);
            let mut deps = change.map_or_else(Vec::new, |change| change.deps.to_vec());
            deps.sort();
            hasher.update(format!("{document:?}{deps:?}"));
        }
        let (changes, arranged) = comparison.told();
        let mark = hasher.finalize();
        Ok(Restoring {
            changes,
            arranged,
            left: moved_notice(moved),
            mark: mark.iter().map(|byte| format!("{byte:02x}")).collect(),
        })
    }
}
