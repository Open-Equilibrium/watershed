use std::collections::BTreeMap;
use std::path::PathBuf;

use serde_json::{Value, json};
use tokio_tungstenite::tungstenite::Message;

use super::fake_t3::{Fake, chunk, fail, ok};
use super::git::checkout_in;
use crate::git::pull_request::{files_of, read_diff, timeline_of};
use crate::git::{
    FileViewed, Git, GuideAttention, GuideExcerpt, GuideFile, GuideNote, GuideRun, GuideStop,
    LineComment, LineCount, PullRequestAbilities, PullRequestCheck, PullRequestDetail,
    PullRequestQuery, PullRequestSummary, ReadProblem, ReviewGuide, ReviewGuideState,
    ReviewPosition, ReviewThread, ReviewVerdict, ThreadComment,
};

const CWD: &str = "/repo";
const URL: &str = "https://github.com/owner/repo/pull/42";

fn shell(identity: Value) -> Value {
    json!({"snapshot": {
        "projects": [
            {"id": "project-0", "workspaceRoot": CWD, "deletedAt": "2026-11-01T10:00:00.000Z",
                "repositoryIdentity": identity},
            {"id": "project-1", "workspaceRoot": CWD, "deletedAt": null,
                "repositoryIdentity": identity}],
        "threads": [{"id": "thread-1", "projectId": "project-1", "deletedAt": null}],
    }})
}

fn github() -> Value {
    json!({"canonicalKey": "github.com/owner/repo", "provider": "github", "owner": "owner",
        "name": "repo", "locator": {"source": "git-remote", "remoteName": "origin",
            "remoteUrl": "git@github.com:owner/repo.git"}})
}

fn detail(
    state: &str,
    draft: bool,
    mergeability: &str,
    offered: &[&str],
    permitted: &[&str],
    checks: &Value,
) -> Value {
    json!({
        "provider": "github",
        "capabilities": {"diff": true, "comment": true, "actions": offered,
            "mergeMethods": ["merge", "squash", "rebase"], "search": true,
            "review": {"inlineComment": true, "reply": true, "resolve": true,
                "verdicts": ["comment", "approve", "request-changes"]},
            "reviewers": {"request": true, "listCandidates": true},
            "edit": {"comment": true}},
        "viewerPermissions": {"actions": permitted, "comment": true, "resolve": true,
            "verdicts": ["comment"], "requestReviewers": true},
        "projectId": "project-1", "projectTitle": "repo", "workspaceRoot": CWD,
        "repository": "owner/repo", "number": 42, "title": "Add it", "body": "Adds it.\n", "url": URL,
        "author": null, "state": state, "isDraft": draft, "mergeability": mergeability,
        "additions": 12, "deletions": 4, "changedFiles": 3,
        "headBranch": "feature", "baseBranch": "main",
        "createdAt": "2026-11-15T10:00:00.000Z", "updatedAt": "2026-11-16T10:00:00.000Z",
        "mergedAt": null, "closedAt": null, "reviewers": [], "labels": [],
        "checks": checks,
        "mergeCapabilities": {"merge": true, "squash": true, "rebase": false},
        "headSha": "abc1234", "autoMergeEnabled": false, "autoMergeMethod": null,
    })
}

fn check(name: &str, status: &str, description: Option<&str>) -> Value {
    json!({"name": name, "status": status, "description": description, "url": null})
}

fn replies(
    pull: Value,
    identity: Value,
) -> impl Fn(&str, &Value, &str) -> Vec<Message> + Send + 'static {
    move |tag, _, id| match tag {
        "orchestration.subscribeShell" => vec![chunk(id, vec![shell(identity.clone())])],
        "pullRequests.detail" => vec![ok(id, pull.clone())],
        "pullRequests.checks" => vec![ok(id, json!({"state": "open", "checks": pull["checks"]}))],
        "pullRequests.runAction"
        | "pullRequests.setFilesViewed"
        | "pullRequests.replyToThread"
        | "pullRequests.setThreadResolution"
        | "pullRequests.updateComment"
        | "pullRequests.generateReviewGuide"
        | "pullRequests.submitReview" => vec![ok(id, Value::Null)],
        "pullRequests.filesViewed" => vec![ok(
            id,
            json!({"truncated": false, "files": [
                {"path": "src/a.rs", "state": "viewed"},
                {"path": "src/b.rs", "state": "dismissed"},
                {"path": "src/c.rs", "state": "unviewed"},
            ]}),
        )],
        "pullRequests.activity" => vec![ok(
            id,
            json!({"comments": [], "commentCount": 0, "commentsTruncated": false, "commits": [],
                "reviewThreads": [thread_json()]}),
        )],
        "pullRequests.threadComments" => vec![ok(
            id,
            json!({"comments": [comment_json("c3", "Third")], "nextCursor": null}),
        )],
        "pullRequests.reviewGuide" => vec![ok(
            id,
            json!({"guide": {"headSha": "old", "generatedAt": "2026-12-01T10:00:00.000Z",
                "modelSelection": {"instanceId": "codex", "model": "gpt"},
                "stops": [{"title": "The parser", "summary": "Reads **it**.",
                    "attention": {"kind": "risk", "note": "Unbounded."},
                    "excerpts": [{"path": "src/a.rs", "side": "new", "start": 3, "end": 9,
                        "caption": "The loop"}],
                    "files": [{"path": "src/b.rs"}],
                    "notes": [{"path": "src/a.rs", "line": 4, "title": "Name", "body": "Rename."}],
                    "questions": ["Is it bounded?"]}]},
                "run": {"_tag": "Running", "headSha": "abc1234",
                    "startedAt": "2026-12-02T10:00:00.000Z"},
                "currentHeadSha": "abc1234"}),
        )],
        "git.preparePullRequestThread" => vec![ok(
            id,
            json!({"branch": "feature", "worktreePath": "/wt/feature"}),
        )],
        other => panic!("the card asked T3 for {other}"),
    }
}

