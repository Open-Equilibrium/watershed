use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use serde_json::json;
use tokio::net::TcpListener;
use tokio_tungstenite::tungstenite::Message;

use crate::remote::{Host, answer_lost, connection_lost};

const GUARD: Duration = Duration::from_secs(600);

#[cfg(unix)]
#[tokio::test]
async fn a_t3_command_that_never_finishes_gives_up() {
    let dir = super::Dir::new();
    let script = dir.join("t3");
    let script = super::fake_t3(&script, "exec sleep 600").await;
    tokio::time::pause();
    let answer = tokio::time::timeout(GUARD, crate::t3::links(&script, &dir))
        .await
        .expect("the command gives up");
    let error = answer.err().expect("it fails");
    assert!(error.contains("longer than"), "{error}");
}

#[tokio::test]
async fn a_peer_that_goes_silent_after_connecting_fails_its_calls() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("ws://{}", listener.local_addr().unwrap());
    tokio::spawn(async move {
        let mut held = Vec::new();
        while let Ok((socket, _)) = listener.accept().await {
            if let Ok(connection) = tokio_tungstenite::accept_async(socket).await {
                held.push(connection);
            }
        }
    });
    let host = Host::connect_to(&url, "token", "test").await.unwrap();
    tokio::time::pause();
    let answer = tokio::time::timeout(GUARD, host.status())
        .await
        .expect("the call gives up");
    let error = answer.expect_err("a silent peer fails the call");
    assert!(connection_lost(&error) && answer_lost(&error), "{error}");
}

#[tokio::test]
async fn a_probe_ends_a_dead_connection_soon_and_leaves_a_live_one() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("ws://{}", listener.local_addr().unwrap());
    let (answered, ponged) = tokio::sync::oneshot::channel();
    tokio::spawn(async move {
        let (socket, _) = listener.accept().await.unwrap();
        let mut socket = tokio_tungstenite::accept_async(socket).await.unwrap();
        assert!(socket.next().await.unwrap().unwrap().is_ping());
        let behind = Message::Ping("behind the pong".into());
        socket.send(behind).await.unwrap();
        while !socket.next().await.unwrap().unwrap().is_pong() {}
        answered.send(()).unwrap();
        while !socket.next().await.unwrap().unwrap().is_text() {}
        let answer = json!({"id": 1, "error": "no"}).to_string();
        socket.send(Message::Text(answer.into())).await.unwrap();
        std::future::pending::<()>().await;
    });
    let host = Host::connect_to(&url, "token", "test").await.unwrap();
    host.probe().await;
    super::within("the pong to arrive", ponged).await.unwrap();
    tokio::time::pause();
    tokio::time::sleep(Duration::from_secs(20)).await;
    tokio::time::resume();
    let answer = super::within("an answer without other traffic", host.status()).await;
    assert_eq!(answer.unwrap_err(), "no");
    tokio::time::pause();
    let twenty = Duration::from_secs(20);
    let quiet = tokio::time::timeout(twenty, host.status()).await;
    assert!(quiet.is_err(), "a live connection stays");
    let probed = tokio::time::timeout(twenty, async {
        host.probe().await;
        host.status().await
    });
    let error = probed.await.expect("the dead connection ends");
    let error = error.unwrap_err();
    assert!(connection_lost(&error), "{error}");
}
