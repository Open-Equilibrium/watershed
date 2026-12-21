use super::*;
use meta_harness_core::{IssueRef, ItemKind, StepStatus, TaskStep};

#[tokio::test(flavor = "multi_thread")]
async fn a_thread_runs_turns_and_reverts_files_in_its_worktree() {
    let (_dir, repo, home) = fixture();
    let (service, host) = start_service(&home).await;
    let project = host.project(&repo).await.unwrap();
    let thread = project
        .start(start("append first", worktree(), Permissions::FullAccess))
        .await
        .unwrap();
    wait(&thread, completed(1)).await;
    assert!(!thread.statistics().await.unwrap().turns.is_empty());
    thread.send("append second", false).await.unwrap();
    wait(&thread, completed(2)).await;

    let folder = thread
        .worktree()
        .await
        .unwrap()
        .expect("the thread has its own folder");
    let file = folder.join("contract.txt");
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "first\nsecond\n");
    let turns = thread.turns().await.unwrap();
    assert_eq!(turns.len(), 2);
    assert_eq!(
        (turns[1].number, turns[1].added, turns[1].removed),
        (2, 1, 0)
    );
    assert!(thread.diff(2, 2, false).await.unwrap().contains("+second"));
    let changed = thread.git().status().await.unwrap().changes;
    let paths: Vec<&str> = changed.iter().map(|c| c.path.as_str()).collect();
    assert_eq!(paths, ["contract.txt"]);

    assert_eq!(thread.revert(2, true).await.unwrap(), "append second");
    wait(&thread, |s| s.turns.len() == 1).await;
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "first\n");

    thread.send("append third", false).await.unwrap();
    wait(&thread, completed(2)).await;
    let turns = thread.turns().await.unwrap();
    let numbers: Vec<u64> = turns.iter().map(|t| t.number).collect();
    assert_eq!(numbers, [1, 3]);
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "first\nthird\n");
    assert!(thread.diff(3, 3, false).await.unwrap().contains("+third"));
    assert_eq!(thread.revert(3, true).await.unwrap(), "append third");
    wait(&thread, |s| s.turns.len() == 1).await;
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "first\n");

    assert_eq!(thread.revert(1, true).await.unwrap(), "append first");
    wait(&thread, |s| s.turns.is_empty()).await;
    assert!(!file.exists());

    thread.send("plan", false).await.unwrap();
    let snapshot = wait(&thread, completed(1)).await;
    let tasks = snapshot
        .transcript
        .iter()
        .find(|item| item.kind == ItemKind::TaskList)
        .expect("the plan is a task list item");
    let step = |text: &str| TaskStep {
        text: text.to_owned(),
        status: StepStatus::Completed,
    };
    assert_eq!(
        tasks.detail,
        ItemDetail::Tasks {
            steps: vec![step("Explore"), step("Explore › scraper-1")]
        }
    );

    use std::os::unix::ffi::OsStrExt;
    let not_utf8 = Path::new(std::ffi::OsStr::from_bytes(b"/tmp/\xff"));
    assert_refused(host.project(not_utf8).await, "not valid UTF-8");
    assert_refused(
        thread.set_branch("main", Some(not_utf8)).await,
        "not valid UTF-8",
    );
    thread.set_branch("main", Some(&repo)).await.unwrap();
    assert_eq!(
        thread.worktree().await.unwrap().as_deref(),
        Some(repo.as_path())
    );

    let owned = project
        .start(start("append one", worktree(), Permissions::FullAccess))
        .await
        .unwrap();
    wait(&owned, completed(1)).await;
    let listed = project.threads().await.unwrap();
    let summary = listed.iter().find(|t| t.id == owned.id()).unwrap();
    let folder = summary.worktree.clone().unwrap();
    assert!(project.only_thread_in_worktree(summary).await.unwrap());
    let joined = project
        .start(start(
            "append one",
            Workspace::Worktree {
                path: folder.clone(),
            },
            Permissions::FullAccess,
        ))
        .await
        .unwrap();
    wait(&joined, completed(1)).await;
    project.delete(summary, true).await.unwrap();
    assert!(folder.exists(), "another thread came to use the worktree");
    let listed = project.threads().await.unwrap();
    let last = listed.iter().find(|t| t.id == joined.id()).unwrap();
    project.delete(last, true).await.unwrap();
    assert!(!folder.exists());
    assert!(!project.only_thread_in_worktree(last).await.unwrap());
    assert!(
        project
            .threads()
            .await
            .unwrap()
            .iter()
            .all(|t| t.id != owned.id())
    );
    service.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_thread_is_pinned_settled_snoozed_and_marked_unread_as_t3_code_does() {
    let (_dir, repo, home) = fixture();
    let (service, host) = start_service(&home).await;
    let project = host.project(&repo).await.unwrap();
    let thread = project
        .start(start("append one", worktree(), Permissions::FullAccess))
        .await
        .unwrap();
    wait(&thread, completed(1)).await;
    let id = thread.id().to_owned();

    project.change(&id, &ThreadChange::Pin).await.unwrap();
    let pinned = listed(&project, &id).await;
    assert!(
        pinned.placement.pinned && pinned.placement.pin_order_key.is_some(),
        "{pinned:#?}"
    );
    let first = pinned.placement.pin_order_key.clone();
    project
        .change(
            &id,
            &ThreadChange::ReorderPinned {
                before: None,
                after: first.clone(),
            },
        )
        .await
        .unwrap();
    let moved = listed(&project, &id).await.placement.pin_order_key;
    assert!(
        moved.is_some() && moved < first,
        "{moved:?} below {first:?}"
    );
    project.change(&id, &ThreadChange::Unpin).await.unwrap();
    assert!(!listed(&project, &id).await.placement.pinned);

    let implied = listed(&project, &id).await.placement.active_order_key;
    project
        .change(
            &id,
            &ThreadChange::ReorderActive {
                before: None,
                after: Some(implied.clone()),
            },
        )
        .await
        .unwrap();
    let arranged = listed(&project, &id).await.placement.active_order_key;
    assert!(arranged < implied, "{arranged} above {implied}");

    project
        .change(&id, &ThreadChange::RegenerateTitle)
        .await
        .unwrap();

    project.change(&id, &ThreadChange::Settle).await.unwrap();
    let settled = listed(&project, &id).await;
    assert!(settled.placement.settled && settled.placement.settled_ms.is_some());
    project.change(&id, &ThreadChange::Unsettle).await.unwrap();
    assert!(!listed(&project, &id).await.placement.settled);

    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64;
    let until = now + 3_600_000;
    project
        .change(&id, &ThreadChange::Snooze { until_ms: until })
        .await
        .unwrap();
    assert_eq!(
        listed(&project, &id).await.placement.snoozed_until_ms,
        Some(until)
    );
    project.change(&id, &ThreadChange::Unsnooze).await.unwrap();
    assert_eq!(listed(&project, &id).await.placement.snoozed_until_ms, None);

    let issue = IssueRef {
        project_id: "project-of-the-issue".to_owned(),
        tracker: "github".to_owned(),
        host: "github.com".to_owned(),
        scope: "owner/repo".to_owned(),
        key: "7".to_owned(),
    };
    project
        .change(
            &id,
            &ThreadChange::LinkIssue {
                reference: issue.clone(),
                url: "https://github.com/owner/repo/issues/7".to_owned(),
                display_key: "#7".to_owned(),
                title: "Crash on start".to_owned(),
            },
        )
        .await
        .unwrap();
    let linking = project.git().issue_threads(&issue).await.unwrap();
    assert_eq!(
        linking.iter().map(|t| t.id.as_str()).collect::<Vec<_>>(),
        [id.as_str()]
    );
    project
        .change(&id, &ThreadChange::UnlinkIssue(issue.clone()))
        .await
        .unwrap();
    assert!(
        project
            .git()
            .issue_threads(&issue)
            .await
            .unwrap()
            .is_empty()
    );

    project
        .change(&id, &ThreadChange::MarkUnread)
        .await
        .unwrap();
    let unread = listed(&project, &id).await;
    let completed_at = unread.placement.inbox_ms.expect("the run completed");
    assert!(unread.visited_ms.expect("the read mark is set") < completed_at);

    let found = project.search("append one").await.unwrap();
    assert!(found.iter().any(|m| m.thread_id == id), "{found:?}");

    project.move_thread(&id, None).await.unwrap();
    assert!(
        project.threads().await.unwrap().iter().all(|t| t.id != id),
        "the thread left the project"
    );
    let listed = host.threads().await.unwrap();
    let moved = listed.iter().find(|t| t.thread.id == id).unwrap();
    assert!(Path::new(&moved.root).ends_with("t3/scratch"), "{moved:?}");
    service.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_thread_moved_to_another_project_works_in_the_folder_of_that_project() {
    let (dir, repo, home) = fixture();
    let other = dir.path().join("other");
    seed_repo(&other);
    let other = other.canonicalize().unwrap();
    let (service, host) = start_service(&home).await;
    let project = host.project(&repo).await.unwrap();
    let target = host.project(&other).await.unwrap();
    for workspace in [Workspace::Checkout, worktree()] {
        let thread = project
            .start(start("append one", workspace, Permissions::FullAccess))
            .await
            .unwrap();
        wait(&thread, completed(1)).await;
        let id = thread.id();
        let root: &str = &other.to_string_lossy();
        settle(
            &project,
            "the thread's checkpoint is saved",
            |project| async move {
                match project.move_thread(id, Some(root)).await {
                    Ok(()) => Some(()),
                    Err(error) if error.contains("still saving a checkpoint") => None,
                    Err(error) => panic!("{error}"),
                }
            },
        )
        .await;
        let moved = target.open(thread.id()).await.unwrap();
        let folder = moved.file_shell().await.unwrap().folder;
        assert_eq!(Path::new(&folder), other);
    }
    service.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_thread_starts_under_the_id_branch_and_title_it_is_given_and_a_taken_id_is_refused() {
    let (_dir, repo, home) = fixture();
    let (service, host) = start_service(&home).await;
    let project = host.project(&repo).await.unwrap();
    let id = "thread-0123456789abcdef01234567";
    let mut given = start(
        "Issue #97: Crash on start\nhttps://example.invalid/97\n\nIt crashes.",
        Workspace::NewWorktree {
            base: "main".to_owned(),
            branch: Some("97-crash-on-start".to_owned()),
        },
        Permissions::FullAccess,
    );
    given.thread = Some(id.to_owned());
    given.title = Some("Crash on start".to_owned());
    let thread = project.start(given.clone()).await.unwrap();
    assert_eq!(thread.id(), id);
    wait(&thread, completed(1)).await;
    let summary = listed(&project, id).await;
    assert_eq!(
        (summary.title.as_str(), summary.branch.as_deref()),
        ("Crash on start", Some("97-crash-on-start"))
    );
    assert_refused(project.start(given).await, "already exists");
    let mut malformed = start("malformed", worktree(), Permissions::FullAccess);
    malformed.thread = Some("thread-0123456789ABCDEF01234567".to_owned());
    assert_refused(project.start(malformed).await, "is not a thread id");
    let listed: Vec<String> = project
        .threads()
        .await
        .unwrap()
        .into_iter()
        .map(|t| t.id)
        .collect();
    assert_eq!(listed, [id]);
    service.stop().await;
}

async fn listed(project: &remote::Project, id: &str) -> ThreadSummary {
    project
        .threads()
        .await
        .unwrap()
        .into_iter()
        .find(|t| t.id == id)
        .unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_permission_change_is_recorded_on_the_thread_for_its_next_turn() {
    let (_dir, repo, home) = fixture();
    let (_service, host) = start_service(&home).await;
    let project = host.project(&repo).await.unwrap();
    let thread = project
        .start(start("plan", worktree(), Permissions::Supervised))
        .await
        .unwrap();
    assert_eq!(
        thread.permissions().await.unwrap(),
        Some(Permissions::Supervised)
    );

    thread
        .set_permissions(Permissions::FullAccess)
        .await
        .unwrap();

    settle(&thread, "full access", |thread| async move {
        (thread.permissions().await.unwrap() == Some(Permissions::FullAccess)).then_some(())
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_permission_change_during_a_turn_is_refused_and_the_turn_goes_on() {
    let (_dir, repo, home) = fixture();
    let (_service, host) = start_service(&home).await;
    let project = host.project(&repo).await.unwrap();
    let thread = project
        .start(start("first", worktree(), Permissions::Supervised))
        .await
        .unwrap();
    wait(&thread, completed(1)).await;
    thread.send("wait", false).await.unwrap();
    let running = |s: &Snapshot| s.turns.iter().any(|t| t.status == TurnStatus::Running);
    wait(&thread, running).await;

    let refused = thread.set_permissions(Permissions::FullAccess).await;

    let error = refused.unwrap_err();
    assert!(error.contains("Stop the current turn"), "{error}");
    assert!(running(&wait(&thread, |_| true).await));
    thread.stop().await.unwrap();
    wait(&thread, |s| !running(s)).await;
    settle(&thread, "full access after the stop", |thread| async move {
        thread.set_permissions(Permissions::FullAccess).await.ok()
    })
    .await;
}
