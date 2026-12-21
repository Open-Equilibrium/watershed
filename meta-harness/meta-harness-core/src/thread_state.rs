use serde_json::Value;

use crate::t3::millis;

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ThreadState {
    PendingApproval,
    AwaitingInput,
    Working,
    Connecting,
    Waiting,
    Failed,
    Completed,
}

pub(crate) fn of(thread: &Value) -> Option<ThreadState> {
    let request = &thread["pendingRuntimeRequest"];
    if request.is_object() {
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
    unseen.then_some(ThreadState::Completed)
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
        assert_eq!(of(&shell), None);
        for (field, value, expected) in [
            ("lastVisitedAt", json!("2026-12-06T08:00:00Z"), Completed),
            ("lastError", json!("rate limited"), Failed),
            ("activeRunId", json!("run"), Working),
            ("activityRunStatus", json!("starting"), Connecting),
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
            assert_eq!(of(&shell), Some(expected), "{shell}");
        }
        assert_eq!(
            of(&json!({"interactionMode":"plan","hasActionableProposedPlan":true})),
            None
        );
    }
}
