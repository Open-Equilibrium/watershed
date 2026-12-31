use super::*;
use meta_harness_core::{BrowserViewport, RequestId};

fn answer<T>(result: Result<T, String>) -> String {
    result.err().unwrap_or_default()
}

#[tokio::test(flavor = "multi_thread")]
async fn commands_that_only_pass_fields_on_have_the_form_t3_expects() {
    let (dir, repo, _) = fixture();
    let (service, host) = start_service(dir.path()).await;
    let project = host.project(&repo).await.unwrap();
    let begun = start("Hi", Workspace::Checkout, Permissions::FullAccess);
    let thread = project.start(begun).await.unwrap();
    wait(&thread, completed(1)).await;
    let (git, fill) = (thread.git(), BrowserViewport::Fill);
    let gone = RequestId("gone".to_owned());

    thread.browser_close("tab").await.unwrap();
    assert!(thread.host_resources().await.unwrap().cpu_count > 0);
    let found = git.search_entries("readme", 5).await.unwrap();
    assert_eq!(found[0].path, "README.md");
    for (said, expected) in [
        (answer(thread.dismiss(&gone).await), "already been answered"),
        (
            answer(thread.browser_resize("tab", &fill).await),
            "PreviewSessionLookupError",
        ),
        (answer(thread.handoff_cancel().await), "no move to cancel"),
        (answer(thread.handoff_adopt().await), "was not moved here"),
        (
            answer(thread.handoff_decline("item").await),
            "already answered",
        ),
        (answer(thread.stop_server(1, 9).await), "not-found"),
        (
            answer(git.resolve_pull_request("#42").await),
            "getChangeRequest",
        ),
        (
            answer(git.pull_request_worktree("#42").await),
            "getChangeRequest",
        ),
        (answer(host.workflow_run("run").await), "Workflows are off"),
        (
            answer(host.resume_workflow("run").await),
            "Workflows are off",
        ),
        (
            answer(host.cancel_workflow("run").await),
            "Workflows are off",
        ),
    ] {
        assert!(said.contains(expected), "{expected}: {said}");
    }
    service.stop().await;
}
