use super::handoff::{
    answer_lost_once, carried, cut_off, depart, depart_by_t3, departing_bot, keep_arrivals, left,
    linked_as, move_lost_once, moved_once, point_at, refused_then_stopped, routine_copy, store,
    titles,
};
use super::*;
use tokio::io::copy_bidirectional;

async fn replaced(host: &remote::Host, before: &Agent) -> Agent {
    settle("the agent goes on in a new thread", async || {
        let agents = host.agents().await.ok()?;
        let agent = agents.into_iter().find(|agent| agent.id == before.id)?;
        (agent.thread != before.thread && agent.previous.is_none()).then_some(agent)
    })
    .await
}

fn only_the_thread_differs(before: &Agent, after: &Agent) {
    let kept = Agent {
        thread: after.thread.clone(),
        generation: before.generation + 1,
        threads: [std::slice::from_ref(&after.thread), &before.threads].concat(),
        next_run_ms: after.next_run_ms,
        ..before.clone()
    };
    assert_eq!(*after, kept);
}

async fn summary(project: &remote::Project, id: &str) -> ThreadSummary {
    let threads = project.threads().await.unwrap();
    threads.into_iter().find(|thread| thread.id == id).unwrap()
}

async fn delete(project: &remote::Project, id: &str) {
    let thread = summary(project, id).await;
    project.delete(&thread, false).await.unwrap();
}

async fn delete_in_t3(home: &Path, repo: &Path, id: &str) {
    let host = support::host(&home.join("t3")).await;
    let project = host.project(repo).await.unwrap();
    let threads = project.threads().await.unwrap();
    let thread = threads.iter().find(|thread| thread.id == id).unwrap();
    project.delete(thread, false).await.unwrap();
    settle("T3 deletes the thread's routines", async || {
        let bound = |task: &serde_json::Value| task["threadId"] == id;
        (!t3_tasks(home).await.iter().any(bound)).then_some(())
    })
    .await;
    host.shutdown().await;
}

fn remove_project_in_t3(home: &Path, repo: &Path) {
    let removed = Command::new(t3())
        .args(["project", "remove", "--force", &repo.to_string_lossy()])
        .env("T3CODE_HOME", home.join("t3"))
        .env("T3CODE_TELEMETRY_ENABLED", "false")
        .output()
        .unwrap();
    assert!(removed.status.success(), "{removed:?}");
}

async fn in_a_project(host: &remote::Host, home: &Path) -> Agent {
    settle("the agent has a thread in a project", async || {
        let agent = host.agents().await.unwrap().remove(0);
        let there = t3_call(home, "orchestration.subscribeShell", json!({})).await;
        let there = &there["snapshot"];
        let threads = there["threads"].as_array()?;
        let projects = there["projects"].as_array()?;
        let settled = agent.previous.is_none()
            && threads.len() == 1
            && threads[0]["id"] == agent.thread.as_str()
            && projects.len() == 1
            && threads[0]["projectId"] == projects[0]["id"];
        settled.then_some(agent)
    })
    .await
}

async fn states(host: &remote::Host) -> Vec<(String, bool)> {
    let routines = host.agent_routines("news-bot").await.unwrap();
    let mut states: Vec<_> = routines
        .into_iter()
        .map(|routine| (routine.title, routine.enabled))
        .collect();
    states.sort();
    states
}

async fn are(host: &remote::Host, wanted: &[(&str, bool)]) {
    let states = states(host).await;
    let states: Vec<_> = states.iter().map(|(t, on)| (t.as_str(), *on)).collect();
    assert_eq!(states, wanted);
}

async fn changed(host: &remote::Host) -> Vec<(AgentChangeKind, String, bool)> {
    let changes = host.agent_changes("news-bot").await.unwrap();
    assert!(changes.iter().all(|change| !change.held));
    let mut changed: Vec<_> = changes
        .into_iter()
        .filter_map(|change| {
            let routine = change.routine?;
            Some((change.kind, routine.title, routine.enabled))
        })
        .collect();
    changed.sort_by(|left, right| left.1.cmp(&right.1));
    changed
}

async fn add(host: &remote::Host, title: &str) -> String {
    let routine = every_hour(title, "Check the feeds.");
    let added = host.agent_routine_add("news-bot", routine).await;
    added.unwrap().id
}

