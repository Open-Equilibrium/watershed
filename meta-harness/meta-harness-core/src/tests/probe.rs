use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use serde_json::json;
use tokio::io::{AsyncReadExt, AsyncWriteExt, DuplexStream, duplex};
use tokio::time::{Instant, sleep, timeout};
use tokio_tungstenite::tungstenite::Message;

use crate::remote::{Host, connection_lost};

const SECOND: Duration = Duration::from_secs(1);
const GUARD: Duration = Duration::from_secs(120);
const MANY: usize = 8 * 1024 * 1024;

async fn carry(
    mut from: tokio::io::ReadHalf<DuplexStream>,
    mut to: tokio::io::WriteHalf<DuplexStream>,
    each_second: usize,
) {
    let mut piece = vec![0; each_second / 10];
    while let Ok(count @ 1..) = from.read(&mut piece).await {
        sleep(SECOND.mul_f64(count as f64 / each_second as f64)).await;
        if to.write_all(&piece[..count]).await.is_err() {
            break;
        }
    }
}

async fn linked(up: usize, down: usize, answer: String) -> Host {
    let (client, near) = duplex(256 * 1024);
    let (far, server) = duplex(64 * 1024);
    let (near_out, near_in) = tokio::io::split(near);
    let (far_out, far_in) = tokio::io::split(far);
    tokio::spawn(carry(near_out, far_in, up));
    tokio::spawn(carry(far_out, near_in, down));
    tokio::spawn(async move {
        let config = Some(crate::api::socket_config());
        let socket = tokio_tungstenite::accept_async_with_config(server, config).await;
        let mut socket = socket.unwrap();
        while let Some(Ok(message)) = socket.next().await {
            if message.is_text() {
                let answer = Message::Text(answer.clone().into());
                let _ = socket.send(answer).await;
            }
        }
    });
    Host::over(client).await
}

async fn until_answered<T>(call: impl Future<Output = T>, meanwhile: impl Future) -> T {
    let both = async {
        tokio::pin!(call);
        tokio::select! {
            answer = &mut call => answer,
            _ = meanwhile => call.await,
        }
    };
    timeout(GUARD, both).await.expect("an answer in time")
}

#[tokio::test(start_paused = true)]
async fn a_probe_leaves_a_link_that_is_busy_with_one_long_message() {
    let refused = json!({"id": 1, "error": "no"}).to_string();
    let host = linked(MANY / 40, MANY, refused).await;
    let long = "x".repeat(MANY);
    let upload = host.lookup_repository(&long);
    let probes = async {
        for _ in 0..4 {
            sleep(SECOND * 4).await;
            host.probe().await;
        }
    };
    let answer = until_answered(upload, probes).await;
    assert_eq!(answer.unwrap_err(), "no");

    let long = json!({"id": 1, "error": long}).to_string();
    let host = linked(MANY, MANY / 40, long).await;
    let download = host.status();
    let probe = async {
        sleep(SECOND * 2).await;
        host.probe().await;
    };
    let answer = until_answered(download, probe).await;
    assert_eq!(answer.unwrap_err().len(), MANY);
}

#[tokio::test(start_paused = true)]
async fn neither_waiting_frames_nor_more_probes_nor_small_calls_keep_a_dead_link() {
    let (client, server) = duplex(64 * 1024);
    let (held, wait) = tokio::sync::oneshot::channel::<()>();
    tokio::spawn(async move {
        let mut socket = tokio_tungstenite::accept_async(server).await.unwrap();
        for _ in 0..100 {
            let ping = Message::Ping(vec![0; 100].into());
            socket.send(ping).await.unwrap();
        }
        let _ = wait.await;
    });
    let host = Host::over(client).await;
    let asked = Instant::now();
    let status = async {
        host.probe().await;
        host.status().await
    };
    let busy = async {
        for _ in 0..20 {
            sleep(SECOND).await;
            host.probe().await;
            let _ = timeout(SECOND / 10, host.providers()).await;
        }
    };
    let answer = until_answered(status, busy).await;
    let error = answer.unwrap_err();
    assert!(connection_lost(&error), "{error}");
    assert!(asked.elapsed() < SECOND * 7, "{:?}", asked.elapsed());
    drop(held);
}
