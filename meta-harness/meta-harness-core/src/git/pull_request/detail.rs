use serde_json::Value;

use crate::git::LineCount;
use crate::git::read::{count, list, names, number, optional, optional_count, strings, text};

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct PullRequestCheck {
    pub name: String,
    pub status: String,
    pub description: Option<String>,
    pub url: Option<String>,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct PullRequestLabel {
    pub name: String,
    pub color: Option<String>,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct PullRequestDetail {
    pub number: u64,
    pub title: String,
    pub body: String,
    pub url: String,
    pub state: String,
    pub draft: bool,
    pub base: String,
    pub head: String,
    pub conflicting: bool,
    pub files: u32,
    pub lines: LineCount,
    pub checks: Vec<PullRequestCheck>,
    pub checks_state: String,
    pub checks_summary: String,
    pub action: Option<String>,
    pub merge_method: String,
    pub merge_methods: Vec<String>,
    #[serde(default)]
    pub default_merge_method: Option<String>,
    pub auto_merge: Option<bool>,
    pub auto_merge_method: Option<String>,
    pub head_sha: Option<String>,
    pub abilities: PullRequestAbilities,
    #[serde(default)]
    pub author: Option<String>,
    #[serde(default)]
    pub viewer: Option<String>,
    #[serde(default)]
    pub reviewers: Vec<String>,
    #[serde(default)]
    pub labels: Vec<PullRequestLabel>,
    #[serde(default)]
    pub review_decision: Option<String>,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Default, PartialEq, Eq)]
pub struct PullRequestAbilities {
    pub actions: Vec<String>,
    pub edit_comment: bool,
    pub update_methods: Vec<String>,
    pub behind_by: Option<u32>,
    pub viewed_files: Option<String>,
    pub inline_comment: bool,
    pub range_comment: bool,
    pub reply: bool,
    pub resolve: bool,
    #[serde(default)]
    pub edit: bool,
    #[serde(default)]
    pub maintainer_edits: Option<bool>,
    #[serde(default)]
    pub label: Option<bool>,
    #[serde(default)]
    pub request_reviewers: Option<bool>,
    #[serde(default)]
    pub search_reviewers: bool,
    #[serde(default)]
    pub react: bool,
    #[serde(default)]
    pub comment: bool,
    #[serde(default)]
    pub verdicts: Vec<String>,
    #[serde(default)]
    pub approval_advisory: bool,
    #[serde(default)]
    pub workflow_approvals: u32,
    #[serde(default)]
    pub stacks: bool,
    #[serde(default)]
    pub stack_actions: bool,
    #[serde(default)]
    pub stack_auto_merge: bool,
    #[serde(default)]
    pub stack_rebase: bool,
    #[serde(default)]
    pub artifacts: bool,
}

impl PullRequestDetail {
    pub(super) fn of(pull: &Value, checks: &Value) -> Self {
        let mut state = text(&pull["state"]);
        let mut listed = &pull["checks"];
        let read = [&pull["observedAt"], &checks["observedAt"]].map(Value::as_f64);
        let newer = !matches!(read, [Some(pulled), Some(checked)] if checked < pulled);
        if newer && !checks.is_null() {
            listed = &checks["checks"];
            if state != "merged" {
                state = text(&checks["state"]);
            }
        }
        let open = state == "open";
        let abilities = PullRequestAbilities::of(
            pull,
            if newer {
                [checks, pull]
            } else {
                [pull, checks]
            },
            open,
        );
        let checks = list(listed, PullRequestCheck::of);
        let rollup = checks_state(&checks);
        let draft = pull["isDraft"] == true;
        let conflicting = open && pull["mergeability"] == "conflicting";
        let mut merge_methods = strings(&pull["capabilities"]["mergeMethods"]);
        merge_methods.retain(|method| pull["mergeCapabilities"][method] == true);
        let action = match rollup {
            _ if !open => None,
            _ if conflicting => Some("resolve"),
            _ if draft => permits(pull, "ready").then_some("ready"),
            "failing" => Some("fix"),
            "pending" => None,
            _ => (permits(pull, "merge") && !merge_methods.is_empty()).then_some("merge"),
        };
        let preferred = merge_methods.iter().find(|method| *method == "merge");
        let merge_method = preferred.or(merge_methods.first());
        Self {
            number: number(&pull["number"]),
            title: text(&pull["title"]),
            body: text(&pull["body"]),
            url: text(&pull["url"]),
            state,
            draft,
            base: text(&pull["baseBranch"]),
            head: text(&pull["headBranch"]),
            conflicting,
            files: count(&pull["changedFiles"]),
            lines: LineCount::of(pull, "additions", "deletions"),
            checks_state: rollup.to_owned(),
            checks_summary: checks_summary(&checks),
            checks,
            action: action.map(str::to_owned),
            merge_method: merge_method.map_or_else(|| "merge".to_owned(), Clone::clone),
            merge_methods,
            default_merge_method: None,
            auto_merge: pull["autoMergeEnabled"].as_bool(),
            auto_merge_method: optional(&pull["autoMergeMethod"]),
            head_sha: optional(&pull["headSha"]),
            abilities,
            author: optional(&pull["author"]["login"]),
            viewer: optional(&pull["viewer"]),
            reviewers: names(&pull["reviewers"], "login"),
            labels: list(&pull["labels"], |label| PullRequestLabel {
                name: text(&label["name"]),
                color: optional(&label["color"]),
            }),
            review_decision: optional(&pull["reviewDecision"]),
        }
    }
}

impl PullRequestAbilities {
    fn of(pull: &Value, newest_first: [&Value; 2], open: bool) -> Self {
        let (offered, viewer) = (&pull["capabilities"], &pull["viewerPermissions"]);
        let granted = |field: &str| {
            let mut granted = strings(&offered[field]);
            if !viewer[field].is_null() {
                let allowed = strings(&viewer[field]);
                granted.retain(|item| allowed.contains(item));
            }
            granted
        };
        let behind =
            open && pull["baseComparison"] == "behind" && pull["mergeability"] == "mergeable";
        let review = &offered["review"];
        let edit = &offered["edit"];
        let mut verdicts = strings(&review["verdicts"]);
        let given = strings(&viewer["verdicts"]);
        verdicts.retain(|verdict| given.contains(verdict));
        let stack_actions = offered["stackActions"] == true;
        let awaiting = newest_first
            .into_iter()
            .find_map(|read| optional_count(&read["workflowApprovalsRequired"]))
            .unwrap_or_default();
        let mut actions = granted("actions");
        if offered["deleteBranch"] != true {
            actions.retain(|action| action != "delete-branch");
        }
        Self {
            actions,
            edit_comment: offered["edit"]["comment"] == true,
            update_methods: match behind {
                true => granted("updateMethods"),
                false => Vec::new(),
            },
            behind_by: optional_count(&pull["behindBy"]).filter(|_| behind),
            viewed_files: optional(&offered["viewedFiles"]),
            inline_comment: review["inlineComment"] == true,
            range_comment: review["rangeComment"] == true,
            reply: review["reply"] == true,
            resolve: review["resolve"] == true && viewer["resolve"] != false,
            edit: edit["changeRequest"] == true && may_edit(pull),
            maintainer_edits: pull["maintainerCanModify"].as_bool().filter(|_| {
                open && edit["maintainerEdits"] == true && viewer["maintainerEdits"] == true
            }),
            label: (offered["labels"] == true).then(|| viewer["labels"] != false),
            request_reviewers: (offered["reviewers"]["request"] == true
                && offered["reviewers"]["listCandidates"] == true)
                .then(|| viewer["requestReviewers"] == true),
            search_reviewers: offered["reviewers"]["searchCandidates"] == true,
            react: offered["reactions"] == true,
            comment: offered["comment"] == true && viewer["comment"] == true,
            verdicts,
            approval_advisory: viewer["approvalAdvisory"] == true,
            workflow_approvals: match open && permits(pull, "approve-workflows") {
                true => awaiting,
                false => 0,
            },
            stacks: offered["stacks"] == true,
            stack_actions,
            stack_auto_merge: stack_actions && offered["stackAutoMerge"] == true,
            stack_rebase: stack_actions && viewer["stackRebase"] == true,
            artifacts: offered["artifacts"] == true
                && text(&pull["url"]).starts_with("https://github.com/"),
        }
    }
}

fn may_edit(pull: &Value) -> bool {
    let viewer = &pull["viewerPermissions"];
    let login = |value: &Value| optional(value).map(|login| login.trim().to_lowercase());
    viewer["editChangeRequest"].as_bool().unwrap_or_else(|| {
        let author = login(&pull["author"]["login"]);
        (author.is_some() && author == login(&pull["viewer"]))
            || strings(&viewer["actions"]).iter().any(|a| a == "merge")
    })
}

fn permits(pull: &Value, action: &str) -> bool {
    ["capabilities", "viewerPermissions"]
        .iter()
        .all(|side| strings(&pull[side]["actions"]).iter().any(|a| a == action))
}

impl PullRequestCheck {
    fn of(check: &Value) -> Self {
        Self {
            name: text(&check["name"]),
            status: text(&check["status"]),
            description: optional(&check["description"]),
            url: optional(&check["url"]),
        }
    }

    pub(super) fn failed(&self) -> bool {
        matches!(self.status.as_str(), "failure" | "cancelled")
    }
}

fn with_status(checks: &[PullRequestCheck], status: &str) -> usize {
    checks.iter().filter(|check| check.status == status).count()
}

fn checks_state(checks: &[PullRequestCheck]) -> &'static str {
    let has = |status| with_status(checks, status) > 0;
    if checks.is_empty() {
        "none"
    } else if checks.iter().any(PullRequestCheck::failed) {
        "failing"
    } else if has("pending") || has("action-required") {
        "pending"
    } else {
        "passing"
    }
}

fn checks_summary(checks: &[PullRequestCheck]) -> String {
    let total = checks.len();
    let failed = checks.iter().filter(|check| check.failed()).count();
    let running = with_status(checks, "pending");
    let awaiting = with_status(checks, "action-required");
    let passed = with_status(checks, "success");
    let mut parts = Vec::new();
    if running > 0 {
        parts.push(format!("{running} of {total} running"));
    }
    if awaiting > 0 {
        parts.push(format!("{awaiting} of {total} awaiting action"));
    }
    match failed {
        0 => {}
        _ if parts.is_empty() => parts.push(format!("{failed} of {total} failing")),
        _ => parts.push(format!("{failed} failed")),
    }
    match parts.as_slice() {
        [] if total == 0 => "No checks reported".to_owned(),
        [] if passed == total => "All checks passed".to_owned(),
        [] => format!("{passed} of {total} passing"),
        parts => parts.join(" · "),
    }
}
