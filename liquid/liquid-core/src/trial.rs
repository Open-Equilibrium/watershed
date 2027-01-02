use std::collections::HashMap;

use crate::store::Store;
use crate::{Error, Workspace};

impl<S: Store> Workspace<S> {
    pub(crate) fn trying<T>(
        &mut self,
        run: impl FnOnce(&mut Self) -> Result<(T, bool), Error>,
    ) -> Result<T, Error> {
        let heads = self.docs.iter_mut();
        let heads = heads.map(|(document, loaded)| (document.clone(), loaded.doc.get_heads()));
        let heads: HashMap<_, _> = heads.collect();
        let (replica, waiting) = (self.replica.clone(), self.files_waiting.clone());
        let written = self.writers.len();
        self.store.begin_trial()?;
        let tried = run(self);
        let keeps = matches!(tried, Ok((_, true)));
        let ended = self.store.end_trial(keeps);
        if !keeps || ended.is_err() {
            self.writers.truncate(written);
            self.checked = None;
            self.rollback();
            self.docs.retain(|document, loaded| {
                heads
                    .get(document)
                    .is_some_and(|heads| loaded.doc.get_heads() == *heads)
            });
            (self.replica, self.files_waiting) = (replica, waiting);
            self.commented = None;
            self.joined.clear();
            self.reviewed.invalidate();
            self.changes += 1;
        }
        let (found, _) = tried?;
        ended.map(|()| found)
    }
}
