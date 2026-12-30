use super::handoff::{
    answer_lost_once, cut_off, depart, depart_by_t3, departing_bot, in_t3, keep_arrivals, left,
    move_lost_once, moved_once, point_at, refused_then_stopped, store, titles,
};
use super::*;
use meta_harness_core::harness::mutation::{self, Loss};
use meta_harness_core::{
    ArrivedChoice, Elsewhere, ElsewhereStanding, RoutineStanding, ScheduledTasks, TaskChange, Watch,
};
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

fn seconds_from_now(seconds: u32) -> String {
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
    agents::owned_routine(&liquid, "Owned", "Read.").await;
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

#[tokio::test(flavor = "multi_thread")]
async fn liquid_offline_pause_is_undoable_after_recreation() {
    let (_dir, repo, home) = fixture();
    let (service, host) = start_service(&home).await;
    let host = host.for_liquid();
    let created = host.agent_create(news_bot(&repo)).await.unwrap();
    let thread = host
        .project(&repo)
        .await
        .unwrap()
        .open(&created.thread)
        .await
        .unwrap();
    wait(&thread, completed(1)).await;
    super::agents::owned_routine(&host, "owned", "Read.").await;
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
    super::agents::owned_routine(&host, "owned", "Read.").await;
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
    let agent = host.agent_create(news_bot(&repo)).await.unwrap();
    let thread = host.project(&repo).await.unwrap();
    let thread = thread.open(&agent.thread).await.unwrap();
    wait(&thread, completed(1)).await;
    let store = store(&home, ".");
    if let Some((kind, held)) = change {
        agents::owned_routine(&host, "one", "Read.").await;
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

pub(super) fn requested(id: &str) -> NewRoutine {
    NewRoutine {
        id: Some(id.into()),
        ..every_hour("Asked", "Read the news.")
    }
}

pub(super) async fn asked(
    host: &remote::Host,
    thread: &str,
    routine: NewRoutine,
) -> Result<RoutineStanding, String> {
    let _ = host
        .agent_routine_prepare(routine.id.as_deref().unwrap())
        .await;
    host.agent_routine_request(thread, routine).await
}

#[tokio::test(flavor = "multi_thread")]
async fn a_requested_routine_that_moved_with_its_agent_is_not_told_as_removed() {
    let dir = tempdir::Dir::new();
    let (link, thread) = departing_bot(dir.path()).await;
    let (a, b) = (&link.a.1, &link.b.1);
    let liquid = a.clone().for_liquid();
    asked(&liquid, thread.id(), requested("asked"))
        .await
        .unwrap();
    let id = depart(&link, &thread).await;
    moved_once(a, b, &id).await;
    assert_eq!(routines(b).await, ["Asked"]);
    for _ in 0..2 {
        let told = liquid.agent_routine_withdraw("asked").await.unwrap();
        assert_eq!(told, RoutineStanding::Moved);
        let told = liquid.agent_routine_leave("asked").await.unwrap();
        assert_eq!(told, RoutineStanding::Moved);
    }
    assert_eq!(routines(b).await, ["Asked"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_requested_routine_is_never_told_as_removed_while_its_agent_gets_another_thread() {
    let (_dir, repo, home) = fixture();
    let (_service, host) = start_service(&home).await;
    let created = host.agent_create(news_bot(&repo)).await.unwrap();
    let project = host.project(&repo).await.unwrap();
    opened(&project, &created.thread).await;
    let liquid = host.clone().for_liquid();
    asked(&liquid, &created.thread, requested("asked"))
        .await
        .unwrap();
    delete(&project, &created.thread).await;
    let told = settle("the routine is there again", async || {
        let told = liquid.agent_routine_withdraw("asked").await.unwrap();
        assert!(
            !matches!(told, RoutineStanding::Removed | RoutineStanding::Withdrawn),
            "{told:?}"
        );
        (told != RoutineStanding::Unknown).then_some(told)
    })
    .await;
    assert_eq!(routines(&host).await, ["Asked"]);
    assert_eq!(told, RoutineStanding::Unchanged);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_routine_is_requested_by_liquid_for_a_current_thread_only() {
    let (_dir, repo, home) = fixture();
    let (_service, host) = start_service(&home).await;
    let created = host.agent_create(news_bot(&repo)).await.unwrap();
    let project = host.project(&repo).await.unwrap();
    opened(&project, &created.thread).await;
    let liquid = host.clone().for_liquid();
    let ask = |thread: &str| {
        let thread = thread.to_owned();
        let liquid = liquid.clone();
        async move { asked(&liquid, &thread, requested("asked")).await }
    };
    let direct = asked(&host, &created.thread, requested("asked"));
    assert!(direct.await.is_err());
    assert!(ask("another-thread").await.is_err());
    assert_eq!(
        liquid.agent_routine_standing("asked").await,
        Ok(RoutineStanding::Absent)
    );
    ask(&created.thread).await.unwrap();
    assert!(ask(&created.thread).await.is_err(), "it is there already");
    assert_eq!(
        liquid.agent_routine_standing("asked").await,
        Ok(RoutineStanding::Unchanged)
    );
    store(&home, ".")
        .execute_batch("ALTER TABLE routine RENAME TO kept")
        .unwrap();
    assert!(liquid.agent_routine_withdraw("asked").await.is_err());
    store(&home, ".")
        .execute_batch("ALTER TABLE kept RENAME TO routine")
        .unwrap();
    assert_eq!(routines(&host).await, ["Asked"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_requested_routine_is_announced_once_it_is_liquids_even_if_the_next_read_fails() {
    let (_dir, repo, home) = fixture();
    let (_service, host) = start_service(&home).await;
    let created = host.agent_create(news_bot(&repo)).await.unwrap();
    let project = host.project(&repo).await.unwrap();
    opened(&project, &created.thread).await;
    let liquid = host.clone().for_liquid();
    let store = store(&home, ".");
    store
        .execute_batch(
            "CREATE TRIGGER unreadable AFTER UPDATE ON routine WHEN NEW.state = 'here'
             BEGIN UPDATE agent_profile SET seen_routines = 'unreadable'; END;",
        )
        .unwrap();
    let mut announced = host.agent_announcements().await.unwrap();
    let quiet = Duration::from_secs(2);
    while let Ok(told) = tokio::time::timeout(quiet, announced.recv()).await {
        assert_eq!(told, Ok(Some(())));
    }
    let told = asked(&liquid, &created.thread, requested("asked")).await;
    assert!(told.is_err(), "the read after the creation fails: {told:?}");
    let owned: u32 = store
        .query_row(
            "SELECT count(*) FROM routine WHERE id = 'asked' AND manager = 'liquid'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(owned, 1);
    tokio::time::timeout(Duration::from_secs(10), announced.recv())
        .await
        .expect("Liquid hears that the routine is its own")
        .unwrap()
        .expect("the announcements stay open");
}

#[tokio::test(flavor = "multi_thread")]
async fn liquids_task_list_answers_while_t3_owes_an_add_its_answer() {
    let (_dir, repo, home) = fixture();
    let (_service, host) = start_service(&home).await;
    let created = host.agent_create(news_bot(&repo)).await.unwrap();
    let project = host.project(&repo).await.unwrap();
    opened(&project, &created.thread).await;
    let liquid = host.clone().for_liquid();
    asked(&liquid, &created.thread, requested("before"))
        .await
        .unwrap();
    let ids = |tasks: Vec<ScheduledTask>| -> Vec<String> {
        tasks.into_iter().map(|task| task.automation.id).collect()
    };
    let mut open = liquid.watch_scheduled_tasks().await.unwrap();
    assert_eq!(ids(open.current().tasks), ["before"]);
    let (release, held) = tokio::sync::oneshot::channel();
    mutation::lose("owed", Loss::AnswerHeld(held));
    let add = tokio::spawn({
        let (liquid, thread) = (liquid.clone(), created.thread.clone());
        async move { asked(&liquid, &thread, requested("owed")).await }
    });
    let made = settle("the routine in T3", async || {
        let tasks = t3_tasks(&home).await;
        tasks.into_iter().find(|task| task["id"] == "owed")
    })
    .await;
    t3_call(&home, "scheduledTasks.delete", json!({"id": "before"})).await;
    let bound = Duration::from_secs(10);
    let seen = tokio::time::timeout(bound, async {
        while !open.current().tasks.is_empty() {
            let shown = ids(open.changed().await.expect("the list stays open").tasks);
            assert!(!shown.contains(&"owed".into()), "it is not Liquid's yet");
        }
    })
    .await;
    let late = tokio::time::timeout(bound, liquid.watch_scheduled_tasks()).await;
    release.send(()).unwrap();
    assert_eq!(add.await.unwrap(), Ok(RoutineStanding::Unchanged));
    let landed = async |list: &mut Watch<ScheduledTasks>| {
        while ids(list.current().tasks) != ["owed"] {
            list.changed().await.expect("the list stays open");
        }
    };
    tokio::time::timeout(bound, landed(&mut open))
        .await
        .expect("an open list shows the routine once it is Liquid's");
    let tasks = t3_tasks(&home).await;
    assert_eq!(tasks.len(), 1, "it is made once");
    assert_eq!(tasks[0]["createdAt"], made["createdAt"]);
    assert!(seen.is_ok(), "an open list waited for the owed answer");
    let mut late = late
        .expect("a new list waited for the owed answer")
        .unwrap();
    tokio::time::timeout(bound, landed(&mut late))
        .await
        .expect("a list opened meanwhile shows it as well");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_requested_routine_counts_as_unchanged_only_with_all_its_settings_and_its_origin() {
    let (_dir, repo, home) = fixture();
    let (_service, host) = start_service(&home).await;
    let created = host.agent_create(news_bot(&repo)).await.unwrap();
    let project = host.project(&repo).await.unwrap();
    opened(&project, &created.thread).await;
    let liquid = host.clone().for_liquid();
    asked(&liquid, &created.thread, requested("asked"))
        .await
        .unwrap();
    let original = t3_tasks(&home).await.remove(0);
    let told = async || liquid.agent_routine_withdraw("asked").await.unwrap();
    assert_eq!(told().await, RoutineStanding::Unchanged);
    for (key, value) in [
        ("enabled", json!(false)),
        ("title", json!("Other")),
        ("prompt", json!("Other")),
        (
            "schedule",
            json!({"type": "interval", "everyMs": 7_200_000}),
        ),
        ("sendMode", json!("auto")),
        ("runtimeMode", json!("approval-required")),
        ("threadMode", json!("new_thread")),
        ("threadMode", json!("fresh_session")),
        ("gateScript", json!("true")),
    ] {
        let mut edited = original.clone();
        edited[key] = value;
        t3_call(&home, "scheduledTasks.upsert", edited).await;
        let edited = t3_tasks(&home).await;
        assert_ne!(edited[0][key], original[key], "{key}");
        assert_eq!(told().await, RoutineStanding::Changed, "{key}");
        assert_eq!(t3_tasks(&home).await, edited, "{key}");
        let mut before = original.clone();
        before["gateScript"] = json!(null);
        t3_call(&home, "scheduledTasks.upsert", before).await;
        assert_eq!(told().await, RoutineStanding::Unchanged, "{key}");
    }
    t3_call(&home, "scheduledTasks.delete", json!({"id": "asked"})).await;
    t3_call(&home, "scheduledTasks.upsert", original).await;
    assert_eq!(told().await, RoutineStanding::Unproven, "a replacement");
    assert_eq!(t3_tasks(&home).await.len(), 1);
    t3_call(&home, "scheduledTasks.delete", json!({"id": "asked"})).await;
    let again = liquid.agent_routine_add("news-bot", requested("asked"));
    again.await.unwrap();
    assert_eq!(told().await, RoutineStanding::Unproven, "one Liquid made");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_replacement_that_moves_is_not_told_as_the_requested_routine() {
    let dir = tempdir::Dir::new();
    let (link, thread) = departing_bot(dir.path()).await;
    let (home, there) = (dir.path().join("a"), dir.path().join("b"));
    let liquid = link.a.1.clone().for_liquid();
    let ask = asked(&liquid, thread.id(), requested("asked"));
    assert_eq!(ask.await, Ok(RoutineStanding::Unchanged));
    let original = t3_tasks(&home).await.remove(0);
    t3_call(&home, "scheduledTasks.delete", json!({"id": "asked"})).await;
    let replacement = NewRoutine {
        id: Some("asked".into()),
        ..every_hour("Replacement", "Read the replacement.")
    };
    liquid
        .agent_routine_add("news-bot", replacement)
        .await
        .unwrap();
    let live = t3_tasks(&home).await;
    assert_eq!(live.len(), 1);
    assert_eq!(live[0]["id"], original["id"]);
    assert_ne!(live[0]["createdAt"], original["createdAt"]);
    let id = depart(&link, &thread).await;
    moved_once(&link.a.1, &link.b.1, &id).await;
    let arrived = t3_tasks(&there).await;
    assert_eq!(arrived.len(), 1, "only the replacement moves");
    assert_eq!(arrived[0]["title"], "Replacement");
    assert_eq!(arrived[0]["prompt"], "Read the replacement.");
    assert_eq!(t3_tasks(&home).await[0]["enabled"], false);
    let told = liquid.agent_routine_standing("asked").await;
    assert_eq!(told, Ok(RoutineStanding::Unproven));
    drop((thread, liquid));
    let Hosts {
        a: (service, host), ..
    } = link;
    drop(host);
    service.stop().await;
    let (_service, host) = start_service(&home).await;
    let told = host.for_liquid().agent_routine_standing("asked").await;
    assert_eq!(told, Ok(RoutineStanding::Unproven));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_task_from_t3_that_took_the_id_of_a_requested_routine_stays_when_its_agent_moves() {
    let dir = tempdir::Dir::new();
    let (link, thread) = departing_bot(dir.path()).await;
    let (home, there) = (dir.path().join("a"), dir.path().join("b"));
    let liquid = link.a.1.clone().for_liquid();
    let ask = asked(&liquid, thread.id(), requested("asked"));
    assert_eq!(ask.await, Ok(RoutineStanding::Unchanged));
    let original = t3_tasks(&home).await.remove(0);
    t3_call(&home, "scheduledTasks.delete", json!({"id": "asked"})).await;
    let mut direct = original.clone();
    direct["title"] = json!("Direct");
    t3_call(&home, "scheduledTasks.upsert", direct).await;
    let live = t3_tasks(&home).await;
    assert_eq!(live.len(), 1);
    assert_eq!(live[0]["id"], original["id"]);
    assert_ne!(live[0]["createdAt"], original["createdAt"]);
    let id = depart(&link, &thread).await;
    moved_once(&link.a.1, &link.b.1, &id).await;
    assert!(t3_tasks(&there).await.is_empty(), "it never leaves");
    let kept = t3_tasks(&home).await;
    assert_eq!(kept.len(), 1);
    for key in ["id", "createdAt", "title", "prompt", "enabled", "threadId"] {
        assert_eq!(kept[0][key], live[0][key], "{key}");
    }
    for told in [
        liquid.agent_routine_standing("asked").await,
        liquid.agent_routine_withdraw("asked").await,
    ] {
        assert_eq!(told, Ok(RoutineStanding::Unproven));
    }
    assert_eq!(t3_tasks(&home).await, kept);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_requested_one_time_routine_with_an_offset_is_told_as_unchanged() {
    let (_dir, repo, home) = fixture();
    let (_service, host) = start_service(&home).await;
    let created = host.agent_create(news_bot(&repo)).await.unwrap();
    let project = host.project(&repo).await.unwrap();
    opened(&project, &created.thread).await;
    let liquid = host.clone().for_liquid();
    let mut once = requested("asked");
    once.schedule = Schedule {
        kind: ScheduleKind::Once,
        every_ms: None,
        run_at: Some("2999-01-01T07:30:00+01:00".into()),
        ..once.schedule
    };
    let done = asked(&liquid, &created.thread, once);
    done.await.unwrap();
    assert_eq!(
        liquid.agent_routine_standing("asked").await,
        Ok(RoutineStanding::Unchanged)
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn the_record_of_a_requested_routine_holds_no_text_of_it() {
    let (_dir, repo, home) = fixture();
    let (_service, host) = start_service(&home).await;
    let created = host.agent_create(news_bot(&repo)).await.unwrap();
    let project = host.project(&repo).await.unwrap();
    opened(&project, &created.thread).await;
    let liquid = host.clone().for_liquid();
    let done = asked(&liquid, &created.thread, requested("asked"));
    done.await.unwrap();
    let db = store(&home, ".");
    let mut rows = db.prepare("SELECT * FROM routine").unwrap();
    let columns = rows.column_count();
    let mut rows = rows.query([]).unwrap();
    let row = rows.next().unwrap().expect("one record");
    for at in 0..columns {
        let held = format!("{:?}", row.get_ref(at).unwrap());
        let read = match row.get_ref(at).unwrap() {
            rusqlite::types::ValueRef::Text(text) => String::from_utf8_lossy(text).into_owned(),
            _ => held,
        };
        assert!(!read.contains("Read the news."), "{read}");
        assert!(!read.contains("Asked"), "{read}");
    }
}

fn recorded(home: &Path, id: &str) -> (String, serde_json::Value) {
    let sql = "SELECT state, instance FROM routine WHERE id = ?1";
    let (state, instance): (String, String) = store(home, ".")
        .query_row(sql, [id], |row| Ok((row.get(0)?, row.get(1)?)))
        .unwrap();
    (state, serde_json::from_str(&instance).unwrap())
}

#[tokio::test(flavor = "multi_thread")]
async fn an_unanswered_creation_is_settled_only_after_the_very_t3_that_got_it_ended() {
    let (_dir, repo, home) = fixture();
    let (service, host) = start_service(&home).await;
    let created = host.agent_create(news_bot(&repo)).await.unwrap();
    let project = host.project(&repo).await.unwrap();
    opened(&project, &created.thread).await;
    let liquid = host.clone().for_liquid();
    mutation::lose("asked", Loss::Call);
    let ask = asked(&liquid, &created.thread, requested("asked"));
    assert!(ask.await.is_err());
    let (state, received) = recorded(&home, "asked");
    assert_eq!(state, "sent");
    let runtime = home.join("t3/userdata/server-runtime.json");
    let runtime: serde_json::Value =
        serde_json::from_slice(&std::fs::read(runtime).unwrap()).unwrap();
    assert_eq!(received["pid"], runtime["pid"], "the T3 that serves");
    for told in [
        liquid.agent_routine_standing("asked").await,
        liquid.agent_routine_withdraw("asked").await,
        liquid.agent_routine_leave("asked").await,
    ] {
        assert_eq!(told, Ok(RoutineStanding::Unknown));
    }
    drop((project, host, liquid));
    service.stop().await;

    let (_service, host) = start_service(&home).await;
    let liquid = host.clone().for_liquid();
    let note = home.join("t3/t3-process.json");
    let now = std::fs::read_to_string(&note).unwrap();
    let received = received.to_string();
    let set = |instance: Option<&str>| {
        let sql = "UPDATE routine SET instance = ?1 WHERE id = 'asked'";
        assert_eq!(store(&home, ".").execute(sql, [instance]).unwrap(), 1);
    };
    for unproven in [Some(&*now), Some("unreadable"), None] {
        set(unproven);
        let told = liquid.agent_routine_withdraw("asked").await;
        assert_eq!(told, Ok(RoutineStanding::Unknown), "{unproven:?}");
        let again = asked(&liquid, &created.thread, requested("asked"));
        assert!(again.await.is_err(), "{unproven:?}");
    }
    set(Some(&received));
    std::fs::remove_file(&note).unwrap();
    assert_eq!(
        liquid.agent_routine_withdraw("asked").await,
        Ok(RoutineStanding::Unknown),
        "the T3 that lists is not identified"
    );
    let other = asked(&liquid, &created.thread, requested("other"));
    let refused = other.await.unwrap_err();
    assert!(refused.contains("identify"), "{refused}");
    std::fs::write(&note, &now).unwrap();
    assert!(t3_tasks(&home).await.is_empty());
    assert_eq!(
        liquid.agent_routine_standing("asked").await,
        Ok(RoutineStanding::Untraced)
    );
}

async fn runs_of(host: &remote::Host, repo: &Path, thread: &str, prompt: &str) -> usize {
    let thread = host.project(repo).await.unwrap().open(thread).await;
    let turns = thread.unwrap().snapshot().await.unwrap().turns;
    let prompts = turns.iter().map(|turn| turn.prompt.matches(prompt).count());
    prompts.sum()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_requested_routine_that_ran_or_was_removed_after_a_lost_answer_is_never_sent_again() {
    let (_dir, repo, home) = fixture();
    let (service, host) = start_service(&home).await;
    let created = host.agent_create(news_bot(&repo)).await.unwrap();
    let project = host.project(&repo).await.unwrap();
    opened(&project, &created.thread).await;
    let liquid = host.clone().for_liquid();
    let soon = jiff::Timestamp::now() + jiff::SignedDuration::from_secs(8);
    let once = |id: &str| NewRoutine {
        prompt: format!("Run {id} once."),
        schedule: Schedule {
            kind: ScheduleKind::Once,
            every_ms: None,
            run_at: Some(soon.to_string()),
            ..requested(id).schedule
        },
        ..requested(id)
    };
    mutation::lose("ran", Loss::Answer);
    mutation::lose("removed", Loss::Answer);
    mutation::lose("never", Loss::Call);
    let ask = |routine| asked(&liquid, &created.thread, routine);
    ask(once("answered")).await.unwrap();
    for lost in [once("ran"), requested("removed"), requested("never")] {
        assert!(ask(lost).await.is_err());
    }
    let mut landed: Vec<_> = t3_tasks(&home).await;
    landed.sort_by_key(|task| task["id"].to_string());
    let landed: Vec<_> = landed.iter().map(|task| &task["id"]).collect();
    assert_eq!(landed, ["answered", "ran", "removed"]);
    assert_eq!(
        liquid.agent_routine_standing("ran").await,
        Ok(RoutineStanding::Unproven)
    );
    t3_call(&home, "scheduledTasks.delete", json!({"id": "removed"})).await;
    settle(
        "both one-time routines ran and T3 removed them",
        async || t3_tasks(&home).await.is_empty().then_some(()),
    )
    .await;
    let once_each = async |host: &remote::Host| {
        for id in ["answered", "ran"] {
            let prompt = format!("Run {id} once.");
            assert_eq!(runs_of(host, &repo, &created.thread, &prompt).await, 1);
        }
    };
    once_each(&host).await;

    let refuses = async |host: &remote::Host, lost: RoutineStanding| {
        let liquid = host.clone().for_liquid();
        for (id, stands) in [
            ("answered", RoutineStanding::Removed),
            ("ran", lost),
            ("removed", lost),
            ("never", lost),
        ] {
            assert_eq!(liquid.agent_routine_standing(id).await, Ok(stands), "{id}");
            let again = asked(&liquid, &created.thread, requested(id));
            assert!(again.await.is_err(), "{id}");
        }
        assert!(t3_tasks(&home).await.is_empty());
        once_each(host).await;
    };
    let again = remote::Host::connect(&home, "again").await.unwrap();
    refuses(&again, RoutineStanding::Unknown).await;
    drop((again, project, liquid, host));
    service.stop().await;

    let (service, host) = start_service(&home).await;
    refuses(&host, RoutineStanding::Untraced).await;
    let liquid = host.clone().for_liquid();
    assert_eq!(
        liquid.agent_routine_leave("ran").await,
        Ok(RoutineStanding::Untraced)
    );
    assert_eq!(
        liquid.agent_routine_withdraw("never").await,
        Ok(RoutineStanding::Withdrawn)
    );
    drop((liquid, host));
    service.stop().await;
    let (_service, host) = start_service(&home).await;
    let liquid = host.clone().for_liquid();
    for id in ["answered", "ran", "removed", "never"] {
        let again = asked(&liquid, &created.thread, requested(id));
        assert!(again.await.is_err(), "{id}");
    }
    assert!(t3_tasks(&home).await.is_empty());
    once_each(&host).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_requested_routine_that_ran_before_t3_failed_is_never_sent_again() {
    let (_dir, repo, home) = fixture();
    let (_service, host) = start_service(&home).await;
    let created = host.agent_create(news_bot(&repo)).await.unwrap();
    let project = host.project(&repo).await.unwrap();
    opened(&project, &created.thread).await;
    let liquid = host.clone().for_liquid();
    let (fail, until) = tokio::sync::oneshot::channel();
    mutation::lose("asked", Loss::AnswerFailure(until));
    let soon = jiff::Timestamp::now() + jiff::SignedDuration::from_secs(5);
    let once = NewRoutine {
        prompt: "Run it once.".into(),
        schedule: Schedule {
            kind: ScheduleKind::Once,
            every_ms: None,
            run_at: Some(soon.to_string()),
            ..requested("asked").schedule
        },
        ..requested("asked")
    };
    let ran = async {
        settle("T3 has it", async || {
            (t3_tasks(&home).await.len() == 1).then_some(())
        })
        .await;
        settle("it ran and T3 removed it", async || {
            t3_tasks(&home).await.is_empty().then_some(())
        })
        .await;
        fail.send(()).unwrap();
    };
    let (failed, ()) = tokio::join!(asked(&liquid, &created.thread, once), ran);
    assert!(failed.unwrap_err().contains("T3 failed"));
    assert_eq!(
        liquid.agent_routine_standing("asked").await,
        Ok(RoutineStanding::Unknown)
    );
    let again = asked(&liquid, &created.thread, requested("asked")).await;
    assert!(again.is_err());
    assert!(t3_tasks(&home).await.is_empty());
    let runs = runs_of(&host, &repo, &created.thread, "Run it once.").await;
    assert_eq!(runs, 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_failure_with_an_empty_list_never_allows_a_second_creation() {
    let (_dir, repo, home) = fixture();
    let (service, host) = start_service(&home).await;
    let created = host.agent_create(news_bot(&repo)).await.unwrap();
    let project = host.project(&repo).await.unwrap();
    opened(&project, &created.thread).await;
    let liquid = host.clone().for_liquid();
    for id in ["late", "never"] {
        mutation::lose(id, Loss::CallFailure);
        let failed = asked(&liquid, &created.thread, requested(id)).await;
        assert!(failed.unwrap_err().contains("T3 failed"));
        assert!(t3_tasks(&home).await.is_empty());
        assert_eq!(
            liquid.agent_routine_standing(id).await,
            Ok(RoutineStanding::Unknown)
        );
        let again = asked(&liquid, &created.thread, requested(id)).await;
        assert!(again.is_err(), "{id}");
        assert!(t3_tasks(&home).await.is_empty(), "{id}");
    }
    let landed = host.agent_routine_add("news-bot", requested("late"));
    landed.await.unwrap();
    let there = t3_tasks(&home).await;
    drop((project, host, liquid));
    service.stop().await;

    let (_service, host) = start_service(&home).await;
    let liquid = host.clone().for_liquid();
    for (id, stands) in [
        ("late", RoutineStanding::Unproven),
        ("never", RoutineStanding::Untraced),
    ] {
        assert_eq!(liquid.agent_routine_standing(id).await, Ok(stands));
        let again = asked(&liquid, &created.thread, requested(id)).await;
        assert!(again.is_err(), "{id}");
    }
    assert_eq!(t3_tasks(&home).await, there);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_request_refused_before_t3_was_asked_can_be_tried_again() {
    let (_dir, repo, home) = fixture();
    let (_service, host) = start_service(&home).await;
    let created = host.agent_create(news_bot(&repo)).await.unwrap();
    let project = host.project(&repo).await.unwrap();
    opened(&project, &created.thread).await;
    let liquid = host.clone().for_liquid();
    let refused = asked(&liquid, "another-thread", requested("asked")).await;
    assert!(refused.is_err());
    assert_eq!(
        liquid.agent_routine_standing("asked").await,
        Ok(RoutineStanding::Absent)
    );
    let state: String = store(&home, ".")
        .query_row("SELECT state FROM routine", [], |row| row.get(0))
        .unwrap();
    assert_eq!(state, "prepared", "T3 was not asked");
    let retried = asked(&liquid, &created.thread, requested("asked")).await;
    retried.unwrap();
    assert_eq!(t3_tasks(&home).await.len(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn two_clients_with_the_same_request_create_one_routine() {
    let (_dir, repo, home) = fixture();
    let (_service, host) = start_service(&home).await;
    let created = host.agent_create(news_bot(&repo)).await.unwrap();
    let project = host.project(&repo).await.unwrap();
    opened(&project, &created.thread).await;
    let first = host.clone().for_liquid();
    let second = remote::Host::connect(&home, "second").await.unwrap();
    let second = second.for_liquid();
    for id in ["one", "two", "three"] {
        let (one, other) = tokio::join!(
            asked(&first, &created.thread, requested(id)),
            asked(&second, &created.thread, requested(id))
        );
        assert!(one.is_ok() != other.is_ok(), "{one:?} {other:?}");
    }
    let unprepared = first.agent_routine_request(&created.thread, requested("four"));
    let refused = unprepared.await.unwrap_err();
    assert!(refused.contains("no record"), "{refused}");
    assert_eq!(t3_tasks(&home).await.len(), 3);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_prepared_request_left_as_it_is_never_reaches_t3() {
    let (_dir, repo, home) = fixture();
    let (_service, host) = start_service(&home).await;
    let created = host.agent_create(news_bot(&repo)).await.unwrap();
    let project = host.project(&repo).await.unwrap();
    opened(&project, &created.thread).await;
    let liquid = host.clone().for_liquid();
    liquid.agent_routine_prepare("asked").await.unwrap();
    assert_eq!(
        liquid.agent_routine_standing("asked").await,
        Ok(RoutineStanding::Unknown)
    );
    let direct = host.agent_routine_add("news-bot", requested("asked"));
    direct.await.unwrap();
    assert_eq!(
        liquid.agent_routine_leave("asked").await,
        Ok(RoutineStanding::Unproven)
    );
    t3_call(&home, "scheduledTasks.delete", json!({"id": "asked"})).await;
    for told in [
        liquid.agent_routine_standing("asked").await,
        liquid.agent_routine_withdraw("asked").await,
        liquid.agent_routine_leave("asked").await,
    ] {
        assert_eq!(told, Ok(RoutineStanding::Kept));
    }
    let late = liquid.agent_routine_request(&created.thread, requested("asked"));
    assert!(late.await.is_err());
    assert!(t3_tasks(&home).await.is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_missing_routine_of_an_agent_that_still_switches_is_not_told_as_removed() {
    let (_dir, repo, home) = fixture();
    let (_service, host) = start_service(&home).await;
    let created = host.agent_create(news_bot(&repo)).await.unwrap();
    let project = host.project(&repo).await.unwrap();
    opened(&project, &created.thread).await;
    let liquid = host.clone().for_liquid();
    asked(&liquid, &created.thread, requested("asked"))
        .await
        .unwrap();
    let switching = |previous: Option<&str>| {
        let sql = "UPDATE agent_profile SET previous = ?1";
        assert_eq!(store(&home, ".").execute(sql, [previous]).unwrap(), 1);
    };
    switching(Some("an-earlier-thread"));
    t3_call(&home, "scheduledTasks.delete", json!({"id": "asked"})).await;
    let told = liquid.agent_routine_withdraw("asked").await;
    assert_eq!(told, Ok(RoutineStanding::Unknown));
    switching(None);
    let told = liquid.agent_routine_withdraw("asked").await;
    assert_eq!(told, Ok(RoutineStanding::Removed));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_move_takes_along_only_the_requested_routines_it_carried() {
    let dir = tempdir::Dir::new();
    let (link, thread) = departing_bot(dir.path()).await;
    let (a, b) = (&link.a.1, &link.b.1);
    let liquid = a.clone().for_liquid();
    for id in ["carried", "deleted"] {
        let ask = asked(&liquid, thread.id(), requested(id));
        ask.await.unwrap();
    }
    let gone = json!({"id": "deleted"});
    t3_call(&dir.path().join("a"), "scheduledTasks.delete", gone).await;
    let id = depart(&link, &thread).await;
    moved_once(a, b, &id).await;
    for (id, stands) in [
        ("carried", RoutineStanding::Moved),
        ("deleted", RoutineStanding::Removed),
    ] {
        assert_eq!(liquid.agent_routine_standing(id).await, Ok(stands), "{id}");
    }
    assert_eq!(routines(b).await, ["Asked"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_requested_routine_is_told_as_moved_only_once_its_arrival_is_confirmed() {
    let dir = tempdir::Dir::new();
    let (link, thread) = departing_bot(dir.path()).await;
    let a = &link.a.1;
    let home = dir.path().join("a");
    let liquid = a.clone().for_liquid();
    let ask = asked(&liquid, thread.id(), requested("asked"));
    ask.await.unwrap();
    let address = move_lost_once(dir.path(), &link, &thread, true, true).await;
    t3_call(&home, "scheduledTasks.delete", json!({"id": "asked"})).await;
    for told in [
        liquid.agent_routine_standing("asked").await,
        liquid.agent_routine_withdraw("asked").await,
        liquid.agent_routine_leave("asked").await,
    ] {
        assert_eq!(told, Ok(RoutineStanding::Unknown));
    }
    point_at(dir.path(), &address);
    let project = a.project(&dir.path().join("repo-a")).await.unwrap();
    delete(&project, thread.id()).await;
    left(a).await;
    let told = liquid.agent_routine_standing("asked").await;
    assert_eq!(told, Ok(RoutineStanding::Moved));
}

async fn stays_untraced(liquid: &remote::Host) {
    for told in [
        liquid.agent_routine_standing("asked").await,
        liquid.agent_routine_withdraw("asked").await,
        liquid.agent_routine_leave("asked").await,
        liquid.agent_routine_standing("asked").await,
    ] {
        assert_eq!(told, Ok(RoutineStanding::Untraced));
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_request_for_a_webhook_is_refused_before_anything_is_stored_or_sent() {
    let (_dir, repo, home) = fixture();
    let (_service, host) = start_service(&home).await;
    let created = host.agent_create(news_bot(&repo)).await.unwrap();
    let project = host.project(&repo).await.unwrap();
    opened(&project, &created.thread).await;
    let liquid = host.clone().for_liquid();
    let webhook = |id: &str| {
        let mut routine = requested(id);
        routine.schedule.kind = ScheduleKind::Webhook;
        routine.schedule.every_ms = None;
        routine
    };
    let refused = asked(&liquid, &created.thread, webhook("asked")).await;
    assert!(refused.unwrap_err().contains("set times"));
    assert!(t3_tasks(&home).await.is_empty());
    assert_eq!(
        liquid.agent_routine_standing("asked").await,
        Ok(RoutineStanding::Absent)
    );
    let timed = asked(&liquid, &created.thread, requested("asked")).await;
    assert_eq!(timed, Ok(RoutineStanding::Unchanged));
    let ordinary = liquid.agent_routine_add("news-bot", webhook("ordinary"));
    ordinary.await.unwrap();
    assert_eq!(t3_tasks(&home).await.len(), 2);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_routine_that_may_have_arrived_elsewhere_is_not_told_as_removed_or_declined() {
    let dir = tempdir::Dir::new();
    let (link, thread) = departing_bot(dir.path()).await;
    let a = &link.a.1;
    let liquid = a.clone().for_liquid();
    let ask = asked(&liquid, thread.id(), requested("asked"));
    ask.await.unwrap();
    move_lost_once(dir.path(), &link, &thread, true, true).await;
    let before = a.agents().await.unwrap().remove(0);
    let silent = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let silent = format!("ws://{}", silent.local_addr().unwrap());
    point_at(dir.path(), &silent);
    let project = a.project(&dir.path().join("repo-a")).await.unwrap();
    delete(&project, thread.id()).await;
    replaced(a, &before).await;
    let gone = json!({"id": "asked"});
    t3_call(&dir.path().join("a"), "scheduledTasks.delete", gone).await;
    stays_untraced(&liquid).await;
    a.agent_remove("news-bot").await.unwrap();
    stays_untraced(&liquid).await;
    drop((project, thread, liquid));
    let Hosts {
        a: (service, host), ..
    } = link;
    drop(host);
    service.stop().await;
    let (_service, host) = start_service(&dir.path().join("a")).await;
    stays_untraced(&host.for_liquid()).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_one_time_routine_whose_time_passed_on_the_way_arrives_switched_off() {
    let dir = tempdir::Dir::new();
    let (link, thread) = departing_bot(dir.path()).await;
    let (a, b) = (&link.a.1, &link.b.1);
    let liquid = a.clone().for_liquid();
    let once = NewRoutine {
        id: Some("asked".into()),
        ..once_in("Asked", 20)
    };
    let at = once.schedule.run_at.clone().unwrap();
    asked(&liquid, thread.id(), once).await.unwrap();
    let (unreachable, address, id) = waiting_to_leave(dir.path(), &link, &thread).await;
    let project = a.project(&dir.path().join("repo-a")).await.unwrap();
    delete(&project, thread.id()).await;
    assert!(seconds_from_now(0) < at, "it has not run yet");
    settle("the time of the routine passes", async || {
        (seconds_from_now(0) > at).then_some(())
    })
    .await;
    drop(unreachable);
    point_at(dir.path(), &address);
    moved_once(a, b, &id).await;
    are(b, &[("Asked", false)]).await;
    assert_refused(start_all(b).await, "Asked was not started");
    are(b, &[("Asked", false)]).await;
    let told = liquid.agent_routine_standing("asked").await;
    assert_eq!(told, Ok(RoutineStanding::Moved));
}

#[tokio::test(flavor = "multi_thread")]
async fn an_identified_connection_never_reaches_another_host() {
    let (one, other) = (fixture(), fixture());
    let (first, host) = start_service(&one.2).await;
    let (_second, there) = start_service(&other.2).await;
    let liquid = host.clone().for_liquid();
    let (here, held) = liquid.identified().await.unwrap();
    assert_eq!(here, host.environment_id().await.unwrap());
    held.agent_routine_prepare("asked").await.unwrap();
    first.stop().await;
    let file = |home: &Path| home.join("connection.json");
    std::fs::copy(file(&other.2), file(&one.2)).unwrap();
    let elsewhere = there.environment_id().await.unwrap();
    assert_ne!(elsewhere, here);
    assert_eq!(liquid.identified().await.unwrap().0, elsewhere);
    assert!(held.agent_routine_prepare("asked").await.is_err());
    let ask = held.agent_routine_request("thread", requested("asked"));
    assert!(ask.await.is_err());
    assert!(held.agent_routine_withdraw("asked").await.is_err());
    let count = "SELECT count(*) FROM routine";
    let heard: i64 = store(&other.2, ".")
        .query_row(count, [], |row| row.get(0))
        .unwrap();
    assert_eq!(heard, 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_requested_routine_is_liquids_own_from_its_creation_to_the_removal_of_its_agent() {
    let (_dir, repo, home) = fixture();
    let (service, host) = start_service(&home).await;
    let liquid = host.for_liquid();
    let created = liquid.agent_create(news_bot(&repo)).await.unwrap();
    let project = liquid.project(&repo).await.unwrap();
    opened(&project, &created.thread).await;
    let ask = asked(&liquid, &created.thread, requested("asked")).await;
    assert_eq!(ask, Ok(RoutineStanding::Unchanged));
    let copy = t3_tasks(&home).await.remove(0);
    let mut outside = copy.clone();
    outside.as_object_mut().unwrap().remove("id");
    t3_call(&home, "scheduledTasks.upsert", outside).await;
    let arrived = liquid
        .agent_arrived_routines("news-bot", false)
        .await
        .unwrap();
    assert!(arrived.is_empty(), "it was made here");
    let made: i64 = store(&home, ".")
        .query_row(
            "SELECT count(*) FROM routine WHERE id = 'asked' AND created = ?1",
            [copy["createdAt"].as_str()],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(made, 1);

    let created_at = stamp_of(&liquid, "asked").await;
    liquid
        .agent_routine_remove("news-bot", "asked", &created_at)
        .await
        .unwrap();
    let insert = "INSERT INTO agent_change (agent, thread, kind, before, created_ms)
                  VALUES (?1, ?2, '\"RoutineRemoved\"', ?3, 1)";
    let store = store(&home, ".");
    let row = rusqlite::params![created.id, created.thread, copy.to_string()];
    store.execute(insert, row).unwrap();
    let change = store.last_insert_rowid();
    liquid.agent_undo("news-bot", change).await.unwrap();
    let again = t3_tasks(&home).await;
    let again: Vec<_> = again.iter().filter(|task| task["id"] == "asked").collect();
    assert_eq!(again.len(), 1);
    assert_ne!(again[0]["createdAt"], copy["createdAt"]);
    let told = liquid.agent_routine_standing("asked").await;
    assert_eq!(told, Ok(RoutineStanding::Unchanged));
    drop((project, liquid));
    service.stop().await;

    let (_service, host) = start_service(&home).await;
    let liquid = host.for_liquid();
    let told = liquid.agent_routine_standing("asked").await;
    assert_eq!(told, Ok(RoutineStanding::Unchanged));
    let ask = asked(&liquid, &created.thread, requested("asked")).await;
    assert!(ask.is_err(), "it is never made twice");
    liquid.agent_remove("news-bot").await.unwrap();
    let kept = t3_tasks(&home).await;
    assert_eq!(kept.len(), 1, "the routine from outside stays");
    assert_ne!(kept[0]["id"], "asked");
    let told = liquid.agent_routine_standing("asked").await;
    assert_eq!(told, Ok(RoutineStanding::Removed));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_requested_routine_moves_together_with_its_waiting_change() {
    let dir = tempdir::Dir::new();
    let (link, thread) = departing_bot(dir.path()).await;
    let home = dir.path().join("a");
    let liquid = link.a.1.clone().for_liquid();
    let ask = asked(&liquid, thread.id(), requested("asked")).await;
    assert_eq!(ask, Ok(RoutineStanding::Unchanged));
    let before = t3_tasks(&home).await.remove(0);
    let mut after = before.clone();
    after["prompt"] = json!("Read everything.");
    let kind = AgentChangeKind::RoutineChanged;
    super::handoff::hold(dir.path(), kind, Some(&before), Some(&after));
    let id = depart(&link, &thread).await;
    moved_once(&link.a.1, &link.b.1, &id).await;
    let waiting = link.b.1.agent_changes("news-bot").await.unwrap();
    assert_eq!(waiting.len(), 1);
    assert!(waiting[0].held && !waiting[0].undone && waiting[0].applies);
    assert_eq!(routines(&link.b.1).await, ["Asked"]);
    let there = link.b.1.clone().for_liquid();
    let arrived = there
        .agent_arrived_routines("news-bot", false)
        .await
        .unwrap();
    assert_eq!(arrived.len(), 1);
    assert_eq!(
        arrived[0].routine.id,
        t3_tasks(&dir.path().join("b")).await[0]["id"]
    );
    let told = liquid.agent_routine_withdraw("asked").await;
    assert_eq!(told, Ok(RoutineStanding::Moved));
    drop((thread, liquid));
    let Hosts {
        a: (service, host), ..
    } = link;
    drop(host);
    service.stop().await;
    let (_service, host) = start_service(&home).await;
    let told = host.for_liquid().agent_routine_standing("asked").await;
    assert_eq!(told, Ok(RoutineStanding::Moved));
    let kept: i64 = store(dir.path(), "a")
        .query_row("SELECT count(*) FROM agent_change", [], |row| row.get(0))
        .unwrap();
    assert_eq!(kept, 0, "the change left with the routine");
}

async fn after_a_restart(link: Hosts, home: &Path) -> (Service, remote::Host) {
    let Hosts {
        a: (service, host), ..
    } = link;
    drop(host);
    service.stop().await;
    start_service(home).await
}

#[tokio::test(flavor = "multi_thread")]
async fn a_request_without_an_answer_keeps_its_routine_here_when_its_agent_moves() {
    let dir = tempdir::Dir::new();
    let (link, thread) = departing_bot(dir.path()).await;
    let home = dir.path().join("a");
    let liquid = link.a.1.clone().for_liquid();
    mutation::lose("asked", Loss::Answer);
    let ask = asked(&liquid, thread.id(), requested("asked")).await;
    assert!(ask.is_err());
    let made = t3_tasks(&home).await;
    assert_eq!(made.len(), 1);
    let id = depart(&link, &thread).await;
    moved_once(&link.a.1, &link.b.1, &id).await;
    assert!(routines(&link.b.1).await.is_empty());
    let told = liquid.agent_routine_withdraw("asked").await;
    assert_eq!(told, Ok(RoutineStanding::Unproven));
    drop((thread, liquid));
    let (_service, host) = after_a_restart(link, &home).await;
    let told = host.for_liquid().agent_routine_withdraw("asked").await;
    assert_eq!(told, Ok(RoutineStanding::Unproven));
    assert_eq!(t3_tasks(&home).await[0]["createdAt"], made[0]["createdAt"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_requested_routine_given_to_another_agent_moves_with_that_agent() {
    let dir = tempdir::Dir::new();
    let (link, thread) = departing_bot(dir.path()).await;
    let home = dir.path().join("a");
    let desk = NewAgent {
        name: Some("desk".into()),
        ..news_bot(&dir.path().join("repo-a"))
    };
    let desk = link.a.1.agent_create(desk).await.unwrap();
    let project = link.a.1.project(&dir.path().join("repo-a")).await.unwrap();
    opened(&project, &desk.thread).await;
    let liquid = link.a.1.clone().for_liquid();
    let ask = asked(&liquid, &desk.thread, requested("asked")).await;
    assert_eq!(ask, Ok(RoutineStanding::Unchanged));
    let mut task = t3_tasks(&home).await.remove(0);
    let created = task["createdAt"].clone();
    task["threadId"] = json!(thread.id());
    t3_call(&home, "scheduledTasks.upsert", task).await;
    settle("the routine is with the other agent", async || {
        (routines(&link.a.1).await == ["Asked"]).then_some(())
    })
    .await;
    assert_eq!(t3_tasks(&home).await[0]["createdAt"], created);
    let id = depart(&link, &thread).await;
    settle("only the other agent leaves", async || {
        let agents = link.a.1.agents().await.ok()?;
        (agents.len() == 1 && agents[0].id == desk.id).then_some(())
    })
    .await;
    assert_eq!(link.b.1.agents().await.unwrap()[0].thread, id);
    assert_eq!(routines(&link.b.1).await, ["Asked"]);
    let told = liquid.agent_routine_withdraw("asked").await;
    assert_eq!(told, Ok(RoutineStanding::Moved));
    drop((thread, liquid, project));
    let (_service, host) = after_a_restart(link, &home).await;
    let told = host.for_liquid().agent_routine_withdraw("asked").await;
    assert_eq!(told, Ok(RoutineStanding::Moved));
}
