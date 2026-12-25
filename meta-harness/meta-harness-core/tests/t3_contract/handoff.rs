use super::*;
use futures_util::StreamExt;
use meta_harness_core::{CarriedTools, ChatItem, Handoff, UnfinishedMove};
use tokio::io::AsyncWriteExt;

pub(super) fn departed(snapshot: &Snapshot) -> Option<String> {
    match &snapshot.handoff {
        Some(Handoff::Departed { thread_id, .. }) => Some(thread_id.clone()),
        _ => None,
    }
}

pub(super) async fn linked_repos(dir: &Path) -> (PathBuf, PathBuf, Hosts) {
    let (origin, url) = shared_remote(dir);
    let repo_a = clone_project(dir, &origin, &url, "repo-a");
    let repo_b = clone_project(dir, &origin, &url, "repo-b");
    let (link, _) = linked(dir).await;
    (repo_a, repo_b, link)
}

#[tokio::test(flavor = "multi_thread")]
async fn a_second_same_named_host_carries_its_own_memory_and_routines_and_announces_the_move() {
    let dir = tempdir::Dir::new();
    let (repo_a, repo_b, link) = linked_repos(dir.path()).await;
    let (_service, source) = second_host(dir.path(), &link).await;
    let instructions = format!("# {}\nKeep the news page current.", "A".repeat(41));
    let created = source.agent_create(news_bot(&repo_a)).await.unwrap();
    let project_a = source.project(&repo_a).await.unwrap();
    let project_b = link.b.1.project(&repo_b).await.unwrap();
    let thread = project_a.open(&created.thread).await.unwrap();
    wait(&thread, completed(1)).await;
    source
        .agent_set_instructions("news-bot", &instructions)
        .await
        .unwrap();
    std::fs::create_dir_all(created.memory.join("days")).unwrap();
    std::fs::write(created.memory.join("days/monday.md"), "Saw 4 items.\n").unwrap();
    source
        .agent_routine_add("news-bot", every_hour("Morning", "Check the feeds."))
        .await
        .unwrap();
    let mut left = source.agent_announcements().await.unwrap();
    let mut joined = link.b.1.agent_announcements().await.unwrap();

    let id = depart(&link, &thread).await;
    for stream in [&mut left, &mut joined] {
        announced(stream).await;
    }

    let arrived = settle("the agent arrived", async || {
        link.b
            .1
            .agents()
            .await
            .ok()
            .filter(|agents| !agents.is_empty())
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
    assert_eq!(
        link.b.1.agent_instructions("news-bot").await.unwrap(),
        instructions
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
    assert!(source.agents().await.unwrap().is_empty());
    assert!(source.agent_routines("news-bot").await.is_err());
    assert!(routines_of(&thread).await.is_empty());
}

async fn moved_from_a(link: &Hosts, repo_a: &Path, repo_b: &Path) -> String {
    let _ = link.b.1.project(repo_b).await.unwrap();
    let project_a = link.a.1.project(repo_a).await.unwrap();
    let thread = project_a
        .start(start("append first", worktree(), Permissions::FullAccess))
        .await
        .unwrap();
    wait(&thread, completed(1)).await;
    depart(link, &thread).await
}

pub(super) async fn depart(link: &Hosts, thread: &remote::Thread) -> String {
    let environment = link.b.1.environment_id().await.unwrap();
    thread
        .handoff_start(&environment, None, None)
        .await
        .unwrap();
    departed(&wait(thread, |s| departed(s).is_some()).await).unwrap()
}

pub(super) async fn depart_by_t3(dir: &Path, link: &Hosts, thread: &remote::Thread) -> String {
    let environment = link.b.1.environment_id().await.unwrap();
    let payload = json!({"threadId": thread.id(), "environmentId": environment});
    t3_call(&dir.join("a"), "threadHandoff.start", payload).await;
    departed(&wait(thread, |s| departed(s).is_some()).await).unwrap()
}

pub(super) async fn unfinished(host: &remote::Host, thread: &str) -> UnfinishedMove {
    settle("the move is unfinished", async || {
        let moves = host.unfinished_moves().await.unwrap().into_iter();
        moves
            .filter(|left| !left.trying)
            .find(|left| left.thread == thread)
    })
    .await
}

pub(super) async fn finished(host: &remote::Host) {
    settle("no move is unfinished", async || {
        let moves = host.unfinished_moves().await.unwrap();
        moves.is_empty().then_some(())
    })
    .await;
}

async fn carrier(home: &remote::Host, url: &str) -> remote::Host {
    let code = invite(home, ClientKind::Host, Access::Auto).await;
    let paired = remote::pair(url, &code, "carrier").await.unwrap();
    let host = remote::Host::connect_to(url, &paired.token, "carrier")
        .await
        .unwrap();
    host.t3_pairing("Another machine").await.unwrap();
    host
}

pub(super) async fn linked_as(home: &Path) -> remote::Host {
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

pub(crate) fn carried(instructions: &str) -> AgentCarry {
    let permissions = Permissions::Auto;
    AgentCarry {
        name: "news-bot".into(),
        title: "news-bot".into(),
        icon: String::new(),
        named: true,
        model: model(),
        permissions,
        files: vec![CarriedFile {
            path: "instructions.md".to_owned(),
            bytes: base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(instructions),
        }],
        routines: Vec::new(),
        handoff: String::new(),
        set: None,
        paused: Vec::new(),
    }
}

pub(super) fn routine_copy(title: &str) -> serde_json::Value {
    json!({
        "id": null,
        "title": title,
        "prompt": "Check the feeds.",
        "enabled": true,
        "schedule": {"type": "interval", "everyMs": 3_600_000},
        "modelSelection": {"instanceId": AGENT, "model": AGENT, "options": []},
        "runtimeMode": "auto",
        "interactionMode": "default",
        "workspaceStrategy": {"type": "root"},
    })
}

#[tokio::test(flavor = "multi_thread")]
async fn only_the_paired_origin_can_retry_a_failed_carry_and_introduce_the_renamed_agent() {
    let dir = tempdir::Dir::new();
    let (repo_a, repo_b, link) = linked_repos(dir.path()).await;
    let id = moved_from_a(&link, &repo_a, &repo_b).await;
    let store = store(dir.path(), "b");
    store
        .execute_batch("UPDATE host_label SET migrated_from = label, label = label || ' 2';")
        .unwrap();
    let _second = second_host(dir.path(), &link).await;
    let host = &link.b.1;
    refuse_alike(dir.path(), &link, &id).await;
    let stranger = carrier(host, &link.url_b).await;
    let mut profile = news_carry();
    assert_refused(
        stranger.adopt_agent(&id, profile.clone()).await,
        "did not arrive from",
    );
    let tools = CarriedTools {
        assumed: false,
        workspace: "w1".to_owned(),
        given: false,
        set: None,
        changes: Default::default(),
        ceilings: Default::default(),
    };
    assert_refused(
        stranger.carry_tools(&id, tools).await,
        "did not arrive from",
    );
    assert!(host.agents().await.unwrap().is_empty());

    let carrier = linked_as(&dir.path().join("a")).await;
    let project = host.project(&repo_b).await.unwrap();
    let thread = project.open(&id).await.unwrap();
    refuse_second_routine(&carrier, &thread).await;
    assert!(host.agents().await.unwrap().is_empty());
    profile.icon = "lucide:newspaper".into();
    profile.title = "A".repeat(41);
    assert!(carrier.adopt_agent(&id, profile.clone()).await.is_err());
    assert!(host.agents().await.unwrap().is_empty());

    profile.title = "Morning Desk".into();
    store
        .execute_batch(
            "CREATE TRIGGER refuse_icon BEFORE UPDATE OF icon ON agent_profile
             BEGIN SELECT RAISE(ABORT, 'icon refused'); END;",
        )
        .unwrap();
    assert!(carrier.adopt_agent(&id, profile.clone()).await.is_err());
    assert!(host.agents().await.unwrap().is_empty());
    store.execute_batch("DROP TRIGGER refuse_icon").unwrap();
    profile.permissions = Permissions::FullAccess;
    let mut routine = routine_copy("Morning");
    routine["runtimeMode"] = json!("full-access");
    profile.routines.push(routine);
    carrier.adopt_agent(&id, profile.clone()).await.unwrap();
    let agents = host.agents().await.unwrap();
    assert_eq!(agents.len(), 1);
    assert_eq!(agents[0].permissions, Permissions::Auto);
    assert_eq!(
        host.agent_routines("news-bot").await.unwrap()[0].runtime_mode,
        "auto"
    );
    profile.handoff = "different-move".into();
    assert_refused(
        carrier.adopt_agent(&id, profile).await,
        "already has an agent",
    );
    wait(&thread, |s| {
        s.turns.iter().any(|turn| {
            turn.prompt
                .starts_with("You are Morning Desk, a persistent agent.")
        })
    })
    .await;
    assert_eq!(
        host.agent_instructions("news-bot").await.unwrap(),
        "# Morning Desk\nKeep the news page current."
    );
    let next = moved_from_a(&link, &repo_a, &repo_b).await;
    store
        .execute_batch(
            "CREATE TRIGGER keep_arrival BEFORE DELETE ON agent_arrival
             BEGIN SELECT RAISE(ABORT, 'kept'); END;",
        )
        .unwrap();
    refuse_second_routine(&carrier, &project.open(&next).await.unwrap()).await;
    let listed = host.agents().await.unwrap();
    assert!(listed.iter().all(|agent| agent.thread != next));
    store.execute_batch("DROP TRIGGER keep_arrival").unwrap();
    carrier.adopt_agent(&next, news_carry()).await.unwrap();
}

fn news_carry() -> AgentCarry {
    carried("# news-bot\nKeep the news page current.")
}

#[tokio::test(flavor = "multi_thread")]
async fn an_adoption_that_was_cut_off_is_finished_by_the_same_carry() {
    let dir = tempdir::Dir::new();
    let (repo_a, repo_b, link) = linked_repos(dir.path()).await;
    let id = moved_from_a(&link, &repo_a, &repo_b).await;
    let (host, store) = (&link.b.1, store(dir.path(), "b"));
    let thread = host
        .project(&repo_b)
        .await
        .unwrap()
        .open(&id)
        .await
        .unwrap();
    settle("the thread runs with full access", async || {
        thread.set_permissions(Permissions::FullAccess).await.ok()
    })
    .await;
    let carrier = linked_as(&dir.path().join("a")).await;
    keep_arrivals(&store);
    let mut profile = news_carry();
    profile.handoff = "this-move".into();
    profile.routines = vec![routine_copy("Morning"), routine_copy("Evening")];

    store
        .execute_batch(
            "CREATE TRIGGER refuse_carried BEFORE UPDATE OF carried ON agent_profile
             BEGIN SELECT RAISE(ABORT, 'refused'); END;
             CREATE TRIGGER keep_agent BEFORE DELETE ON agent_profile
             BEGIN SELECT RAISE(ABORT, 'kept'); END;",
        )
        .unwrap();
    assert!(carrier.adopt_agent(&id, profile.clone()).await.is_err());
    store
        .execute_batch("DROP TRIGGER refuse_carried; DROP TRIGGER keep_agent;")
        .unwrap();
    carrier.adopt_agent(&id, profile.clone()).await.unwrap();
    let first = arrived_whole(host, &thread).await;
    let routines = host.agent_routines("news-bot").await.unwrap();
    assert_eq!(routines.len(), 2);
    host.agent_routine_remove("news-bot", &routines[0].id)
        .await
        .unwrap();
    assert_eq!(first.permissions, Permissions::Auto);
    assert_eq!(thread.permissions().await.unwrap(), Some(Permissions::Auto));

    cut_off(host, &store).await;
    carrier.adopt_agent(&id, profile.clone()).await.unwrap();
    assert_eq!(arrived_whole(host, &thread).await.id, first.id);
    assert_eq!(routines_of(&thread).await, ["Evening", "Morning"]);
    carrier.adopt_agent(&id, profile).await.unwrap();
    assert_eq!(host.agents().await.unwrap().len(), 1);
}

pub(super) fn keep_arrivals(store: &rusqlite::Connection) {
    store
        .execute_batch(
            "CREATE TABLE kept_arrival AS SELECT * FROM agent_arrival;
             CREATE TABLE kept_routine AS SELECT * FROM agent_arrival_routine;
             CREATE TRIGGER keep_arrival BEFORE DELETE ON agent_arrival
             BEGIN INSERT INTO kept_arrival VALUES (OLD.agent, OLD.thread, OLD.memory); END;
             CREATE TRIGGER keep_routine BEFORE DELETE ON agent_arrival_routine
             BEGIN INSERT INTO kept_routine
                   VALUES (OLD.agent, OLD.routine, OLD.written, OLD.settled); END;",
        )
        .unwrap();
}

pub(super) async fn cut_off(host: &remote::Host, store: &rusqlite::Connection) {
    settle("the opening message is sent", async || {
        let sql = "SELECT count(*) FROM agent_arrival";
        let open: i64 = store.query_row(sql, [], |row| row.get(0)).unwrap();
        (open == 0).then_some(())
    })
    .await;
    let sql = "SELECT id FROM agent_profile";
    let id: String = store.query_row(sql, [], |row| row.get(0)).unwrap();
    store
        .execute_batch("DELETE FROM agent_profile; DELETE FROM agent_thread;")
        .unwrap();
    assert!(host.agents().await.unwrap().is_empty());
    for table in ["arrival", "arrival_routine"] {
        let kept = table.trim_start_matches("arrival_");
        let sql = format!(
            "INSERT OR REPLACE INTO agent_{table} SELECT * FROM kept_{kept}
             WHERE agent = ?1 ORDER BY rowid"
        );
        assert!(store.execute(&sql, [&id]).unwrap() > 0, "{table}");
    }
}

async fn routines_of(thread: &remote::Thread) -> Vec<String> {
    let routines = thread.automations().await.unwrap().current();
    let mut titles: Vec<_> = routines.into_iter().map(|routine| routine.title).collect();
    titles.sort();
    titles
}

#[tokio::test(flavor = "multi_thread")]
async fn a_cut_off_adoption_leaves_no_routine_behind_and_takes_the_version_carried_last() {
    let dir = tempdir::Dir::new();
    let (repo_a, repo_b, link) = linked_repos(dir.path()).await;
    let id = moved_from_a(&link, &repo_a, &repo_b).await;
    let (host, store) = (&link.b.1, store(dir.path(), "b"));
    let thread = host
        .project(&repo_b)
        .await
        .unwrap()
        .open(&id)
        .await
        .unwrap();
    let carrier = linked_as(&dir.path().join("a")).await;
    keep_arrivals(&store);
    let mut profile = news_carry();
    profile.routines = ["Morning", "Evening", "Night"].map(routine_copy).into();
    for (index, routine) in profile.routines.iter_mut().enumerate() {
        routine["id"] = json!(format!("source-{index}"));
    }

    store
        .execute_batch(
            "CREATE TRIGGER lose_answer BEFORE UPDATE ON agent_arrival_routine
             BEGIN SELECT RAISE(ABORT, 'lost'); END;",
        )
        .unwrap();
    assert_refused(carrier.adopt_agent(&id, profile.clone()).await, "lost");
    assert!(routines_of(&thread).await.is_empty());
    store.execute_batch("DROP TRIGGER lose_answer").unwrap();
    carrier.adopt_agent(&id, profile.clone()).await.unwrap();

    cut_off(host, &store).await;
    let mut unsafe_path = profile.clone();
    unsafe_path.files[0].path = "../instructions.md".into();
    assert!(carrier.adopt_agent(&id, unsafe_path).await.is_err());
    assert!(routines_of(&thread).await.is_empty());
    carrier.adopt_agent(&id, profile.clone()).await.unwrap();
    assert_eq!(routines_of(&thread).await, ["Evening", "Morning", "Night"]);

    cut_off(host, &store).await;
    let mut edited = profile.clone();
    edited.files = carried("# news-bot\nKeep it brief.").files;
    edited.permissions = Permissions::Supervised;
    edited.routines.remove(1);
    edited.routines[0]["title"] = json!("Dawn");
    carrier.adopt_agent(&id, edited).await.unwrap();
    assert_eq!(
        host.agent_instructions("news-bot").await.unwrap(),
        "# news-bot\nKeep it brief."
    );
    assert_eq!(routines_of(&thread).await, ["Dawn", "Night"]);
    let routines = host.agent_routines("news-bot").await.unwrap();
    assert!(
        routines
            .iter()
            .all(|r| r.runtime_mode == "approval-required")
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn an_adoption_refuses_a_copy_that_was_edited_on_this_host_and_keeps_it() {
    let dir = tempdir::Dir::new();
    let (repo_a, repo_b, link) = linked_repos(dir.path()).await;
    let id = moved_from_a(&link, &repo_a, &repo_b).await;
    let (host, store) = (&link.b.1, store(dir.path(), "b"));
    let project = host.project(&repo_b).await.unwrap();
    let thread = project.open(&id).await.unwrap();
    let carrier = linked_as(&dir.path().join("a")).await;
    keep_arrivals(&store);
    let mut profile = news_carry();
    profile.routines = ["Morning", "Evening"].map(routine_copy).into();
    carrier.adopt_agent(&id, profile.clone()).await.unwrap();
    let memory = host.agents().await.unwrap()[0].memory.clone();
    let instructions = memory.join("instructions.md");
    const EDITED: &str = "was changed on this host";

    cut_off(host, &store).await;
    let routines = thread.automations().await.unwrap().current();
    let morning = routines.iter().find(|r| r.title == "Morning").unwrap();
    let toggle = async |on| {
        thread
            .set_automation_enabled(&morning.id, on)
            .await
            .unwrap()
    };
    toggle(false).await;
    for _ in 0..2 {
        assert_refused(carrier.adopt_agent(&id, profile.clone()).await, EDITED);
        assert!(host.agents().await.unwrap().is_empty());
        assert_eq!(routines_of(&thread).await, ["Morning"]);
    }
    toggle(true).await;
    carrier.adopt_agent(&id, profile.clone()).await.unwrap();
    assert_eq!(routines_of(&thread).await, ["Evening", "Morning"]);

    cut_off(host, &store).await;
    let copied = std::fs::read(&instructions).unwrap();
    std::fs::write(&instructions, "# news-bot\nMine.").unwrap();
    for _ in 0..2 {
        assert_refused(carrier.adopt_agent(&id, profile.clone()).await, EDITED);
        let kept = std::fs::read_to_string(&instructions).unwrap();
        assert_eq!(kept, "# news-bot\nMine.");
    }
    std::fs::write(&instructions, copied).unwrap();
    carrier.adopt_agent(&id, profile).await.unwrap();
    assert_eq!(host.agents().await.unwrap()[0].memory, memory);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_copy_that_t3_ran_or_moved_with_its_thread_is_no_edit() {
    let dir = tempdir::Dir::new();
    let (repo_a, repo_b, link) = linked_repos(dir.path()).await;
    let id = moved_from_a(&link, &repo_a, &repo_b).await;
    let (host, store) = (&link.b.1, store(dir.path(), "b"));
    let project = host.project(&repo_b).await.unwrap();
    let thread = project.open(&id).await.unwrap();
    wait(&thread, completed(1)).await;
    let carrier = linked_as(&dir.path().join("a")).await;
    keep_arrivals(&store);
    let soon = "SELECT strftime('%Y-%m-%dT%H:%M:%fZ', 'now', '+20 seconds')";
    let soon: String = store.query_row(soon, [], |row| row.get(0)).unwrap();
    let mut profile = news_carry();
    profile.routines = ["Morning", "Once"].map(routine_copy).into();
    profile.routines[1]["schedule"] = json!({"type": "once", "runAt": soon});
    carrier.adopt_agent(&id, profile.clone()).await.unwrap();
    assert_eq!(routines_of(&thread).await, ["Morning", "Once"]);

    cut_off(host, &store).await;
    settle("the one-time routine ran", async || {
        (routines_of(&thread).await == ["Morning"]).then_some(())
    })
    .await;
    let mut unsafe_path = profile.clone();
    unsafe_path.files[0].path = "../instructions.md".into();
    assert!(carrier.adopt_agent(&id, unsafe_path).await.is_err());
    assert!(routines_of(&thread).await.is_empty());
    carrier.adopt_agent(&id, profile.clone()).await.unwrap();
    assert_eq!(routines_of(&thread).await, ["Morning"]);

    cut_off(host, &store).await;
    let other = dir.path().join("other");
    seed_repo(&other);
    host.project(&other).await.unwrap();
    let root = other.canonicalize().unwrap();
    settle("the thread moves to another project", async || {
        project.move_thread(&id, root.to_str()).await.ok()
    })
    .await;
    carrier.adopt_agent(&id, profile).await.unwrap();
    let agents = host.agents().await.unwrap();
    assert_eq!(Path::new(&agents[0].root), root);
    assert_eq!(agents[0].thread, id);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_refused_adoption_leaves_no_capability_set_and_the_next_one_brings_its_own() {
    let dir = tempdir::Dir::new();
    let (repo_a, repo_b, link) = linked_repos(dir.path()).await;
    let host = &link.b.1;
    let sets = vec![set_of("everyday", &["alpha"]), set_of("hiring", &["beta"])];
    apply_sets(host, "w1", sets).await;
    let id = moved_from_a(&link, &repo_a, &repo_b).await;
    let project = host.project(&repo_b).await.unwrap();
    let thread = project.open(&id).await.unwrap();
    let carrier = linked_as(&dir.path().join("a")).await;
    let mut profile = news_carry();
    let on = |set: &str| {
        Some(CarriedTools {
            assumed: false,
            workspace: "w1".to_owned(),
            given: false,
            set: Some(set.to_owned()),
            changes: Default::default(),
            ceilings: Default::default(),
        })
    };
    profile.set = on("hiring");
    let store = store(dir.path(), "b");
    store
        .execute_batch(
            "CREATE TRIGGER refuse_agent BEFORE INSERT ON agent_profile
             BEGIN SELECT RAISE(ABORT, 'refused'); END;",
        )
        .unwrap();
    assert!(carrier.adopt_agent(&id, profile.clone()).await.is_err());
    let left = overrides(&thread).await;
    assert!(
        left == json!({}) || left == json!({"#none": true}),
        "{left}"
    );
    on_set(&thread, ThreadSet::None, &[]).await;
    store.execute_batch("DROP TRIGGER refuse_agent").unwrap();
    profile.set = on("everyday");
    carrier.adopt_agent(&id, profile).await.unwrap();
    assert_eq!(overrides(&thread).await, json!({"alpha": true}));
    on_set(&thread, ThreadSet::Id("everyday".to_owned()), &["alpha"]).await;
    let agents = host.agents().await.unwrap();
    assert_eq!(agents[0].set.as_deref(), Some("everyday"));
}

#[tokio::test(flavor = "multi_thread")]
async fn an_agent_that_arrived_starts_with_its_tools_although_the_link_drops() {
    let dir = tempdir::Dir::new();
    let (repo_a, repo_b, link) = linked_repos(dir.path()).await;
    let host = &link.b.1;
    apply_sets(host, "w1", vec![set_of("everyday", &["alpha"])]).await;
    let id = moved_from_a(&link, &repo_a, &repo_b).await;
    let project = host.project(&repo_b).await.unwrap();
    let thread = project.open(&id).await.unwrap();
    let profile = AgentCarry {
        handoff: "this-move".to_owned(),
        set: Some(CarriedTools {
            assumed: false,
            workspace: "w1".to_owned(),
            given: false,
            set: Some("everyday".to_owned()),
            changes: Default::default(),
            ceilings: Default::default(),
        }),
        ..news_carry()
    };
    let store = store(dir.path(), "b");
    store
        .execute_batch(
            "CREATE VIEW long AS WITH RECURSIVE n(i) AS
                 (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 20000000) SELECT i FROM n;
             CREATE TRIGGER slow_agent BEFORE INSERT ON agent_profile
             BEGIN SELECT count(*) FROM long; END;",
        )
        .unwrap();
    let count = |sql: &str| -> i64 { store.query_row(sql, [], |row| row.get(0)).unwrap() };
    let (from, moved, carried) = (dir.path().to_owned(), id.clone(), profile.clone());
    let dropping = move || drop_link_once_the_set_is_recorded(&from, moved, carried);
    tokio::task::spawn_blocking(dropping).await.unwrap();

    let agent = arrived_whole(host, &thread).await;
    assert_eq!(agent.set.as_deref(), Some("everyday"));
    assert_eq!(overrides(&thread).await, json!({"alpha": true}));
    let carrier = linked_as(&dir.path().join("a")).await;
    carrier.adopt_agent(&id, profile.clone()).await.unwrap();
    assert_eq!(arrived_whole(host, &thread).await.id, agent.id);

    let keep = "CREATE TABLE kept AS SELECT * FROM agent_profile;
         CREATE TABLE kept_thread AS SELECT * FROM agent_thread;
         DROP TRIGGER slow_agent;";
    store.execute_batch(keep).unwrap();
    host.agent_remove("news-bot").await.unwrap();
    let unwatched = "INSERT INTO agent_profile SELECT * FROM kept;
         INSERT OR IGNORE INTO agent_thread SELECT * FROM kept_thread;
         INSERT INTO agent_arrival (agent, thread) SELECT id, thread FROM kept;";
    store.execute_batch(unwatched).unwrap();
    carrier.adopt_agent(&id, profile).await.unwrap();
    settle("the repeated request starts the agent", async || {
        let open = count("SELECT count(*) FROM agent_arrival");
        (open == 0).then_some(())
    })
    .await;
}

fn drop_link_once_the_set_is_recorded(dir: &Path, thread: String, carried: AgentCarry) {
    let link = tokio::runtime::Runtime::new().unwrap();
    let carrier = link.block_on(linked_as(&dir.join("a")));
    let adopting = link.spawn(async move { carrier.adopt_agent(&thread, carried).await });
    let store = store(dir, "b");
    let count = |sql: &str| -> i64 { store.query_row(sql, [], |row| row.get(0)).unwrap() };
    while count("SELECT count(*) FROM thread_set WHERE copied") == 0 {
        assert!(!adopting.is_finished(), "the agent arrived unseen");
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(count("SELECT count(*) FROM agent_profile"), 0);
    link.shutdown_background();
}

async fn arrived_whole(host: &remote::Host, thread: &remote::Thread) -> Agent {
    let opened = |s: &Snapshot| {
        let opening = "You are news-bot, a persistent agent.";
        let turns = s.turns.iter();
        turns
            .filter(|turn| turn.prompt.starts_with(opening))
            .count()
    };
    wait(thread, |s| opened(s) == 1).await;
    assert_eq!(
        host.agent_instructions("news-bot").await.unwrap(),
        "# news-bot\nKeep the news page current."
    );
    let mut agents = host.agents().await.unwrap();
    assert_eq!(agents.len(), 1);
    agents.remove(0)
}

fn hiring() -> ThreadSet {
    ThreadSet::Id("hiring".to_owned())
}

pub(super) async fn hiring_thread(project: &remote::Project) -> remote::Thread {
    let begun = StartThread {
        set: SetChoice::Id("hiring".to_owned()),
        changes: threads::servers(&[("only-here", true)]),
        ..start("Go", worktree(), Permissions::FullAccess)
    };
    let thread = project.start(begun).await.unwrap();
    wait(&thread, completed(1)).await;
    thread
}

#[tokio::test(flavor = "multi_thread")]
async fn a_move_takes_the_capability_set_along_or_says_that_the_new_host_has_no_such_set() {
    let dir = tempdir::Dir::new();
    let (repo_a, repo_b, link) = linked_repos(dir.path()).await;
    let (a, b) = (&link.a.1, &link.b.1);
    let sets = || vec![set_of("everyday", &["alpha"]), set_of("hiring", &["beta"])];
    apply_sets(a, "w1", sets()).await;
    apply_sets(b, "w1", sets()).await;
    let project_a = a.project(&repo_a).await.unwrap();
    let project_b = b.project(&repo_b).await.unwrap();

    let thread = hiring_thread(&project_a).await;
    let arrived = project_b.open(&depart(&link, &thread).await).await.unwrap();
    on_set(&arrived, hiring(), &["beta"]).await;

    let bot = NewAgent {
        set: SetChoice::Id("hiring".to_owned()),
        ..news_bot(&repo_a)
    };
    let created = a.agent_create(bot).await.unwrap();
    let thread = project_a.open(&created.thread).await.unwrap();
    wait(&thread, completed(1)).await;
    let arrived = project_b.open(&depart(&link, &thread).await).await.unwrap();
    on_set(&arrived, hiring(), &["beta"]).await;
    let agents = b.agents().await.unwrap();
    assert_eq!(agents[0].set.as_deref(), Some("hiring"));

    let thread = hiring_thread(&project_a).await;
    let mut unreachable = destination_at(dir.path(), true).await;
    let id = depart_by_t3(dir.path(), &link, &thread).await;
    tried(&mut unreachable).await;
    apply_sets(b, "w1", vec![set_of("everyday", &["alpha"])]).await;
    let Hosts {
        a: (stopped, _),
        b: (_b, b),
        url_b,
    } = link;
    stopped.stop().await;
    let readdress = "UPDATE host_link SET address = ?1";
    store(dir.path(), "a").execute(readdress, [url_b]).unwrap();
    let (_a, _host) = start_service(&dir.path().join("a")).await;
    let arrived = b.project(&repo_b).await.unwrap().open(&id).await.unwrap();
    settle("the thread says that its set is missing", async || {
        let transcript = arrived.snapshot().await.unwrap().transcript;
        let told = |item: &ChatItem| {
            item.text
                .contains("capability set is not on this agent host")
        };
        transcript.iter().any(told).then_some(())
    })
    .await;
    on_set(&arrived, ThreadSet::None, &[]).await;
}

async fn refuse_second_routine(carrier: &remote::Host, thread: &remote::Thread) {
    let mut refused = routine_copy("Refused");
    refused["schedule"] = json!({"type":"unknown"});
    let mut profile = news_carry();
    profile.routines = vec![routine_copy("Morning"), refused];
    assert!(carrier.adopt_agent(thread.id(), profile).await.is_err());
    assert!(thread.automations().await.unwrap().current().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_restart_resumes_a_move_whose_carry_failed_even_when_another_agent_cannot_be_opened() {
    let dir = tempdir::Dir::new();
    let (repo_a, repo_b, link) = linked_repos(dir.path()).await;
    let profile = |name: &str| NewAgent {
        name: Some(name.into()),
        ..news_bot(&repo_a)
    };
    link.a.1.agent_create(profile("broken-bot")).await.unwrap();
    let moving = link.a.1.agent_create(profile("moving-bot")).await.unwrap();
    let project_a = link.a.1.project(&repo_a).await.unwrap();
    let thread = project_a.open(&moving.thread).await.unwrap();
    wait(&thread, completed(1)).await;
    link.b.1.project(&repo_b).await.unwrap();

    let notes = moving.memory.join("notes.md");
    std::fs::write(&notes, "Saw 4 items.\n").unwrap();
    let unreadable = <std::fs::Permissions as std::os::unix::fs::PermissionsExt>::from_mode(0o000);
    std::fs::set_permissions(&notes, unreadable).unwrap();
    let id = depart_by_t3(dir.path(), &link, &thread).await;
    settle("the carry fails for good", async || {
        move_failed(dir.path(), "moving-bot").map(|_| ())
    })
    .await;

    let Hosts {
        a: (stopped, _), b, ..
    } = link;
    stopped.stop().await;
    let readable = <std::fs::Permissions as std::os::unix::fs::PermissionsExt>::from_mode(0o600);
    std::fs::set_permissions(&notes, readable).unwrap();
    store(dir.path(), "a")
        .execute(
            "UPDATE agent_profile SET root = '/nonexistent/repo' WHERE name = 'broken-bot'",
            [],
        )
        .unwrap();

    let (_a_service, a) = start_service(&dir.path().join("a")).await;
    let arrived = settle("the moving agent arrives", async || {
        b.1.agents()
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
    settle("the moving agent leaves the first host", async || {
        a.agents()
            .await
            .ok()
            .filter(|agents| agents.iter().all(|agent| agent.name != "moving-bot"))
    })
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

pub(super) async fn departing_bot(dir: &Path) -> (Hosts, remote::Thread) {
    let (repo_a, repo_b, link) = linked_repos(dir).await;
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
    store(dir, "a")
        .execute_batch(
            "CREATE TABLE kept (at INTEGER);
             CREATE TRIGGER keep_agent BEFORE DELETE ON agent_profile
             BEGIN INSERT INTO kept VALUES (1); SELECT RAISE(FAIL, 'kept'); END;",
        )
        .unwrap();
    let id = depart(&link, &thread).await;
    settle("the source's cleanup fails", async || {
        let kept: i64 = store(dir, "a")
            .query_row("SELECT count(*) FROM kept", [], |row| row.get(0))
            .unwrap();
        (kept > 0).then_some(())
    })
    .await;
    (link, id)
}

pub(super) fn store(dir: &Path, side: &str) -> rusqlite::Connection {
    rusqlite::Connection::open(dir.join(side).join("meta-harness.sqlite")).unwrap()
}

fn move_failed(dir: &Path, name: &str) -> Option<String> {
    store(dir, "a")
        .query_row(
            "SELECT handoff FROM agent_profile LEFT JOIN thread_move
             ON thread_move.thread = agent_profile.thread AND state = 'failed'
             WHERE name = ?1",
            [name],
            |row| row.get(0),
        )
        .unwrap()
}

pub(super) async fn moved_once(a: &remote::Host, b: &remote::Host, id: &str) {
    settle("the agent leaves the source", async || {
        a.agents().await.ok().filter(Vec::is_empty)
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

fn held_instructions(dir: &Path) -> i64 {
    let store = store(dir, "a");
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
    assert_refused(rename(a, "Avalon").await, MOVING);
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

    store(dir.path(), "a")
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

pub(super) async fn refused_then_stopped(dir: &Path) -> (Service, remote::Host) {
    let (link, thread) = departing_bot(dir).await;
    store(dir, "b")
        .execute_batch(
            "CREATE TRIGGER refuse_agent BEFORE INSERT ON agent_profile \
             BEGIN SELECT RAISE(ABORT, 'refused'); END;",
        )
        .unwrap();
    depart(&link, &thread).await;
    settle("the agent is changeable again", async || {
        link.a
            .1
            .agent_set_instructions("news-bot", "# news-bot\nKeep it brief.")
            .await
            .ok()
    })
    .await;
    let later = every_hour("Later", "Check the feeds.");
    link.a.1.agent_routine_add("news-bot", later).await.unwrap();
    let Hosts {
        a: (stopped, _), b, ..
    } = link;
    stopped.stop().await;
    b
}

#[tokio::test(flavor = "multi_thread")]
async fn a_routine_added_after_a_refused_move_leaves_with_the_retry() {
    let dir = tempdir::Dir::new();
    let b = refused_then_stopped(dir.path()).await;
    store(dir.path(), "b")
        .execute_batch("DROP TRIGGER refuse_agent")
        .unwrap();
    let (_a, a) = start_service(&dir.path().join("a")).await;
    left(&a).await;
    assert_eq!(titles(&b.1).await, ["Later"]);
    assert!(t3_tasks(&dir.path().join("a")).await.is_empty());
}

pub(super) async fn left(source: &remote::Host) {
    settle("the agent leaves the source", async || {
        source.agents().await.ok().filter(Vec::is_empty)
    })
    .await;
}

pub(super) async fn titles(host: &remote::Host) -> Vec<String> {
    let routines = host.agent_routines("news-bot").await.unwrap();
    routines.into_iter().map(|routine| routine.title).collect()
}

pub(super) async fn answer_lost(
    listener: tokio::net::TcpListener,
    address: String,
    b: &remote::Host,
    arrives: bool,
) {
    let pass = async {
        let mut passing = futures_util::stream::FuturesUnordered::new();
        loop {
            tokio::select! {
                here = listener.accept() => {
                    passing.push(passed_until_large(here.unwrap().0, &address, arrives));
                }
                Some(large) = passing.next(), if !passing.is_empty() => if large {
                    return;
                }
            }
        }
    };
    let adopted = settle("the destination adopts the agent", async || {
        (!b.agents().await.unwrap().is_empty()).then_some(())
    });
    tokio::select! {
        () = pass => {}
        () = adopted => {}
    }
}

async fn passed_until_large(here: tokio::net::TcpStream, address: &str, arrives: bool) -> bool {
    let there = tokio::net::TcpStream::connect(address.trim_start_matches("ws://"))
        .await
        .unwrap();
    let ((mut from_a, mut to_a), (mut from_b, mut to_b)) = (here.into_split(), there.into_split());
    let (mut up, mut down, mut sent) = (vec![0; 64 * 1024], vec![0; 64 * 1024], 0);
    loop {
        let large = sent > LARGE / 2;
        tokio::select! {
            read = from_a.read(&mut up) => {
                let read = read.unwrap();
                if read == 0 {
                    assert!(!large, "the source hung up after {sent} bytes");
                    return false;
                }
                sent += read;
                if sent > LARGE / 2 && !arrives {
                    return true;
                }
                to_b.write_all(&up[..read]).await.unwrap();
            }
            read = from_b.read(&mut down) => {
                let answer = &down[..read.unwrap()];
                if large {
                    assert!(!answer.is_empty(), "the destination hung up");
                    let answer = String::from_utf8_lossy(answer);
                    assert!(!answer.contains("error"), "{answer}");
                } else if answer.is_empty() || to_a.write_all(answer).await.is_err() {
                    return false;
                }
            }
        }
    }
}

pub(super) const LARGE: usize = 512 * 1024;

pub(super) async fn answer_lost_once(
    dir: &Path,
    then_fails: bool,
) -> (Hosts, remote::Thread, String) {
    let (link, thread) = departing_bot(dir).await;
    let address = move_lost_once(dir, &link, &thread, true, then_fails).await;
    (link, thread, address)
}

pub(super) async fn move_lost_once(
    dir: &Path,
    link: &Hosts,
    thread: &remote::Thread,
    arrives: bool,
    then_fails: bool,
) -> String {
    use std::os::unix::fs::PermissionsExt;
    let a = &link.a.1;
    let sent = every_hour("Sent", "Check the feeds.");
    a.agent_routine_add("news-bot", sent).await.unwrap();
    let notes = a.agents().await.unwrap()[0].memory.join("notes.md");
    std::fs::write(&notes, "x".repeat(LARGE)).unwrap();
    let mode = |mode| std::fs::set_permissions(&notes, std::fs::Permissions::from_mode(mode));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address: String = store(dir, "a")
        .query_row("SELECT address FROM host_link", [], |row| row.get(0))
        .unwrap();
    point_at(dir, &format!("ws://{}", listener.local_addr().unwrap()));
    let lost = async {
        answer_lost(listener, address.clone(), &link.b.1, arrives).await;
        if then_fails {
            mode(0o000).unwrap();
        }
    };
    tokio::join!(lost, depart(link, thread));
    if then_fails {
        settle("the next try fails for good", async || {
            move_failed(dir, "news-bot").map(|_| ())
        })
        .await;
        mode(0o600).unwrap();
    }
    address
}

pub(super) fn point_at(dir: &Path, address: &str) {
    store(dir, "a")
        .execute("UPDATE host_link SET address = ?1", [address])
        .unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_routine_added_after_a_lost_answer_and_a_failed_try_stays_on_the_source() {
    let dir = tempdir::Dir::new();
    let (link, _, address) = answer_lost_once(dir.path(), true).await;
    let added = every_hour("Added", "Check the feeds.");
    let a = &link.a.1;
    a.agent_routine_add("news-bot", added).await.unwrap();

    let Hosts {
        a: (stopped, _), b, ..
    } = link;
    stopped.stop().await;
    point_at(dir.path(), &address);
    let home = dir.path().join("a");
    let (_a, a) = start_service(&home).await;
    left(&a).await;
    assert_eq!(titles(&b.1).await, ["Sent"]);
    let kept = t3_tasks(&home).await;
    let kept: Vec<_> = kept.iter().map(|task| &task["title"]).collect();
    assert_eq!(kept, ["Added"]);
}

pub(super) async fn destination_at(
    dir: &Path,
    answer: bool,
) -> tokio::sync::mpsc::UnboundedReceiver<()> {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    store(dir, "a")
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

pub(super) async fn tried(tries: &mut tokio::sync::mpsc::UnboundedReceiver<()>) {
    tokio::time::timeout(Duration::from_secs(60), tries.recv())
        .await
        .expect("the restart tries the carry again");
}

async fn removable_again(a: &remote::Host) {
    settle("the agent is removable again", async || {
        a.agent_remove("news-bot").await.ok()
    })
    .await;
    assert!(a.agents().await.unwrap().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_failed_carry_whose_one_try_was_cut_short_is_still_tried_once() {
    let dir = tempdir::Dir::new();
    let b = refused_then_stopped(dir.path()).await;
    let (service, a) = start_service(&dir.path().join("a")).await;
    settle("the retried carry fails again", async || {
        a.agent_update(
            "news-bot",
            None,
            Some("lucide:newspaper".to_owned()),
            None,
            None,
            None,
        )
        .await
        .ok()
    })
    .await;
    assert!(b.1.agents().await.unwrap().is_empty());
    settle(
        "the destination knows that the thread is free",
        async || {
            let kept = std::fs::read(dir.path().join("a/device-threads.json")).ok()?;
            let kept: serde_json::Value = serde_json::from_slice(&kept).ok()?;
            (kept["told"].as_object()?.len() == 1).then_some(())
        },
    )
    .await;
    service.stop().await;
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
async fn a_carry_that_could_not_reach_the_destination_is_retried_until_it_arrives() {
    let dir = tempdir::Dir::new();
    let (link, thread) = departing_bot(dir.path()).await;
    let unreachable = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let store = store(dir.path(), "a");
    let address: String = store
        .query_row("SELECT address FROM host_link", [], |row| row.get(0))
        .unwrap();
    store
        .execute(
            "UPDATE host_link SET address = ?1",
            [format!("ws://{}", unreachable.local_addr().unwrap())],
        )
        .unwrap();
    let id = depart_by_t3(dir.path(), &link, &thread).await;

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

async fn second_host(dir: &Path, link: &Hosts) -> (Service, remote::Host) {
    let (service, second) = start_service(&dir.join("second")).await;
    remote_on_free(&second).await;
    let code = invite(&link.b.1, ClientKind::Host, Access::Auto).await;
    second
        .host_add(&link.url_b, &code, Some(Access::Auto))
        .await
        .unwrap();
    (service, second)
}

async fn refuse_alike(dir: &Path, link: &Hosts, id: &str) {
    let alike = linked_as(&dir.join("second")).await;
    assert_refused(
        alike.adopt_agent(id, news_carry()).await,
        "did not arrive through",
    );
    assert!(link.b.1.agents().await.unwrap().is_empty());
}

pub(super) async fn without_sets(host: &remote::Host) {
    let servers = Blocks {
        mcp_servers: alpha_and_beta().into(),
        ..Default::default()
    };
    gives_all(host, servers).await;
}

async fn only_skills(host: &remote::Host) {
    let text = "---\nname: draw\ndescription: Draws.\n---\n".to_owned();
    let files = [("SKILL.md".to_owned(), text)];
    let skills = Blocks {
        skills: [("draw".to_owned(), files.into())].into(),
        ..Default::default()
    };
    gives_all(host, skills).await;
}

pub(super) async fn gives_all(host: &remote::Host, blocks: Blocks) {
    let follows = Follows {
        workspace: "w1".to_owned(),
        name: "w1".to_owned(),
    };
    host.apply(follows, blocks, None, Vec::new(), Vec::new())
        .await
        .unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_thread_stays_when_its_agent_or_its_limits_could_not_go_with_it() {
    let dir = tempdir::Dir::new();
    let (link, bot) = departing_bot(dir.path()).await;
    let a = &link.a.1;
    let environment = link.b.1.environment_id().await.unwrap();
    let stays = async |thread: &remote::Thread, why: &str| {
        let started = thread.handoff_start(&environment, None, None).await;
        assert_refused(started, why);
        assert_eq!(thread.snapshot().await.unwrap().handoff, None);
    };
    let notes = a.agents().await.unwrap()[0].memory.join("notes.md");
    std::fs::write(&notes, "Saw 4 items.\n").unwrap();
    let mode = |mode| {
        let mode = <std::fs::Permissions as std::os::unix::fs::PermissionsExt>::from_mode(mode);
        std::fs::set_permissions(&notes, mode).unwrap();
    };
    mode(0o000);
    stays(&bot, "").await;
    mode(0o600);

    let plain = a.project(&dir.path().join("repo-a")).await.unwrap();
    let plain = plain
        .start(start("Go", worktree(), Permissions::FullAccess))
        .await
        .unwrap();
    wait(&plain, completed(1)).await;
    apply_sets(a, "w1", vec![set_of("everyday", &["alpha"])]).await;
    let name = a.hosts().await.unwrap().hosts[0].name.clone();
    let limits = format!(
        "{name} uses no capability sets, so the limits of this thread would not hold there. Connect {name} under Agent hosts in Liquid's Settings, so that it follows your Workspace, then move the thread again."
    );
    only_skills(&link.b.1).await;
    stays(&plain, &limits).await;
    without_sets(&link.b.1).await;
    stays(&plain, &limits).await;
    apply_sets(&link.b.1, "w1", vec![set_of("everyday", &["alpha"])]).await;
    depart(&link, &plain).await;

    point_at(dir.path(), "ws://127.0.0.1:1");
    stays(&bot, &format!("Meta-Harness on {name} did not answer.")).await;
    store(dir.path(), "a")
        .execute("DELETE FROM host_link", [])
        .unwrap();
    stays(&bot, "This host is not linked to the other one").await;
    assert_eq!(a.agents().await.unwrap().len(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_refused_agent_move_is_told_and_tried_again_without_a_restart() {
    let dir = tempdir::Dir::new();
    let (link, thread) = departing_bot(dir.path()).await;
    let (a, b) = (&link.a.1, &link.b.1);
    let there = store(dir.path(), "b");
    let refusing = |why: &str| {
        let sql = format!(
            "DROP TRIGGER IF EXISTS refuse_agent;
             CREATE TRIGGER refuse_agent BEFORE INSERT ON agent_profile
             BEGIN SELECT RAISE(ABORT, '{why}'); END;"
        );
        there.execute_batch(&sql).unwrap();
    };
    refusing("first");
    let id = depart(&link, &thread).await;
    let left = unfinished(a, thread.id()).await;
    assert!(left.reason.contains("first"), "{left:?}");
    assert_eq!(
        (left.agent.as_deref(), left.arrived_as.as_str()),
        (Some("news-bot"), id.as_str())
    );
    assert_eq!(left.environment, b.environment_id().await.unwrap());

    refusing("second");
    a.finish_move(thread.id()).await.unwrap();
    settle("the new reason is told", async || {
        let left = unfinished(a, thread.id()).await;
        left.reason.contains("second").then_some(())
    })
    .await;
    there.execute_batch("DROP TRIGGER refuse_agent").unwrap();
    a.finish_move(thread.id()).await.unwrap();
    moved_once(a, b, &id).await;
    finished(a).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn limits_that_did_not_arrive_with_a_move_t3_started_are_told_and_brought_later() {
    let dir = tempdir::Dir::new();
    let (repo_a, repo_b, link) = linked_repos(dir.path()).await;
    let (a, b) = (&link.a.1, &link.b.1);
    let sets = || vec![set_of("everyday", &["alpha"]), set_of("hiring", &["beta"])];
    apply_sets(a, "w1", sets()).await;
    without_sets(b).await;
    let project_a = a.project(&repo_a).await.unwrap();
    let project_b = b.project(&repo_b).await.unwrap();
    let thread = hiring_thread(&project_a).await;
    let id = depart_by_t3(dir.path(), &link, &thread).await;
    let left = unfinished(a, thread.id()).await;
    assert_eq!((left.agent, left.arrived_as.as_str()), (None, id.as_str()));
    assert!(left.limited);
    assert!(
        left.reason.contains("uses no capability sets"),
        "{}",
        left.reason
    );

    apply_sets(b, "w1", sets()).await;
    a.finish_move(thread.id()).await.unwrap();
    on_set(&project_b.open(&id).await.unwrap(), hiring(), &["beta"]).await;
    finished(a).await;
}
