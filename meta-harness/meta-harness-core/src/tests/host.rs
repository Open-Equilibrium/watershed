use std::path::{Path, PathBuf};

use super::{Dir, put, read};
use crate::host::{
    Catalog, ProviderSkill, SlashCommand, catalog_of, thread_summary, write_settings,
};
use crate::{AcpAgent, ChecksState, PullRequestState, ThreadPullRequest};

fn home() -> Dir {
    let home = Dir::new();
    std::fs::create_dir(home.join("userdata")).unwrap();
    home
}

fn settings(home: &Path) -> PathBuf {
    home.join("userdata").join("settings.json")
}

fn agent() -> AcpAgent {
    AcpAgent {
        id: "scripted".to_owned(),
        command: PathBuf::from("/usr/bin/python3"),
        args: vec!["agent.py".to_owned()],
        models: vec!["scripted".to_owned()],
    }
}

#[test]
fn an_unreadable_settings_file_is_kept_and_reported() {
    for text in [
        "{not json",
        "[]",
        "null",
        r#"{"providerInstances":[]}"#,
        r#"{"providerInstances":"x"}"#,
    ] {
        let home = home();
        put(settings(&home), text);
        assert!(write_settings(&home, &[agent()]).is_err(), "{text}");
        assert_eq!(read(&settings(&home)), text);
    }
}

