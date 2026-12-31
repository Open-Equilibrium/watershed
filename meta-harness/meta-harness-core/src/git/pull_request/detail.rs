use serde_json::Value;

use super::is_conflicting;
use crate::git::LineCount;
use crate::shown::ShownName;
use crate::t3::answer::{Answer, answers, at, each, later, logins, optional, text};

answers! {
    #[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
    pub struct PullRequestCheck {
        pub name: ShownName,
        pub status: String,
        pub description: Option<ShownName>,
        pub url: Option<String>,
    }

    #[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
    pub struct PullRequestLabel {
        pub name: ShownName,
        pub color: Option<String>,
    }

    #[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
    pub struct PullRequestDetail of "pullRequests.detail" {
        pub number: u64,
        pub title: String,
        pub body: String,
        pub url: String,
        pub state: String,
        pub draft: bool = "isDraft",
        pub base: String = "baseBranch",
        pub head: String = "headBranch",
        pub conflicting: bool => is_conflicting,
        pub files: u32 = "changedFiles",
        pub lines: LineCount => |pull| LineCount::counted(pull, "additions", "deletions"),
        pub checks: Vec<PullRequestCheck>,
        pub checks_state: String = "checks" => |checks| checks_state(checks).to_owned(),
        pub checks_summary: String = "checks" => checks_summary,
        pub action: Option<String> => |pull| next_action(pull).map(str::to_owned),
        pub merge_method: String => merge_method,
        pub merge_methods: Vec<String> => merge_methods,
        pub default_merge_method: Option<String> => later,
        pub auto_merge: Option<bool> = "autoMergeEnabled",
        pub auto_merge_method: Option<String> = "autoMergeMethod",
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub head_repository: Option<String> = "headRepositoryNameWithOwner",
        pub head_sha: Option<String> = "headSha",
        pub abilities: PullRequestAbilities => Answer::of,
        pub author: Option<String> = "author.login",
        pub viewer: Option<String>,
        pub reviewers: Vec<String> = "reviewers" => logins,
        pub labels: Vec<PullRequestLabel>,
        pub review_decision: Option<String> = "reviewDecision",
    }

    #[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Default, PartialEq, Eq)]
    pub struct PullRequestAbilities {
        pub actions: Vec<String> => offered_actions,
        pub denied: Vec<String> => denied_actions,
        pub edit_comment: bool = "capabilities.edit.comment",
        pub update_methods: Vec<String> => |pull| match is_behind(pull) {
            true => granted(pull, "updateMethods"),
            false => Vec::new(),
        },
        pub behind_by: Option<u32>
            => |pull| Option::<u32>::of(&pull["behindBy"]).filter(|_| is_behind(pull)),
        pub viewed_files: Option<String> = "capabilities.viewedFiles",
        pub inline_comment: bool = "capabilities.review.inlineComment",
        pub range_comment: bool = "capabilities.review.rangeComment",
        pub reply: bool = "capabilities.review.reply",
        pub resolve: bool => |pull| {
            offers(pull, "review.resolve") && pull["viewerPermissions"]["resolve"] != false
        },
        pub edit: bool => |pull| offers(pull, "edit.changeRequest") && may_edit(pull),
        pub maintainer_edits: Option<bool> => |pull| {
            let editable = offers(pull, "edit.maintainerEdits") && allows(pull, "maintainerEdits");
            pull["maintainerCanModify"].as_bool().filter(|_| is_open(pull) && editable)
        },
        pub label: Option<bool> => |pull| {
            offers(pull, "labels").then(|| pull["viewerPermissions"]["labels"] != false)
        },
        pub request_reviewers: Option<bool> => |pull| {
            (offers(pull, "reviewers.request") && offers(pull, "reviewers.listCandidates"))
                .then(|| allows(pull, "requestReviewers"))
        },
        pub search_reviewers: bool = "capabilities.reviewers.searchCandidates",
        pub react: bool = "capabilities.reactions",
        pub comment: bool => |pull| offers(pull, "comment") && allows(pull, "comment"),
        pub verdicts: Vec<String> => verdicts,
        pub approval_advisory: bool = "viewerPermissions.approvalAdvisory",
        pub workflow_approvals: u32 => |pull| {
            match is_open(pull) && permits(pull, "approve-workflows") {
                true => Answer::of(&pull[APPROVALS]),
                false => 0,
            }
        },
        pub stacks: bool = "capabilities.stacks",
        pub stack_actions: bool = "capabilities.stackActions",
        pub stack_auto_merge: bool
            => |pull| offers(pull, "stackActions") && offers(pull, "stackAutoMerge"),
        pub stack_rebase: bool
            => |pull| offers(pull, "stackActions") && allows(pull, "stackRebase"),
        pub artifacts: bool => |pull| {
            offers(pull, "artifacts") && text(&pull["url"]).starts_with("https://github.com/")
        },
    }
}

