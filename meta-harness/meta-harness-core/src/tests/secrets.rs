use serde_json::{Value, json};

use super::fake_t3::{fail, ok};
use super::thread::{SUBSCRIBE, event, follow, follow_answering, projection, run, until_sequence};
use crate::api::ThreadCall;
use crate::event::{RequestId, Secret};

const ANSWER: &str = "secrets.answerRequest";

fn secret(id: &str, status: &str, extra: Value) -> Value {
    let mut item = json!({
        "id": id, "runId": "r1", "nodeId": "n1", "type": "secret_request",
        "status": if status == "pending" { "waiting" } else { "completed" },
        "label": "GitHub token", "reason": "To open the pull request", "secretStatus": status,
    });
    for (key, value) in extra.as_object().into_iter().flatten() {
        item[key] = value.clone();
    }
    item
}

fn asked() -> Value {
    projection(json!({
        "runs": [run("r1", 1, "running", "m1")],
        "turnItems": [
            secret("s1", "pending", json!({
                "placeholder": "ghp_", "url": "https://github.com/settings/tokens",
            })),
            secret("s2", "pending", json!({"delivery": "file", "fields": [
                {"name": "user", "label": "User", "secret": false},
                {"name": "password", "label": "Password", "placeholder": "hidden"},
            ]})),
            secret("s3", "saved", json!({})),
        ],
    }))
}

fn values(pairs: &[(&str, &str)]) -> Vec<(String, Secret)> {
    pairs
        .iter()
        .map(|(name, value)| ((*name).to_owned(), Secret::from((*value).to_owned())))
        .collect()
}

fn id(id: &str) -> RequestId {
    RequestId(id.to_owned())
}

#[tokio::test(flavor = "multi_thread")]
async fn a_secret_request_waits_for_the_person_until_t3_resolves_it() {
    let (fake, thread) = follow(asked(), 1).await;
    let snapshot = thread.snapshot();
    assert_eq!(
        snapshot
            .requests
            .iter()
            .map(|r| r.id.0.as_str())
            .collect::<Vec<_>>(),
        ["s1", "s2"]
    );
    let (_, mut events) = thread.subscribe();
    fake.push(
        SUBSCRIBE,
        vec![
            event(2, "turn-item.updated", secret("s1", "saved", json!({}))),
            event(
                3,
                "turn-item.updated",
                secret("s4", "pending", json!({"url":"https://example.test/keys"})),
            ),
            event(4, "turn-item.updated", secret("s2", "cancelled", json!({}))),
        ],
    );
    let events = until_sequence(&fake, &mut events, 5).await;
    assert_eq!(
        json!(events),
        json!([
            {"RequestResolved":{"request":"s1"}},
            {"RequestOpened":{"request":{"id":"s4","turn":1,"request":{"Secret":{
                "label":"GitHub token","reason":"To open the pull request","url":"https://example.test/keys","file":false,
                "fields":[{"name":"","label":"GitHub token","placeholder":null,"secret":true}]
            }}}}},
            {"RequestResolved":{"request":"s2"}}
        ])
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_secret_answer_and_a_decline_reach_t3_as_its_own_client_sends_them() {
    let (fake, thread) = follow(asked(), 1).await;
    thread
        .answer_secret(&id("s1"), values(&[("", " fake-token\n")]))
        .await
        .unwrap();
    thread
        .answer_secret(
            &id("s2"),
            values(&[("user", "octocat"), ("password", "fake-password")]),
        )
        .await
        .unwrap();
    thread.decline_secret(&id("s1")).await.unwrap();
    let to = |item: &str, answer: Value| json!({"threadId": "thread-1", "turnItemId": item, "answer": answer});
    assert_eq!(
        fake.payloads(ANSWER),
        vec![
            to("s1", json!({"type": "save", "secret": "fake-token"})),
            to(
                "s2",
                json!({"type": "save", "values": {"user": "octocat", "password": "fake-password"}}),
            ),
            to("s1", json!({"type": "decline"})),
        ]
    );

    let blank = thread
        .answer_secret(&id("s2"), values(&[("user", "octocat"), ("password", " ")]))
        .await;
    assert_eq!(blank.unwrap_err(), "Enter every value.");
    let gone = thread
        .answer_secret(&id("s9"), values(&[("", "fake-token")]))
        .await;
    assert_eq!(gone.unwrap_err(), "This secret request no longer exists.");
    assert_eq!(fake.payloads(ANSWER).len(), 3);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_secret_value_shows_in_no_debug_output_or_error() {
    let value = "fake-secret-value";
    let call = ThreadCall::AnswerSecret {
        request: "s1".to_owned(),
        values: values(&[("", value)]),
    };
    assert!(!format!("{call:?}").contains(value), "{call:?}");

    let (_fake, thread) = follow_answering(asked(), 1, |tag, payload, id| match tag {
        ANSWER if payload["turnItemId"] == "s1" => vec![fail(
            id,
            json!({"_tag": "Fail", "error": {"message": format!("Expected less than {}", payload["answer"])}}),
        )],
        ANSWER => vec![fail(
            id,
            json!({"_tag": "Fail", "error": {"message": "This secret request was already answered."}}),
        )],
        _ => vec![ok(id, json!({}))],
    })
    .await;
    let echoed = thread
        .answer_secret(&id("s1"), values(&[("", value)]))
        .await
        .unwrap_err();
    assert!(!echoed.contains(value), "{echoed}");
    let refused = thread
        .answer_secret(
            &id("s2"),
            values(&[("user", "octocat"), ("password", value)]),
        )
        .await
        .unwrap_err();
    assert_eq!(refused, "This secret request was already answered.");
    let quoted = "fake \"secret\" \\ token";
    let echoed_escaped = thread
        .answer_secret(&id("s1"), values(&[("", quoted)]))
        .await
        .unwrap_err();
    assert!(!echoed_escaped.contains("secret"), "{echoed_escaped}");
}
