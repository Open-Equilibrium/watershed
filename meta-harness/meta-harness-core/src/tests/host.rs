use std::path::PathBuf;

use serde_json::{Value, json};

use super::fake_t3::{Fake, ok};
use super::thread_sets::opened;
use super::{Dir, put, read};
use crate::host::{providers_of, thread_summary, write_settings};
use crate::service::sets::ThreadSets;
use crate::t3::answer::Answer;
use crate::{
    AcpAgent, ModelChoice, ModelOption, ModelOptionChoice, OptionValue, Outgoing, Permissions,
    SetChoice, StartThread, ToolChanges, Workspace,
};

pub(super) fn start() -> StartThread {
    StartThread {
        text: "Go".to_owned(),
        model: ModelChoice {
            instance: "scripted".to_owned(),
            model: "scripted".to_owned(),
            options: Vec::new(),
        },
        workspace: Workspace::Checkout,
        permissions: Permissions::Auto,
        message_id: None,
        thread: None,
        device_calls: false,
        title: None,
        set: SetChoice::Default,
        changes: ToolChanges::default(),
        outgoing: Outgoing::default(),
    }
}

#[test]
fn an_unreadable_settings_file_is_kept_and_a_replaced_one_stays_owner_only() {
    let agent = AcpAgent {
        id: "scripted".to_owned(),
        command: PathBuf::from("/usr/bin/python3"),
        args: vec!["agent.py".to_owned()],
        models: vec!["scripted".to_owned()],
    };
    for text in [
        "{not json",
        "[]",
        r#"{"providerInstances":[]}"#,
        r#"{"theme":"dark"}"#,
    ] {
        let home = Dir::new();
        let settings = home.join("userdata").join("settings.json");
        put(&settings, text);
        let written = write_settings(&home, std::slice::from_ref(&agent), &Default::default());
        assert_eq!(written.is_ok(), text.contains("theme"), "{text}");
        if written.is_err() {
            assert_eq!(read(&settings), text);
        }
        #[cfg(unix)]
        if written.is_ok() {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&settings).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }
    }
}

#[test]
fn startup_adds_only_saved_managed_commands_to_the_eager_list() {
    let home = Dir::new();
    let file = home.join("userdata/settings.json");
    let managed = ["relay", "command", "web", "gone"]
        .map(str::to_owned)
        .into();
    let command = json!({"enabled": false, "transport": {"type": "stdio"}});
    let mut settings = json!({
        "mcpServers": {"own": command, "relay": command, "command": command,
                       "web": {"transport": {"type": "http"}}},
        "eagerMcpServers": ["other", "command"],
        "providerInstances": {"mine": {"enabled": false}}
    });
    put(&file, settings.to_string());
    write_settings(&home, &[], &managed).unwrap();
    settings["eagerMcpServers"] = json!(["other", "command", "relay"]);
    assert_eq!(
        serde_json::from_str::<Value>(&read(&file)).unwrap(),
        settings
    );
    let saved = serde_json::to_string_pretty(&settings).unwrap();
    put(&file, &saved);
    write_settings(&home, &[], &managed).unwrap();
    assert_eq!(read(&file), saved);

    for invalid in [json!("other"), json!(["command", 1])] {
        settings["eagerMcpServers"] = invalid;
        let saved = settings.to_string();
        put(&file, &saved);
        assert!(write_settings(&home, &[], &managed).is_err());
        assert_eq!(read(&file), saved);
    }
}

fn level(id: &str, label: &str, description: Option<&str>) -> ModelOptionChoice {
    ModelOptionChoice {
        id: id.to_owned(),
        label: label.to_owned(),
        description: description.map(str::to_owned),
    }
}

