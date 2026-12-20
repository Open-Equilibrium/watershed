use std::path::Path;
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use serde_json::json;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::Message;

use super::{Dir, put, within};
use crate::api::{self, Reply};
use crate::remote::{Host, connection_lost};

#[tokio::test(flavor = "multi_thread")]
async fn a_call_dropped_before_its_answer_stops_waiting_for_it() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("ws://{}", listener.local_addr().unwrap());
    tokio::spawn(async move {
        let (socket, _) = listener.accept().await.unwrap();
        let mut socket = tokio_tungstenite::accept_async(socket).await.unwrap();
        while socket.send(Message::Ping(Vec::new().into())).await.is_ok() {
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    });
    let host = Host::connect_to(&url, "token", "test").await.unwrap();
    for _ in 0..5 {
        let _ = tokio::time::timeout(Duration::from_millis(50), host.hosts()).await;
    }
    assert_eq!(host.waiting().await, 0);
}

#[tokio::test]
async fn a_stream_error_ends_its_answer_even_while_the_producer_stays_open() {
    let (out, mut sent) = tokio::sync::mpsc::channel(8);
    let items = futures_util::stream::iter([Err::<serde_json::Value, String>("broke".to_owned())])
        .chain(futures_util::stream::pending());
    tokio::time::timeout(
        Duration::from_secs(5),
        crate::service::answer(&out, 7, serde_json::Value::Null, items),
    )
    .await
    .expect("the answer ends after its error");
    let mut texts = Vec::new();
    while let Ok(Message::Text(text)) = sent.try_recv() {
        texts.push(text.to_string());
    }
    assert_eq!(texts.len(), 2, "the ok reply and the error only");
    assert!(texts[1].contains("broke"));
}

async fn streaming_peer(replies: fn(u64) -> Vec<Reply>) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("ws://{}", listener.local_addr().unwrap());
    tokio::spawn(async move {
        let (socket, _) = listener.accept().await.unwrap();
        let mut socket = tokio_tungstenite::accept_async(socket).await.unwrap();
        let Some(Ok(Message::Text(text))) = socket.next().await else {
            return;
        };
        let Ok(api::Request::Stream { id, .. }) = serde_json::from_str(&text) else {
            return;
        };
        for reply in replies(id) {
            let text = serde_json::to_string(&reply).unwrap();
            socket.send(Message::Text(text.into())).await.unwrap();
        }
    });
    url
}

