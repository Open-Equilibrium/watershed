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
    pub side_chat_of: Option<String>,
    pub provider_subagent: bool,
    pub subagents: u32,
    pub terminals: u32,
    pub request: Option<String>,
    pub run: Option<String>,
    pub failed_run: bool,
    pub finished_ms: Option<u64>,
    pub quiet: bool,
    pub background_wake: bool,
    pub auto_settle_off: bool,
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
    let monitored = background_wake
        && each(tasks).any(|task| {
            task["kind"] == "monitor"
                && !task["taskId"]
                    .as_str()
                    .is_some_and(|id| id.starts_with("pull-request-watch:"))
        });
    let finished = matches!(thread["status"].as_str(), Some("idle" | "completed"))
        && !monitored
        && !thread_state::held_by_background_work(thread);
    Signals {
        child: child(thread),
        side_chat_of: (thread["lineage"]["sideChat"] == true)
            .then(|| {
                thread["lineage"]["parentThreadId"]
                    .as_str()
                    .map(str::to_owned)
            })
            .flatten(),
        provider_subagent: thread["lineage"]["relationshipToParent"] == "subagent"
            && thread["lineage"]["sideChat"] != true
            && thread["creationSource"] == "provider",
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
    let by_id: HashMap<&str, &Value> = each(threads)
        .filter_map(|thread| Some((thread["id"].as_str()?, thread)))
        .collect();
    let mut asked = HashMap::new();
    let mut tell = |parent, asks: Asks| {
        let known = asked.entry(parent).or_insert(asks);
        *known = (*known).max(asks);
    };
    for thread in each(threads) {
        let lineage = &thread["lineage"];
        let Some(mut above) = lineage["parentThreadId"].as_str() else {
            continue;
        };
        if lineage["sideChat"] == true {
            let waits = thread_state::waits_on_person(thread).then_some(Asks::Input);
            if let Some(asks) = thread_state::asks(thread).or(waits) {
                tell(above, asks);
            }
            continue;
        }
        let Some(asks) = subagent_asks(thread) else {
            continue;
        };
        if asks == Asks::Input
            && let Some(parent) = by_id.get(above)
            && let Some(at) = millis(&thread["pendingRuntimeRequest"]["createdAt"])
            && wake_is_pending(parent, at)
        {
            continue;
        }
        for _ in 0..by_id.len() {
            let parent = by_id.get(above);
            if asks == Asks::Input && parent.is_none_or(|parent| run_is_live(parent)) {
                break;
            }
            tell(above, asks);
            let next = parent
                .map(|parent| &parent["lineage"])
                .filter(|lineage| {
                    lineage["relationshipToParent"] == "subagent" || lineage["sideChat"] == true
                })
                .and_then(|lineage| lineage["parentThreadId"].as_str());
            let Some(next) = next else {
                break;
            };
            above = next;
        }
    }
    asked
}

fn subagent_asks(thread: &Value) -> Option<Asks> {
    if thread["lineage"]["relationshipToParent"] != "subagent"
        || thread["creationSource"] == "provider"
    {
        return None;
    }
    let person_only = thread["pendingRuntimeRequest"]["userOnly"] == true;
    let waits = thread_state::waits_on_person(thread);
    let asks = (run_is_live(thread) || person_only)
        .then(|| thread_state::asks(thread))
        .flatten()
        .or(waits.then_some(Asks::Input))?;
    Some(if asks == Asks::Input && (person_only || waits) {
        Asks::PersonOnly
    } else {
        asks
    })
}

fn run_is_live(thread: &Value) -> bool {
    match thread.get("activityRunStatus") {
        Some(status) => !status.is_null(),
        None => matches!(
            thread["status"].as_str(),
            Some("preparing" | "starting" | "running" | "waiting")
        ),
    }
}

