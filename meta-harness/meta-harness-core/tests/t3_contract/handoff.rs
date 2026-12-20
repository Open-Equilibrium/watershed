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
async fn a_persistent_agent_carries_its_memory_and_routines_once_its_thread_departs() {
    let (_dir, repo_a, repo_b, link, _name) = linked_repos().await;
    let created = link.a.1.agent_create(news_bot(&repo_a)).await.unwrap();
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

async fn linked_as(home: &Path) -> remote::Host {
    let (address, token): (String, String) =
        rusqlite::Connection::open(home.join("meta-harness.sqlite"))
            .unwrap()
            .query_row("SELECT address, token FROM host_link", [], |row| {
                Ok((row.get(0)?, row.get(1)?))
            })
            .unwrap();
    remote::Host::connect_to(&address, &token, "linked")
        .await
        .unwrap()
}

fn carried(
    name: &str,
    permissions: Permissions,
    instructions: &str,
    routines: Vec<serde_json::Value>,
) -> AgentCarry {
    AgentCarry {
        name: name.to_owned(),
        title: name.to_owned(),
        icon: String::new(),
        named: true,
        model: start("", worktree(), permissions).model,
        permissions,
        files: vec![CarriedFile {
            path: "instructions.md".to_owned(),
            bytes: base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(instructions),
        }],
        routines,
        handoff: String::new(),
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
async fn a_carry_refused_after_one_of_its_routines_was_saved_leaves_no_routine_and_no_agent() {
    let (dir, repo_a, repo_b, link, _name) = linked_repos().await;
    let id = moved_from_a(&link, &repo_a, &repo_b).await;
    let carrier = linked_as(&dir.path().join("a")).await;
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
async fn a_carry_refused_for_its_title_or_icon_leaves_no_agent_so_a_retry_can_succeed() {
    let (dir, repo_a, repo_b, link, _name) = linked_repos().await;
    let id = moved_from_a(&link, &repo_a, &repo_b).await;
    let carrier = linked_as(&dir.path().join("a")).await;
    let mut iconned = carried(
        "news-bot",
        Permissions::Auto,
        "Keep the news page current.",
        Vec::new(),
    );
    iconned.icon = "lucide:newspaper".to_owned();
    let mut too_long = iconned.clone();
    too_long.title = "A".repeat(41);
    assert!(carrier.adopt_agent(&id, too_long).await.is_err());
    assert!(link.b.1.agents().await.unwrap().is_empty());
    let store = dir.path().join("b").join("meta-harness.sqlite");
    rusqlite::Connection::open(&store)
        .unwrap()
        .execute_batch(
            "CREATE TRIGGER refuse_icon BEFORE UPDATE OF icon ON agent_profile \
             BEGIN SELECT RAISE(ABORT, 'icon refused'); END;",
        )
        .unwrap();
    assert!(carrier.adopt_agent(&id, iconned.clone()).await.is_err());
    assert!(link.b.1.agents().await.unwrap().is_empty());
    rusqlite::Connection::open(&store)
        .unwrap()
        .execute_batch("DROP TRIGGER refuse_icon")
        .unwrap();
    carrier.adopt_agent(&id, iconned).await.unwrap();
    assert_eq!(link.b.1.agents().await.unwrap().len(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_carried_agent_is_introduced_under_the_title_it_was_renamed_to() {
    let (dir, repo_a, repo_b, link, _name) = linked_repos().await;
    let id = moved_from_a(&link, &repo_a, &repo_b).await;
    let carrier = linked_as(&dir.path().join("a")).await;
    let mut renamed = carried(
        "news-bot",
        Permissions::Auto,
        "# news-bot\nKeep the news page current.",
        Vec::new(),
    );
    renamed.title = "Morning Desk".to_owned();
    carrier.adopt_agent(&id, renamed).await.unwrap();
    let project_b = link.b.1.project(&repo_b).await.unwrap();
    let thread = project_b.open(&id).await.unwrap();
    let snapshot = wait(&thread, |s| {
        s.turns
            .iter()
            .any(|turn| turn.prompt.contains("a persistent agent"))
    })
    .await;
    let opening = snapshot
        .turns
        .iter()
        .map(|turn| turn.prompt.as_str())
        .find(|prompt| prompt.contains("a persistent agent"))
        .unwrap();
    assert!(
        opening.starts_with("You are Morning Desk, a persistent agent."),
        "{opening}"
    );
    assert_eq!(
        link.b.1.agent_instructions("news-bot").await.unwrap(),
        "# Morning Desk\nKeep the news page current."
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_carried_heading_too_long_for_an_agent_name_keeps_the_instructions_byte_for_byte() {
    let (dir, repo_a, repo_b, link, _name) = linked_repos().await;
    let id = moved_from_a(&link, &repo_a, &repo_b).await;
    let carrier = linked_as(&dir.path().join("a")).await;
    let instructions = format!("# {}\nKeep the news page current.", "A".repeat(41));
    carrier
        .adopt_agent(
            &id,
            carried("news-bot", Permissions::Auto, &instructions, Vec::new()),
        )
        .await
        .unwrap();
    assert_eq!(
        link.b.1.agent_instructions("news-bot").await.unwrap(),
        instructions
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
        thread: None,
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
    settle(&dir.path(), "the carry fails for good", |dir| async move {
        move_failed(dir, "moving-bot").map(|_| ())
    })
    .await;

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

#[tokio::test(flavor = "multi_thread")]
async fn a_moved_agent_is_announced_on_the_host_it_leaves_and_on_the_host_it_joins() {
    let (_dir, repo_a, repo_b, link, _name) = linked_repos().await;
    let created = link.a.1.agent_create(news_bot(&repo_a)).await.unwrap();
    let project_a = link.a.1.project(&repo_a).await.unwrap();
    let _ = link.b.1.project(&repo_b).await.unwrap();
    let thread = project_a.open(&created.thread).await.unwrap();
    wait(&thread, completed(1)).await;
    let mut left = link.a.1.agent_announcements().await.unwrap();
    let mut joined = link.b.1.agent_announcements().await.unwrap();
    let environment = link.b.1.environment_id().await.unwrap();

    thread.handoff_start(&environment, None).await.unwrap();
    tokio::time::timeout(Duration::from_secs(60), left.recv())
        .await
        .expect("the host the agent left announces the change")
        .expect("the announcement stream stays open");
    tokio::time::timeout(Duration::from_secs(60), joined.recv())
        .await
        .expect("the host the agent joined announces the change")
        .expect("the announcement stream stays open");
}

async fn departing_bot(dir: &Path) -> (Hosts, remote::Thread) {
    let (origin, url) = shared_remote(dir);
    let repo_a = clone_project(dir, &origin, &url, "repo-a");
    let repo_b = clone_project(dir, &origin, &url, "repo-b");
    let (link, _name) = linked(dir).await;
    let created = link.a.1.agent_create(news_bot(&repo_a)).await.unwrap();
    let thread = link
        .a
        .1
        .project(&repo_a)
        .await
        .unwrap()
        .open(&created.thread)
        .await
        .unwrap();
    wait(&thread, completed(1)).await;
    link.b.1.project(&repo_b).await.unwrap();
    (link, thread)
}

async fn adopted_while_the_source_keeps_its_agent(dir: &Path) -> (Hosts, String) {
    let (link, thread) = departing_bot(dir).await;
    source_store(dir)
        .execute_batch(
            "CREATE TABLE kept (at INTEGER);
             CREATE TRIGGER keep_agent BEFORE DELETE ON agent_profile
             BEGIN INSERT INTO kept VALUES (1); SELECT RAISE(FAIL, 'kept'); END;",
        )
        .unwrap();
    let environment = link.b.1.environment_id().await.unwrap();
    thread.handoff_start(&environment, None).await.unwrap();
    let id = departed(&wait(&thread, |s| departed(s).is_some()).await).unwrap();
    settle(&dir, "the source's cleanup fails", |dir| async move {
        let kept: i64 = source_store(dir)
            .query_row("SELECT count(*) FROM kept", [], |row| row.get(0))
            .unwrap();
        (kept > 0).then_some(())
    })
    .await;
    (link, id)
}

fn source_store(dir: &Path) -> rusqlite::Connection {
    rusqlite::Connection::open(dir.join("a").join("meta-harness.sqlite")).unwrap()
}

fn move_failed(dir: &Path, name: &str) -> Option<String> {
    source_store(dir)
        .query_row(
            "SELECT move_failed FROM agent_profile WHERE name = ?1",
            [name],
            |row| row.get(0),
        )
        .unwrap()
}

async fn moved_once(a: &remote::Host, b: &remote::Host, id: &str) {
    settle(a, "the agent leaves the source", |host| async move {
        host.agents().await.ok().filter(Vec::is_empty)
    })
    .await;
    let arrived = b.agents().await.unwrap();
    assert_eq!(
        arrived
            .iter()
            .map(|agent| agent.thread.as_str())
            .collect::<Vec<_>>(),
        [id]
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_carry_whose_source_cleanup_failed_retries_the_cleanup() {
    let dir = tempdir::Dir::new();
    let (link, id) = adopted_while_the_source_keeps_its_agent(dir.path()).await;

    source_store(dir.path())
        .execute_batch("DROP TRIGGER keep_agent")
        .unwrap();

    moved_once(&link.a.1, &link.b.1, &id).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_restart_finishes_a_carry_the_destination_already_adopted() {
    let dir = tempdir::Dir::new();
    let (link, id) = adopted_while_the_source_keeps_its_agent(dir.path()).await;
    let Hosts {
        a: (stopped, _), b, ..
    } = link;
    stopped.stop().await;
    source_store(dir.path())
        .execute_batch("DROP TRIGGER keep_agent")
        .unwrap();

    let (_a_service, a) = start_service(&dir.path().join("a")).await;

    moved_once(&a, &b.1, &id).await;
}

fn held_instructions(dir: &Path) -> i64 {
    let store = source_store(dir);
    store
        .execute(
            "INSERT INTO agent_change (agent, thread, turn, kind, before, after, created_ms, held)
             SELECT id, thread, 1, '\"Instructions\"', 'Keep the news page current.',
                    'Keep it brief.', 0, 1
             FROM agent_profile WHERE name = 'news-bot'",
            [],
        )
        .unwrap();
    store.last_insert_rowid()
}

const MOVING: &str = "news-bot is moving to ";

#[tokio::test(flavor = "multi_thread")]
async fn an_agent_refuses_every_change_on_the_host_it_leaves_until_its_carry_finishes() {
    let dir = tempdir::Dir::new();
    let (link, id) = adopted_while_the_source_keeps_its_agent(dir.path()).await;
    let held = held_instructions(dir.path());
    let a = &link.a.1;
    let before = a.agent_instructions("news-bot").await.unwrap();

    assert_refused(
        a.agent_set_instructions("news-bot", "Keep it brief.").await,
        MOVING,
    );
    assert_refused(a.agent_apply("news-bot", held).await, MOVING);
    assert_refused(a.agent_undo("news-bot", held).await, MOVING);
    assert_refused(
        a.agent_update("news-bot", Some("Avalon".to_owned()), None, None, None)
            .await,
        MOVING,
    );
    assert_refused(
        a.agent_routine_add("news-bot", every_hour("Morning", "Check the feeds."))
            .await,
        MOVING,
    );
    assert_refused(a.agent_routine_remove("news-bot", "any").await, MOVING);
    assert_refused(a.agent_remove("news-bot").await, MOVING);
    assert_eq!(a.agent_instructions("news-bot").await.unwrap(), before);
    assert!(a.agent_changes("news-bot").await.unwrap()[0].held);

    let Hosts {
        a: (stopped, _), b, ..
    } = link;
    stopped.stop().await;
    let (_a_service, a) = start_service(&dir.path().join("a")).await;
    assert_refused(
        a.agent_set_instructions("news-bot", "Keep it brief.").await,
        MOVING,
    );

    source_store(dir.path())
        .execute_batch("DROP TRIGGER keep_agent")
        .unwrap();
    moved_once(&a, &b.1, &id).await;
    b.1.agent_set_instructions("news-bot", "# news-bot\nKeep it brief.")
        .await
        .unwrap();
    assert_eq!(
        b.1.agent_instructions("news-bot").await.unwrap(),
        "# news-bot\nKeep it brief."
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn an_agent_whose_carry_the_destination_refused_can_be_changed_and_removed_again() {
    let dir = tempdir::Dir::new();
    let (link, thread) = departing_bot(dir.path()).await;
    rusqlite::Connection::open(dir.path().join("b").join("meta-harness.sqlite"))
        .unwrap()
        .execute_batch(
            "CREATE TRIGGER refuse_agent BEFORE INSERT ON agent_profile \
             BEGIN SELECT RAISE(ABORT, 'refused'); END;",
        )
        .unwrap();
    let environment = link.b.1.environment_id().await.unwrap();
    thread.handoff_start(&environment, None).await.unwrap();
    wait(&thread, |s| departed(s).is_some()).await;

    settle(
        &link.a.1,
        "the agent is changeable again",
        |host| async move {
            host.agent_set_instructions("news-bot", "# news-bot\nKeep it brief.")
                .await
                .ok()
        },
    )
    .await;
    let Hosts {
        a: (stopped, _), b, ..
    } = link;
    stopped.stop().await;
    let (_a_service, a) = start_service(&dir.path().join("a")).await;
    settle(&a, "the retried carry fails again", |host| async move {
        host.agent_update(
            "news-bot",
            None,
            Some("lucide:newspaper".to_owned()),
            None,
            None,
        )
        .await
        .ok()
    })
    .await;
    settle(&a, "the agent is removable again", |host| async move {
        host.agent_remove("news-bot").await.ok()
    })
    .await;
    assert!(a.agents().await.unwrap().is_empty());
    assert!(b.1.agents().await.unwrap().is_empty());
}

async fn refused_then_stopped(dir: &Path) -> (Service, remote::Host) {
    let (link, thread) = departing_bot(dir).await;
    rusqlite::Connection::open(dir.join("b").join("meta-harness.sqlite"))
        .unwrap()
        .execute_batch(
            "CREATE TRIGGER refuse_agent BEFORE INSERT ON agent_profile \
             BEGIN SELECT RAISE(ABORT, 'refused'); END;",
        )
        .unwrap();
    let environment = link.b.1.environment_id().await.unwrap();
    thread.handoff_start(&environment, None).await.unwrap();
    wait(&thread, |s| departed(s).is_some()).await;
    settle(
        &link.a.1,
        "the agent is changeable again",
        |host| async move {
            host.agent_set_instructions("news-bot", "# news-bot\nKeep it brief.")
                .await
                .ok()
        },
    )
    .await;
    let Hosts {
        a: (stopped, _), b, ..
    } = link;
    stopped.stop().await;
    b
}

async fn destination_at(dir: &Path, answer: bool) -> tokio::sync::mpsc::UnboundedReceiver<()> {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    source_store(dir)
        .execute(
            "UPDATE host_link SET address = ?1",
            [format!("ws://{}", listener.local_addr().unwrap())],
        )
        .unwrap();
    let (tried, tries) = tokio::sync::mpsc::unbounded_channel();
    tokio::spawn(async move {
        let mut held = Vec::new();
        while let Ok((connection, _)) = listener.accept().await {
            if answer {
                drop(connection);
            } else {
                held.push(connection);
            }
            let _ = tried.send(());
        }
    });
    tries
}

async fn tried(tries: &mut tokio::sync::mpsc::UnboundedReceiver<()>) {
    tokio::time::timeout(Duration::from_secs(60), tries.recv())
        .await
        .expect("the restart tries the carry again");
}

async fn removable_again(a: &remote::Host) {
    settle(a, "the agent is removable again", |host| async move {
        host.agent_remove("news-bot").await.ok()
    })
    .await;
    assert!(a.agents().await.unwrap().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_restart_tries_a_failed_carry_once_when_the_destination_is_gone() {
    let dir = tempdir::Dir::new();
    let _link = refused_then_stopped(dir.path()).await;
    let mut tries = destination_at(dir.path(), true).await;

    let (_a_service, a) = start_service(&dir.path().join("a")).await;
    tried(&mut tries).await;
    removable_again(&a).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_failed_carry_whose_one_try_was_cut_short_is_still_tried_once() {
    let dir = tempdir::Dir::new();
    let _link = refused_then_stopped(dir.path()).await;
    let mut hanging = destination_at(dir.path(), false).await;
    let (a_service, _a) = start_service(&dir.path().join("a")).await;
    tried(&mut hanging).await;
    a_service.stop().await;
    let mut tries = destination_at(dir.path(), true).await;

    let (_a_service, a) = start_service(&dir.path().join("a")).await;
    tried(&mut tries).await;
    removable_again(&a).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn an_agent_whose_memory_is_too_large_to_carry_can_be_changed_again() {
    let dir = tempdir::Dir::new();
    let (link, thread) = departing_bot(dir.path()).await;
    let memory = link.a.1.agents().await.unwrap()[0].memory.clone();
    std::fs::File::create(memory.join("archive.md"))
        .unwrap()
        .set_len(100 * 1024 * 1024 + 1)
        .unwrap();
    let environment = link.b.1.environment_id().await.unwrap();
    thread.handoff_start(&environment, None).await.unwrap();
    wait(&thread, |s| departed(s).is_some()).await;

    settle(
        &link.a.1,
        "the agent is changeable again",
        |host| async move {
            host.agent_set_instructions("news-bot", "# news-bot\nKeep it brief.")
                .await
                .ok()
        },
    )
    .await;
    assert!(link.b.1.agents().await.unwrap().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_carry_that_could_not_reach_the_destination_is_retried_until_it_arrives() {
    let dir = tempdir::Dir::new();
    let (link, thread) = departing_bot(dir.path()).await;
    let unreachable = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let store = source_store(dir.path());
    let address: String = store
        .query_row("SELECT address FROM host_link", [], |row| row.get(0))
        .unwrap();
    store
        .execute(
            "UPDATE host_link SET address = ?1",
            [format!("ws://{}", unreachable.local_addr().unwrap())],
        )
        .unwrap();
    let environment = link.b.1.environment_id().await.unwrap();
    thread.handoff_start(&environment, None).await.unwrap();
    let id = departed(&wait(&thread, |s| departed(s).is_some()).await).unwrap();

    let (dropped, _) = tokio::time::timeout(Duration::from_secs(60), unreachable.accept())
        .await
        .expect("the source tries to reach the destination")
        .unwrap();
    drop(dropped);
    drop(unreachable);
    store
        .execute("UPDATE host_link SET address = ?1", [address])
        .unwrap();

    moved_once(&link.a.1, &link.b.1, &id).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_refused_carry_whose_agent_record_cannot_be_removed_still_removes_its_routines() {
    let (dir, repo_a, repo_b, link, _name) = linked_repos().await;
    let id = moved_from_a(&link, &repo_a, &repo_b).await;
    let carrier = linked_as(&dir.path().join("a")).await;
    rusqlite::Connection::open(dir.path().join("b").join("meta-harness.sqlite"))
        .unwrap()
        .execute_batch(
            "CREATE TRIGGER keep_agent BEFORE DELETE ON agent_profile \
             BEGIN SELECT RAISE(ABORT, 'kept'); END;",
        )
        .unwrap();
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
async fn a_host_named_alike_cannot_carry_a_thread_another_host_moved() {
    let dir = tempdir::Dir::new();
    let (origin, url) = shared_remote(dir.path());
    let repo_a = clone_project(dir.path(), &origin, &url, "repo-a");
    let repo_b = clone_project(dir.path(), &origin, &url, "repo-b");
    let (link, _name) = linked(dir.path()).await;
    let (_second_service, second) = start_service(&dir.path().join("second")).await;
    remote_on_free(&second).await;
    let code = invite(&link.b.1, ClientKind::Host, Access::Auto).await;
    second
        .host_add(&link.url_b, &code, Some(Access::Auto))
        .await
        .unwrap();
    let id = moved_from_a(&link, &repo_a, &repo_b).await;

    let alike = linked_as(&dir.path().join("second")).await;
    assert_refused(
        alike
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
        "did not arrive through",
    );
    assert!(link.b.1.agents().await.unwrap().is_empty());

    linked_as(&dir.path().join("a"))
        .await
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
    assert_eq!(link.b.1.agents().await.unwrap().len(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_renamed_host_carries_through_its_old_label_but_a_same_named_host_cannot() {
    let dir = tempdir::Dir::new();
    let (origin, url) = shared_remote(dir.path());
    let repo_a = clone_project(dir.path(), &origin, &url, "repo-a");
    let repo_b = clone_project(dir.path(), &origin, &url, "repo-b");
    let (link, _name) = linked(dir.path()).await;
    let id = moved_from_a(&link, &repo_a, &repo_b).await;
    rusqlite::Connection::open(dir.path().join("b").join("meta-harness.sqlite"))
        .unwrap()
        .execute_batch("UPDATE host_label SET migrated_from = label, label = label || ' 2';")
        .unwrap();
    let (_second_service, second) = start_service(&dir.path().join("second")).await;
    remote_on_free(&second).await;
    let code = invite(&link.b.1, ClientKind::Host, Access::Auto).await;
    second
        .host_add(&link.url_b, &code, Some(Access::Auto))
        .await
        .unwrap();

    let alike = linked_as(&dir.path().join("second")).await;
    assert_refused(
        alike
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
        "did not arrive through",
    );
    assert!(link.b.1.agents().await.unwrap().is_empty());

    linked_as(&dir.path().join("a"))
        .await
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
    assert_eq!(link.b.1.agents().await.unwrap().len(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_second_host_named_alike_still_carries_its_agent() {
    let dir = tempdir::Dir::new();
    let (origin, url) = shared_remote(dir.path());
    let repo_second = clone_project(dir.path(), &origin, &url, "repo-second");
    let repo_b = clone_project(dir.path(), &origin, &url, "repo-b");
    let (link, _name) = linked(dir.path()).await;
    let (_second_service, second) = start_service(&dir.path().join("second")).await;
    remote_on_free(&second).await;
    let code = invite(&link.b.1, ClientKind::Host, Access::Auto).await;
    second
        .host_add(&link.url_b, &code, Some(Access::Auto))
        .await
        .unwrap();

    link.b.1.project(&repo_b).await.unwrap();
    let created = second.agent_create(news_bot(&repo_second)).await.unwrap();
    let project = second.project(&repo_second).await.unwrap();
    let thread = project.open(&created.thread).await.unwrap();
    wait(&thread, completed(1)).await;
    let environment = link.b.1.environment_id().await.unwrap();
    thread.handoff_start(&environment, None).await.unwrap();
    let id = departed(&wait(&thread, |s| departed(s).is_some()).await).unwrap();

    let arrived = settle(&link.b.1, "the agent arrived", |host| async move {
        host.agents().await.ok().filter(|agents| !agents.is_empty())
    })
    .await;
    assert_eq!(
        (arrived[0].name.as_str(), arrived[0].thread.as_str()),
        ("news-bot", id.as_str())
    );
}