#[cfg(unix)]
#[test]
fn a_replaced_settings_file_stays_owner_only() {
    use std::os::unix::fs::PermissionsExt;

    let home = home();
    std::fs::write(settings(&home), r#"{"theme":"dark"}"#).unwrap();
    std::fs::set_permissions(settings(&home), std::fs::Permissions::from_mode(0o600)).unwrap();
    write_settings(&home, &[agent()]).unwrap();
    let mode = std::fs::metadata(settings(&home))
        .unwrap()
        .permissions()
        .mode();
    assert_eq!(mode & 0o777, 0o600);
}

#[test]
fn a_provider_offers_the_commands_and_enabled_skills_of_the_folder_it_is_asked_about() {
    let config = serde_json::json!({"providers": [{
        "instanceId": "claudeAgent",
        "slashCommands": [{"name": "machine-wide"}],
        "skills": [],
        "workspaceSnapshots": [
            {"cwd": "/work/other", "slashCommands": [{"name": "elsewhere"}], "skills": []},
            {
                "cwd": "/work/app",
                "slashCommands": [{"name": "review", "description": "Review the diff"}],
                "skills": [
                    {"name": "deploy", "description": "Ship it", "path": "/skills/deploy", "enabled": true},
                    {"name": "retired", "path": "/skills/retired", "enabled": false},
                ],
            },
        ],
    }]});
    assert_eq!(
        catalog_of(&config, "/work/app", "claudeAgent"),
        Catalog {
            commands: vec![SlashCommand {
                name: "review".to_owned(),
                description: "Review the diff".to_owned(),
            }],
            skills: vec![ProviderSkill {
                name: "deploy".to_owned(),
                description: "Ship it".to_owned(),
            }],
        }
    );
    assert_eq!(
        catalog_of(&config, "/work/app", "otherAgent"),
        Catalog::default()
    );
}

fn linked(
    number: u64,
    head: &str,
    linked_at: &str,
    source: &str,
    snapshot: serde_json::Value,
) -> serde_json::Value {
    let mut snapshot = snapshot;
    snapshot["headBranch"] = serde_json::json!(head);
    serde_json::json!({"host": "github.com", "repository": "owner/repo", "number": number,
        "url": format!("https://github.com/owner/repo/pull/{number}"), "source": source,
        "linkedAt": linked_at, "snapshot": snapshot})
}

#[test]
fn a_listed_thread_carries_the_newest_linked_pull_request_of_its_branch() {
    let open = serde_json::json!({"state": "open", "isDraft": false, "checksState": "passing"});
    let draft = serde_json::json!({"state": "open", "isDraft": true, "checksState": "pending"});
    let thread = |branch: &str, pulls: serde_json::Value| {
        thread_summary(
            &serde_json::json!({"id": "thread-1", "title": "Fix it", "branch": branch,
            "pullRequests": pulls}),
        )
        .pull_request
    };
    let pulls = serde_json::json!([
        linked(9, "feature", "2026-12-05T10:00:00.000Z", "agent", draft),
        linked(
            7,
            "feature",
            "2026-12-01T10:00:00.000Z",
            "manual",
            open.clone()
        ),
        linked(
            11,
            "other",
            "2026-12-10T10:00:00.000Z",
            "created",
            open.clone()
        ),
        linked(
            12,
            "feature",
            "2026-12-20T10:00:00.000Z",
            "stack-dismissed",
            open.clone()
        ),
    ]);
    assert_eq!(
        thread("feature", pulls.clone()),
        Some(ThreadPullRequest {
            number: 9,
            state: PullRequestState::Draft,
            checks: ChecksState::Running,
        })
    );
    assert_eq!(thread("main", pulls), None);
    for (state, draft, checks, expected) in [
        (
            "merged",
            true,
            serde_json::json!("failing"),
            (PullRequestState::Merged, ChecksState::Failing),
        ),
        (
            "closed",
            false,
            serde_json::Value::Null,
            (PullRequestState::Closed, ChecksState::None),
        ),
        (
            "open",
            false,
            serde_json::json!("passing"),
            (PullRequestState::Open, ChecksState::Passing),
        ),
    ] {
        let snapshot = serde_json::json!({"state": state, "isDraft": draft, "checksState": checks});
        let pulls = serde_json::json!([linked(
            3,
            "feature",
            "2026-12-01T10:00:00.000Z",
            "manual",
            snapshot
        )]);
        let found = thread("feature", pulls).expect("the branch's pull request");
        assert_eq!((found.state, found.checks), expected, "{state}");
    }
    let unsynced = serde_json::json!([{"host": "github.com", "repository": "owner/repo", "number": 4,
        "url": "u", "source": "manual", "linkedAt": "2026-12-01T10:00:00.000Z", "snapshot": null}]);
    assert_eq!(thread("feature", unsynced), None);
}

#[tokio::test(flavor = "multi_thread")]
async fn git_projects_are_the_projects_with_a_remote_read_without_waiting_for_the_others() {
    let fake = super::fake_t3::Fake::start(|tag, _, id| match tag {
        "orchestration.subscribeShell" => vec![super::fake_t3::chunk(
            id,
            vec![serde_json::json!({"snapshot": {"projects": [
                {"id": "p-1", "title": "api", "workspaceRoot": "/api", "deletedAt": null,
                    "repositoryIdentity": {"locator": {"remoteUrl": "git@github.com:o/api.git"}}},
                {"id": "p-2", "title": "notes", "workspaceRoot": "/notes", "deletedAt": null},
            ]}})],
        )],
        other => panic!("the Git projects asked T3 for {other}"),
    })
    .await;
    let projects = crate::host::projects::git_projects(&fake.client().await)
        .await
        .unwrap();
    assert_eq!(
        projects
            .iter()
            .map(|project| project.root.as_str())
            .collect::<Vec<_>>(),
        ["/api"]
    );
    assert_eq!(fake.payloads("orchestration.subscribeShell").len(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_worktree_is_removed_only_if_no_other_thread_joined_it_while_its_thread_was_deleted() {
    use super::fake_t3::{Fake, ok};
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    for (joined, removed) in [(vec!["thread-2"], false), (vec![], true)] {
        let deleted = Arc::new(AtomicBool::new(false));
        let seen = deleted.clone();
        let fake = Fake::start(move |tag, payload, id| {
            let users = match tag {
                "orchestration.dispatchCommand" if payload["type"] == "thread.delete" => {
                    seen.store(true, Ordering::SeqCst);
                    serde_json::json!({})
                }
                "orchestration.getWorktreeThreadIds" if seen.load(Ordering::SeqCst) => {
                    serde_json::json!({"threadIds": joined.clone()})
                }
                "orchestration.getWorktreeThreadIds" => {
                    serde_json::json!({"threadIds": ["thread-1"]})
                }
                _ => serde_json::json!({}),
            };
            vec![ok(id, users)]
        })
        .await;
        let thread: crate::ThreadSummary = serde_json::from_value(serde_json::json!({
            "id": "thread-1", "title": "Build it", "updated_ms": null, "branch": "feature",
            "worktree": "/repo-worktree", "running": false, "archived": false, "visited_ms": null,
        }))
        .unwrap();

        crate::host::delete_thread(&fake.client().await, "/repo", &thread, true)
            .await
            .unwrap();

        let deletes: Vec<_> = fake
            .payloads("orchestration.dispatchCommand")
            .into_iter()
            .filter(|p| p["type"] == "thread.delete")
            .map(|p| p["threadId"].clone())
            .collect();
        assert_eq!(deletes, [serde_json::json!("thread-1")]);
        let removals: Vec<_> = fake
            .payloads("vcs.removeWorktree")
            .into_iter()
            .map(|p| (p["cwd"].clone(), p["path"].clone()))
            .collect();
        let expected = if removed {
            vec![(
                serde_json::json!("/repo"),
                serde_json::json!("/repo-worktree"),
            )]
        } else {
            vec![]
        };
        assert_eq!(removals, expected, "{removed}");
    }
}
