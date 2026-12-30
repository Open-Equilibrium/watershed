use super::*;
use futures_util::StreamExt;
use meta_harness_core::{CarriedTools, ChatItem, Handoff, ThreadAgent, UnfinishedMove};
use serde_json::Value;
use tokio::io::AsyncWriteExt;

pub(super) fn departed(snapshot: &Snapshot) -> Option<String> {
    match &snapshot.handoff {
        Some(Handoff::Departed { thread_id, .. }) => Some(thread_id.clone()),
        _ => None,
    }
}

pub(super) async fn gone(thread: &remote::Thread) -> String {
    departed(&wait(thread, |s| departed(s).is_some()).await).unwrap()
}

pub(super) async fn opened(host: &remote::Host, repo: &Path, id: &str) -> remote::Thread {
    let project = host.project(repo).await.unwrap();
    project.open(id).await.unwrap()
}

pub(super) const ARRIVAL: &str = "INSERT ON agent_profile";

pub(super) fn refuse(store: &rusqlite::Connection, change: &str, why: &str) {
    let refused = format!(
        "CREATE TRIGGER \"{change}\" BEFORE {change} BEGIN SELECT RAISE(ABORT, '{why}'); END"
    );
    store.execute_batch(&refused).unwrap();
}

pub(super) fn allow(store: &rusqlite::Connection, change: &str) {
    let allowed = format!("DROP TRIGGER \"{change}\"");
    store.execute_batch(&allowed).unwrap();
}

