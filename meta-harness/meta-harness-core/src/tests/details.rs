use crate::api::ThreadCall::*;
use serde_json::{Value, json};

use super::fake_t3::{chunk, ok};
use super::thread::{follow_answering, projection};
use super::within;
use crate::thread::{Delivery, Pace, RunStatus};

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
        json!(servers.current()),
        json!([
            {"host":"localhost","port":5173,"url":"http://localhost:5173/","process":"vite","pid":4242,"terminal":true},
            {"host":"localhost","port":3000,"url":"http://localhost:3000/","process":null,"pid":4343,"terminal":false}
        ])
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

    thread
        .forward(&StopServer {
            pid: 4242,
            port: 5173,
        })
        .await
        .unwrap();
    assert_eq!(
        fake.payloads("preview.stopLocalServer"),
        vec![json!({"pid": 4242, "port": 5173})]
    );
}

fn tasks() -> Value {
    json!({"tasks": [
        {"id": "task-1", "createdAt": "2026-01-01T00:00:00.000Z", "title": "Nightly\u{202e}check", "prompt": "check", "enabled": true,
         "schedule": {"type": "fixed_time", "timeOfDay": "09:30", "weekdays": [1, 3]},
         "projectId": "project-1", "threadId": "thread-1", "threadMode": "continue",
         "runtimeMode": "full-access", "nextRunAt": "2099-01-01T09:30:00.000Z", "lastRunAt": null, "lastRunStatus": "never",
         "lastRunError": null, "runCount": 0, "blockedByPolicy": null},
        {"id": "task-2", "createdAt": "2026-01-02T00:00:00.000Z", "title": "Poll", "prompt": "poll", "enabled": false,
         "schedule": {"type": "interval", "everyMs": 300000}, "projectId": "project-1",
         "threadId": "thread-1", "threadMode": "continue", "runtimeMode": "approval-required", "nextRunAt": null,
         "lastRunAt": "2026-11-15T10:00:00.000Z", "lastRunStatus": "failed", "lastRunError": "boom",
         "runCount": 2, "blockedByPolicy": "Webhooks are disabled by policy."},
        {"id": "task-3", "createdAt": "2026-01-02T00:00:00.000Z", "title": "Elsewhere", "prompt": "x", "enabled": true,
         "schedule": {"type": "once", "runAt": "2099-02-02T10:00:00+01:00"}, "projectId": "project-1",
         "threadId": "thread-2", "threadMode": "continue", "nextRunAt": null, "lastRunAt": null,
         "lastRunStatus": "succeeded", "lastRunError": null, "runCount": 1},
    ]})
}

#[tokio::test(flavor = "multi_thread")]
async fn the_automations_of_a_thread_show_their_schedule_and_state_and_can_be_paused() {
    let (fake, thread) = follow_answering(projection(json!({})), 1, |tag, _, id| match tag {
        TASKS => vec![chunk(id, vec![tasks()])],
        _ => vec![ok(id, json!({"task": tasks()["tasks"][1]}))],
    })
    .await;
    let automations = thread.automations().await.unwrap().current();
    assert_eq!(
        json!(automations),
        json!([
            {"id":"task-1","created_at":"2026-01-01T00:00:00.000Z","title":"Nightly\u{202e}check","enabled":true,"runtime_mode":"full-access",
             "schedule":{"kind":"FixedTime","every_ms":null,"time_of_day":"09:30","weekdays":[1,3],"run_at":null},
             "next_run_ms":4070943000000_u64,"last_run":"Never","blocked_by_policy":null,"delivery":"queue"},
            {"id":"task-2","created_at":"2026-01-02T00:00:00.000Z","title":"Poll","enabled":false,"runtime_mode":"approval-required",
             "schedule":{"kind":"Interval","every_ms":300000,"time_of_day":null,"weekdays":[],"run_at":null},
             "next_run_ms":null,"last_run":"Failed","blocked_by_policy":"Webhooks are disabled by policy.","delivery":"queue"}
        ])
    );
    let enable = |id: &str, created_at: &str| SetAutomationEnabled {
        id: id.into(),
        created_at: created_at.into(),
        enabled: true,
    };
    let made = "2026-01-02T00:00:00.000Z";
    for (id, stale) in [
        ("task-2", "2026-01-01T00:00:00.000Z"),
        ("task-2", ""),
        ("task-3", made),
        ("gone", made),
    ] {
        let refused = thread.forward(&enable(id, stale)).await;
        assert_eq!(refused.unwrap_err(), crate::TASK_CHANGED);
    }
    thread.forward(&enable("task-2", made)).await.unwrap();
    assert_eq!(
        fake.payloads("scheduledTasks.setEnabled"),
        vec![json!({"id": "task-2", "enabled": true})]
    );
}

