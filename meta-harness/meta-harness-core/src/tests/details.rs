use serde_json::{Value, json};

use super::fake_t3::{chunk, ok};
use super::thread::{follow_answering, projection};
use super::within;
use crate::thread::{Automation, LocalServer, Pace, RunStatus, ScheduleKind};

const SERVERS: &str = "subscribeDiscoveredLocalServers";
const TASKS: &str = "scheduledTasks.subscribe";

fn discovered() -> Value {
    json!({
        "servers": [
            {"host": "localhost", "port": 5173, "url": "http://localhost:5173/", "processName": "vite",
             "pid": 4242, "terminal": {"threadId": "thread-1", "terminalId": "term-1"}},
            {"host": "localhost", "port": 3000, "url": "http://localhost:3000/", "processName": null,
             "pid": 4343, "terminal": null, "agent": {"threadId": "thread-1"}},
            {"host": "localhost", "port": 8080, "url": "http://localhost:8080/", "processName": "go",
             "pid": 4444, "terminal": {"threadId": "thread-2", "terminalId": "term-2"}},
        ],
        "scannedAt": "2026-11-15T10:00:00.000Z",
    })
}

#[tokio::test(flavor = "multi_thread")]
async fn the_servers_of_a_thread_are_watched_and_one_can_be_stopped() {
    let (fake, thread) = follow_answering(projection(json!({})), 1, |tag, _, id| match tag {
        SERVERS => vec![chunk(id, vec![discovered()])],
        _ => vec![ok(id, json!({}))],
    })
    .await;
    let mut servers = thread.servers().await.unwrap();
    assert_eq!(
        servers.current(),
        vec![
            LocalServer {
                host: "localhost".to_owned(),
                port: 5173,
                url: "http://localhost:5173/".to_owned(),
                process: Some("vite".to_owned()),
                pid: Some(4242),
                terminal: true,
            },
            LocalServer {
                host: "localhost".to_owned(),
                port: 3000,
                url: "http://localhost:3000/".to_owned(),
                process: None,
                pid: Some(4343),
                terminal: false,
            },
        ]
    );
    fake.received(SERVERS, 1).await;
    fake.push(
        SERVERS,
        vec![json!({"servers": [], "scannedAt": "2026-11-15T10:01:00.000Z"})],
    );
    assert_eq!(
        within("the servers change", servers.changed()).await,
        Some(Vec::new())
    );

    thread.stop_server(4242, 5173).await.unwrap();
    assert_eq!(
        fake.payloads("preview.stopLocalServer"),
        vec![json!({"pid": 4242, "port": 5173})]
    );
}

fn tasks() -> Value {
    json!({"tasks": [
        {"id": "task-1", "title": "Nightly\u{202e}check", "prompt": "check", "enabled": true,
         "schedule": {"type": "fixed_time", "timeOfDay": "09:30", "weekdays": [1, 3]},
         "projectId": "project-1", "threadId": "thread-1", "threadMode": "continue",
         "runtimeMode": "full-access", "nextRunAt": "2099-01-01T09:30:00.000Z", "lastRunAt": null, "lastRunStatus": "never",
         "lastRunError": null, "runCount": 0, "blockedByPolicy": null},
        {"id": "task-2", "title": "Poll", "prompt": "poll", "enabled": false,
         "schedule": {"type": "interval", "everyMs": 300000}, "projectId": "project-1",
         "threadId": "thread-1", "threadMode": "continue", "runtimeMode": "approval-required", "nextRunAt": null,
         "lastRunAt": "2026-11-15T10:00:00.000Z", "lastRunStatus": "failed", "lastRunError": "boom",
         "runCount": 2, "blockedByPolicy": "Webhooks are disabled by policy."},
        {"id": "task-3", "title": "Elsewhere", "prompt": "x", "enabled": true,
         "schedule": {"type": "once", "runAt": "2099-02-02T10:00:00+01:00"}, "projectId": "project-1",
         "threadId": "thread-2", "threadMode": "continue", "nextRunAt": null, "lastRunAt": null,
         "lastRunStatus": "succeeded", "lastRunError": null, "runCount": 1},
    ]})
}

