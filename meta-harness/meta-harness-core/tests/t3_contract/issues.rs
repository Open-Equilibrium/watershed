use super::*;
use meta_harness_core::{IssueEdit, IssueQuery, IssueRef};

pub(super) async fn check(checkout: &remote::Git, repo: &Path) {
    let refused = "\"_tag\":\"Issue";
    let query = IssueQuery {
        state: "open".to_owned(),
        involvement: "all".to_owned(),
        labels: vec!["bug".to_owned()],
        assignee: Some("octo".to_owned()),
        sort: Some("created".to_owned()),
        host: Some("github.com".to_owned()),
        project: Some(repo.to_string_lossy().into_owned()),
        ..IssueQuery::default()
    };
    let listing = match checkout.issues(&query).await {
        Ok(listing) => listing,
        Err(error) => panic!("{error}"),
    };
    assert!(listing.issues.is_empty());
    let (project_id, _) = &listing.projects[0];
    let issue = &IssueRef {
        project_id: project_id.clone(),
        tracker: "github".to_owned(),
        host: "github.com".to_owned(),
        scope: "owner/repo".to_owned(),
        key: "1".to_owned(),
    };
    let edit = IssueEdit {
        title: Some("New".to_owned()),
        ..IssueEdit::default()
    };
    let scope = issue.scope_ref();
    assert_refused(checkout.issue(issue).await, refused);
    assert_refused(checkout.issue_comments(issue, "cursor").await, refused);
    assert_refused(
        checkout.comment_on_issue(issue, "Hi", Some("public")).await,
        refused,
    );
    assert_refused(
        checkout.react_to_issue(issue, None, "heart", true).await,
        refused,
    );
    assert_refused(checkout.update_issue(issue, &edit).await, refused);
    assert_refused(checkout.set_issue_state(issue, "Closed").await, refused);
    assert_refused(checkout.issue_candidates(&scope, None).await, refused);
}
