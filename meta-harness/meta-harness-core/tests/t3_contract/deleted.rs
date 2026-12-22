use super::handoff::{depart, departing_bot, moved_once, store};
use super::*;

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
    let fourth = replaced(&host, &third).await;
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

#[tokio::test(flavor = "multi_thread")]
async fn a_move_still_brings_the_agent_along_once_its_departed_thread_is_deleted() {
    let dir = tempdir::Dir::new();
    let (link, thread) = departing_bot(dir.path()).await;
    let a = &link.a.1;
    a.agent_routine_add("news-bot", every_hour("Morning", "Check the feeds."))
        .await
        .unwrap();
    let unreachable = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let store = store(dir.path(), "a");
    let address: String = store
        .query_row("SELECT address FROM host_link", [], |row| row.get(0))
        .unwrap();
    let nowhere = format!("ws://{}", unreachable.local_addr().unwrap());
    let point_at = |address: &str| {
        store
            .execute("UPDATE host_link SET address = ?1", [address])
            .unwrap();
    };
    point_at(&nowhere);
    let id = depart(&link, &thread).await;
    drop(unreachable.accept().await.unwrap());
    let project = a.project(&dir.path().join("repo-a")).await.unwrap();
    delete(&project, thread.id()).await;
    drop(unreachable.accept().await.unwrap());
    let waiting = a.agents().await.unwrap();
    assert_eq!(waiting[0].thread, thread.id(), "it leaves with its thread");
    drop(unreachable);
    point_at(&address);

    moved_once(a, &link.b.1, &id).await;
    assert_eq!(routines(&link.b.1).await, ["Morning"]);
}