#[tokio::test(flavor = "multi_thread")]
async fn the_automations_of_a_thread_show_their_schedule_and_state_and_can_be_run_or_paused() {
    let (fake, thread) = follow_answering(projection(json!({})), 1, |tag, _, id| match tag {
        TASKS => vec![chunk(id, vec![tasks()])],
        _ => vec![ok(id, json!({"task": {}}))],
    })
    .await;
    let automations = thread.automations().await.unwrap().current();
    assert_eq!(
        automations,
        vec![
            Automation {
                id: "task-1".to_owned(),
                title: "Nightly\u{202e}check".to_owned(),
                schedule: crate::thread::Schedule {
                    kind: ScheduleKind::FixedTime,
                    every_ms: None,
                    time_of_day: Some("09:30".to_owned()),
                    weekdays: vec![1, 3],
                    run_at: None,
                },
                enabled: true,
                runtime_mode: "full-access".to_owned(),
                next_run_ms: Some(4_070_943_000_000),
                last_run: RunStatus::Never,
                blocked_by_policy: None,
            },
            Automation {
                id: "task-2".to_owned(),
                title: "Poll".to_owned(),
                schedule: crate::thread::Schedule {
                    kind: ScheduleKind::Interval,
                    every_ms: Some(300_000),
                    time_of_day: None,
                    weekdays: Vec::new(),
                    run_at: None,
                },
                enabled: false,
                runtime_mode: "approval-required".to_owned(),
                next_run_ms: None,
                last_run: RunStatus::Failed,
                blocked_by_policy: Some("Webhooks are disabled by policy.".to_owned()),
            },
        ]
    );
    thread.set_automation_enabled("task-2", true).await.unwrap();
    thread.run_automation_now("task-1").await.unwrap();
    assert_eq!(
        fake.payloads("scheduledTasks.setEnabled"),
        vec![json!({"id": "task-2", "enabled": true})]
    );
    assert_eq!(
        fake.payloads("scheduledTasks.runNow"),
        vec![json!({"id": "task-1"})]
    );
}

fn usage_config() -> Value {
    json!({
        "environment": {"label": "Test Machine"},
        "providers": [
            {"instanceId": "scripted", "driver": "acpRegistry", "enabled": true,
             "usageLimits": {"checkedAt": "2026-11-15T10:00:00.000Z", "windows": [
                {"id": "session", "kind": "session", "label": "5h", "usedPercent": 40,
                 "resetsAt": "2099-01-01T00:00:00.000Z", "windowDurationMins": 300},
                {"id": "weekly", "kind": "weekly", "label": "Week", "usedPercent": 10,
                 "resetsAt": "2000-01-01T00:00:00.000Z", "windowDurationMins": 300},
             ]}},
            {"instanceId": "limited", "driver": "acpRegistry", "enabled": true,
             "usageLimits": {"checkedAt": "2026-11-15T10:00:00.000Z", "windows": [],
                             "unavailable": {"reason": "probeFailed", "message": "Token expired"}}},
            {"instanceId": "plain", "driver": "acpRegistry", "enabled": true,
             "usageLimits": {"checkedAt": "2026-11-15T10:00:00.000Z", "windows": [],
                             "unavailable": {"reason": "unsupported"}}},
        ],
    })
}

