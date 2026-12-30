use super::handoff::{
    answer_lost_once, cut_off, depart, depart_by_t3, departing_bot, in_t3, keep_arrivals, left,
    move_lost_once, moved_once, point_at, refused_then_stopped, store, titles,
};
use super::*;
use meta_harness_core::{ArrivedChoice, Elsewhere, ElsewhereStanding, TaskChange};
use tokio::io::copy_bidirectional;

pub(super) async fn replaced(host: &remote::Host, before: &Agent) -> Agent {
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
        elsewhere: after.elsewhere.clone(),
        ..before.clone()
    };
    assert_eq!(*after, kept);
}

async fn summary(project: &remote::Project, id: &str) -> ThreadSummary {
    let threads = project.threads().await.unwrap();
    threads.into_iter().find(|thread| thread.id == id).unwrap()
}

pub(super) async fn delete(project: &remote::Project, id: &str) {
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

pub(super) async fn are(host: &remote::Host, wanted: &[(&str, bool)]) {
    let states = states(host).await;
    let states: Vec<_> = states.iter().map(|(t, on)| (t.as_str(), *on)).collect();
    assert_eq!(states, wanted);
}

pub(super) async fn starting(host: &remote::Host) -> Vec<ArrivedChoice> {
    let arrived = host.agent_arrived_routines("news-bot", false).await;
    let starting = arrived.unwrap().into_iter().filter(|one| one.starts);
    starting
        .map(|one| ArrivedChoice {
            id: one.routine.id,
            created_at: one.routine.created_at,
            version: one.version,
        })
        .collect()
}

pub(super) async fn start_all(host: &remote::Host) -> Result<(), String> {
    let starting = starting(host).await;
    assert!(!starting.is_empty(), "nothing waits to be started");
    host.agent_start_routines("news-bot", &starting).await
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

pub(super) async fn routines(host: &remote::Host) -> Vec<String> {
    let routines = host.agent_routines("news-bot").await.unwrap();
    let mut titles: Vec<String> = routines.into_iter().map(|routine| routine.title).collect();
    titles.sort();
    titles
}

pub(super) async fn opened(project: &remote::Project, id: &str) -> remote::Thread {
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
    assert_eq!(starting(b).await.len(), left.len(), "they still wait");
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

pub(super) async fn waiting_to_leave(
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
    let paused = json!({"id": noon, "enabled": false});
    t3_call(&dir.path().join("a"), "scheduledTasks.setEnabled", paused).await;
    stay(a, &[("Morning", true), ("Noon", false)]).await;
    let (unreachable, address, id) = waiting_to_leave(dir.path(), &link, &thread).await;
    settle("the source pauses what goes along", async || {
        let paused = states(a).await.iter().all(|(_, on)| !on);
        paused.then_some(())
    })
    .await;
    let project = a.project(&dir.path().join("repo-a")).await.unwrap();
    delete(&project, thread.id()).await;
    drop(unreachable.accept().await.unwrap());
    let waiting = a.agents().await.unwrap();
    assert_eq!(waiting[0].thread, thread.id(), "it leaves with its thread");
    assert_refused(rename(a, "Avalon").await, "news-bot is moving to ");
    drop(unreachable);
    point_at(dir.path(), &address);

    let b = &link.b.1;
    moved_once(a, b, &id).await;
    are(b, &[("Morning", false), ("Noon", false)]).await;
    start_all(b).await.unwrap();
    are(b, &[("Morning", true), ("Noon", false)]).await;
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
    let made = stamp_of(&host, &ids[0]).await;
    let paused = thread.set_automation_enabled(&ids[0], &made, false);
    paused.await.unwrap();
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
async fn recovery_undo_cannot_give_a_replacement_the_previous_routines_settings() {
    use super::agents::baseline_tasks;
    let (_dir, repo, home) = fixture();
    let (_service, host) = start_service(&home).await;
    let created = host.agent_create(news_bot(&repo)).await.unwrap();
    let project = host.project(&repo).await.unwrap();
    let first = project.open(&created.thread).await.unwrap();
    wait(&first, completed(1)).await;
    let id = add(&host, "Morning").await;
    let original = baseline_tasks(&home);
    let made = stamp_of(&host, &id).await;
    host.agent_routine_remove("news-bot", &id, &made)
        .await
        .unwrap();
    let mut replacement = every_hour("Evening", "Only the new prompt.");
    replacement.id = Some(id);
    replacement.schedule.every_ms = Some(7_200_000);
    host.agent_routine_add("news-bot", replacement)
        .await
        .unwrap();
    let listed = baseline_tasks(&home).remove(0);
    assert_ne!(listed["createdAt"], original[0]["createdAt"]);

    let store = store(&home, ".");
    store
        .execute_batch(
            "CREATE TRIGGER earlier BEFORE UPDATE OF generation ON agent_profile
         BEGIN UPDATE agent_profile SET seen_routines = (SELECT routines FROM earlier_list); END;",
        )
        .unwrap();
    store
        .execute(
            "CREATE TABLE earlier_list AS SELECT ?1 AS routines",
            [json!(original).to_string()],
        )
        .unwrap();
    delete(&project, &created.thread).await;
    replaced(&host, &created).await;
    are(&host, &[("Evening", false)]).await;
    let paused = host.agent_changes("news-bot").await.unwrap().remove(0);
    assert_eq!(paused.kind, AgentChangeKind::RoutineChanged);
    host.agent_undo("news-bot", paused.id).await.unwrap();
    let restored = t3_tasks(&home).await.remove(0);
    assert_eq!(restored["enabled"], true);
    for key in ["id", "title", "prompt", "schedule"] {
        assert_eq!(restored[key], listed[key], "{key}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn one_deletion_opens_one_thread_when_a_held_change_is_applied_first() {
    apply_after_deletion(true).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn one_deletion_does_not_transfer_an_earlier_approval_to_a_recreated_routine() {
    apply_after_deletion(false).await;
}

async fn apply_after_deletion(adding: bool) {
    use super::agents::{baseline_tasks, record_routine};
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
    let id = add(&host, "Morning").await;
    let before = host.agents().await.unwrap().remove(0);
    let home = dir.path();
    let original = baseline_tasks(home).remove(0);
    let rename = |task: &serde_json::Value| {
        let mut wanted = task.clone();
        wanted["title"] = json!("Evening");
        record_routine(
            home,
            AgentChangeKind::RoutineChanged,
            true,
            Some(task),
            Some(&wanted),
        )
    };
    let held = if adding {
        let made = stamp_of(&host, &id).await;
        host.agent_routine_remove("news-bot", &id, &made)
            .await
            .unwrap();
        let mut wanted = original.clone();
        wanted["title"] = json!("Evening");
        record_routine(
            home,
            AgentChangeKind::RoutineAdded,
            true,
            None,
            Some(&wanted),
        )
    } else {
        rename(&original)
    };
    let store = store(home, ".");
    store
        .execute_batch(
            "CREATE TRIGGER stay BEFORE UPDATE OF generation ON agent_profile
             BEGIN SELECT RAISE(FAIL, 'stays'); END;",
        )
        .unwrap();
    let tries = || -> i64 {
        let copied = "SELECT count(*) FROM thread_set";
        store.query_row(copied, [], |row| row.get(0)).unwrap()
    };
    let before_deletion = tries();
    delete(&project, &created.thread).await;
    settle("the watcher was refused and tries again", async || {
        (tries() > before_deletion + 1).then_some(())
    })
    .await;
    store.execute_batch("DROP TRIGGER stay").unwrap();

    let apply = host.agent_apply("news-bot", held).await;
    if adding {
        apply.unwrap();
    } else {
        assert_refused(apply, "changed");
        are(&host, &[("Morning", true)]).await;
        let returned = baseline_tasks(home).remove(0);
        assert_eq!(returned["id"], original["id"]);
        assert_ne!(returned["createdAt"], original["createdAt"]);
        host.agent_undo("news-bot", held).await.unwrap();
        host.agent_apply("news-bot", rename(&returned))
            .await
            .unwrap();
    }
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

pub(super) fn seconds_from_now(seconds: u32) -> String {
    let now = "SELECT strftime('%Y-%m-%dT%H:%M:%fZ', 'now', ?1)";
    let store = rusqlite::Connection::open_in_memory().unwrap();
    let ahead = format!("+{seconds} seconds");
    store.query_row(now, [ahead], |row| row.get(0)).unwrap()
}

pub(super) fn once_in(title: &str, seconds: u32) -> NewRoutine {
    let mut once = every_hour(title, "Check the feeds.");
    once.schedule.kind = ScheduleKind::Once;
    once.schedule.every_ms = None;
    once.schedule.run_at = Some(seconds_from_now(seconds));
    once
}

#[tokio::test(flavor = "multi_thread")]
async fn a_task_from_t3_is_not_made_again_when_its_thread_is_deleted_on_the_way() {
    let dir = tempdir::Dir::new();
    let (link, thread) = departing_bot(dir.path()).await;
    let (a, b) = (&link.a.1, &link.b.1);
    add(a, "Morning").await;
    let (unreachable, address, id) = waiting_to_leave(dir.path(), &link, &thread).await;
    let home = dir.path().join("a");
    let mut direct = t3_tasks(&home).await.remove(0);
    direct["title"] = json!("Direct");
    direct.as_object_mut().unwrap().remove("id");
    t3_call(&home, "scheduledTasks.upsert", direct).await;
    are(a, &[("Direct", false), ("Morning", false)]).await;
    let project = a.project(&dir.path().join("repo-a")).await.unwrap();
    delete(&project, thread.id()).await;
    drop(unreachable);
    point_at(dir.path(), &address);
    moved_once(a, b, &id).await;
    are(b, &[("Morning", false)]).await;
    assert_eq!(changed(b).await, []);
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
async fn an_agent_that_never_arrived_goes_on_with_paused_routines_that_a_person_starts() {
    let dir = tempdir::Dir::new();
    let (link, thread) = departing_bot(dir.path()).await;
    let (a, b) = (&link.a.1, &link.b.1);
    let liquid = a.clone().for_liquid();
    routine_added(&liquid, "Owned", "Owned", "Read.").await;
    let address = move_lost_once(dir.path(), &link, &thread, false, true).await;
    assert!(b.agents().await.unwrap().is_empty());
    let refused = a.agent_start_routines("news-bot", &starting(a).await).await;
    assert_refused(refused, "The thread of news-bot is on ");
    goes_on_once_asked(dir.path(), a, &address).await;
    are(a, &[("Owned", false), ("Sent", false)]).await;
    assert!(changed(a).await.is_empty());
    start_all(&liquid).await.unwrap();
    are(a, &[("Owned", true), ("Sent", false)]).await;
    start_all(a).await.unwrap();
    are(a, &[("Owned", true), ("Sent", true)]).await;
    assert!(starting(a).await.is_empty());
    assert!(b.agents().await.unwrap().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn what_a_cut_off_adoption_left_is_removed_before_the_routines_may_start() {
    let dir = tempdir::Dir::new();
    let (link, thread) = departing_bot(dir.path()).await;
    let (a, b) = (&link.a.1, &link.b.1);
    let store = store(dir.path(), "b");
    keep_arrivals(&store);
    let address = move_lost_once(dir.path(), &link, &thread, true, true).await;
    cut_off(b, &store).await;
    let there = dir.path().join("b");
    let copy = t3_tasks(&there).await.remove(0);
    let copied = (&copy["title"], &copy["enabled"]);
    assert_eq!(copied, (&json!("Sent"), &json!(false)));
    goes_on_once_asked(dir.path(), a, &address).await;
    assert!(t3_tasks(&there).await.is_empty());
    are(a, &[("Sent", false)]).await;
    start_all(a).await.unwrap();
    are(a, &[("Sent", true)]).await;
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
async fn what_may_have_arrived_on_an_unreachable_destination_never_starts_here() {
    let dir = tempdir::Dir::new();
    let (link, thread, address) = answer_lost_once(dir.path(), true).await;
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
    assert_eq!(changed(a).await, []);
    let sent = starting(a).await.remove(0);
    let project = a.project(&dir.path().join("repo-a")).await.unwrap();
    let here = project.open(&next.thread).await.unwrap();
    let refused = async |why: &str| {
        assert_refused(start_all(a).await, why);
        let (id, made) = (&*sent.id, &*sent.created_at);
        let on = here.set_automation_enabled(id, made, true).await;
        assert_refused(on, why);
        assert_refused(here.run_automation_now(id, made).await, why);
        for change in [TaskChange::Enabled(true), TaskChange::RunNow] {
            assert_refused(a.change_task(id, made, change).await, why);
        }
        are(a, &[("Added", true), ("Sent", false)]).await;
    };
    refused("did not answer whether news-bot is there already").await;
    let liquid = a.clone().for_liquid();
    let asked = missing(a).await;
    let state = async |host: &remote::Host, job: &str, why: &str| {
        assert_refused(host.agent_go_on_without("news-bot", job).await, why);
    };
    state(a, &asked.job, "Only a person in Liquid").await;
    state(&liquid, "another-move", "settled already").await;
    point_at(dir.path(), &address);
    state(&liquid, &asked.job, "arrived on ").await;
    refused("arrived on ").await;
    let there = missing(a).await;
    assert_eq!(there.standing, ElsewhereStanding::Arrived);
    start_all(&link.b.1).await.unwrap();
    are(&link.b.1, &[("Sent", true)]).await;
}

async fn missing(host: &remote::Host) -> Elsewhere {
    settle("the agent may be elsewhere", async || {
        host.agents().await.ok()?.remove(0).elsewhere
    })
    .await
}

#[tokio::test(flavor = "multi_thread")]
async fn a_host_stated_as_gone_pauses_the_routines_here_again_once_it_has_the_agent() {
    let dir = tempdir::Dir::new();
    let (link, thread, address) = answer_lost_once(dir.path(), true).await;
    let home = dir.path().join("a");
    let Hosts {
        a: (service, a), b, ..
    } = link;
    goes_on_once_asked(dir.path(), &a, "ws://127.0.0.1:1").await;
    let asked = missing(&a).await;
    assert_eq!(asked.standing, ElsewhereStanding::Silent);
    assert_ne!(a.agents().await.unwrap()[0].thread, thread.id());
    let liquid = a.clone().for_liquid();
    liquid
        .agent_go_on_without("news-bot", &asked.job)
        .await
        .unwrap();
    are(&a, &[("Sent", false)]).await;
    assert_eq!(a.agents().await.unwrap()[0].elsewhere, None);
    start_all(&a).await.unwrap();
    are(&a, &[("Sent", true)]).await;
    service.stop().await;
    point_at(dir.path(), &address);
    let (_service, a) = start_service(&home).await;
    let back = missing(&a).await;
    assert_eq!((back.job, back.host), (asked.job, asked.host));
    assert_eq!(back.standing, ElsewhereStanding::Arrived);
    settle("the routine is paused here again", async || {
        let task = in_t3(&home, "Sent").await?;
        (task["enabled"] == false).then_some(())
    })
    .await;
    settle("it waits for a person again", async || {
        (!starting(&a).await.is_empty()).then_some(())
    })
    .await;
    assert_refused(start_all(&a).await, "arrived on ");
    are(&a, &[("Sent", false)]).await;
    start_all(&b.1).await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn an_agent_moves_again_once_a_person_stated_that_an_unlinked_host_is_gone() {
    moves_again(true).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_host_that_answers_is_never_stated_as_gone() {
    moves_again(false).await;
}

async fn moves_again(stated: bool) {
    let dir = tempdir::Dir::new();
    let (link, thread) = departing_bot(dir.path()).await;
    let a = &link.a.1;
    let address = move_lost_once(dir.path(), &link, &thread, false, true).await;
    let links = store(dir.path(), "a");
    let relink = |sql: &str| links.execute(sql, []).unwrap();
    relink("UPDATE host_link SET environment = 'gone-' || environment");
    goes_on_once_asked(dir.path(), a, &address).await;
    let asked = missing(a).await;
    assert_eq!(asked.standing, ElsewhereStanding::Unlinked);
    assert_ne!(asked.host, "The other host");
    let liquid = a.clone().for_liquid();
    let states = async || liquid.agent_go_on_without("news-bot", &asked.job).await;
    if stated {
        states().await.unwrap();
    }
    relink("UPDATE host_link SET environment = substr(environment, 6)");
    if !stated {
        assert_refused(states().await, "answered: news-bot is not there");
        start_all(a).await.unwrap();
    }
    let project = a.project(&dir.path().join("repo-a")).await.unwrap();
    let next = a.agents().await.unwrap().remove(0).thread;
    let next = opened(&project, &next).await;
    depart(&link, &next).await;
    left(a).await;
    are(&link.b.1, &[("Sent", false)]).await;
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
    let thread = employed(&host, &repo).await.1;
    let hourly = add(&host, "Hourly").await;
    let (first, second) = (add(&host, "One").await, add(&host, "Two").await);
    let pause = async |id: &str| {
        let paused = json!({"id": id, "enabled": false});
        t3_call(home, "scheduledTasks.setEnabled", paused).await;
    };
    pause(&first).await;
    let paused = [("Hourly", true), ("One", false), ("Two", true)];
    stay(&host, &paused).await;
    run_live(&thread, &hourly).await.unwrap();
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
    let thread = employed(&host, &repo).await.1;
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

#[tokio::test(flavor = "multi_thread")]
async fn liquid_offline_pause_is_undoable_after_recreation() {
    let (_dir, repo, home) = fixture();
    let (service, host) = start_service(&home).await;
    let host = host.for_liquid();
    let created = employed(&host, &repo).await.0;
    routine_added(&host, "owned", "owned", "Read.").await;
    service.stop().await;
    delete_in_t3(&home, &repo, &created.thread).await;
    let (_service, host) = start_service(&home).await;
    let host = host.for_liquid();
    replaced(&host, &created).await;
    are(&host, &[("owned", false)]).await;
    let paused = host.agent_changes("news-bot").await.unwrap().remove(0);
    assert_eq!(paused.kind, AgentChangeKind::RoutineChanged);
    host.agent_undo("news-bot", paused.id).await.unwrap();
    are(&host, &[("owned", true)]).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn liquid_on_received_profile_only_reclaims_local_creations() {
    let dir = tempdir::Dir::new();
    let (link, thread) = departing_bot(dir.path()).await;
    let (a, b) = (&link.a.1, &link.b.1);
    add(a, "Inherited").await;
    let id = depart(&link, &thread).await;
    moved_once(a, b, &id).await;
    let project = b.project(&dir.path().join("repo-b")).await.unwrap();
    let copy = project.open(&id).await.unwrap();
    wait(&copy, |s| {
        s.turns
            .iter()
            .all(|turn| turn.status == TurnStatus::Completed)
    })
    .await;
    let arrived = b
        .agent_update(
            "news-bot",
            None,
            None,
            None,
            Some(Permissions::FullAccess),
            None,
        )
        .await
        .unwrap();
    let host = b.clone().for_liquid();
    routine_added(&host, "owned", "owned", "Read.").await;
    delete(&project, &id).await;
    replaced(b, &arrived).await;
    assert_eq!(routines(b).await, ["Inherited", "owned"]);
    assert_eq!(routines(&host).await, ["owned"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_refused_copy_is_removed_before_the_routine_may_start_here() {
    let dir = tempdir::Dir::new();
    let (link, thread) = departing_bot(dir.path()).await;
    let a = &link.a.1;
    add(a, "Sent").await;
    let db = store(dir.path(), "b");
    db.execute_batch(
        "CREATE TRIGGER refuse BEFORE INSERT ON agent_profile
         BEGIN SELECT RAISE(ABORT, 'refused'); END;",
    )
    .unwrap();
    let there = dir.path().join("b");
    let t3 = rusqlite::Connection::open(there.join("t3/userdata/statev2.sqlite")).unwrap();
    t3.busy_timeout(Duration::from_secs(10)).unwrap();
    t3.execute_batch(
        "CREATE TRIGGER keep_task BEFORE DELETE ON scheduled_tasks
         BEGIN SELECT RAISE(ABORT, 'kept'); END;",
    )
    .unwrap();
    depart(&link, &thread).await;
    let refusal = handoff::unfinished(a, thread.id()).await;
    assert!(refusal.reason.contains("refused"), "{refusal:?}");
    assert_eq!(t3_tasks(&there).await[0]["enabled"], false);
    t3.execute_batch("DROP TRIGGER keep_task").unwrap();
    goes_on_once_asked(dir.path(), a, &link.url_b).await;
    assert!(t3_tasks(&there).await.is_empty());
    are(a, &[("Sent", false)]).await;
    start_all(a).await.unwrap();
    are(a, &[("Sent", true)]).await;
}

async fn listed(host: &remote::Host) -> Vec<String> {
    let routines = host.agent_routines("news-bot").await.unwrap();
    routines.into_iter().map(|routine| routine.id).collect()
}

async fn quiet(
    host: &remote::Host,
    announced: &mut remote::Stream<()>,
    mut shown: Vec<String>,
) -> Vec<String> {
    while let Ok(told) = tokio::time::timeout(Duration::from_secs(4), announced.recv()).await {
        assert_eq!(told, Ok(Some(())));
        shown = listed(host).await;
    }
    shown
}

fn saved_routines(home: &Path) -> String {
    let sql = "SELECT seen_routines FROM agent_profile";
    store(home, ".")
        .query_row(sql, [], |row| row.get(0))
        .unwrap()
}

const UNREADABLE: &str = "UPDATE agent_profile SET seen_routines = 'unreadable'";

async fn shown_after_a_failed_step(change: Option<(&str, bool)>) {
    let (_dir, repo, home) = fixture();
    let (_service, host) = start_service(&home).await;
    let host = host.for_liquid();
    let agent = employed(&host, &repo).await.0;
    let store = store(&home, ".");
    if let Some((kind, held)) = change {
        routine_added(&host, "one", "one", "Read.").await;
        let copy = agents::baseline_tasks(&home).remove(0).to_string();
        let created_at = stamp_of(&host, "one").await;
        host.agent_routine_remove("news-bot", "one", &created_at)
            .await
            .unwrap();
        let (before, after) = if held {
            (None, Some(copy))
        } else {
            (Some(copy), None)
        };
        store
            .execute(
                "INSERT INTO agent_change (agent, thread, kind, before, after, created_ms, held)
                 VALUES (?1, ?2, ?3, ?4, ?5, 1, ?6)",
                rusqlite::params![agent.id, agent.thread, kind, before, after, held],
            )
            .unwrap();
    }
    let id = store.last_insert_rowid();
    let saved = saved_routines(&home);
    let mut announced = host.agent_announcements().await.unwrap();
    quiet(&host, &mut announced, Vec::new()).await;
    let before = listed(&host).await;
    assert!(before.is_empty());
    let breaks = match change {
        None => format!("AFTER INSERT ON routine BEGIN {UNREADABLE}; END"),
        Some(_) => "BEFORE UPDATE OF undone, held ON agent_change
                    BEGIN SELECT RAISE(ABORT, 'interrupted'); END"
            .to_owned(),
    };
    store
        .execute_batch(&format!("CREATE TRIGGER breaks {breaks}"))
        .unwrap();
    let failed = match change {
        None => {
            let routine = NewRoutine {
                id: Some("one".into()),
                ..every_hour("one", "Read.")
            };
            host.agent_routine_add("news-bot", routine).await.map(drop)
        }
        Some((_, true)) => host.agent_apply("news-bot", id).await,
        Some((_, false)) => host.agent_undo("news-bot", id).await,
    };
    assert!(failed.is_err(), "a step after the change fails");
    store.execute_batch("DROP TRIGGER breaks").unwrap();
    if change.is_none() {
        store
            .execute("UPDATE agent_profile SET seen_routines = ?1", [saved])
            .unwrap();
    }
    assert_eq!(listed(&host).await, ["one"], "it is there and Liquid's");
    assert_eq!(quiet(&host, &mut announced, before).await, ["one"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn an_added_routine_shows_even_if_a_later_step_fails() {
    shown_after_a_failed_step(None).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn an_applied_routine_shows_even_if_a_later_step_fails() {
    shown_after_a_failed_step(Some(("\"RoutineAdded\"", true))).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn an_undone_removal_shows_even_if_a_later_step_fails() {
    shown_after_a_failed_step(Some(("\"RoutineRemoved\"", false))).await;
}
