use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::Arc;

use liquid_core::{AppCall, BlockId, Changed, PageId, SourceId, read_set_touched};
use serde_json::Value;

use crate::api::workspace::{BridgeChange, BridgeResource, BridgeResourceKind};
use crate::stream::Credit;

type Deliver = Box<dyn FnMut(BridgeChange) -> bool + Send>;

pub(crate) type Delivery<T> = Box<dyn FnMut(T) -> bool + Send>;

pub(crate) type Results = Delivery<Outcome>;

type Outcome = Result<String, String>;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum ViewOutcome {
    Tree(Arc<Value>),
    Refused(String),
    Crashed(String),
}

const WINDOW: u64 = 1;

pub(crate) type Settled = (Option<Vec<BlockId>>, Result<String, String>);

pub(crate) struct Rerun {
    pub(crate) subscription: i64,
    pub(crate) page: PageId,
    pub(crate) block: BlockId,
    pub(crate) query: String,
    pub(crate) args: Value,
    pub(crate) call: AppCall,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Run {
    Idle,
    Queued,
    Running { again: bool },
}

pub(crate) struct Latest<T> {
    deliver: Delivery<T>,
    credit: Credit,
    sent: u64,
    sent_value: Option<T>,
    pending: Option<T>,
}

impl<T: Clone + PartialEq> Latest<T> {
    pub(crate) fn new(deliver: Delivery<T>) -> Self {
        Self {
            deliver,
            credit: Credit::default(),
            sent: 0,
            sent_value: None,
            pending: None,
        }
    }

    pub(crate) fn offer(&mut self, outcome: T) -> bool {
        self.pending = (self.sent_value.as_ref() != Some(&outcome)).then_some(outcome);
        self.flush()
    }

    pub(crate) fn waiting(&mut self) -> Option<T> {
        self.pending.take()
    }

    pub(crate) fn confirm(&mut self, applied: u64) -> bool {
        self.credit.confirm(applied);
        self.flush()
    }

    fn flush(&mut self) -> bool {
        if self.sent.saturating_sub(self.credit.applied()) >= WINDOW {
            return true;
        }
        let Some(outcome) = self.pending.take() else {
            return true;
        };
        self.sent += 1;
        self.sent_value = Some(outcome.clone());
        (self.deliver)(outcome)
    }
}

pub(crate) struct AppQuery {
    pub(crate) page: PageId,
    pub(crate) block: BlockId,
    pub(crate) query: String,
    pub(crate) args: Value,
    pub(crate) call: AppCall,
    pub(crate) reads: Vec<BlockId>,
    latest: Latest<Outcome>,
    run: Run,
}

impl AppQuery {
    pub(crate) fn new(
        page: PageId,
        block: BlockId,
        query: String,
        args: Value,
        call: AppCall,
        deliver: Results,
    ) -> Self {
        Self {
            page,
            block,
            query,
            args,
            call,
            reads: Vec::new(),
            latest: Latest::new(deliver),
            run: Run::Queued,
        }
    }
}

#[derive(Default)]
pub(crate) struct Subscriptions {
    open: HashMap<i64, (BridgeResource, Deliver)>,
    queries: HashMap<i64, AppQuery>,
    ready: VecDeque<i64>,
    pub(crate) running: HashSet<BlockId>,
    held: Vec<BlockId>,
    closed: HashSet<i64>,
    ended: HashSet<i64>,
    seqs: HashMap<BridgeResource, i64>,
    changes: u64,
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
        if deliver(self.standing(resource.clone())) {
            self.open.insert(subscription, (resource, deliver));
        } else {
            self.ended.insert(subscription);
        }
        Ok(())
    }

