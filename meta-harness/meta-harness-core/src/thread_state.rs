use serde_json::Value;

use crate::t3::millis;

/// The state word T3 Code's sidebar gives a thread, in its precedence order.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ThreadState {
    PendingApproval,
    AwaitingInput,
    Working,
    Connecting,
    Waiting,
    Failed,
    PlanReady,
    Completed,
}

/// Derives the state from a shell thread of T3 Code's orchestration snapshot.
pub(crate) fn of(thread: &Value) -> Option<ThreadState> {
    let request = &thread["pendingRuntimeRequest"];
    if request["status"] == "pending" {
        return Some(if request["kind"] == "user_input" {
            ThreadState::AwaitingInput
        } else {
            ThreadState::PendingApproval
        });
    }
    let running = !thread["activeRunId"].is_null();
    let starting = matches!(
        thread["activityRunStatus"].as_str(),
        Some("preparing" | "starting")
    );
    if running && thread["blockedOnThreadWait"] == true {
        return Some(ThreadState::Waiting);
    }
    if starting {
        return Some(ThreadState::Connecting);
    }
    if running || thread["activityRunStatus"] == "waiting" {
        return Some(ThreadState::Working);
    }
    let visited = millis(&thread["lastVisitedAt"]);
    let completed = millis(&thread["latestRunCompletedAt"]);
    let unseen = completed.is_some_and(|at| visited.is_some_and(|seen| at > seen));
    if !thread["lastError"].is_null() && (visited.is_none() || unseen) {
        return Some(ThreadState::Failed);
    }
    if thread["interactionMode"] == "plan" && thread["hasActionableProposedPlan"] == true {
        return Some(ThreadState::PlanReady);
    }
    unseen.then_some(ThreadState::Completed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn shell(extra: Value) -> Value {
        let mut thread = json!({
            "activeRunId": null,
            "activityRunStatus": null,
            "blockedOnThreadWait": false,
            "pendingRuntimeRequest": null,
            "lastError": null,
            "latestRunCompletedAt": null,
            "lastVisitedAt": null,
            "interactionMode": "default",
            "hasActionableProposedPlan": false,
        });
        for (key, value) in extra.as_object().into_iter().flatten() {
            thread[key] = value.clone();
        }
        thread
    }

    #[test]
    fn a_thread_shows_the_state_word_t3_code_gives_it_in_its_order() {
        let cases = [
            (json!({"activeRunId": "run"}), Some(ThreadState::Working)),
            (
                json!({"activeRunId": "run", "activityRunStatus": "starting"}),
                Some(ThreadState::Connecting),
            ),
            (
                json!({"activeRunId": "run", "blockedOnThreadWait": true}),
                Some(ThreadState::Waiting),
            ),
            (
                json!({"pendingRuntimeRequest": {"kind": "command", "status": "pending"}}),
                Some(ThreadState::PendingApproval),
            ),
            (
                json!({"pendingRuntimeRequest": {"kind": "user_input", "status": "pending"}}),
                Some(ThreadState::AwaitingInput),
            ),
            (
                json!({
                    "lastError": "rate limited",
                    "latestRunCompletedAt": "2026-12-06T10:00:00Z",
                    "lastVisitedAt": "2026-12-06T09:00:00Z",
                }),
                Some(ThreadState::Failed),
            ),
            (
                json!({"interactionMode": "plan", "hasActionableProposedPlan": true}),
                Some(ThreadState::PlanReady),
            ),
            (
                json!({
                    "latestRunCompletedAt": "2026-12-06T10:00:00Z",
                    "lastVisitedAt": "2026-12-06T09:00:00Z",
                }),
                Some(ThreadState::Completed),
            ),
            (
                json!({
                    "latestRunCompletedAt": "2026-12-06T08:00:00Z",
                    "lastVisitedAt": "2026-12-06T09:00:00Z",
                }),
                None,
            ),
        ];
        for (extra, expected) in cases {
            assert_eq!(of(&shell(extra.clone())), expected, "{extra}");
        }
    }
}
