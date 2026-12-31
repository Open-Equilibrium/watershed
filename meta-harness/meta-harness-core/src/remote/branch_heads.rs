use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use futures_util::{StreamExt, stream};
use tokio::sync::{OnceCell, Semaphore};

use crate::util::lock;
use crate::{PullRequestDetail, PullRequestSummary};

const READS: usize = 4;

struct Seen {
    head: String,
    updated: String,
    matches: Arc<OnceCell<Option<bool>>>,
}

pub(crate) struct BranchHeads {
    seen: Mutex<HashMap<(String, String, u64), Seen>>,
    slots: Semaphore,
}

impl Default for BranchHeads {
    fn default() -> Self {
        Self {
            seen: Mutex::default(),
            slots: Semaphore::new(READS),
        }
    }
}

impl BranchHeads {
    pub(crate) fn apply(&self, pulls: &mut crate::BranchPullRequests) {
        let seen = lock(&self.seen);
        pulls.pull_requests.retain(|pull| {
            let Some(old) = seen.get(&Self::key(pull)) else {
                return true;
            };
            old.updated != pull.updated
                || old.head != *pull.head
                || old.matches.get() != Some(&Some(false))
        });
    }

    fn key(pull: &PullRequestSummary) -> (String, String, u64) {
        (
            pull.url.clone(),
            pull.repository.to_lowercase(),
            pull.number,
        )
    }

    fn cached(&self, pull: &PullRequestSummary) -> Arc<OnceCell<Option<bool>>> {
        let mut seen = lock(&self.seen);
        let key = Self::key(pull);
        if let Some(old) = seen.get(&key)
            && old.updated == pull.updated
            && old.head == *pull.head
        {
            return old.matches.clone();
        }
        let matches = Arc::<OnceCell<Option<bool>>>::default();
        seen.insert(
            key,
            Seen {
                head: pull.head.to_string(),
                updated: pull.updated.clone(),
                matches: matches.clone(),
            },
        );
        matches
    }

    pub(crate) async fn verified<F: Future<Output = Result<PullRequestDetail, String>>>(
        &self,
        candidates: Vec<PullRequestSummary>,
        read: impl Fn(u64) -> F,
    ) -> Vec<PullRequestSummary> {
        let check = |pull: PullRequestSummary| {
            let read = &read;
            async move {
                let found = self.cached(&pull);
                let matches = found
                    .get_or_try_init(|| async {
                        let _slot = self.slots.acquire().await.expect("branch reads stay open");
                        let detail = read(pull.number).await?;
                        Ok::<_, String>(detail.head_repository.map(|head| {
                            detail.head == *pull.head && head.eq_ignore_ascii_case(&pull.repository)
                        }))
                    })
                    .await;
                matches.is_ok_and(|yes| *yes == Some(true)).then_some(pull)
            }
        };
        stream::iter(candidates)
            .map(check)
            .buffered(READS)
            .filter_map(std::future::ready)
            .collect()
            .await
    }
}
