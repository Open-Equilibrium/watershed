use meta_harness_core::remote::Thread;
use meta_harness_core::{IssueRef, UsageRead};
use std::path::Path;
use std::time::{Duration, Instant};

use super::t3::{Home, new_session, scripted, start, stop, until};
use crate::api::browser::{BridgeBrowserUpload, BridgeBrowserViewport, BridgeBrowserViewportKind};
use crate::api::details::{BridgeDelivery, BridgeSchedule, BridgeScheduleKind};
use crate::api::git::{
    BridgeIssueQuery, BridgePullRequestFilter, BridgeReviewer, BridgeViewedChange,
};
use crate::api::session::{
    AgentHost, AgentProject, AgentSession, BridgePermissions, BridgeQuestionAnswer,
    BridgeSecretValue,
};
use crate::api::thread::{BridgeTurn, BridgeTurnStatus};
use crate::api::thread_tools::BridgeSetChoice;

const THREAD: &str = "thread-0000000000000000000000a1";

#[test]
fn a_persistent_agent_keeps_its_instructions_routines_and_mentions_until_removed() {
    let home = Home::new("agent");
    let (service, host) = start(&home.0);
    let root = home.0.to_string_lossy().into_owned();
    let create = |mode| {
        host.agent_start_in(
            &home.0,
            root.clone(),
            scripted(),
            mode,
            "hello".into(),
            None,
            BridgeSetChoice::no_set(),
        )
    };
    for mode in [
        BridgePermissions::Supervised,
        BridgePermissions::Auto,
        BridgePermissions::AutoAcceptEdits,
    ] {
        assert!(create(mode).unwrap_err().contains("new configuration"));
        assert!(host.agents().unwrap().is_empty());
    }
    let agent = create(BridgePermissions::FullAccess).unwrap();
    let name = || agent.name.clone();
    host.agent_set_instructions(name(), "Be brief.".into())
        .unwrap();
    assert_eq!(host.agent_instructions(name()).unwrap(), "Be brief.");
    assert_eq!(host.agent_changes(name()), Ok(vec![]));
    let missing = "The agent has no change 1.".to_owned();
    assert_eq!(host.agent_undo(name(), 1), Err(missing.clone()));
    assert_eq!(host.agent_apply(name(), 1), Err(missing));
    let add = |weekday| {
        let schedule = BridgeSchedule {
            kind: BridgeScheduleKind::FixedTime,
            every_ms: None,
            time_of_day: Some("09:30".into()),
            weekdays: vec![weekday],
            run_at: None,
        };
        host.agent_routine_add(
            name(),
            "routine-1".into(),
            "Nightly".into(),
            "check".into(),
            schedule,
            BridgeDelivery::Queue,
        )
    };
    assert_eq!(add(-1).unwrap_err(), "A weekday is 0 to 6.");
    add(1).unwrap();
    let due = || host.agents().unwrap()[0].next_run_ms;
    assert!(due().is_some());
    assert_eq!(agent.permissions, BridgePermissions::FullAccess);
    let current = host
        .project(root.clone())
        .unwrap()
        .open(agent.thread.clone())
        .unwrap();
    until(|| {
        current
            .turns()
            .unwrap()
            .last()
            .is_some_and(|turn| turn.status == BridgeTurnStatus::Completed)
    });
    let operator_change = |mode| {
        crate::api::session::run(current.thread.set_permissions(mode)).unwrap();
        until(|| {
            current.permissions().unwrap() == Some(crate::api::agents::bridge_permissions(mode))
        });
    };
    let operator = crate::api::session::run(meta_harness_core::remote::Host::connect(
        &home.0, "operator",
    ))
    .unwrap();
    let profile = |mode| {
        crate::api::session::run(operator.agent_update(
            &name(),
            None,
            None,
            None,
            Some(mode),
            None,
        ))
        .unwrap();
    };
    #[track_caller]
    fn blocked(result: Result<(), String>) {
        assert!(result.unwrap_err().contains("Full Access"));
    }
    let task = || "routine-1".to_string();
    let listed = crate::api::session::run(host.host.watch_scheduled_tasks());
    let made = listed
        .unwrap()
        .current()
        .tasks
        .remove(0)
        .automation
        .created_at;
    let made = || made.clone();
    operator_change(meta_harness_core::Permissions::Supervised);
    blocked(
        host.agent_mention(name(), root.clone(), agent.thread.clone(), "blocked".into())
            .map(|_| ()),
    );
    blocked(current.recover_from_limit(Some(true), None));
    for (resume, snooze) in [(Some(false), None), (None, Some(true)), (None, Some(false))] {
        assert!(
            current
                .recover_from_limit(resume, snooze)
                .unwrap_err()
                .contains("not stopped at a usage limit")
        );
    }
    blocked(host.set_scheduled_task_delivery(task(), made(), BridgeDelivery::SteerOrStart));
    blocked(host.run_scheduled_task(task(), made()));
    blocked(add(2).map(|_| ()));
    assert_eq!(
        current.permissions().unwrap(),
        Some(BridgePermissions::Supervised)
    );
    profile(meta_harness_core::Permissions::Supervised);
    operator_change(meta_harness_core::Permissions::FullAccess);
    let upgrade = host.agent_update(name(), None, None, None, Some(agent.permissions), None);
    assert_eq!(upgrade.unwrap_err(), "Manage agent permissions in T3 Code.");
    assert_eq!(
        host.agents().unwrap()[0].permissions,
        BridgePermissions::Supervised
    );
    blocked(current.recover_from_limit(Some(true), None));
    blocked(host.set_scheduled_task_delivery(task(), made(), BridgeDelivery::SteerOrStart));
    blocked(current.set_automation_delivery(task(), made(), BridgeDelivery::SteerOrStart));
    current
        .set_automation_enabled(task(), made(), false)
        .unwrap();
    blocked(current.set_automation_enabled(task(), made(), true));
    blocked(current.run_automation_now(task(), made()));
    blocked(host.set_scheduled_task_enabled(task(), made(), true));
    blocked(host.run_scheduled_task(task(), made()));
    let routine = || {
        let read = crate::api::session::run(current.thread.automations());
        crate::convert::automations(read.unwrap().current()).remove(0)
    };
    let paused = routine();
    assert!(!paused.enabled);
    assert_eq!(paused.delivery, Some(BridgeDelivery::Queue));
    profile(meta_harness_core::Permissions::FullAccess);
    current
        .set_automation_enabled(task(), made(), true)
        .unwrap();
    host.set_scheduled_task_delivery(task(), made(), BridgeDelivery::SteerOrStart)
        .unwrap();
    let resumed = routine();
    assert!(resumed.enabled);
    assert_eq!(resumed.delivery, Some(BridgeDelivery::SteerOrStart));
    host.agent_mention(name(), root, agent.thread.clone(), "hi".into())
        .unwrap();
    let mentions = host.agent_mentions(agent.thread.clone()).unwrap();
    assert_eq!(mentions[0].text, "hi");
    assert_eq!(host.agent_remove(name()).unwrap(), agent.memory);
    assert!(host.agents().unwrap().is_empty());
    stop(service);
}

