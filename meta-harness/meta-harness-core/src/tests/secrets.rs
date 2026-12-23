use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

use serde_json::{Value, json};

use super::fake_t3::{Fake, fail, ok};
use super::thread::{follow_answering, projection, run};
use crate::api::{Call, HostCall, Pairing, T3Pairing, ThreadCall};
use crate::event::{RequestId, Secret, SecretField};
use crate::host::pasted_key::store_pasted_key;
use crate::remote::answer_lost;

const ANSWER: &str = "secrets.answerRequest";
const STORE: &str = "secrets.storePasted";

fn asked() -> Value {
    let secret = |id: &str, fields: Value| {
        json!({"id": id, "runId": "r1", "nodeId": "n1", "type": "secret_request",
            "status": "waiting", "label": "GitHub token", "reason": "To open the pull request",
            "secretStatus": "pending", "fields": fields})
    };
    projection(json!({
        "runs": [run("r1", 1, "running", "m1")],
        "turnItems": [secret("s1", Value::Null), secret("s2", json!([
            {"name": "user", "label": "User", "secret": false},
            {"name": "password", "label": "Password"},
            {"name": "code", "label": "Code", "optional": true},
        ])), secret("s3", json!([
            {"name": "user", "label": "User", "optional": true},
            {"name": "code", "label": "Code", "optional": true},
        ]))],
    }))
}

fn values(pairs: &[(&str, &str)]) -> Vec<(String, Secret)> {
    let value =
        |(name, value): &(&str, &str)| ((*name).to_owned(), Secret::from((*value).to_owned()));
    pairs.iter().map(value).collect()
}

fn id(id: &str) -> RequestId {
    RequestId(id.to_owned())
}

