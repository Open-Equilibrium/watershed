use super::*;

#[tokio::test(flavor = "multi_thread")]
async fn a_host_links_another_hosts_t3_through_t3s_peer_link_and_removing_it_unlinks_it() {
    let dir = tempdir::Dir::new();
    let (home_a, home_b) = (dir.path().join("a"), dir.path().join("b"));
    let (_a, a) = start_service(&home_a).await;
    let (_b, b) = start_service(&home_b).await;
    let port_b = remote_on_free(&b).await;
    let address = format!("ws://127.0.0.1:{port_b}");

    let code = invite(&b, ClientKind::Host, Access::Auto).await;
    let (name, _) = a
        .host_add(&address, &code, Some(Access::Auto))
        .await
        .unwrap();
    assert_eq!(name, b.environment_name().await.unwrap().to_lowercase());
    let listed = settle(&a, "the linked host is reachable", |host| async move {
        host.hosts()
            .await
            .ok()
            .filter(|listed| listed.hosts.first().is_some_and(|linked| linked.reachable))
    })
    .await;
    assert_eq!(listed.hosts.len(), 1);
    assert!(listed.hosts[0].reachable);
    assert_eq!(listed.hosts[0].access, Access::Auto);
    assert_eq!(
        listed.hosts[0].environment,
        b.environment_id().await.unwrap()
    );
    let linked = t3_environments(&home_a);
    assert_eq!(linked.len(), 1);
    assert_eq!(
        linked[0]["environmentId"].as_str(),
        Some(b.environment_id().await.unwrap().as_str())
    );

    let (_c, c) = start_service(&dir.path().join("c")).await;
    let address_c = format!("ws://127.0.0.1:{}", remote_on_free(&c).await);
    let code = invite(&c, ClientKind::Host, Access::Auto).await;
    assert_refused(
        a.host_add(&address_c, &code, Some(Access::Auto)).await,
        "is linked already",
    );
    assert_eq!(t3_environments(&home_a).len(), 1);

    a.host_remove(&name).await.unwrap();
    assert!(a.hosts().await.unwrap().hosts.is_empty());
    assert!(t3_environments(&home_a).is_empty());
}

fn link_sessions(home: &Path, label: &str) -> Vec<serde_json::Value> {
    t3_json(home, &["auth", "session", "list", "--json"])
        .into_iter()
        .filter(|session| session["subject"] == "mcp-client" && session["client"]["label"] == label)
        .collect()
}

async fn receiving(dir: &Path) -> (Service, remote::Host, String) {
    let (service, b) = start_service(&dir.join("b")).await;
    let port = remote_on_free(&b).await;
    (service, b, format!("ws://127.0.0.1:{port}"))
}

async fn paired_host(b: &remote::Host, address: &str, client: &str) -> remote::Host {
    let code = invite(b, ClientKind::Host, Access::Auto).await;
    let paired = remote::pair(address, &code, client).await.unwrap();
    remote::Host::connect_to(address, &paired.token, client)
        .await
        .unwrap()
}

fn redeem(home: &Path, label: &str, url: &str, code: &str) -> std::process::Output {
    Command::new(t3())
        .args([
            "environment",
            "link",
            url,
            "--pairing-code",
            code,
            "--access",
            "auto",
        ])
        .env("T3CODE_HOME", home)
        .env("T3CODE_ENVIRONMENT_LABEL", label)
        .env("T3CODE_TELEMETRY_ENABLED", "false")
        .output()
        .unwrap()
}

fn redeem_as(home: &Path, label: &str, url: &str, code: &str) {
    let output = redeem(home, label, url, code);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_host_cannot_pair_under_a_second_t3_label() {
    let dir = tempdir::Dir::new();
    let (_service, b, address) = receiving(dir.path()).await;
    let host = paired_host(&b, &address, "linked-host").await;
    host.t3_pairing("Laptop").await.unwrap();
    host.t3_pairing("Laptop ").await.unwrap();
    assert_refused(host.t3_pairing("Desk").await, "\"Laptop\"");
}

#[tokio::test(flavor = "multi_thread")]
async fn revoking_any_host_ends_a_session_under_a_label_no_paired_host_holds() {
    let dir = tempdir::Dir::new();
    let (_service, b, address) = receiving(dir.path()).await;
    let alpha = paired_host(&b, &address, "alpha-host").await;
    let other = paired_host(&b, &address, "other-host").await;
    other.t3_pairing("Beta").await.unwrap();
    let pairing = alpha.t3_pairing("Alpha").await.unwrap();
    redeem_as(
        &dir.path().join("decoy"),
        "Decoy",
        &pairing.url,
        &pairing.code,
    );
    let home_b = dir.path().join("b");
    assert_eq!(link_sessions(&home_b, "T3 Code · Decoy").len(), 1);

    assert_refused(b.revoke_client("nobody").await, "no client named");
    assert_eq!(link_sessions(&home_b, "T3 Code · Decoy").len(), 1);

    b.revoke_client("other-host").await.unwrap();

    assert!(link_sessions(&home_b, "T3 Code · Decoy").is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn two_hosts_named_alike_keep_apart_and_revoking_one_keeps_the_other() {
    let dir = tempdir::Dir::new();
    let (_service, b, address) = receiving(dir.path()).await;
    let (_first_service, first) = start_service(&dir.path().join("first")).await;
    let (_second_service, second) = start_service(&dir.path().join("second")).await;
    let label = first.environment_name().await.unwrap();
    assert_eq!(label, second.environment_name().await.unwrap());

    let code = invite(&b, ClientKind::Host, Access::Auto).await;
    first
        .host_add(&address, &code, Some(Access::Auto))
        .await
        .unwrap();
    let code = invite(&b, ClientKind::Host, Access::Auto).await;
    second
        .host_add(&address, &code, Some(Access::Auto))
        .await
        .unwrap();

    let home_b = dir.path().join("b");
    let sessions = |name: &str| link_sessions(&home_b, &format!("T3 Code · {name}")).len();
    assert_eq!((sessions(&label), sessions(&format!("{label} 2"))), (1, 1));

    let first_client = first.hosts().await.unwrap().hosts[0].client.clone();
    b.revoke_client(&first_client).await.unwrap();
    assert_eq!((sessions(&label), sessions(&format!("{label} 2"))), (0, 1));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_host_renamed_on_open_ends_its_session_under_its_old_label_when_revoked() {
    let dir = tempdir::Dir::new();
    let (service, b, address) = receiving(dir.path()).await;
    let alpha = paired_host(&b, &address, "alpha-host").await;
    let beta = paired_host(&b, &address, "beta-host").await;
    alpha.t3_pairing("Laptop").await.unwrap();
    let pairing = beta.t3_pairing("Laptop").await.unwrap();
    redeem_as(
        &dir.path().join("decoy"),
        "Laptop",
        &pairing.url,
        &pairing.code,
    );
    let home_b = dir.path().join("b");
    assert_eq!(link_sessions(&home_b, "T3 Code · Laptop").len(), 1);

    service.stop().await;
    rusqlite::Connection::open(home_b.join("meta-harness.sqlite"))
        .unwrap()
        .execute_batch(
            "UPDATE host_label SET requested = 'Laptop', label = 'Laptop'
             WHERE client = 'beta-host';",
        )
        .unwrap();
    let (_service, b) = start_service(&home_b).await;
    b.revoke_client("beta-host").await.unwrap();

    assert!(link_sessions(&home_b, "T3 Code · Laptop").is_empty());
}