struct SimulatedHost(std::process::Child);

impl Drop for SimulatedHost {
    fn drop(&mut self) {
        let killed = self.0.kill();
        let waited = self.0.wait();
        if !std::thread::panicking() {
            killed.unwrap();
            waited.unwrap();
        }
    }
}

fn with_simulated_host(name: &str, check: impl FnOnce(&Home, &AgentHost)) {
    let home = Home::new(name);
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/tests/browser_host.py");
    let mut host = std::process::Command::new("/usr/bin/python3")
        .args([script.as_os_str(), home.0.as_os_str()])
        .stdout(std::process::Stdio::piped())
        .spawn()
        .map(SimulatedHost)
        .unwrap();
    let mut ready = String::new();
    let mut said = std::io::BufReader::new(host.0.stdout.take().unwrap());
    std::io::BufRead::read_line(&mut said, &mut ready).unwrap();
    assert_eq!(ready, "ready\n");

    let root = home.0.to_string_lossy().into_owned();
    let agent = AgentHost::connect(Some(root)).unwrap();
    check(&home, &agent);
    drop(host);
}

#[test]
fn an_unconfirmed_transfer_is_distinct_from_a_missing_job() {
    use crate::api::handoff::BridgeAutomationTransferStatus as Status;

    with_simulated_host("handoff", |_, agent_host| {
        for (job, expected) in [
            ("job-1", Some(Status::Pending)),
            ("job-2", Some(Status::Succeeded)),
            ("job-3", Some(Status::Failed)),
            ("job-4", Some(Status::Unconfirmed)),
            ("missing", None),
        ] {
            let status = agent_host.automation_transfer_status("moved".into(), job.into());
            assert_eq!(status.unwrap(), expected, "{job}");
        }
    });
}

