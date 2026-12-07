use serde_json::Value;

use crate::t3::millis;

/// The facts T3 Code's thread list places a thread by, from its shell: what holds it in a section and the keys it sorts by.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Default, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Placement {
    pub pinned: bool,
    pub pin_order_key: Option<String>,
    pub created_ms: Option<u64>,
    /// The Active order while the Working section is on: when it was created, settled, or last ran.
    pub inbox_ms: Option<u64>,
    /// The Working order: when it was created or the person last sent it a message.
    pub sent_ms: Option<u64>,
    pub working: bool,
    pub settled: bool,
    /// The Settled order: when it was settled, else its latest activity.
    pub settled_ms: Option<u64>,
    pub snoozed_until_ms: Option<u64>,
    /// A request for the person wakes a snoozed thread before its time.
    pub raised_hand: bool,
    /// The latest run finished on its own, so the thread can be marked unread.
    pub completed_run: bool,
}

/// Derives the placement of a shell thread of T3 Code's orchestration snapshot, as T3 Code's client
/// derives it. The shell has no background-work roster, so a thread a background task holds at idle is
/// not counted as working here.
pub(crate) fn of(thread: &Value) -> Placement {
    let created = millis(&thread["createdAt"]);
    let run_requested = millis(&thread["latestRunRequestedAt"]);
    let run_started = millis(&thread["latestRunStartedAt"]);
    let run_completed = millis(&thread["latestRunCompletedAt"]);
    let updated = millis(&thread["updatedAt"]);
    let snoozed_at = millis(&thread["snoozedAt"]);
    let settled_at = millis(&thread["settledAt"]);
    let request = &thread["pendingRuntimeRequest"];
    let input = request.is_object() && request["kind"] == "user_input";
    let approval = request.is_object() && !input;
    let status = thread["activityRunStatus"]
        .as_str()
        .or(thread["status"].as_str());
    let active = matches!(
        status,
        Some("preparing" | "queued" | "starting" | "running" | "waiting")
    );
    let run_settled = !thread["latestRunId"].is_null()
        && thread["activeRunId"] != thread["latestRunId"]
        && !active;
    let plan_ready = thread["interactionMode"] == "plan"
        && thread["hasActionableProposedPlan"] == true
        && run_settled;
    let working = active && !approval && !input && !plan_ready;

    let question_at = millis(&request["createdAt"]);
    let question = input
        && match (snoozed_at, question_at) {
            (Some(snoozed), Some(asked)) => asked > snoozed,
            _ => true,
        };
    let failed = !thread["lastError"].is_null()
        && match (snoozed_at, run_completed.or(updated)) {
            (Some(snoozed), Some(failed_at)) => failed_at > snoozed,
            (Some(_), None) => false,
            (None, _) => true,
        };
    let guest = thread["pendingGuestMessageCount"].as_u64().unwrap_or(0) > 0;

    let sent = if thread.get("latestUserAuthoredMessageAt").is_some() {
        millis(&thread["latestUserAuthoredMessageAt"])
    } else {
        run_requested
    };
    let activity = [
        millis(&thread["latestUserMessageAt"]),
        run_requested,
        run_started,
        run_completed,
    ]
    .into_iter()
    .flatten()
    .max()
    .or(updated);

    Placement {
        pinned: !thread["pinnedAt"].is_null(),
        pin_order_key: thread["pinOrderKey"].as_str().map(str::to_owned),
        created_ms: created,
        inbox_ms: [
            created,
            millis(&thread["unsettledAt"]),
            run_requested,
            run_completed,
        ]
        .into_iter()
        .flatten()
        .max(),
        sent_ms: created.into_iter().chain(sent).max(),
        working,
        settled: thread["settledOverride"] == "settled",
        settled_ms: settled_at.or(activity),
        snoozed_until_ms: millis(&thread["snoozedUntil"]),
        raised_hand: approval || question || guest || failed,
        completed_run: !thread["latestRunCompletedAt"].is_null()
            && !matches!(thread["status"].as_str(), Some("interrupted" | "cancelled")),
    }
}

const PIN_DIGITS: &[u8] = b"abcdefghijklmnopqrstuvwxyz";
/// The tier of keys that sort before every plain key, as T3 Code's `LEADING_ORDER_TIER`.
const TIER: &str = "0";

/// The order key of a thread pinned to the top of the pinned run: before the smallest key in use,
/// as T3 Code's client writes it. None when that smallest key is corrupt, and the pin then has none.
pub(crate) fn top_of_pinned_run(keys: impl IntoIterator<Item = String>) -> Option<String> {
    let first = keys.into_iter().min();
    key_between(None, first.as_deref())
}

