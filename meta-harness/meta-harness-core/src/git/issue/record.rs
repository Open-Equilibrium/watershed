use serde_json::Value;

use super::{
    IssueAbilities, IssueComment, IssueDetail, IssueEvent, IssueLinkedPullRequest, IssueListing,
    IssueRef, IssueScope, IssueSummary, IssueTracker,
};
use crate::git::project::projects_of;
use crate::git::reaction::reactions_of;
use crate::git::read::{count, cursors, list, names, optional, problem_of, shown, text};
use crate::host::each;

impl IssueScope {
    fn of(value: &Value) -> Self {
        Self {
            project_id: text(&value["projectId"]),
            tracker: text(&value["tracker"]),
            host: text(&value["host"]),
            scope: text(&value["scope"]),
        }
    }
}

impl IssueSummary {
    fn of(entry: &Value) -> Self {
        Self {
            reference: IssueRef {
                project_id: text(&entry["projectId"]),
                tracker: text(&entry["tracker"]),
                host: text(&entry["host"]),
                scope: text(&entry["scope"]),
                key: text(&entry["key"]),
            },
            project_title: shown(&entry["projectTitle"]),
            display_key: shown(&entry["displayKey"]),
            title: shown(&entry["title"]),
            url: shown(&entry["url"]),
            state: shown(&entry["state"]["category"]),
            state_name: shown(&entry["state"]["name"]),
            author: optional(&entry["author"]["login"]),
            created: shown(&entry["createdAt"]),
            updated: shown(&entry["updatedAt"]),
            closed: optional(&entry["closedAt"]),
            labels: names(&entry["labels"], "name"),
            assignees: names(&entry["assignees"], "login"),
            comments: count(&entry["commentCount"]),
        }
    }
}

impl IssueListing {
    pub(super) fn of(result: &Value) -> Self {
        let unconfigured = each(&result["trackers"])
            .filter(|tracker| tracker["configured"] == false)
            .filter_map(|tracker| optional(&tracker["detail"]));
        Self {
            issues: list(&result["entries"], IssueSummary::of),
            problems: each(&result["errors"])
                .map(problem_of)
                .chain(unconfigured)
                .collect(),
            projects: Vec::new(),
            scopes: list(&result["scopes"], IssueScope::of),
            trackers: list(&result["trackers"], |tracker| IssueTracker {
                tracker: text(&tracker["tracker"]),
                host: text(&tracker["host"]),
                projects: count(&tracker["projectCount"]),
                configured: tracker["configured"] != false,
                detail: optional(&tracker["detail"]),
            }),
            next_cursors: cursors(&result["nextCursors"]),
            reason: None,
        }
    }
}

impl IssueComment {
    pub(super) fn of(comment: &Value) -> Self {
        Self {
            id: text(&comment["id"]),
            author: optional(&comment["author"]["login"]),
            body: shown(&comment["body"]),
            at: text(&comment["createdAt"]),
            internal: comment["internal"] == true,
            reactions: reactions_of(&comment["reactions"]),
        }
    }
}

impl IssueLinkedPullRequest {
    fn of(pull: &Value) -> Option<Self> {
        let number = pull["number"].as_u64()?;
        if !(1..=crate::t3::SAFE_INTEGER_MAX).contains(&number) {
            return None;
        }
        Some(Self {
            repository: shown(&pull["repository"]),
            number,
            title: shown(&pull["title"]),
            url: text(&pull["url"]),
            state: text(&pull["state"]),
            draft: pull["isDraft"] == true,
            closes: pull["closesIssue"] == true,
        })
    }
}

impl IssueDetail {
    pub(super) fn of(issue: &Value, reference: &IssueRef) -> Self {
        let mut summary = IssueSummary::of(issue);
        if issue["projectId"].as_str().is_none() {
            summary
                .reference
                .project_id
                .clone_from(&reference.project_id);
        }
        let reactions = &issue["reactions"];
        Self {
            summary,
            body: text(&issue["body"]),
            reactions: reactions.is_array().then(|| reactions_of(reactions)),
            comments: list(&issue["comments"], IssueComment::of),
            comments_cursor: optional(&issue["commentsCursor"]),
            comments_unavailable: issue["commentsUnavailable"] == true,
            comment_audiences: issue["commentAudiences"] == true,
            events: list(&issue["events"], |event| IssueEvent {
                id: text(&event["id"]),
                kind: text(&event["kind"]),
                actor: optional(&event["actor"]["login"]),
                at: text(&event["createdAt"]),
                detail: optional(&event["detail"]),
                reference_url: optional(&event["reference"]["url"]),
            }),
            linked: each(&issue["linkedPullRequests"])
                .filter_map(IssueLinkedPullRequest::of)
                .collect(),
            states: names(&issue["states"], "name"),
            can: IssueAbilities::of(issue),
        }
    }
}

impl IssueAbilities {
    fn of(issue: &Value) -> Self {
        let (offered, viewer) = (&issue["capabilities"], &issue["viewerPermissions"]);
        let writable = issue["writable"] != false;
        let allowed = |field: &str| writable && offered[field] == true && viewer[field] != false;
        Self {
            comment: allowed("comment"),
            edit: allowed("edit"),
            labels: allowed("labels"),
            assignees: allowed("assignees"),
            set_state: writable
                && viewer["setState"] != false
                && each(&issue["states"]).count() > 1,
            react: writable && offered["reactions"] == true,
        }
    }
}

pub(super) fn project_names(shell: &Value) -> Vec<(String, String)> {
    projects_of(shell)
        .filter(|project| project["deletedAt"].is_null())
        .filter_map(|project| Some((optional(&project["id"])?, optional(&project["title"])?)))
        .collect()
}
