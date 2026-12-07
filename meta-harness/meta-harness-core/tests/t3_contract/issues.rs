use super::*;
use meta_harness_core::IssueQuery;

#[tokio::test(flavor = "multi_thread")]
async fn the_issue_list_reaches_the_pinned_t3_and_holds_with_or_without_a_github_sign_in() {
    let (_dir, repo, home) = fixture();
    git(
        &repo,
        &["remote", "add", "origin", "git@github.com:owner/repo.git"],
    );
    let (service, host) = start_service(&home).await;
    let checkout = host.project(&repo).await.unwrap().git();
    checkout.status().await.unwrap();
    let listed = checkout
        .issues(&IssueQuery {
            state: "open".to_owned(),
            involvement: "all".to_owned(),
            query: None,
        })
        .await;
    match listed {
        Ok(listing) => assert!(listing.issues.is_empty()),
        Err(error) => assert!(error.contains("\"_tag\":\"Issue"), "{error}"),
    }
    service.stop().await;
}
