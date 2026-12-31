use super::{Shared, agents::RETRY, liquid};
use crate::MissingRoutines;
use futures_util::future::BoxFuture;
use serde_json::Value;
use std::collections::{HashMap, HashSet};

pub(super) struct Missing<'a> {
    shared: &'a Shared,
    there: HashMap<String, bool>,
    asked: Vec<String>,
    asking: Option<BoxFuture<'a, HashSet<String>>>,
    outdated: bool,
}

impl<'a> Missing<'a> {
    pub(super) fn new(shared: &'a Shared) -> Self {
        Self {
            shared,
            there: HashMap::new(),
            asked: Vec::new(),
            asking: None,
            outdated: false,
        }
    }

    pub(super) fn relist(&mut self) {
        self.there.clear();
        self.outdated = true;
    }

    pub(super) async fn answered(&mut self) {
        let Some(asking) = &mut self.asking else {
            return std::future::pending().await;
        };
        let found = asking.await;
        self.asking = None;
        for thread in std::mem::take(&mut self.asked) {
            let there = found.contains(&thread);
            if !(there && self.outdated) {
                self.there.insert(thread, there);
            }
        }
    }

    pub(super) fn routines(&mut self, owned: &Value) -> Result<Vec<MissingRoutines>, String> {
        let mut missing = Vec::new();
        let mut unknown = Vec::new();
        for agent in liquid::incomplete(self.shared, owned)? {
            let unfinished = agent.previous.is_some();
            if !unfinished {
                match self.there.get(&agent.thread) {
                    Some(true) => continue,
                    Some(false) => {}
                    None => unknown.push(agent.thread),
                }
            }
            missing.push(MissingRoutines {
                agent: agent.id,
                title: agent.title.into(),
                unfinished,
            });
        }
        if self.asking.is_none() && !unknown.is_empty() {
            self.outdated = false;
            self.asked.clone_from(&unknown);
            self.asking = Some(Box::pin(there(self.shared, unknown)));
        }
        Ok(missing)
    }
}

async fn there(shared: &Shared, threads: Vec<String>) -> HashSet<String> {
    let ids: Vec<&str> = threads.iter().map(String::as_str).collect();
    loop {
        match crate::host::existing_threads(&shared.host.client, &ids).await {
            Ok(found) => return found,
            Err(error) => {
                eprintln!("meta: the threads of missing Automations are not checked: {error}");
                tokio::time::sleep(RETRY).await;
            }
        }
    }
}