#[test]
fn an_internal_issue_note_keeps_its_audience_across_pages() {
    with_simulated_host("notes", |home, agent| {
        let git = agent.git(home.0.to_string_lossy().into_owned()).unwrap();
        let issue = IssueRef {
            project_id: "p".into(),
            tracker: "jira".into(),
            host: "tracker.invalid".into(),
            scope: "OPS".into(),
            key: "OPS-7".into(),
        };
        for (body, audience) in [("team only", "internal"), ("resolved", "public")] {
            git.comment_on_issue(issue.clone(), body.into(), Some(audience.into()))
                .unwrap();
        }
        let recent = git.issue_comments(issue.clone(), "recent".into()).unwrap();
        assert!(!recent.comments[0].internal);
        assert_eq!(recent.comments[0].body, "resolved");
        let older = git.issue_comments(issue, recent.more.unwrap()).unwrap();
        assert!(older.comments[0].internal);
        assert_eq!(older.comments[0].body, "team only");
        assert!(older.more.is_none());
    });
}

#[test]
fn pull_request_sizes_keep_missing_and_zero_counts_in_their_own_slots() {
    use meta_harness_core::{LineCount, PullRequestAt};

    with_simulated_host("sizes", |home, agent| {
        let project = home.0.to_string_lossy().into_owned();
        let git = agent.git(project.clone()).unwrap();
        let at = |repository: &str, number| PullRequestAt {
            project: project.clone(),
            repository: repository.into(),
            number,
        };
        let pulls = vec![at("o/r", 8), at("o/other", 7), at("o/r", 7)];
        let counted = LineCount {
            added: 4,
            removed: 2,
        };
        let expected = [Some(LineCount::default()), None, Some(counted)];
        assert_eq!(git.pull_request_sizes(pulls).unwrap(), expected);
    });
}

#[test]
fn a_tab_opened_before_the_listener_attaches_is_seen_until_it_closes() {
    use std::sync::mpsc;

    with_simulated_host("tabs", |home, agent| {
        let root = home.0.to_string_lossy().into_owned();
        let session = agent.project(root).unwrap().open(THREAD.into()).unwrap();
        assert!(session.browser_tabs_subscribe().unwrap().is_empty());
        let viewport = BridgeBrowserViewport {
            kind: BridgeBrowserViewportKind::Preset,
            width: 390,
            height: 844,
            preset: Some("phone".into()),
        };
        let tab = session
            .browser_open(None, Some(viewport.clone()), None, None)
            .unwrap();
        assert_eq!(tab.viewport, Some(viewport));
        let (sender, events) = mpsc::channel();
        let open = |thread: Thread| async move { thread.browser_tabs().await };
        session
            .browser
            .tabs
            .follow("browser tabs", &session.thread, open, move |tabs| {
                sender.send(tabs).is_ok()
            })
            .unwrap();
        let wait = Duration::from_secs(5);
        assert_eq!(events.recv_timeout(wait).unwrap()[0].tab, tab.tab);
        session.browser_close(tab.tab).unwrap();
        assert!(events.recv_timeout(wait).unwrap().is_empty());
        session.browser_tabs_stop();
        assert_eq!(
            events.recv_timeout(wait),
            Err(mpsc::RecvTimeoutError::Disconnected)
        );
    });
}

#[test]
fn a_session_saves_a_pages_download_and_sends_it_the_chosen_files() {
    with_simulated_host("transfers", |home, agent_host| {
        let root = home.0.to_string_lossy().into_owned();
        let session = agent_host.project(root).unwrap().open(THREAD.into());
        let session = session.unwrap();
        let saved = session.browser_download_save_in(&home.0, "t1", "d1", "../a.txt");
        assert_eq!(
            saved.as_deref(),
            Ok(&*home.0.join("a.txt").to_string_lossy())
        );
        let saved = std::fs::read_to_string(home.0.join("a.txt")).unwrap();
        assert_eq!(saved, "t1/d1");

        let chosen = BridgeBrowserUpload {
            path: home.0.join("a.txt").to_string_lossy().into_owned(),
            mime_type: "text/plain".into(),
        };
        session
            .browser_upload("t1".into(), "c1".into(), vec![chosen])
            .unwrap();
        let sent = std::fs::read(home.0.join("uploaded.json")).unwrap();
        let sent: serde_json::Value = serde_json::from_slice(&sent).unwrap();
        let expected = serde_json::json!({
            "tab": "t1",
            "chooser": "c1",
            "files": [{"name": "a.txt", "mime_type": "text/plain", "bytes": "dDEvZDE="}],
        });
        assert_eq!(sent, expected);
    });
}

