use meta_harness_core::{IssueRef, IssueSummary};

use crate::api::git::{BridgeIssueRef, BridgeIssueSummary};
use crate::mirror::Mirror;

#[test]
fn an_issue_crosses_with_its_counts_and_its_title_and_labels_with_hidden_characters_written_out() {
    let summary: BridgeIssueSummary = Mirror::mirror(IssueSummary {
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
        created: "2026-11-15T09:00:00.000Z".to_owned(),
        updated: "2026-11-16T10:00:00.000Z".to_owned(),
        closed: Some("2026-11-17T08:00:00.000Z".to_owned()),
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
            created: Some("2026-11-15T09:00:00.000Z".to_owned()),
            updated: "2026-11-16T10:00:00.000Z".to_owned(),
            closed: Some("2026-11-17T08:00:00.000Z".to_owned()),
            labels: vec!["bug<U+202E>".to_owned()],
            assignees: vec!["ana".to_owned()],
            comments: 3,
        }
    );
}

#[test]
fn an_issue_keeps_its_raw_title_body_labels_people_and_states_for_edits() {
    use meta_harness_core::{IssueAbilities, IssueDetail, IssueReaction};
    let heart = "Love it \u{2764}\u{fe0f}";
    let detail: crate::api::git::BridgeIssueDetail = Mirror::mirror(IssueDetail {
        summary: IssueSummary {
            reference: IssueRef {
                project_id: "p".to_owned(),
                tracker: "github".to_owned(),
                host: "github.com".to_owned(),
                scope: "o/r".to_owned(),
                key: "7".to_owned(),
            },
            project_title: "repo".to_owned(),
            display_key: "#7".to_owned(),
            title: heart.to_owned(),
            url: String::new(),
            state: "open".to_owned(),
            state_name: "Open".to_owned(),
            author: None,
            created: String::new(),
            updated: String::new(),
            closed: None,
            labels: vec!["good \u{200d} first".to_owned()],
            assignees: vec!["ana".to_owned()],
            comments: 0,
        },
        body: heart.to_owned(),
        reactions: Some(vec![IssueReaction {
            content: "heart".to_owned(),
            count: 2,
            actors: vec!["ana".to_owned(), "b\u{202e}o".to_owned()],
            mine: true,
        }]),
        comments: Vec::new(),
        comments_cursor: None,
        comments_unavailable: false,
        comment_audiences: true,
        events: Vec::new(),
        linked: Vec::new(),
        states: vec!["Open".to_owned(), "Won\u{200d}t fix".to_owned()],
        can: IssueAbilities::default(),
    });
    assert_eq!(detail.summary.title, "Love it \u{2764}<U+FE0F>");
    assert_eq!(detail.raw_title, heart);
    assert_eq!(detail.raw_body, heart);
    assert_eq!(detail.labels[0].value, "good \u{200d} first");
    assert_eq!(detail.labels[0].shown, "good <U+200D> first");
    assert_eq!(detail.states[1].value, "Won\u{200d}t fix");
    let hearts = &detail.reactions.unwrap()[0];
    assert_eq!((hearts.count, hearts.mine), (2, true));
    assert_eq!(hearts.actors, ["ana", "b<U+202E>o"]);
    assert!(detail.comment_audiences);
}

#[test]
fn assignee_choices_carry_the_login_the_issue_holds() {
    let found: crate::api::git::BridgeIssueCandidates = meta_harness_core::IssueCandidates {
        labels: Vec::new(),
        assignees: vec![("MDQ6VXNlcjE=".to_owned(), "ana".to_owned())],
        truncated: false,
    }
    .mirror();
    let choice = &found.assignees[0];
    assert_eq!(
        (choice.value.as_str(), choice.shown.as_str()),
        ("ana", "ana")
    );
}

#[test]
fn a_thread_links_the_issue_by_its_raw_key_and_address_not_as_shown() {
    use crate::api::git::BridgeIssueRef;
    use crate::api::session::issue_link;
    use meta_harness_core::ThreadChange;
    let change = issue_link(
        BridgeIssueRef {
            project_id: "p".to_owned(),
            tracker: "github".to_owned(),
            host: "github.com".to_owned(),
            scope: "o/r".to_owned(),
            key: "7".to_owned(),
        },
        "https://github.com/o/r/issues/7<U+200B>",
        "#7<U+200B>",
        "Crash".to_owned(),
    );
    let ThreadChange::LinkIssue {
        url, display_key, ..
    } = change
    else {
        panic!("not a link: {change:?}");
    };
    assert_eq!(url, "https://github.com/o/r/issues/7\u{200b}");
    assert_eq!(display_key, "#7\u{200b}");
}
