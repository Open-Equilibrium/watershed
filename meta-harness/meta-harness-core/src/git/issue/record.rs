use serde_json::Value;

use super::{
    IssueAbilities, IssueComment, IssueDetail, IssueEvent, IssueLinkedPullRequest, IssueListing,
    IssueReaction, IssueRef, IssueScope, IssueSummary, IssueTracker,
};
use crate::git::project::projects_of;
use crate::git::read::{count, cursors, list, names, number, optional, problem_of, strings, text};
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
            project_title: text(&entry["projectTitle"]),
            display_key: text(&entry["displayKey"]),
            title: text(&entry["title"]),
            url: text(&entry["url"]),
            state: text(&entry["state"]["category"]),
            state_name: text(&entry["state"]["name"]),
            author: optional(&entry["author"]["login"]),
            created: text(&entry["createdAt"]),
            updated: text(&entry["updatedAt"]),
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
            body: text(&comment["body"]),
            at: text(&comment["createdAt"]),
            internal: comment["internal"] == true,
            reactions: reactions_of(&comment["reactions"]),
        }
    }
}

impl IssueDetail {
    pub(super) fn of(issue: &Value, reference: &IssueRef) -> Self {
        let mut summary = IssueSummary::of(issue);
        if summary.reference.project_id.is_empty() {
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
            linked: list(&issue["linkedPullRequests"], |pull| {
                IssueLinkedPullRequest {
                    repository: text(&pull["repository"]),
                    number: number(&pull["number"]),
                    title: text(&pull["title"]),
                    url: text(&pull["url"]),
                    state: text(&pull["state"]),
                    draft: pull["isDraft"] == true,
                    closes: pull["closesIssue"] == true,
                }
            }),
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

fn reactions_of(value: &Value) -> Vec<IssueReaction> {
    each(value)
        .filter(|reaction| count(&reaction["count"]) > 0)
        .map(|reaction| IssueReaction {
            content: text(&reaction["content"]),
            count: count(&reaction["count"]),
            actors: strings(&reaction["actors"]),
            mine: reaction["viewerHasReacted"] == true,
        })
        .collect()
}

pub(super) fn project_names(shell: &Value) -> Vec<(String, String)> {
    projects_of(shell)
        .filter(|project| project["deletedAt"].is_null())
        .filter_map(|project| Some((optional(&project["id"])?, optional(&project["title"])?)))
        .collect()
}
