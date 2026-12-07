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
}
