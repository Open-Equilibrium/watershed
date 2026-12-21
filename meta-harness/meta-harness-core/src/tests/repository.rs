use serde_json::{Value, json};

use super::git::{Reply, answering};
use crate::git::repository::{repository_lookup, source_control_status};

#[tokio::test(flavor = "multi_thread")]
async fn github_status_names_the_signed_in_login_and_keeps_each_state_apart() {
    let github = |status: &str, auth: &str, account: Value| json!({"kind": "github", "status": status, "auth": {"status": auth, "account": account}});
    let octo = json!({"_tag": "Some", "value": "octo"});
    let nobody = json!({"_tag": "None"});
    let untold = json!({"_tag": "None", "value": "octo"});
    for (provider, expected) in [
        (
            github("available", "authenticated", octo),
            json!({"signed_in": {"login": "octo"}}),
        ),
        (
            github("available", "authenticated", nobody.clone()),
            json!("unknown"),
        ),
        (
            github("available", "authenticated", untold),
            json!("unknown"),
        ),
        (
            github("available", "authenticated", json!({"value": "octo"})),
            json!("unknown"),
        ),
        (
            github("available", "unauthenticated", nobody.clone()),
            json!("signed_out"),
        ),
        (
            github("missing", "unknown", nobody.clone()),
            json!("cli_missing"),
        ),
        (github("available", "unknown", nobody), json!("unknown")),
        (
            json!({"kind": "gitlab", "status": "missing"}),
            json!("unknown"),
        ),
    ] {
        let discovery = Reply::Value(json!({"sourceControlProviders": [provider]}));
        let fake = answering(vec![("server.discoverSourceControl", discovery)]).await;
        let status = source_control_status(&fake.client().await).await.unwrap();
        assert_eq!(json!(status), expected);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_repository_lookup_names_a_renamed_repository_or_why_github_did_not_answer() {
    const LOOKUP: &str = "sourceControl.lookupRepository";
    for (requested, found, renamed) in [
        ("cli/cli", "cli/cli", false),
        (" CLI/CLI ", "cli/cli", false),
        ("old-owner/repo", "new-owner/repo", true),
    ] {
        let answer = json!({"nameWithOwner": found, "url": "web", "sshUrl": "ssh"});
        let fake = answering(vec![(LOOKUP, Reply::Value(answer))]).await;
        let lookup = repository_lookup(&fake.client().await, requested).await;
        assert_eq!(
            json!(lookup.unwrap()),
            json!({"repository": {"name_with_owner": found, "url": "web", "ssh_url": "ssh",
                "renamed": renamed}, "reason": null, "detail": null})
        );
        assert_eq!(
            fake.payloads(LOOKUP),
            [json!({"provider": "github", "repository": requested.trim()})]
        );
    }
    for (github_error, reason) in [
        ("GitHubApiNotFoundError", "not_found"),
        ("GitHubApiRateLimitError", "rate_limited"),
        ("GitHubNotSignedInError", "signed_out"),
        ("GitHubApiAuthenticationError", "signed_out"),
        ("GitHubCliMissingError", "cli_missing"),
        ("GitHubApiRequestError", "unreachable"),
        ("GitHubCliFailedError", "other"),
    ] {
        let cause = json!({"name": "SourceControlProviderError", "cause": {
            "name": "GitHubRepositoryLookupError", "cause": {"name": github_error}}});
        let failure = json!({"_tag": "SourceControlRepositoryError", "cause": cause,
            "detail": "GitHub answered."});
        let fake = answering(vec![(LOOKUP, Reply::Fail(failure))]).await;
        let lookup = repository_lookup(&fake.client().await, "owner/repo").await;
        assert_eq!(
            json!(lookup.unwrap()),
            json!({"repository": null, "reason": reason, "detail": "GitHub answered."})
        );
    }
    let refused = json!({"_tag": "EnvironmentAuthorizationError", "message": "refused"});
    let fake = answering(vec![(LOOKUP, Reply::Fail(refused))]).await;
    let lookup = repository_lookup(&fake.client().await, "owner/repo").await;
    assert!(lookup.unwrap_err().contains("refused"));
}
