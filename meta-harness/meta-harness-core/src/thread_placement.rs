use serde_json::Value;

use crate::host::each;
use crate::t3::millis;
use crate::thread_state::{self, Asks};

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Default, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Placement {
    pub pinned: bool,
    pub pin_order_key: Option<String>,
    pub created_ms: Option<u64>,
    pub inbox_ms: Option<u64>,
    pub sent_ms: Option<u64>,
    pub working: bool,
    pub working_since_ms: Option<u64>,
    pub settled: bool,
    pub settled_ms: Option<u64>,
    pub snoozed_until_ms: Option<u64>,
    pub raised_hand: bool,
    pub completed_run: bool,
    pub active_order_key: String,
    #[serde(default)]
    pub ordered: bool,
    #[serde(default)]
    pub unsettled_ms: Option<u64>,
    #[serde(default)]
    pub snoozed_ms: Option<u64>,
    #[serde(default)]
    pub raised_ms: Option<u64>,
}

pub(crate) fn of(thread: &Value, children: Option<Asks>) -> Placement {
    let created = millis(&thread["createdAt"]);
    let run_requested = millis(&thread["latestRunRequestedAt"]);
    let run_started = millis(&thread["latestRunStartedAt"]);
    let run_completed = millis(&thread["latestRunCompletedAt"]);
    let updated = millis(&thread["updatedAt"]);
    let snoozed_at = millis(&thread["snoozedAt"]);
    let settled_at = millis(&thread["settledAt"]);
    let request = &thread["pendingRuntimeRequest"];
    let asked = thread_state::asks(thread).max(children);
    let approval = asked == Some(Asks::Approval);
    let input = !approval && (asked.is_some() || thread_state::waits_on_person(thread));
    let active = matches!(
        thread_state::activity(thread),
        Some("preparing" | "queued" | "starting" | "running" | "waiting")
    );
    let working = active && !approval && !input && !thread_state::plan_ready(thread);

    let question_at = each(&thread["pendingBackgroundTasks"])
        .filter(|task| task["needsUserAction"] == true)
        .map(|task| millis(&task["needsUserActionAt"]))
        .chain([(request["kind"] == "user_input")
            .then(|| millis(&request["createdAt"]))
            .flatten()])
        .flatten()
        .max();
    let fresh = match (snoozed_at, question_at) {
        (Some(snoozed), Some(asked)) => asked > snoozed,
        _ => true,
    };
    let question = input && (fresh || children.is_some());
    let failed_at = run_completed.or(updated);
    let failed = !thread["lastError"].is_null()
        && match (snoozed_at, failed_at) {
            (Some(snoozed), Some(at)) => at > snoozed,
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
        working_since_ms: if working {
            working_start(thread, run_started, run_requested)
        } else {
            None
        },
        settled: thread["settledOverride"] == "settled",
        settled_ms: settled_at.or(activity),
        snoozed_until_ms: millis(&thread["snoozedUntil"]),
        raised_hand: approval || question || guest || failed,
        completed_run: !thread["latestRunCompletedAt"].is_null()
            && !matches!(thread["status"].as_str(), Some("interrupted" | "cancelled"))
            && thread["latestRunQuiet"] != true,
        active_order_key: thread["activeOrderKey"].as_str().map_or_else(
            || {
                active_key_at(
                    created
                        .unwrap_or(0)
                        .max(millis(&thread["unsettledAt"]).unwrap_or(0)),
                )
            },
            str::to_owned,
        ),
        ordered: !thread["activeOrderKey"].is_null(),
        unsettled_ms: millis(&thread["unsettledAt"]),
        snoozed_ms: snoozed_at,
        raised_ms: [
            failed.then_some(failed_at).flatten(),
            (input && fresh).then_some(question_at).flatten(),
        ]
        .into_iter()
        .flatten()
        .max(),
    }
}

fn working_start(
    thread: &Value,
    run_started: Option<u64>,
    run_requested: Option<u64>,
) -> Option<u64> {
    if thread.get("activityRunStartedAt").is_some() {
        return millis(&thread["activityRunStartedAt"]);
    }
    let active_run = !thread["latestRunId"].is_null()
        && thread["latestRunId"] == thread["activeRunId"]
        && thread["latestRunCompletedAt"].is_null();
    if active_run {
        run_started.or(run_requested)
    } else {
        None
    }
}

const IMPLIED_WIDTH: u32 = 10;

pub(crate) fn active_key_at(ms: u64) -> String {
    let max = 26u64.pow(IMPLIED_WIDTH) - 1;
    let mut value = max - ms.min(max);
    let mut digits = vec![0u8; IMPLIED_WIDTH as usize];
    for slot in digits.iter_mut().rev() {
        *slot = PIN_DIGITS[(value % 26) as usize];
        value /= 26;
    }
    format!("{TIER}{}n", String::from_utf8(digits).unwrap_or_default())
}

pub(crate) fn key_within(
    before: Option<&str>,
    after: Option<&str>,
    top: Option<String>,
) -> Option<String> {
    let lower = match (before, top) {
        (None, Some(top)) if after.is_none_or(|after| top.as_str() < after) => Some(top),
        (before, _) => before.map(str::to_owned),
    };
    key_between(lower.as_deref(), after)
}

const PIN_DIGITS: &[u8] = b"abcdefghijklmnopqrstuvwxyz";
const TIER: &str = "0";

