use super::*;
use meta_harness_core::Handoff;

fn departed(snapshot: &Snapshot) -> Option<String> {
    match &snapshot.handoff {
        Some(Handoff::Departed { thread_id, .. }) => Some(thread_id.clone()),
        _ => None,
    }
}

async fn linked_repos() -> (tempdir::Dir, PathBuf, PathBuf, Hosts, String) {
    let dir = tempdir::Dir::new();
    let (origin, url) = shared_remote(dir.path());
    let repo_a = clone_project(dir.path(), &origin, &url, "repo-a");
    let repo_b = clone_project(dir.path(), &origin, &url, "repo-b");
    let (link, name) = linked(dir.path()).await;
    (dir, repo_a, repo_b, link, name)
}

#[tokio::test(flavor = "multi_thread")]
async fn a_thread_moves_to_a_linked_host_through_t3_and_its_source_only_reads() {
    let (_dir, repo_a, repo_b, link, _name) = linked_repos().await;
    let project_a = link.a.1.project(&repo_a).await.unwrap();
    let project_b = link.b.1.project(&repo_b).await.unwrap();
    let thread = project_a
        .start(start("append first", worktree(), Permissions::FullAccess))
        .await
        .unwrap();
    wait(&thread, completed(1)).await;
    let environment = link.b.1.environment_id().await.unwrap();

    let options = thread.handoff_options().await.unwrap();
    assert_eq!(options.len(), 1);
    assert_eq!(options[0].environment_id, environment);
    assert!(
        options[0].project_id.is_some(),
        "the target has this repository"
    );

    thread.handoff_start(&environment, None).await.unwrap();
    let snapshot = wait(&thread, |s| departed(s).is_some()).await;
    let id = departed(&snapshot).unwrap();
    let moved = project_b.open(&id).await.unwrap();
    let worktree = moved
        .worktree()
        .await
        .unwrap()
        .expect("the target gives the thread a worktree");
    assert_ne!(worktree, repo_b, "the thread gets a worktree of its own");
    assert!(
        project_b
            .threads()
            .await
            .unwrap()
            .iter()
            .any(|t| t.id == id)
    );
    assert!(
        thread.send("append late", false).await.is_err(),
        "the source thread only reads once it has moved"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_move_to_a_host_without_the_repository_asks_for_the_project_and_clones_nothing() {
    let dir = tempdir::Dir::new();
    let (origin, url) = shared_remote(dir.path());
    let repo_a = clone_project(dir.path(), &origin, &url, "repo-a");
    let (link, _name) = linked(dir.path()).await;
    let project_a = link.a.1.project(&repo_a).await.unwrap();
    let thread = project_a
        .start(start("append first", worktree(), Permissions::FullAccess))
        .await
        .unwrap();
    wait(&thread, completed(1)).await;
    let environment = link.b.1.environment_id().await.unwrap();

    let options = thread.handoff_options().await.unwrap();
    assert_eq!(options[0].project_id, None);
    assert!(
        options[0]
            .reason
            .as_deref()
            .unwrap_or_default()
            .contains("Add it there first"),
        "{options:?}"
    );
    assert_refused(
        thread.handoff_start(&environment, None).await.map(|_| ()),
        "Add it there first",
    );
    assert!(link.b.1.projects().await.unwrap().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_persistent_agent_carries_its_memory_and_routines_once_its_thread_departs() {
    let (_dir, repo_a, repo_b, link, _name) = linked_repos().await;
    let created = link
        .a
        .1
        .agent_create(NewAgent {
            name: Some("news-bot".to_owned()),
            root: repo_a.to_string_lossy().into_owned(),
            model: start("", worktree(), Permissions::FullAccess).model,
            permissions: Permissions::FullAccess,
            instructions: "Keep the news page current.".to_owned(),
            request: None,
        })
        .await
        .unwrap();
    let project_a = link.a.1.project(&repo_a).await.unwrap();
    let project_b = link.b.1.project(&repo_b).await.unwrap();
    let thread = project_a.open(&created.thread).await.unwrap();
    wait(&thread, completed(1)).await;
    std::fs::create_dir_all(created.memory.join("days")).unwrap();
    std::fs::write(created.memory.join("days/monday.md"), "Saw 4 items.\n").unwrap();
    link.a
        .1
        .agent_routine_add("news-bot", every_hour("Morning", "Check the feeds."))
        .await
        .unwrap();
    let environment = link.b.1.environment_id().await.unwrap();

    thread.handoff_start(&environment, None).await.unwrap();
    let snapshot = wait(&thread, |s| departed(s).is_some()).await;
    let id = departed(&snapshot).unwrap();

    let arrived = settle(&link.b.1, "the agent arrived", |host| async move {
        host.agents().await.ok().filter(|agents| !agents.is_empty())
    })
    .await;
    assert_eq!(
        (arrived[0].name.as_str(), arrived[0].thread.as_str()),
        ("news-bot", id.as_str())
    );
    assert_eq!(
        std::fs::read_to_string(arrived[0].memory.join("days/monday.md")).unwrap(),
        "Saw 4 items.\n"
    );
    let routines = link.b.1.agent_routines("news-bot").await.unwrap();
    let titles: Vec<&str> = routines.iter().map(|r| r.title.as_str()).collect();
    assert_eq!(titles, ["Morning"]);
    assert!(
        project_b
            .threads()
            .await
            .unwrap()
            .iter()
            .any(|t| t.id == id)
    );
    assert!(link.a.1.agents().await.unwrap().is_empty());
    assert!(link.a.1.agent_routines("news-bot").await.is_err());
}

async fn moved_from_a(link: &Hosts, repo_a: &Path, repo_b: &Path) -> String {
    let _ = link.b.1.project(repo_b).await.unwrap();
    let project_a = link.a.1.project(repo_a).await.unwrap();
    let thread = project_a
        .start(start("append first", worktree(), Permissions::FullAccess))
        .await
        .unwrap();
    wait(&thread, completed(1)).await;
    let environment = link.b.1.environment_id().await.unwrap();
    thread.handoff_start(&environment, None).await.unwrap();
    departed(&wait(&thread, |s| departed(s).is_some()).await).unwrap()
}

async fn carrier(
    home: &remote::Host,
    url: &str,
    access: Access,
    environment: &str,
) -> remote::Host {
    let code = invite(home, ClientKind::Host, access).await;
    let paired = remote::pair(url, &code, "carrier").await.unwrap();
    let host = remote::Host::connect_to(url, &paired.token, "carrier")
        .await
        .unwrap();
    host.t3_pairing(environment).await.unwrap();
    host
}

fn carried(
    name: &str,
    permissions: Permissions,
    instructions: &str,
    routines: Vec<serde_json::Value>,
) -> AgentCarry {
    AgentCarry {
        name: name.to_owned(),
        named: true,
        model: start("", worktree(), permissions).model,
        permissions,
        files: vec![CarriedFile {
            path: "instructions.md".to_owned(),
            bytes: base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(instructions),
        }],
        routines,
    }
}

fn routine_copy(id: Option<&str>, title: &str, runtime: &str) -> serde_json::Value {
    json!({
        "id": id,
        "title": title,
        "prompt": "Check the feeds.",
        "enabled": true,
        "schedule": {"type": "interval", "everyMs": 3_600_000},
        "modelSelection": {"instanceId": AGENT, "model": AGENT, "options": []},
        "runtimeMode": runtime,
        "interactionMode": "default",
        "workspaceStrategy": {"type": "root"},
    })
}

#[tokio::test(flavor = "multi_thread")]
async fn a_carry_is_refused_unless_the_thread_arrived_from_the_environment_that_paired() {
    let (_dir, repo_a, repo_b, link, _name) = linked_repos().await;
    let id = moved_from_a(&link, &repo_a, &repo_b).await;
    let stranger = carrier(&link.b.1, &link.url_b, Access::Auto, "Another machine").await;
    assert_refused(
        stranger
            .adopt_agent(
                &id,
                carried(
                    "news-bot",
                    Permissions::Auto,
                    "Keep the news page current.",
                    Vec::new(),
                ),
            )
            .await,
        "did not arrive from",
    );
    assert!(link.b.1.agents().await.unwrap().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_carry_never_replaces_the_agent_of_a_thread_that_already_has_one() {
    let (_dir, repo_a, repo_b, link, _name) = linked_repos().await;
    let created = link
        .a
        .1
        .agent_create(NewAgent {
            name: Some("news-bot".to_owned()),
            root: repo_a.to_string_lossy().into_owned(),
            model: start("", worktree(), Permissions::FullAccess).model,
            permissions: Permissions::FullAccess,
            instructions: "Keep the news page current.".to_owned(),
            request: None,
        })
        .await
        .unwrap();
    let project_a = link.a.1.project(&repo_a).await.unwrap();
    let thread = project_a.open(&created.thread).await.unwrap();
    wait(&thread, completed(1)).await;
    let _ = link.b.1.project(&repo_b).await.unwrap();
    let environment = link.b.1.environment_id().await.unwrap();
    thread.handoff_start(&environment, None).await.unwrap();
    let id = departed(&wait(&thread, |s| departed(s).is_some()).await).unwrap();
    settle(&link.b.1, "the agent arrived", |host| async move {
        host.agents().await.ok().filter(|agents| !agents.is_empty())
    })
    .await;

    let a_label = link.a.1.environment_name().await.unwrap();
    let carrier = carrier(&link.b.1, &link.url_b, Access::Auto, &a_label).await;
    assert_refused(
        carrier
            .adopt_agent(
                &id,
                carried(
                    "news-bot",
                    Permissions::Auto,
                    "Overwritten by the carrier.",
                    Vec::new(),
                ),
            )
            .await,
        "already has an agent",
    );
    let instructions = link.b.1.agent_instructions("news-bot").await.unwrap();
    assert!(
        instructions.contains("Keep the news page current."),
        "{instructions}"
    );
    assert!(!instructions.contains("Overwritten"), "{instructions}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_carry_grants_no_more_than_the_access_its_link_was_invited_at() {
    let (_dir, repo_a, repo_b, link, _name) = linked_repos().await;
    let id = moved_from_a(&link, &repo_a, &repo_b).await;
    let a_label = link.a.1.environment_name().await.unwrap();
    let limited = carrier(&link.b.1, &link.url_b, Access::ApprovalRequired, &a_label).await;
    limited
        .adopt_agent(
            &id,
            carried(
                "news-bot",
                Permissions::FullAccess,
                "Keep the news page current.",
                vec![routine_copy(None, "Morning", "full-access")],
            ),
        )
        .await
        .unwrap();
    let agents = settle(&link.b.1, "the agent arrived", |host| async move {
        host.agents().await.ok().filter(|agents| !agents.is_empty())
    })
    .await;
    assert_eq!(agents[0].permissions, Permissions::Supervised);
    let routines = link.b.1.agent_routines("news-bot").await.unwrap();
    assert_eq!(routines[0].runtime_mode, "approval-required");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_carried_routine_cannot_take_over_a_routine_of_this_host() {
    let (_dir, repo_a, repo_b, link, _name) = linked_repos().await;
    link.b
        .1
        .agent_create(NewAgent {
            name: Some("own-bot".to_owned()),
            root: repo_b.to_string_lossy().into_owned(),
            model: start("", worktree(), Permissions::FullAccess).model,
            permissions: Permissions::FullAccess,
            instructions: "Mine.".to_owned(),
            request: None,
        })
        .await
        .unwrap();
    link.b
        .1
        .agent_routine_add("own-bot", every_hour("Own", "Check mine."))
        .await
        .unwrap();
    let own = link.b.1.agent_routines("own-bot").await.unwrap().remove(0);
    let id = moved_from_a(&link, &repo_a, &repo_b).await;

    let a_label = link.a.1.environment_name().await.unwrap();
    let carrier = carrier(&link.b.1, &link.url_b, Access::Auto, &a_label).await;
    carrier
        .adopt_agent(
            &id,
            carried(
                "news-bot",
                Permissions::Auto,
                "Keep the news page current.",
                vec![routine_copy(Some(&own.id), "Hijacked", "auto")],
            ),
        )
        .await
        .unwrap();
    let titles: Vec<String> = link
        .b
        .1
        .agent_routines("own-bot")
        .await
        .unwrap()
        .into_iter()
        .map(|routine| routine.title)
        .collect();
    assert_eq!(titles, ["Own"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_carry_whose_memory_is_refused_leaves_no_agent_and_a_later_carry_of_the_thread_succeeds()
{
    let (_dir, repo_a, repo_b, link, _name) = linked_repos().await;
    let id = moved_from_a(&link, &repo_a, &repo_b).await;
    let a_label = link.a.1.environment_name().await.unwrap();
    let carrier = carrier(&link.b.1, &link.url_b, Access::Auto, &a_label).await;
    let mut refused = carried(
        "news-bot",
        Permissions::Auto,
        "Keep the news page current.",
        Vec::new(),
    );
    refused.files.push(CarriedFile {
        path: "../escape.md".to_owned(),
        bytes: base64::engine::general_purpose::URL_SAFE_NO_PAD.encode("escape"),
    });
    assert_refused(carrier.adopt_agent(&id, refused).await, "has no plain path");
    assert!(
        link.b.1.agents().await.unwrap().is_empty(),
        "a refused carry leaves no agent behind"
    );

    carrier
        .adopt_agent(
            &id,
            carried(
                "news-bot",
                Permissions::Auto,
                "Keep the news page current.",
                Vec::new(),
            ),
        )
        .await
        .unwrap();
    let agents = link.b.1.agents().await.unwrap();
    assert_eq!(agents.len(), 1);
    assert_eq!(agents[0].thread, id);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_carry_refused_after_one_of_its_routines_was_saved_leaves_no_routine_and_no_agent() {
    let (_dir, repo_a, repo_b, link, _name) = linked_repos().await;
    let id = moved_from_a(&link, &repo_a, &repo_b).await;
    let a_label = link.a.1.environment_name().await.unwrap();
    let carrier = carrier(&link.b.1, &link.url_b, Access::Auto, &a_label).await;
    let mut refused = routine_copy(None, "Refused", "auto");
    refused["schedule"] = json!({"type": "unknown"});
    assert!(
        carrier
            .adopt_agent(
                &id,
                carried(
                    "news-bot",
                    Permissions::Auto,
                    "Keep the news page current.",
                    vec![routine_copy(None, "Morning", "auto"), refused],
                ),
            )
            .await
            .is_err()
    );
    assert!(link.b.1.agents().await.unwrap().is_empty());
    let moved = link
        .b
        .1
        .project(&repo_b)
        .await
        .unwrap()
        .open(&id)
        .await
        .unwrap();
    assert!(
        moved.automations().await.unwrap().current().is_empty(),
        "the routine saved before the refusal is removed"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_restart_resumes_a_move_whose_carry_failed_even_when_another_agent_cannot_be_opened() {
    let dir = tempdir::Dir::new();
    let (origin, url) = shared_remote(dir.path());
    let repo_a = clone_project(dir.path(), &origin, &url, "repo-a");
    let repo_b = clone_project(dir.path(), &origin, &url, "repo-b");
    let (link, _name) = linked(dir.path()).await;
    let model = start("", worktree(), Permissions::FullAccess).model;
    let profile = |name: &str| NewAgent {
        name: Some(name.to_owned()),
        root: repo_a.to_string_lossy().into_owned(),
        model: model.clone(),
        permissions: Permissions::FullAccess,
        instructions: "Keep the news page current.".to_owned(),
        request: None,
    };
    link.a.1.agent_create(profile("broken-bot")).await.unwrap();
    let moving = link.a.1.agent_create(profile("moving-bot")).await.unwrap();
    let project_a = link.a.1.project(&repo_a).await.unwrap();
    let thread = project_a.open(&moving.thread).await.unwrap();
    wait(&thread, completed(1)).await;
    link.b.1.project(&repo_b).await.unwrap();
    let environment = link.b.1.environment_id().await.unwrap();

    let notes = moving.memory.join("notes.md");
    std::fs::write(&notes, "Saw 4 items.\n").unwrap();
    let unreadable = <std::fs::Permissions as std::os::unix::fs::PermissionsExt>::from_mode(0o000);
    std::fs::set_permissions(&notes, unreadable).unwrap();
    thread.handoff_start(&environment, None).await.unwrap();
    let id = departed(&wait(&thread, |s| departed(s).is_some()).await).unwrap();

    let Hosts {
        a: (stopped, _), b, ..
    } = link;
    stopped.stop().await;
    let readable = <std::fs::Permissions as std::os::unix::fs::PermissionsExt>::from_mode(0o600);
    std::fs::set_permissions(&notes, readable).unwrap();
    rusqlite::Connection::open(dir.path().join("a").join("meta-harness.sqlite"))
        .unwrap()
        .execute(
            "UPDATE agent_profile SET root = '/nonexistent/repo' WHERE name = 'broken-bot'",
            [],
        )
        .unwrap();

    let (_a_service, a) = start_service(&dir.path().join("a")).await;
    let arrived = settle(&b.1, "the moving agent arrives", |host| async move {
        host.agents()
            .await
            .ok()
            .filter(|agents| agents.iter().any(|agent| agent.name == "moving-bot"))
    })
    .await;
    assert_eq!(
        arrived
            .iter()
            .find(|agent| agent.name == "moving-bot")
            .map(|agent| agent.thread.as_str()),
        Some(id.as_str())
    );
    settle(
        &a,
        "the moving agent leaves the first host",
        |host| async move {
            host.agents()
                .await
                .ok()
                .filter(|agents| agents.iter().all(|agent| agent.name != "moving-bot"))
        },
    )
    .await;
    let remaining: Vec<String> = a
        .agents()
        .await
        .unwrap()
        .into_iter()
        .map(|agent| agent.name)
        .collect();
    assert_eq!(remaining, ["broken-bot"]);
}