async fn routines(host: &remote::Host) -> Vec<String> {
    let routines = host.agent_routines("news-bot").await.unwrap();
    let mut titles: Vec<String> = routines.into_iter().map(|routine| routine.title).collect();
    titles.sort();
    titles
}

async fn opened(project: &remote::Project, id: &str) -> remote::Thread {
    let thread = project.open(id).await.unwrap();
    let opening = wait(&thread, completed(1)).await.turns[0].prompt.clone();
    assert!(opening.contains("Keep the news page current."), "{opening}");
    assert!(!opening.contains("Collect the first feeds."), "{opening}");
    assert!(!opening.contains("Imported conversation"), "{opening}");
    thread
}

#[tokio::test(flavor = "multi_thread")]
async fn an_agent_whose_thread_is_deleted_goes_on_in_a_new_one_with_all_it_had() {
    let (dir, repo, _) = fixture();
    let home = dir.path();
    let (service, host) = start_service(home).await;
    let sets = vec![set_of("everyday", &["alpha"]), set_of("hiring", &["beta"])];
    apply_sets(&host, "w1", sets).await;
    let new = NewAgent {
        request: Some("Collect the first feeds.".to_owned()),
        set: SetChoice::Id("hiring".to_owned()),
        ..news_bot(&repo)
    };
    let created = host.agent_create(new).await.unwrap();
    let project = host.project(&repo).await.unwrap();
    let first = project.open(&created.thread).await.unwrap();
    wait(&first, completed(1)).await;
    rename(&host, "Avalon").await.unwrap();
    std::fs::write(created.memory.join("notes.md"), "Saw 4 items.\n").unwrap();
    let morning = host
        .agent_routine_add("news-bot", every_hour("Morning", "Check the feeds."))
        .await
        .unwrap();
    let chat = start("Go", Workspace::Checkout, Permissions::FullAccess);
    let chat = project.start(chat).await.unwrap();
    wait(&chat, completed(1)).await;
    let before = host.agents().await.unwrap().remove(0);
    let instructions = host.agent_instructions("news-bot").await.unwrap();

    delete(&project, &created.thread).await;
    let second = replaced(&host, &before).await;
    only_the_thread_differs(&before, &second);
    let thread = opened(&project, &second.thread).await;
    on_set(&thread, ThreadSet::Id("hiring".to_owned()), &["beta"]).await;
    assert_eq!(summary(&project, &second.thread).await.title, "Avalon");
    let kept = host.agent_routines("news-bot").await.unwrap();
    assert_eq!(kept.len(), 1);
    assert_eq!(kept[0].id, morning.id);
    assert!(host.agent_changes("news-bot").await.unwrap().is_empty());
    assert!(project.open(&created.thread).await.is_err());

    service.stop().await;
    delete_in_t3(home, &repo, &second.thread).await;
    let (service, host) = start_service(home).await;
    let other = remote::Host::connect(home, "other").await.unwrap();
    let root = repo.to_string_lossy();
    let (noon, asked) = tokio::join!(
        host.agent_routine_add("news-bot", every_hour("Noon", "Check the feeds.")),
        other.agent_mention("news-bot", &root, chat.id(), "Is main green?"),
    );
    noon.unwrap();
    asked.unwrap();
    let third = replaced(&host, &second).await;
    only_the_thread_differs(&second, &third);
    let project = host.project(&repo).await.unwrap();
    let thread = opened(&project, &third.thread).await;
    on_set(&thread, ThreadSet::Id("hiring".to_owned()), &["beta"]).await;
    assert_eq!(routines(&host).await, ["Morning", "Noon"]);
    assert_eq!(project.threads().await.unwrap().len(), 2);
    settle("the mention is answered in the new thread", async || {
        let mentions = host.agent_mentions(chat.id()).await.unwrap();
        (mentions[0].thread == third.thread && mentions[0].answered).then_some(())
    })
    .await;

    remove_project_in_t3(home, &repo);
    let fourth = in_a_project(&host, home).await;
    assert!(fourth.threads.ends_with(&third.threads));
    assert_eq!(
        (fourth.title.as_str(), fourth.set.as_deref()),
        ("Avalon", Some("hiring"))
    );
    let project = host.project(&repo).await.unwrap();
    opened(&project, &fourth.thread).await;
    assert_eq!(routines(&host).await, ["Morning", "Noon"]);
    assert_eq!(
        host.agent_instructions("news-bot").await.unwrap(),
        instructions
    );
    let notes = std::fs::read_to_string(fourth.memory.join("notes.md")).unwrap();
    assert_eq!(notes, "Saw 4 items.\n");
    service.stop().await;
}