#[tokio::test(flavor = "multi_thread")]
async fn a_remote_stream_cut_short_by_a_dropped_link_is_an_error_not_an_end() {
    let url = streaming_peer(|id| {
        vec![
            Reply::Ok {
                id,
                ok: json!(null),
            },
            Reply::Item {
                id,
                item: json!(null),
            },
        ]
    })
    .await;
    let host = Host::connect_to(&url, "token", "test").await.unwrap();
    let mut announcements = host.agent_announcements().await.unwrap();
    assert_eq!(
        within("the first announcement", announcements.recv()).await,
        Ok(Some(()))
    );
    assert!(
        within("the end of the stream", announcements.recv())
            .await
            .is_err()
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn an_error_the_remote_stream_reports_reaches_its_consumer() {
    let url = streaming_peer(|id| {
        vec![
            Reply::Ok {
                id,
                ok: json!(null),
            },
            Reply::Error {
                id,
                error: "T3 stopped the stream".to_owned(),
            },
        ]
    })
    .await;
    let host = Host::connect_to(&url, "token", "test").await.unwrap();
    let mut announcements = host.agent_announcements().await.unwrap();
    assert_eq!(
        within("the reported error", announcements.recv()).await,
        Err("T3 stopped the stream".to_owned())
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn an_item_the_consumer_cannot_read_is_an_error_not_an_end() {
    let url = streaming_peer(|id| {
        vec![
            Reply::Ok {
                id,
                ok: json!(null),
            },
            Reply::Item {
                id,
                item: json!("not nothing"),
            },
        ]
    })
    .await;
    let host = Host::connect_to(&url, "token", "test").await.unwrap();
    let mut announcements = host.agent_announcements().await.unwrap();
    assert!(
        within("the unreadable item", announcements.recv())
            .await
            .is_err_and(|error| error.starts_with("Meta-Harness answered unexpectedly"))
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_consumer_that_falls_behind_gets_an_error_not_a_truncated_end() {
    let url = streaming_peer(|id| {
        std::iter::once(Reply::Ok {
            id,
            ok: json!(null),
        })
        .chain((0..4200).map(|_| Reply::Item {
            id,
            item: json!(null),
        }))
        .collect()
    })
    .await;
    let host = Host::connect_to(&url, "token", "test").await.unwrap();
    let mut announcements = host.agent_announcements().await.unwrap();
    tokio::time::sleep(Duration::from_millis(500)).await;
    let end = loop {
        match within("the stream", announcements.recv()).await {
            Ok(Some(())) => {}
            end => break end,
        }
    };
    assert!(end.is_err(), "a cancelled stream is not a complete one");
}

async fn refusing_peer(reply: &'static [u8]) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("ws://{}", listener.local_addr().unwrap());
    tokio::spawn(async move {
        let (socket, _) = listener.accept().await.unwrap();
        let (reader, mut writer) = socket.into_split();
        let mut lines = BufReader::new(reader).lines();
        while let Some(line) = lines.next_line().await.unwrap() {
            if line.is_empty() {
                break;
            }
        }
        writer.write_all(reply).await.unwrap();
    });
    url
}

#[tokio::test(flavor = "multi_thread")]
async fn a_refused_connection_says_why_and_is_not_retried() {
    type Refusal = (&'static [u8], fn(&str) -> String);
    let cases: [Refusal; 2] = [
        (
            b"HTTP/1.1 426 Upgrade Required\r\nmeta-harness-api: 1\r\ncontent-length: 0\r\nconnection: close\r\n\r\n",
            |_| format!(
                "Meta-Harness speaks API version 1; this client needs {}. Restart Meta-Harness, or update whichever side is older.",
                crate::api::API_VERSION
            ),
        ),
        (
            b"HTTP/1.1 401 Unauthorized\r\ncontent-length: 0\r\nconnection: close\r\n\r\n",
            |url| format!("Meta-Harness at {url} no longer accepts this device's pairing; pair this device again."),
        ),
    ];
    for (reply, expected) in cases {
        let url = refusing_peer(reply).await;
        let error = Host::connect_to(&url, "token", "test")
            .await
            .err()
            .expect("the connection is refused");
        assert_eq!(error, expected(&url));
        assert!(
            !connection_lost(&error),
            "a refusal is not retried: {error}"
        );
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_connection_file_whose_token_is_refused_says_to_restart_meta_harness() {
    let home = Dir::new();
    let url = refusing_peer(
        b"HTTP/1.1 401 Unauthorized\r\ncontent-length: 0\r\nconnection: close\r\n\r\n",
    )
    .await;
    put(
        home.join(crate::service::CONNECTION_FILE),
        serde_json::json!({"url": url, "token": "token"}).to_string(),
    );
    let error = Host::connect(&home, "test")
        .await
        .err()
        .expect("the connection is refused");
    assert_eq!(
        error,
        format!(
            "Meta-Harness at {url} does not accept the token in connection.json; restart Meta-Harness."
        )
    );
}

#[tokio::test]
async fn pairing_refuses_an_address_that_is_not_ws_before_connecting() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    let error = crate::remote::pair(&address, "CODE", "test")
        .await
        .unwrap_err();
    assert_eq!(
        error,
        "Enter the address as ws://HOST:PORT, as meta invite prints it."
    );
    assert!(
        tokio::time::timeout(Duration::from_millis(200), listener.accept())
            .await
            .is_err()
    );
}

async fn preview_service(listener: TcpListener, ended: mpsc::UnboundedSender<u64>) {
    let (socket, _) = listener.accept().await.unwrap();
    let mut socket = tokio_tungstenite::accept_async(socket).await.unwrap();
    while let Some(Ok(Message::Text(text))) = socket.next().await {
        let reply = match serde_json::from_str::<api::Request>(&text).unwrap() {
            api::Request::Call { id, call } => {
                let ok = match *call {
                    api::Call::Project {
                        call: api::ProjectCall::Threads,
                        ..
                    } => json!([]),
                    _ => json!(null),
                };
                Reply::Ok { id, ok }
            }
            api::Request::Stream { id, .. } => Reply::Ok {
                id,
                ok: json!(null),
            },
            api::Request::Cancel { cancel } => {
                let _ = ended.send(cancel);
                continue;
            }
            api::Request::Credit { .. } => continue,
        };
        let text = serde_json::to_string(&reply).unwrap();
        socket.send(Message::Text(text.into())).await.unwrap();
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn an_idle_preview_relay_ends_its_tunnel_and_an_active_one_stays_open() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("ws://{}", listener.local_addr().unwrap());
    let (ended, mut cancelled) = mpsc::unbounded_channel();
    tokio::spawn(preview_service(listener, ended));
    let host = Host::connect_to(&url, "token", "test").await.unwrap();
    let thread = host
        .project(Path::new("/repo"))
        .await
        .unwrap()
        .open("thread")
        .await
        .unwrap();
    let preview = thread
        .preview_with_idle(3000, 0, Duration::from_millis(500))
        .await
        .unwrap();
    let mut socket = TcpStream::connect(("127.0.0.1", preview.local_port()))
        .await
        .unwrap();
    for _ in 0..10 {
        socket.write_all(b"ping").await.unwrap();
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    let mut probe = [0u8; 1];
    assert!(
        tokio::time::timeout(Duration::from_millis(50), socket.read(&mut probe))
            .await
            .is_err(),
        "a relay with bytes in motion stays open"
    );
    let mut rest = Vec::new();
    within("the idle relay closes", socket.read_to_end(&mut rest))
        .await
        .unwrap();
    within("the tunnel ends at the service", cancelled.recv())
        .await
        .expect("the tunnel ends");
    drop(preview);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_host_that_starts_a_requested_thread_under_another_id_is_refused() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("ws://{}", listener.local_addr().unwrap());
    tokio::spawn(async move {
        let (socket, _) = listener.accept().await.unwrap();
        let mut socket = tokio_tungstenite::accept_async(socket).await.unwrap();
        while let Some(Ok(Message::Text(text))) = socket.next().await {
            let api::Request::Call { id, call } = serde_json::from_str(&text).unwrap() else {
                continue;
            };
            let ok = match *call {
                api::Call::Project {
                    call: api::ProjectCall::Start(_),
                    ..
                } => json!("thread-ffffffffffffffffffffffff"),
                _ => json!([]),
            };
            let reply = json!({"id": id, "ok": ok}).to_string();
            socket.send(Message::Text(reply.into())).await.unwrap();
        }
    });
    let host = Host::connect_to(&url, "token", "test").await.unwrap();
    let project = host.project(Path::new("/work/app")).await.unwrap();
    let start = crate::StartThread {
        text: "hello".to_owned(),
        model: crate::ModelChoice {
            instance: "scripted".to_owned(),
            model: "scripted".to_owned(),
            options: Vec::new(),
        },
        workspace: crate::Workspace::Checkout,
        permissions: crate::Permissions::FullAccess,
        message_id: None,
        thread: Some("thread-0123456789abcdef01234567".to_owned()),
        title: None,
        outgoing: Default::default(),
    };
    let error = project
        .start(start)
        .await
        .err()
        .expect("the start is refused");
    assert_eq!(
        error,
        "The host started the thread as thread-ffffffffffffffffffffffff, not as thread-0123456789abcdef01234567; update Meta-Harness on that host."
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn branch_pull_requests_are_read_once_per_refresh_not_per_page_or_search() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("ws://{}", listener.local_addr().unwrap());
    let (asked, mut reads) = mpsc::unbounded_channel();
    tokio::spawn(async move {
        let (socket, _) = listener.accept().await.unwrap();
        let mut socket = tokio_tungstenite::accept_async(socket).await.unwrap();
        while let Some(Ok(Message::Text(text))) = socket.next().await {
            let api::Request::Call { id, call } = serde_json::from_str(&text).unwrap() else {
                continue;
            };
            let ok = match *call {
                api::Call::Git {
                    call: api::GitCall::RemoteBranches { .. },
                    ..
                } => json!({"branches": [{"name": "feature", "remote": "origin",
                    "default": false}], "next": 1, "total": 2}),
                api::Call::Git {
                    call: api::GitCall::BranchPullRequests,
                    ..
                } => {
                    asked.send(()).unwrap();
                    json!({"pull_requests": [{"number": 42, "title": "Change it",
                        "url": "https://github.com/owner/repo/pull/42", "author": null,
                        "head": "feature", "base": "main", "state": "open",
                        "updated": "2026-11-16T10:00:00.000Z", "checks_state": "failing", "draft": false,
                        "review_decision": null, "repository": "owner/repo",
                        "created": "2026-11-15T10:00:00.000Z", "labels": [],
                        "review_requested": false}],
                        "problems": [], "reason": null})
                }
                _ => json!(null),
            };
            let reply = json!({"id": id, "ok": ok}).to_string();
            socket.send(Message::Text(reply.into())).await.unwrap();
        }
    });
    let host = Host::connect_to(&url, "token", "test").await.unwrap();
    let git = host.git(Path::new("/work/app")).unwrap();
    let mut counted = 0;
    for (query, cursor, reads_now) in [("", 0, 1), ("", 50, 0), ("fea", 0, 0), ("fea", 0, 1)] {
        let listed = git.remote_branches(query, cursor, 50).await.unwrap();
        assert_eq!(
            listed.branches[0]
                .pull_request
                .as_ref()
                .map(|pull| pull.number),
            Some(42),
            "{query} {cursor}"
        );
        let mut read = 0;
        while reads.try_recv().is_ok() {
            read += 1;
        }
        assert_eq!(read, reads_now, "{query} {cursor}");
        counted += read;
    }
    assert_eq!(counted, 2);
}