/// A key strictly between two neighbours, as T3 Code's `pinOrderKeyBetween`; None bounds are open.
fn key_between(before: Option<&str>, after: Option<&str>) -> Option<String> {
    let (a, b) = (before.unwrap_or(""), after.unwrap_or(""));
    if (!a.is_empty() && !valid_key(a)) || (!b.is_empty() && !valid_key(b)) {
        return None;
    }
    if !b.is_empty() && a >= b {
        return None;
    }
    let tiered = |key: &str| key.strip_prefix(TIER).unwrap_or(key).as_bytes().to_vec();
    let key = if b.starts_with(TIER) {
        midpoint(&tiered(a), &tiered(b))
    } else if a.starts_with(TIER) {
        midpoint(&tiered(a), &[])
    } else {
        midpoint(a.as_bytes(), b.as_bytes())
    };
    let tier = if b.starts_with(TIER) || a.starts_with(TIER) {
        TIER
    } else {
        ""
    };
    Some(format!("{tier}{}", String::from_utf8(key).ok()?))
}

fn valid_key(key: &str) -> bool {
    let digits = key.strip_prefix(TIER).unwrap_or(key);
    !digits.is_empty()
        && digits.bytes().all(|byte| PIN_DIGITS.contains(&byte))
        && !digits.ends_with('a')
}

fn digit(byte: u8) -> i64 {
    PIN_DIGITS.iter().position(|&d| d == byte).unwrap_or(0) as i64
}

