use serde_json::{Value, json};

use super::fake_t3::{fail, ok};
use super::thread::{follow_answering, projection, run};
use crate::api::ThreadCall;
use crate::event::{RequestId, Secret};

const ANSWER: &str = "secrets.answerRequest";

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
        ANSWER if payload["turnItemId"] == "s1" => vec![fail(
            id,
            json!({"_tag": "Fail", "error": {"message": format!("Expected less than {}", payload["answer"])}}),
        )],
        ANSWER => vec![ok(id, json!({}))],
        _ => vec![ok(id, json!({}))],
    })
    .await;
    for secret in [value, "fake \"secret\" \\ token"] {
        let echoed = thread
            .answer_secret(&id("s1"), values(&[("", secret)]))
            .await;
        assert!(!echoed.unwrap_err().contains("secret"));
    }
    let pair = values(&[("user", "octocat"), ("password", "pw")]);
    thread.answer_secret(&id("s2"), pair).await.unwrap();
    thread.decline_secret(&id("s1")).await.unwrap();
    let blank = values(&[("user", "octocat"), ("password", " ")]);
    let blank = thread.answer_secret(&id("s2"), blank).await;
    assert_eq!(blank.unwrap_err(), "Enter every value.");
    let to = |item: &str, answer: Value| json!({"threadId": "thread-1", "turnItemId": item, "answer": answer});
    let sent = fake.payloads(ANSWER);
    assert_eq!(
        sent[2..],
        [
            to(
                "s2",
                json!({"type": "save", "values": {"user": "octocat", "password": "pw"}})
            ),
            to("s1", json!({"type": "decline"})),
        ]
    );
}
