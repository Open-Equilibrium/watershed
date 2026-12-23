use std::cmp::Reverse;
use std::collections::{HashMap, HashSet, VecDeque};

use serde::{Deserialize, Serialize};

use crate::HostThread;

#[derive(Serialize, Deserialize, Debug, Clone, Default)]
#[serde(default)]
pub(crate) struct ThreadNews {
    pub revision: String,
    pub partial: bool,
    pub threads: Vec<HostThread>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub removed: Vec<String>,
}

#[derive(Default)]
pub(crate) struct ThreadList {
    revision: Option<String>,
    threads: Vec<HostThread>,
}

pub(crate) fn in_order(threads: &mut [HostThread]) {
    threads.sort_by(|a, b| {
        let key = |listed: &HostThread| Reverse(listed.thread.updated_ms);
        let ids = || a.thread.id.cmp(&b.thread.id);
        key(a).cmp(&key(b)).then_with(ids)
    });
}

const REMOVED: usize = 1024;

pub(crate) struct ThreadLedger {
    ledger: String,
    revision: u64,
    threads: HashMap<String, (u64, HostThread)>,
    removed: VecDeque<(u64, String)>,
    covers: u64,
}

impl Default for ThreadLedger {
    fn default() -> Self {
        Self {
            ledger: crate::t3::fresh_id("threads"),
            revision: 0,
            threads: HashMap::new(),
            removed: VecDeque::new(),
            covers: 0,
        }
    }
}

impl ThreadLedger {
    pub fn news(&mut self, now: Vec<HostThread>, since: Option<&str>) -> ThreadNews {
        self.record(&now);
        let since = since.and_then(|since| self.at(since));
        let after = |at: u64| since.is_none_or(|since| at > since);
        let threads = now
            .into_iter()
            .filter(|listed| after(self.threads[&listed.thread.id].0))
            .collect();
        let removed = self
            .removed
            .iter()
            .filter(|(at, id)| {
                since.is_some_and(|since| *at > since) && !self.threads.contains_key(id)
            })
            .map(|(_, id)| id.clone())
            .collect();
        ThreadNews {
            revision: format!("{}:{}", self.ledger, self.revision),
            partial: since.is_some(),
            threads,
            removed,
        }
    }

    fn at(&self, revision: &str) -> Option<u64> {
        let (ledger, at) = revision.split_once(':')?;
        let at = at.parse().ok()?;
        (ledger == self.ledger && (self.covers..=self.revision).contains(&at)).then_some(at)
    }

    fn record(&mut self, now: &[HostThread]) {
        let next = self.revision + 1;
        let mut before = std::mem::take(&mut self.threads);
        for listed in now {
            let id = &listed.thread.id;
            let entry = match before.remove(id) {
                Some(entry) if entry.1 == *listed => entry,
                _ => {
                    self.revision = next;
                    (next, listed.clone())
                }
            };
            self.threads.insert(id.clone(), entry);
        }
        for id in before.into_keys() {
            self.revision = next;
            self.removed.push_back((next, id));
        }
        while self.removed.len() > REMOVED {
            self.covers = self.removed.pop_front().map_or(0, |(at, _)| at);
        }
    }
}

impl ThreadList {
    pub fn revision(&self) -> Option<String> {
        self.revision.clone()
    }

    pub fn take(&mut self, news: ThreadNews) -> Vec<HostThread> {
        if news.partial {
            let gone: HashSet<&str> = news
                .threads
                .iter()
                .map(|listed| listed.thread.id.as_str())
                .chain(news.removed.iter().map(String::as_str))
                .collect();
            self.threads
                .retain(|listed| !gone.contains(listed.thread.id.as_str()));
            self.threads.extend(news.threads);
            in_order(&mut self.threads);
        } else {
            self.threads = news.threads;
        }
        self.revision = Some(news.revision);
        self.threads.clone()
    }
}
