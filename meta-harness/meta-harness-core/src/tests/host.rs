use std::path::PathBuf;

use serde_json::json;

use super::fake_t3::{Fake, ok};
use super::{Dir, put, read};
use crate::host::{thread_summary, write_settings};
use crate::{AcpAgent, ChecksState, PullRequestState, ThreadPullRequest};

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
        let written = write_settings(&home, std::slice::from_ref(&agent));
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
fn a_listed_thread_carries_the_newest_linked_pull_request_of_its_branch() {
    let linked = |number: u64, head: &str, at: &str, source: &str, draft: bool| {
        json!({"host": "github.com", "repository": "owner/repo", "number": number,
            "url": "u", "source": source, "linkedAt": at, "snapshot": {"headBranch": head,
            "state": "open", "isDraft": draft, "checksState": "pending"}})
    };
    let pulls = json!([
        linked(9, "feature", "2026-12-05T10:00:00.000Z", "agent", true),
        linked(7, "feature", "2026-12-01T10:00:00.000Z", "manual", false),
        linked(11, "other", "2026-12-10T10:00:00.000Z", "created", false),
        linked(
            12,
            "feature",
            "2026-12-20T10:00:00.000Z",
            "stack-dismissed",
            false
        ),
    ]);
    let thread = |branch: &str| {
        let listed = json!({"id": "thread-1", "branch": branch, "pullRequests": pulls});
        thread_summary(&listed).pull_request
    };
    let newest = ThreadPullRequest {
        number: 9,
        state: PullRequestState::Draft,
        checks: ChecksState::Running,
    };
    assert_eq!(thread("feature"), Some(newest));
    assert_eq!(thread("main"), None);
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
        let thread: crate::ThreadSummary = serde_json::from_value(json!({
            "id": "thread-1", "title": "Build it", "updated_ms": null, "branch": "feature",
            "worktree": "/repo-worktree", "running": false, "archived": false, "visited_ms": null,
        }))
        .unwrap();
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
