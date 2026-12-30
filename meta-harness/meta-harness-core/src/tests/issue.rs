use serde_json::{Value, json};

use super::git::{Reply, SHELL, checkout, extended, shell, shell_on};
use crate::git::issue::{IssueEdit, IssueQuery, IssueRef};

const LIST: &str = "issues.list";
const LOOKUP: &str = "sourceControl.lookupRepository";

fn reference() -> IssueRef {
    IssueRef {
        project_id: "project-1".to_owned(),
        tracker: "github".to_owned(),
        host: "github.com".to_owned(),
        scope: "owner/repo".to_owned(),
        key: "7".to_owned(),
    }
}

fn scope(extra: Value) -> Value {
    let scope = json!({"projectId": "project-1", "tracker": "github", "host": "github.com",
        "scope": "owner/repo"});
    extended(scope, extra)
}

fn issue(extra: Value) -> Value {
    let issue = scope(json!({
        "key": "7", "displayKey": "#7", "title": "Crash on start", "url": "web",
        "projectTitle": "repo", "author": {"login": "octo"},
        "state": {"category": "open", "name": "Open"}, "createdAt": "2026-11-15",
        "updatedAt": "2026-11-16", "closedAt": null, "assignees": [{"login": "ana"}],
        "labels": [{"name": "bug"}], "commentCount": 3,
    }));
    extended(issue, extra)
}

fn summary() -> Value {
    json!({
        "reference": reference(), "project_title": "repo", "display_key": "#7",
        "title": "Crash on start", "url": "web", "state": "open", "state_name": "Open",
        "author": "octo", "created": "2026-11-15", "updated": "2026-11-16", "closed": null,
        "labels": ["bug"], "assignees": ["ana"], "comments": 3,
    })
}

