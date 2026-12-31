use std::time::Duration;

use futures_util::{FutureExt, SinkExt, StreamExt};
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
    let t3 = crate::t3::Cli::new(script, dir.to_path_buf());
    let answer = tokio::time::timeout(GUARD, t3.links())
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
    assert!(host.status().now_or_never().is_none());
    assert_eq!(host.waiting().await, 0, "a dropped call waits no more");
    tokio::time::pause();
    let answer = tokio::time::timeout(GUARD, host.status())
        .await
        .expect("the call gives up");
    let error = answer.expect_err("a silent peer fails the call");
    assert!(connection_lost(&error) && answer_lost(&error), "{error}");
}

#[tokio::test]
async fn a_later_probe_ends_a_dead_connection_as_soon_as_the_first() {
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
        std::future::pending::<()>().await;
    });
    let host = Host::connect_to(&url, "token", "test").await.unwrap();
    host.probe().await;
    super::within("the pong to arrive", ponged).await.unwrap();
    tokio::time::pause();
    let probed = tokio::time::timeout(Duration::from_secs(20), async {
        host.probe().await;
        host.status().await
    });
    let error = probed.await.expect("the dead connection ends");
    let error = error.unwrap_err();
    assert!(connection_lost(&error), "{error}");
}

#[tokio::test]
async fn a_silent_thread_open_cannot_block_other_work() {
    let fake = super::fake_t3::Fake::start(|_, _, _| vec![]).await;
    let client = fake.client().await;
    tokio::time::pause();
    let open = crate::Thread::follow(client, "thread".into(), "/repo".into());
    assert!(
        tokio::time::timeout(GUARD, open)
            .await
            .expect("opening ends")
            .is_err()
    );
}

#[tokio::test]
async fn a_silent_t3_cannot_hold_up_the_first_watch_value() {
    let fake = super::fake_t3::Fake::start(|_, _, _| vec![]).await;
    let host = fake.host().await;
    tokio::time::pause();
    let setup = crate::host::provider_setup::SetupClient {
        name: "test".into(),
        same_machine: true,
    };
    let (tasks, providers) = tokio::join!(
        tokio::time::timeout(GUARD, host.watch_scheduled_tasks()),
        tokio::time::timeout(GUARD, host.provider_setup("work", &setup)),
    );
    assert!(tasks.expect("the first watch value").is_err());
    assert!(providers.expect("the provider status").is_err());
}
