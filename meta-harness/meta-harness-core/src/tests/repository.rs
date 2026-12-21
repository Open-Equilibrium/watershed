use serde_json::{Value, json};

use super::fake_t3::{Fake, fail, ok};
use crate::ReadProblem;
use crate::git::repository::{
    GitHubRepository, GitHubRepositoryLookup, GitHubStatus, repository_lookup,
    source_control_status,
};

fn auth(status: &str, account: Value) -> Value {
    json!({"status": status, "account": account, "host": {"_tag": "Some", "value": "github.com"},
        "detail": {"_tag": "None"}})
}

fn github(status: &str, auth: Value) -> Value {
    json!({"kind": "github", "label": "GitHub", "executable": "gh", "status": status,
        "installHint": "Install the GitHub command-line tool.", "detail": {"_tag": "None"},
        "version": {"_tag": "Some", "value": "gh version 2.102.0"}, "auth": auth})
}

fn discovery(providers: Vec<Value>) -> Value {
    json!({"versionControlSystems": [], "sourceControlProviders": providers})
}

#[tokio::test(flavor = "multi_thread")]
async fn github_status_names_the_signed_in_login_and_keeps_each_state_apart() {
    let cases = [
        (
            github(
                "available",
                auth("authenticated", json!({"_tag": "Some", "value": "octo"})),
            ),
            GitHubStatus::SignedIn {
                login: "octo".to_owned(),
            },
        ),
        (
            github(
                "available",
                auth("unauthenticated", json!({"_tag": "None"})),
            ),
            GitHubStatus::SignedOut,
        ),
        (
            github("missing", auth("unknown", json!({"_tag": "None"}))),
            GitHubStatus::CliMissing,
        ),
        (
            github("available", auth("unknown", json!({"_tag": "None"}))),
            GitHubStatus::Unknown,
        ),
        (
            json!({"kind": "gitlab", "label": "GitLab", "status": "missing"}),
            GitHubStatus::Unknown,
        ),
    ];
    for (provider, expected) in cases {
        let fake = Fake::start(move |tag, _, id| match tag {
            "server.discoverSourceControl" => {
                vec![ok(id, discovery(vec![provider.clone()]))]
            }
            other => panic!("the GitHub status asked T3 for {other}"),
        })
        .await;
        assert_eq!(
            source_control_status(&fake.client().await).await.unwrap(),
            expected
        );
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_repository_lookup_names_the_repository_t3_found_and_whether_github_renamed_it() {
    for (requested, found, renamed) in [
        ("cli/cli", "cli/cli", false),
        ("CLI/CLI", "cli/cli", false),
        ("old-owner/repo", "new-owner/repo", true),
    ] {
        let fake = Fake::start(move |tag, _, id| match tag {
            "sourceControl.lookupRepository" => vec![ok(
                id,
                json!({"provider": "github", "nameWithOwner": found,
                    "url": format!("https://github.com/{found}"),
                    "sshUrl": format!("git@github.com:{found}.git")}),
            )],
            other => panic!("the repository lookup asked T3 for {other}"),
        })
        .await;
        let lookup = repository_lookup(&fake.client().await, requested)
            .await
            .unwrap();
        assert_eq!(
            lookup,
            GitHubRepositoryLookup {
                repository: Some(GitHubRepository {
                    name_with_owner: found.to_owned(),
                    url: format!("https://github.com/{found}"),
                    ssh_url: format!("git@github.com:{found}.git"),
                    renamed,
                }),
                reason: None,
                detail: None,
            }
        );
        assert_eq!(
            fake.payloads("sourceControl.lookupRepository")[0]["repository"],
            requested
        );
    }
}

fn lookup_failure(github_error: &str, detail: &str) -> Value {
    json!([{"_tag": "Fail", "error": {"_tag": "SourceControlRepositoryError",
        "cause": {"message": "Source control provider github failed.",
            "name": "SourceControlProviderError",
            "cause": {"message": "", "name": "GitHubRepositoryLookupError",
                "cause": {"message": "GitHub answered.", "name": github_error}}},
        "detail": detail, "operation": "lookupRepository", "provider": "github"}}])
}

#[tokio::test(flavor = "multi_thread")]
async fn a_failed_repository_lookup_names_its_reason_from_the_github_error_inside_it() {
    let detail = "Repository owner/repo was not found. Check the owner and name and try again.";
    let cases = [
        ("GitHubApiNotFoundError", ReadProblem::NotFound),
        ("GitHubApiRateLimitError", ReadProblem::RateLimited),
        ("GitHubNotSignedInError", ReadProblem::SignedOut),
        ("GitHubApiAuthenticationError", ReadProblem::SignedOut),
        ("GitHubCliMissingError", ReadProblem::CliMissing),
        ("GitHubApiRequestError", ReadProblem::Unreachable),
        ("GitHubCliFailedError", ReadProblem::Other),
    ];
    for (github_error, expected) in cases {
        let cause = lookup_failure(github_error, detail);
        let fake = Fake::start(move |tag, _, id| match tag {
            "sourceControl.lookupRepository" => vec![fail(id, cause.clone())],
            other => panic!("the repository lookup asked T3 for {other}"),
        })
        .await;
        let lookup = repository_lookup(&fake.client().await, "owner/repo")
            .await
            .unwrap();
        assert_eq!(
            lookup,
            GitHubRepositoryLookup {
                repository: None,
                reason: Some(expected),
                detail: Some(detail.to_owned()),
            },
            "{github_error}"
        );
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_failure_that_is_not_a_repository_lookup_stays_an_error_for_the_caller() {
    let cause = json!([{"_tag": "Fail", "error": {"_tag": "EnvironmentAuthorizationError",
        "message": "The environment refused the request."}}]);
    let fake = Fake::start(move |tag, _, id| match tag {
        "sourceControl.lookupRepository" => vec![fail(id, cause.clone())],
        other => panic!("the repository lookup asked T3 for {other}"),
    })
    .await;
    assert!(
        repository_lookup(&fake.client().await, "owner/repo")
            .await
            .is_err()
    );
}
