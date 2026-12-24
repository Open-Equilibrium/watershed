use std::collections::HashSet;
use std::sync::{Arc, Mutex};

use serde_json::{Value, json};
use tokio::sync::watch;
use tokio::task::JoinHandle;

use super::State;
use super::activity::{root_failure, session_error};
use super::setup::{HeldSetup, WorktreeSetup};
use super::stream::refresh;
use crate::t3::{Client, Pause, Projection, millis};
use crate::util::lock;

const LARGE_HISTORY: u64 = 200_000;
const CACHE_LIFETIME_MS: u64 = 70 * 60_000;

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct PromptSuggestion {
    pub run: String,
    pub text: String,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
pub struct CompactFirst {
    pub tokens: u64,
    pub from_ms: u64,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct ThreadFailure {
    pub message: String,
    pub detail: Option<String>,
    pub source: String,
}

type Compactable = Option<(String, CompactFirst)>;

#[derive(Default)]
pub(super) struct Around {
    suggestion: Value,
    setup: HeldSetup,
    compactable: watch::Sender<Compactable>,
    compacts_for: Option<String>,
    compacting: bool,
}

impl Around {
    pub fn holds_setup(&self) -> bool {
        !self.setup.is_empty()
    }

    pub fn weigh(&mut self, projection: &Projection) {
        let now = compactable(projection);
        self.compacting &= !busy(projection);
        self.compactable.send_if_modified(|last| {
            let changed = *last != now;
            *last = now;
            changed
        });
    }

    pub fn compact_first(&self, projection: &Projection) -> Option<CompactFirst> {
        let (instance, first) = compactable(projection)?;
        (!self.compacting && self.compacts_for.as_ref() == Some(&instance)).then_some(first)
    }

    pub fn take_compaction(&mut self, projection: &Projection) -> bool {
        let free = !self.compacting && !busy(projection);
        self.compacting |= free;
        free
    }

    pub fn return_compaction(&mut self) {
        self.compacting = false;
    }

    pub fn suggestion(&self, projection: &Projection) -> Option<PromptSuggestion> {
        let run = self.suggestion["runId"].as_str()?;
        let latest = projection
            .runs
            .iter()
            .filter(|run| run["status"] != "rolled_back" && !withdrawn(run))
            .max_by_key(|run| run["ordinal"].as_u64())?;
        (latest["id"] == run && latest["status"] == "completed").then(|| PromptSuggestion {
            run: run.to_owned(),
            text: self.suggestion["text"]
                .as_str()
                .unwrap_or_default()
                .to_owned(),
        })
    }

    pub fn setup(&self, projection: &Projection) -> Option<WorktreeSetup> {
        self.setup.shown(projection)
    }
}

fn withdrawn(run: &Value) -> bool {
    run["status"] == "cancelled" && run["startedAt"].is_null()
}

fn busy(projection: &Projection) -> bool {
    let live = ["queued", "preparing", "starting", "running", "waiting"];
    projection.runs.iter().any(|run| {
        run["status"]
            .as_str()
            .is_some_and(|status| live.contains(&status))
    })
}

fn compactable(projection: &Projection) -> Compactable {
    let thread = &projection.thread;
    let instance = thread["modelSelection"]["instanceId"].as_str()?;
    if busy(projection) {
        return None;
    }
    let first = history(projection)?;
    if first.tokens < LARGE_HISTORY {
        return None;
    }
    let asking = projection
        .runtime_requests
        .iter()
        .any(|request| request["status"] == "pending");
    let elsewhere = provider_thread(projection)
        .and_then(|owner| owner["providerInstanceId"].as_str())
        .is_some_and(|owner| owner != instance);
    let spoken = projection
        .inherited
        .iter()
        .chain(&projection.turn_items)
        .filter(|item| item["type"] == "user_message")
        .chain(
            projection
                .messages
                .iter()
                .filter(|told| told["role"] == "user"),
        )
        .filter(|item| projection.visible(item))
        .any(|item| {
            let text = item["text"].as_str().unwrap_or_default().trim();
            !text.eq_ignore_ascii_case("/compact")
                || item["attachments"]
                    .as_array()
                    .is_some_and(|files| !files.is_empty())
        });
    let ready = !asking && !elsewhere && spoken && !kept_for_good(projection);
    ready.then(|| (instance.to_owned(), first))
}

fn kept_for_good(projection: &Projection) -> bool {
    projection
        .runtime_requests
        .iter()
        .filter(|request| request["kind"] == "user_input" && request["status"] == "resolved")
        .filter_map(|request| request["answers"].as_object())
        .flatten()
        .any(|(question, answer)| {
            question.starts_with("This session is ")
                && question.ends_with(" tokens. Compact it before continuing?")
                && answer == "Don't ask again"
        })
}

fn provider_thread(projection: &Projection) -> Option<&Value> {
    let active = &projection.thread["activeProviderThreadId"];
    projection
        .provider_threads
        .iter()
        .find(|owner| !active.is_null() && owner["id"] == *active)
}

fn history(projection: &Projection) -> Option<CompactFirst> {
    let owner = provider_thread(projection);
    let active = &projection.thread["activeProviderThreadId"];
    let rolled_back: HashSet<&str> = projection
        .runs
        .iter()
        .filter(|run| run["status"] == "rolled_back")
        .filter_map(|run| run["id"].as_str())
        .collect();
    let within = |ids: &HashSet<&str>, id: &Value| id.as_str().is_some_and(|id| ids.contains(id));
    let dropped: HashSet<&str> = projection
        .attempts
        .iter()
        .filter(|attempt| within(&rolled_back, &attempt["runId"]))
        .filter_map(|attempt| attempt["id"].as_str())
        .collect();
    let usage = projection
        .provider_turns
        .iter()
        .filter(|turn| {
            turn["providerThreadId"] == *active && !within(&dropped, &turn["runAttemptId"])
        })
        .map(|turn| &turn["tokenUsage"])
        .filter(|usage| usage.is_object())
        .max_by_key(|usage| millis(&usage["updatedAt"]));
    let lifetime = usage
        .and_then(|usage| usage["promptCacheTtlMs"].as_u64())
        .unwrap_or(CACHE_LIFETIME_MS);
    let (tokens, at) = match (usage, owner) {
        (Some(usage), _) => (&usage["usedTokens"], millis(&usage["updatedAt"])),
        (None, Some(owner)) if owner["contextUsage"].is_object() => (
            &owner["contextUsage"]["usedTokens"],
            millis(&owner["updatedAt"]),
        ),
        _ => (&Value::Null, None),
    };
    let compaction = projection
        .turn_items
        .iter()
        .rfind(|item| {
            item["type"] == "compaction"
                && item["status"] == "completed"
                && !within(&rolled_back, &item["runId"])
                && (item["providerThreadId"].is_null()
                    || active.is_null()
                    || item["providerThreadId"] == *active)
        })
        .and_then(|item| {
            let at = millis(&item["completedAt"]).or_else(|| millis(&item["updatedAt"]));
            Some((&item["afterTokenCount"], at?))
        })
        .filter(|(_, compacted)| Some(*compacted) > at);
    let (tokens, at) = compaction.map_or((tokens, at), |(tokens, at)| (tokens, Some(at)));
    Some(CompactFirst {
        tokens: tokens.as_u64()?,
        from_ms: at?.saturating_add(lifetime),
    })
}

fn compacts_idle(config: &Value, instance: &str) -> bool {
    let settings = &config["settings"];
    let own = settings["providerInstances"][instance]["config"]["idleCompaction"].as_str();
    let mode = own
        .filter(|mode| *mode != "default")
        .or_else(|| settings["idleCompaction"].as_str())
        .or_else(|| settings["compactIdleThreads"].as_str());
    mode != Some("off")
        && crate::host::each(&config["providers"]).any(|provider| {
            provider["instanceId"] == instance
                && provider["driver"] == "claudeAgent"
                && crate::host::each(&provider["slashCommands"])
                    .any(|command| command["name"] == "compact")
        })
}

pub(super) fn failure(projection: &Projection) -> Option<ThreadFailure> {
    let latest = projection
        .runs
        .iter()
        .filter(|run| run["status"] != "queued" && !withdrawn(run))
        .max_by_key(|run| run["ordinal"].as_u64())?;
    let failed = (latest["status"] == "failed")
        .then(|| root_failure(projection, latest))
        .flatten();
    let session = session_error(projection).as_str();
    let raw = session.or_else(|| failed?["failure"]["message"].as_str())?;
    let ended = |record: &Value| {
        let at = record["completedAt"].as_str().unwrap_or_default();
        format!("{}@{at}", record["id"].as_str().unwrap_or_default())
    };
    let source = match failed.filter(|item| item["failure"]["message"] == raw) {
        Some(item) => ended(item),
        None => projection
            .runs
            .iter()
            .filter(|run| run["status"] == "failed" || run["status"] == "completed")
            .max_by_key(|run| run["ordinal"].as_u64())
            .map(ended)
            .unwrap_or_default(),
    };
    let told = serde_json::from_str::<Value>(raw)
        .ok()
        .and_then(|payload| payload["error"]["message"].as_str().map(str::to_owned))
        .filter(|message| !message.trim().is_empty());
    Some(ThreadFailure {
        detail: told.is_some().then(|| raw.to_owned()),
        message: told.unwrap_or_else(|| raw.to_owned()),
        source,
    })
}

async fn read_config(client: Client, state: Arc<Mutex<State>>) {
    let mut compactable = {
        let state = &mut *lock(&state);
        state.around.weigh(&state.projection);
        state.around.compactable.subscribe()
    };
    compactable.mark_changed();
    let mut pause = Pause::default();
    let mut failed = false;
    loop {
        tokio::select! {
            changed = compactable.changed() => if changed.is_err() {
                return;
            },
            () = pause.wait(), if failed => {}
        }
        let asked = compactable.borrow_and_update().clone();
        failed = false;
        let Some((instance, _)) = asked else { continue };
        let Ok(config) = client.call("server.getConfig", json!({})).await else {
            failed = true;
            continue;
        };
        pause = Pause::default();
        let mut state = lock(&state);
        state.around.compacts_for = compacts_idle(&config, &instance).then_some(instance);
        refresh(&mut state);
    }
}

pub(super) fn attend(client: Client, id: String, state: Arc<Mutex<State>>) -> JoinHandle<()> {
    tokio::spawn(async move {
        let suggestions = client.follow(
            "orchestration.subscribePromptSuggestion",
            json!({"threadId": id}),
            |suggestion| {
                let mut state = lock(&state);
                state.around.suggestion = suggestion;
                refresh(&mut state);
            },
        );
        let setups = client.follow(
            "subscribeWorktreeSetup",
            json!({"threadId": id, "includeProjectCheck": true}),
            |setup| {
                let mut state = lock(&state);
                state.around.setup.take_in(setup);
                refresh(&mut state);
            },
        );
        tokio::join!(
            suggestions,
            setups,
            read_config(client.clone(), state.clone())
        );
    })
}
