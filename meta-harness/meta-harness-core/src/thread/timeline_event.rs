use serde_json::Value;

use crate::event::{ChatEvent, ChatEventKind, ChatEventState, HandoffRequest};

fn text(value: &Value) -> Option<String> {
    value
        .as_str()
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(str::to_owned)
}

fn state(status: &Value) -> ChatEventState {
    match status.as_str() {
        Some("pending") => ChatEventState::Queued,
        Some("running") => ChatEventState::Running,
        Some("waiting") => ChatEventState::Waiting,
        Some("idle") => ChatEventState::Idle,
        Some("failed") => ChatEventState::Failed,
        Some("cancelled" | "interrupted") => ChatEventState::Stopped,
        _ => ChatEventState::Completed,
    }
}

pub(super) fn chat_event(item: &Value) -> Option<ChatEvent> {
    let plain = ChatEvent {
        state: state(&item["status"]),
        title: text(&item["title"]),
        ..ChatEvent::default()
    };
    Some(match item["type"].as_str()? {
        "checkpoint" | "run_interrupt_request" | "secret_request" => return None,
        "compaction" => ChatEvent {
            kind: ChatEventKind::Compaction,
            note: text(&item["summary"]),
            tokens: item["beforeTokenCount"]
                .as_u64()
                .zip(item["afterTokenCount"].as_u64()),
            ..plain
        },
        "run_interrupt_result" => ChatEvent {
            kind: ChatEventKind::Interrupted,
            note: text(&item["message"]),
            ..plain
        },
        "handoff" => ChatEvent {
            kind: ChatEventKind::Handoff,
            from: models(item),
            to: text(&item["toModel"]).or_else(|| text(&item["toProviderInstanceId"])),
            ..plain
        },
        "fork" if item["source"]["type"] == "run" => ChatEvent {
            kind: ChatEventKind::ForkedFrom,
            thread: text(&item["source"]["threadId"]),
            ..plain
        },
        "fork" => ChatEvent {
            kind: ChatEventKind::Fork,
            thread: text(&item["targetThreadId"]),
            ..plain
        },
        "thread_created" => ChatEvent {
            kind: ChatEventKind::ThreadCreated,
            thread: text(&item["targetThreadId"]),
            ..plain
        },
        "subagent" => subagent(item, plain),
        "notification" => notification(item, plain)?,
        "user_input_request" => questions(item, plain)?,
        "handoff_request" => handoff_request(item, plain),
        "link_request" => link_request(item, plain),
        unknown => ChatEvent {
            title: plain
                .title
                .clone()
                .or_else(|| Some(unknown.replace('_', " "))),
            note: text(&item["message"]).or_else(|| text(&item["summary"])),
            ..plain
        },
    })
}

fn handoff_request(item: &Value, plain: ChatEvent) -> ChatEvent {
    let status = text(&item["handoffStatus"]);
    let failure = text(&item["failure"]);
    let request = (status.as_deref() == Some("pending") && item["inherited"] != true)
        .then(|| text(&item["id"]))
        .flatten()
        .map(|id| HandoffRequest {
            id,
            environment: text(&item["environmentId"]),
            project: text(&item["projectId"]),
        });
    let asked = request.as_ref();
    ChatEvent {
        kind: ChatEventKind::HandoffRequest,
        state: if failure.is_some() {
            ChatEventState::Failed
        } else {
            plain.state
        },
        to: asked
            .and_then(|_| text(&item["label"]))
            .or_else(|| text(&item["acceptedLabel"])),
        note: asked
            .and_then(|_| text(&item["continuationPrompt"]))
            .or(failure),
        source: status,
        request,
        ..plain
    }
}