const APPROVALS: &str = "workflowApprovalsRequired";

pub(super) fn with_checks(mut pull: Value, mut checks: Value) -> Value {
    if checks.is_null() {
        return pull;
    }
    if !pull.is_object() {
        pull = serde_json::json!({});
    }
    if !checks.is_object() {
        checks = serde_json::json!({});
    }
    let read = [&pull["observedAt"], &checks["observedAt"]].map(Value::as_f64);
    let newer = !matches!(read, [Some(pulled), Some(checked)] if checked < pulled);
    if checks[APPROVALS].is_u64() && (newer || !pull[APPROVALS].is_u64()) {
        pull[APPROVALS] = checks[APPROVALS].take();
    }
    if newer {
        pull["checks"] = checks["checks"].take();
        if pull["state"] != "merged" {
            pull["state"] = checks["state"].take();
        }
    }
    pull
}

fn is_open(pull: &Value) -> bool {
    pull["state"] == "open"
}

fn is_behind(pull: &Value) -> bool {
    is_open(pull) && pull["baseComparison"] == "behind" && pull["mergeability"] == "mergeable"
}

fn offers(pull: &Value, ability: &str) -> bool {
    *at(&pull["capabilities"], ability) == true
}

fn allows(pull: &Value, ability: &str) -> bool {
    pull["viewerPermissions"][ability] == true
}

fn granted(pull: &Value, field: &str) -> Vec<String> {
    let mut granted: Vec<String> = Answer::of(&pull["capabilities"][field]);
    let viewer = &pull["viewerPermissions"][field];
    if !viewer.is_null() {
        let allowed = Vec::<String>::of(viewer);
        granted.retain(|item| allowed.contains(item));
    }
    granted
}

fn offered_actions(pull: &Value) -> Vec<String> {
    let mut actions = granted(pull, "actions");
    if !offers(pull, "deleteBranch") {
        actions.retain(|action| action != "delete-branch");
    }
    actions
}

fn denied_actions(pull: &Value) -> Vec<String> {
    let allowed = granted(pull, "actions");
    let mut denied: Vec<String> = Answer::of(at(pull, "capabilities.actions"));
    denied.retain(|action| !allowed.contains(action));
    denied
}

fn verdicts(pull: &Value) -> Vec<String> {
    let mut verdicts: Vec<String> = Answer::of(at(pull, "capabilities.review.verdicts"));
    let given: Vec<String> = Answer::of(at(pull, "viewerPermissions.verdicts"));
    verdicts.retain(|verdict| given.contains(verdict));
    verdicts
}

fn merge_methods(pull: &Value) -> Vec<String> {
    let mut methods: Vec<String> = Answer::of(at(pull, "capabilities.mergeMethods"));
    methods.retain(|method| pull["mergeCapabilities"][method] == true);
    methods
}

fn merge_method(pull: &Value) -> String {
    let methods = merge_methods(pull);
    let preferred = methods.iter().find(|method| *method == "merge");
    preferred
        .or(methods.first())
        .map_or_else(|| "merge".to_owned(), Clone::clone)
}

fn next_action(pull: &Value) -> Option<&'static str> {
    match checks_state(&pull["checks"]) {
        _ if !is_open(pull) => None,
        _ if is_conflicting(pull) => Some("resolve"),
        _ if pull["isDraft"] == true => permits(pull, "ready").then_some("ready"),
        "failing" => Some("fix"),
        "pending" => None,
        _ => (permits(pull, "merge") && !merge_methods(pull).is_empty()).then_some("merge"),
    }
}

fn may_edit(pull: &Value) -> bool {
    let viewer = &pull["viewerPermissions"];
    let login = |value: &Value| optional(value).map(|login: String| login.trim().to_lowercase());
    viewer["editChangeRequest"].as_bool().unwrap_or_else(|| {
        let author = login(&pull["author"]["login"]);
        (author.is_some() && author == login(&pull["viewer"]))
            || each(&viewer["actions"]).any(|action| action == "merge")
    })
}

fn permits(pull: &Value, action: &str) -> bool {
    ["capabilities", "viewerPermissions"]
        .iter()
        .all(|side| each(&pull[side]["actions"]).any(|offered| offered == action))
}

impl PullRequestCheck {
    pub(super) fn failed(&self) -> bool {
        matches!(self.status.as_str(), "failure" | "cancelled")
    }
}

fn with_status(checks: &[PullRequestCheck], status: &str) -> usize {
    checks.iter().filter(|check| check.status == status).count()
}

fn checks_state(checks: &Value) -> &'static str {
    let checks: &[PullRequestCheck] = &Vec::of(checks);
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

fn checks_summary(checks: &Value) -> String {
    let checks: &[PullRequestCheck] = &Vec::of(checks);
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
