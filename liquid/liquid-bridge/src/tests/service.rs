use meta_harness_core::remote::Thread;
use meta_harness_core::{IssueRef, UsageRead};
use std::path::Path;
use std::time::{Duration, Instant};

use super::t3::{Home, new_session, scripted, start, stop, until};
use crate::api::browser::{BridgeBrowserUpload, BridgeBrowserViewport, BridgeBrowserViewportKind};
use crate::api::details::{BridgeDelivery, BridgeSchedule, BridgeScheduleKind};
use crate::api::git::{BridgeIssueQuery, BridgePullRequestFilter, BridgeViewedChange};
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
    #[track_caller]
    fn blocked(result: Result<(), String>) {
        assert!(result.unwrap_err().contains("Full Access"));
    }
    let task = || "routine-1".to_string();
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
    blocked(host.set_scheduled_task_delivery(task(), BridgeDelivery::SteerOrStart));
    blocked(host.run_scheduled_task(task()));
    blocked(add(2).map(|_| ()));
    assert_eq!(
        current.permissions().unwrap(),
        Some(BridgePermissions::Supervised)
    );
    operator_change(meta_harness_core::Permissions::FullAccess);
    host.agent_mention(name(), root, agent.thread.clone(), "hi".into())
        .unwrap();
    let mentions = host.agent_mentions(agent.thread.clone()).unwrap();
    assert_eq!(mentions[0].text, "hi");
    assert_eq!(host.agent_remove(name()).unwrap(), agent.memory);
    assert!(host.agents().unwrap().is_empty());
    stop(service);
}

#[test]
fn a_session_saves_a_pages_download_and_sends_it_the_chosen_files() {
    let home = Home::new("transfers");
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/tests/browser_host.py");
    let mut host = std::process::Command::new("/usr/bin/python3")
        .args([script.as_os_str(), home.0.as_os_str()])
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let mut ready = String::new();
    let mut said = std::io::BufReader::new(host.stdout.take().unwrap());
    std::io::BufRead::read_line(&mut said, &mut ready).unwrap();
    assert_eq!(ready, "ready\n");

    let root = home.0.to_string_lossy().into_owned();
    let agent_host = AgentHost::connect(Some(root.clone())).unwrap();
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
    host.kill().unwrap();
    host.wait().unwrap();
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
    for refused in [
        git.pull_requests(filter).err(),
        git.pull_request(1).err(),
        git.pull_request_files(1, None).err(),
        git.pull_request_activity(1).err(),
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
    assert!(session.run_automation_now("none".into()).is_err());
    assert!(session.set_automation_enabled("none".into(), true).is_err());
    assert_eq!(
        session.set_automation_delivery("none".into(), BridgeDelivery::SteerOrStart),
        Err("This thread no longer has that automation.".to_owned())
    );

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
    project.unlink_issue(THREAD.into(), issue()).unwrap();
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
    let added = host.add_scheduled_task(task).unwrap();
    host.delete_scheduled_task(added.id).unwrap();
    stop(service);
}
