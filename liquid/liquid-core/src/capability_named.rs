use automerge::transaction::Transactable;
use automerge::{AutoCommit, ObjId, ReadDoc};

use crate::capability_checks::{check_label, refused};
use crate::id::taken;
use crate::model::{self, KIND, NAME};
use crate::{Error, Place};

pub(crate) struct Named {
    pub(crate) map: &'static str,
    pub(crate) word: &'static str,
    pub(crate) most: usize,
}

impl Named {
    pub(crate) fn find(&self, doc: &AutoCommit, id: &str) -> Result<ObjId, Error> {
        model::live(doc, self.map, id).ok_or(Error::NotFound)
    }

    pub(crate) fn add(
        &self,
        doc: &mut AutoCommit,
        id: &str,
        name: &str,
        fields: &[(&str, &str)],
    ) -> Result<ObjId, Error> {
        let kind = fields.iter().find(|(key, _)| *key == KIND);
        self.check(doc, name, kind.map(|(_, kind)| *kind), None)?;
        let map = model::top(doc, self.map)?;
        if doc.get(&map, id)?.is_some() {
            return Err(taken());
        }
        let held = model::Siblings::read(doc, &map, |_| true);
        if held.living.len() >= self.most {
            return Err(Error::TooMany);
        }
        let entry = model::insert_at(doc, &map, &held, Place::Last, id, fields)?;
        doc.put(&entry, NAME, name)?;
        Ok(entry)
    }

    pub(crate) fn rename(
        &self,
        doc: &mut AutoCommit,
        id: &str,
        name: &str,
    ) -> Result<ObjId, Error> {
        let entry = self.find(doc, id)?;
        let kind = model::string(doc, &entry, KIND);
        self.check(doc, name, kind.as_deref(), Some(id))?;
        doc.put(&entry, NAME, name)?;
        Ok(entry)
    }

    pub(crate) fn delete(&self, doc: &mut AutoCommit, id: &str) -> Result<(), Error> {
        let entry = self.find(doc, id)?;
        model::mark_deleted(doc, &entry)
    }

    fn check(
        &self,
        doc: &AutoCommit,
        name: &str,
        kind: Option<&str>,
        except: Option<&str>,
    ) -> Result<(), Error> {
        check_label(self.word, name)?;
        let folded = name.to_lowercase();
        let clash = model::sorted(doc, self.map).iter().any(|entry| {
            Some(entry.id.as_str()) != except
                && entry.get(KIND) == kind
                && entry.get(NAME).unwrap_or_default().to_lowercase() == folded
        });
        if clash {
            return Err(refused(&format!("Another {} has that name.", self.word)));
        }
        Ok(())
    }
}
