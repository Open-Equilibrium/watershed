use super::*;
use meta_harness_core::{
    AgentEvent, IssueRef, ItemKind, Outgoing, ProjectScriptConfig, ProjectSettingsPatch, Resumed,
    Revertible, SetupPhase, SetupStageKind, SetupStatus, StepStatus, TaskStep, ThreadEvent,
    Undoable,
};

#[tokio::test(flavor = "multi_thread")]
async fn a_reply_arrives_in_pieces_and_whole_at_its_end() {
    let (_dir, repo, home) = fixture();
    let (_, host) = &start_service(&home).await;
    let project = host.project(&repo).await.unwrap();
    let first = start("hello", Workspace::Checkout, Permissions::FullAccess);
    let thread = project.start(first).await.unwrap();
    wait(&thread, completed(1)).await;
    let (_, mut events) = thread.subscribe().await.unwrap();
    tell(&thread, "paragraphs 6").await;
    let (mut pieces, mut changes, mut whole) = (Vec::new(), 0, String::new());
    let reply = async {
        loop {
            match events.recv().await.unwrap().unwrap().event {
                AgentEvent::ContentDelta { delta, .. } => {
                    if let Some(number) = delta.trim_end().strip_prefix("Paragraph ") {
                        let number = number.split(' ').next().unwrap();
                        std::fs::write(repo.join(format!(".git/seen-{number}")), "").unwrap();
                    }
                    pieces.push(delta);
                }
                AgentEvent::TurnsChanged { .. } => changes += 1,
                AgentEvent::ItemCompleted {
                    kind: ItemKind::AssistantMessage,
                    text,
                    ..
                } => whole = text,
                AgentEvent::TurnCompleted { turn, .. } if turn.0 == 2 => break,
                _ => {}
            }
        }
    };
    let ended = tokio::time::timeout(Duration::from_secs(60), reply).await;
    assert!(ended.is_ok(), "the reply stopped after {pieces:?}");
    let said: Vec<String> = (1..=6).map(|n| format!("Paragraph {n} 👋\n\n")).collect();
    assert_eq!(whole.trim_end(), said.concat().trim_end());
    assert!(pieces.ends_with(&said), "{pieces:?}");
    assert!(changes < pieces.len(), "{changes} changes, {pieces:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn reverting_a_turn_restores_its_files_and_deleting_a_thread_removes_its_worktree() {
    let (_dir, repo, home) = fixture();
    let (_, host) = &start_service(&home).await;
    let project = host.project(&repo).await.unwrap();
    let thread = project
        .start(start("hello", worktree(), Permissions::FullAccess))
        .await
        .unwrap();
    wait(&thread, completed(1)).await;
    tell(&thread, "append first").await;
    wait(&thread, completed(2)).await;
    assert!(!thread.statistics().await.unwrap().turns.is_empty());
    let folder = thread.worktree().await.unwrap().unwrap();
    let file = folder.join("contract.txt");
    for (number, word) in [(3, "second"), (4, "third")] {
        let prompt = format!("append {word}");
        thread
            .send_with(&prompt, false, Default::default())
            .await
            .unwrap();
        wait(&thread, completed(3)).await;
        assert_eq!(
            std::fs::read_to_string(&file).unwrap(),
            format!("first\n{word}\n")
        );
        let turns = thread.turns().await.unwrap();
        assert_eq!(turns.len(), 3);
        assert_eq!((turns[0].number, turns[1].number), (1, 2));
        assert_eq!(
            (turns[2].number, turns[2].added, turns[2].removed),
            (number, 1, 0)
        );
        assert_eq!(turns[2].revertible, Some(Revertible::Files));
        let diff = thread.diff(number, number, false).await.unwrap();
        let path = &diff.sections[0].files[0].path;
        let patch = thread.file_patch(number, number, path, false).await;
        assert!(patch.unwrap().text.contains(&format!("+{word}")));
        let changed = thread.git().status().await.unwrap().changes;
        assert_eq!(changed.len(), 1);
        assert_eq!(changed[0].path, "contract.txt");
        assert_eq!(thread.revert(number, true).await.unwrap(), prompt);
        wait(&thread, |s| s.turns.len() == 2).await;
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "first\n");
    }
    assert_eq!(thread.revert(2, true).await.unwrap(), "append first");
    wait(&thread, |s| s.turns.len() == 1).await;
    assert!(!file.exists());
    assert_eq!(thread.revert(1, false).await.unwrap(), "hello");
    wait(&thread, |s| s.turns.is_empty()).await;

    thread
        .send_with("plan", false, Default::default())
        .await
        .unwrap();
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
    project.delete(summary, true).await.unwrap();
    assert!(!folder.exists());
    assert!(!project.only_thread_in_worktree(summary).await.unwrap());
    assert!(
        project
            .threads()
            .await
            .unwrap()
            .iter()
            .all(|t| t.id != owned.id())
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_failed_setup_still_starts_the_turn_and_a_message_can_begin_a_fresh_session() {
    let (_dir, repo, home) = fixture();
    let (_, host) = &start_service(&home).await;
    let project = host.project(&repo).await.unwrap();
    let scripts = Some(vec![ProjectScriptConfig {
        name: "Install".into(),
        command: "echo broken; exit 3".into(),
        icon: "configure".into(),
        run_on_worktree_create: true,
        ..Default::default()
    }]);
    let patch = ProjectSettingsPatch {
        scripts,
        ..Default::default()
    };
    host.update_project_settings(&repo.to_string_lossy(), &patch)
        .await
        .unwrap();
    let thread = project
        .start(start("append one", worktree(), Permissions::FullAccess))
        .await
        .unwrap();
    let ended = |s: &Snapshot| {
        completed(1)(s)
            && s.activity
                .setup
                .as_ref()
                .is_some_and(|setup| setup.phase == SetupPhase::Done)
    };
    let setup = wait(&thread, ended).await.activity.setup.unwrap();
    assert!(setup.handed_off, "{setup:?}");
    assert_eq!(setup.script.unwrap().name, "Install");
    let script = setup
        .stages
        .iter()
        .find(|stage| stage.kind == SetupStageKind::Script);
    assert_eq!(script.unwrap().status, SetupStatus::Failed);
    assert!(!thread.cancel_setup().await.unwrap());

    let fresh = Outgoing {
        fresh: true,
        ..Outgoing::default()
    };
    thread.send_with("append two", true, fresh).await.unwrap();
    let snapshot = wait(&thread, completed(2)).await;
    assert_eq!(snapshot.activity.setup, None);
    let told: Vec<bool> = snapshot
        .transcript
        .iter()
        .filter(|item| item.kind == ItemKind::UserMessage)
        .map(|item| item.attached.fresh_session)
        .collect();
    assert_eq!(told, [false, true]);

    let compact = Outgoing {
        compact: true,
        ..Outgoing::default()
    };
    thread
        .send_with("append three", false, compact)
        .await
        .unwrap();
    wait(&thread, |s| {
        let prompts = s.turns.iter().map(|turn| turn.prompt.as_str());
        prompts.eq(["append one", "append two", "/compact", "append three"])
    })
    .await;

    let repo = home.with_file_name("blocked");
    seed_repo(&repo);
    let project = host.project(&repo).await.unwrap();
    let blocked = repo.join(".git/worktrees");
    std::fs::write(&blocked, "").unwrap();
    let stuck = project
        .start(start("append late", worktree(), Permissions::FullAccess))
        .await
        .unwrap();
    let failed = wait(&stuck, |s| s.turns.iter().any(|turn| turn.retryable)).await;
    assert!(
        failed
            .transcript
            .iter()
            .any(|item| item.kind == ItemKind::Error)
    );
    std::fs::remove_file(&blocked).unwrap();
    stuck.retry_setup(failed.turns[0].number).await.unwrap();
    let done = wait(&stuck, completed(1)).await;
    assert!(!done.turns[0].retryable);
    assert!(
        done.transcript
            .iter()
            .all(|item| item.kind != ItemKind::Error)
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_thread_keeps_its_place_links_and_read_mark_through_every_change() {
    let (_dir, repo, home) = fixture();
    let (_, host) = &start_service(&home).await;
    let project = host.project(&repo).await.unwrap();
    let thread = issue_thread(&project).await;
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

    let until = jiff::Timestamp::now().as_millisecond() as u64 + 3_600_000;
    for (change, settled, snoozed) in [
        (ThreadChange::Settle, true, None),
        (ThreadChange::Unsettle, false, None),
        (ThreadChange::Snooze { until_ms: until }, false, Some(until)),
        (ThreadChange::Unsnooze, false, None),
    ] {
        project.change(&id, &change).await.unwrap();
        let placement = listed(&project, &id).await.placement;
        assert_eq!(placement.settled, settled);
        if settled {
            assert!(placement.settled_ms.is_some());
        }
        assert_eq!(placement.snoozed_until_ms, snoozed);
    }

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
    let issues = listed(&project, &id).await.issues;
    assert_eq!(
        issues
            .iter()
            .map(|linked| (&linked.reference, linked.title.as_str()))
            .collect::<Vec<_>>(),
        [(&issue, "Crash on start")]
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

    let url = "https://github.com/owner/repo/pull/8".to_owned();
    project
        .change(&id, &ThreadChange::LinkPullRequest { url: url.clone() })
        .await
        .unwrap();
    let links = listed(&project, &id).await.links;
    assert_eq!(links.len(), 1, "{links:?}");
    assert_eq!(
        (links[0].source.as_str(), links[0].pull_request.url.clone()),
        ("manual", url)
    );
    for watching in [true, false] {
        let key = links[0].key.clone();
        project
            .change(&id, &ThreadChange::WatchPullRequest { key, watching })
            .await
            .unwrap();
        assert_eq!(listed(&project, &id).await.links[0].watching, watching);
    }
    project
        .change(&id, &ThreadChange::UnlinkPullRequest(links[0].key.clone()))
        .await
        .unwrap();
    assert!(listed(&project, &id).await.links.is_empty());

    project
        .change(&id, &ThreadChange::MarkUnread)
        .await
        .unwrap();
    let unread = listed(&project, &id).await;
    let completed_at = unread.placement.inbox_ms.expect("the run completed");
    assert!(unread.visited_ms.expect("the read mark is set") < completed_at);

    let found = host.search_threads("It crashes").await.unwrap();
    assert!(found.iter().any(|m| m.thread_id == id), "{found:?}");

    let place = async || {
        let at = listed(&project, &id).await.placement;
        (at.pin_order_key, at.active_order_key, at.unsettled_ms)
    };
    project.change(&id, &ThreadChange::Pin).await.unwrap();
    let (before, placed) = (listed(&project, &id).await.placement, place().await);
    project.change(&id, &ThreadChange::Settle).await.unwrap();
    assert_ne!(place().await, placed);
    let action = Undoable::Settle;
    project
        .change(&id, &ThreadChange::Undo { action, before })
        .await
        .unwrap();
    assert_eq!(place().await, placed);
    project
        .change(&id, &ThreadChange::AutoSettle(false))
        .await
        .unwrap();
    assert!(listed(&project, &id).await.signals.auto_settle_off);

    move_once_saved(&project, &id, None).await;
    assert!(
        project.threads().await.unwrap().iter().all(|t| t.id != id),
        "the thread left the project"
    );
    let listed = host.threads().await.unwrap();
    let moved = listed.iter().find(|t| t.thread.id == id).unwrap();
    assert!(Path::new(&moved.root).ends_with("t3/scratch"), "{moved:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_thread_moves_to_another_project_and_works_in_its_folder() {
    let (dir, repo, home) = fixture();
    let (_, host) = &start_service(&home).await;
    let other = dir.path().join("other");
    seed_repo(&other);
    let other = other.canonicalize().unwrap();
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
        move_once_saved(&project, id, Some(root)).await;
        let moved = target.open(thread.id()).await.unwrap();
        let folder = moved.file_shell().await.unwrap().folder;
        assert_eq!(Path::new(&folder), other);
    }
}

async fn move_once_saved(project: &remote::Project, id: &str, root: Option<&str>) {
    settle("the thread's checkpoint is saved", async || {
        match project.move_thread(id, root).await {
            Ok(()) => Some(()),
            Err(error) if error.contains("still saving a checkpoint") => None,
            Err(error) => panic!("{error}"),
        }
    })
    .await;
}

async fn issue_thread(project: &remote::Project) -> remote::Thread {
    let id = "thread-0123456789abcdef01234567";
    let mut given = start(
        "Issue #97: Crash on start\nhttps://example.invalid/97\n\nIt crashes.",
        Workspace::NewWorktree {
            base: "main".to_owned(),
            branch: Some("97-crash-on-start".to_owned()),
        },
        Permissions::Supervised,
    );
    given.thread = Some(id.to_owned());
    given.title = Some("Crash on start".to_owned());
    let thread = project.start(given.clone()).await.unwrap();
    assert_eq!(thread.id(), id);
    assert_eq!(
        thread.permissions().await.unwrap(),
        Some(Permissions::Supervised)
    );

    wait(&thread, completed(1)).await;
    thread
        .send_with("wait", false, Default::default())
        .await
        .unwrap();
    until_running(&thread).await;
    let during_turn = thread.set_permissions(Permissions::FullAccess).await;
    assert_refused(during_turn, "Stop the current turn");
    until_running(&thread).await;
    thread.stop().await.unwrap();
    settle("a permission change after the stop", async || {
        thread.set_permissions(Permissions::FullAccess).await.ok()
    })
    .await;
    settle("full access", async || {
        (thread.permissions().await.unwrap() == Some(Permissions::FullAccess)).then_some(())
    })
    .await;
    let summary = listed(project, id).await;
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
    thread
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

pub(super) fn servers(switches: &[(&str, bool)]) -> ToolChanges {
    ToolChanges {
        servers: switches
            .iter()
            .map(|(name, on)| ((*name).to_owned(), *on))
            .collect(),
        ..Default::default()
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_thread_has_its_tools_in_every_workspace_and_changes_them_between_turns() {
    let dir = tempdir::Dir::new();
    let home = dir.path().join("t3");
    let (_, host) = &start_service(&home).await;
    let (origin, url) = shared_remote(dir.path());
    let repo = clone_project(dir.path(), &origin, &url, "repo");
    std::fs::write(repo.join("AGENTS.md"), "Be brief.\n").unwrap();
    git(&repo, &["add", "."]);
    git(&repo, &["commit", "-qm", "rules"]);
    git(&repo, &["worktree", "add", "-q", "-b", "side", "../side"]);
    git(&repo, &["push", "-q", "origin", "main:feature"]);
    let project = host.project(&repo).await.unwrap();
    let hold = async |held: bool| {
        let changes = alpha_and_beta().map(|(name, server)| Change::McpServer {
            name,
            server: held.then_some(server),
        });
        let proposal = host.propose("servers", changes.into()).await.unwrap();
        host.approve(proposal).await.unwrap();
    };
    hold(true).await;
    let begin = async |text: &str, workspace: Workspace| {
        let begun = StartThread {
            set: SetChoice::None,
            changes: servers(&[("alpha", true), ("beta", false)]),
            ..start(text, workspace, Permissions::FullAccess)
        };
        project.start(begun).await.unwrap()
    };
    let path = dir.path().join("side");
    let branch = "feature".to_owned();
    for workspace in [
        worktree(),
        Workspace::Worktree { path },
        Workspace::FromOrigin { branch },
    ] {
        let place = format!("{workspace:?}");
        let thread = begin("Go", workspace).await;
        wait(&thread, completed(1)).await;
        assert_eq!(overrides(&thread).await, json!({"alpha": true}), "{place}");
        assert!(thread.worktree().await.unwrap().is_some(), "{place}");
    }

    let thread = begin("Go", worktree()).await;
    wait(&thread, completed(1)).await;
    let folder = thread.worktree().await.unwrap().unwrap();
    for (text, changed) in [("Be brief.\n", false), ("Be precise.\n", true)] {
        std::fs::write(folder.join("AGENTS.md"), text).unwrap();
        let source = InstructionSource {
            origin: InstructionOrigin::Project,
            name: "AGENTS.md".to_owned(),
            changed,
        };
        assert_eq!(thread.snapshot().await.unwrap().instructions, [source]);
    }

    let thread = begin("wait", Workspace::Checkout).await;
    until_running(&thread).await;
    let beta = servers(&[("beta", true)]);
    assert_refused(
        thread
            .set_tools(SetChoice::None, beta.clone(), beta.servers.clone())
            .await,
        "Tools can change once the thread's current work finishes.",
    );
    assert_eq!(overrides(&thread).await, json!({"alpha": true}));
    thread.stop().await.unwrap();
    settle("the tools change once the turn ended", async || {
        thread
            .set_tools(SetChoice::None, beta.clone(), beta.servers.clone())
            .await
            .ok()
    })
    .await;
    assert_eq!(overrides(&thread).await, json!({"beta": true}));
    let copy = thread.fork(1, None).await.unwrap();
    let copy = project.open(&copy).await.unwrap();
    assert_eq!(overrides(&copy).await, json!({"beta": true}));
    hold(false).await;
}

struct Way {
    url: String,
    open: tokio::sync::watch::Sender<bool>,
}

impl Way {
    async fn to(address: &str) -> Self {
        let address = address.trim_start_matches("ws://").to_owned();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("ws://{}", listener.local_addr().unwrap());
        let (open, state) = tokio::sync::watch::channel(true);
        tokio::spawn(async move {
            while let Ok((mut near, _)) = listener.accept().await {
                let (address, mut state) = (address.clone(), state.clone());
                tokio::spawn(async move {
                    if !*state.borrow() {
                        return;
                    }
                    let mut far = tokio::net::TcpStream::connect(address).await.unwrap();
                    tokio::select! {
                        _ = tokio::io::copy_bidirectional(&mut near, &mut far) => {}
                        _ = state.wait_for(|open| !open) => {}
                    }
                });
            }
        });
        Self { url, open }
    }
}

fn said(events: &[ThreadEvent], text: &str) -> bool {
    events.iter().any(|told| {
        matches!(&told.event, AgentEvent::ItemCompleted { kind: ItemKind::AssistantMessage, text: said, .. }
            if said.contains(text))
    })
}

#[tokio::test(flavor = "multi_thread")]
async fn a_client_that_lost_its_connection_gets_only_what_it_missed() {
    let (_dir, repo, home) = fixture();
    let (service, host) = &start_service(&home).await;
    let way = Way::to(&service.url).await;
    let away = remote::Host::connect_to(&way.url, &service.token, "traveller")
        .await
        .unwrap();
    let project = away.project(&repo).await.unwrap();
    let first = start("append first", Workspace::Checkout, Permissions::FullAccess);
    let thread = project.start(first).await.unwrap();
    wait(&thread, completed(1)).await;
    let (snapshot, mut events) = thread.subscribe().await.unwrap();
    let mut point = snapshot.point.unwrap();
    let mut count = async |events: &mut remote::Stream<ThreadEvent>| {
        let mut seen = Vec::new();
        while let Ok(Some(told)) = events.recv().await {
            point.count += u64::from(told.event != AgentEvent::AgentChanged);
            seen.push(told);
        }
        (seen, point.clone())
    };
    way.open.send_replace(false);
    let (_, left) = count(&mut events).await;

    let here = host.project(&repo).await.unwrap();
    let here = here.open(thread.id()).await.unwrap();
    tell(&here, "plan").await;
    wait(&here, completed(2)).await;
    way.open.send_replace(true);
    let (resumed, mut events) = settle("reconnected", async || {
        thread.resume(&left, &Reach::Start).await.ok()
    })
    .await;
    let Resumed::Missed {
        events: missed,
        point: now,
    } = resumed
    else {
        panic!("the whole thread instead of the missed events");
    };
    assert!(said(&missed, "Planned."), "{missed:?}");
    assert!(!said(&missed, "Appended."), "{missed:?}");
    assert_eq!(now.count, left.count + missed.len() as u64);

    tell(&here, "hello").await;
    let live = async { while !said(&[events.recv().await.unwrap().unwrap()], "Done.") {} };
    let heard = tokio::time::timeout(Duration::from_secs(60), live).await;
    assert!(heard.is_ok(), "the thread goes on after its missed events");
}
