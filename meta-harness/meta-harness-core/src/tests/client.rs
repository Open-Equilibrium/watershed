use futures_util::future::BoxFuture;
use serde_json::json;
use tokio::io::AsyncReadExt;
use tokio::net::TcpListener;
use tokio_tungstenite::accept_async;
use tokio_tungstenite::tungstenite::Message;

use super::fake_t3::{Fake, ok};
use super::{until, within};
use crate::t3::Client;

#[tokio::test(flavor = "multi_thread")]
async fn a_call_in_flight_when_t3_drops_the_connection_fails_and_is_not_sent_again() {
    let fake = Fake::start(|_, payload, id| match payload["retry"] == true {
        true => vec![Message::Text("not JSON".into()), ok(id, json!(7))],
        false => Vec::new(),
    })
    .await;
    let client = fake.client().await;
    let call = tokio::spawn({
        let client = client.clone();
        async move { client.call("x", json!({})).await }
    });
    fake.received("x", 1).await;
    fake.drop_connection();
    assert!(within("the call ends", call).await.unwrap().is_err());
    fake.accepted(2).await;
    until("the client reconnects".to_owned(), || client.connected()).await;
    assert_eq!(client.call("x", json!({"retry": true})).await, Ok(json!(7)));
    assert_eq!(fake.payloads("x"), vec![json!({}), json!({"retry": true})]);
    client.close();
    assert!(client.open().is_err());
    fake.hung_up(1).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn closing_a_client_drops_a_reconnect_that_is_still_opening() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let issue = || -> BoxFuture<'static, _> { Box::pin(async { Ok("token".to_owned()) }) };
    let first = async { accept_async(listener.accept().await.unwrap().0).await };
    let (client, socket) = tokio::join!(Client::connect(&origin, issue, || true), first);
    drop(socket);
    let mut next = listener.accept().await.unwrap().0;
    assert!(next.read(&mut [0; 4096]).await.unwrap() > 0);
    client.unwrap().close();
    let _ = within(
        "the reconnect is dropped",
        next.read_to_end(&mut Vec::new()),
    )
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

#[tokio::test(flavor = "multi_thread")]
async fn a_dropped_request_is_forgotten_and_a_gone_t3_ends_every_stream() {
    let fake = Fake::start(|_, _, _| Vec::new()).await;
    let client = fake.client().await;
    let items = client.stream("subscribe", json!({})).await.unwrap();
    fake.received("subscribe", 1).await;
    let id = fake.request_id("subscribe");
    drop(items);
    fake.interrupted(&id).await;
    let call = tokio::spawn({
        let client = client.clone();
        async move { client.call("slow", json!({})).await }
    });
    fake.received("slow", 1).await;
    call.abort();
    assert!(call.await.unwrap_err().is_cancelled());
    assert_eq!(client.waiting(), 0);
    let mut items = client.stream("subscribe", json!({})).await.unwrap();
    fake.received("subscribe", 2).await;
    fake.close();
    assert!(within("the stream ends", items.recv()).await.is_none());
    assert!(client.call("x", json!({})).await.is_err());
}

#[tokio::test]
async fn a_long_call_can_finish_after_an_ordinary_call_times_out() {
    let fake = Fake::start(|_, _, _| Vec::new()).await;
    let client = fake.client().await;
    let publish = "sourceControl.publishRepository";
    let call = tokio::spawn({
        let client = client.clone();
        async move { client.call(publish, json!({})).await }
    });
    fake.received(publish, 1).await;
    tokio::time::pause();
    let read = client.call("server.getConfig", json!({}));
    let error = tokio::time::timeout(std::time::Duration::from_secs(121), read)
        .await
        .expect("ordinary request timed out")
        .unwrap_err();
    assert!(crate::remote::answer_lost(&error));
    tokio::time::advance(std::time::Duration::from_secs(60)).await;
    tokio::time::resume();
    fake.answer(ok(&fake.request_id(publish), json!(7)));
    assert_eq!(within("published", call).await.unwrap(), Ok(json!(7)));
    assert_eq!(fake.payloads(publish).len(), 1);
}
