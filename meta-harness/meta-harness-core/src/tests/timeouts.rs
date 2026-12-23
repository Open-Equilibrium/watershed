use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use serde_json::json;
use tokio::net::TcpListener;
use tokio_tungstenite::tungstenite::Message;

use crate::remote::{Host, answer_lost, connection_lost};

const GUARD: Duration = Duration::from_secs(600);

#[cfg(unix)]
#[tokio::test(start_paused = true)]
async fn a_t3_command_that_never_finishes_gives_up() {
    let dir = super::Dir::new();
    let script = dir.join("t3");
    super::executable(&script, "#!/bin/sh\nsleep 600\n");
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
    tokio::spawn(async move {
        let (socket, _) = listener.accept().await.unwrap();
        let mut socket = tokio_tungstenite::accept_async(socket).await.unwrap();
        for _ in ["ping", "call"] {
            if socket.next().await.unwrap().unwrap().is_text() {
                let answer = json!({"id": 1, "error": "no"}).to_string();
                socket.send(Message::Text(answer.into())).await.unwrap();
            }
            socket.flush().await.unwrap();
        }
        std::future::pending::<()>().await;
    });
    let host = Host::connect_to(&url, "token", "test").await.unwrap();
    host.probe().await;
    let answer = super::within("an answer after the pong", host.status()).await;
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
