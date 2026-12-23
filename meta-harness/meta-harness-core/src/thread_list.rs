use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};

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

impl ThreadList {
    pub fn revision(&self) -> Option<String> {
        self.revision.clone()
    }

    pub fn news(&mut self, now: Vec<HostThread>, since: Option<&str>) -> ThreadNews {
        let partial = since.is_some() && since == self.revision.as_deref();
        let before = std::mem::take(&mut self.threads);
        let mut before: HashMap<&str, &HostThread> = before
            .iter()
            .filter(|_| partial)
            .map(|listed| (listed.thread.id.as_str(), listed))
            .collect();
        let threads = now
            .iter()
            .filter(|listed| before.remove(listed.thread.id.as_str()) != Some(*listed))
            .cloned()
            .collect();
        let removed = before.into_keys().map(str::to_owned).collect();
        let revision = crate::t3::fresh_id("threads");
        self.revision = Some(revision.clone());
        self.threads = now;
        ThreadNews {
            revision,
            partial,
            threads,
            removed,
        }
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
