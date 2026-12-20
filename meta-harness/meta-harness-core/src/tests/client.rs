use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use serde_json::json;
use tokio_tungstenite::tungstenite::Message;

use super::fake_t3::{Fake, fail, frame, ok};
use super::{until, within};
use crate::t3::Client;

async fn reconnected(fake: &Fake, client: &Client) {
    fake.accepted(2).await;
    until("the client reconnects".to_owned(), || client.connected()).await;
}

fn spawn_call(
    client: &Client,
    tag: &'static str,
) -> tokio::task::JoinHandle<Result<serde_json::Value, String>> {
    tokio::spawn({
        let client = client.clone();
        async move { client.call(tag, json!({})).await }
    })
}

#[tokio::test(flavor = "multi_thread")]
async fn a_failed_call_returns_t3_s_message_not_its_cause_json() {
    let cause = json!([{"_tag": "Fail", "error": {"_tag": "LaunchError",
        "message": "Provider instance \"nosuch\" is disabled."}}]);
    let fake = Fake::start(move |_, _, id| vec![fail(id, cause.clone())]).await;
    let error = fake.client().await.call("x", json!({})).await.unwrap_err();
    assert_eq!(error, "Provider instance \"nosuch\" is disabled.");
}

#[tokio::test(flavor = "multi_thread")]
async fn frames_without_a_request_and_batches_are_read_and_malformed_ones_skipped() {
    let fake = Fake::start(|_, _, id| {
        vec![
            Message::Ping(Vec::new().into()),
            Message::Text("not JSON".into()),
            frame(json!({"_tag": "Pong"})),
            frame(json!([
                {"_tag": "Pong"},
                {"_tag": "Exit", "requestId": id, "exit": {"_tag": "Success", "value": 7}},
            ])),
        ]
    })
    .await;
    let client = fake.client().await;
    assert_eq!(client.call("x", json!({})).await, Ok(json!(7)));
    assert_eq!(client.call("x", json!({})).await, Ok(json!(7)));
    assert_eq!(fake.connections(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_call_waiting_for_t3_fails_when_the_connection_closes_and_later_calls_fail() {
    let fake = Fake::start(|_, _, _| Vec::new()).await;
    let client = fake.client().await;
    let mut items = client.stream("subscribe", json!({})).await.unwrap();
    fake.received("subscribe", 1).await;
    let call = spawn_call(&client, "x");
    fake.received("x", 1).await;
    fake.close();
    let answer = within("the call fails", call).await.unwrap();
    assert!(answer.is_err());

    assert!(
        within("the stream ends after retries fail", items.recv())
            .await
            .is_none()
    );
    let answer = within("the call ends", client.call("x", json!({}))).await;
    assert!(answer.is_err());
    let opened = within(
        "the stream opens or fails",
        client.stream("subscribe", json!({})),
    )
    .await;
    assert!(opened.is_err());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_dropped_stream_or_call_is_interrupted_or_forgotten_on_t3() {
    let fake = Fake::start(|_, _, _| Vec::new()).await;
    let client = fake.client().await;
    let items = client.stream("subscribe", json!({})).await.unwrap();
    fake.received("subscribe", 1).await;
    let id = fake.request_id("subscribe");
    assert_eq!(client.waiting(), 1);
    drop(items);
    fake.interrupted(&id).await;
    assert_eq!(client.waiting(), 0);

    let call = spawn_call(&client, "slow");
    fake.received("slow", 1).await;
    assert_eq!(client.waiting(), 1);
    call.abort();
    assert!(call.await.unwrap_err().is_cancelled());
    assert_eq!(client.waiting(), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_call_in_flight_when_t3_drops_the_connection_fails_and_is_not_sent_again() {
    let fake = Fake::start(|_, payload, id| {
        if payload["retry"] == true {
            vec![ok(id, json!(7))]
        } else {
            Vec::new()
        }
    })
    .await;
    let client = fake.client().await;
    let call = spawn_call(&client, "x");
    fake.received("x", 1).await;
    fake.drop_connection();
    let answer = within("the call ends", call).await.unwrap();
    assert!(answer.is_err());
    reconnected(&fake, &client).await;
    assert_eq!(client.call("x", json!({"retry": true})).await, Ok(json!(7)));
    assert_eq!(fake.payloads("x"), vec![json!({}), json!({"retry": true})]);
}

#[tokio::test(flavor = "multi_thread")]
async fn closing_a_client_hangs_up_on_a_healthy_t3_and_ends_its_requests() {
    let fake = Fake::start(|_, _, _| Vec::new()).await;
    let client = fake.client().await;
    let mut items = client.stream("subscribe", json!({})).await.unwrap();
    let pending = spawn_call(&client, "slow");
    fake.received("slow", 1).await;
    client.close();
    drop(client);
    fake.hung_up(1).await;
    assert!(within("the stream ends", items.recv()).await.is_none());
    within("the call ends", pending).await.unwrap().unwrap_err();
    assert_eq!(fake.connections(), 1, "a closed client does not reconnect");
}

#[tokio::test(flavor = "multi_thread")]
async fn close_ends_a_subscription_and_drops_a_reconnect_waiting_on_a_token() {
    use tokio::io::AsyncWriteExt;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let serving = tokio::spawn(async move {
        let mut socket = tokio_tungstenite::accept_async(listener.accept().await.unwrap().0)
            .await
            .unwrap();
        use futures_util::StreamExt;
        socket.next().await.unwrap().unwrap();
        drop(socket);
        let mut next = listener.accept().await.unwrap().0;
        use tokio::io::AsyncReadExt;
        assert!(next.read(&mut [0; 4096]).await.unwrap() > 0);
        next.write_all(b"HTTP/1.1 401 Unauthorized\r\nContent-Length: 0\r\n\r\n")
            .await
            .unwrap();
    });
    let (issued, probe) = (Arc::new(AtomicUsize::new(0)), Arc::new(()));
    let (counter, weak) = (issued.clone(), Arc::downgrade(&probe));
    let client = Client::connect(&origin, move || {
        let first = counter.fetch_add(1, Ordering::SeqCst) == 0;
        let pin = weak.upgrade();
        Box::pin(async move {
            let _pin = pin;
            if !first {
                std::future::pending::<()>().await;
            }
            Ok("token".to_owned())
        })
    })
    .await
    .unwrap();
    let mut items = client.stream("subscribe", json!({})).await.unwrap();
    within("reconnect refused", serving).await.unwrap();
    until("a reconnect".into(), || issued.load(Ordering::SeqCst) >= 2).await;
    client.close();
    assert_eq!(within("the subscription ends", items.recv()).await, None);
    until("the token request dropped".into(), || {
        Arc::strong_count(&probe) == 1
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_http_path_reads_only_t3s_own_api_routes() {
    let fake = Fake::start(|_, _, _| Vec::new()).await;
    let client = fake.client().await;
    for address in [
        "https://example.com/api/assets/token/pixel.png",
        "//example.com/api/assets/token/pixel.png",
        "/api/../login",
        "/login",
    ] {
        let error = client.http.get(address).await.unwrap_err();
        assert!(error.contains("own"), "{address}: {error}");
    }
}