#[test]
fn what_a_host_refuses_or_leaves_out_reaches_liquid_with_its_reason() {
    let home = Home::new("refusals");
    let (service, host) = start(&home.0);
    let init = std::process::Command::new("git")
        .args(["init", "-q", "-b", "main"])
        .current_dir(&home.0)
        .status();
    assert!(init.unwrap().success());
    let project = host.project(home.0.to_string_lossy().into_owned());
    let git = project.unwrap().git();
    let unknown = "T3 knows no repository for this checkout's project";
    let filter = BridgePullRequestFilter {
        state: "open".into(),
        involvement: "all".into(),
        draft: None,
        review: None,
        checks: None,
        query: None,
        projects: Vec::new(),
        cursors: None,
    };
    let review = |body: &str| {
        let verdict = meta_harness_core::ReviewVerdict::Approve;
        git.submit_pull_request_review(1, verdict, body.into(), Vec::new(), None)
    };
    let viewed = BridgeViewedChange {
        key: "a.txt".into(),
        viewed: true,
    };
    let page = meta_harness_core::ArtifactPage {
        number: 1,
        head: None,
        page: 1,
    };
    let reviewer = BridgeReviewer {
        id: "alice".into(),
        kind: "user".into(),
    };
    for refused in [
        git.pull_requests(filter).err(),
        git.pull_request(1).err(),
        git.pull_request_files(1, None).err(),
        git.pull_request_activity(1).err(),
        git.pull_request_artifacts(page.clone()).err(),
        git.pull_request_artifact_html(page, 2, "2026-01-01T00:00:00Z".into())
            .err(),
        git.reviewer_candidates(1, None).err(),
        git.request_reviewers(1, vec![reviewer], true).err(),
        git.label_candidates(1).err(),
        git.set_pull_request_labels(1, vec!["bug".into()], true)
            .err(),
        git.pull_request_threads(1).err(),
        git.pull_request_viewed(1).err(),
        git.review_guide(1).err(),
        review("Good.").err(),
        git.set_pull_request_viewed(1, vec![viewed]).err(),
        git.pull_request_thread_comments(1, "t".into(), "c".into())
            .err(),
        git.reply_to_pull_request_thread(1, "t".into(), "Yes.".into())
            .err(),
        git.resolve_pull_request_thread(1, "t".into(), true).err(),
        git.update_pull_request_comment(1, "c".into(), "No.".into())
            .err(),
        git.comment_on_pull_request(1, "Good.".into()).err(),
        git.run_pull_request_action(1, "merge".into(), None, None, None, None)
            .err(),
    ] {
        assert_eq!(refused.as_deref(), Some(unknown));
    }
    let branches = git.remote_branches(String::new(), 0, 10).unwrap();
    assert_eq!(branches.problems, [unknown]);
    let query = BridgeIssueQuery {
        state: "open".into(),
        involvement: "all".into(),
        query: None,
        labels: Vec::new(),
        assignee: None,
        sort: None,
        hidden_projects: Vec::new(),
        host: None,
        cursors: Vec::new(),
        project: None,
    };
    assert_eq!(git.issues(query).unwrap().projects.len(), 1);

    let off = |reason: &str| assert!(reason.starts_with("Workflows are off"), "{reason}");
    let run = || "run-1".to_owned();
    let (ts, source) = ("ship.ts".to_owned(), "export default 1;".to_owned());
    off(&host.workflow_definitions().unwrap().problems[0].message);
    let saved = host.save_workflow_definition(ts.clone(), source).unwrap();
    off(&saved.problems[0].message);
    let deleted = host.delete_workflow_definition(ts).unwrap();
    off(&deleted.problems[0].message);
    off(&host.workflow_run(run()).unwrap_err());
    off(&host.resume_workflow(run()).unwrap_err());
    off(&host.cancel_workflow(run()).unwrap_err());
    let answer = host.answer_workflow(run(), "ship".into(), "yes".into(), None);
    off(&answer.unwrap_err());
    assert!(host.workflow_runs().unwrap().runs.is_empty());
    let period = host.usage_period(7).unwrap();
    let usage = host.usage(period, UsageRead::Complete).unwrap();
    assert!(usage.buckets.is_empty());
    stop(service);
}