async fn usage_of(instance: &str) -> Option<crate::thread::UsageLimits> {
    let mut records = projection(json!({}));
    records["thread"]["modelSelection"]["instanceId"] = json!(instance);
    let (_fake, thread) = follow_answering(records, 1, |tag, _, id| match tag {
        "server.getConfig" => vec![ok(id, usage_config())],
        _ => vec![ok(id, json!({}))],
    })
    .await;
    thread.usage_limits().await.unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn the_usage_limits_of_the_thread_provider_show_remaining_room_pace_and_notices() {
    let limits = usage_of("scripted")
        .await
        .expect("the provider reports limits");
    assert_eq!(limits.notice, None);
    let windows: Vec<_> = limits
        .windows
        .iter()
        .map(|w| {
            (
                w.label.as_str(),
                w.remaining_percent,
                w.resets_at_ms.is_some(),
                w.pace,
            )
        })
        .collect();
    assert_eq!(
        windows,
        vec![
            ("5h", 60, true, Some(Pace::Ahead)),
            ("Week", 90, false, Some(Pace::Under)),
        ]
    );
    let probe = usage_of("limited")
        .await
        .expect("the notice is a report too");
    assert_eq!(probe.notice.as_deref(), Some("Token expired"));
    assert!(probe.windows.is_empty());
    let plain = usage_of("plain")
        .await
        .expect("unsupported accounts report too");
    assert_eq!(
        plain.notice.as_deref(),
        Some("This account has no subscription limits.")
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn the_editors_the_server_offers_open_the_thread_folder_and_the_host_load_is_read() {
    let opened = std::sync::Arc::new(std::sync::Mutex::new(Vec::<Value>::new()));
    let seen = opened.clone();
    let (_fake, thread) =
        follow_answering(
            projection(json!({})),
            1,
            move |tag, payload, id| match tag {
                "server.getConfig" => {
                    vec![ok(id, json!({"availableEditors": ["cursor", "vscode"]}))]
                }
                "shell.openInEditor" => {
                    seen.lock().unwrap().push(payload.clone());
                    vec![ok(id, json!(null))]
                }
                "server.getHostResources" => vec![ok(
                    id,
                    json!({"sampledAt": 1, "cpuUtilization": 0.25, "cpuCount": 8,
                       "availableMemoryBytes": 4, "totalMemoryBytes": 16,
                       "diskFreeBytes": 100, "diskTotalBytes": 400}),
                )],
                _ => vec![ok(id, json!({}))],
            },
        )
        .await;
    assert_eq!(
        thread.editors().await.unwrap(),
        vec!["cursor".to_owned(), "vscode".to_owned()]
    );
    thread.open_in_editor("vscode").await.unwrap();
    assert_eq!(
        opened.lock().unwrap().as_slice(),
        [json!({"cwd": thread.folder(), "editor": "vscode"})]
    );
    let load = thread.host_resources().await.unwrap();
    assert_eq!(load.cpu_utilization, Some(0.25));
    assert_eq!((load.cpu_count, load.total_memory_bytes), (8, 16));
    assert_eq!(load.disk_free_bytes, Some(100));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_checkout_file_is_written_opened_and_revealed_through_t3_inside_its_folder() {
    let calls = std::sync::Arc::new(std::sync::Mutex::new(Vec::<(String, Value)>::new()));
    let seen = calls.clone();
    let (_fake, thread) =
        follow_answering(
            projection(json!({})),
            1,
            move |tag, payload, id| match tag {
                "server.getConfig" => vec![ok(
                    id,
                    json!({"availableEditors": ["vscode", "file-manager"],
                       "shellRevealInFileManager": true, "shellRevealInFileManagerKind": "finder",
                       "remoteOpenTargets": [
                           {"kind": "tailscale", "host": "box.tail.ts.net", "username": "ann"},
                           {"kind": "mdns", "host": "box.local"},
                           {"kind": "ftp", "host": "x"},
                           {"kind": "mdns", "host": "box/../x"},
                           {"kind": "mdns", "host": "box.local", "username": "a b"},
                           {"kind": "mdns", "host": "-Elog"},
                           {"kind": "mdns", "host": "box.local", "username": "-oX"}]}),
                )],
                "shell.openInEditor" | "projects.writeFile" => {
                    seen.lock().unwrap().push((tag.to_owned(), payload.clone()));
                    vec![ok(id, json!({"relativePath": "notes.md"}))]
                }
                _ => vec![ok(id, json!({}))],
            },
        )
        .await;
    let shell = thread.file_shell().await.unwrap();
    assert_eq!(shell.folder, thread.folder());
    assert_eq!(shell.reveal.as_deref(), Some("finder"));
    assert_eq!(
        shell.remote_targets,
        vec![
            crate::RemoteOpenTarget {
                kind: "tailscale".to_owned(),
                host: "box.tail.ts.net".to_owned(),
                username: Some("ann".to_owned()),
            },
            crate::RemoteOpenTarget {
                kind: "mdns".to_owned(),
                host: "box.local".to_owned(),
                username: None,
            },
        ]
    );
    thread.files().write("notes.md", "# Notes\n").await.unwrap();
    thread
        .open_path("src/main.rs", "vscode", false)
        .await
        .unwrap();
    thread
        .open_path("src/main.rs", "file-manager", true)
        .await
        .unwrap();
    assert!(
        thread
            .open_path("../outside", "vscode", false)
            .await
            .is_err()
    );
    assert!(
        thread
            .open_path("/etc/hosts", "vscode", false)
            .await
            .is_err()
    );
    let target = std::path::Path::new(&thread.folder())
        .join("src/main.rs")
        .to_string_lossy()
        .into_owned();
    assert_eq!(
        calls.lock().unwrap().as_slice(),
        [
            (
                "projects.writeFile".to_owned(),
                json!({"cwd": thread.folder(), "relativePath": "notes.md", "contents": "# Notes\n"})
            ),
            (
                "shell.openInEditor".to_owned(),
                json!({"cwd": target, "editor": "vscode"})
            ),
            (
                "shell.openInEditor".to_owned(),
                json!({"cwd": target, "editor": "file-manager", "reveal": true})
            ),
        ]
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_server_without_reveal_offers_no_file_manager_kind() {
    let (_fake, thread) = follow_answering(projection(json!({})), 1, |tag, _, id| match tag {
        "server.getConfig" => vec![ok(
            id,
            json!({"availableEditors": [], "shellRevealInFileManager": false,
                   "shellRevealInFileManagerKind": "finder"}),
        )],
        _ => vec![ok(id, json!({}))],
    })
    .await;
    assert_eq!(thread.file_shell().await.unwrap().reveal, None);
}