pub(crate) fn top_of_pinned_run(keys: impl IntoIterator<Item = String>) -> Option<String> {
    let first = keys.into_iter().min();
    key_between(None, first.as_deref())
}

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

    const ELEVEN: u64 = 1_796_122_800_000;
    const NOON: u64 = 1_796_126_400_000;

    #[test]
    fn a_thread_is_placed_by_its_run_requests_and_snooze_as_t3_code_places_it() {
        let asked = json!({"kind": "user_input", "createdAt": "2026-12-01T11:00:00Z"});
        let snoozed = "2026-12-01T12:00:00Z";
        type Check = fn(&Placement) -> bool;
        let cases: [(Value, Check); 16] = [
            (json!({"status": "running", "activeRunId": "r"}), |p| {
                p.working
            }),
            (json!({"status": "completed", "latestRunId": "r"}), |p| {
                !p.working
            }),
            (
                json!({"status": "running", "activeRunId": "r", "pendingRuntimeRequest": {"kind": "command"}}),
                |p| !p.working && p.raised_hand,
            ),
            (
                json!({"pendingRuntimeRequest": asked, "snoozedAt": snoozed}),
                |p| !p.raised_hand,
            ),
            (
                json!({"pendingRuntimeRequest": asked, "snoozedAt": "2026-12-01T10:30:00Z"}),
                |p| p.raised_hand,
            ),
            (
                json!({"lastError": "boom", "latestRunCompletedAt": "2026-12-01T13:00:00Z", "snoozedAt": snoozed}),
                |p| p.raised_hand,
            ),
            (
                json!({"lastError": "boom", "latestRunCompletedAt": "2026-12-01T11:00:00Z", "snoozedAt": snoozed}),
                |p| !p.raised_hand,
            ),
            (
                json!({"latestRunId": "r", "interactionMode": "plan", "hasActionableProposedPlan": true}),
                |p| !p.working,
            ),
            (
                json!({"status": "interrupted", "latestRunCompletedAt": "2026-12-01T11:00:00Z"}),
                |p| !p.completed_run,
            ),
            (
                json!({"settledOverride": "settled", "settledAt": snoozed, "latestUserMessageAt": "2026-12-01T11:00:00Z"}),
                |p| p.settled && p.settled_ms == Some(NOON),
            ),
            (
                json!({"latestUserAuthoredMessageAt": "2026-12-01T11:00:00Z", "latestRunRequestedAt": snoozed}),
                |p| p.sent_ms == Some(ELEVEN),
            ),
            (
                json!({"status": "running", "activeRunId": "r", "latestRunId": "r", "latestRunStartedAt": snoozed}),
                |p| p.working_since_ms == Some(NOON),
            ),
            (
                json!({"status": "queued", "activityRunStatus": "running", "activeRunId": "r",
                    "latestRunId": "newer", "activityRunStartedAt": snoozed}),
                |p| p.working_since_ms == Some(NOON),
            ),
            (
                json!({"status": "running", "pendingBackgroundTasks": [
                    {"kind": "command", "needsUserAction": true, "needsUserActionAt": snoozed}],
                    "snoozedAt": "2026-12-01T10:30:00Z"}),
                |p| !p.working && p.raised_hand && p.raised_ms == Some(NOON),
            ),
            (
                json!({"latestRunId": "r", "latestRunCompletedAt": snoozed, "latestRunQuiet": true}),
                |p| !p.completed_run,
            ),
            (
                json!({"activeOrderKey": "h", "unsettledAt": snoozed}),
                |p| p.ordered && p.unsettled_ms == Some(NOON),
            ),
        ];
        for (extra, check) in cases {
            let mut thread = json!({"createdAt": "2026-12-01T10:00:00Z", "status": "idle"});
            for (key, value) in extra.as_object().into_iter().flatten() {
                thread[key] = value.clone();
            }
            assert!(check(&of(&thread, None)), "{extra}");
        }
    }

    #[test]
    fn a_childs_question_wakes_a_snoozed_thread_that_has_an_older_one_itself() {
        let thread = json!({"snoozedAt": "2026-12-01T12:00:00Z", "pendingRuntimeRequest":
            {"kind": "user_input", "createdAt": "2026-12-01T11:00:00Z"}});
        assert!(!of(&thread, None).raised_hand);
        assert!(of(&thread, Some(Asks::Input)).raised_hand);
    }

    #[test]
    fn order_keys_sort_between_their_neighbours_as_t3_code_makes_them() {
        assert_eq!(active_key_at(1_765_270_800_000), "0zrofpkdystn");
        let implied = of(&json!({"createdAt": "2025-12-09T09:00:00Z"}), None);
        assert_eq!(implied.active_order_key, "0zrofpkdystn");
        let top = active_key_at(1_765_270_800_000);
        let first = active_key_at(1_765_000_000_000);
        let key = key_within(None, Some(&first), Some(top.clone())).unwrap();
        assert!(top < key && key < first, "{top} < {key} < {first}");
        for (before, after) in [
            (Some("h"), Some("n")),
            (None, Some("b")),
            (Some("0h"), None),
            (Some("ab"), Some("ac")),
        ] {
            let key = key_between(before, after).unwrap();
            assert!(before.is_none_or(|low| low < key.as_str()), "{key}");
            assert!(after.is_none_or(|high| key.as_str() < high), "{key}");
        }
        assert_eq!(key_between(Some("n"), Some("h")), None);
        assert_eq!(
            top_of_pinned_run(["n".to_owned(), "h".to_owned()]),
            Some("e".to_owned())
        );
        assert_eq!(top_of_pinned_run(["0n".to_owned()]), Some("0h".to_owned()));
        assert_eq!(top_of_pinned_run(["a".to_owned()]), None);
    }
}
