use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use futures_util::{FutureExt, SinkExt, StreamExt};
use serde_json::json;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpListener;
use tokio_tungstenite::tungstenite::Message;

use super::{Dir, put, within};
use crate::api;
use crate::remote::{Host, OlderSide, connection_lost, older_side, pair};

#[tokio::test]
async fn refused_remote_is_a_lost_connection_not_a_local_installation_problem() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("ws://{}", listener.local_addr().unwrap());
    drop(listener);
    let error = Host::connect_to(&url, "", "test").await.err().unwrap();
    assert!(connection_lost(&error));
    assert!(!error.contains("meta service install"));
}

#[tokio::test]
async fn a_stream_distinguishes_failures_from_clean_completion() {
    for (count, last, reason) in [
        (1, Some(json!({"end":null})), ""),
        (1, None, "Meta-Harness closed"),
        (0, Some(json!({"error":"T3 stopped"})), "T3 stopped"),
        (
            0,
            Some(json!({"item":"malformed"})),
            "Meta-Harness answered unexpectedly",
        ),
        (4200, None, "The stream fell behind"),
    ] {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("ws://{}", listener.local_addr().unwrap());
        let peer = tokio::spawn(async move {
            let (socket, _) = listener.accept().await.unwrap();
            let mut socket = tokio_tungstenite::accept_async(socket).await.unwrap();
            let request = socket.next().await.unwrap().unwrap();
            let api::Request::Stream { id, .. } =
                serde_json::from_slice(&request.into_data()).unwrap()
            else {
                panic!("expected a stream")
            };
            let send = std::iter::once(json!({"ok":null}))
                .chain((0..count).map(|_| json!({"item":null})))
                .chain(last);
            for mut reply in send {
                reply["id"] = json!(id);
                socket
                    .send(Message::Text(reply.to_string().into()))
                    .await
                    .unwrap();
            }
        });
        let host = Host::connect_to(&url, "token", "test").await.unwrap();
        let mut stream = host.agent_announcements().await.unwrap();
        within("stream peer", peer).await.unwrap();
        super::within("stream failure", async {
            while host.waiting().await != 0 {
                tokio::task::yield_now().await;
            }
            let mut received = 0;
            loop {
                match stream.recv().await {
                    Ok(Some(())) => received += 1,
                    Ok(None) => {
                        assert_eq!(reason, "");
                        break;
                    }
                    Err(error) => {
                        assert!(!reason.is_empty() && error.starts_with(reason), "{error}");
                        break;
                    }
                }
            }
            if count > 1 {
                assert!((1..count).contains(&received));
            } else {
                assert_eq!(received, count);
            }
        })
        .await;
    }
}

#[tokio::test]
async fn an_answer_waits_while_too_much_is_not_sent_yet() {
    let (out, _unsent) = crate::service::Outgoing::new();
    let mut taken = 0;
    let items = futures_util::stream::repeat_with(|| {
        taken += 1;
        Ok(json!("x".repeat(1024 * 1024)))
    });
    let answer = crate::service::answer(&out, 7, serde_json::Value::Null, items);
    assert!(answer.now_or_never().is_none());
    assert!(taken < 10, "{taken} MiB wait");
    let (out, _unsent) = crate::service::Outgoing::new();
    let broken = futures_util::stream::iter([Err("broke".to_owned())])
        .chain(futures_util::stream::pending());
    let answer = crate::service::answer(&out, 8, serde_json::Value::Null, broken);
    assert!(answer.now_or_never().is_some());
}

#[tokio::test]
async fn a_stream_that_is_not_read_ends_before_it_fills_the_memory() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("ws://{}", listener.local_addr().unwrap());
    let peer = tokio::spawn(async move {
        let (socket, _) = listener.accept().await.unwrap();
        let mut socket = tokio_tungstenite::accept_async(socket).await.unwrap();
        let request = socket.next().await.unwrap().unwrap();
        let request: serde_json::Value = serde_json::from_slice(&request.into_data()).unwrap();
        let large = json!({"id": request["id"], "item": "x".repeat(1024 * 1024)});
        let first = json!({"id": request["id"], "ok": null});
        let last = json!({"id": request["id"], "end": null});
        let large = std::iter::repeat_n(large, 20);
        for reply in std::iter::once(first).chain(large).chain([last]) {
            let _ = socket.send(Message::Text(reply.to_string().into())).await;
        }
        socket
    });
    let host = Host::connect_to(&url, "token", "test").await.unwrap();
    let mut stream = host.agent_announcements().await.unwrap();
    let _socket = within("the peer", peer).await.unwrap();
    within("the end of the stream", async {
        while host.waiting().await != 0 {
            tokio::task::yield_now().await;
        }
    })
    .await;
    let mut waited = 0;
    let end = loop {
        match stream.recv().await {
            Err(error) if error.starts_with("Meta-Harness answered unexpectedly") => waited += 1,
            end => break end,
        }
    };
    assert!(waited <= 8, "{waited} MiB waited");
    assert!(end.unwrap_err().starts_with("The stream fell behind"));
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

