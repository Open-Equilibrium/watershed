use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, Weak};

use liquid_core::{
    Action, ActionId, Commit, Document, Error, Found, ImportProgress, IndexWrite, KeptKind, Store,
    Write,
};
use liquid_storage::Sqlite;

use crate::replica_store::Replica;
use crate::state::{Inner, STOPPED};

struct Batch {
    action: Option<Action>,
    writes: Vec<Write>,
    index: Vec<IndexWrite>,
}

pub(crate) struct Stage {
    live: Weak<Mutex<Inner>>,
    watch: liquid_storage::Watch,
    pub(crate) read: HashSet<Document>,
    pub(crate) listed: bool,
    pub(crate) progress: ImportProgress,
    batches: Vec<Batch>,
    kept: HashMap<(KeptKind, String), (usize, usize)>,
    trial: Option<usize>,
}

pub(crate) fn stale() -> Error {
    Error::Refused("The Workspace changed. Try again.".into())
}

impl Replica {
    pub(crate) fn disk(&mut self) -> Result<&mut Sqlite, Error> {
        match self {
            Self::Disk(store) => Ok(store),
            #[cfg(test)]
            Self::Failing(store, _) => Ok(store),
            _ => Err(stale()),
        }
    }

    pub(crate) fn stage(&mut self) -> Result<&mut Stage, Error> {
        match self {
            Self::Preparing(work) => Ok(work),
            _ => Err(stale()),
        }
    }
}

impl Stage {
    pub(crate) fn start(
        live: &Arc<Mutex<Inner>>,
        store: &mut Replica,
        progress: ImportProgress,
    ) -> Result<Replica, Error> {
        Ok(Replica::Preparing(Box::new(Self {
            live: Arc::downgrade(live),
            watch: store.disk()?.watch(),
            read: HashSet::new(),
            listed: false,
            progress,
            batches: Vec::new(),
            kept: HashMap::new(),
            trial: None,
        })))
    }

    pub(crate) fn overlaps(&self, typing: Option<Document>) -> bool {
        self.watch.overlaps(&self.read, self.listed)
            || typing.is_some_and(|doc| self.listed || self.read.contains(&doc))
    }

    pub(crate) fn begin(&mut self) -> Result<(), Error> {
        if self.trial.is_some() {
            return Err(Error::NotAllowed);
        }
        self.trial = Some(self.batches.len());
        Ok(())
    }

    pub(crate) fn end(&mut self, keeps: bool) -> Result<(), Error> {
        let start = self.trial.take().ok_or(Error::NotAllowed)?;
        if !keeps {
            self.batches.truncate(start);
            self.kept.clear();
            for batch in 0..start {
                self.index_kept(batch);
            }
        }
        Ok(())
    }

    pub(crate) fn add(
        &mut self,
        action: Option<&Action>,
        writes: &[Write],
        index: &[IndexWrite],
    ) -> Result<(), Error> {
        self.progress.goes_on()?;
        if writes
            .iter()
            .any(|write| matches!(write, Write::Forget { .. } | Write::Remove { .. }))
        {
            return Err(Error::NotAllowed);
        }
        self.read
            .extend(writes.iter().filter_map(Write::document).cloned());
        self.batches.push(Batch {
            action: action.cloned(),
            writes: writes.to_vec(),
            index: index.to_vec(),
        });
        self.index_kept(self.batches.len() - 1);
        Ok(())
    }

    fn index_kept(&mut self, batch: usize) {
        for (i, write) in self.batches[batch].writes.iter().enumerate() {
            if let Write::Keep { kind, id, .. } = write {
                self.kept.insert((*kind, id.clone()), (batch, i));
            }
        }
    }

    fn writes(&self) -> impl DoubleEndedIterator<Item = &Write> {
        self.batches.iter().flat_map(|batch| &batch.writes)
    }

    pub(crate) fn touches(&self, doc: &Document) -> bool {
        self.writes().any(|write| write.document() == Some(doc))
    }

    pub(crate) fn kept(&mut self, kind: KeptKind, id: &str) -> Result<Option<String>, Error> {
        if let Some(&(batch, i)) = self.kept.get(&(kind, id.into()))
            && let Write::Keep { value, .. } = &self.batches[batch].writes[i]
        {
            return Ok(value.clone());
        }
        self.read(false, |db| db.kept(kind, id))
    }