fn started(home: &Home, host: &AgentHost) -> (AgentProject, AgentSession) {
    let project = host.project(home.0.to_string_lossy().into_owned()).unwrap();
    let session = project.start(new_session(THREAD, "hello"));
    let session = session.unwrap();
    let ended = |turn: &BridgeTurn| turn.status == BridgeTurnStatus::Completed;
    let deadline = Instant::now() + Duration::from_secs(60);
    while !session.turns().unwrap().iter().any(ended) {
        assert!(Instant::now() < deadline, "the first turn never ended");
        std::thread::sleep(Duration::from_millis(50));
    }
    (project, session)
}

#[test]
fn a_secret_answer_shows_in_neither_its_refusal_nor_its_debug_text() {
    let home = Home::new("secret");
    let (service, host) = start(&home.0);
    let (_, session) = started(&home, &host);
    let secret = BridgeSecretValue {
        field: "token".into(),
        value: "fake-secret-value".into(),
    };
    assert!(!format!("{secret:?}").contains("fake-secret-value"));
    let refused = session.answer_secret("gone".into(), vec![secret]);
    let refused = refused.unwrap_err();
    assert_eq!(refused, "This secret request no longer exists.");
    assert!(session.decline_secret("gone".into()).is_err());
    let kept = host.store_pasted_key(session.id(), "fake-pasted-key".into());
    let kept = std::fs::read_to_string(kept.unwrap().unwrap());
    assert_eq!(kept.unwrap(), "fake-pasted-key");
    let answer = BridgeQuestionAnswer {
        question: "q".into(),
        values: vec!["a".into()],
        typed: false,
    };
    assert!(session.answer("gone".into(), vec![answer]).is_err());
    stop(service);
}