fn wake_is_pending(parent: &Value, asked: u64) -> bool {
    let since = |field: &str| millis(&parent[field]).is_some_and(|at| at >= asked);
    let status = parent["status"].as_str();
    status == Some("queued")
        || !(since("latestRunRequestedAt")
            || matches!(status, Some("interrupted" | "cancelled")) && since("latestRunCompletedAt"))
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
            (
                json!({"latestRunBackgroundWake": true, "pendingBackgroundTasks":
                    [{"kind": "monitor", "taskId": "pull-request-watch:github.com/a/b#7"}]}),
                true,
            ),
            (
                json!({"pendingBackgroundTasks":
                    [{"kind": "monitor", "taskId": "pull-request-watch:github.com/a/b#7", "awaited": true}]}),
                false,
            ),
            (json!({"status": "queued"}), false),
        ] {
            let mut thread = json!({"id": "t", "status": "idle", "latestRunCompletedAt": done});
            for (key, value) in extra.as_object().into_iter().flatten() {
                thread[key] = value.clone();
            }
            assert_eq!(of(&thread).finished_ms.is_some(), finished, "{extra}");
        }
    }

    #[test]
    fn a_side_chat_names_the_thread_it_belongs_to() {
        for (side, expected) in [(true, Some("root")), (false, None)] {
            let thread = json!({"id": "one", "lineage":
                {"parentThreadId": "root", "relationshipToParent": "fork", "sideChat": side}});
            assert_eq!(of(&thread).side_chat_of.as_deref(), expected);
        }
    }

    #[test]
    fn only_a_providers_own_subagent_takes_no_messages() {
        for (side, source, expected) in [
            (false, "provider", true),
            (false, "mcp", false),
            (true, "provider", false),
        ] {
            let thread = json!({"id": "one", "creationSource": source, "lineage":
                {"parentThreadId": "root", "relationshipToParent": "subagent", "sideChat": side}});
            assert_eq!(of(&thread).provider_subagent, expected);
        }
    }

    #[test]
    fn a_child_threads_request_reaches_the_threads_above_it_as_in_t3_code() {
        let asked_at = "2026-12-01T12:00:00Z";
        let under = |id: &str, parent: &str, extra: Value| {
            let mut thread = json!({"id": id, "status": "running",
                "lineage": {"parentThreadId": parent, "relationshipToParent": "subagent"}});
            for (key, value) in extra.as_object().into_iter().flatten() {
                thread[key] = value.clone();
            }
            thread
        };
        let asks =
            |kind: &str| json!({"pendingRuntimeRequest": {"kind": kind, "createdAt": asked_at}});
        let answered = json!({"id": "root", "status": "idle", "lineage": {},
            "latestRunRequestedAt": "2026-12-01T12:01:00Z"});
        let live = json!({"id": "root", "status": "running", "lineage": {},
            "latestRunRequestedAt": "2026-12-01T12:01:00Z"});
        let told = |threads: Value| {
            let asked = asks_of_children(&threads);
            (asked.get("root").copied(), asked.get("one").copied())
        };
        let approval = Some(Asks::Approval);
        let input = Some(Asks::Input);
        for (what, threads, expected) in [
            (
                "an approval goes up the whole chain, past live threads",
                json!([
                    live,
                    under("one", "root", json!({})),
                    under("two", "one", asks("command"))
                ]),
                (approval, approval),
            ),
            (
                "a question goes to an idle thread",
                json!([answered, under("one", "root", asks("user_input"))]),
                (input, None),
            ),
            (
                "a live thread answers its child itself",
                json!([live, under("one", "root", asks("user_input"))]),
                (None, None),
            ),
            (
                "an idle thread is first woken to answer",
                json!([{"id": "root", "status": "idle", "lineage": {},
                    "latestRunRequestedAt": "2026-12-01T11:00:00Z"},
                    under("one", "root", asks("user_input"))]),
                (None, None),
            ),
            (
                "a question of a run that ended waits for nobody",
                json!([
                    answered,
                    under(
                        "one",
                        "root",
                        json!({"status": "completed",
                    "pendingRuntimeRequest": {"kind": "user_input", "createdAt": asked_at}})
                    )
                ]),
                (None, None),
            ),
            (
                "only the person can end this wait",
                json!([
                    live,
                    under(
                        "one",
                        "root",
                        json!({"status": "completed",
                    "pendingBackgroundTasks": [{"needsUserAction": true}]})
                    )
                ]),
                (Some(Asks::PersonOnly), None),
            ),
            (
                "a provider's own subagent asks on its parent",
                json!([
                    live,
                    under(
                        "one",
                        "root",
                        json!({"creationSource": "provider",
                    "pendingRuntimeRequest": {"kind": "command"}})
                    )
                ]),
                (None, None),
            ),
            (
                "a side chat asks its person directly",
                json!([live, {"id": "one", "status": "idle",
                    "lineage": {"parentThreadId": "root", "relationshipToParent": "fork", "sideChat": true},
                    "pendingRuntimeRequest": {"kind": "user_input", "createdAt": asked_at}}]),
                (input, None),
            ),
            (
                "a fork asks for itself",
                json!([live, {"id": "one", "status": "running",
                    "lineage": {"parentThreadId": "root", "relationshipToParent": "fork"},
                    "pendingRuntimeRequest": {"kind": "command"}}]),
                (None, None),
            ),
        ] {
            assert_eq!(told(threads), expected, "{what}");
        }
    }
}
