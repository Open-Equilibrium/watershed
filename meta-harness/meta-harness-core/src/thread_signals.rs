use std::collections::HashMap;

use serde_json::Value;

use crate::git::text;
use crate::host::each;
use crate::t3::millis;
use crate::thread_state::{self, Asks};

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Default, PartialEq, Eq)]
#[serde(default, rename_all = "camelCase")]
pub struct Signals {
    pub child: bool,
    pub subagents: u32,
    pub terminals: u32,
    pub issues: Vec<LinkedIssue>,
    pub request: Option<String>,
    pub run: Option<String>,
    pub failed_run: bool,
    pub finished_ms: Option<u64>,
    pub quiet: bool,
    pub background_wake: bool,
    pub auto_settle_off: bool,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct LinkedIssue {
    pub display_key: String,
    pub title: String,
    pub url: String,
}

pub(crate) fn child(thread: &Value) -> bool {
    let lineage = &thread["lineage"];
    lineage["relationshipToParent"] == "subagent"
        || lineage["sideChat"] == true
        || lineage["workflowStep"] == true
}

pub(crate) fn of(thread: &Value) -> Signals {
    let tasks = &thread["pendingBackgroundTasks"];
    let own = thread_state::asks(thread).is_some();
    let background_wake = thread["latestRunBackgroundWake"] == true;
    let monitored = background_wake && each(tasks).any(|task| task["kind"] == "monitor");
    let finished = matches!(thread["status"].as_str(), Some("idle" | "completed"))
        && !monitored
        && !thread_state::held_by_background_work(thread);
    Signals {
        child: child(thread),
        subagents: thread["runningSubagentCount"]
            .as_u64()
            .map_or_else(
                || {
                    u32::try_from(
                        each(tasks)
                            .filter(|task| task["kind"] == "subagent")
                            .count(),
                    )
                },
                u32::try_from,
            )
            .unwrap_or(u32::MAX),
        terminals: 0,
        issues: each(&thread["issues"])
            .map(|issue| LinkedIssue {
                display_key: text(&issue["displayKey"]),
                title: text(&issue["title"]),
                url: text(&issue["url"]),
            })
            .collect(),
        request: own
            .then(|| {
                thread["pendingRuntimeRequest"]["id"]
                    .as_str()
                    .map(str::to_owned)
            })
            .flatten(),
        run: thread["latestRunId"].as_str().map(str::to_owned),
        failed_run: thread["status"] == "failed",
        finished_ms: finished
            .then(|| millis(&thread["latestRunCompletedAt"]))
            .flatten(),
        quiet: thread["latestRunStopRequested"] == true || thread["latestRunQuiet"] == true,
        background_wake,
        auto_settle_off: !thread["autoSettleDisabledAt"].is_null(),
    }
}

pub(crate) fn asks_of_children(threads: &Value) -> HashMap<&str, Asks> {
    let parents: HashMap<&str, &str> = each(threads)
        .filter(|thread| child(thread))
        .filter_map(|thread| {
            Some((
                thread["id"].as_str()?,
                thread["lineage"]["parentThreadId"].as_str()?,
            ))
        })
        .collect();
    let mut asked = HashMap::new();
    for thread in each(threads) {
        let (Some(asks), Some(mut at)) = (thread_state::asks(thread), thread["id"].as_str()) else {
            continue;
        };
        for _ in 0..parents.len() {
            let Some(parent) = parents.get(at) else {
                break;
            };
            at = parent;
            let known = asked.entry(at).or_insert(asks);
            *known = (*known).max(asks);
        }
    }
    asked
}

pub(crate) fn running_terminals(metadata: Option<&Value>) -> HashMap<String, u32> {
    let mut running = HashMap::new();
    for terminal in each(metadata.map_or(&Value::Null, |event| &event["terminals"])) {
        if terminal["hasRunningSubprocess"] == true {
            *running.entry(text(&terminal["threadId"])).or_default() += 1;
        }
    }
    running
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_finished_run_signals_once_no_work_holds_it() {
        let done = "2026-12-01T12:00:00Z";
        for (extra, finished) in [
            (json!({}), true),
            (json!({"status": "interrupted"}), false),
            (
                json!({"pendingBackgroundTasks": [{"kind": "subagent"}]}),
                false,
            ),
            (
                json!({"pendingBackgroundTasks": [{"kind": "monitor"}]}),
                true,
            ),
            (
                json!({"latestRunBackgroundWake": true, "pendingBackgroundTasks": [{"kind": "monitor"}]}),
                false,
            ),
        ] {
            let mut thread = json!({"id": "t", "status": "idle", "latestRunCompletedAt": done});
            for (key, value) in extra.as_object().into_iter().flatten() {
                thread[key] = value.clone();
            }
            assert_eq!(of(&thread).finished_ms.is_some(), finished, "{extra}");
        }
    }

    #[test]
    fn a_child_threads_request_reaches_every_thread_above_it() {
        let under = |id: &str, parent: &str, request: Option<&str>| {
            json!({"id": id, "lineage": {"parentThreadId": parent, "relationshipToParent": "subagent"},
                "pendingRuntimeRequest": request.map(|kind| json!({"kind": kind}))})
        };
        let threads = json!([
            json!({"id": "root", "lineage": {}}),
            under("one", "root", Some("user_input")),
            under("two", "one", Some("command")),
            json!({"id": "fork", "lineage": {"parentThreadId": "root", "relationshipToParent": "fork"},
                "pendingRuntimeRequest": {"kind": "command"}}),
        ]);
        let asked = asks_of_children(&threads);
        assert_eq!(asked.get("root"), Some(&Asks::Approval));
        assert_eq!(asked.get("one"), Some(&Asks::Approval));
        assert_eq!(asked.len(), 2);
    }
}