    pub(crate) fn actions(&mut self, ids: &[ActionId]) -> Result<Vec<Action>, Error> {
        let staged = self.batches.iter().rev();
        let staged = staged.filter_map(|batch| batch.action.as_ref());
        let staged = staged.filter(|action| ids.contains(&action.id));
        let mut found: Vec<Action> = staged.cloned().collect();
        found.extend(self.read(false, |db| db.actions(ids))?);
        Ok(found)
    }

    pub(crate) fn matches(&self, kind: KeptKind, prefix: &str) -> bool {
        self.kept
            .keys()
            .any(|(k, id)| kind == *k && id.starts_with(prefix))
    }

    pub(crate) fn read<T>(
        &mut self,
        pending: bool,
        read: impl FnOnce(&mut Sqlite) -> Result<T, Error>,
    ) -> Result<T, Error> {
        let pending = pending && !self.batches.is_empty();
        self.read_after(pending.then_some(Self::apply), read)
    }

    pub(crate) fn read_index<T>(
        &mut self,
        found: Found,
        read: impl FnOnce(&mut Sqlite) -> Result<T, Error>,
    ) -> Result<T, Error> {
        let index = self.batches.iter().flat_map(|batch| &batch.index);
        let index = index.filter(|write| write.found == found).cloned();
        let index: Vec<IndexWrite> = index.collect();
        let apply = |_: &Self, store: &mut Replica| store.write_indexed(&[], &index);
        self.read_after((!index.is_empty()).then_some(apply), read)
    }

    fn read_after<T>(
        &self,
        apply: Option<impl FnOnce(&Self, &mut Replica) -> Result<(), Error>>,
        read: impl FnOnce(&mut Sqlite) -> Result<T, Error>,
    ) -> Result<T, Error> {
        let live = self.live.upgrade().ok_or_else(stale)?;
        let mut inner = live.lock().map_err(|_| Error::Storage(STOPPED.into()))?;
        if inner.closing {
            return Err(stale());
        }
        let store = inner.workspace.storage();
        self.progress.goes_on()?;
        let Some(apply) = apply else {
            return read(store.disk()?);
        };
        store.begin_trial()?;
        let result = apply(self, store).and_then(|()| read(store.disk()?));
        store.end_trial(false)?;
        result
    }

    fn apply(&self, store: &mut Replica) -> Result<(), Error> {
        let starts = |batch: &Batch| {
            batch.action.is_none()
                && batch.index.is_empty()
                && matches!(
                    batch.writes.as_slice(),
                    [Write::Keep {
                        kind: KeptKind::Start,
                        value: Some(_),
                        ..
                    }]
                )
        };
        let mut index = Vec::new();
        let together = |a: &Batch, b: &Batch| {
            (a.action.is_some() && b.action.is_some()) || (starts(a) && starts(b))
        };
        for group in self.batches.chunk_by(together) {
            self.progress.goes_on()?;
            for batch in group {
                index.extend_from_slice(&batch.index);
            }
            if group[0].action.is_some() {
                let commits: Vec<_> = group
                    .iter()
                    .map(|batch| Commit {
                        action: batch.action.as_ref().expect("group of Actions"),
                        writes: batch.writes.clone(),
                        index: Vec::new(),
                        redact: Vec::new(),
                    })
                    .collect();
                match store {
                    Replica::Disk(disk) => disk.commit_group(&commits)?,
                    _ => {
                        for commit in commits {
                            store.commit(&commit)?;
                        }
                    }
                }
            } else if let [batch] = group {
                store.write_indexed(&batch.writes, &[])?;
            } else {
                let writes: Vec<_> = group
                    .iter()
                    .flat_map(|b| b.writes.iter().cloned())
                    .collect();
                store.write_indexed(&writes, &[])?;
            }
        }
        if !index.is_empty() {
            store.write_indexed(&[], &index)?;
        }
        self.progress.goes_on()
    }

    pub(crate) fn publish(&self, store: &mut Replica) -> Result<HashSet<Document>, Error> {
        self.progress.goes_on()?;
        if self.trial.is_some() {
            return Err(Error::NotAllowed);
        }
        let changed = self.writes().filter_map(Write::document).cloned().collect();
        if !self.batches.is_empty() {
            store.begin_trial()?;
            let result = self.apply(store);
            store.end_trial(result.is_ok())?;
            result?;
        }
        Ok(changed)
    }
}