#[tokio::test(flavor = "multi_thread")]
async fn the_issue_list_asks_t3_across_the_hosts_projects_with_t3s_filters() {
    let listing = json!({
        "trackers": [{"tracker": "github", "host": "github.com", "projectCount": 1},
            {"tracker": "linear", "host": "linear.app", "projectCount": 1, "configured": false,
                "detail": "Linear is not signed in."}],
        "nextCursors": {"github.com project-1": "page-3"},
        "entries": [issue(json!({})), issue(json!({"key": "8", "closedAt": "2026-11-17"}))],
        "errors": [{"projectId": "project-2", "projectTitle": "other", "message": "No token."}],
        "scopes": [scope(json!({}))],
    });
    let (fake, git) = checkout(vec![(SHELL, shell()), (LIST, Reply::Value(listing))]).await;
    let query = IssueQuery {
        state: "open".to_owned(),
        involvement: "assigned".to_owned(),
        query: Some(" crash ".to_owned()),
        labels: vec!["bug".to_owned()],
        assignee: Some("ana".to_owned()),
        sort: Some("created".to_owned()),
        hidden_projects: vec!["project-2".to_owned()],
        host: Some("github.com".to_owned()),
        ..IssueQuery::default()
    };
    let listed = git.issues(&query).await.unwrap();
    let mut closed = summary();
    closed["reference"]["key"] = json!("8");
    closed["closed"] = json!("2026-11-17");
    assert_eq!(
        json!(listed),
        json!({
            "issues": [summary(), closed],
            "problems": ["other: No token.", "Linear is not signed in."],
            "projects": [["project-1", "repo"]],
            "scopes": [reference().scope_ref()],
            "trackers": [
                {"tracker": "github", "host": "github.com", "projects": 1, "configured": true,
                    "detail": null},
                {"tracker": "linear", "host": "linear.app", "projects": 1, "configured": false,
                    "detail": "Linear is not signed in."}],
            "next_cursors": {"github.com project-1": "page-3"},
            "reason": null,
        })
    );
    let later = IssueQuery {
        cursors: listed.next_cursors,
        ..query
    };
    assert_eq!(git.issues(&later).await.unwrap().issues.len(), 2);
    assert_eq!(
        fake.payloads(SHELL).len(),
        1,
        "a later page needs no project names"
    );
    let of = |root: &str| IssueQuery {
        project: Some(root.to_owned()),
        ..IssueQuery::default()
    };
    git.issues(&of("/repo")).await.unwrap();
    assert_eq!(
        git.issues(&of("/elsewhere")).await.unwrap_err(),
        "T3 has no project at /elsewhere."
    );
    let first = json!({"state": "open", "involvement": "assigned", "limit": 50, "query": "crash",
        "labels": ["bug"], "assignee": "ana", "sort": "created",
        "excludeProjectIds": ["project-2"], "host": "github.com"});
    let cursors = json!({"cursors": {"github.com project-1": "page-3"}});
    assert_eq!(
        fake.payloads(LIST),
        [
            first.clone(),
            extended(first, cursors),
            json!({"state": "", "involvement": "", "limit": 50, "projectId": "project-1"}),
        ]
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_failed_read_keeps_the_other_issues_and_asks_only_github_com_why() {
    let listing = json!({"entries": [issue(json!({}))],
        "errors": [{"projectId": "project-1", "projectTitle": "repo", "message": "HTTP 404"}]});
    let missing = json!({"_tag": "SourceControlRepositoryError",
        "cause": {"name": "GitHubApiNotFoundError"}});
    for (host, provider, reason, asked) in [
        ("github.com", "github", json!("not_found"), 1),
        ("gitlab.example.com", "gitlab", Value::Null, 0),
        ("github.example.com", "github", Value::Null, 0),
        ("example.ghe.com", "github", Value::Null, 0),
    ] {
        let (fake, git) = checkout(vec![
            (SHELL, shell_on(host, provider)),
            (LIST, Reply::Value(listing.clone())),
            (LOOKUP, Reply::Fail(missing.clone())),
        ])
        .await;
        let query = IssueQuery {
            project: Some("/repo".to_owned()),
            ..IssueQuery::default()
        };
        let listed = git.issues(&query).await.unwrap();
        assert_eq!(
            (listed.issues.len(), json!(listed.reason)),
            (1, reason),
            "{host}"
        );
        assert_eq!(listed.problems, ["repo: HTTP 404"]);
        assert_eq!(fake.payloads(LOOKUP).len(), asked, "{host}");
    }
    let (_fake, git) = checkout(vec![
        (SHELL, Reply::Fail(json!("shell down"))),
        (LIST, Reply::Value(json!({"entries": [issue(json!({}))]}))),
    ])
    .await;
    let listed = git.issues(&IssueQuery::default()).await.unwrap();
    assert_eq!((listed.issues.len(), listed.projects.len()), (1, 0));
    assert!(listed.problems[0].contains("Could not read the projects"));
}

#[tokio::test(flavor = "multi_thread")]
async fn an_issue_detail_reads_its_conversation_and_what_the_viewer_may_do() {
    let max = 9_007_199_254_740_991_u64;
    let mut detail = issue(json!({
        "body": "It crashes.", "writable": true, "commentAudiences": true,
        "capabilities": {"edit": true, "comment": true, "labels": true, "assignees": true,
            "reactions": true},
        "viewerPermissions": {"setState": true, "comment": true, "labels": false},
        "states": [{"name": "Open"}, {"name": "Closed"}],
        "reactions": [{"content": "heart", "count": 2, "actors": ["ana", "bo"],
            "viewerHasReacted": true}, {"content": "rocket", "count": 0, "actors": []}],
        "comments": [{"id": "c1", "author": {"login": "bo"}, "body": "Same here.",
            "createdAt": "2026-11-15", "reactions": [{"content": "eyes", "count": 1,
                "actors": ["cy"]}]}],
        "commentsCursor": "older",
        "events": [{"id": "e1", "kind": "labeled", "actor": {"login": "ana"},
            "createdAt": "2026-11-15", "detail": "bug"}],
        "linkedPullRequests": [
            {"number": 0},
            {"repository": "owner/repo", "number": 9, "title": "Fix",
                "url": "pull", "state": "open", "closesIssue": true},
            {"number": max + 1}, {"number": i64::MAX}, {"number": 1_u64 << 63},
            {"number": u64::MAX}, {"number": -1}, {"number": 1.5}, {"number": "7"}, {},
            {"repository": "other/repo", "number": max, "title": "Next",
                "url": "next", "state": "open", "isDraft": true},
            {"number": null},
            {"repository": "owner/repo", "number": 1, "title": "First",
                "url": "first", "state": "closed"},
        ],
    }));
    detail.as_object_mut().unwrap().remove("projectId");
    let read_only = extended(detail.clone(), json!({"writable": false, "projectId": ""}));
    let (_fake, git) = checkout(vec![
        ("issues.detail", Reply::Value(detail)),
        ("issues.detail", Reply::Value(read_only)),
    ])
    .await;
    assert_eq!(
        json!(git.issue(&reference()).await.unwrap()),
        json!({
            "summary": summary(), "body": "It crashes.",
            "reactions": [{"content": "heart", "count": 2, "actors": ["ana", "bo"], "mine": true}],
            "comments": [{"id": "c1", "author": "bo", "body": "Same here.", "at": "2026-11-15",
                "internal": false, "reactions": [{"content": "eyes", "count": 1, "actors": ["cy"],
                    "mine": false}]}],
            "comments_cursor": "older", "comments_unavailable": false, "comment_audiences": true,
            "events": [{"id": "e1", "kind": "labeled", "actor": "ana", "at": "2026-11-15",
                "detail": "bug", "reference_url": null}],
            "linked": [{"repository": "owner/repo", "number": 9, "title": "Fix", "url": "pull",
                "state": "open", "draft": false, "closes": true},
                {"repository": "other/repo", "number": max, "title": "Next", "url": "next",
                    "state": "open", "draft": true, "closes": false},
                {"repository": "owner/repo", "number": 1, "title": "First", "url": "first",
                    "state": "closed", "draft": false, "closes": false}],
            "states": ["Open", "Closed"],
            "can": {"comment": true, "edit": true, "labels": false, "assignees": true,
                "set_state": true, "react": true},
        })
    );
    let locked = git.issue(&reference()).await.unwrap();
    assert_eq!(
        json!(locked.can),
        json!(crate::git::IssueAbilities::default())
    );
    assert_eq!(
        locked.summary.reference.project_id, "",
        "an empty project is T3's answer, not a missing one"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn each_issue_command_names_its_issue_and_sends_only_what_was_given() {
    let comments = json!({"comments": [{"id": "c0", "body": "First."}], "nextCursor": null});
    let people = json!({"labels": [{"name": "bug"}], "assignees": [{"id": "1", "login": "ana"}]});
    let linked = json!({"threads": [{"id": "thread-2", "projectId": "project-1",
        "title": "Old try", "archivedAt": "2026-11-20", "settled": true}]});
    let done = || Reply::Value(Value::Null);
    let (fake, git) = checkout(vec![
        ("issues.comments", Reply::Value(comments)),
        ("issues.candidates", Reply::Value(people)),
        ("issues.linkedThreads", Reply::Value(linked)),
        ("issues.comment", done()),
        ("issues.update", done()),
        ("issues.setState", done()),
        ("issues.react", done()),
    ])
    .await;
    let issue = &reference();
    let (older, next) = git.issue_comments(issue, "older").await.unwrap();
    assert_eq!((&*older[0].body, next), ("First.", None));
    git.comment_on_issue(issue, "On it.", None).await.unwrap();
    git.comment_on_issue(issue, "Seen.", Some("internal"))
        .await
        .unwrap();
    let edit = IssueEdit {
        title: Some("Crash at start".to_owned()),
        labels: Some(Vec::new()),
        ..IssueEdit::default()
    };
    git.update_issue(issue, &edit).await.unwrap();
    git.set_issue_state(issue, "Closed").await.unwrap();
    git.react_to_issue(issue, None, "heart", true)
        .await
        .unwrap();
    git.react_to_issue(issue, Some("c1"), "eyes", false)
        .await
        .unwrap();
    for (tag, sent) in [
        ("comments", vec![json!({"cursor": "older"})]),
        (
            "comment",
            vec![
                json!({"body": "On it."}),
                json!({"body": "Seen.", "audience": "internal"}),
            ],
        ),
        (
            "update",
            vec![json!({"title": "Crash at start", "labels": []})],
        ),
        ("setState", vec![json!({"state": "Closed"})]),
        (
            "react",
            vec![
                json!({"content": "heart", "reacted": true}),
                json!({"subjectId": "c1", "content": "eyes", "reacted": false}),
            ],
        ),
    ] {
        let named = |fields| extended(scope(json!({"key": "7"})), fields);
        let sent: Vec<Value> = sent.into_iter().map(named).collect();
        assert_eq!(fake.payloads(&format!("issues.{tag}")), sent, "{tag}");
    }
    let candidates = git.issue_candidates(&issue.scope_ref(), Some("an")).await;
    assert_eq!(
        json!(candidates.unwrap()),
        json!({"labels": ["bug"], "assignees": [["1", "ana"]], "truncated": false})
    );
    assert_eq!(
        fake.payloads("issues.candidates"),
        [scope(json!({"query": "an"}))]
    );
    assert_eq!(
        json!(git.issue_threads(issue).await.unwrap()),
        json!([{"id": "thread-2", "project_id": "project-1", "title": "Old try",
            "archived": true, "settled": true}])
    );
    assert_eq!(
        fake.payloads("issues.linkedThreads"),
        [json!({"tracker": "github", "host": "github.com", "scope": "owner/repo", "key": "7"})]
    );
}