#[test]
fn a_model_carries_every_option_t3_offers_with_its_role_marks_and_state() {
    let config = json!({"providers": [{
        "instanceId": "claudeAgent",
        "driver": "claudeAgent",
        "models": [{
            "slug": "claude-opus-5-5",
            "name": "Claude Opus 5.5",
            "badge": "new",
            "capabilities": {"optionDescriptors": [
                {
                    "id": "level", "label": "Thought level", "type": "select", "role": "reasoning",
                    "options": [
                        {"id": "low", "label": "Low", "description": "Quick"},
                        {"id": "high", "label": "High", "isDefault": true},
                        {"id": "ultrathink", "label": "Ultrathink"},
                    ],
                    "currentValue": "low",
                    "promptInjectedValues": ["ultrathink"],
                },
                {"id": "fastMode", "label": "Fast Mode", "type": "boolean", "currentValue": true},
                {"id": "ultracode", "label": "Ultracode", "type": "boolean"},
            ]},
        }],
    }]});
    let providers = providers_of(&config);
    assert_eq!(providers[0].driver, "claudeAgent");
    let model = &providers[0].models[0];
    assert!(model.is_new);
    assert!(!model.is_legacy);
    let toggle = |id: &str, label: &str, current: Option<&str>| ModelOption {
        id: id.to_owned(),
        label: label.to_owned(),
        role: None,
        toggle: true,
        choices: Vec::new(),
        default: None,
        current: current.map(str::to_owned),
    };
    assert_eq!(
        model.options,
        [
            ModelOption {
                id: "level".to_owned(),
                label: "Thought level".to_owned(),
                role: Some("reasoning".to_owned()),
                toggle: false,
                choices: vec![
                    level("low", "Low", Some("Quick")),
                    level("high", "High", None)
                ],
                default: Some("high".to_owned()),
                current: Some("low".to_owned()),
            },
            toggle("fastMode", "Fast Mode", Some("true")),
            toggle("ultracode", "Ultracode", None),
        ]
    );
}

#[test]
fn a_number_with_a_note_behind_it_is_no_short_name_of_a_model() {
    let model = json!({"slug": "m", "name": "GPT 5.6 (Preview)"});
    let one = json!({"instanceId": "one", "driver": "codex", "models": [model]});
    let listed = providers_of(&json!({"providers": [one]}));
    assert_eq!(listed[0].models[0].short_name, None);
}

#[test]
fn a_switched_option_reaches_t3_and_comes_back_as_on_or_off() {
    let sent = json!({
        "instanceId": "claudeAgent",
        "model": "claude-opus-5-5",
        "options": [{"id": "effort", "value": "high"}, {"id": "fastMode", "value": true}],
    });
    let choice = ModelChoice::read(&sent).unwrap();
    assert_eq!(
        choice.options,
        [
            ("effort".to_owned(), OptionValue::Text("high".to_owned())),
            ("fastMode".to_owned(), OptionValue::Toggle(true)),
        ]
    );
    assert_eq!(choice.to_t3(), sent);
}

#[test]
fn a_listed_thread_counts_its_terminals_and_names_earlier_providers_and_its_newest_pull_request() {
    let linked = |number: u64, at: &str| {
        json!({"number": number, "linkedAt": at,
            "snapshot": {"headBranch": "feature", "state": "open"}})
    };
    let listed = json!({"id": "thread-1", "providerInstanceId": "work",
        "modelSelection": {"instanceId": "codex", "model": "gpt-6.3"},
        "providerInstanceHistory": ["claude", "work", "codex"], "branch": "feature",
        "pullRequests": [linked(9, "2026-12-05T10:00:00.000Z"),
            linked(7, "2026-12-01T10:00:00.000Z")]});
    let thread = thread_summary(&listed, None);
    assert_eq!(thread.earlier_providers, ["claude", "codex"]);
    assert_eq!(thread.pull_request.map(|pull| pull.number), Some(9));
    let terminal = json!({"threadId": "thread-1", "hasRunningSubprocess": true});
    let metadata = json!({"terminals": [terminal.clone(), terminal]});
    let running = crate::thread_signals::running_terminals(Some(&metadata));
    assert_eq!(running["thread-1"], 2);
}