fn link_request(item: &Value, plain: ChatEvent) -> ChatEvent {
    let status = text(&item["linkStatus"]);
    let pending = status.as_deref() == Some("pending");
    let named = || {
        ["url", "hint", "environmentId"]
            .into_iter()
            .find_map(|key| text(&item[key]))
            .map(|named| {
                named
                    .split(['?', '#'])
                    .next()
                    .unwrap_or_default()
                    .to_owned()
            })
    };
    ChatEvent {
        kind: ChatEventKind::LinkRequest,
        to: text(&item["linkedLabel"]).or_else(named),
        note: text(&item[if pending { "reason" } else { "failure" }])
            .map(|note| note.split_whitespace().collect::<Vec<_>>().join(" ")),
        source: status,
        link: (pending && item["inherited"] != true)
            .then(|| text(&item["id"]))
            .flatten(),
        ..plain
    }
}

fn models(item: &Value) -> Vec<String> {
    let known: Vec<_> = item["fromModelSelections"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|selection| text(&selection["model"]))
        .collect();
    if known.is_empty() {
        item["fromProviderInstanceIds"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(text)
            .collect()
    } else {
        known
    }
}

fn subagent(item: &Value, plain: ChatEvent) -> ChatEvent {
    let settled = matches!(
        plain.state,
        ChatEventState::Completed | ChatEventState::Failed | ChatEventState::Stopped
    );
    let (first, second) = if settled {
        (&item["result"], &item["progress"])
    } else {
        (&item["progress"], &item["result"])
    };
    ChatEvent {
        kind: ChatEventKind::Subagent,
        title: plain.title.as_deref().map(subagent_title),
        note: text(first).or_else(|| text(second)),
        thread: text(&item["childThreadId"]),
        ..plain
    }
}

pub(super) fn subagent_title(title: &str) -> String {
    let title = match title.get(..9) {
        Some(prefix) if prefix.eq_ignore_ascii_case("subagent:") => title[9..].trim_start(),
        _ => title,
    };
    let Some(path) = title.strip_prefix("/root/") else {
        return title.to_owned();
    };
    let name = path.trim_end_matches('/').rsplit('/').next();
    let words: Vec<_> = name
        .unwrap_or_default()
        .split(|c: char| c == '_' || c.is_whitespace())
        .filter(|word| !word.is_empty())
        .map(|word| {
            let mut letters = word.chars();
            letters.next().map_or_else(String::new, |first| {
                first.to_uppercase().chain(letters).collect()
            })
        })
        .collect();
    if words.is_empty() {
        title.to_owned()
    } else {
        words.join(" ")
    }
}

fn notification(item: &Value, plain: ChatEvent) -> Option<ChatEvent> {
    Some(ChatEvent {
        kind: ChatEventKind::Notification,
        state: match item["outcome"].as_str() {
            Some("failed") => ChatEventState::Failed,
            Some("cancelled") => ChatEventState::Stopped,
            _ => ChatEventState::Completed,
        },
        title: Some(text(&item["summary"])?),
        note: text(&item["detail"]),
        thread: text(&item["source"]["childThreadId"]),
        source: text(&item["source"]["kind"]),
        ..plain
    })
}

fn questions(item: &Value, plain: ChatEvent) -> Option<ChatEvent> {
    let answers = &item["questionAnswer"]["answers"];
    if answers.is_null() && !super::record::ended(item) {
        return None;
    }
    let asked = item["questions"].as_array().map_or(&[][..], Vec::as_slice);
    let given: Vec<_> = asked
        .iter()
        .filter_map(|question| {
            let id = question["id"].as_str()?;
            answer(&answers[id], question).filter(|text| !text.is_empty())
        })
        .collect();
    Some(ChatEvent {
        kind: ChatEventKind::Questions,
        note: (!given.is_empty()).then(|| given.join(" · ")),
        ..plain
    })
}

fn answer(value: &Value, question: &Value) -> Option<String> {
    match value {
        Value::String(given) => Some(
            question["options"]
                .as_array()
                .into_iter()
                .flatten()
                .find(|option| option["value"] == *value)
                .and_then(|option| text(&option["label"]))
                .unwrap_or_else(|| given.trim().to_owned()),
        ),
        Value::Array(entries) => Some(
            entries
                .iter()
                .filter_map(|entry| answer(entry, question))
                .filter(|text| !text.is_empty())
                .collect::<Vec<_>>()
                .join(", "),
        ),
        Value::Object(fields) => answer(fields.get("answers")?, question),
        _ => None,
    }
}