pub(super) fn count(store: &rusqlite::Connection, rows: &str) -> i64 {
    let sql = format!("SELECT count(*) FROM {rows}");
    store.query_row(&sql, [], |row| row.get(0)).unwrap()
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
    let source = t3_tasks(&dir.path().join("second")).await;
    assert_eq!((source.len(), &source[0]["enabled"]), (1, &json!(false)));
    let there = t3_tasks(&dir.path().join("b")).await;
    assert_eq!((there.len(), &there[0]["enabled"]), (1, &json!(false)));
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
        handoff: "fixture-move".into(),
        set: None,
        waiting: Vec::new(),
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
        stranger.adopt_agent(&id, &profile).await,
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
    assert!(carrier.adopt_agent(&id, &profile).await.is_err());
    assert!(host.agents().await.unwrap().is_empty());

    profile.title = "Morning Desk".into();
    store
        .execute_batch(
            "CREATE TRIGGER refuse_icon BEFORE UPDATE OF icon ON agent_profile
             BEGIN SELECT RAISE(ABORT, 'icon refused'); END;",
        )
        .unwrap();
    assert!(carrier.adopt_agent(&id, &profile).await.is_err());
    assert!(host.agents().await.unwrap().is_empty());
    store.execute_batch("DROP TRIGGER refuse_icon").unwrap();
    profile.permissions = Permissions::FullAccess;
    let mut routine = routine_copy("Morning");
    routine["runtimeMode"] = json!("full-access");
    profile.routines.push(routine);
    wait(&thread, completed(1)).await;
    thread
        .set_permissions(Permissions::Supervised)
        .await
        .unwrap();
    assert!(carrier.adopt_agent(&id, &profile).await.is_err());
    assert!(host.agents().await.unwrap().is_empty());
    assert!(routines_of(&thread).await.is_empty());
    assert_eq!(
        thread.permissions().await.unwrap(),
        Some(Permissions::Supervised)
    );
    thread
        .set_permissions(Permissions::FullAccess)
        .await
        .unwrap();
    carrier.adopt_agent(&id, &profile).await.unwrap();
    let agents = host.agents().await.unwrap();
    assert_eq!(agents.len(), 1);
    assert_eq!(agents[0].permissions, Permissions::Auto);
    assert_eq!(
        host.agent_routines("news-bot").await.unwrap()[0].runtime_mode,
        "auto"
    );
    profile.handoff = "different-move".into();
    assert_refused(
        carrier.adopt_agent(&id, &profile).await,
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
    carrier.adopt_agent(&next, &news_carry()).await.unwrap();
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
    wait(&thread, completed(1)).await;
    thread
        .set_permissions(Permissions::FullAccess)
        .await
        .unwrap();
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
    assert!(carrier.adopt_agent(&id, &profile).await.is_err());
    store
        .execute_batch("DROP TRIGGER refuse_carried; DROP TRIGGER keep_agent;")
        .unwrap();
    carrier.adopt_agent(&id, &profile).await.unwrap();
    let first = arrived_whole(host, &thread).await;
    let routines = host.agent_routines("news-bot").await.unwrap();
    assert_eq!(routines.len(), 2);
    let liquid = host.clone().for_liquid();
    assert!(liquid.agent_routines("news-bot").await.unwrap().is_empty());
    assert!(
        liquid
            .agent_routine_remove("news-bot", &routines[0].id, &routines[0].created_at)
            .await
            .is_err()
    );
    assert_eq!(host.agent_routines("news-bot").await.unwrap().len(), 2);
    host.agent_routine_remove("news-bot", &routines[0].id, &routines[0].created_at)
        .await
        .unwrap();
    assert_eq!(first.permissions, Permissions::Auto);
    assert_eq!(thread.permissions().await.unwrap(), Some(Permissions::Auto));

    cut_off(host, &store).await;
    carrier.adopt_agent(&id, &profile).await.unwrap();
    assert_eq!(arrived_whole(host, &thread).await.id, first.id);
    assert_eq!(routines_of(&thread).await, ["Evening", "Morning"]);
    carrier.adopt_agent(&id, &profile).await.unwrap();
    assert_eq!(host.agents().await.unwrap().len(), 1);
}

pub(super) fn keep_arrivals(store: &rusqlite::Connection) {
    store
        .execute_batch(
            "CREATE TABLE kept_arrival AS SELECT * FROM agent_arrival;
             CREATE TRIGGER keep_arrival BEFORE DELETE ON agent_arrival
             BEGIN INSERT INTO kept_arrival
                   VALUES (OLD.agent, OLD.thread, OLD.memory, OLD.routines); END;",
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
        .execute(
            "UPDATE agent_transfer SET state='unconfirmed' WHERE job=(
        SELECT job FROM agent_transfer WHERE thread=(SELECT thread FROM agent_profile WHERE id=?1)
        ORDER BY rowid DESC LIMIT 1)",
            [&id],
        )
        .unwrap();
    store
        .execute_batch("DELETE FROM agent_profile; DELETE FROM agent_thread;")
        .unwrap();
    assert!(host.agents().await.unwrap().is_empty());
    let sql = "INSERT OR REPLACE INTO agent_arrival SELECT * FROM kept_arrival
               WHERE agent = ?1 ORDER BY rowid";
    assert!(store.execute(sql, [&id]).unwrap() > 0);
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

    let written = async || {
        let tasks = t3_tasks(&dir.path().join("b")).await;
        assert!(
            tasks.iter().all(|task| task["enabled"] == false),
            "{tasks:?}"
        );
        tasks.len()
    };
    let kept = "DELETE ON agent_arrival";
    refuse(&store, ARRIVAL, "lost");
    refuse(&store, kept, "kept");
    assert_refused(carrier.adopt_agent(&id, &profile).await, "lost");
    assert_eq!(written().await, 0);
    allow(&store, ARRIVAL);
    allow(&store, kept);
    carrier.adopt_agent(&id, &profile).await.unwrap();
    assert_eq!(written().await, 3);

    cut_off(host, &store).await;
    let mut unsafe_path = profile.clone();
    unsafe_path.files[0].path = "../instructions.md".into();
    assert!(carrier.adopt_agent(&id, &unsafe_path).await.is_err());
    assert!(routines_of(&thread).await.is_empty());
    carrier.adopt_agent(&id, &profile).await.unwrap();
    assert_eq!(routines_of(&thread).await, ["Evening", "Morning", "Night"]);

    cut_off(host, &store).await;
    wait(&thread, |s| {
        s.turns.iter().any(|turn| {
            turn.prompt
                .starts_with("You are news-bot, a persistent agent.")
                && turn.status == TurnStatus::Completed
        })
    })
    .await;
    let mut edited = profile.clone();
    edited.files = carried("# news-bot\nKeep it brief.").files;
    edited.permissions = Permissions::Supervised;
    edited.routines.remove(1);
    edited.routines[0]["title"] = json!("Dawn");
    carrier.adopt_agent(&id, &edited).await.unwrap();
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
async fn an_adoption_switches_an_edited_copy_off_but_keeps_an_edited_memory() {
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
    carrier.adopt_agent(&id, &profile).await.unwrap();
    let memory = host.agents().await.unwrap()[0].memory.clone();
    let instructions = memory.join("instructions.md");
    const EDITED: &str = "was changed on this host";

    cut_off(host, &store).await;
    let home = dir.path().join("b");
    let mut edited = in_t3(&home, "Morning").await.unwrap();
    edited["enabled"] = json!(true);
    edited["prompt"] = json!("Mine.");
    t3_call(&home, "scheduledTasks.upsert", edited).await;
    carrier.adopt_agent(&id, &profile).await.unwrap();
    assert_eq!(routines_of(&thread).await, ["Evening", "Morning"]);
    let morning = in_t3(&home, "Morning").await.unwrap();
    let state = (&morning["enabled"], &morning["prompt"]);
    assert_eq!(state, (&json!(false), &json!("Check the feeds.")));

    cut_off(host, &store).await;
    let copied = std::fs::read(&instructions).unwrap();
    std::fs::write(&instructions, "# news-bot\nMine.").unwrap();
    for _ in 0..2 {
        assert_refused(carrier.adopt_agent(&id, &profile).await, EDITED);
        let kept = std::fs::read_to_string(&instructions).unwrap();
        assert_eq!(kept, "# news-bot\nMine.");
    }
    std::fs::write(&instructions, copied).unwrap();
    carrier.adopt_agent(&id, &profile).await.unwrap();
    assert_eq!(host.agents().await.unwrap()[0].memory, memory);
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
    assert!(carrier.adopt_agent(&id, &profile).await.is_err());
    let left = overrides(&thread).await;
    assert!(
        left == json!({}) || left == json!({"#none": true}),
        "{left}"
    );
    on_set(&thread, ThreadSet::None, &[]).await;
    store.execute_batch("DROP TRIGGER refuse_agent").unwrap();
    profile.set = on("everyday");
    carrier.adopt_agent(&id, &profile).await.unwrap();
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
    carrier.adopt_agent(&id, &profile).await.unwrap();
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
    carrier.adopt_agent(&id, &profile).await.unwrap();
    settle("the repeated request starts the agent", async || {
        let open = count("SELECT count(*) FROM agent_arrival");
        (open == 0).then_some(())
    })
    .await;
}

fn drop_link_once_the_set_is_recorded(dir: &Path, thread: String, carried: AgentCarry) {
    let link = tokio::runtime::Runtime::new().unwrap();
    let carrier = link.block_on(linked_as(&dir.join("a")));
    let adopting = link.spawn(async move { carrier.adopt_agent(&thread, &carried).await });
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
    assert!(carrier.adopt_agent(thread.id(), &profile).await.is_err());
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
    link.a
        .1
        .agent_routine_add("news-bot", every_hour("Sent", "Read."))
        .await
        .unwrap();
    assert_eq!(titles(&link.a.1).await, ["Sent"]);
    store(dir, "a")
        .execute_batch(
            "CREATE TABLE kept (at INTEGER);
             CREATE TRIGGER keep_agent BEFORE DELETE ON agent_profile
             BEGIN INSERT INTO kept VALUES (1); SELECT RAISE(FAIL, 'kept'); END;",
        )
        .unwrap();
    let id = depart(&link, &thread).await;
    settle("the destination has the agent", async || {
        link.b
            .1
            .agents()
            .await
            .ok()
            .filter(|agents| !agents.is_empty())
    })
    .await;
    assert_eq!(link.a.1.agents().await.unwrap().len(), 1);
    assert_eq!(titles(&link.b.1).await, ["Sent"]);
    let kept: i64 = store(dir, "a")
        .query_row("SELECT count(*) FROM kept", [], |row| row.get(0))
        .unwrap();
    assert_eq!(kept, 0);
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
    assert_refused(a.agent_routine_remove("news-bot", "any", "").await, MOVING);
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
    let kept = t3_tasks(&dir.path().join("a")).await;
    assert_eq!((kept.len(), &kept[0]["enabled"]), (1, &json!(false)));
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
async fn what_changed_after_a_lost_answer_and_a_failed_try_stays_on_the_source() {
    let dir = tempdir::Dir::new();
    let (link, thread) = departing_bot(dir.path()).await;
    let a = &link.a.1;
    let root = a.agents().await.unwrap().remove(0).root;
    let redirected = every_hour("Redirected", "Read.");
    a.agent_routine_add("news-bot", redirected).await.unwrap();
    let address = move_lost_once(dir.path(), &link, &thread, true, true).await;
    let added = every_hour("Added", "Check the feeds.");
    a.agent_routine_add("news-bot", added).await.unwrap();
    let mut redirected = in_t3(&dir.path().join("a"), "Redirected").await.unwrap();
    redirected["threadMode"] = json!("fresh_session");
    t3_call(&dir.path().join("a"), "scheduledTasks.upsert", redirected).await;
    let home = dir.path().join("a");
    for title in ["Redirected", "Added"] {
        let task = in_t3(&home, title).await.unwrap();
        let owned = ["id", "createdAt"].map(|field| task[field].as_str().unwrap());
        store(dir.path(), "a")
            .execute(
                "INSERT OR REPLACE INTO routine (id, created, origin, manager, state)
                 VALUES (?1, ?2, 'made', 'liquid', 'here')",
                owned,
            )
            .unwrap();
    }

    let Hosts {
        a: (stopped, _), b, ..
    } = link;
    stopped.stop().await;
    point_at(dir.path(), &address);
    let (_a, a) = start_service(&home).await;
    left(&a).await;
    let mut arrived = titles(&b.1).await;
    arrived.sort();
    assert_eq!(arrived, ["Redirected", "Sent"]);
    for (host, mode) in [("a", "fresh_session"), ("b", "continue")] {
        let copy = in_t3(&dir.path().join(host), "Redirected").await.unwrap();
        assert_eq!(copy["threadMode"], mode, "{host}");
        for task in t3_tasks(&dir.path().join(host)).await {
            assert_eq!(task["enabled"], false, "{task}");
        }
    }
    let copy = opened(&a.for_liquid(), Path::new(&root), thread.id()).await;
    assert_eq!(routines_of(&copy).await, ["Added"]);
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
        a.agent_update("news-bot", None, Some("lucide:newspaper"), None, None, None)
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
        alike.adopt_agent(id, &news_carry()).await,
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
    host.apply(follows, blocks, None, Choices::default())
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

#[tokio::test(flavor = "multi_thread")]
async fn liquid_carry_of_a_generic_agent_stays_scoped_across_restart() {
    let dir = tempdir::Dir::new();
    let (repo_a, repo_b, link) = linked_repos(dir.path()).await;
    let a = &link.a.1;
    let agent = a.agent_create(news_bot(&repo_a)).await.unwrap();
    let liquid = a.clone().for_liquid();
    let thread = liquid
        .project(&repo_a)
        .await
        .unwrap()
        .open(&agent.thread)
        .await
        .unwrap();
    wait(&thread, completed(1)).await;
    link.b.1.project(&repo_b).await.unwrap();
    for id in ["owned", "reused"] {
        liquid
            .agent_routine_add(
                "news-bot",
                NewRoutine {
                    id: Some(id.into()),
                    ..every_hour(id, "Read.")
                },
            )
            .await
            .unwrap();
    }
    a.agent_routine_add("news-bot", every_hour("foreign", "Read."))
        .await
        .unwrap();
    let home = dir.path().join("a");
    let original = t3_tasks(&home)
        .await
        .into_iter()
        .find(|t| t["id"] == "reused")
        .unwrap();
    t3_call(&home, "scheduledTasks.delete", json!({"id":"reused"})).await;
    t3_call(&home, "scheduledTasks.upsert", original.clone()).await;
    let external = t3_tasks(&home)
        .await
        .into_iter()
        .find(|t| t["id"] == "reused")
        .unwrap();
    assert_ne!(external["createdAt"], original["createdAt"]);
    let there = store(dir.path(), "b");
    there.execute_batch("CREATE TRIGGER refuse_agent BEFORE INSERT ON agent_profile BEGIN SELECT RAISE(ABORT, 'refused'); END;").unwrap();
    depart(&link, &thread).await;
    assert!(unfinished(a, thread.id()).await.reason.contains("refused"));
    link.a.0.stop().await;
    there.execute_batch("DROP TRIGGER refuse_agent").unwrap();
    let (_service, source) = start_service(&home).await;
    left(&source).await;
    assert_eq!(titles(&link.b.1).await, ["owned"]);
    assert!(titles(&link.b.1.clone().for_liquid()).await.is_empty());
    let left = t3_tasks(&home).await;
    let on = |task: &&serde_json::Value| task["enabled"] == true;
    let on: Vec<_> = left.iter().filter(on).map(|task| &task["title"]).collect();
    assert_eq!((left.len(), on.len()), (3, 2), "{on:?}");
    assert!(left.iter().any(|task| task["title"] == "foreign"));
    assert!(
        left.iter()
            .any(|task| task["id"] == "reused" && task["createdAt"] == external["createdAt"])
    );
}

async fn made_in_t3(home: &Path, title: &str) -> serde_json::Value {
    let mut task = t3_tasks(home).await.remove(0);
    task["title"] = json!(title);
    task.as_object_mut().unwrap().remove("id");
    t3_call(home, "scheduledTasks.upsert", task).await;
    in_t3(home, title).await.unwrap()
}

pub(super) async fn in_t3(home: &Path, title: &str) -> Option<serde_json::Value> {
    let mut tasks = t3_tasks(home).await.into_iter();
    tasks.find(|task| task["title"] == title)
}

#[tokio::test(flavor = "multi_thread")]
async fn a_task_from_t3_stays_on_its_host_when_its_agent_moves() {
    let dir = tempdir::Dir::new();
    let (link, thread) = departing_bot(dir.path()).await;
    let (a, b) = (&link.a.1, &link.b.1);
    a.agent_routine_add("news-bot", every_hour("Made here", "Read."))
        .await
        .unwrap();
    let home = dir.path().join("a");
    let direct = made_in_t3(&home, "Direct").await;
    let id = depart(&link, &thread).await;
    moved_once(a, b, &id).await;
    assert_eq!(titles(b).await, ["Made here"]);
    let kept = in_t3(&home, "Direct").await.unwrap();
    for key in ["id", "createdAt", "threadId", "enabled", "prompt"] {
        assert_eq!(kept[key], direct[key], "{key}");
    }
    assert_eq!(in_t3(&home, "Made here").await.unwrap()["enabled"], false);
    assert!(in_t3(&dir.path().join("b"), "Direct").await.is_none());
    assert!(b.agent_changes("news-bot").await.unwrap().is_empty());
}

async fn retry_keeps_a_task_from_t3(managed: bool) {
    let dir = tempdir::Dir::new();
    let (repo_a, repo_b, link) = linked_repos(dir.path()).await;
    let a = if managed {
        link.a.1.clone().for_liquid()
    } else {
        link.a.1.clone()
    };
    let agent = a.agent_create(news_bot(&repo_a)).await.unwrap();
    let project = a.project(&repo_a).await.unwrap();
    let thread = project.open(&agent.thread).await.unwrap();
    wait(&thread, completed(1)).await;
    link.b.1.project(&repo_b).await.unwrap();
    a.agent_routine_add(
        "news-bot",
        NewRoutine {
            id: Some("made".into()),
            ..every_hour("Made here", "Read.")
        },
    )
    .await
    .unwrap();
    let home = dir.path().join("a");
    let direct = made_in_t3(&home, "Direct").await;
    let there = store(dir.path(), "b");
    there.execute_batch("CREATE TRIGGER refuse_agent BEFORE INSERT ON agent_profile BEGIN SELECT RAISE(ABORT, 'refused'); END;").unwrap();
    depart(&link, &thread).await;
    let reason = unfinished(&a, thread.id()).await.reason;
    assert!(reason.contains("refused"), "{reason}");
    let waiting = in_t3(&home, "Direct").await.unwrap();
    assert_eq!(waiting["createdAt"], direct["createdAt"]);
    link.a.0.stop().await;
    there.execute_batch("DROP TRIGGER refuse_agent").unwrap();
    let (_service, source) = start_service(&home).await;
    left(&source).await;
    assert_eq!(titles(&link.b.1).await, ["Made here"]);
    let kept = in_t3(&home, "Direct").await.unwrap();
    for key in ["id", "createdAt", "threadId", "enabled", "prompt"] {
        assert_eq!(kept[key], direct[key], "{key}");
    }
    assert_eq!(in_t3(&home, "Made here").await.unwrap()["enabled"], false);
    assert!(in_t3(&dir.path().join("b"), "Direct").await.is_none());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_task_from_t3_stays_when_the_move_of_its_agent_is_tried_again() {
    retry_keeps_a_task_from_t3(false).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_task_from_t3_stays_when_the_move_of_its_liquid_agent_is_tried_again() {
    retry_keeps_a_task_from_t3(true).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_threads_of_an_agent_name_it_even_after_it_moved_until_they_are_deleted() {
    let dir = tempdir::Dir::new();
    let (link, thread) = departing_bot(dir.path()).await;
    let a = &link.a.1;
    let repo = dir.path().join("repo-a");
    let project = a.project(&repo).await.unwrap();
    let plain = start("Go", Workspace::Checkout, Permissions::FullAccess);
    let plain = project.start(plain).await.unwrap();
    wait(&plain, completed(1)).await;
    let agent = a.agents().await.unwrap().remove(0);
    let marked = async |host: &remote::Host, id: &str| {
        let threads = host.threads().await.unwrap().into_iter();
        let mut threads = threads.filter(|listed| listed.thread.id == id);
        threads.next().map(|listed| listed.thread.agent)
    };
    let named = |current| {
        let (id, title) = (agent.id.clone(), agent.title.clone());
        Some(Some(ThreadAgent { id, title, current }))
    };
    assert_eq!(marked(a, thread.id()).await, named(true));
    assert_eq!(marked(a, plain.id()).await, Some(None));
    depart(&link, &thread).await;
    left(a).await;
    link.b.0.stop().await;
    link.a.0.stop().await;
    let (_service, source) = start_service(&dir.path().join("a")).await;
    assert_eq!(marked(&source, thread.id()).await, named(false));
    assert_eq!(marked(&source, plain.id()).await, Some(None));
    let project = source.project(&repo).await.unwrap();
    deleted::delete(&project, thread.id()).await;
    settle("the deleted thread is forgotten", async || {
        let kept: i64 = store(dir.path(), "a")
            .query_row("SELECT count(*) FROM left_thread", [], |row| row.get(0))
            .unwrap();
        (kept == 0).then_some(())
    })
    .await;
    assert_eq!(marked(&source, thread.id()).await, None);
}

pub(super) async fn reviewed_bot(
    dir: &Path,
    by_liquid: bool,
    routines: bool,
) -> (Hosts, remote::Thread) {
    let (repo_a, repo_b, link) = linked_repos(dir).await;
    let of = |liquid| match liquid {
        true => link.a.1.clone().for_liquid(),
        false => link.a.1.clone(),
    };
    let owner = of(by_liquid);
    let agent = owner.agent_create(news_bot(&repo_a)).await.unwrap();
    let project = owner.project(&repo_a).await.unwrap();
    let thread = project.open(&agent.thread).await.unwrap();
    wait(&thread, completed(1)).await;
    link.b.1.project(&repo_b).await.unwrap();
    for (id, title, prompt) in [
        ("feeds", "Feeds", "Read."),
        ("instructor", "Instructor", "instruct"),
        ("runner", "Runner", "rewrite-and-add-task"),
    ] {
        let routine = NewRoutine {
            id: Some(id.into()),
            ..every_hour(title, prompt)
        };
        let maker = of(routines);
        maker.agent_routine_add("news-bot", routine).await.unwrap();
    }
    (link, thread)
}

pub(super) async fn held(host: &remote::Host, name: &str, count: usize) -> Vec<AgentChange> {
    settle("the changes wait", async || {
        let changes = host.agent_changes(name).await.ok()?.into_iter();
        let held: Vec<_> = changes.filter(|change| change.held).collect();
        (held.len() == count).then_some(held)
    })
    .await
}

fn kinds(changes: &[AgentChange]) -> Vec<AgentChangeKind> {
    changes.iter().map(|change| change.kind).collect()
}

async fn waiting_reviews_follow_the_agent(by_liquid: bool, routines: bool) {
    use AgentChangeKind::{Instructions, RoutineChanged};
    let dir = tempdir::Dir::new();
    let (link, thread) = reviewed_bot(dir.path(), by_liquid, routines).await;
    let (a, b) = (&link.a.1, &link.b.1);
    for (run, routine) in ["instructor", "runner"].into_iter().enumerate() {
        run_live(&thread, routine).await.unwrap();
        wait(&thread, completed(run + 2)).await;
        held(a, "news-bot", [1, 3][run]).await;
    }
    let before = a.agent_changes("news-bot").await.unwrap();
    let goes = |change: &&AgentChange| {
        change.kind == Instructions || routines && change.kind == RoutineChanged
    };
    let moving: Vec<_> = before.iter().filter(goes).cloned().collect();
    let expected: &[_] = match routines {
        true => &[Instructions, RoutineChanged],
        false => &[Instructions],
    };
    assert_eq!(kinds(&moving), expected);
    let agent = a.agents().await.unwrap().remove(0);
    let there = store(dir.path(), "b");
    there.execute_batch("CREATE TRIGGER refuse_agent BEFORE INSERT ON agent_profile BEGIN SELECT RAISE(ABORT, 'refused'); END;").unwrap();
    let id = depart(&link, &thread).await;
    let reason = unfinished(a, thread.id()).await.reason;
    assert!(reason.contains("refused"), "{reason}");
    assert_eq!(a.agent_changes("news-bot").await.unwrap(), before);
    link.a.0.stop().await;
    there.execute_batch("DROP TRIGGER refuse_agent").unwrap();
    let home = dir.path().join("a");
    let (service, source) = start_service(&home).await;
    left(&source).await;

    let arrived = b.agent_changes("news-bot").await.unwrap();
    assert_eq!(kinds(&arrived), expected);
    for (arrived, before) in arrived.iter().zip(&moving) {
        assert!(arrived.held && !arrived.undone);
        assert_eq!((arrived.thread.as_str(), arrived.turn), (id.as_str(), None));
        assert_eq!(arrived.created_ms, before.created_ms);
    }
    let payload: String = there
        .query_row(
            "SELECT group_concat(COALESCE(before, '') || COALESCE(after, '')) || (SELECT
             group_concat(COALESCE(payload, '')) FROM agent_transfer) FROM agent_change",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert!(!payload.contains("Direct") && !payload.contains("Check."));
    assert_eq!(payload.contains("Read everything."), routines);
    let there_b = dir.path().join("b");
    assert_eq!(in_t3(&there_b, "Feeds").await.unwrap()["prompt"], "Read.");
    for change in &arrived {
        b.agent_apply("news-bot", change.id).await.unwrap();
    }
    let applied = if routines {
        "Read everything."
    } else {
        "Read."
    };
    assert_eq!(in_t3(&there_b, "Feeds").await.unwrap()["prompt"], applied);
    let written = b.agent_instructions("news-bot").await.unwrap();
    assert_eq!(Some(written), moving[0].after);

    let liquid = source.clone().for_liquid();
    let notice = liquid.agent_changes(&agent.id).await.unwrap();
    assert_eq!(notice.len(), if routines { 1 } else { 2 });
    for notice in &notice {
        own_routines::assert_neutral(notice, true);
        assert_eq!(notice.thread, thread.id());
    }
    let refused = source.agent_apply(&agent.id, notice[0].id).await;
    assert!(refused.is_err());
    liquid.agent_undo(&agent.id, notice[0].id).await.unwrap();
    service.stop().await;
    let (_service, source) = start_service(&home).await;
    let liquid = source.clone().for_liquid();
    let closed = liquid.agent_changes(&agent.id).await.unwrap().remove(0);
    assert!(closed.undone);
    assert_eq!(
        closed.outcome,
        Some(meta_harness_core::AgentChangeOutcome::Dismissed)
    );
    assert!(source.agents().await.unwrap().is_empty());
    for home in [&home, &there_b] {
        assert!(in_t3(home, "Direct").await.is_none());
    }
    let project = source.project(Path::new(&agent.root)).await.unwrap();
    deleted::delete(&project, thread.id()).await;
    settle("the notice ends with its thread", async || {
        let kept: i64 = store(dir.path(), "a")
            .query_row("SELECT count(*) FROM agent_change", [], |row| row.get(0))
            .unwrap();
        (kept == 0).then_some(())
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn waiting_reviews_follow_an_agent_made_outside_liquid() {
    waiting_reviews_follow_the_agent(false, true).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn reviews_of_routines_outside_liquid_stay_when_their_agent_moves() {
    waiting_reviews_follow_the_agent(false, false).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn waiting_reviews_follow_an_agent_managed_by_liquid() {
    waiting_reviews_follow_the_agent(true, true).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_move_waits_until_the_last_scheduled_run_is_taken_back() {
    for managed in [false, true] {
        let dir = tempdir::Dir::new();
        let (link, thread) = reviewed_bot(dir.path(), managed, true).await;
        let here = store(dir.path(), "a");
        here.execute_batch("CREATE TRIGGER refuse_change BEFORE INSERT ON agent_change BEGIN SELECT RAISE(ABORT, 'refused'); END;").unwrap();
        run_live(&thread, "runner").await.unwrap();
        wait(&thread, completed(2)).await;
        let id = depart(&link, &thread).await;
        settle("the move waits", async || {
            let moves = link.a.1.unfinished_moves().await.unwrap().into_iter();
            let mut reasons = moves.map(|left| left.reason);
            reasons.find(|reason| reason.contains("still being checked"))
        })
        .await;
        assert!(link.b.1.agents().await.unwrap().is_empty());
        here.execute_batch("DROP TRIGGER refuse_change").unwrap();
        left(&link.a.1).await;
        let b = &link.b.1;
        let changes = b.agent_changes("news-bot").await.unwrap();
        assert_eq!(kinds(&changes), [AgentChangeKind::RoutineChanged]);
        assert!(changes[0].held);
        assert_eq!(changes[0].thread, id);
        let there = dir.path().join("b");
        assert_eq!(in_t3(&there, "Feeds").await.unwrap()["prompt"], "Read.");
        for home in [dir.path().join("a"), there] {
            assert!(in_t3(&home, "Direct").await.is_none());
        }
    }
}

pub(super) fn hold(
    dir: &Path,
    kind: AgentChangeKind,
    before: Option<&Value>,
    after: Option<&Value>,
) -> i64 {
    let here = store(dir, "a");
    here.execute(
        "INSERT INTO agent_change (agent, thread, turn, kind, before, after, created_ms, held)
         SELECT id, thread, 1, ?1, ?2, ?3, 7, 1 FROM agent_profile WHERE name = 'news-bot'",
        rusqlite::params![
            json!(kind).to_string(),
            before.map(Value::to_string),
            after.map(Value::to_string)
        ],
    )
    .unwrap();
    here.last_insert_rowid()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_waiting_review_applies_after_a_move_only_if_it_applied_before() {
    use AgentChangeKind::{RoutineAdded, RoutineRemoved};
    for by_liquid in [false, true] {
        let dir = tempdir::Dir::new();
        let (link, thread) = reviewed_bot(dir.path(), by_liquid, true).await;
        let liquid = link.a.1.clone().for_liquid();
        let (here, there) = (dir.path().join("a"), dir.path().join("b"));
        for title in ["Same", "Gate", "Gone", "Reused", "Proposed"] {
            agents::owned_routine(&liquid, title, "Read.").await;
        }
        let same = in_t3(&here, "Same").await.unwrap();
        hold(dir.path(), RoutineRemoved, Some(&same), None);
        let mut gate = in_t3(&here, "Gate").await.unwrap();
        gate["gateScript"] = json!("exit 1");
        hold(dir.path(), RoutineRemoved, Some(&gate), None);
        for title in ["Gone", "Reused", "Proposed"] {
            let task = in_t3(&here, title).await.unwrap();
            liquid
                .agent_routine_remove("news-bot", title, task["createdAt"].as_str().unwrap())
                .await
                .unwrap();
            if title == "Gone" {
                hold(dir.path(), RoutineRemoved, Some(&task), None);
                agents::owned_routine(&liquid, title, "Read.").await;
            } else {
                hold(dir.path(), RoutineAdded, None, Some(&task));
            }
            if title == "Reused" {
                t3_call(&here, "scheduledTasks.upsert", task).await;
            }
        }
        depart(&link, &thread).await;
        left(&link.a.1).await;

        let b = &link.b.1;
        let arrived = b.agent_changes("news-bot").await.unwrap();
        assert_eq!(
            kinds(&arrived),
            [
                RoutineRemoved,
                RoutineRemoved,
                RoutineRemoved,
                RoutineAdded,
                RoutineAdded
            ]
        );
        for title in ["Reused", "Proposed"] {
            assert!(in_t3(&there, title).await.is_none(), "{title} waits");
        }
        for (change, title, applies) in [
            (&arrived[0], "Same", true),
            (&arrived[1], "Gate", false),
            (&arrived[2], "Gone", false),
            (&arrived[3], "Reused", false),
            (&arrived[4], "Proposed", true),
        ] {
            assert!(change.held && !change.undone);
            assert_eq!(change.routine.as_ref().unwrap().title, title);
            let before = in_t3(&there, title).await;
            let applied = b.agent_apply("news-bot", change.id).await;
            assert_eq!(applied.is_ok(), applies, "{title}: {applied:?}");
            let now = in_t3(&there, title).await;
            if applies {
                assert_eq!(now.is_some(), change.kind == RoutineAdded, "{title}");
            } else {
                assert_eq!(now, before, "{title}");
                b.agent_undo("news-bot", change.id).await.unwrap();
                assert_eq!(in_t3(&there, title).await, before, "{title}");
            }
        }
        assert_eq!(in_t3(&here, "Reused").await.unwrap()["prompt"], "Read.");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_proposed_routine_still_applies_when_its_agent_goes_on_after_the_move() {
    let dir = tempdir::Dir::new();
    let (link, thread) = reviewed_bot(dir.path(), true, true).await;
    let liquid = link.a.1.clone().for_liquid();
    agents::owned_routine(&liquid, "Proposed", "Read.").await;
    let source = dir.path().join("a");
    let mut task = in_t3(&source, "Proposed").await.unwrap();
    task["threadMode"] = json!("fresh_session");
    let mut feeds = in_t3(&source, "Feeds").await.unwrap();
    feeds["threadMode"] = json!("fresh_session");
    t3_call(&source, "scheduledTasks.upsert", feeds).await;
    let made = task["createdAt"].as_str().unwrap();
    let removed = liquid
        .agent_routine_remove("news-bot", "Proposed", made)
        .await;
    removed.unwrap();
    hold(dir.path(), AgentChangeKind::RoutineAdded, None, Some(&task));
    depart(&link, &thread).await;
    left(&link.a.1).await;
    let b = &link.b.1;
    let agent = b.agents().await.unwrap().remove(0);
    let project = b.project(Path::new(&agent.root)).await.unwrap();
    let arrived = project.open(&agent.thread).await.unwrap();
    wait(&arrived, completed(1)).await;
    let there = dir.path().join("b");
    let feeds = in_t3(&there, "Feeds").await.unwrap();
    assert_eq!(feeds["threadMode"], "fresh_session");
    deleted::delete(&project, &agent.thread).await;
    let next = deleted::replaced(b, &agent).await;
    let change = b.agent_changes("news-bot").await.unwrap().remove(0);
    b.agent_apply("news-bot", change.id).await.unwrap();
    for title in ["Feeds", "Proposed"] {
        let made = in_t3(&there, title).await.unwrap();
        assert_eq!(made["threadId"], next.thread);
        assert_eq!(made["threadMode"], "fresh_session", "{title}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn notices_of_tasks_outside_liquid_stay_until_their_thread_is_deleted() {
    for by_liquid in [false, true] {
        let dir = tempdir::Dir::new();
        let (link, thread) = reviewed_bot(dir.path(), by_liquid, true).await;
        let a = &link.a.1;
        tell(&thread, "rewrite-and-add-task").await;
        wait(&thread, completed(2)).await;
        let told = own_routines::notices(&a.clone().for_liquid(), 1).await;
        own_routines::assert_neutral(&told[0], false);
        run_live(&thread, "runner").await.unwrap();
        wait(&thread, completed(3)).await;
        let told = own_routines::notices(&a.clone().for_liquid(), 2).await;
        let liquid = a.clone().for_liquid();
        liquid.agent_undo("news-bot", told[1].id).await.unwrap();
        let told = liquid.agent_changes("news-bot").await.unwrap().into_iter();
        let told: Vec<_> = told.filter(|change| change.outside_liquid).collect();
        assert_eq!((told[0].undone, told[1].undone), (false, true));
        let agent = a.agents().await.unwrap().remove(0);
        let home = dir.path().join("a");
        let direct = in_t3(&home, "Direct").await;
        assert!(direct.is_some());
        depart(&link, &thread).await;
        left(a).await;
        link.a.0.stop().await;
        let (_service, source) = start_service(&home).await;
        let liquid = source.clone().for_liquid();
        assert_eq!(liquid.agent_changes(&agent.id).await.unwrap(), told);
        for host in [&source, &liquid] {
            for change in &told {
                let refused = host.agent_undo(&agent.id, change.id).await;
                assert!(refused.is_err(), "nothing is taken back or dismissed twice");
            }
        }
        assert_eq!(liquid.agent_changes(&agent.id).await.unwrap(), told);
        assert_eq!(in_t3(&home, "Direct").await, direct);
        let project = source.project(Path::new(&agent.root)).await.unwrap();
        deleted::delete(&project, thread.id()).await;
        settle("the notices end with their thread", async || {
            let changes = liquid.agent_changes(&agent.id).await;
            changes.is_err().then_some(())
        })
        .await;
    }
}

pub(super) fn refuse_changes(here: &rusqlite::Connection) {
    here.execute_batch(
        "CREATE TRIGGER refuse_change BEFORE INSERT ON agent_change
         BEGIN SELECT RAISE(ABORT, 'refused'); END;",
    )
    .unwrap();
}

const ORIGINAL: &str = "# news-bot\n\nKeep the news page current.\n";

async fn unreviewed_departure(
    by_liquid: bool,
    checked: bool,
) -> (tempdir::Dir, Hosts, remote::Thread) {
    let dir = tempdir::Dir::new();
    let (link, thread) = reviewed_bot(dir.path(), by_liquid, true).await;
    let here = store(dir.path(), "a");
    refuse_changes(&here);
    for (run, routine) in ["instructor", "runner"].into_iter().enumerate() {
        run_live(&thread, routine).await.unwrap();
        wait(&thread, completed(run + 2)).await;
    }
    if checked {
        settle("both runs were checked", async || {
            let sql = "SELECT changes FROM agent_unreverted";
            let kept: String = here.query_row(sql, [], |row| row.get(0)).ok()?;
            kept.contains("Direct").then_some(())
        })
        .await;
    }
    depart(&link, &thread).await;
    settle("the move waits", async || {
        let moves = link.a.1.unfinished_moves().await.unwrap().into_iter();
        let mut reasons = moves.map(|left| left.reason);
        reasons.find(|reason| reason.contains("still being checked"))
    })
    .await;
    (dir, link, thread)
}

#[tokio::test(flavor = "multi_thread")]
async fn a_move_goes_on_when_its_thread_is_deleted_before_the_last_run_is_taken_back() {
    use AgentChangeKind::{Instructions, RoutineChanged};
    for by_liquid in [false, true] {
        let (dir, link, thread) = unreviewed_departure(by_liquid, false).await;
        let a = &link.a.1;
        let repo = dir.path().join("repo-a");
        deleted::delete(&a.project(&repo).await.unwrap(), thread.id()).await;
        tokio::time::sleep(Duration::from_secs(1)).await;
        assert!(link.b.1.agents().await.unwrap().is_empty());
        let here = store(dir.path(), "a");
        here.execute_batch("DROP TRIGGER refuse_change").unwrap();
        left(a).await;
        let b = &link.b.1;
        let changes = b.agent_changes("news-bot").await.unwrap();
        let held: Vec<_> = changes.into_iter().filter(|change| change.held).collect();
        assert_eq!(kinds(&held), [Instructions, RoutineChanged]);
        assert_eq!(b.agent_instructions("news-bot").await.unwrap(), ORIGINAL);
        let there = dir.path().join("b");
        let feeds = in_t3(&there, "Feeds").await.unwrap();
        assert_eq!(
            (&feeds["prompt"], &feeds["enabled"]),
            (&json!("Read."), &json!(false))
        );
        for home in [&dir.path().join("a"), &there] {
            assert!(in_t3(home, "Direct").await.is_none());
        }
        let kept: i64 = here
            .query_row("SELECT count(*) FROM agent_change", [], |row| row.get(0))
            .unwrap();
        assert_eq!(kept, 0, "nothing is kept for a deleted thread");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_restart_takes_back_the_last_run_of_a_deleted_thread() {
    use AgentChangeKind::Instructions;
    for by_liquid in [false, true] {
        let (dir, link, thread) = unreviewed_departure(by_liquid, true).await;
        let a = &link.a.1;
        let repo = dir.path().join("repo-a");
        let agent = a.agents().await.unwrap().remove(0);
        deleted::delete(&a.project(&repo).await.unwrap(), thread.id()).await;
        link.a.0.stop().await;
        let here = store(dir.path(), "a");
        here.execute_batch("DROP TRIGGER refuse_change").unwrap();
        let home = dir.path().join("a");
        let (_service, source) = start_service(&home).await;
        let next = deleted::replaced(&source, &agent).await;
        assert_eq!(
            source.agent_instructions("news-bot").await.unwrap(),
            ORIGINAL
        );
        let held = held(&source, "news-bot", 3).await;
        assert_eq!(held[0].kind, Instructions);
        assert!(held.iter().all(|change| change.thread == agent.thread));
        let feeds = in_t3(&home, "Feeds").await.unwrap();
        assert_eq!(
            (&feeds["prompt"], &feeds["threadId"]),
            (&json!("Read."), &json!(next.thread))
        );
        assert!(in_t3(&home, "Direct").await.is_none());
        let project = source.project(&repo).await.unwrap();
        let opened = project.open(&next.thread).await.unwrap();
        let seen = wait(&opened, completed(1)).await;
        assert!(
            !json!(seen.transcript)
                .to_string()
                .contains("Read the feeds")
        );
    }
}

mod pausing;
mod transfer;
