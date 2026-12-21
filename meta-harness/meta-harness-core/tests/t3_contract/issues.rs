use super::*;
use meta_harness_core::{IssueEdit, IssueQuery, IssueRef};

pub(super) async fn check(checkout: &remote::Git, repo: &Path) {
    let listed = checkout
        .issues(&IssueQuery {
            state: "open".to_owned(),
            involvement: "all".to_owned(),
            query: None,
            labels: vec!["bug".to_owned()],
            assignee: Some("octo".to_owned()),
            sort: Some("created".to_owned()),
            hidden_projects: Vec::new(),
            host: Some("github.com".to_owned()),
            cursors: Default::default(),
            project: Some(repo.to_string_lossy().into_owned()),
        })
        .await;
    let project_id = match listed {
        Ok(listing) => {
            assert!(listing.issues.is_empty());
            listing.projects.first().map(|(id, _)| id.clone())
        }
        Err(error) => {
            assert!(error.contains("\"_tag\":\"Issue"), "{error}");
            None
        }
    };
    if let Some(project_id) = project_id {
        let reference = IssueRef {
            project_id,
            tracker: "github".to_owned(),
            host: "github.com".to_owned(),
            scope: "owner/repo".to_owned(),
            key: "1".to_owned(),
        };
        for error in [
            checkout.issue(&reference).await.map(|_| ()).unwrap_err(),
            checkout
                .issue_comments(&reference, "cursor")
                .await
                .map(|_| ())
                .unwrap_err(),
            checkout
                .comment_on_issue(&reference, "Hi", Some("public"))
                .await
                .unwrap_err(),
            checkout
                .react_to_issue(&reference, None, "heart", true)
                .await
                .unwrap_err(),
            checkout
                .update_issue(
                    &reference,
                    &IssueEdit {
                        title: Some("New".to_owned()),
                        ..IssueEdit::default()
                    },
                )
                .await
                .unwrap_err(),
            checkout
                .set_issue_state(&reference, "Closed")
                .await
                .unwrap_err(),
            checkout
                .issue_candidates(&reference.scope_ref(), None)
                .await
                .map(|_| ())
                .unwrap_err(),
        ] {
            assert!(error.contains("\"_tag\":\"Issue"), "{error}");
        }
    }
}
