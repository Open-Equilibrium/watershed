use super::*;

fn linked_environments_setting(home: &Path) -> bool {
    json_file(&home.join("t3/userdata/settings.json"))["linkedEnvironmentsEnabled"]
        .as_bool()
        .unwrap_or(false)
}

#[tokio::test(flavor = "multi_thread")]
async fn a_host_links_another_hosts_t3_through_t3s_peer_link_behind_the_switch_and_removing_it_unlinks_it()
 {
    let dir = tempdir::Dir::new();
    let (home_a, home_b) = (dir.path().join("a"), dir.path().join("b"));
    let (_a, a) = start_service(&home_a).await;
    let (_b, b) = start_service(&home_b).await;
    let port_b = remote_on_free(&b).await;
    let address = format!("ws://127.0.0.1:{port_b}");
    let waiting = invite(&b, ClientKind::Host, Access::Auto).await;
    assert_refused(
        a.host_add(&address, &waiting, Some(Access::Auto)).await,
        "meta host agents on",
    );
    a.host_agents(true).await.unwrap();
    b.host_agents(true).await.unwrap();
    assert!(linked_environments_setting(&home_a));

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

#[tokio::test(flavor = "multi_thread")]
async fn revoking_a_linked_host_ends_the_t3_session_its_link_made() {
    let dir = tempdir::Dir::new();
    let (link, _name) = linked(dir.path()).await;
    let session = format!("T3 Code · {}", link.a.1.environment_name().await.unwrap());
    let client = link.a.1.hosts().await.unwrap().hosts[0].client.clone();
    let home_b = dir.path().join("b");
    assert_eq!(
        link_sessions(&home_b, &session).len(),
        1,
        "the link made a session here"
    );

    link.b.1.revoke_client(&client).await.unwrap();

    assert!(
        link_sessions(&home_b, &session).is_empty(),
        "the linked T3 is refused after revoke"
    );
}

async fn receiving(dir: &Path) -> (Service, remote::Host, String) {
    let (service, b) = start_service(&dir.join("b")).await;
    let port = remote_on_free(&b).await;
    b.host_agents(true).await.unwrap();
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
    std::fs::create_dir_all(home.join("userdata")).unwrap();
    std::fs::write(
        home.join("userdata/settings.json"),
        r#"{"linkedEnvironmentsEnabled":true}"#,
    )
    .unwrap();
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
async fn revoking_a_host_ends_its_session_under_the_label_t3_stores_for_a_long_name() {
    let dir = tempdir::Dir::new();
    let (_service, b, address) = receiving(dir.path()).await;
    let host = paired_host(&b, &address, "linked-host").await;
    let name = "N".repeat(120);
    let pairing = host.t3_pairing(&name).await.unwrap();
    redeem_as(
        &dir.path().join("decoy"),
        &name,
        &pairing.url,
        &pairing.code,
    );
    let stored: String = format!("T3 Code · {name}").chars().take(100).collect();
    let home_b = dir.path().join("b");
    assert_eq!(link_sessions(&home_b, &stored).len(), 1);

    b.revoke_client("linked-host").await.unwrap();

    assert!(link_sessions(&home_b, &stored).is_empty());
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

    b.revoke_client("other-host").await.unwrap();

    assert!(link_sessions(&home_b, "T3 Code · Decoy").is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn revoking_a_host_keeps_the_session_of_another_paired_host() {
    let dir = tempdir::Dir::new();
    let (_service, b, address) = receiving(dir.path()).await;
    let alpha = paired_host(&b, &address, "alpha-host").await;
    let beta = paired_host(&b, &address, "beta-host").await;
    let alpha_pairing = alpha.t3_pairing("Alpha").await.unwrap();
    let beta_pairing = beta.t3_pairing("Beta").await.unwrap();
    redeem_as(
        &dir.path().join("decoy-alpha"),
        "Alpha",
        &alpha_pairing.url,
        &alpha_pairing.code,
    );
    redeem_as(
        &dir.path().join("decoy-beta"),
        "Beta",
        &beta_pairing.url,
        &beta_pairing.code,
    );
    let home_b = dir.path().join("b");
    assert_eq!(link_sessions(&home_b, "T3 Code · Alpha").len(), 1);
    assert_eq!(link_sessions(&home_b, "T3 Code · Beta").len(), 1);

    b.revoke_client("beta-host").await.unwrap();

    assert!(link_sessions(&home_b, "T3 Code · Beta").is_empty());
    assert_eq!(link_sessions(&home_b, "T3 Code · Alpha").len(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_pairing_code_the_host_holds_cannot_be_redeemed_after_its_revoke() {
    let dir = tempdir::Dir::new();
    let (_service, b, address) = receiving(dir.path()).await;
    let host = paired_host(&b, &address, "linked-host").await;
    let redeemed = host.t3_pairing("Laptop").await.unwrap();
    let held = host.t3_pairing("Laptop").await.unwrap();
    redeem_as(
        &dir.path().join("redeemed"),
        "Laptop",
        &redeemed.url,
        &redeemed.code,
    );

    b.revoke_client("linked-host").await.unwrap();

    let output = redeem(&dir.path().join("held"), "Laptop", &held.url, &held.code);
    assert!(
        !output.status.success(),
        "a pairing code the host held before its revoke still redeemed"
    );
}
