use serde_json::{Value, json};

use super::fake_t3::{chunk, ok};
use super::git::checkout_in;
use crate::git::issue::{IssueQuery, IssueRef};

fn shell() -> Value {
    json!({"snapshot": {
        "projects": [{"id": "project-1", "workspaceRoot": "/repo", "deletedAt": null,
            "repositoryIdentity": {"canonicalKey": "github.com/owner/repo", "provider": "github",
                "owner": "owner", "name": "repo"}}],
        "threads": [{"id": "thread-1", "projectId": "project-1", "deletedAt": null}],
    }})
}

fn issue() -> Value {
    json!({
        "tracker": "github", "host": "github.com", "scope": "owner/repo", "key": "7",
        "displayKey": "#7", "title": "Crash on start", "url": "https://github.com/owner/repo/issues/7",
        "author": {"login": "octo", "name": null, "avatarUrl": null},
        "state": {"category": "open", "name": "Open"},
        "createdAt": "2026-11-15T09:00:00.000Z", "updatedAt": "2026-11-16T10:00:00.000Z",
        "closedAt": null,
        "assignees": [{"login": "ana", "name": null, "avatarUrl": null}],
        "labels": [{"name": "bug", "color": "d73a4a"}],
        "commentCount": 3,
        "body": "It crashes when the app starts.",
    })
}

#[tokio::test(flavor = "multi_thread")]
async fn the_issue_list_asks_t3_for_the_project_with_its_state_involvement_and_search() {
    let mut entry = issue();
    entry["projectId"] = json!("project-1");
    entry["projectTitle"] = json!("repo");
    let listing = json!({
        "viewers": {}, "trackers": [], "nextCursors": {},
        "entries": [entry],
        "errors": [{"projectId": "project-2", "projectTitle": "other", "message": "No token."}],
    });
    let (fake, git) = checkout_in(
        move |tag, _, id| match tag {
            "orchestration.subscribeShell" => vec![chunk(id, vec![shell()])],
            "issues.list" => vec![ok(id, listing.clone())],
            other => panic!("the issues page asked T3 for {other}"),
        },
        Some("thread-1"),
    )
    .await;
    let query = IssueQuery {
        state: "open".to_owned(),
        involvement: "assigned".to_owned(),
        query: Some("crash".to_owned()),
    };
    let listed = git.issues(&query).await.unwrap();
    assert_eq!(listed.issues.len(), 1);
    assert_eq!(listed.issues[0].display_key, "#7");
    assert_eq!(listed.issues[0].title, "Crash on start");
    assert_eq!(listed.issues[0].state, "open");
    assert_eq!(listed.issues[0].assignees, ["ana"]);
    assert_eq!(listed.issues[0].labels, ["bug"]);
    assert_eq!(listed.issues[0].comments, 3);
    assert_eq!(listed.problems, ["No token."]);
    assert_eq!(
        fake.payloads("issues.list"),
        vec![json!({
            "projectId": "project-1", "state": "open", "involvement": "assigned",
            "limit": 50, "query": "crash",
        })]
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn an_issue_detail_reads_its_body_from_t3_by_the_reference_the_list_named() {
    let (fake, git) = checkout_in(
        move |tag, _, id| match tag {
            "orchestration.subscribeShell" => vec![chunk(id, vec![shell()])],
            "issues.detail" => vec![ok(id, issue())],
            other => panic!("the issue page asked T3 for {other}"),
        },
        Some("thread-1"),
    )
    .await;
    let reference = IssueRef {
        tracker: "github".to_owned(),
        host: "github.com".to_owned(),
        scope: "owner/repo".to_owned(),
        key: "7".to_owned(),
    };
    let detail = git.issue(&reference).await.unwrap();
    assert_eq!(detail.body, "It crashes when the app starts.");
    assert_eq!(detail.summary.title, "Crash on start");
    assert_eq!(
        fake.payloads("issues.detail"),
        vec![json!({
            "projectId": "project-1", "tracker": "github", "host": "github.com",
            "scope": "owner/repo", "key": "7",
        })]
    );
}