async fn older_threads(home: &Path, count: usize) {
    let shell = t3_call(home, "orchestration.subscribeShell", json!({})).await;
    let project = &shell["snapshot"]["projects"][0]["id"];
    let thread = |number| {
        json!({"type": "thread.create", "commandId": format!("older-{number}"),
            "threadId": format!("thread-{number:024x}"), "projectId": project,
            "title": "Older", "modelSelection": {"instanceId": model().instance, "model": model().model},
            "runtimeMode": "full-access", "interactionMode": "default",
            "branch": null, "worktreePath": null, "createdBy": "user", "creationSource": "web"})
    };
    let threads = (0..count).map(thread).collect();
    t3_calls(home, "orchestration.dispatchCommand", threads).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn an_agent_goes_on_when_its_project_is_deleted_after_its_new_thread_began() {
    let (dir, repo, _) = fixture();
    let home = dir.path();
    let (service, host) = start_service(home).await;
    host.project(&repo).await.unwrap();
    older_threads(home, 100).await;
    let created = host.agent_create(news_bot(&repo)).await.unwrap();
    let project = host.project(&repo).await.unwrap();
    let first = project.open(&created.thread).await.unwrap();
    wait(&first, completed(1)).await;
    add(&host, "Morning").await;

    remove_project_in_t3(home, &repo);
    let agent = in_a_project(&host, home).await;
    assert_eq!(agent.threads.last(), Some(&created.thread));
    assert_eq!(
        agent.threads.len(),
        3,
        "one thread began in the project before T3 deleted it"
    );
    let project = host.project(&repo).await.unwrap();
    opened(&project, &agent.thread).await;
    are(&host, &[("Morning", true)]).await;
    let tasks = t3_tasks(home).await;
    assert_eq!(tasks.len(), 1);
    assert_eq!(tasks[0]["threadId"], agent.thread.as_str());
    service.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn an_agent_that_arrived_from_another_host_goes_on_there_once_its_thread_is_deleted() {
    let dir = tempdir::Dir::new();
    let (link, thread) = departing_bot(dir.path()).await;
    let (a, b) = (&link.a.1, &link.b.1);
    let hook = NewRoutine {
        schedule: Schedule {
            kind: ScheduleKind::Webhook,
            every_ms: None,
            ..every_hour("", "").schedule
        },
        ..every_hour("Hook", "Read the event.")
    };
    for routine in [every_hour("Morning", "Check the feeds."), hook] {
        a.agent_routine_add("news-bot", routine).await.unwrap();
    }
    let id = depart(&link, &thread).await;
    moved_once(a, b, &id).await;
    assert_eq!(routines(b).await, ["Hook", "Morning"]);
    let arrived = b.agents().await.unwrap().remove(0);

    let project = b.project(&dir.path().join("repo-b")).await.unwrap();
    let copy = project.open(&id).await.unwrap();
    wait(&copy, |snapshot| {
        snapshot
            .turns
            .iter()
            .all(|turn| turn.status == TurnStatus::Completed)
    })
    .await;
    delete(&project, &id).await;
    let next = replaced(b, &arrived).await;
    only_the_thread_differs(&arrived, &next);
    opened(&project, &next.thread).await;
    assert!(next.memory.join("instructions.md").is_file());
    let left = routines(b).await;
    let changes = b.agent_changes("news-bot").await.unwrap();
    let lost: Vec<_> = changes
        .iter()
        .filter(|change| change.kind == AgentChangeKind::RoutineRemoved && !change.held)
        .filter_map(|change| change.routine.as_ref())
        .map(|routine| routine.title.as_str())
        .collect();
    assert!(left.contains(&"Morning".to_owned()), "{left:?}");
    assert_ne!(
        left.contains(&"Hook".to_owned()),
        lost == ["Hook"],
        "a webhook whose address T3 deleted is shown as removed: {left:?} {lost:?}"
    );
}

async fn waiting_to_leave(
    dir: &Path,
    link: &Hosts,
    thread: &remote::Thread,
) -> (tokio::net::TcpListener, String, String) {
    let unreachable = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = store(dir, "a")
        .query_row("SELECT address FROM host_link", [], |row| row.get(0))
        .unwrap();
    point_at(dir, &format!("ws://{}", unreachable.local_addr().unwrap()));
    let id = depart_by_t3(dir, link, thread).await;
    drop(unreachable.accept().await.unwrap());
    (unreachable, address, id)
}

#[tokio::test(flavor = "multi_thread")]
async fn a_move_still_brings_the_agent_along_once_its_departed_thread_is_deleted() {
    let dir = tempdir::Dir::new();
    let (link, thread) = departing_bot(dir.path()).await;
    let a = &link.a.1;
    add(a, "Morning").await;
    let noon = add(a, "Noon").await;
    let (unreachable, address, id) = waiting_to_leave(dir.path(), &link, &thread).await;
    let paused = json!({"id": noon, "enabled": false});
    t3_call(&dir.path().join("a"), "scheduledTasks.setEnabled", paused).await;
    are(a, &[("Morning", true), ("Noon", false)]).await;
    let project = a.project(&dir.path().join("repo-a")).await.unwrap();
    delete(&project, thread.id()).await;
    drop(unreachable.accept().await.unwrap());
    let waiting = a.agents().await.unwrap();
    assert_eq!(waiting[0].thread, thread.id(), "it leaves with its thread");
    assert_refused(rename(a, "Avalon").await, "news-bot is moving to ");
    drop(unreachable);
    point_at(dir.path(), &address);

    moved_once(a, &link.b.1, &id).await;
    are(&link.b.1, &[("Morning", true), ("Noon", false)]).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_routine_returns_as_it_last_was_and_paused_when_that_is_unknown() {
    let (dir, repo, _) = fixture();
    let home = dir.path();
    let (service, host) = start_service(home).await;
    let created = host.agent_create(news_bot(&repo)).await.unwrap();
    let project = host.project(&repo).await.unwrap();
    let thread = project.open(&created.thread).await.unwrap();
    wait(&thread, completed(1)).await;
    let mut ids = Vec::new();
    for title in ["Here", "Kept", "Old", "Removed", "There"] {
        ids.push(add(&host, title).await);
    }
    let before = host.agents().await.unwrap().remove(0);
    let paused = json!({"id": ids[4], "enabled": false});
    t3_call(home, "scheduledTasks.setEnabled", paused).await;
    t3_call(home, "scheduledTasks.delete", json!({"id": ids[3]})).await;
    let tasks = t3_tasks(home).await;
    let mut edited = tasks.into_iter().find(|task| task["id"] == ids[2]).unwrap();
    edited["title"] = json!("New");
    t3_call(home, "scheduledTasks.upsert", edited).await;
    let last = [
        ("Here", false),
        ("Kept", true),
        ("New", true),
        ("There", false),
    ];
    thread.set_automation_enabled(&ids[0], false).await.unwrap();
    stay(&host, &last).await;

    delete(&project, &created.thread).await;
    let second = replaced(&host, &before).await;
    are(&host, &last).await;
    let changes = changed(&host).await;
    assert!(changes.is_empty(), "the person's own: {changes:?}");

    service.stop().await;
    delete_in_t3(home, &repo, &second.thread).await;
    let (service, host) = start_service(home).await;
    replaced(&host, &second).await;
    let paused = last.map(|(title, _)| (title, false));
    are(&host, &paused).await;
    let changes = host.agent_changes("news-bot").await.unwrap();
    let mut titles: Vec<_> = changes
        .iter()
        .map(|change| change.routine.as_ref().unwrap())
        .map(|routine| (routine.title.as_str(), routine.enabled))
        .collect();
    titles.sort();
    assert_eq!(titles, [("Kept", false), ("New", false)]);
    for change in changes {
        host.agent_undo("news-bot", change.id).await.unwrap();
    }
    are(&host, &last).await;
    service.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn one_deletion_opens_one_thread_when_a_held_change_is_applied_first() {
    let (dir, repo, _) = fixture();
    let (_service, host) = start_service(dir.path()).await;
    let sets = vec![set_of("everyday", &["alpha"]), set_of("hiring", &["beta"])];
    apply_sets(&host, "w1", sets).await;
    let new = NewAgent {
        set: SetChoice::Id("hiring".to_owned()),
        ..news_bot(&repo)
    };
    let created = host.agent_create(new).await.unwrap();
    let project = host.project(&repo).await.unwrap();
    let first = project.open(&created.thread).await.unwrap();
    wait(&first, completed(1)).await;
    add(&host, "Morning").await;
    let before = host.agents().await.unwrap().remove(0);
    let store = store(dir.path(), ".");
    let seen: String = store
        .query_row("SELECT seen_routines FROM agent_profile", [], |row| {
            row.get(0)
        })
        .unwrap();
    let seen: serde_json::Value = serde_json::from_str(&seen).unwrap();
    let mut wanted = seen[0].clone();
    wanted["title"] = json!("Evening");
    store
        .execute(
            "INSERT INTO agent_change (agent, thread, turn, kind, before, after, created_ms, held)
             SELECT id, thread, 1, '\"RoutineChanged\"', ?1, ?2, 0, 1 FROM agent_profile",
            [seen[0].to_string(), wanted.to_string()],
        )
        .unwrap();
    let held = store.last_insert_rowid();
    store
        .execute_batch(
            "CREATE TABLE tried (at INTEGER);
             CREATE TRIGGER stay BEFORE UPDATE OF generation ON agent_profile
             BEGIN INSERT INTO tried VALUES (1); SELECT RAISE(FAIL, 'stays'); END;",
        )
        .unwrap();
    delete(&project, &created.thread).await;
    settle("the watcher tries to go on", async || {
        let tried: i64 = store
            .query_row("SELECT count(*) FROM tried", [], |row| row.get(0))
            .unwrap();
        (tried > 0).then_some(())
    })
    .await;
    store.execute_batch("DROP TRIGGER stay").unwrap();

    host.agent_apply("news-bot", held).await.unwrap();
    let next = replaced(&host, &before).await;
    only_the_thread_differs(&before, &next);
    are(&host, &[("Evening", true)]).await;
    assert_eq!(project.threads().await.unwrap().len(), 1);
    let thread = opened(&project, &next.thread).await;
    on_set(&thread, ThreadSet::Id("hiring".to_owned()), &["beta"]).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_retried_move_still_takes_the_agent_once_its_departed_thread_is_deleted() {
    let dir = tempdir::Dir::new();
    let b = refused_then_stopped(dir.path()).await;
    store(dir.path(), "b")
        .execute_batch("DROP TRIGGER refuse_agent")
        .unwrap();
    let gate = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let links = store(dir.path(), "a");
    let address: String = links
        .query_row("SELECT address FROM host_link", [], |row| row.get(0))
        .unwrap();
    let held = format!("ws://{}", gate.local_addr().unwrap());
    links
        .execute("UPDATE host_link SET address = ?1", [held])
        .unwrap();
    let (_a, a) = start_service(&dir.path().join("a")).await;
    let (mut held, _) = tokio::time::timeout(Duration::from_secs(60), gate.accept())
        .await
        .expect("the move is tried again")
        .unwrap();

    let leaving = a.agents().await.unwrap().remove(0);
    let project = a.project(&dir.path().join("repo-a")).await.unwrap();
    delete(&project, &leaving.thread).await;
    let added = a.agent_routine_add("news-bot", every_hour("Morning", "Check the feeds."));
    assert_refused(added.await, "news-bot is moving to ");
    assert_eq!(a.agents().await.unwrap()[0].thread, leaving.thread);

    tokio::spawn(async move {
        loop {
            let there = tokio::net::TcpStream::connect(address.trim_start_matches("ws://"));
            let mut there = there.await.unwrap();
            tokio::spawn(async move { copy_bidirectional(&mut held, &mut there).await });
            (held, _) = gate.accept().await.unwrap();
        }
    });
    settle("the agent leaves the source", async || {
        a.agents().await.ok().filter(Vec::is_empty)
    })
    .await;
    assert_eq!(b.1.agents().await.unwrap().len(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_deleted_rollover_thread_leaves_no_routine_on_the_older_one() {
    let (dir, repo, _) = fixture();
    let (_service, host) = start_service(dir.path()).await;
    let created = host.agent_create(news_bot(&repo)).await.unwrap();
    let project = host.project(&repo).await.unwrap();
    let first = project.open(&created.thread).await.unwrap();
    wait(&first, completed(1)).await;
    add(&host, "Morning").await;
    let t3_store =
        rusqlite::Connection::open(dir.path().join("t3/userdata/statev2.sqlite")).unwrap();
    t3_store.busy_timeout(Duration::from_secs(10)).unwrap();
    t3_store
        .execute_batch(
            "CREATE TRIGGER stay BEFORE UPDATE OF thread_id ON scheduled_tasks
             WHEN NEW.thread_id <> OLD.thread_id BEGIN SELECT RAISE(ABORT, 'stays'); END;",
        )
        .unwrap();
    tell(&first, "fill").await;
    let second = settle("the rollover thread starts", async || {
        let agent = host.agents().await.unwrap().remove(0);
        let threads = project.threads().await.unwrap();
        let started = threads.iter().any(|thread| thread.id == agent.thread);
        (agent.generation == 1 && started).then_some(agent)
    })
    .await;
    assert_eq!(second.previous.as_ref(), Some(&created.thread));
    delete(&project, &second.thread).await;
    t3_store.execute_batch("DROP TRIGGER stay").unwrap();

    let next = replaced(&host, &second).await;
    are(&host, &[("Morning", true)]).await;
    assert!(first.automations().await.unwrap().current().is_empty());
    assert_eq!(changed(&host).await, []);
    let thread = project.open(&next.thread).await.unwrap();
    let opening = wait(&thread, completed(1)).await.turns[0].prompt.clone();
    assert!(opening.contains("Imported conversation history"));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_routine_carried_paused_is_listed_as_changed_where_it_arrives() {
    let dir = tempdir::Dir::new();
    let (link, thread) = departing_bot(dir.path()).await;
    let (a, b) = (&link.a.1, &link.b.1);
    let mut paused = routine_copy("Paused");
    paused["enabled"] = json!(false);
    let carrier = linked_as(&dir.path().join("a")).await;
    let linked = store(dir.path(), "a");
    linked
        .execute("UPDATE host_link SET address = 'ws://127.0.0.1:1'", [])
        .unwrap();
    let id = depart_by_t3(dir.path(), &link, &thread).await;
    let carry = AgentCarry {
        routines: vec![routine_copy("Morning"), paused],
        paused: vec![1],
        ..carried("# news-bot\nKeep the news page current.")
    };
    carrier.adopt_agent(&id, &carry).await.unwrap();
    are(b, &[("Morning", true), ("Paused", false)]).await;
    let kind = AgentChangeKind::RoutineChanged;
    assert_eq!(changed(b).await, [(kind, "Paused".to_owned(), false)]);
    let change = b.agent_changes("news-bot").await.unwrap()[0].id;
    b.agent_undo("news-bot", change).await.unwrap();
    are(b, &[("Morning", true), ("Paused", true)]).await;
    assert_eq!(a.agents().await.unwrap().len(), 1);
}

fn seconds_from_now(seconds: u32) -> String {
    let now = "SELECT strftime('%Y-%m-%dT%H:%M:%fZ', 'now', ?1)";
    let store = rusqlite::Connection::open_in_memory().unwrap();
    let ahead = format!("+{seconds} seconds");
    store.query_row(now, [ahead], |row| row.get(0)).unwrap()
}

fn once_in(title: &str, seconds: u32) -> NewRoutine {
    let mut once = every_hour(title, "Check the feeds.");
    once.schedule.kind = ScheduleKind::Once;
    once.schedule.every_ms = None;
    once.schedule.run_at = Some(seconds_from_now(seconds));
    once
}

#[tokio::test(flavor = "multi_thread")]
async fn a_one_time_routine_whose_time_passes_on_the_way_does_not_stop_the_move() {
    let dir = tempdir::Dir::new();
    let (link, thread) = departing_bot(dir.path()).await;
    let (a, b) = (&link.a.1, &link.b.1);
    add(a, "Morning").await;
    let (unreachable, address, id) = waiting_to_leave(dir.path(), &link, &thread).await;
    let mut once = routine_copy("Once");
    let at = seconds_from_now(6);
    once["schedule"] = json!({"type": "once", "runAt": at});
    let home = dir.path().join("a");
    let task = t3_tasks(&home).await.remove(0);
    for key in ["projectId", "threadId", "threadMode"] {
        once[key] = task[key].clone();
    }
    once.as_object_mut().unwrap().remove("id");
    t3_call(&home, "scheduledTasks.upsert", once).await;
    are(a, &[("Morning", true), ("Once", true)]).await;
    let project = a.project(&dir.path().join("repo-a")).await.unwrap();
    delete(&project, thread.id()).await;
    settle("the time of the routine passes", async || {
        (seconds_from_now(0) > at).then_some(())
    })
    .await;
    drop(unreachable);
    point_at(dir.path(), &address);

    moved_once(a, b, &id).await;
    are(b, &[("Morning", true)]).await;
    let removed = (AgentChangeKind::RoutineRemoved, "Once".to_owned(), true);
    assert_eq!(changed(b).await, [removed]);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_deleted_thread_whose_agent_arrived_unheard_ends_the_move() {
    let dir = tempdir::Dir::new();
    let (link, thread, address) = answer_lost_once(dir.path(), true).await;
    let (a, b) = (&link.a.1, &link.b.1);
    point_at(dir.path(), &address);
    let project = a.project(&dir.path().join("repo-a")).await.unwrap();
    delete(&project, thread.id()).await;
    left(a).await;
    assert_eq!(titles(b).await, ["Sent"]);
    let tasks = t3_tasks(&dir.path().join("a")).await;
    assert!(tasks.is_empty(), "{tasks:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_move_cut_off_by_a_restart_ends_once_the_destination_has_the_agent() {
    let dir = tempdir::Dir::new();
    let (link, thread, address) = answer_lost_once(dir.path(), false).await;
    let Hosts {
        a: (stopped, _), b, ..
    } = link;
    stopped.stop().await;
    point_at(dir.path(), &address);
    let home = dir.path().join("a");
    delete_in_t3(&home, &dir.path().join("repo-a"), thread.id()).await;
    let (_a, a) = start_service(&home).await;
    left(&a).await;
    assert_eq!(titles(&b.1).await, ["Sent"]);
}

async fn goes_on_once_asked(dir: &Path, a: &remote::Host, address: &str) {
    point_at(dir, address);
    let before = a.agents().await.unwrap().remove(0);
    let project = a.project(&dir.join("repo-a")).await.unwrap();
    delete(&project, &before.thread).await;
    let next = replaced(a, &before).await;
    only_the_thread_differs(&before, &next);
}

#[tokio::test(flavor = "multi_thread")]
async fn an_agent_that_never_arrived_goes_on_as_it_was_once_its_thread_is_deleted() {
    let dir = tempdir::Dir::new();
    let (link, thread) = departing_bot(dir.path()).await;
    let (a, b) = (&link.a.1, &link.b.1);
    let address = move_lost_once(dir.path(), &link, &thread, false, true).await;
    assert!(b.agents().await.unwrap().is_empty());
    goes_on_once_asked(dir.path(), a, &address).await;
    are(a, &[("Sent", true)]).await;
    assert!(changed(a).await.is_empty());
    assert!(b.agents().await.unwrap().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn what_a_cut_off_adoption_left_is_cleared_or_the_routines_return_paused() {
    for edited in [false, true] {
        let dir = tempdir::Dir::new();
        let (link, thread) = departing_bot(dir.path()).await;
        let (a, b) = (&link.a.1, &link.b.1);
        let store = store(dir.path(), "b");
        keep_arrivals(&store);
        let address = move_lost_once(dir.path(), &link, &thread, true, true).await;
        cut_off(b, &store).await;
        let there = dir.path().join("b");
        let copy = t3_tasks(&there).await.remove(0);
        assert_eq!(
            (&copy["title"], &copy["enabled"]),
            (&json!("Sent"), &json!(true))
        );
        if edited {
            let mut edit = copy.clone();
            edit["title"] = json!("Mine");
            t3_call(&there, "scheduledTasks.upsert", edit).await;
        }
        goes_on_once_asked(dir.path(), a, &address).await;
        are(a, &[("Sent", !edited)]).await;
        let paused = (AgentChangeKind::RoutineChanged, "Sent".to_owned(), false);
        assert_eq!(changed(a).await, if edited { vec![paused] } else { vec![] });
        let kept = t3_tasks(&there).await;
        let kept: Vec<_> = kept.iter().map(|task| &task["title"]).collect();
        assert_eq!(kept, if edited { vec!["Mine"] } else { vec![] });
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn an_agent_removed_where_it_arrived_does_not_come_back_on_the_source() {
    let dir = tempdir::Dir::new();
    let (link, thread, address) = answer_lost_once(dir.path(), true).await;
    let (a, b) = (&link.a.1, &link.b.1);
    b.agent_remove("news-bot").await.unwrap();
    point_at(dir.path(), &address);
    let project = a.project(&dir.path().join("repo-a")).await.unwrap();
    delete(&project, thread.id()).await;
    left(a).await;
    assert!(b.agents().await.unwrap().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn what_may_run_on_an_unreachable_destination_returns_paused() {
    let dir = tempdir::Dir::new();
    let (link, thread, _) = answer_lost_once(dir.path(), true).await;
    let a = &link.a.1;
    add(a, "Added").await;
    let before = a.agents().await.unwrap().remove(0);
    let project = a.project(&dir.path().join("repo-a")).await.unwrap();
    let silent = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    point_at(
        dir.path(),
        &format!("ws://{}", silent.local_addr().unwrap()),
    );
    delete(&project, thread.id()).await;
    let waits = "news-bot waits to hear whether its move to another host arrived.";
    assert_refused(rename(a, "Avalon").await, waits);
    let next = replaced(a, &before).await;
    only_the_thread_differs(&before, &next);
    are(a, &[("Added", true), ("Sent", false)]).await;
    let paused = (AgentChangeKind::RoutineChanged, "Sent".to_owned(), false);
    assert_eq!(changed(a).await, [paused]);
    rename(a, "Avalon").await.unwrap();
}

async fn stay(host: &remote::Host, expected: &[(&str, bool)]) {
    are(host, expected).await;
    for _ in 0..10 {
        tokio::time::sleep(Duration::from_millis(200)).await;
        are(host, expected).await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_routine_paused_in_t3_stays_paused_when_another_one_ran() {
    let (dir, repo, _) = fixture();
    let home = dir.path();
    let (service, host) = start_service(home).await;
    let created = host.agent_create(news_bot(&repo)).await.unwrap();
    let project = host.project(&repo).await.unwrap();
    let thread = project.open(&created.thread).await.unwrap();
    wait(&thread, completed(1)).await;
    let hourly = add(&host, "Hourly").await;
    let (first, second) = (add(&host, "One").await, add(&host, "Two").await);
    let pause = async |id: &str| {
        let paused = json!({"id": id, "enabled": false});
        t3_call(home, "scheduledTasks.setEnabled", paused).await;
    };
    pause(&first).await;
    let paused = [("Hourly", true), ("One", false), ("Two", true)];
    stay(&host, &paused).await;
    thread.run_automation_now(&hourly).await.unwrap();
    wait(&thread, completed(2)).await;
    stay(&host, &paused).await;
    assert!(host.agent_changes("news-bot").await.unwrap().is_empty());

    service.stop().await;
    let alone = support::host(&home.join("t3")).await;
    pause(&second).await;
    alone.shutdown().await;
    let (service, host) = start_service(home).await;
    let last = [("Hourly", true), ("One", false), ("Two", false)];
    stay(&host, &last).await;
    assert!(host.agent_changes("news-bot").await.unwrap().is_empty());
    service.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_one_time_routine_that_ran_is_no_change_of_the_agent() {
    let (dir, repo, _) = fixture();
    let (service, host) = start_service(dir.path()).await;
    let created = host.agent_create(news_bot(&repo)).await.unwrap();
    let project = host.project(&repo).await.unwrap();
    let thread = project.open(&created.thread).await.unwrap();
    wait(&thread, completed(1)).await;
    let once = once_in("Once", 3);
    host.agent_routine_add("news-bot", once).await.unwrap();
    wait(&thread, completed(2)).await;
    settle("T3 takes the routine that ran", async || {
        states(&host).await.is_empty().then_some(())
    })
    .await;
    stay(&host, &[]).await;
    assert!(host.agent_changes("news-bot").await.unwrap().is_empty());
    service.stop().await;
}