#[test]
fn a_host_names_its_providers_and_says_which_look_alike() {
    use crate::host::notices::after;
    use crate::{HostNotices, ProviderLabel};

    let codex = |id: &str, enabled: bool| {
        json!({"instanceId": id, "driver": "codex", "enabled": enabled,
            "models": [{"slug": "gpt-6.3", "name": "GPT-6.3"}]})
    };
    let mut claude = json!({"instanceId": "claude", "driver": "claudeAgent",
        "displayName": "Claude", "models": [
            {"slug": "claude-opus-5-5", "name": "Claude Opus 5.5"}]});
    let told = |providers: Value| {
        let event = json!({"type": "providerStatuses", "payload": {"providers": providers}});
        after(&HostNotices::default(), &event).unwrap().providers
    };
    let alike = |labels: &[ProviderLabel]| -> Vec<bool> {
        labels.iter().map(|label| label.told_apart).collect()
    };
    let labels = told(json!([claude, codex("codex", true), codex("old", false)]));
    assert_eq!(alike(&labels), [false, false, true]);
    assert_eq!(
        (&*labels[0].name, &*labels[0].models[0].name),
        ("Claude", "Opus 5.5")
    );
    assert_eq!(
        (&*labels[1].name, &*labels[1].models[0].name),
        ("codex", "GPT-6.3")
    );
    claude["accentColor"] = json!("#12abEF");
    let labels = told(json!([claude, codex("codex", true), codex("work", true)]));
    assert_eq!(alike(&labels), [true, true, true]);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_worktree_is_removed_only_if_no_other_thread_joined_it_while_its_thread_was_deleted() {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    for (joined, removed) in [(vec!["thread-2"], false), (vec![], true)] {
        let deleted = Arc::new(AtomicBool::new(false));
        let seen = deleted.clone();
        let fake = Fake::start(move |tag, payload, id| {
            let answer = match tag {
                "orchestration.dispatchCommand" if payload["type"] == "thread.delete" => {
                    seen.store(true, Ordering::SeqCst);
                    json!({})
                }
                "orchestration.getWorktreeThreadIds" if seen.load(Ordering::SeqCst) => {
                    json!({"threadIds": joined.clone()})
                }
                "orchestration.getWorktreeThreadIds" => json!({"threadIds": ["thread-1"]}),
                _ => json!({}),
            };
            vec![ok(id, answer)]
        })
        .await;
        let listed =
            json!({"id": "thread-1", "title": "Build it", "worktreePath": "/repo-worktree"});
        let thread = thread_summary(&listed, None);
        crate::host::delete_thread(&fake.client().await, "/repo", &thread, true)
            .await
            .unwrap();
        let deleted: Vec<_> = fake
            .payloads("orchestration.dispatchCommand")
            .into_iter()
            .filter(|p| p["type"] == "thread.delete")
            .map(|p| p["threadId"].clone())
            .collect();
        assert_eq!(deleted, ["thread-1"]);
        let removals: Vec<_> = fake
            .payloads("vcs.removeWorktree")
            .into_iter()
            .map(|p| (p["cwd"].clone(), p["path"].clone()))
            .collect();
        let expected = (json!("/repo"), json!("/repo-worktree"));
        assert_eq!(removals, vec![expected; usize::from(removed)]);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_side_chat_closed_unused_is_deleted_and_one_with_a_message_stays() {
    for kept in [false, true] {
        let fake = Fake::start(move |tag, _, id| match tag {
            "orchestration.getThreadLinkMetadata" if kept => {
                vec![ok(id, json!({"thread-1": {"projectId": "p1"}}))]
            }
            "orchestration.subscribeShell" => vec![super::fake_t3::chunk(
                id,
                vec![json!({"snapshot": {"projects": [{"id": "p1"}], "threads": []}})],
            )],
            _ => vec![ok(id, json!({}))],
        })
        .await;
        let gone = crate::host::delete_unused(&fake.client().await, "thread-1")
            .await
            .unwrap();
        assert_eq!(gone, !kept);
        let deleted: Vec<_> = fake
            .payloads("orchestration.dispatchCommand")
            .into_iter()
            .filter(|p| p["type"] == "thread.delete")
            .map(|p| (p["threadId"].clone(), p["onlyIfUnused"].clone()))
            .collect();
        assert_eq!(deleted, [(json!("thread-1"), json!(true))]);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_thread_that_started_but_cannot_be_followed_is_no_failed_launch() {
    use super::fake_t3::fail;
    const LAUNCH: &str = "orchestration.launchThread";
    let refused = |id: &str| fail(id, json!([{"_tag": "Die", "defect": "T3 stopped"}]));
    let project = async |refusing: &'static str| {
        let fake = Fake::start(move |tag, _, id| {
            vec![if tag == refusing {
                refused(id)
            } else {
                ok(id, json!({}))
            }]
        })
        .await;
        let project = crate::Project {
            client: fake.client().await,
            id: "p".to_owned(),
            root: "/repo".to_owned(),
        };
        (fake, project)
    };
    let (_dir, store) = opened();
    let threads = ThreadSets::default();
    let (_fake, dead) = project(LAUNCH).await;
    let using = dead.client.using("scripted").await.unwrap();
    let launched = threads.begin(&store, &dead, using, "t", None, start());
    assert!(launched.await.is_err());

    let (_fake, deaf) = project(super::thread::SUBSCRIBE).await;
    let using = deaf.client.using("scripted").await.unwrap();
    let launched = threads.begin(&store, &deaf, using, "t", None, start());
    launched.await.unwrap();
    let error = deaf.open_started("t").await.err().unwrap();
    assert!(error.starts_with("The thread t started"), "{error}");
}

#[test]
fn a_catalog_offers_only_the_skills_and_commands_a_thread_s_set_leaves_on() {
    let named = |names: &[&str]| -> Vec<_> {
        let entry = |name: &&str| json!({"name": name, "description": "", "enabled": true});
        names.iter().map(entry).collect()
    };
    let config = json!({
        "settings": {"disabledSkills": ["review", "Notes"]},
        "providers": [{"instanceId": "claude", "workspaceSnapshots": [{"cwd": "/repo",
            "skills": named(&["Review", "notes", "liquid-tables"]),
            "slashCommands": named(&["review", "notes", "compact"])}]}],
    });
    let offered = |on: &[&str]| {
        let tools = crate::ToolChanges {
            skills: on.iter().map(|name| ((*name).to_owned(), true)).collect(),
            ..Default::default()
        };
        let catalog = crate::host::catalog_of(&config, "/repo", "claude", &tools);
        let skills: Vec<_> = catalog.skills.into_iter().map(|s| s.name).collect();
        let commands: Vec<_> = catalog.commands.into_iter().map(|c| c.name).collect();
        (skills.join(" "), commands.join(" "))
    };
    let pair = |skills: &str, commands: &str| (skills.to_owned(), commands.to_owned());
    assert_eq!(offered(&[]), pair("liquid-tables", "compact"));
    assert_eq!(
        offered(&["review"]),
        pair("Review liquid-tables", "review compact")
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn many_threads_are_looked_up_with_one_question() {
    let fake = Fake::start(|tag, _, id| match tag {
        "orchestration.subscribeShell" => {
            let projects =
                json!([{"id": "p"}, {"id": "gone", "deletedAt": "2026-01-01T00:00:00Z"}]);
            let snapshot = json!({"projects": projects, "threads": []});
            let snapshot = json!({"kind": "snapshot", "snapshot": snapshot});
            vec![super::fake_t3::chunk(id, vec![snapshot])]
        }
        _ => vec![ok(
            id,
            json!({"a": {"projectId": "p"}, "b": {"projectId": "gone"}, "c": {"projectId": null}}),
        )],
    })
    .await;
    let client = fake.client().await;
    let there = crate::host::existing_threads(&client, &["a", "b", "c", "d"]);
    let mut there: Vec<_> = there.await.unwrap().into_iter().collect();
    there.sort();
    assert_eq!(there, ["a", "c"]);
    let nobody = crate::host::existing_threads(&client, &[]).await.unwrap();
    assert!(nobody.is_empty());
    for tag in [
        "orchestration.getThreadLinkMetadata",
        "orchestration.subscribeShell",
    ] {
        assert_eq!(fake.payloads(tag).len(), 1, "{tag}");
    }
}

#[tokio::test]
async fn a_lookup_of_threads_t3_never_answers_ends_in_time() {
    let fake = Fake::start(|_, _, _| Vec::new()).await;
    let client = fake.client().await;
    tokio::time::pause();
    let known = crate::host::thread_known(&client, "a").await;
    assert!(known.is_err_and(|error| error.contains("in time")));
    let there = crate::host::thread_exists(&client, "a").await;
    assert!(there.is_err_and(|error| error.contains("in time")));
}

#[tokio::test(flavor = "multi_thread")]
async fn retrying_a_full_access_start_never_raises_an_unused_thread() {
    use super::thread::{follow_answering, projection};
    for mode in [
        "approval-required",
        "auto",
        "auto-accept-edits",
        "unknown",
        "full-access",
    ] {
        let mut snapshot = projection(json!({}));
        snapshot["thread"]["runtimeMode"] = json!(mode);
        let (fake, left) = follow_answering(snapshot, 1, |_, _, id| vec![ok(id, json!({}))]).await;
        let project = crate::Project {
            client: left.client.clone(),
            id: "p".into(),
            root: "/repo".into(),
        };
        let using = project.client.using("scripted").await.unwrap();
        let launch = project
            .prepare(
                &using,
                "thread-1",
                Some(left),
                StartThread {
                    permissions: Permissions::FullAccess,
                    ..start()
                },
                &ToolChanges::default(),
            )
            .await;
        assert_eq!(launch.is_ok(), mode == "full-access");
        let commands = fake.payloads("orchestration.dispatchCommand");
        assert!(
            commands
                .iter()
                .all(|c| c["type"] != "thread.runtime-mode.set")
        );
        if mode != "full-access" {
            assert!(commands.is_empty());
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_reused_launch_rechecks_after_preparation() {
    use super::fake_t3::chunk;
    use super::thread::{SUBSCRIBE, projection};
    use std::sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    };
    let restricted = Arc::new(AtomicBool::new(false));
    let mode = restricted.clone();
    let fake = Fake::start(move |tag, _, id| {
        if tag != SUBSCRIBE {
            return vec![ok(id, json!({}))];
        }
        let mut snapshot = projection(json!({}));
        snapshot["thread"]["runtimeMode"] = json!(if mode.load(Ordering::SeqCst) {
            "auto"
        } else {
            "full-access"
        });
        vec![chunk(
            id,
            vec![json!({"kind":"snapshot","snapshotSequence":1,"projection":snapshot})],
        )]
    })
    .await;
    let project = crate::Project {
        client: fake.client().await,
        id: "p".into(),
        root: "/repo".into(),
    };
    let using = project.client.using("scripted").await.unwrap();
    let left = project.open("thread-1").await.unwrap();
    let start = StartThread {
        permissions: Permissions::FullAccess,
        ..start()
    };
    let launch = project
        .prepare(
            &using,
            "thread-1",
            Some(left),
            start,
            &ToolChanges::default(),
        )
        .await
        .unwrap();
    restricted.store(true, Ordering::SeqCst);
    assert!(project.launch(using, "thread-1", launch).await.is_err());
    assert!(fake.payloads("orchestration.launchThread").is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn malformed_favorites_clear_the_whole_list() {
    let fake = Fake::start(|_, _, id| {
        vec![ok(
            id,
            json!({"settings":{"favorites":[
            {"provider":"one","model":"a"},{"provider":"two"}]}}),
        )]
    })
    .await;
    assert!(fake.host().await.favorites().await.unwrap().is_empty());
}