#[test]
fn a_session_reaches_its_files_browser_and_place_and_refuses_what_is_not_its_own() {
    let home = Home::new("session");
    let (service, host) = start(&home.0);
    let (project, session) = started(&home, &host);
    let written = session.files_write("a.txt".into(), "one".into());
    assert_eq!(written, Ok(()));
    assert_eq!(std::fs::read(home.0.join("a.txt")).unwrap(), b"one");
    let outside = format!("../{}.txt", home.0.file_name().unwrap().display());
    assert!(session.files_write(outside.clone(), "one".into()).is_err());
    assert!(!home.0.join(outside).exists());
    let folder = session.file_shell().unwrap().folder;
    assert_eq!(folder, home.0.to_string_lossy());

    let no_process = "This server has no process to stop.".to_owned();
    assert_eq!(session.stop_server(-1, 80), Err(no_process));
    let no_port = "This server has no port.".to_owned();
    assert_eq!(session.stop_server(1, 70_000), Err(no_port));
    for refused in [
        session.run_automation_now("none".into(), String::new()),
        session.set_automation_enabled("none".into(), String::new(), true),
        session.set_automation_delivery("none".into(), String::new(), BridgeDelivery::SteerOrStart),
    ] {
        assert!(crate::api::session::task_changed(refused.unwrap_err()));
    }

    assert_eq!(session.browser_tabs_subscribe(), Ok(vec![]));
    let wide = BridgeBrowserViewport {
        kind: BridgeBrowserViewportKind::Freeform,
        width: 70_000,
        height: 0,
        preset: None,
    };
    let out_of_range = "A browser viewport size is out of range.".to_owned();
    assert_eq!(session.browser_resize("t".into(), wide), Err(out_of_range));
    let input = |text: &str| session.browser_input("closed".into(), text.into());
    let not_json = "A server browser input is not JSON.".to_owned();
    assert_eq!(input("{"), Err(not_json));
    let closed = "This server browser view is closed.".to_owned();
    assert_eq!(input("{}"), Err(closed));

    let missing = session.browser_download_save("t".into(), "d".into(), "a.txt".into());
    let missing = missing.unwrap_err();
    assert!(missing.contains("404"), "{missing}");
    let nobody = session.browser_upload("t".into(), "c".into(), Vec::new());
    let nobody = nobody.unwrap_err();
    assert!(nobody.contains("no longer open"), "{nobody}");

    let reorder = |pinned| project.reorder_thread(THREAD.into(), pinned, None, None);
    assert!(reorder(true).unwrap_err().contains("is not pinned"));
    reorder(false).unwrap();
    until(|| match project.move_thread(THREAD.into(), None) {
        Ok(()) => true,
        Err(error) => {
            assert!(error.contains("still saving a checkpoint"), "{error}");
            false
        }
    });
    session.set_branch("side".into(), None).unwrap();
    let issue = || IssueRef {
        project_id: "p".into(),
        tracker: "github".into(),
        host: "example.com".into(),
        scope: "o/r".into(),
        key: "7".into(),
    };
    let url = "https://example.com/o/r/issues/7".to_owned();
    let linked = project.link_issue(THREAD.into(), issue(), url, "#7".into(), "Seven".into());
    linked.unwrap();
    let linked_threads = || project.git().issue_threads(issue()).unwrap();
    assert_eq!(linked_threads()[0].id, THREAD);
    let url = "https://127.0.0.1/o/r/pull/8";
    project
        .link_pull_request(THREAD.into(), url.into())
        .unwrap();
    let listed = || {
        let _listing = super::LISTING
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        host.threads().unwrap().remove(0).thread
    };
    let summary = listed();
    assert_eq!(summary.issues.unwrap()[0].reference, issue());
    let link = summary.links.unwrap().remove(0);
    assert_eq!(link.pull_request.url, url);
    assert_eq!(link.key.number, 8);
    project.unlink_issue(THREAD.into(), issue()).unwrap();
    assert!(linked_threads().is_empty());
    for watching in [true, false] {
        project
            .watch_pull_request(THREAD.into(), link.key.clone(), watching)
            .unwrap();
        assert_eq!(listed().links.unwrap()[0].watching, watching);
    }
    project
        .unlink_pull_request(THREAD.into(), link.key)
        .unwrap();
    assert!(listed().links.unwrap().is_empty());
    session.browser_tabs_stop();
    let open = |thread: Thread| async move { thread.browser_tabs().await };
    let tabs = &session.browser.tabs;
    let unheld = "Subscribe to the browser tabs before streaming them.".to_owned();
    assert_eq!(
        tabs.follow("browser tabs", &session.thread, open, |_| true),
        Err(unheld)
    );
    stop(service);
}

#[test]
fn a_restricted_task_setup_needs_fresh_settings() {
    use crate::api::scheduled_tasks::{BridgeNewTask, BridgeTaskSetup, BridgeTaskWorkspace};
    use crate::api::session::{run, task_changed};
    let home = Home::new("setup");
    let (service, host) = start(&home.0);
    let _project = host.project(home.0.to_string_lossy().into_owned()).unwrap();
    let mut task = BridgeNewTask {
        id: "never-upgrade".into(),
        title: "Reminder".into(),
        prompt: "Read.".into(),
        schedule: BridgeSchedule {
            kind: BridgeScheduleKind::Interval,
            every_ms: Some(3600000),
            time_of_day: None,
            weekdays: Vec::new(),
            run_at: None,
        },
        delivery: BridgeDelivery::Queue,
        filters: Vec::new(),
        signature: None,
        setup: BridgeTaskSetup {
            project: host.scheduled_task_projects().unwrap().remove(0).id,
            destination: meta_harness_core::TaskDestination::NewThread,
            workspace: BridgeTaskWorkspace {
                base: None,
                from_origin: false,
                path: None,
            },
            model: scripted(),
            permissions: BridgePermissions::Auto,
        },
    };
    assert!(
        host.add_scheduled_task(task.clone())
            .unwrap_err()
            .contains("new configuration")
    );
    task.setup.permissions = BridgePermissions::FullAccess;
    let added = host.add_scheduled_task(task.clone()).unwrap();
    let made = run(host.host.watch_scheduled_tasks())
        .unwrap()
        .current()
        .tasks;
    let made = made.into_iter().find(|task| task.automation.id == added.id);
    let made = made.unwrap().automation.created_at;
    let stale = host.delete_scheduled_task(added.id.clone(), String::new());
    assert!(task_changed(stale.unwrap_err()));
    host.delete_scheduled_task(added.id.clone(), made.clone())
        .unwrap();
    let gone = host.delete_scheduled_task(added.id, made);
    assert!(task_changed(gone.unwrap_err()));
    task.id = "hook".into();
    task.schedule.kind = BridgeScheduleKind::Webhook;
    task.schedule.every_ms = None;
    let hook = host.add_scheduled_task(task).unwrap();
    check_webhook_access(&home, &host, hook.id);
    stop(service);
}

