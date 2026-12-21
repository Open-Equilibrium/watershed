use super::*;

#[tokio::test(flavor = "multi_thread")]
async fn service_lifetime_protects_the_home_clients_and_process_tree() {
    use std::os::unix::fs::PermissionsExt;
    let (_dir, repo, home) = fixture();
    std::mem::forget(host(&home.join("t3")).await);
    let service = Service::start(service_config(&home)).await.unwrap();
    let mode = |path: &Path| std::fs::metadata(path).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode(&home), 0o700);
    assert_eq!(mode(&home.join(CONNECTION_FILE)), 0o600);

    assert!(
        remote::Host::connect_to(&service.url, "mh-wrong", "test")
            .await
            .is_err()
    );
    use tokio_tungstenite::tungstenite::{Error, http::StatusCode};
    let cases: [&[(&str, &str)]; 2] = [&[], &[("meta-harness-api", "1")]];
    for headers in cases {
        let request = upgrade(&service.url, &service.token, headers);
        let refused = match tokio_tungstenite::connect_async(request).await {
            Err(Error::Http(response)) => response,
            Ok(_) => panic!("the service admits a client with {headers:?}"),
            Err(other) => panic!("{other}"),
        };
        assert_eq!(refused.status(), StatusCode::UPGRADE_REQUIRED);
        let version = meta_harness_core::api::API_VERSION.to_string();
        assert_eq!(refused.headers()["meta-harness-api"], version.as_str());
    }
    let client = remote::Host::connect(&home, "test").await.unwrap();
    assert_eq!(client.status().await.unwrap().t3_version, t3_version());
    let second = Service::start(service_config(&home)).await;
    assert!(second.is_err_and(|e| e.contains("Another Meta-Harness service")));
    assert_handshake_cap(service.url.trim_start_matches("ws://")).await;

    check_replies(&service).await;
    let thread = client
        .project(&repo)
        .await
        .unwrap()
        .start(start("wait", Workspace::Checkout, Permissions::FullAccess))
        .await
        .unwrap();
    until_running(&thread).await;
    settle("T3 and its agent running", async || {
        named(&home).then_some(())
    })
    .await;
    let mut statuses = client
        .project(&repo)
        .await
        .unwrap()
        .git()
        .watch()
        .await
        .unwrap();
    let mut lineage = thread.lineage_changes().await.unwrap();
    let before = client.status().await.unwrap();

    service.stop().await;
    assert!(!home.join(CONNECTION_FILE).exists());
    settle("every process under the home ended", async || {
        (!named(&home)).then_some(())
    })
    .await;
    assert!(client.status().await.is_err(), "nothing answers meanwhile");
    let ended = tokio::time::timeout(Duration::from_secs(10), async {
        while lineage.changed().await {}
        loop {
            match statuses.recv().await {
                Ok(Some(_)) => {}
                end => break end,
            }
        }
    })
    .await
    .expect("a stream of the lost connection ends");
    assert!(
        ended.is_err(),
        "the lost connection is reported, not an end"
    );

    let service = Service::start(service_config(&home)).await.unwrap();
    let after = client.status().await.unwrap();
    assert_eq!(after.revision, before.revision);
    assert!(client.project(&repo).await.is_ok());

    let _statuses = client
        .project(&repo)
        .await
        .unwrap()
        .git()
        .watch()
        .await
        .unwrap();
    let (url, token) = (service.url.clone(), service.token.clone());
    drop(service);
    assert!(!home.join(CONNECTION_FILE).exists());
    tokio::time::timeout(Duration::from_secs(10), async {
        while client.status().await.is_ok() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        while remote::Host::connect_to(&url, &token, "contract")
            .await
            .is_ok()
        {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("a dropped service ends its connections and stops listening");
    settle(
        "the folder is still held by the dropped service's stream",
        async || Service::start(service_config(&home)).await.ok(),
    )
    .await
    .stop()
    .await;
}

async fn open_client(
    service: &Service,
) -> tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>> {
    let version = meta_harness_core::api::API_VERSION.to_string();
    let request = upgrade(
        &service.url,
        &service.token,
        &[("meta-harness-api", version.as_str())],
    );
    tokio_tungstenite::connect_async(request).await.unwrap().0
}

async fn disconnected_after_flood(
    service: &Service,
    text: &str,
    limit: Duration,
) -> Option<Duration> {
    use futures_util::SinkExt;
    use tokio_tungstenite::tungstenite::Message;
    let mut socket = open_client(service).await;
    let started = std::time::Instant::now();
    tokio::time::timeout(limit, async {
        loop {
            if socket
                .send(Message::Text(text.to_owned().into()))
                .await
                .is_err()
            {
                return;
            }
        }
    })
    .await
    .ok()
    .map(|()| started.elapsed())
}

async fn check_replies(service: &Service) {
    use futures_util::{SinkExt, StreamExt};
    use tokio_tungstenite::tungstenite::Message;
    for text in [
        r#"{"id":1,"bogus":true}"#,
        r#"{"id":1,"call":{"host":"status"}}"#,
    ] {
        assert!(
            disconnected_after_flood(service, text, Duration::from_secs(8))
                .await
                .is_some(),
            "a client that never reads its replies is disconnected: {text}"
        );
    }
    let mut socket = open_client(service).await;
    for id in [1u64, 2] {
        let bogus = serde_json::json!({"id": id, "bogus": true});
        socket
            .send(Message::Text(bogus.to_string().into()))
            .await
            .unwrap();
    }
    let mut answered = Vec::new();
    for _ in 0..2 {
        let Message::Text(text) = socket.next().await.unwrap().unwrap() else {
            panic!("a reply is text");
        };
        let reply: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert!(
            reply["error"].as_str().is_some_and(|error| {
                error.starts_with(meta_harness_core::api::UNKNOWN_REQUEST)
            }),
            "{reply}"
        );
        answered.push(reply["id"].as_u64().unwrap());
    }
    answered.sort_unstable();
    assert_eq!(answered, [1, 2]);
    for id in 3..=302u64 {
        let call = serde_json::json!({"id": id, "call": {"host": "status"}});
        socket
            .send(Message::Text(call.to_string().into()))
            .await
            .unwrap();
        let Message::Text(text) = socket.next().await.unwrap().unwrap() else {
            panic!("a reply is text");
        };
        let reply: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(reply["id"], id);
        assert!(reply.get("ok").is_some(), "{reply}");
    }
}

fn named(home: &Path) -> bool {
    let listing = Command::new("ps")
        .args(["-axww", "-o", "command="])
        .output();
    let listing = String::from_utf8_lossy(&listing.unwrap().stdout).into_owned();
    listing.contains(&*home.to_string_lossy())
}