async fn card(pull: Value, identity: Value) -> (Fake, Git) {
    checkout_in(replies(pull, identity), Some("thread-1")).await
}

#[tokio::test(flavor = "multi_thread")]
async fn the_card_reads_the_pull_request_its_checks_and_the_action_it_offers() {
    let checks = json!([
        {"name": "build", "status": "failure", "description": "exit 1",
            "url": "https://ci.example/1"},
        check("lint", "success", None),
    ]);
    let pull = detail(
        "open",
        false,
        "mergeable",
        &["merge", "ready"],
        &["merge", "ready"],
        &checks,
    );
    let (fake, git) = card(pull, github()).await;
    assert_eq!(
        git.pull_request(42).await.unwrap(),
        PullRequestDetail {
            number: 42,
            title: "Add it".to_owned(),
            body: "Adds it.\n".to_owned(),
            url: URL.to_owned(),
            state: "open".to_owned(),
            draft: false,
            base: "main".to_owned(),
            head: "feature".to_owned(),
            conflicting: false,
            files: 3,
            lines: LineCount {
                added: 12,
                removed: 4
            },
            checks: vec![
                PullRequestCheck {
                    name: "build".to_owned(),
                    status: "failure".to_owned(),
                    description: Some("exit 1".to_owned()),
                    url: Some("https://ci.example/1".to_owned()),
                },
                PullRequestCheck {
                    name: "lint".to_owned(),
                    status: "success".to_owned(),
                    description: None,
                    url: None,
                },
            ],
            checks_state: "failing".to_owned(),
            checks_summary: "1 of 2 failing".to_owned(),
            action: Some("fix".to_owned()),
            merge_method: "merge".to_owned(),
            merge_methods: vec!["merge".to_owned(), "squash".to_owned()],
            auto_merge: Some(false),
            auto_merge_method: None,
            head_sha: Some("abc1234".to_owned()),
            abilities: PullRequestAbilities {
                actions: vec!["merge".to_owned(), "ready".to_owned()],
                edit_comment: true,
                update_methods: Vec::new(),
                behind_by: None,
                viewed_files: None,
                inline_comment: true,
                range_comment: false,
                reply: true,
                resolve: true,
            },
        }
    );
    assert_eq!(
        fake.payloads("pullRequests.detail"),
        vec![
            json!({"projectId": "project-1", "repository": "owner/repo", "number": 42,
            "allowStale": false})
        ]
    );
    assert_eq!(
        fake.payloads("pullRequests.checks"),
        vec![json!({"projectId": "project-1", "repository": "owner/repo", "number": 42})]
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn the_card_offers_the_action_t3_offers_for_the_state_checks_and_permissions() {
    let passing = json!([check("build", "success", None)]);
    let pending = json!([check("build", "pending", None)]);
    let cases = [
        (
            "a conflicting pull request is resolved",
            detail(
                "open",
                false,
                "conflicting",
                &["merge"],
                &["merge"],
                &passing,
            ),
            Some("resolve"),
        ),
        (
            "a draft is marked ready when the viewer may",
            detail("open", true, "mergeable", &["ready"], &["ready"], &passing),
            Some("ready"),
        ),
        (
            "a draft the viewer may not mark ready offers nothing",
            detail("open", true, "mergeable", &["ready"], &[], &passing),
            None,
        ),
        (
            "pending checks offer nothing",
            detail("open", false, "mergeable", &["merge"], &["merge"], &pending),
            None,
        ),
        (
            "passing checks offer the merge",
            detail("open", false, "mergeable", &["merge"], &["merge"], &passing),
            Some("merge"),
        ),
        (
            "a merge the viewer may not make offers nothing",
            detail("open", false, "mergeable", &["merge"], &[], &passing),
            None,
        ),
        (
            "a merged pull request offers nothing",
            detail(
                "merged",
                false,
                "mergeable",
                &["merge"],
                &["merge"],
                &passing,
            ),
            None,
        ),
    ];
    for (case, pull, action) in cases {
        let (_, git) = card(pull, github()).await;
        let read = git.pull_request(42).await.unwrap();
        assert_eq!(read.action.as_deref(), action, "{case}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn the_card_merges_with_its_selected_method_and_checks_out_a_fix_worktree() {
    let pull = detail(
        "open",
        false,
        "mergeable",
        &["merge"],
        &["merge"],
        &json!([]),
    );
    let (fake, git) = card(pull, github()).await;
    git.run_pull_request_action(42, "merge", Some("squash"), None, Some("abc1234"))
        .await
        .unwrap();
    git.run_pull_request_action(42, "revert", None, None, None)
        .await
        .unwrap();
    assert_eq!(
        fake.payloads("pullRequests.runAction"),
        vec![
            json!({"projectId": "project-1", "repository": "owner/repo", "number": 42,
            "action": "merge", "mergeMethod": "squash", "expectedHeadSha": "abc1234"}),
            json!({"projectId": "project-1", "repository": "owner/repo", "number": 42,
            "action": "revert"}),
        ]
    );
    assert_eq!(
        git.pull_request_worktree(URL).await.unwrap(),
        ("feature".to_owned(), Some(PathBuf::from("/wt/feature")))
    );
    assert_eq!(
        fake.payloads("git.preparePullRequestThread"),
        vec![json!({"cwd": CWD, "reference": URL, "mode": "worktree"})]
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn the_pull_requests_page_lists_the_project_with_its_state_involvement_and_filters() {
    let entries = json!({
        "viewers": {}, "providers": [], "errors": [], "truncated": false, "nextCursors": {},
        "entries": [{
            "projectId": "project-1", "number": 42, "title": "Add it", "url": URL, "state": "open", "isDraft": false,
            "headBranch": "feature", "baseBranch": "main",
            "author": {"login": "octo", "name": null, "avatarUrl": null},
            "updatedAt": "2026-11-16T10:00:00.000Z", "checksState": "failing",
            "reviewDecision": "approved",
        }],
    });
    let (fake, git) = checkout_in(
        move |tag, _, id| match tag {
            "orchestration.subscribeShell" => vec![chunk(id, vec![shell(github())])],
            "pullRequests.list" => vec![ok(id, entries.clone())],
            other => panic!("the page asked T3 for {other}"),
        },
        None,
    )
    .await;
    let query = PullRequestQuery {
        state: "open".to_owned(),
        involvement: "all".to_owned(),
        draft: Some("hide".to_owned()),
        review: None,
        checks: Some("failing".to_owned()),
        query: Some("add".to_owned()),
        projects: Vec::new(),
        cursors: BTreeMap::new(),
    };
    assert_eq!(
        git.pull_requests(&query).await.unwrap().pull_requests,
        vec![PullRequestSummary {
            number: 42,
            title: "Add it".to_owned(),
            url: URL.to_owned(),
            state: "open".to_owned(),
            draft: false,
            base: "main".to_owned(),
            head: "feature".to_owned(),
            author: Some("octo".to_owned()),
            updated: "2026-11-16T10:00:00.000Z".to_owned(),
            checks_state: Some("failing".to_owned()),
            review_decision: Some("approved".to_owned()),
            project: Some(CWD.to_owned()),
            repository: String::new(),
            created: String::new(),
            labels: Vec::new(),
            review_requested: false,
        }]
    );
    let across = PullRequestQuery {
        projects: vec![CWD.to_owned(), "/gone".to_owned()],
        ..PullRequestQuery::default()
    };
    git.pull_requests(&across).await.unwrap();
    assert_eq!(
        fake.payloads("orchestration.subscribeShell").len(),
        2,
        "each list reads T3's projects once"
    );
    let gone = PullRequestQuery {
        projects: vec!["/gone".to_owned()],
        ..PullRequestQuery::default()
    };
    assert_eq!(
        git.pull_requests(&gone).await.unwrap().pull_requests,
        Vec::new()
    );
    assert_eq!(
        fake.payloads("pullRequests.list"),
        vec![
            json!({
                "projectId": "project-1", "state": "open", "involvement": "all", "limit": 50,
                "filters": {"draft": "hide", "checks": "failing"}, "query": "add",
            }),
            json!({
                "projectIds": ["project-1"], "state": "", "involvement": "", "limit": 50,
                "filters": {},
            }),
        ]
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_project_that_fails_is_named_beside_the_pull_requests_of_the_others() {
    let listing = json!({
        "viewers": {}, "providers": [], "truncated": false, "nextCursors": {},
        "errors": [{"projectId": "project-2", "projectTitle": "other", "message": "No token."}],
        "entries": [{
            "projectId": "project-1", "number": 42, "title": "Add it", "url": URL, "state": "open",
            "isDraft": false, "headBranch": "feature", "baseBranch": "main",
            "author": null, "updatedAt": "2026-11-16T10:00:00.000Z", "checksState": null,
            "reviewDecision": null,
        }],
    });
    let (_fake, git) = checkout_in(
        move |tag, _, id| match tag {
            "orchestration.subscribeShell" => vec![chunk(id, vec![shell(github())])],
            "pullRequests.list" => vec![ok(id, listing.clone())],
            other => panic!("the pull requests page asked T3 for {other}"),
        },
        None,
    )
    .await;
    let listed = git
        .pull_requests(&PullRequestQuery {
            state: "open".to_owned(),
            involvement: "all".to_owned(),
            projects: vec![CWD.to_owned()],
            ..PullRequestQuery::default()
        })
        .await
        .unwrap();
    assert_eq!(
        listed
            .pull_requests
            .iter()
            .map(|pull| pull.number)
            .collect::<Vec<_>>(),
        vec![42]
    );
    assert_eq!(listed.problems, vec!["other: No token.".to_owned()]);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_host_without_a_github_credential_lists_why_beside_the_projects_t3_could_not_read() {
    let requirement = "GitHub has no working credential for this host. Run `gh auth login`.";
    let cause = json!([{"_tag": "Fail", "error": {
        "_tag": "PullRequestUnavailableError", "reason": "cli-unauthenticated",
        "provider": "github", "requirement": requirement,
        "listResult": {
            "viewers": {}, "providers": [], "truncated": false, "nextCursors": {}, "entries": [],
            "errors": [{"projectId": "project-1", "projectTitle": "repo",
                "message": "owner/repo could not be read."}],
        },
    }}]);
    let (_fake, git) = checkout_in(
        move |tag, _, id| match tag {
            "orchestration.subscribeShell" => vec![chunk(id, vec![shell(github())])],
            "pullRequests.list" => vec![fail(id, cause.clone())],
            other => panic!("the pull requests page asked T3 for {other}"),
        },
        None,
    )
    .await;
    let listed = git
        .pull_requests(&PullRequestQuery {
            state: "open".to_owned(),
            involvement: "all".to_owned(),
            projects: vec![CWD.to_owned()],
            ..PullRequestQuery::default()
        })
        .await
        .unwrap();
    assert!(listed.pull_requests.is_empty());
    assert_eq!(
        listed.problems,
        vec![
            requirement.to_owned(),
            "repo: owner/repo could not be read.".to_owned()
        ]
    );
}

fn many_projects(count: usize) -> Value {
    let projects: Vec<Value> = (0..count)
        .map(|n| {
            json!({"id": format!("project-{n}"), "workspaceRoot": format!("/repo/{n}"),
                "deletedAt": null, "repositoryIdentity": github()})
        })
        .collect();
    json!({"snapshot": {"projects": projects, "threads": []}})
}

fn roots(count: usize) -> Vec<String> {
    (0..count).map(|n| format!("/repo/{n}")).collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_workspace_beyond_one_query_of_projects_lists_the_most_recent_across_batches() {
    let shell = many_projects(101);
    let (fake, git) = checkout_in(
        move |tag, payload, id| match tag {
            "orchestration.subscribeShell" => vec![chunk(id, vec![shell.clone()])],
            "pullRequests.list" => {
                let ids = payload["projectIds"].as_array().unwrap().clone();
                if ids.len() > 100 {
                    return vec![fail(id, json!("projectIds takes at most 100 items"))];
                }
                let number = |project: &Value| {
                    project.as_str().unwrap()["project-".len()..]
                        .parse::<u64>()
                        .unwrap()
                };
                let entries: Vec<Value> = ids
                    .iter()
                    .map(|project| {
                        json!({"projectId": project, "number": number(project), "title": "Add it",
                            "url": URL, "state": "open", "isDraft": false, "headBranch": "feature",
                            "baseBranch": "main", "author": null,
                            "updatedAt": format!("2026-11-16T10:{:02}:{:02}.000Z", number(project) / 60, number(project) % 60),
                            "checksState": null,
                            "reviewDecision": null})
                    })
                    .collect();
                let errors = json!([{"projectId": ids.last(), "projectTitle": ids.last(),
                    "message": "No token."}]);
                vec![ok(
                    id,
                    json!({"viewers": {}, "providers": [], "truncated": false,
                    "nextCursors": {}, "entries": entries, "errors": errors}),
                )]
            }
            other => panic!("the pull requests page asked T3 for {other}"),
        },
        None,
    )
    .await;
    let listed = git
        .pull_requests(&PullRequestQuery {
            state: "open".to_owned(),
            involvement: "all".to_owned(),
            projects: roots(101),
            ..PullRequestQuery::default()
        })
        .await
        .unwrap();
    assert_eq!(
        listed
            .pull_requests
            .iter()
            .map(|pull| pull.number)
            .collect::<Vec<_>>(),
        (51..101).rev().collect::<Vec<u64>>()
    );
    assert_eq!(
        listed.problems,
        ["project-99: No token.", "project-100: No token."]
    );
    let batches: Vec<usize> = fake
        .payloads("pullRequests.list")
        .iter()
        .map(|payload| payload["projectIds"].as_array().unwrap().len())
        .collect();
    assert_eq!(batches, [100, 1]);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_project_given_twice_is_asked_for_once() {
    let shell = many_projects(100);
    let (fake, git) = checkout_in(
        move |tag, _payload, id| match tag {
            "orchestration.subscribeShell" => vec![chunk(id, vec![shell.clone()])],
            "pullRequests.list" => vec![ok(
                id,
                json!({"viewers": {}, "providers": [], "truncated": false,
                    "nextCursors": {}, "entries": [], "errors": []}),
            )],
            other => panic!("the pull requests page asked T3 for {other}"),
        },
        None,
    )
    .await;
    git.pull_requests(&PullRequestQuery {
        state: "open".to_owned(),
        involvement: "all".to_owned(),
        projects: [roots(100), roots(100)].concat(),
        ..PullRequestQuery::default()
    })
    .await
    .unwrap();
    let batches: Vec<usize> = fake
        .payloads("pullRequests.list")
        .iter()
        .map(|payload| payload["projectIds"].as_array().unwrap().len())
        .collect();
    assert_eq!(batches, [100]);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_requirement_that_blocks_every_batch_is_listed_once() {
    let requirement = "GitHub has no working credential for this host. Run `gh auth login`.";
    let cause = json!([{"_tag": "Fail", "error": {
        "_tag": "PullRequestUnavailableError", "reason": "cli-unauthenticated",
        "provider": "github", "requirement": requirement,
        "listResult": {
            "viewers": {}, "providers": [], "truncated": false, "nextCursors": {}, "entries": [],
            "errors": [],
        },
    }}]);
    let (fake, git) = checkout_in(
        move |tag, _, id| match tag {
            "orchestration.subscribeShell" => vec![chunk(id, vec![many_projects(101)])],
            "pullRequests.list" => vec![fail(id, cause.clone())],
            other => panic!("the pull requests page asked T3 for {other}"),
        },
        None,
    )
    .await;
    let listed = git
        .pull_requests(&PullRequestQuery {
            state: "open".to_owned(),
            involvement: "all".to_owned(),
            projects: roots(101),
            ..PullRequestQuery::default()
        })
        .await
        .unwrap();
    assert!(listed.pull_requests.is_empty());
    assert_eq!(listed.problems, [requirement]);
    assert_eq!(fake.payloads("pullRequests.list").len(), 2);
}

fn listed_entry(number: u64, extra: Value) -> Value {
    let mut entry = json!({
        "provider": "github", "host": "github.com", "projectId": "project-1",
        "projectTitle": "repo", "repository": "owner/repo", "number": number,
        "title": "Add it", "url": URL, "state": "open", "isDraft": false,
        "headBranch": "feature", "baseBranch": "main", "author": null,
        "createdAt": "2026-11-15T10:00:00.000Z", "updatedAt": "2026-11-16T10:00:00.000Z",
        "mergeability": "mergeable", "additions": 1, "deletions": 0,
        "viewerReviewRequested": false, "labels": [], "checksState": null, "reviewDecision": null,
    });
    for (key, value) in extra.as_object().into_iter().flatten() {
        entry[key] = value.clone();
    }
    entry
}

#[tokio::test(flavor = "multi_thread")]
async fn a_pull_request_row_keeps_its_repository_creation_labels_and_review_request() {
    let entry = listed_entry(
        42,
        json!({"viewerReviewRequested": true, "labels": [{"name": "bug", "color": "d73a4a",
            "description": null}]}),
    );
    let (_fake, git) = checkout_in(
        move |tag, _, id| match tag {
            "orchestration.subscribeShell" => vec![chunk(id, vec![shell(github())])],
            "pullRequests.list" => vec![ok(
                id,
                json!({"viewers": {}, "providers": [], "errors": [], "truncated": false,
                    "nextCursors": {}, "entries": [entry.clone()]}),
            )],
            other => panic!("the pull requests page asked T3 for {other}"),
        },
        None,
    )
    .await;
    let listed = git
        .pull_requests(&PullRequestQuery {
            state: "open".to_owned(),
            involvement: "all".to_owned(),
            projects: vec![CWD.to_owned()],
            ..PullRequestQuery::default()
        })
        .await
        .unwrap();
    let pull = &listed.pull_requests[0];
    assert_eq!(pull.repository, "owner/repo");
    assert_eq!(pull.created, "2026-11-15T10:00:00.000Z");
    assert_eq!(pull.labels, ["bug".to_owned()]);
    assert!(pull.review_requested);
}

#[tokio::test(flavor = "multi_thread")]
async fn load_more_asks_t3_for_the_next_page_with_its_cursors_and_repeats_no_row() {
    let (fake, git) = checkout_in(
        move |tag, payload, id| match tag {
            "orchestration.subscribeShell" => vec![chunk(id, vec![shell(github())])],
            "pullRequests.list" => {
                let (number, next) = if payload.get("cursors").is_some() {
                    (41, json!({}))
                } else {
                    (42, json!({"project-1": "page-2"}))
                };
                vec![ok(
                    id,
                    json!({"viewers": {}, "providers": [], "errors": [], "truncated": false,
                        "nextCursors": next, "entries": [listed_entry(number, json!({}))]}),
                )]
            }
            other => panic!("the pull requests page asked T3 for {other}"),
        },
        None,
    )
    .await;
    let query = PullRequestQuery {
        state: "open".to_owned(),
        involvement: "all".to_owned(),
        projects: vec![CWD.to_owned()],
        ..PullRequestQuery::default()
    };
    let first = git.pull_requests(&query).await.unwrap();
    assert_eq!(
        first.next_cursors,
        BTreeMap::from([("project-1".to_owned(), "page-2".to_owned())])
    );
    let second = git
        .pull_requests(&PullRequestQuery {
            cursors: first.next_cursors.clone(),
            ..query
        })
        .await
        .unwrap();
    assert_eq!(second.pull_requests[0].number, 41);
    assert!(second.next_cursors.is_empty());
    let sent = fake.payloads("pullRequests.list");
    assert!(sent[0].get("cursors").is_none(), "{sent:?}");
    assert_eq!(sent[1]["cursors"], json!({"project-1": "page-2"}));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_listing_names_why_github_could_not_be_read_for_each_failure() {
    let cases = [
        ("rate-limited", ReadProblem::RateLimited),
        ("not-found", ReadProblem::NotFound),
        ("forbidden", ReadProblem::NoAccess),
        ("unauthenticated", ReadProblem::SignedOut),
        ("missing-tool", ReadProblem::CliMissing),
        ("unreachable", ReadProblem::Unreachable),
    ];
    for (reason, expected) in cases {
        let listing = json!({
            "viewers": {}, "providers": [], "truncated": false, "nextCursors": {},
            "entries": [],
            "errors": [{"projectId": "project-1", "projectTitle": "repo",
                "message": "owner/repo could not be read.", "reason": reason}],
        });
        let (_fake, git) = checkout_in(
            move |tag, _, id| match tag {
                "orchestration.subscribeShell" => vec![chunk(id, vec![shell(github())])],
                "pullRequests.list" => vec![ok(id, listing.clone())],
                other => panic!("the pull requests page asked T3 for {other}"),
            },
            None,
        )
        .await;
        let listed = git
            .pull_requests(&PullRequestQuery {
                state: "open".to_owned(),
                involvement: "all".to_owned(),
                projects: vec![CWD.to_owned()],
                ..PullRequestQuery::default()
            })
            .await
            .unwrap();
        assert_eq!(listed.reason, Some(expected), "{reason}");
    }
    let unavailable = json!([{"_tag": "Fail", "error": {
        "_tag": "PullRequestUnavailableError", "reason": "cli-missing",
        "provider": "github", "requirement": "Install the GitHub CLI.",
        "listResult": {"viewers": {}, "providers": [], "truncated": false, "nextCursors": {},
            "entries": [], "errors": []},
    }}]);
    let (_fake, git) = checkout_in(
        move |tag, _, id| match tag {
            "orchestration.subscribeShell" => vec![chunk(id, vec![shell(github())])],
            "pullRequests.list" => vec![fail(id, unavailable.clone())],
            other => panic!("the pull requests page asked T3 for {other}"),
        },
        None,
    )
    .await;
    let listed = git
        .pull_requests(&PullRequestQuery {
            state: "open".to_owned(),
            involvement: "all".to_owned(),
            projects: vec![CWD.to_owned()],
            ..PullRequestQuery::default()
        })
        .await
        .unwrap();
    assert_eq!(listed.reason, Some(ReadProblem::CliMissing));
}

#[test]
fn a_diff_file_keeps_the_name_git_gave_it() {
    for (header, path) in [
        (
            r#""a/caf\303\251 \"x\".md" "b/caf\303\251 \"x\".md""#,
            "café \"x\".md",
        ),
        (r#"a/plain.md "b/tab\there.md""#, "tab\there.md"),
        ("a/src b/mod.rs b/src b/mod.rs", "src b/mod.rs"),
        ("a/old.rs b/new.rs", "new.rs"),
        ("a/end b/end", "end"),
    ] {
        let files = files_of(&format!("diff --git {header}\n"));
        assert_eq!(files[0].path, path, "{header}");
    }
}

#[test]
fn a_patch_splits_into_its_files_with_their_line_counts_and_patches() {
    let patch = "diff --git a/src/a.rs b/src/a.rs\n--- a/src/a.rs\n+++ b/src/a.rs\n@@ -1,2 +1,3 @@\n-old\n+new\n+more\n keep\ndiff --git a/README.md b/README.md\n--- a/README.md\n+++ b/README.md\n@@ -1 +1 @@\n-# Title\n+# Title!\n";
    let files = files_of(patch);
    assert_eq!(files.len(), 2);
    assert_eq!(files[0].path, "src/a.rs");
    assert_eq!((files[0].added, files[0].removed), (2, 1));
    assert!(files[0].patch.starts_with("diff --git a/src/a.rs"));
    assert!(!files[0].patch.contains("README.md"));
    assert_eq!(files[1].path, "README.md");
    assert_eq!((files[1].added, files[1].removed), (1, 1));
}

#[test]
fn a_file_whose_type_changed_is_one_file_with_both_of_its_patches() {
    let patch = "diff --git a/link b/link\ndeleted file mode 100644\n--- a/link\n+++ /dev/null\n@@ -1 +0,0 @@\n-text\ndiff --git a/link b/link\nnew file mode 120000\n--- /dev/null\n+++ b/link\n@@ -0,0 +1 @@\n+target\n";
    let files = files_of(patch);
    assert_eq!(files.len(), 1);
    assert_eq!((files[0].added, files[0].removed), (1, 1));
    assert_eq!(files[0].patch, patch);
}

#[test]
fn the_timeline_lists_comments_reviews_and_commits_in_the_order_they_happened() {
    let activity = json!({
        "comments": [
            {"kind": "issue-comment", "author": {"login": "ann"}, "body": "Looks good",
                "createdAt": "2026-12-01T10:00:00.000Z", "reviewState": null},
            {"kind": "review", "author": {"login": "bo"}, "body": "",
                "createdAt": "2026-12-01T09:00:00.000Z", "reviewState": "APPROVED"},
        ],
        "commits": [
            {"oid": "abc", "messageHeadline": "Fix tests",
                "committedDate": "2026-11-30T08:00:00.000Z", "authors": [{"login": "ann"}]},
        ],
    });
    let events = timeline_of(&activity);
    assert_eq!(
        events
            .iter()
            .map(|event| event.kind.as_str())
            .collect::<Vec<_>>(),
        ["commit", "review", "comment"]
    );
    assert_eq!(events[0].text, "Fix tests");
    assert_eq!(events[0].oid.as_deref(), Some("abc"));
    assert_eq!(events[1].oid, None);
    assert_eq!(events[0].author.as_deref(), Some("ann"));
    assert_eq!(events[1].state.as_deref(), Some("APPROVED"));
    assert_eq!(events[2].text, "Looks good");
}

fn pull_request(checks: Vec<PullRequestCheck>) -> PullRequestDetail {
    PullRequestDetail {
        number: 42,
        title: "Add  it\n now".to_owned(),
        body: String::new(),
        url: URL.to_owned(),
        state: "open".to_owned(),
        draft: false,
        base: "main".to_owned(),
        head: "feature".to_owned(),
        conflicting: false,
        files: 3,
        lines: LineCount::default(),
        checks,
        checks_state: "failing".to_owned(),
        checks_summary: String::new(),
        action: Some("fix".to_owned()),
        merge_method: "merge".to_owned(),
        merge_methods: Vec::new(),
        auto_merge: None,
        auto_merge_method: None,
        head_sha: None,
        abilities: PullRequestAbilities::default(),
    }
}

fn failing(name: &str, status: &str, description: Option<&str>) -> PullRequestCheck {
    PullRequestCheck {
        name: name.to_owned(),
        status: status.to_owned(),
        description: description.map(str::to_owned),
        url: None,
    }
}

#[test]
fn the_fix_prompt_keeps_the_last_twenty_failing_checks_and_counts_the_rest() {
    let checks = (1..=21)
        .map(|n| failing(&format!("c{n:02}"), "failure", None))
        .collect();
    let prompt = pull_request(checks).fix_prompt();
    assert!(prompt.contains("\n> c02\n") && prompt.contains("\n> c21"));
    assert!(!prompt.contains("> c01"));
    assert!(prompt.ends_with("\n1 further findings were omitted."));
}

#[test]
fn the_fix_prompt_without_a_failing_check_says_so_and_a_merge_request_is_named_as_one() {
    let mut pr = pull_request(vec![failing("lint", "success", None)]);
    assert!(pr.fix_prompt().ends_with(
        "No unresolved review findings were returned; inspect the pull request and its failing checks before changing code."
    ));
    pr.url = "https://gitlab.example/group/repo/-/merge_requests/42".to_owned();
    assert!(
        pr.fix_prompt()
            .starts_with("Fix the actionable findings on MR #42")
    );
}

fn comment_json(id: &str, body: &str) -> Value {
    json!({"id": id, "author": {"login": "ann", "name": null, "avatarUrl": null}, "body": body,
        "createdAt": "2026-12-01T10:00:00.000Z", "url": null, "canEdit": id == "c1"})
}

fn thread_json() -> Value {
    json!({"id": "t1", "path": "src/a.rs", "line": 7, "side": "right", "isResolved": false,
        "isOutdated": true, "comments": [comment_json("c1", "First"), comment_json("c2", "Second")],
        "commentCount": 3, "nextCommentsCursor": "next", "canResolve": false})
}

fn open_pull(behind: bool) -> Value {
    let mut pull = detail(
        "open",
        false,
        "mergeable",
        &["merge", "close", "update-branch", "delete-branch"],
        &["merge", "close", "update-branch", "delete-branch"],
        &json!([]),
    );
    pull["capabilities"]["updateMethods"] = json!(["merge", "rebase"]);
    pull["capabilities"]["viewedFiles"] = json!("host");
    pull["capabilities"]["review"]["rangeComment"] = json!(true);
    pull["viewerPermissions"]["updateMethods"] = json!(["merge"]);
    if behind {
        pull["baseComparison"] = json!("behind");
        pull["behindBy"] = json!(2);
    }
    pull
}

#[tokio::test(flavor = "multi_thread")]
async fn the_tab_reads_what_the_viewer_may_do_and_how_a_branch_behind_its_base_updates() {
    let (_, git) = card(open_pull(true), github()).await;
    let read = git.pull_request(42).await.unwrap();
    assert_eq!(
        read.abilities,
        PullRequestAbilities {
            actions: vec![
                "merge".to_owned(),
                "close".to_owned(),
                "update-branch".to_owned()
            ],
            edit_comment: true,
            update_methods: vec!["merge".to_owned()],
            behind_by: Some(2),
            viewed_files: Some("host".to_owned()),
            inline_comment: true,
            range_comment: true,
            reply: true,
            resolve: true,
        }
    );
    let (_, git) = card(open_pull(false), github()).await;
    let read = git.pull_request(42).await.unwrap();
    assert!(read.abilities.update_methods.is_empty());
    assert_eq!(read.abilities.behind_by, None);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_tab_updates_the_branch_with_the_method_chosen() {
    let (fake, git) = card(open_pull(true), github()).await;
    git.run_pull_request_action(42, "update-branch", None, Some("rebase"), None)
        .await
        .unwrap();
    assert_eq!(
        fake.payloads("pullRequests.runAction"),
        vec![
            json!({"projectId": "project-1", "repository": "owner/repo", "number": 42,
            "action": "update-branch", "updateMethod": "rebase"})
        ]
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn viewed_marks_are_read_and_set_on_the_host() {
    let (fake, git) = card(open_pull(false), github()).await;
    assert_eq!(
        git.pull_request_viewed(42).await.unwrap(),
        vec![
            FileViewed {
                path: "src/a.rs".to_owned(),
                state: "viewed".to_owned()
            },
            FileViewed {
                path: "src/b.rs".to_owned(),
                state: "dismissed".to_owned()
            },
        ]
    );
    git.set_pull_request_viewed(
        42,
        vec![
            ("src/a.rs".to_owned(), false),
            ("src/c.rs".to_owned(), true),
        ],
    )
    .await
    .unwrap();
    assert_eq!(
        fake.payloads("pullRequests.setFilesViewed"),
        vec![
            json!({"projectId": "project-1", "repository": "owner/repo", "number": 42,
            "files": [{"path": "src/a.rs", "viewed": false}, {"path": "src/c.rs", "viewed": true}]})
        ]
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn review_threads_are_read_with_their_comments_and_can_be_answered_resolved_and_paged() {
    let (fake, git) = card(open_pull(false), github()).await;
    let comment = |id: &str, body: &str| ThreadComment {
        id: id.to_owned(),
        author: Some("ann".to_owned()),
        body: body.to_owned(),
        at: "2026-12-01T10:00:00.000Z".to_owned(),
        can_edit: id == "c1",
    };
    assert_eq!(
        git.pull_request_threads(42).await.unwrap(),
        vec![ReviewThread {
            id: "t1".to_owned(),
            path: "src/a.rs".to_owned(),
            line: Some(7),
            side: "right".to_owned(),
            resolved: false,
            outdated: true,
            comments: vec![comment("c1", "First"), comment("c2", "Second")],
            comment_count: 3,
            more: Some("next".to_owned()),
            can_resolve: false,
        }]
    );
    assert_eq!(
        git.pull_request_thread_comments(42, "t1", "next")
            .await
            .unwrap(),
        (vec![comment("c3", "Third")], None)
    );
    git.reply_to_thread(42, "t1", "Done").await.unwrap();
    git.resolve_thread(42, "t1", true).await.unwrap();
    git.update_comment(42, "c1", "Renamed").await.unwrap();
    let reference = json!({"projectId": "project-1", "repository": "owner/repo", "number": 42});
    let with = |extra: Value| {
        let mut payload = reference.clone();
        payload
            .as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        payload
    };
    assert_eq!(
        fake.payloads("pullRequests.threadComments"),
        vec![with(json!({"threadId": "t1", "cursor": "next"}))]
    );
    assert_eq!(
        fake.payloads("pullRequests.replyToThread"),
        vec![with(json!({"threadId": "t1", "body": "Done"}))]
    );
    assert_eq!(
        fake.payloads("pullRequests.setThreadResolution"),
        vec![with(json!({"threadId": "t1", "resolved": true}))]
    );
    assert_eq!(
        fake.payloads("pullRequests.updateComment"),
        vec![with(
            json!({"commentId": "c1", "kind": "review-comment", "body": "Renamed"})
        )]
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_review_carries_its_line_comments_as_t3_positions() {
    let (fake, git) = card(open_pull(false), github()).await;
    let comments = vec![
        LineComment {
            path: "src/a.rs".to_owned(),
            position: ReviewPosition::Added { new_line: 4 },
            start: Some(ReviewPosition::Context {
                old_line: 1,
                new_line: 2,
                side: "right".to_owned(),
            }),
            body: "Range".to_owned(),
        },
        LineComment {
            path: "src/a.rs".to_owned(),
            position: ReviewPosition::Deleted { old_line: 9 },
            start: None,
            body: "Gone".to_owned(),
        },
    ];
    git.submit_review(42, ReviewVerdict::RequestChanges, "Two things", &comments)
        .await
        .unwrap();
    assert_eq!(
        fake.payloads("pullRequests.submitReview"),
        vec![
            json!({"projectId": "project-1", "repository": "owner/repo", "number": 42,
            "verdict": "request-changes", "body": "Two things", "comments": [
                {"path": "src/a.rs", "position": {"kind": "added", "newLine": 4},
                    "startPosition": {"kind": "context", "oldLine": 1, "newLine": 2,
                        "side": "right"},
                    "body": "Range"},
                {"path": "src/a.rs", "position": {"kind": "deleted", "oldLine": 9},
                    "body": "Gone"},
            ]})
        ]
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_review_guide_is_read_with_its_stops_and_run_and_is_started_on_the_host() {
    let (fake, git) = card(open_pull(false), github()).await;
    assert_eq!(
        git.review_guide(42).await.unwrap(),
        ReviewGuideState {
            guide: Some(ReviewGuide {
                head_sha: "old".to_owned(),
                generated_at: "2026-12-01T10:00:00.000Z".to_owned(),
                stops: vec![GuideStop {
                    title: "The parser".to_owned(),
                    summary: "Reads **it**.".to_owned(),
                    attention: Some(GuideAttention {
                        kind: "risk".to_owned(),
                        note: "Unbounded.".to_owned(),
                    }),
                    excerpts: vec![GuideExcerpt {
                        path: "src/a.rs".to_owned(),
                        side: "new".to_owned(),
                        start: 3,
                        end: 9,
                        caption: "The loop".to_owned(),
                    }],
                    files: vec![GuideFile {
                        path: "src/b.rs".to_owned(),
                        note: None,
                    }],
                    notes: vec![GuideNote {
                        path: "src/a.rs".to_owned(),
                        line: 4,
                        title: "Name".to_owned(),
                        body: "Rename.".to_owned(),
                    }],
                    questions: vec!["Is it bounded?".to_owned()],
                }],
            }),
            run: Some(GuideRun::Running {
                head_sha: "abc1234".to_owned(),
                started_at: "2026-12-02T10:00:00.000Z".to_owned(),
            }),
            current_head_sha: Some("abc1234".to_owned()),
        }
    );
    git.generate_review_guide(42).await.unwrap();
    assert_eq!(
        fake.payloads("pullRequests.generateReviewGuide"),
        vec![json!({"projectId": "project-1", "repository": "owner/repo", "number": 42})]
    );
}

fn diff_page(path: &str, next: Option<&str>) -> Value {
    json!({
        "patch": format!("diff --git a/{path} b/{path}\n--- a/{path}\n+++ b/{path}\n@@ -0,0 +1 @@\n+x\n"),
        "nextCursor": next,
    })
}

#[tokio::test]
async fn a_diff_is_read_page_by_page_and_says_when_pages_were_left_unread() {
    let mut asked = Vec::new();
    let short = read_diff(|cursor| {
        asked.push(cursor.clone());
        let page = match cursor.as_deref() {
            None => diff_page("a.rs", Some("p2")),
            _ => diff_page("b.rs", None),
        };
        async move { Ok(page) }
    })
    .await
    .unwrap();
    assert_eq!(asked, [None, Some("p2".to_owned())]);
    let paths: Vec<_> = short.files.iter().map(|file| file.path.as_str()).collect();
    assert_eq!((paths, short.more), (vec!["a.rs", "b.rs"], false));

    let mut pages = 0;
    let long = read_diff(|_| {
        pages += 1;
        let page = diff_page(&format!("f{pages}.rs"), Some("next"));
        async move { Ok(page) }
    })
    .await
    .unwrap();
    assert_eq!((pages, long.files.len(), long.more), (20, 20, true));
}
