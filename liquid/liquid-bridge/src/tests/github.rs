use meta_harness_core::{GitHubRepository, GitHubRepositoryLookup, GitHubStatus, ReadProblem};

use crate::api::git::BridgeReadProblem;
use crate::api::github::{
    BridgeGitHubRepository, BridgeGitHubRepositoryLookup, BridgeGitHubState, BridgeGitHubStatus,
};
use crate::mirror::Mirror;

#[test]
fn a_github_login_and_repository_name_are_shown_without_hidden_characters() {
    assert_eq!(
        github_status(GitHubStatus::SignedIn {
            login: "oc\u{200b}to".to_owned(),
        }),
        BridgeGitHubStatus {
            state: BridgeGitHubState::SignedIn,
            login: Some("oc<U+200B>to".to_owned()),
        }
    );
    assert_eq!(
        repository_lookup(GitHubRepositoryLookup {
            repository: Some(GitHubRepository {
                name_with_owner: "cli/\u{200b}cli".to_owned(),
                url: "https://github.com/cli/cli".to_owned(),
                ssh_url: "git@github.com:cli/cli.git".to_owned(),
                renamed: true,
            }),
            reason: None,
            detail: None,
        }),
        BridgeGitHubRepositoryLookup {
            repository: Some(BridgeGitHubRepository {
                name_with_owner: "cli/<U+200B>cli".to_owned(),
                url: "https://github.com/cli/cli".to_owned(),
                ssh_url: "git@github.com:cli/cli.git".to_owned(),
                renamed: true,
            }),
            reason: None,
            detail: None,
        }
    );
}

#[test]
fn every_status_and_failure_reason_keeps_its_meaning_across_the_bridge() {
    for (status, expected) in [
        (GitHubStatus::SignedOut, BridgeGitHubState::SignedOut),
        (GitHubStatus::CliMissing, BridgeGitHubState::CliMissing),
        (GitHubStatus::Unknown, BridgeGitHubState::Unknown),
    ] {
        assert_eq!(
            github_status(status),
            BridgeGitHubStatus {
                state: expected,
                login: None,
            }
        );
    }
    for (problem, expected) in [
        (ReadProblem::SignedOut, BridgeReadProblem::SignedOut),
        (ReadProblem::CliMissing, BridgeReadProblem::CliMissing),
        (ReadProblem::RateLimited, BridgeReadProblem::RateLimited),
        (ReadProblem::NotFound, BridgeReadProblem::NotFound),
        (ReadProblem::Unreachable, BridgeReadProblem::Unreachable),
        (ReadProblem::Other, BridgeReadProblem::Other),
    ] {
        assert_eq!(
            repository_lookup(GitHubRepositoryLookup {
                repository: None,
                reason: Some(problem),
                detail: Some("Repository owner/repo was not found.".to_owned()),
            }),
            BridgeGitHubRepositoryLookup {
                repository: None,
                reason: Some(expected),
                detail: Some("Repository owner/repo was not found.".to_owned()),
            }
        );
    }
}

fn github_status(status: GitHubStatus) -> BridgeGitHubStatus {
    status.mirror()
}

fn repository_lookup(lookup: GitHubRepositoryLookup) -> BridgeGitHubRepositoryLookup {
    lookup.mirror()
}
