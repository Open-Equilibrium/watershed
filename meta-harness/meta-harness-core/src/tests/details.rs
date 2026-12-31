use crate::api::ThreadCall::*;
use serde_json::{Value, json};

use super::fake_t3::{chunk, ok};
use super::thread::{follow_answering, projection};
use super::within;
use crate::thread::{Delivery, RunStatus};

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
async fn the_servers_of_a_thread_are_watched() {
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
             "next_run_ms":4070943000000_u64,"last_run":"Never","last_run_ms":null,"blocked_by_policy":null,"delivery":"queue"},
            {"id":"task-2","created_at":"2026-01-02T00:00:00.000Z","title":"Poll","enabled":false,"runtime_mode":"approval-required",
             "schedule":{"kind":"Interval","every_ms":300000,"time_of_day":null,"weekdays":[],"run_at":null},
             "next_run_ms":null,"last_run":"Failed","last_run_ms":1794736800000_u64,"blocked_by_policy":"Webhooks are disabled by policy.","delivery":"queue"}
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
        let refused = thread
            .change_automation(&enable(id, stale), &|_| Ok(()))
            .await;
        assert_eq!(refused.unwrap_err(), crate::TASK_CHANGED);
    }
    thread
        .change_automation(&enable("task-2", made), &|_| Ok(()))
        .await
        .unwrap();
    assert_eq!(
        fake.payloads("scheduledTasks.setEnabled"),
        vec![json!({"id": "task-2", "enabled": true})]
    );
    let mut queued = tasks()["tasks"][2].clone();
    queued["lastRunQueued"] = json!(true);
    let queued = crate::thread::routine(&queued).unwrap();
    assert_eq!(queued.last_run, RunStatus::Queued);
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
    thread
        .change_automation(&deliver("task-2"), &|_| Ok(()))
        .await
        .unwrap();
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
            thread
                .change_automation(&deliver(refused), &|_| Ok(()))
                .await
                .is_err(),
            "{refused}"
        );
    }
    assert_eq!(fake.payloads("scheduledTasks.upsert").len(), 1);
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
        _ => vec![ok(id, json!({}))],
    })
    .await;
    let shell = thread.file_shell().await.unwrap();
    assert_eq!(thread.editors().await.unwrap(), ["vscode", "file-manager"]);
    thread.open_in_editor("vscode").await.unwrap();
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
    let result = thread.change_automation(&edit, &|_| Ok(())).await;
    assert!(fake.payloads("scheduledTasks.upsert").is_empty());
    assert!(result.is_err());
}

#[tokio::test(flavor = "multi_thread")]
async fn malformed_answers_cannot_turn_into_writable_files_empty_matches_or_zero_counts() {
    let (_fake, thread) = follow_answering(projection(json!({})), 1, |tag, _, id| {
        let reply = match tag {
            "projects.readFile" => json!({"readOnly": null}),
            "projects.searchContents" => json!({"matches":[{"matchRanges":[{"start":1}]}]}),
            _ => json!({"cpuCount": "many"}),
        };
        vec![ok(id, reply)]
    })
    .await;
    let query = crate::ContentQuery {
        query: "x".into(),
        limit: 1,
        case_sensitive: false,
        whole_word: false,
        regex: false,
    };
    for (error, tag) in [
        (thread.read_file("x").await.err(), "projects.readFile"),
        (
            thread.search_files(&query).await.err(),
            "projects.searchContents",
        ),
        (
            thread.host_resources().await.err(),
            "server.getHostResources",
        ),
    ] {
        assert!(
            error.is_some_and(|e| e.starts_with(&format!("T3 answered {tag} unexpectedly: "))),
            "{tag}"
        );
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn project_scripts_require_a_text_id_but_can_use_defaults_before_the_project_arrives() {
    for project in [json!("p"), Value::Null] {
        let id_sent = project.clone();
        let (_fake, thread) = follow_answering(projection(json!({})), 1, move |tag, _, id| {
            if tag == super::git::SHELL {
                let snapshot =
                    json!({"threads":[{"id":"thread-1","projectId":id_sent}],"projects":[]});
                vec![chunk(id, vec![json!({"snapshot":snapshot})])]
            } else {
                vec![ok(
                    id,
                    json!({"settings":{"defaultProjectScripts":[{"id":"s","name":"Test"}]}}),
                )]
            }
        })
        .await;
        let result = thread.project_scripts().await;
        if project.is_string() {
            assert_eq!(result.unwrap()[0].id, "s");
        } else {
            let message = result.unwrap_err();
            assert!(message.contains("no project") && message.contains("thread"));
        }
    }
}