fn check_webhook_access(home: &Home, host: &AgentHost, task: String) {
    use crate::api::scheduled_tasks::BridgeTaskEdit;
    use crate::api::session::{run, task_changed};
    use meta_harness_core::{Delivery, NewTask, Permissions, TaskChange, TaskEdit};

    let operator = run(meta_harness_core::remote::Host::connect(
        &home.0, "operator",
    ))
    .unwrap();
    let saved = || {
        run(operator.watch_scheduled_tasks())
            .unwrap()
            .current()
            .tasks
            .remove(0)
    };
    let id = || task.clone();
    let made = saved().automation.created_at;
    let made = || made.clone();
    let mode = |permissions| {
        let edit = TaskEdit {
            permissions: Some(permissions),
            ..Default::default()
        };
        run(operator.change_task(
            &task,
            &saved().automation.created_at,
            TaskChange::Edit(Box::new(edit)),
        ))
        .unwrap();
    };
    let edit = BridgeTaskEdit {
        title: Some("Revised".into()),
        prompt: None,
        schedule: None,
        delivery: None,
        filters: None,
        signature: None,
        project: None,
        destination: None,
        workspace: None,
        model: None,
        permissions: None,
    };
    let address = || host.scheduled_task_webhook(id()).unwrap();
    let original = address();
    mode(Permissions::Supervised);
    host.set_scheduled_task_enabled(id(), made(), false)
        .unwrap();
    for refusal in [
        host.set_scheduled_task_enabled(id(), made(), true).err(),
        host.edit_scheduled_task(id(), made(), edit.clone()).err(),
        host.renew_scheduled_task_webhook(id()).err(),
    ] {
        assert!(refusal.unwrap().contains("Full Access"));
    }
    for stale in [
        host.set_scheduled_task_enabled(id(), String::new(), true)
            .err(),
        host.set_scheduled_task_enabled(id(), String::new(), false)
            .err(),
        host.edit_scheduled_task(id(), String::new(), edit.clone())
            .err(),
        host.delete_scheduled_task(id(), String::new()).err(),
        host.run_scheduled_task(id(), String::new()).err(),
    ] {
        assert!(task_changed(stale.unwrap()));
    }
    let paused = saved().automation;
    assert!(!paused.enabled);
    assert_eq!(paused.title, "Reminder");
    assert!(address() == original);
    mode(Permissions::FullAccess);
    assert!(!saved().automation.enabled);
    host.set_scheduled_task_enabled(id(), made(), true).unwrap();
    assert!(saved().automation.enabled);
    host.edit_scheduled_task(id(), made(), edit.clone())
        .unwrap();
    let revised = saved();
    assert_eq!(revised.automation.title, "Revised");
    let renewed = host.renew_scheduled_task_webhook(id()).unwrap();
    assert!(renewed != original && renewed == address());

    let other = run(operator.add_task(NewTask {
        id: Some("other".into()),
        title: "Other".into(),
        prompt: revised.prompt,
        schedule: revised.automation.schedule,
        delivery: Delivery::Queue,
        filters: Vec::new(),
        signature: None,
        setup: revised.setup.unwrap(),
    }))
    .unwrap();
    assert!(other.webhook.is_some());
    let foreign = || other.id.clone();
    for refusal in [
        host.scheduled_task_webhook(foreign()).err(),
        host.scheduled_task_deliveries(foreign()).err(),
        host.scheduled_task_request(foreign(), "unknown".into())
            .err(),
    ] {
        assert_eq!(
            refusal.as_deref(),
            Some("Liquid did not create this scheduled task on this host.")
        );
    }
    assert!(host.edit_scheduled_task(foreign(), made(), edit).is_err());
    assert!(host.renew_scheduled_task_webhook(foreign()).is_err());
}
