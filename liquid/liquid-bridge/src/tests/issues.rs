use meta_harness_core::{IssueRef, IssueSummary};

use crate::api::git::{BridgeIssueRef, BridgeIssueSummary, issue_summary};

#[test]
fn an_issue_crosses_with_its_counts_and_its_title_and_labels_with_hidden_characters_written_out() {
    let summary = issue_summary(IssueSummary {
        reference: IssueRef {
            project_id: "project-1".to_owned(),
            tracker: "github".to_owned(),
            host: "github.com".to_owned(),
            scope: "owner/repo".to_owned(),
            key: "7".to_owned(),
        },
        project_title: "repo".to_owned(),
        display_key: "#7".to_owned(),
        title: "Crash\u{200b}on start".to_owned(),
        url: "https://github.com/owner/repo/issues/7".to_owned(),
        state: "open".to_owned(),
        state_name: "Open".to_owned(),
        author: Some("octo".to_owned()),
        updated: "2026-11-16T10:00:00.000Z".to_owned(),
        labels: vec!["bug\u{202e}".to_owned()],
        assignees: vec!["ana".to_owned()],
        comments: 3,
    });
    assert_eq!(
        summary,
        BridgeIssueSummary {
            reference: BridgeIssueRef {
                project_id: "project-1".to_owned(),
                tracker: "github".to_owned(),
                host: "github.com".to_owned(),
                scope: "owner/repo".to_owned(),
                key: "7".to_owned(),
            },
            project_title: "repo".to_owned(),
            display_key: "#7".to_owned(),
            title: "Crash<U+200B>on start".to_owned(),
            url: "https://github.com/owner/repo/issues/7".to_owned(),
            state: "open".to_owned(),
            state_name: "Open".to_owned(),
            author: Some("octo".to_owned()),
            updated: "2026-11-16T10:00:00.000Z".to_owned(),
            labels: vec!["bug<U+202E>".to_owned()],
            assignees: vec!["ana".to_owned()],
            comments: 3,
        }
    );
}
