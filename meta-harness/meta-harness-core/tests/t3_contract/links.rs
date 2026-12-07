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
