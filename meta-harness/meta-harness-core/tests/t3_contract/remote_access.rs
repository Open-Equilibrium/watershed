use super::*;

async fn connects(url: &str, token: &str, name: &str) -> bool {
    remote::Host::connect_to(url, token, name).await.is_ok()
}

#[tokio::test]
async fn remote_access_checks_ports_pairing_names_and_handshake_limits_after_a_busy_port_frees() {
    let dir = tempdir::Dir::new();
    let meta = dir.path().join("meta");
    let (service, local) = start_service(&meta).await;
    assert!(
        local.remote_on(0).await.is_err(),
        "port 0 is no port to listen on"
    );
    assert!(local.remote_status().await.unwrap().is_none());
    let port = remote_on_free(&local).await;
    drop(local);
    service.stop().await;
    let holder = std::net::TcpListener::bind(("127.0.0.1", port)).unwrap();
    let (service, local) = start_service(&meta).await;
    let waiting = local.remote_status().await.unwrap().expect("still on");
    assert!(waiting.addresses.is_empty());
    assert!(waiting.waiting.is_some(), "on, not listening yet");
    drop(holder);
    tokio::time::pause();
    tokio::time::advance(Duration::from_secs(31)).await;
    tokio::time::resume();
    settle(&local, "bound again", |local| async move {
        let status = local.remote_status().await.unwrap().expect("still on");
        status.waiting.is_none().then_some(())
    })
    .await;
    let url = format!("ws://127.0.0.1:{port}");
    let code = local
        .invite(ClientKind::Device, Access::Auto)
        .await
        .unwrap();
    remote::pair(&url, &code, "phone\tlaptop").await.unwrap();
    let clients = local.hosts().await.unwrap().clients;
    assert_eq!(
        clients[0].name, "phonelaptop",
        "meta host list prints the name"
    );
    assert_handshake_cap(&format!("127.0.0.1:{port}")).await;

    service.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_device_pairs_once_keeps_its_access_across_a_restart_and_ends_with_remote_access() {
    let (_dir, _repo, home) = fixture();
    let (service, local) = start_service(&home).await;
    let port = free_port();
    let status = local.remote_on(port).await.unwrap();
    let url = format!("ws://127.0.0.1:{port}");
    assert_eq!(status.addresses, [url.as_str()]);

    let code = local
        .invite(ClientKind::Device, Access::Auto)
        .await
        .unwrap();
    let token = remote::pair(&url, &code, "phone").await.unwrap().token;
    let used = remote::pair(&url, &code, "tablet").await.unwrap_err();
    assert_eq!(used, "That pairing code is wrong, already used or expired.");
    let wrong = remote::pair(&url, "AAAA-AAAA", "tablet").await.unwrap_err();
    assert_eq!(wrong, used);
    let second = local
        .invite(ClientKind::Device, Access::Auto)
        .await
        .unwrap();
    let refused = remote::pair(&url, &second, "phone").await.unwrap_err();
    assert_eq!(
        refused,
        "A client named phone is paired already; pair under another name."
    );
    let tablet_token = remote::pair(&url, &second, "tablet")
        .await
        .expect("the code was not spent")
        .token;

    let device = remote::Host::connect_to(&url, &token, "impostor")
        .await
        .unwrap();
    device.status().await.unwrap();
    device.config().await.unwrap();
    propose_rules(&device).await;
    let log = local.log().await.unwrap();
    assert!(
        !log.is_empty() && log.iter().all(|entry| entry.client == "phone"),
        "{log:?}"
    );
    let docs = local
        .propose(
            "Add docs",
            vec![Change::McpServer {
                name: "docs".to_owned(),
                server: Some(McpServer::Command {
                    command: "docs-mcp".to_owned(),
                    args: Vec::new(),
                    env: ["DOCS_TOKEN".to_owned()].into(),
                }),
            }],
        )
        .await
        .unwrap();
    local.approve(docs).await.unwrap();
    let value = || Secret::from("s3cret".to_owned());
    let refused = device
        .set_value("docs", ValueKind::Env, "DOCS_TOKEN", value())
        .await
        .unwrap_err();
    assert!(!refused.contains("s3cret"), "{refused}");
    local
        .set_value("docs", ValueKind::Env, "DOCS_TOKEN", value())
        .await
        .unwrap();
    let current = device.config().await.unwrap();
    assert!(current.values["docs"].env.contains("DOCS_TOKEN"));
    assert!(!serde_json::to_string(&current).unwrap().contains("s3cret"));
    assert!(device.remote_status().await.is_err());
    assert!(
        device
            .invite(ClientKind::Device, Access::Auto)
            .await
            .is_err()
    );
    assert!(device.hosts().await.is_err());

    drop(local);
    service.stop().await;
    let (_service, local) = start_service(&home).await;
    let status = local.remote_status().await.unwrap().expect("still on");
    assert_eq!(status.port, port);
    assert!(connects(&url, &token, "phone").await);
    local.revoke_client("phone").await.unwrap();
    assert!(!connects(&url, &token, "phone").await);

    let host_code = invite(&local, ClientKind::Host, Access::Auto).await;
    let paired = remote::pair(&url, &host_code, "other").await.unwrap();
    let (name, host_token) = (paired.name, paired.token);
    assert_eq!(name, local.environment_name().await.unwrap().to_lowercase());
    let host = remote::Host::connect_to(&url, &host_token, "other")
        .await
        .unwrap();
    assert!(
        host.status().await.is_err(),
        "a host asks for a T3 pairing code only"
    );
    assert!(
        !host
            .t3_pairing("Other machine")
            .await
            .unwrap()
            .code
            .is_empty()
    );
    assert!(!connects(&url, &"0".repeat(64), "other").await);

    let tablet = remote::Host::connect_to(&url, &tablet_token, "tablet")
        .await
        .unwrap();
    tablet.status().await.unwrap();
    local.remote_off().await.unwrap();
    assert!(local.remote_status().await.unwrap().is_none());
    settle(
        &tablet,
        "the device's connection ended with remote access",
        |tablet| async move { tablet.status().await.is_err().then_some(()) },
    )
    .await;
}