#[test]
fn a_pairing_shows_its_credentials_in_no_debug_output() {
    let shown = |text: String| assert!(!text.contains("fake-credential"), "{text}");
    let pairing: Pairing = serde_json::from_value(
        json!({"name": "Desk", "token": "fake-credential", "access": "auto"}),
    )
    .unwrap();
    shown(format!("{pairing:?}"));
    let pairing: T3Pairing =
        serde_json::from_value(json!({"url": "http://desk", "code": "fake-credential",
        "environment": "env", "label": "Desk"}))
        .unwrap();
    shown(format!("{pairing:?}"));
    let add: Call = serde_json::from_value(json!({"hosts": {"add": {"address": "ws://desk",
        "code": "fake-credential", "access": null}}}))
    .unwrap();
    shown(format!("{add:?}"));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_secret_answer_reaches_t3_as_its_own_client_sends_it_and_shows_in_no_error() {
    let value = "fake-secret-value";
    let call = ThreadCall::AnswerSecret {
        request: "s1".to_owned(),
        values: values(&[("", value)]),
    };
    assert!(!format!("{call:?}").contains(value), "{call:?}");

    let (fake, thread) = follow_answering(asked(), 1, |tag, payload, id| match tag {
        ANSWER if payload["answer"]["type"] == "decline" => vec![ok(id, json!({}))],
        ANSWER if payload["turnItemId"] == "s1" || payload["answer"]["values"]["user"] == "echo" => vec![fail(
            id,
            json!({"_tag": "Fail", "error": {"message": format!("Expected less than {}", payload["answer"])}}),
        )],
        ANSWER => vec![ok(id, json!({}))],
        _ => vec![ok(id, json!({}))],
    })
    .await;
    let answer = async |item: &str, pairs: &[(&str, &str)]| {
        thread.answer_secret(&id(item), values(pairs)).await
    };
    let quoted = "fake \"secret\" \\ token";
    for (item, pairs) in [
        ("s1", &[("", value)][..]),
        ("s1", &[("", quoted)]),
        ("s2", &[("user", "echo"), ("password", value)]),
    ] {
        let echoed = answer(item, pairs).await.unwrap_err();
        assert!(!echoed.contains("secret"), "{echoed}");
    }
    let filled = [("user", "octocat"), ("password", "pw"), ("code", " ")];
    answer("s2", &filled).await.unwrap();
    answer("s3", &[("user", ""), ("code", "123")])
        .await
        .unwrap();
    thread.decline_secret(&id("s1")).await.unwrap();
    for (item, pairs, reason) in [
        (
            "s2",
            &[("user", "octocat"), ("password", " "), ("code", "1")][..],
            "Enter every value.",
        ),
        ("s2", &[("user", "octocat")], "Enter every value."),
        (
            "s3",
            &[("user", ""), ("code", " ")],
            "Enter at least one value.",
        ),
    ] {
        assert_eq!(answer(item, pairs).await.unwrap_err(), reason);
    }
    let to = |item: &str, answer: Value| json!({"threadId": "thread-1", "turnItemId": item, "answer": answer});
    let sent = fake.payloads(ANSWER);
    assert_eq!(
        sent[3..],
        [
            to(
                "s2",
                json!({"type": "save", "values": {"user": "octocat", "password": "pw"}})
            ),
            to("s3", json!({"type": "save", "values": {"code": "123"}})),
            to("s1", json!({"type": "decline"})),
        ]
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_signing_secret_shows_in_no_debug_output_or_error_and_a_lost_answer_is_told_apart() {
    let secret = "fake \"signing\" secret";
    let change: Call = serde_json::from_value(json!({"host": {"change_task": {"id": "t1",
        "change": {"edit": {"signature": {"check": {"secret": secret, "signature":
            {"header": "x-signature", "encoding": "hex", "prefix": ""}}}}}}}}))
    .unwrap();
    assert!(!format!("{change:?}").contains("signing"), "{change:?}");

    let fake = Fake::start(|_, task, id| match task["title"].as_str() {
        Some("echoed") => vec![fail(
            id,
            json!({"_tag": "Fail", "error": {"message": format!("Expected less than {task}")}}),
        )],
        Some("refused") => vec![fail(
            id,
            json!({"_tag": "Fail", "error": {"message": "Schedule task not found."}}),
        )],
        _ => Vec::new(),
    })
    .await;
    let client = fake.client().await;
    let save = async |title: &str| {
        let signature = json!({"header": "x-signature", "secret": secret});
        let task = json!({"title": title, "schedule": {"signature": signature}});
        crate::host::scheduled_tasks::save(&client, task)
            .await
            .unwrap_err()
    };
    let echoed = save("echoed").await;
    assert!(!echoed.contains("signing\\"), "{echoed}");
    assert_eq!(echoed, "T3 refused the signing secret.");
    let refused = save("refused").await;
    assert!(refused.contains("Schedule task not found."), "{refused}");
    assert!(!answer_lost(&refused));
    let (lost, ()) = tokio::join!(save("lost"), async {
        fake.received("scheduledTasks.upsert", 3).await;
        fake.close();
    });
    assert!(answer_lost(&lost), "{lost}");
}

#[test]
fn a_secret_field_from_a_host_that_knows_no_optional_fields_is_required() {
    let field = json!({"name": "user", "label": "User", "placeholder": null, "secret": false});
    let field: SecretField = serde_json::from_value(field).unwrap();
    assert!(!field.optional);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_pasted_key_is_kept_by_t3_and_shows_in_no_error() {
    let value = "fake-pasted-key";
    let call = Call::Host(HostCall::StorePastedKey {
        thread: "thread-1".to_owned(),
        value: Secret::from(value.to_owned()),
    });
    assert!(!format!("{call:?}").contains(value), "{call:?}");

    let known = Arc::new(AtomicBool::new(false));
    let offered = known.clone();
    let fake = Fake::start(move |tag, payload, id| match tag {
        "server.getConfig" if offered.load(Relaxed) => {
            vec![ok(id, json!({"pastedSecretFiles": true}))]
        }
        STORE if payload["value"] == value => vec![ok(id, json!({"file": "/t3/secrets/files/0a"}))],
        STORE if payload["value"] == "no-file" => vec![ok(id, json!({}))],
        STORE => vec![fail(
            id,
            json!({"_tag": "Fail", "error": {"message": format!("Expected less than {payload}")}}),
        )],
        _ => vec![ok(id, json!({}))],
    })
    .await;
    let client = fake.client().await;
    let store = async |value: &str| {
        store_pasted_key(&client, "thread-1", &Secret::from(value.to_owned())).await
    };
    assert_eq!(store(value).await, Ok(None));
    assert!(fake.payloads(STORE).is_empty());
    known.store(true, Relaxed);
    assert_eq!(
        store(&format!(" {value}\n")).await,
        Ok(Some("/t3/secrets/files/0a".to_owned()))
    );
    assert_eq!(
        fake.payloads(STORE),
        [json!({"threadId": "thread-1", "value": value})]
    );
    let refused = store("fake \"other\" key").await.unwrap_err();
    assert!(!refused.contains("other"), "{refused}");
    assert!(store("no-file").await.is_err());
    assert_eq!(
        fake.payloads(STORE),
        [value, "fake \"other\" key", "no-file"]
            .map(|value| json!({"threadId": "thread-1", "value": value}))
    );
}
