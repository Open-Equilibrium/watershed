use std::collections::{HashMap, HashSet};

use liquid_core::{BlockId, Changed, PageId, read_set_touched};

use crate::api::workspace::{BridgeChange, BridgeResource};

type Deliver = Box<dyn FnMut(BridgeChange) -> bool + Send>;

pub(crate) type Results = Box<dyn FnMut(Result<String, String>) -> bool + Send>;

pub(crate) struct AppQuery {
    pub(crate) page: PageId,
    pub(crate) block: BlockId,
    pub(crate) query: String,
    pub(crate) reads: Vec<BlockId>,
    pub(crate) deliver: Results,
}

#[derive(Default)]
pub(crate) struct Subscriptions {
    open: HashMap<i64, (BridgeResource, Deliver)>,
    queries: HashMap<i64, AppQuery>,
    closed: HashSet<i64>,
    ended: HashSet<i64>,
    seqs: HashMap<BridgeResource, i64>,
}

impl Subscriptions {
    pub(crate) fn follow(
        &mut self,
        subscription: i64,
        resource: Result<BridgeResource, String>,
        mut deliver: Deliver,
    ) -> Result<(), String> {
        let resource = match resource {
            Ok(resource) => resource,
            Err(error) => {
                if !self.closed.remove(&subscription) {
                    self.ended.insert(subscription);
                }
                return Err(error);
            }
        };
        if self.closed.remove(&subscription) {
            return Ok(());
        }
        if self.is_open(subscription) {
            return Err(format!("subscription {subscription} is already open"));
        }
        let seq = self.seqs.get(&resource).copied().unwrap_or_default();
        let current = BridgeChange {
            resource: resource.clone(),
            seq,
        };
        if deliver(current) {
            self.open.insert(subscription, (resource, deliver));
        } else {
            self.ended.insert(subscription);
        }
        Ok(())
    }

    pub(crate) fn close(&mut self, subscription: i64) -> Option<BridgeResource> {
        match self.open.remove(&subscription) {
            Some((resource, _)) => Some(resource),
            None if self.ended.remove(&subscription) => None,
            None => {
                self.closed.insert(subscription);
                None
            }
        }
    }

    pub(crate) fn notify(&mut self, resource: BridgeResource) -> Vec<BridgeResource> {
        let tree = resource.tree();
        let seq = self.seqs.entry(tree.clone()).or_default();
        *seq += 1;
        let change = BridgeChange {
            resource,
            seq: *seq,
        };
        let mut gone = Vec::new();
        for (id, (followed, deliver)) in &mut self.open {
            if *followed == tree && !deliver(change.clone()) {
                gone.push(*id);
            }
        }
        gone.into_iter()
            .filter_map(|id| {
                let (resource, _) = self.open.remove(&id)?;
                self.ended.insert(id);
                Some(resource)
            })
            .collect()
    }

    pub(crate) fn is_open(&self, subscription: i64) -> bool {
        self.open.contains_key(&subscription) || self.queries.contains_key(&subscription)
    }

    pub(crate) fn take_closed(&mut self, subscription: i64) -> bool {
        self.closed.remove(&subscription)
    }

    pub(crate) fn keep_query(&mut self, subscription: i64, query: AppQuery) {
        self.queries.insert(subscription, query);
    }

    pub(crate) fn take_query(&mut self, subscription: i64) -> Option<AppQuery> {
        self.queries.remove(&subscription)
    }

    pub(crate) fn end(&mut self, subscription: i64) {
        self.ended.insert(subscription);
    }

    pub(crate) fn due(&self, changed: &[Changed]) -> Vec<i64> {
        self.queries
            .iter()
            .filter(|(_, query)| {
                read_set_touched(&query.reads, changed)
                    || changed.contains(&Changed::Block(query.page.clone(), query.block.clone()))
            })
            .map(|(subscription, _)| *subscription)
            .collect()
    }

    pub(crate) fn follows(&self, page: &PageId) -> bool {
        self.open
            .values()
            .any(|(other, _)| other.page() == Some(page.as_str()))
            || self.queries.values().any(|query| query.page == *page)
    }

    pub(crate) fn follows_table(&self, table: &BlockId) -> bool {
        self.open
            .values()
            .any(|(other, _)| other.table() == Some(table.as_str()))
            || self
                .queries
                .values()
                .any(|query| query.reads.contains(table))
    }

    pub(crate) fn follows_app(&self, block: &BlockId) -> bool {
        self.queries.values().any(|query| query.block == *block)
    }

    #[cfg(test)]
    pub(crate) fn lifecycle_markers(&self) -> usize {
        self.closed.len() + self.ended.len()
    }
}
