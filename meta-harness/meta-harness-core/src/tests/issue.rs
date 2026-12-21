use serde_json::{Value, json};

use super::fake_t3::{chunk, fail, ok};
use super::git::checkout_in;
use crate::git::ReadProblem;
use crate::git::issue::{IssueEdit, IssueQuery, IssueRef};

fn shell() -> Value {
    json!({"snapshot": {
        "projects": [{"id": "project-1", "title": "repo", "workspaceRoot": "/repo", "deletedAt": null,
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

fn detail() -> Value {
    let mut detail = issue();
    detail["projectId"] = json!("project-1");
    detail["projectTitle"] = json!("repo");
    detail["writable"] = json!(true);
    detail["viewer"] = json!("ana");
    detail["capabilities"] = json!({"create": true, "edit": true, "comment": true,
        "labels": true, "assignees": true, "reactions": true, "templates": false,
        "linkedPullRequests": true, "events": true, "search": true});
    detail["viewerPermissions"] = json!({"setState": true, "comment": true, "edit": true,
        "labels": false, "assignees": true});
    detail["states"] = json!([{"category": "open", "name": "Open"},
        {"category": "closed", "name": "Closed", "closeReason": "completed"}]);
    detail["reactions"] = json!([{"content": "heart", "count": 2, "actors": ["ana", "bo"],
        "viewerHasReacted": true}, {"content": "rocket", "count": 0, "actors": [],
        "viewerHasReacted": false}]);
    detail["commentAudiences"] = json!(true);
    detail["comments"] = json!([{"id": "c1", "author": {"login": "bo", "name": null,
        "avatarUrl": null}, "body": "Same here.", "createdAt": "2026-11-15T10:00:00.000Z",
        "url": null, "reactions": [{"content": "eyes", "count": 1, "actors": ["cy"],
        "viewerHasReacted": false}]}]);
    detail["commentsCursor"] = json!("older");
    detail["events"] = json!([{"id": "e1", "kind": "labeled", "actor": {"login": "ana",
        "name": null, "avatarUrl": null}, "createdAt": "2026-11-15T11:00:00.000Z",
        "detail": "bug"}]);
    detail["linkedPullRequests"] = json!([{"repository": "owner/repo", "number": 9,
        "title": "Fix the crash", "url": "https://github.com/owner/repo/pull/9", "state": "open",
        "isDraft": false, "closesIssue": true}]);
    detail
}

fn reference() -> IssueRef {
    IssueRef {
        project_id: "project-1".to_owned(),
        tracker: "github".to_owned(),
        host: "github.com".to_owned(),
        scope: "owner/repo".to_owned(),
        key: "7".to_owned(),
    }
}

fn with_reference(extra: Value) -> Value {
    let mut payload = json!({"projectId": "project-1", "tracker": "github",
        "host": "github.com", "scope": "owner/repo", "key": "7"});
    payload
        .as_object_mut()
        .unwrap()
        .extend(extra.as_object().unwrap().clone());
    payload
}

#[tokio::test(flavor = "multi_thread")]
async fn the_issue_list_asks_t3_across_the_hosts_projects_with_t3s_filters() {
    let mut entry = issue();
    entry["projectId"] = json!("project-1");
    entry["projectTitle"] = json!("repo");
    let listing = json!({
        "viewers": {},
        "trackers": [{"tracker": "github", "host": "github.com", "projectCount": 1,
            "configured": true, "detail": null},
            {"tracker": "linear", "host": "linear.app", "projectCount": 1,
            "configured": false, "detail": "Linear is not signed in."}],
        "nextCursors": {"github.com project-1": "page-3"},
        "entries": [entry],
        "errors": [{"projectId": "project-2", "projectTitle": "other", "message": "No token."}],
        "scopes": [{"projectId": "project-1", "tracker": "github", "host": "github.com",
            "scope": "owner/repo"}],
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
        labels: vec!["bug".to_owned()],
        assignee: Some("ana".to_owned()),
        sort: Some("created".to_owned()),
        hidden_projects: vec!["project-2".to_owned()],
        host: Some("github.com".to_owned()),
        cursors: Default::default(),
        project: None,
    };
    let listed = git.issues(&query).await.unwrap();
    let first = &listed.issues[0];
    assert_eq!(
        (first.display_key.as_str(), first.state.as_str()),
        ("#7", "open")
    );
    assert_eq!(first.reference, reference());
    assert_eq!(first.project_title, "repo");
    assert_eq!(first.assignees, ["ana"]);
    assert_eq!(first.labels, ["bug"]);
    assert_eq!(first.comments, 3);
    assert_eq!(
        listed.problems,
        ["other: No token.", "Linear is not signed in."]
    );
    assert_eq!(
        listed
            .trackers
            .iter()
            .map(|t| (t.host.as_str(), t.projects, t.configured))
            .collect::<Vec<_>>(),
        [("github.com", 1, true), ("linear.app", 1, false)]
    );
    assert_eq!(
        listed.next_cursors,
        [("github.com project-1".to_owned(), "page-3".to_owned())].into()
    );
    assert_eq!(
        listed.projects,
        [("project-1".to_owned(), "repo".to_owned())]
    );
    assert_eq!(listed.scopes[0].scope, "owner/repo");
    let later = git
        .issues(&IssueQuery {
            cursors: listed.next_cursors.clone(),
            ..query.clone()
        })
        .await
        .unwrap();
    assert_eq!(later.issues.len(), 1);
    assert_eq!(
        fake.payloads("orchestration.subscribeShell").len(),
        1,
        "a later page needs no project names"
    );
    let assigned = IssueQuery {
        project: Some("/repo".to_owned()),
        ..IssueQuery::default()
    };
    git.issues(&assigned).await.unwrap();
    assert_eq!(
        fake.payloads("orchestration.subscribeShell").len(),
        2,
        "a project's list reads T3's projects once"
    );
    assert_eq!(
        git.issues(&IssueQuery {
            project: Some("/elsewhere".to_owned()),
            ..IssueQuery::default()
        })
        .await
        .unwrap_err(),
        "T3 has no project at /elsewhere."
    );
    assert_eq!(
        fake.payloads("issues.list"),
        vec![
            json!({
                "state": "open", "involvement": "assigned", "limit": 50, "query": "crash",
                "labels": ["bug"], "assignee": "ana", "sort": "created",
                "excludeProjectIds": ["project-2"], "host": "github.com",
            }),
            json!({
                "state": "open", "involvement": "assigned", "limit": 50, "query": "crash",
                "labels": ["bug"], "assignee": "ana", "sort": "created",
                "excludeProjectIds": ["project-2"], "host": "github.com",
                "cursors": {"github.com project-1": "page-3"},
            }),
            json!({"state": "", "involvement": "", "limit": 50, "projectId": "project-1"}),
        ]
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn an_issue_row_keeps_when_it_was_opened_and_when_it_was_closed() {
    let mut open = issue();
    open["projectId"] = json!("project-1");
    open["projectTitle"] = json!("repo");
    let mut closed = open.clone();
    closed["key"] = json!("8");
    closed["state"] = json!({"category": "closed", "name": "Closed"});
    closed["closedAt"] = json!("2026-11-17T08:00:00.000Z");
    let listing = json!({
        "viewers": {}, "trackers": [], "nextCursors": {}, "errors": [],
        "entries": [open, closed],
    });
    let (_fake, git) = checkout_in(
        move |tag, _, id| match tag {
            "orchestration.subscribeShell" => vec![chunk(id, vec![shell()])],
            "issues.list" => vec![ok(id, listing.clone())],
            other => panic!("the issues page asked T3 for {other}"),
        },
        Some("thread-1"),
    )
    .await;
    let listed = git
        .issues(&IssueQuery {
            state: "all".to_owned(),
            involvement: "all".to_owned(),
            ..IssueQuery::default()
        })
        .await
        .unwrap();
    let [still_open, done] = listed.issues.as_slice() else {
        panic!("{listed:?}");
    };
    assert_eq!(still_open.created, "2026-11-15T09:00:00.000Z");
    assert_eq!(still_open.closed, None);
    assert_eq!(done.closed.as_deref(), Some("2026-11-17T08:00:00.000Z"));
}

#[tokio::test(flavor = "multi_thread")]
async fn an_issue_detail_reads_its_conversation_events_links_states_and_what_the_viewer_may_do() {
    let (fake, git) = checkout_in(
        move |tag, _, id| match tag {
            "issues.detail" => vec![ok(id, detail())],
            other => panic!("the issue page asked T3 for {other}"),
        },
        Some("thread-1"),
    )
    .await;
    let read = git.issue(&reference()).await.unwrap();
    assert_eq!(read.body, "It crashes when the app starts.");
    assert_eq!(read.comments.len(), 1);
    assert_eq!(read.comments[0].author.as_deref(), Some("bo"));
    assert_eq!(read.comments_cursor.as_deref(), Some("older"));
    assert_eq!(read.events[0].kind, "labeled");
    assert_eq!(read.events[0].detail.as_deref(), Some("bug"));
    assert_eq!(read.linked[0].number, 9);
    assert!(read.linked[0].closes);
    assert_eq!(read.states, ["Open", "Closed"]);
    assert!(read.can.comment && read.can.edit && read.can.set_state && read.can.assignees);
    assert!(read.can.react && read.comment_audiences);
    assert_eq!(read.reactions.as_ref().unwrap().len(), 1, "no empty rocket");
    let hearts = &read.reactions.as_ref().unwrap()[0];
    assert_eq!(
        (hearts.content.as_str(), hearts.count, hearts.mine),
        ("heart", 2, true)
    );
    assert_eq!(hearts.actors, ["ana", "bo"]);
    assert_eq!(read.comments[0].reactions[0].content, "eyes");
    assert!(!read.comments[0].reactions[0].mine);
    assert!(!read.can.labels, "the viewer may not label");
    assert_eq!(
        fake.payloads("issues.detail"),
        vec![with_reference(json!({}))]
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn an_issue_takes_comments_edits_and_a_new_state_and_pages_older_comments() {
    let (fake, git) = checkout_in(
        move |tag, _, id| match tag {
            "issues.comments" => vec![ok(
                id,
                json!({"comments": [{"id": "c0", "author": null, "body": "First.",
                    "createdAt": "2026-11-14T10:00:00.000Z", "url": null}],
                    "nextCursor": null}),
            )],
            "issues.candidates" => vec![ok(
                id,
                json!({"labels": [{"name": "bug", "color": "d73a4a", "description": null}],
                    "assignees": [{"id": "ana", "login": "ana", "name": "Ana",
                        "avatarUrl": null}], "truncated": false}),
            )],
            "issues.comment" | "issues.update" | "issues.setState" => vec![ok(id, Value::Null)],
            other => panic!("the issue page asked T3 for {other}"),
        },
        Some("thread-1"),
    )
    .await;
    let (older, next) = git.issue_comments(&reference(), "older").await.unwrap();
    assert_eq!((older[0].body.as_str(), next), ("First.", None));
    git.comment_on_issue(&reference(), "On it.", None)
        .await
        .unwrap();
    git.comment_on_issue(&reference(), "Seen.", Some("internal"))
        .await
        .unwrap();
    git.update_issue(
        &reference(),
        &IssueEdit {
            title: Some("Crash at start".to_owned()),
            body: None,
            labels: Some(vec!["bug".to_owned()]),
            assignees: None,
        },
    )
    .await
    .unwrap();
    git.set_issue_state(&reference(), "Closed").await.unwrap();
    let candidates = git
        .issue_candidates(&reference().scope_ref(), Some("an"))
        .await
        .unwrap();
    assert_eq!(candidates.labels, ["bug"]);
    assert_eq!(candidates.assignees, [("ana".to_owned(), "ana".to_owned())]);
    assert_eq!(
        fake.payloads("issues.comments"),
        vec![with_reference(json!({"cursor": "older"}))]
    );
    assert_eq!(
        fake.payloads("issues.comment"),
        vec![
            with_reference(json!({"body": "On it."})),
            with_reference(json!({"body": "Seen.", "audience": "internal"})),
        ]
    );
    assert_eq!(
        fake.payloads("issues.update"),
        vec![with_reference(
            json!({"title": "Crash at start", "labels": ["bug"]})
        )]
    );
    assert_eq!(
        fake.payloads("issues.setState"),
        vec![with_reference(json!({"state": "Closed"}))]
    );
    assert_eq!(
        fake.payloads("issues.candidates"),
        vec![
            json!({"projectId": "project-1", "tracker": "github", "host": "github.com",
            "scope": "owner/repo", "query": "an"})
        ]
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn the_issue_list_keeps_its_issues_when_the_projects_cannot_be_read() {
    let mut entry = issue();
    entry["projectId"] = json!("project-1");
    entry["projectTitle"] = json!("repo");
    let listing = json!({"viewers": {}, "trackers": [], "nextCursors": {},
        "entries": [entry], "errors": []});
    let (_, git) = checkout_in(
        move |tag, _, id| match tag {
            "orchestration.subscribeShell" => vec![fail(id, json!("shell down"))],
            "issues.list" => vec![ok(id, listing.clone())],
            other => panic!("the issues page asked T3 for {other}"),
        },
        None,
    )
    .await;
    let listed = git.issues(&IssueQuery::default()).await.unwrap();
    assert_eq!(listed.issues.len(), 1);
    assert!(listed.projects.is_empty());
    assert_eq!(listed.problems.len(), 1, "{:?}", listed.problems);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_failed_issue_read_of_one_project_takes_its_reason_from_a_repository_lookup() {
    let listing = json!({"viewers": {}, "trackers": [], "nextCursors": {}, "entries": [],
        "errors": [{"projectId": "project-1", "projectTitle": "repo", "message": "HTTP 404"}],
        "scopes": []});
    let missing = json!([{"_tag": "Fail", "error": {"_tag": "SourceControlRepositoryError",
        "cause": {"name": "GitHubApiNotFoundError"}, "detail": "Not found.",
        "operation": "lookupRepository", "provider": "github"}}]);
    let (fake, git) = checkout_in(
        move |tag, _, id| match tag {
            "orchestration.subscribeShell" => vec![chunk(id, vec![shell()])],
            "issues.list" => vec![ok(id, listing.clone())],
            "sourceControl.lookupRepository" => vec![fail(id, missing.clone())],
            other => panic!("the issues page asked T3 for {other}"),
        },
        None,
    )
    .await;
    let listed = git
        .issues(&IssueQuery {
            project: Some("/repo".into()),
            ..IssueQuery::default()
        })
        .await
        .unwrap();
    assert_eq!(listed.reason, Some(ReadProblem::NotFound));
    assert_eq!(
        fake.payloads("sourceControl.lookupRepository")[0]["repository"],
        "owner/repo"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_failed_issue_read_of_a_project_off_github_is_never_looked_up_on_github() {
    for (host, provider) in [
        ("gitlab.example.com", "gitlab"),
        ("github.example.com", "github"),
        ("example.ghe.com", "github"),
    ] {
        never_looked_up(host, provider).await;
    }
}

async fn never_looked_up(host: &str, provider: &str) {
    let mut elsewhere = shell();
    elsewhere["snapshot"]["projects"][0]["repositoryIdentity"] = json!({
        "canonicalKey": format!("{host}/group/private-repo"), "provider": provider,
        "owner": "group", "name": "private-repo"});
    let listing = json!({"viewers": {}, "trackers": [], "nextCursors": {}, "entries": [],
        "errors": [{"projectId": "project-1", "projectTitle": "repo", "message": "HTTP 404"}],
        "scopes": []});
    let missing = json!([{"_tag": "Fail", "error": {"_tag": "SourceControlRepositoryError",
        "cause": {"name": "GitHubApiNotFoundError"}, "detail": "Not found.",
        "operation": "lookupRepository", "provider": "github"}}]);
    let (fake, git) = checkout_in(
        move |tag, _, id| match tag {
            "orchestration.subscribeShell" => vec![chunk(id, vec![elsewhere.clone()])],
            "issues.list" => vec![ok(id, listing.clone())],
            "sourceControl.lookupRepository" => vec![fail(id, missing.clone())],
            other => panic!("the issues page asked T3 for {other}"),
        },
        None,
    )
    .await;
    let listed = git
        .issues(&IssueQuery {
            project: Some("/repo".into()),
            ..IssueQuery::default()
        })
        .await
        .unwrap();
    assert_eq!(listed.reason, None, "{host}");
    assert!(
        fake.payloads("sourceControl.lookupRepository").is_empty(),
        "{host}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_project_that_fails_is_named_beside_the_issues_of_the_others() {
    let mut entry = issue();
    entry["projectId"] = json!("project-1");
    entry["projectTitle"] = json!("repo");
    let listing = json!({"viewers": {}, "trackers": [], "nextCursors": {},
        "entries": [entry],
        "errors": [{"projectId": "project-2", "projectTitle": "other", "message": "No token."}],
        "scopes": []});
    let (_, git) = checkout_in(
        move |tag, _, id| match tag {
            "orchestration.subscribeShell" => vec![chunk(id, vec![shell()])],
            "issues.list" => vec![ok(id, listing.clone())],
            other => panic!("the issues page asked T3 for {other}"),
        },
        None,
    )
    .await;
    let listed = git.issues(&IssueQuery::default()).await.unwrap();
    assert_eq!(listed.issues.len(), 1);
    assert_eq!(listed.problems, ["other: No token."]);
}

#[tokio::test(flavor = "multi_thread")]
async fn an_issue_takes_reactions_on_itself_and_its_comments_and_lists_the_threads_linking_it() {
    let (fake, git) = checkout_in(
        move |tag, _, id| match tag {
            "issues.react" => vec![ok(id, Value::Null)],
            "issues.linkedThreads" => vec![ok(
                id,
                json!({"threads": [
                    {"id": "thread-1", "projectId": "project-1", "title": "Fix it",
                        "archivedAt": null, "settled": false},
                    {"id": "thread-2", "projectId": "project-1", "title": "Old try",
                        "archivedAt": "2026-11-20T10:00:00.000Z", "settled": true},
                ]}),
            )],
            other => panic!("the issue page asked T3 for {other}"),
        },
        Some("thread-1"),
    )
    .await;
    git.react_to_issue(&reference(), None, "heart", true)
        .await
        .unwrap();
    git.react_to_issue(&reference(), Some("c1"), "eyes", false)
        .await
        .unwrap();
    let threads = git.issue_threads(&reference()).await.unwrap();
    assert_eq!(
        threads
            .iter()
            .map(|t| (t.id.as_str(), t.title.as_str(), t.archived, t.settled))
            .collect::<Vec<_>>(),
        [
            ("thread-1", "Fix it", false, false),
            ("thread-2", "Old try", true, true)
        ]
    );
    assert_eq!(
        fake.payloads("issues.react"),
        vec![
            with_reference(json!({"content": "heart", "reacted": true})),
            with_reference(json!({"subjectId": "c1", "content": "eyes", "reacted": false})),
        ]
    );
    assert_eq!(
        fake.payloads("issues.linkedThreads"),
        vec![json!({"tracker": "github", "host": "github.com", "scope": "owner/repo", "key": "7"})]
    );
}