    pub(crate) fn standing(&self, resource: BridgeResource) -> BridgeChange {
        BridgeChange {
            seq: self.seqs.get(&resource).copied().unwrap_or_default(),
            resource,
        }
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
        self.changes += 1;
        let tree = resource.tree();
        let seq = self.seqs.entry(tree.clone()).or_default();
        *seq += 1;
        let change = BridgeChange {
            resource,
            seq: *seq,
        };
        let mut gone = Vec::new();
        for (id, (followed, deliver)) in &mut self.open {
            let all_tables = tree.kind == BridgeResourceKind::Table
                && followed.kind == tree.kind
                && followed.block.is_none();
            if (*followed == tree || all_tables) && !deliver(change.clone()) {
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

    pub(crate) fn follows_history(&self) -> bool {
        self.open
            .values()
            .any(|(resource, _)| resource.kind == BridgeResourceKind::History)
    }

    pub(crate) fn linked_from(&self) -> HashSet<BridgeResource> {
        let followed = self.open.values().map(|(resource, _)| resource);
        let footers = followed.filter(|resource| resource.kind == BridgeResourceKind::LinkedFrom);
        footers.cloned().collect()
    }

    pub(crate) fn changes(&self) -> u64 {
        self.changes
    }

    pub(crate) fn is_open(&self, subscription: i64) -> bool {
        self.open.contains_key(&subscription) || self.queries.contains_key(&subscription)
    }

    pub(crate) fn take_closed(&mut self, subscription: i64) -> bool {
        self.closed.remove(&subscription)
    }

    pub(crate) fn start_query(&mut self, subscription: i64, query: AppQuery) {
        self.queries.insert(subscription, query);
        self.ready.push_back(subscription);
    }

    pub(crate) fn take_query(&mut self, subscription: i64) -> Option<AppQuery> {
        self.queries.remove(&subscription)
    }

    pub(crate) fn schedule(&mut self, subscriptions: &[i64]) {
        for subscription in subscriptions {
            let Some(query) = self.queries.get_mut(subscription) else {
                continue;
            };
            match query.run {
                Run::Idle => {
                    query.run = Run::Queued;
                    self.ready.push_back(*subscription);
                }
                Run::Running { .. } => query.run = Run::Running { again: true },
                Run::Queued => {}
            }
        }
    }

    pub(crate) fn next_ready(&mut self) -> Option<Rerun> {
        while let Some(at) = self.ready.iter().position(|next| self.may_run(*next)) {
            let subscription = self.ready.remove(at)?;
            let Some(query) = self.queries.get_mut(&subscription) else {
                continue;
            };
            if query.run != Run::Queued {
                continue;
            }
            query.run = Run::Running { again: false };
            self.running.insert(query.block.clone());
            return Some(Rerun {
                subscription,
                page: query.page.clone(),
                block: query.block.clone(),
                query: query.query.clone(),
                args: query.args.clone(),
                call: query.call.clone(),
            });
        }
        None
    }

    pub(crate) fn has_ready(&self) -> bool {
        self.ready.iter().any(|next| self.may_run(*next))
    }

    fn may_run(&self, subscription: i64) -> bool {
        self.queries
            .get(&subscription)
            .is_none_or(|AppQuery { block, .. }| {
                !self.held.contains(block) && !self.running.contains(block)
            })
    }

    pub(crate) fn hold(&mut self, app: &BlockId) {
        self.held.push(app.clone());
    }

    pub(crate) fn release(&mut self, app: &BlockId) {
        if let Some(at) = self.held.iter().position(|held| held == app) {
            self.held.swap_remove(at);
        }
    }

    pub(crate) fn complete(&mut self, subscription: i64, (reads, outcome): Settled) {
        let Some(query) = self.queries.get_mut(&subscription) else {
            return;
        };
        if let Some(reads) = reads {
            query.reads = reads;
        }
        let kept = query.latest.offer(outcome);
        let again = query.run == Run::Running { again: true };
        if !kept {
            self.queries.remove(&subscription);
            self.ended.insert(subscription);
            return;
        }
        query.run = if again { Run::Queued } else { Run::Idle };
        if again {
            self.ready.push_back(subscription);
        }
    }

    pub(crate) fn confirm(&mut self, subscription: i64, applied: u64) -> Option<BlockId> {
        let query = self.queries.get_mut(&subscription)?;
        if query.latest.confirm(applied) {
            return None;
        }
        let block = self.queries.remove(&subscription)?.block;
        self.ended.insert(subscription);
        Some(block)
    }

    pub(crate) fn due(&self, changed: &[Changed]) -> Vec<i64> {
        self.queries
            .iter()
            .filter(|(_, query)| {
                matches!(query.run, Run::Running { .. })
                    || read_set_touched(&query.reads, changed)
                    || changed.contains(&Changed::Block(query.page.clone(), query.block.clone()))
                    || changed.contains(&Changed::App(query.block.clone()))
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

    pub(crate) fn follows_source(&self, source: &SourceId) -> bool {
        let mut open = self.open.values();
        open.any(|(other, _)| other.source() == Some(source.as_str()))
    }

    pub(crate) fn follows_app(&self, block: &BlockId) -> bool {
        self.queries.values().any(|query| query.block == *block)
    }
}