/// The midpoint of two digit strings read as fractions in (0, 1); an empty `b` is the open end.
fn midpoint(a: &[u8], b: &[u8]) -> Vec<u8> {
    if !b.is_empty() {
        let mut shared = 0;
        while a.get(shared).copied().unwrap_or(PIN_DIGITS[0]) == b.get(shared).copied().unwrap_or(0)
        {
            shared += 1;
        }
        if shared > 0 {
            let mut out = b[..shared].to_vec();
            out.extend(midpoint(a.get(shared..).unwrap_or(&[]), &b[shared..]));
            return out;
        }
    }
    let low = a.first().map_or(0, |&byte| digit(byte));
    let high = b
        .first()
        .map_or(PIN_DIGITS.len() as i64, |&byte| digit(byte));
    if high - low > 1 {
        return vec![PIN_DIGITS[((low + high + 1) / 2) as usize]];
    }
    if b.len() > 1 {
        return vec![b[0]];
    }
    let mut out = vec![PIN_DIGITS[low as usize]];
    out.extend(midpoint(a.get(1..).unwrap_or(&[]), &[]));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn shell(extra: Value) -> Value {
        let mut thread = json!({
            "createdAt": "2026-12-01T10:00:00Z",
            "updatedAt": "2026-12-01T10:00:00Z",
            "status": "idle",
            "activeRunId": null,
            "latestRunId": null,
            "latestRunRequestedAt": null,
            "latestRunStartedAt": null,
            "latestRunCompletedAt": null,
            "latestUserMessageAt": null,
            "pendingRuntimeRequest": null,
            "pendingGuestMessageCount": 0,
            "lastError": null,
            "interactionMode": "default",
            "hasActionableProposedPlan": false,
            "pinnedAt": null,
            "pinOrderKey": null,
            "settledOverride": null,
            "settledAt": null,
            "snoozedUntil": null,
            "snoozedAt": null,
        });
        for (key, value) in extra.as_object().into_iter().flatten() {
            thread[key] = value.clone();
        }
        thread
    }

    #[test]
    fn a_running_thread_is_working_and_an_idle_one_without_a_plan_is_not() {
        assert!(of(&shell(json!({"status": "running", "activeRunId": "run"}))).working);
        assert!(!of(&shell(json!({"status": "completed", "latestRunId": "run"}))).working);
    }

    #[test]
    fn a_pending_approval_keeps_a_thread_out_of_working_and_raises_its_hand() {
        let approval = of(&shell(json!({
            "status": "running",
            "activeRunId": "run",
            "pendingRuntimeRequest": {"id": "r1", "kind": "command", "createdAt": "2026-12-01T11:00:00Z"},
        })));
        assert!(!approval.working);
        assert!(approval.raised_hand);
    }

    #[test]
    fn a_question_wakes_a_snoozed_thread_only_when_it_is_newer_than_the_snooze() {
        let asked = json!({"id": "r1", "kind": "user_input", "createdAt": "2026-12-01T11:00:00Z"});
        let before = of(&shell(json!({
            "pendingRuntimeRequest": asked,
            "snoozedAt": "2026-12-01T12:00:00Z",
            "snoozedUntil": "2026-12-02T12:00:00Z",
        })));
        assert!(
            !before.raised_hand,
            "a question asked before the snooze stays snoozed"
        );
        let after = of(&shell(json!({
            "pendingRuntimeRequest": asked,
            "snoozedAt": "2026-12-01T10:30:00Z",
            "snoozedUntil": "2026-12-02T12:00:00Z",
        })));
        assert!(after.raised_hand);
        assert_eq!(after.snoozed_until_ms, Some(1_796_212_800_000));
    }

    #[test]
    fn a_failure_after_the_snooze_wakes_the_thread_and_an_older_one_does_not() {
        let snooze =
            json!({"snoozedAt": "2026-12-01T12:00:00Z", "snoozedUntil": "2026-12-02T12:00:00Z"});
        let failed_later = of(&shell(json!({
            "lastError": "boom",
            "latestRunCompletedAt": "2026-12-01T13:00:00Z",
            "snoozedAt": snooze["snoozedAt"],
            "snoozedUntil": snooze["snoozedUntil"],
        })));
        assert!(failed_later.raised_hand);
        let failed_before = of(&shell(json!({
            "lastError": "boom",
            "latestRunCompletedAt": "2026-12-01T11:00:00Z",
            "snoozedAt": snooze["snoozedAt"],
            "snoozedUntil": snooze["snoozedUntil"],
        })));
        assert!(!failed_before.raised_hand);
    }

    #[test]
    fn a_plan_ready_thread_is_not_working_once_its_run_has_settled() {
        let plan = of(&shell(json!({
            "latestRunId": "run-1",
            "interactionMode": "plan",
            "hasActionableProposedPlan": true,
        })));
        assert!(!plan.working);
    }

    #[test]
    fn a_run_that_finished_on_its_own_can_be_marked_unread_and_a_stopped_one_cannot() {
        let finished = of(&shell(
            json!({"status": "completed", "latestRunCompletedAt": "2026-12-01T11:00:00Z"}),
        ));
        assert!(finished.completed_run);
        let stopped = of(&shell(
            json!({"status": "interrupted", "latestRunCompletedAt": "2026-12-01T11:00:00Z"}),
        ));
        assert!(!stopped.completed_run);
        assert!(!of(&shell(json!({}))).completed_run);
    }

    #[test]
    fn pinned_and_settled_threads_carry_their_order_keys() {
        let pinned = of(&shell(
            json!({"pinnedAt": "2026-12-01T10:05:00Z", "pinOrderKey": "a1"}),
        ));
        assert!(pinned.pinned);
        assert_eq!(pinned.pin_order_key.as_deref(), Some("a1"));
        assert_eq!(pinned.created_ms, Some(1_796_119_200_000));
        let settled = of(&shell(json!({
            "settledOverride": "settled",
            "settledAt": "2026-12-01T12:00:00Z",
            "latestUserMessageAt": "2026-12-01T11:00:00Z",
        })));
        assert!(settled.settled);
        assert_eq!(settled.settled_ms, Some(1_796_126_400_000));
        let unsettled = of(&shell(
            json!({"latestUserMessageAt": "2026-12-01T11:00:00Z"}),
        ));
        assert!(!unsettled.settled);
        assert_eq!(
            unsettled.settled_ms,
            Some(1_796_122_800_000),
            "activity orders a settled thread without a settle time"
        );
    }

    #[test]
    fn the_working_order_uses_the_last_message_the_person_sent() {
        let sent = of(&shell(json!({
            "latestUserAuthoredMessageAt": "2026-12-01T11:00:00Z",
            "latestRunRequestedAt": "2026-12-01T12:00:00Z",
        })));
        assert_eq!(sent.sent_ms, Some(1_796_122_800_000));
        let requested = of(&shell(
            json!({"latestRunRequestedAt": "2026-12-01T12:00:00Z"}),
        ));
        assert_eq!(requested.sent_ms, Some(1_796_126_400_000));
    }
}

#[cfg(test)]
mod pin_order_tests {
    use super::top_of_pinned_run;

    #[test]
    fn a_new_pin_goes_above_the_pinned_threads_as_t3_code_places_it() {
        assert_eq!(top_of_pinned_run([]), Some("n".to_owned()));
        assert_eq!(top_of_pinned_run(["n".to_owned()]), Some("h".to_owned()));
        assert_eq!(
            top_of_pinned_run(["n".to_owned(), "h".to_owned()]),
            Some("e".to_owned())
        );
        assert_eq!(top_of_pinned_run(["0n".to_owned()]), Some("0h".to_owned()));
    }

    #[test]
    fn a_corrupt_key_leaves_the_new_pin_without_one() {
        assert_eq!(top_of_pinned_run(["a".to_owned()]), None);
    }
}