#[test]
fn an_automation_waits_in_the_queue_or_steers_and_says_that_its_run_is_still_queued() {
    let shown = |more: Value| {
        let mut task = tasks()["tasks"][2].clone();
        for (key, value) in more.as_object().unwrap() {
            task[key] = value.clone();
        }
        let automation = crate::thread::routine(&task).unwrap();
        (automation.last_run, automation.delivery)
    };
    let queue = Some(Delivery::Queue);
    assert_eq!(
        shown(json!({"lastRunQueued": true, "sendMode": "auto"})),
        (RunStatus::Queued, Some(Delivery::SteerOrStart))
    );
    let running = shown(json!({"lastRunInProgress": true}));
    assert_eq!(running, (RunStatus::Running, queue));
    let failed = shown(json!({"lastRunStatus": "failed", "lastRunQueued": true}));
    assert_eq!(failed, (RunStatus::Failed, queue));
    let own_thread = shown(json!({"threadMode": "new_thread", "sendMode": "auto"}));
    assert_eq!(own_thread, (RunStatus::Succeeded, None));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_new_delivery_is_saved_with_the_automation_as_it_stands_and_only_on_its_own_thread() {
    let (fake, thread) = follow_answering(projection(json!({})), 1, |tag, _, id| match tag {
        TASKS => {
            let mut listed = tasks();
            let mut own = listed["tasks"][1].clone();
            own["id"] = json!("task-4");
            own["threadMode"] = json!("new_thread");
            listed["tasks"][1]["creationSource"] = json!("mcp");
            listed["tasks"].as_array_mut().unwrap().push(own);
            vec![chunk(id, vec![listed])]
        }
        _ => vec![ok(id, json!({"task": tasks()["tasks"][1]}))],
    })
    .await;
    let deliver = |id: &str| SetAutomationDelivery {
        id: id.into(),
        created_at: "2026-01-02T00:00:00.000Z".into(),
        delivery: Delivery::SteerOrStart,
    };
    thread.forward(&deliver("task-2")).await.unwrap();
    let saved = fake.payloads("scheduledTasks.upsert").remove(0);
    let kept = [
        "id",
        "title",
        "prompt",
        "enabled",
        "schedule",
        "runtimeMode",
        "projectId",
        "threadId",
        "threadMode",
        "creationSource",
        "sendMode",
        "requireExisting",
    ]
    .map(|key| saved[key].clone());
    assert_eq!(
        json!(kept),
        json!(["task-2", "Poll", "poll", false, {"type": "interval", "everyMs": 300000},
            "approval-required", "project-1", "thread-1", "continue", null, "auto", true])
    );
    for refused in ["task-3", "task-4"] {
        assert!(
            thread.forward(&deliver(refused)).await.is_err(),
            "{refused}"
        );
    }
    assert_eq!(fake.payloads("scheduledTasks.upsert").len(), 1);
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
async fn a_checkout_file_is_written_opened_and_revealed_through_t3_inside_its_folder() {
    let (fake, thread) = follow_answering(projection(json!({})), 1, |tag, _, id| match tag {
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
        "server.getHostResources" => vec![ok(
            id,
            json!({"sampledAt": 1, "cpuUtilization": 0.25, "cpuCount": 8,
                       "availableMemoryBytes": 4, "totalMemoryBytes": 16,
                       "diskFreeBytes": 100, "diskTotalBytes": 400}),
        )],
        _ => vec![ok(id, json!({}))],
    })
    .await;
    let shell = thread.file_shell().await.unwrap();
    assert_eq!(
        thread.forward(&Editors).await.unwrap(),
        json!(["vscode", "file-manager"])
    );
    thread
        .forward(&OpenInEditor("vscode".into()))
        .await
        .unwrap();
    assert_eq!(
        thread.forward(&HostResources).await.unwrap(),
        json!({
            "cpu_utilization":0.25,"cpu_count":8,"available_memory_bytes":4,"total_memory_bytes":16,
            "disk_free_bytes":100,"disk_total_bytes":400
        })
    );
    assert_eq!(shell.folder, thread.folder());
    assert_eq!(shell.reveal.as_deref(), Some("finder"));
    assert_eq!(
        json!(shell.remote_targets),
        json!([
            {"kind":"tailscale","host":"box.tail.ts.net","username":"ann"},
            {"kind":"mdns","host":"box.local","username":null}
        ])
    );
    let revision = crate::FileContents::revision("a🌍");
    assert_eq!(
        revision,
        "3:585549d2a325ec34d81d5dc03e15e024c36b033756430ba582adf1407e30d258"
    );
    thread
        .write_file_if("notes.md", "draft", &revision)
        .await
        .unwrap();
    thread.write_file("notes.md", "# Notes\n").await.unwrap();
    thread
        .open_path("src/main.rs", "vscode", false)
        .await
        .unwrap();
    thread
        .open_path("src/main.rs", "file-manager", true)
        .await
        .unwrap();
    for path in ["../outside", "/etc/hosts"] {
        assert!(thread.open_path(path, "vscode", false).await.is_err());
    }
    let target = std::path::Path::new(&thread.folder())
        .join("src/main.rs")
        .to_string_lossy()
        .into_owned();
    assert_eq!(
        fake.payloads("projects.writeFile"),
        [
            json!({"cwd":thread.folder(),"relativePath":"notes.md","contents":"draft","ifRevisions":[revision]}),
            json!({"cwd":thread.folder(),"relativePath":"notes.md","contents":"# Notes\n"})
        ]
    );
    assert_eq!(
        fake.payloads("shell.openInEditor"),
        [
            json!({"cwd":thread.folder(),"editor":"vscode"}),
            json!({"cwd":target,"editor":"vscode"}),
            json!({"cwd":target,"editor":"file-manager","reveal":true}),
        ]
    );
}

#[tokio::test]
async fn an_incomplete_task_list_cannot_authorize_a_delivery_edit() {
    let (fake, thread) = follow_answering(projection(json!({})), 1, |tag, _, id| match tag {
        TASKS => {
            let mut list = tasks();
            let duplicate = list["tasks"][1].clone();
            list["tasks"].as_array_mut().unwrap().push(duplicate);
            vec![chunk(id, vec![list])]
        }
        _ => vec![ok(id, json!({"task": {}}))],
    })
    .await;
    let edit = SetAutomationDelivery {
        id: "task-2".into(),
        created_at: "2026-01-02T00:00:00.000Z".into(),
        delivery: Delivery::SteerOrStart,
    };
    let result = thread.forward(&edit).await;
    assert!(fake.payloads("scheduledTasks.upsert").is_empty());
    assert!(result.is_err());
}
