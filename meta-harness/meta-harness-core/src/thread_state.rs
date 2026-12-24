use serde_json::Value;

use crate::host::each;
use crate::t3::millis;

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ThreadState {
    PendingApproval,
    AwaitingInput,
    NeedsYou,
    SettingUp,
    Connecting,
    Working,
    Waiting,
    Limited,
    Failed,
    PlanReady,
    Completed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Asks {
    Input,
    PersonOnly,
    Approval,
}

pub(crate) fn asks(thread: &Value) -> Option<Asks> {
    match thread["pendingRuntimeRequest"]["kind"].as_str() {
        Some("user_input") => Some(Asks::Input),
        Some("auth_refresh") | None => None,
        Some(_) => Some(Asks::Approval),
    }
}

pub(crate) fn activity(thread: &Value) -> Option<&str> {
    thread["activityRunStatus"]
        .as_str()
        .or_else(|| thread["status"].as_str())
}

pub(crate) fn at_work(thread: &Value) -> bool {
    ["activeRunId", "activityRunStatus", "pendingRuntimeRequest"]
        .into_iter()
        .any(|key| !thread[key].is_null())
        || each(&thread["pendingBackgroundTasks"]).next().is_some()
}

pub(crate) fn works_on(shell: &Value, instance: &str) -> bool {
    each(&shell["snapshot"]["threads"]).any(|thread| {
        let on = [
            &thread["providerInstanceId"],
            &thread["modelSelection"]["instanceId"],
        ];
        on.into_iter().any(|on| *on == instance) && at_work(thread)
    })
}

pub(crate) fn waits_on_person(thread: &Value) -> bool {
    each(&thread["pendingBackgroundTasks"]).any(|task| task["needsUserAction"] == true)
}

pub(crate) fn held_by_background_work(thread: &Value) -> bool {
    each(&thread["pendingBackgroundTasks"]).any(|task| {
        task["awaited"] == true
            || matches!(task["kind"].as_str(), Some("subagent" | "background_task"))
    })
}

pub(crate) fn plan_ready(thread: &Value) -> bool {
    let active = matches!(
        activity(thread),
        Some("preparing" | "queued" | "starting" | "running" | "waiting")
    );
    thread["interactionMode"] == "plan"
        && thread["hasActionableProposedPlan"] == true
        && !thread["latestRunId"].is_null()
        && thread["activeRunId"] != thread["latestRunId"]
        && !active
}

pub(crate) fn of(thread: &Value, children: Option<Asks>) -> Option<ThreadState> {
    let own = asks(thread);
    if own.max(children) == Some(Asks::Approval) {
        return Some(ThreadState::PendingApproval);
    }
    if own.or(children).is_some() {
        return Some(ThreadState::AwaitingInput);
    }
    if waits_on_person(thread) {
        return Some(ThreadState::NeedsYou);
    }
    let running = !thread["activeRunId"].is_null();
    if running && thread["blockedOnThreadWait"] == true {
        return Some(ThreadState::Waiting);
    }
    match activity(thread) {
        Some("preparing") => return Some(ThreadState::SettingUp),
        Some("starting" | "queued") => return Some(ThreadState::Connecting),
        Some("running" | "waiting") => return Some(ThreadState::Working),
        _ if running => return Some(ThreadState::Working),
        _ => {}
    }
    let visited = millis(&thread["lastVisitedAt"]);
    let completed = millis(&thread["latestRunCompletedAt"]);
    let unseen = completed.is_some_and(|at| visited.is_some_and(|seen| at > seen));
    if !thread["lastError"].is_null() && (visited.is_none() || unseen) {
        return Some(if thread["lastErrorClass"] == "usage_limit" {
            ThreadState::Limited
        } else {
            ThreadState::Failed
        });
    }
    if held_by_background_work(thread) {
        return Some(ThreadState::Waiting);
    }
    if plan_ready(thread) {
        return Some(ThreadState::PlanReady);
    }
    let shown = !matches!(thread["status"].as_str(), Some("interrupted" | "cancelled"))
        && thread["latestRunQuiet"] != true;
    (unseen && shown).then_some(ThreadState::Completed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn pending_requests_and_live_runs_take_precedence_over_unread_results() {
        use ThreadState::*;
        let later = "2026-12-06T10:00:00Z";
        let earlier = "2026-12-06T09:00:00Z";
        let mut shell = json!({"latestRunCompletedAt":earlier,"lastVisitedAt":later});
        assert_eq!(of(&shell, None), None);
        for (field, value, expected) in [
            ("lastVisitedAt", json!("2026-12-06T08:00:00Z"), Completed),
            ("lastError", json!("rate limited"), Failed),
            ("lastErrorClass", json!("usage_limit"), Limited),
            ("activeRunId", json!("run"), Working),
            ("activityRunStatus", json!("starting"), Connecting),
            ("activityRunStatus", json!("preparing"), SettingUp),
            ("blockedOnThreadWait", json!(true), Waiting),
            (
                "pendingRuntimeRequest",
                json!({"kind":"command"}),
                PendingApproval,
            ),
            (
                "pendingRuntimeRequest",
                json!({"kind":"user_input"}),
                AwaitingInput,
            ),
        ] {
            shell[field] = value;
            assert_eq!(of(&shell, None), Some(expected), "{shell}");
        }
    }

    #[test]
    fn a_settled_run_names_what_the_thread_waits_for() {
        use ThreadState::*;
        let seen = json!({"latestRunId": "r", "latestRunCompletedAt": "2026-12-06T09:00:00Z",
            "lastVisitedAt": "2026-12-06T10:00:00Z", "status": "idle"});
        for (extra, children, expected) in [
            (
                json!({"interactionMode": "plan", "hasActionableProposedPlan": true}),
                None,
                Some(PlanReady),
            ),
            (
                json!({"interactionMode": "plan", "hasActionableProposedPlan": true, "activeRunId": "r"}),
                None,
                Some(Working),
            ),
            (
                json!({"pendingBackgroundTasks": [{"kind": "command", "needsUserAction": true, "awaited": true}]}),
                None,
                Some(NeedsYou),
            ),
            (
                json!({"pendingBackgroundTasks": [{"kind": "subagent"}]}),
                None,
                Some(Waiting),
            ),
            (
                json!({"pendingBackgroundTasks": [{"kind": "command"}]}),
                None,
                None,
            ),
            (json!({}), Some(Asks::Approval), Some(PendingApproval)),
            (json!({}), Some(Asks::Input), Some(AwaitingInput)),
            (
                json!({"lastVisitedAt": "2026-12-06T08:00:00Z", "latestRunQuiet": true}),
                None,
                None,
            ),
            (
                json!({"lastVisitedAt": "2026-12-06T08:00:00Z", "status": "interrupted"}),
                None,
                None,
            ),
        ] {
            let mut shell = seen.clone();
            for (key, value) in extra.as_object().into_iter().flatten() {
                shell[key] = value.clone();
            }
            assert_eq!(of(&shell, children), expected, "{extra}");
        }
    }
}