#[tokio::test]
async fn a_pairing_refused_for_its_version_names_the_older_side() {
    let url = refusing_peer(
        b"HTTP/1.1 426 Upgrade Required\r\nmeta-harness-api: 1\r\ncontent-length: 0\r\nconnection: close\r\n\r\n",
    )
    .await;
    let error = pair(&url, "AAAA-AAAA", "test").await.err().unwrap();
    assert_eq!(older_side(&error), Some(OlderSide::Host), "{error}");
}

#[tokio::test]
async fn callers_that_waited_share_one_failed_connection() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("ws://{}", listener.local_addr().unwrap());
    let dials = Arc::new(AtomicUsize::new(0));
    let counted = dials.clone();
    tokio::spawn(async move {
        let (socket, _) = listener.accept().await.unwrap();
        drop(tokio_tungstenite::accept_async(socket).await.unwrap());
        loop {
            let refused = listener.accept().await.unwrap();
            counted.fetch_add(1, Ordering::SeqCst);
            drop(refused);
        }
    });
    let host = Host::connect_to(&url, "token", "test").await.unwrap();
    within("a dial that fails", async {
        while dials.load(Ordering::SeqCst) == 0 {
            let _ = host.status().await;
        }
    })
    .await;
    let before = dials.load(Ordering::SeqCst);
    let (first, second) = tokio::join!(host.status(), host.status());
    assert!(first.is_err());
    assert_eq!(first.err(), second.err());
    assert_eq!(dials.load(Ordering::SeqCst), before + 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_refused_connection_says_why_and_is_not_retried() {
    const UNAUTHORIZED: &[u8] =
        b"HTTP/1.1 401 Unauthorized\r\ncontent-length: 0\r\nconnection: close\r\n\r\n";
    type Refusal = (&'static [u8], bool, fn(&str) -> String);
    let cases: [Refusal; 5] = [
        (
            b"HTTP/1.1 426 Upgrade Required\r\nmeta-harness-api: 1\r\ncontent-length: 0\r\nconnection: close\r\n\r\n",
            false, |_| format!(
                "Meta-Harness on this agent host is older than this client: it speaks API version 1, this client needs {}. Update Meta-Harness there, or restart it if it was just updated.",
                crate::api::API_VERSION
            ),
        ),
        (
            b"HTTP/1.1 426 Upgrade Required\r\nmeta-harness-api: 4000000000\r\ncontent-length: 0\r\nconnection: close\r\n\r\n",
            false, |_| format!(
                "This client is older than Meta-Harness on this agent host, which speaks API version 4000000000; this client needs {}. Update this client.",
                crate::api::API_VERSION
            ),
        ),
        (
            b"HTTP/1.1 426 Upgrade Required\r\ncontent-length: 0\r\nconnection: close\r\n\r\n",
            false, |_| format!(
                "Meta-Harness speaks another API version; this client needs {}. Restart Meta-Harness, or update whichever side is older.",
                crate::api::API_VERSION
            ),
        ),
        (
            UNAUTHORIZED, false,
            |url| format!("Meta-Harness at {url} no longer accepts this device's pairing; pair this device again."),
        ),
        (UNAUTHORIZED,true,|url|format!("Meta-Harness at {url} does not accept the token in connection.json; restart Meta-Harness.")),
    ];
    for (reply, local, expected) in cases {
        let url = refusing_peer(reply).await;
        let home = Dir::new();
        let reply = if local {
            let lock = std::fs::File::create(home.join("service.lock")).unwrap();
            lock.try_lock().unwrap();
            put(
                home.join(crate::service::CONNECTION_FILE),
                json!({"url":url,"token":"token","pid":std::process::id()}).to_string(),
            );
            Host::connect(&home, "test").await
        } else {
            Host::connect_to(&url, "token", "test").await
        };
        let error = reply.err().expect("the connection is refused");
        assert_eq!(error, expected(&url));
        assert!(
            !connection_lost(&error),
            "a refusal is not retried: {error}"
        );
    }
}

#[tokio::test]
async fn pairing_refuses_an_address_that_is_not_ws_before_connecting() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    let error = crate::remote::pair(&address, "CODE", "test")
        .await
        .unwrap_err();
    assert!(error.contains("ws://HOST:PORT") && error.contains("meta invite"));
    assert!(
        tokio::time::timeout(Duration::from_millis(200), listener.accept())
            .await
            .is_err()
    );
}

#[test]
fn only_this_computer_and_tailscale_count_as_encrypted() {
    for (ip, expected) in [
        ("127.0.0.1", true),
        ("::1", true),
        ("100.64.0.1", true),
        ("::ffff:100.64.0.1", true),
        ("fd7a:115c:a1e0::1", true),
        ("100.63.255.255", false),
        ("100.128.0.0", false),
        ("192.168.1.5", false),
        ("::ffff:192.168.1.5", false),
        ("203.0.113.7", false),
        ("fd7a:115c:a1e1::1", false),
        ("::", false),
    ] {
        assert_eq!(
            crate::remote::encrypted(ip.parse().unwrap()),
            expected,
            "{ip}"
        );
    }
}

#[tokio::test]
async fn nothing_is_sent_to_an_address_outside_this_computer_and_tailscale() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let short = (!cfg!(windows)).then_some("0");
    for host in ["0.0.0.0", "localhost"].into_iter().chain(short) {
        let url = format!("ws://{host}:{port}");
        for pairing in [true, false] {
            let dial = async {
                if pairing {
                    crate::remote::pair(&url, "CODE", "test").await.err()
                } else {
                    Host::connect_to(&url, "token", "test").await.err()
                }
            };
            let refused = tokio::select! {
                _ = listener.accept() => None,
                error = dial => Some(error.expect("nobody answers")),
            };
            if host == "localhost" {
                assert_eq!(refused, None);
                continue;
            }
            let error = refused.expect("the peer was reached");
            assert!(error.contains("would not be encrypted"), "{error}");
            assert!(connection_lost(&error), "it is tried again: {error}");
        }
    }
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn a_request_that_cannot_be_written_is_an_error_of_that_call_alone() {
    use std::os::unix::ffi::OsStrExt;
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("ws://{}", listener.local_addr().unwrap());
    tokio::spawn(async move {
        let (socket, _) = listener.accept().await.unwrap();
        let mut socket = tokio_tungstenite::accept_async(socket).await.unwrap();
        while let Some(Ok(Message::Text(text))) = socket.next().await {
            let api::Request::Call { id, .. } = serde_json::from_str(&text).unwrap() else {
                continue;
            };
            let reply = json!({"id": id, "ok": null}).to_string();
            socket.send(Message::Text(reply.into())).await.unwrap();
        }
    });
    let host = Host::connect_to(&url, "token", "test").await.unwrap();
    let project = host.project(Path::new("/work/app")).await.unwrap();
    let thread = project.open("thread-1").await.unwrap();
    let folder = Path::new(std::ffi::OsStr::from_bytes(b"/tmp/\xff"));
    let refused = thread.set_branch("main", Some(folder)).await.unwrap_err();
    assert!(refused.contains("invalid UTF-8"), "{refused}");
    assert_eq!(host.waiting().await, 0);
    let sent = thread.set_branch("main", Some(Path::new("/tmp")));
    within("the next request", sent).await.unwrap();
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
                _ => json!(null),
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
        device_calls: false,
        title: None,
        set: Default::default(),
        changes: Default::default(),
        outgoing: Default::default(),
    };
    let error = project
        .start(start)
        .await
        .err()
        .expect("the start is refused");
    assert!(
        error.contains("thread-ffffffffffffffffffffffff")
            && error.contains("not as thread-0123456789abcdef01234567")
            && error.contains("update")
    );
}

#[tokio::test]
async fn a_connection_file_requires_the_service_lock() {
    let home = Dir::new();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("ws://{}", listener.local_addr().unwrap());
    put(
        home.join(crate::service::CONNECTION_FILE),
        json!({"url":url,"token":"test","pid":std::process::id()}).to_string(),
    );
    let lock = std::fs::File::create(home.join("service.lock")).unwrap();
    tokio::select! {
        result = Host::connect(&home, "test") => assert!(result.err().unwrap().contains("not running")),
        _ = listener.accept() => panic!("connected without a service lock"),
    }
    lock.try_lock().unwrap();
    std::fs::remove_file(home.join(crate::service::CONNECTION_FILE)).unwrap();
    let error = Host::connect(&home, "test").await.err().unwrap();
    assert!(connection_lost(&error) && !error.contains("not running"));
}
