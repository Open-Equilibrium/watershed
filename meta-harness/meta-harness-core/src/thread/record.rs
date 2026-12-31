use std::borrow::Cow;
use std::collections::{HashMap, HashSet};

use serde_json::Value;

use super::timeline_event::chat_event;
use super::tool_use::{tool_use, unwrapped};
use super::{Revertible, Turn, TurnFile, TurnStatus};
use crate::event::{
    Attached, ItemDetail, ItemKind, ItemStatus, McpSignIn, MediaSize, RequestId, StepStatus,
    TaskStep, TokenUsage, TurnId,
};
use crate::t3::answer::Answer;
use crate::t3::{Projection, millis, prompt_of};
use crate::{Attachment, AttachmentKind};

pub(super) fn active(run: &Value) -> bool {
    matches!(
        run["status"].as_str(),
        Some("starting" | "running" | "waiting")
    )
}

pub(super) fn run_id(runs: &[Value], matches: impl Fn(&Value) -> bool) -> Option<Value> {
    runs.iter().find(|r| matches(r)).map(|r| r["id"].clone())
}

pub(super) fn run_at(projection: &Projection, turn: u64) -> Result<&Value, String> {
    projection
        .runs
        .iter()
        .find(|r| r["ordinal"].as_u64() == Some(turn) && r["status"] != "rolled_back")
        .ok_or_else(|| format!("Turn {turn} is not in this thread."))
}

pub(super) fn by_routine<'a>(projection: &'a Projection, mut run: &'a Value) -> bool {
    const CONTINUES: [&str; 3] = [
        "restartContinuationOfRunId",
        "usageLimitContinuationOfRunId",
        "manualContinuationOfRunId",
    ];
    loop {
        let items = projection.turn_items.iter();
        let items = items.filter(|item| item["type"] == "user_message");
        let told = items
            .chain(&projection.messages)
            .filter(|told| told["runId"] == run["id"] || told["id"] == run["userMessageId"]);
        let told: Vec<_> = told.collect();
        if told.iter().any(|told| told["scheduledTaskId"].is_string()) {
            return true;
        }
        let earlier = |other: &&Value| other["ordinal"].as_u64() < run["ordinal"].as_u64();
        let earlier = projection.runs.iter().filter(earlier);
        let continued = CONTINUES.iter().find_map(|key| run[*key].as_str());
        let before = match continued {
            Some(id) => earlier.into_iter().find(|other| other["id"] == id),
            None if told.iter().any(|told| by_t3(told)) => {
                earlier.max_by_key(|other| other["ordinal"].as_u64())
            }
            None => None,
        };
        match before {
            Some(before) => run = before,
            None => return false,
        }
    }
}

fn by_t3(message: &Value) -> bool {
    message["createdBy"] == "agent"
        && message["role"] != "assistant"
        && (message["notification"].is_object()
            || message["delegatedCompletion"].is_object()
            || matches!(
                message["creationSource"].as_str(),
                Some("server" | "provider")
            ))
}

pub(super) fn checkpoints<'a>(
    projection: &'a Projection,
    statuses: &[&str],
) -> HashMap<u64, &'a Value> {
    let repositories = repository_scopes(projection);
    projection
        .checkpoints
        .iter()
        .rev()
        .filter(|c| statuses.iter().any(|status| c["status"] == *status))
        .filter(|c| !of_any(&repositories, &c["scopeId"]))
        .filter_map(|c| {
            let ordinal = match c["appRunOrdinal"].as_u64() {
                Some(0) => return None,
                Some(n) => n,
                None if c["appRunOrdinal"].is_null() && c["ordinalWithinScope"] == 0 => 0,
                None => return None,
            };
            Some((ordinal, c))
        })
        .collect()
}

fn repository_scopes(projection: &Projection) -> HashSet<&str> {
    projection
        .scopes
        .iter()
        .filter(|scope| scope["repositoryPath"].is_string())
        .filter_map(|scope| scope["id"].as_str())
        .collect()
}

fn of_any(ids: &HashSet<&str>, id: &Value) -> bool {
    id.as_str().is_some_and(|id| ids.contains(id))
}

pub(super) fn predecessor(projection: &Projection, ready: &HashMap<u64, &Value>, turn: u64) -> u64 {
    projection
        .runs
        .iter()
        .filter(|run| run["status"] != "rolled_back")
        .filter_map(|run| run["ordinal"].as_u64())
        .filter(|&ordinal| ordinal < turn && ready.contains_key(&ordinal))
        .max()
        .unwrap_or(0)
}

pub(super) fn withdrawn(run: &Value) -> bool {
    run["status"] == "cancelled" && run["startedAt"].is_null()
}

pub(super) struct Kept<'a> {
    own_worktree: bool,
    turns: Vec<u64>,
    checkpoints: HashMap<u64, &'a Value>,
}

impl<'a> Kept<'a> {
    pub fn of(projection: &'a Projection) -> Self {
        let mut turns: Vec<_> = projection
            .runs
            .iter()
            .filter(|run| {
                !withdrawn(run) && !matches!(run["status"].as_str(), Some("rolled_back" | "queued"))
            })
            .filter_map(|run| run["ordinal"].as_u64())
            .collect();
        turns.sort_unstable();
        Self {
            own_worktree: projection.thread["worktreePath"].is_string(),
            turns,
            checkpoints: checkpoints(projection, &["ready", "missing", "error"]),
        }
    }

    pub fn before(&self, turn: u64) -> Option<&'a Value> {
        let earlier = self.turns.partition_point(|&number| number < turn);
        let previous = earlier.checked_sub(1).map_or(0, |last| self.turns[last]);
        self.checkpoints.get(&previous).copied()
    }

    pub fn revertible(&self, turn: u64) -> Revertible {
        match self.before(turn) {
            None => Revertible::No,
            Some(_) if !self.own_worktree => Revertible::SharedFolder,
            Some(checkpoint) if checkpoint["status"] == "ready" => Revertible::Files,
            Some(_) => Revertible::Chat,
        }
    }
}

pub(super) fn turn_status(run: &Value) -> TurnStatus {
    match run["status"].as_str() {
        Some("queued" | "preparing") => TurnStatus::Queued,
        Some("completed") => TurnStatus::Completed,
        Some("interrupted" | "failed" | "cancelled") => TurnStatus::Aborted,
        _ => TurnStatus::Running,
    }
}

pub(super) fn turn_files(projection: &Projection) -> Vec<(u64, Vec<TurnFile>)> {
    let mut turns: Vec<_> = checkpoints(projection, &["ready"])
        .into_iter()
        .map(|(turn, checkpoint)| {
            let files = checkpoint["files"].as_array().into_iter().flatten();
            let files = files.map(|file| TurnFile {
                path: file["path"].as_str().unwrap_or_default().to_owned(),
                kind: file["kind"].as_str().unwrap_or("modified").to_owned(),
                added: u32::of(&file["additions"]),
                removed: u32::of(&file["deletions"]),
            });
            (turn, files.collect())
        })
        .collect();
    turns.sort_by_key(|(turn, _)| *turn);
    turns
}

fn changed_lines(checkpoint: &Value) -> (u32, u32, u32) {
    let total = &checkpoint["filesTotal"];
    if total.is_object() {
        return (
            u32::of(&total["count"]),
            u32::of(&total["additions"]),
            u32::of(&total["deletions"]),
        );
    }
    let files = checkpoint["files"]
        .as_array()
        .map_or(&[][..], Vec::as_slice);
    let sum = |lines: &str| files.iter().map(|file| u32::of(&file[lines])).sum();
    (
        u32::try_from(files.len()).unwrap_or(u32::MAX),
        sum("additions"),
        sum("deletions"),
    )
}

pub(super) fn turns(projection: &Projection) -> Vec<Turn> {
    let prompts = projection.prompts();
    let ready = checkpoints(projection, &["ready"]);
    let repositories = repository_scopes(projection);
    let changed: HashSet<&str> = projection
        .checkpoints
        .iter()
        .filter(|c| {
            c["status"] == "ready"
                && c["files"].as_array().is_some_and(|files| !files.is_empty())
                && of_any(&repositories, &c["scopeId"])
        })
        .filter_map(|c| c["runId"].as_str())
        .collect();
    let kept = Kept::of(projection);
    let messages = super::queue::messages(projection);
    let mut turns: Vec<_> = projection
        .runs
        .iter()
        .filter(|run| run["status"] != "rolled_back" && !super::queue::unwritten(&messages, run))
        .map(|run| {
            let number = run["ordinal"].as_u64().unwrap_or_default();
            let checkpoint = ready.get(&number);
            let (files, added, removed) = checkpoint.map_or((0, 0, 0), |c| changed_lines(c));
            let queued = super::queue::queued_message(&messages, run);
            let place = queued
                .is_some()
                .then(|| (super::queue::position(run), number));
            let turn = Turn {
                number,
                status: turn_status(run),
                prompt: prompt_of(&prompts, run).to_owned(),
                started_ms: millis(&run["startedAt"]),
                ended_ms: millis(&run["completedAt"]),
                files,
                added,
                removed,
                checkpoint: checkpoint.is_some(),
                revertible: Some(kept.revertible(number)),
                repositories_changed: of_any(&changed, &run["id"]),
                retryable: super::setup::retryable(projection, run),
                queued,
            };
            (place, turn)
        })
        .collect();
    turns.sort_by_key(|(place, _)| *place);
    turns.into_iter().map(|(_, turn)| turn).collect()
}

pub(super) fn turn_of(projection: &Projection, record: &Value) -> TurnId {
    let run = if record["runId"].is_string() {
        record["runId"].clone()
    } else {
        projection
            .attempts
            .iter()
            .find(|a| a["id"] == record["runAttemptId"])
            .map_or(Value::Null, |a| a["runId"].clone())
    };
    TurnId(
        projection
            .run(&run)
            .and_then(|r| r["ordinal"].as_u64())
            .unwrap_or_default(),
    )
}

pub(super) fn text_of(item: &Value) -> Cow<'_, str> {
    if let Some(sign_in) = mcp_sign_in(item) {
        let why = if sign_in.requested {
            "to finish setting it up"
        } else {
            "for the agent to use it"
        };
        return Cow::Owned(format!("Sign in to {} {why}.", &*sign_in.server));
    }
    let text = ["text", "markdown", "output", "aggregatedOutput", "message"]
        .iter()
        .find_map(|key| item[*key].as_str())
        .or_else(|| item["failure"]["message"].as_str())
        .unwrap_or_default();
    Cow::Borrowed(if opening(item).is_some() {
        crate::agents::spoken(text).unwrap_or_default()
    } else {
        text
    })
}

pub(super) fn mcp_sign_in(item: &Value) -> Option<McpSignIn> {
    let sign_in = &item["mcpSignIn"];
    if !item["providerThreadId"].is_string() {
        return None;
    }
    Some(McpSignIn {
        server: sign_in["server"].as_str()?.into(),
        requested: sign_in["requested"] == true,
        at_ms: millis(&item["updatedAt"]),
    })
}

fn opening(item: &Value) -> Option<u64> {
    if item["type"] != "user_message" {
        return None;
    }
    crate::agents::opening_generation(item["messageId"].as_str()?)
}

fn assistant_detail(item: &Value) -> ItemDetail {
    item["messageId"]
        .as_str()
        .map_or(ItemDetail::None, |id| ItemDetail::Message {
            message_id: id.to_owned(),
        })
}

fn message_detail(item: &Value) -> ItemDetail {
    if let Some(task) = item["scheduledTaskId"].as_str() {
        ItemDetail::Routine {
            task: task.to_owned(),
        }
    } else if let Some(generation) = opening(item) {
        ItemDetail::Opening {
            handoff: generation > 0,
        }
    } else {
        match item["inputIntent"].as_str() {
            intent @ Some("steer" | "promoted_queued_to_steer") => ItemDetail::Steer {
                waiting: item["status"] == "pending",
                promoted: intent == Some("promoted_queued_to_steer"),
            },
            _ => ItemDetail::None,
        }
    }
}

pub(crate) fn status_of(item: &Value) -> ItemStatus {
    if stopped(item) {
        if item["toolNonExecutionKind"] == "declined" {
            ItemStatus::Declined
        } else {
            ItemStatus::Stopped
        }
    } else if failed(item) {
        ItemStatus::Failed
    } else {
        ItemStatus::Completed
    }
}

pub(super) fn ended(item: &Value) -> bool {
    matches!(
        item["status"].as_str(),
        Some("completed" | "failed" | "cancelled" | "interrupted")
    )
}

fn stopped(item: &Value) -> bool {
    matches!(item["status"].as_str(), Some("cancelled" | "interrupted"))
}

pub(crate) fn failed(item: &Value) -> bool {
    item["status"] == "failed"
        || item["exitCode"]
            .as_i64()
            .map_or(item["outputIndicatesFailure"] == true, |code| code != 0)
        || (item["output"]["isError"] == true && item["type"] == "dynamic_tool")
}

pub(super) fn file(file: &Value) -> Option<Attachment> {
    let field = |key: &str| file[key].as_str().unwrap_or_default().to_owned();
    Some(Attachment {
        kind: if file["type"] == "image" {
            AttachmentKind::Image
        } else {
            AttachmentKind::File
        },
        id: file["id"].as_str()?.to_owned(),
        name: field("name"),
        mime_type: field("mimeType"),
        size_bytes: file["fullSizeBytes"]
            .as_u64()
            .or_else(|| file["sizeBytes"].as_u64())
            .unwrap_or_default(),
    })
}

pub(super) fn attached(item: &Value) -> Attached {
    if !matches!(
        item["type"].as_str(),
        Some("user_message" | "assistant_message")
    ) {
        return Attached::default();
    }
    let side = |value: &Value| {
        value
            .as_u64()
            .and_then(|side| u32::try_from(side).ok())
            .filter(|&side| side > 0)
    };
    Attached {
        files: item["attachments"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(file)
            .collect(),
        sizes: item["mediaSizes"]
            .as_object()
            .into_iter()
            .flatten()
            .filter_map(|(source, size)| {
                Some(MediaSize {
                    source: source.clone(),
                    width: side(&size["width"])?,
                    height: side(&size["height"])?,
                })
            })
            .collect(),
        fresh_session: item["freshContext"] == true,
    }
}

pub(super) fn at(item: &Value) -> Option<u64> {
    let own = if ended(item) {
        "completedAt"
    } else {
        "startedAt"
    };
    millis(&item[own]).or_else(|| millis(&item["updatedAt"]))
}

pub(crate) fn duration(item: &Value) -> Option<u64> {
    millis(&item["completedAt"])?.checked_sub(millis(&item["startedAt"])?)
}

const T3_SERVERS: [&str; 5] = [
    "t3-code",
    "t3_code",
    "t3code",
    "t3-code-direct",
    "t3_code_direct",
];
const RENDER_MIN: f64 = 80.0;
const RENDER_MAX: f64 = 2000.0;

fn t3_tool(tool: &str, wanted: &str) -> bool {
    let tool = tool.trim();
    if tool == "execute" || tool == wanted {
        return true;
    }
    if let Some(rest) = tool.strip_prefix("mcp__")
        && let Some((server, name)) = rest.split_once("__")
    {
        return name == wanted && T3_SERVERS.contains(&server.to_lowercase().as_str());
    }
    [" · ", ".", ":", "/"].iter().any(|separator| {
        tool.split_once(separator).is_some_and(|(server, name)| {
            name.trim() == wanted && T3_SERVERS.contains(&server.trim().to_lowercase().as_str())
        })
    })
}

fn sent_message(item: &Value) -> Option<String> {
    if item["status"] != "completed"
        || !t3_tool(item["toolName"].as_str()?, "send_to_user")
        || item["output"]["isError"] == true
    {
        return None;
    }
    let text = item["output"]["sentMessage"].as_str()?;
    (!text.trim().is_empty() && text.encode_utf16().count() <= 4000).then(|| text.to_owned())
}

fn render_height(value: f64) -> u32 {
    value.round().clamp(RENDER_MIN, RENDER_MAX) as u32
}

fn html_render(item: &Value) -> Option<crate::event::HtmlRender> {
    if item["status"] != "completed" || !t3_tool(item["toolName"].as_str()?, "html_render") {
        return None;
    }
    let output = &item["output"];
    if output["isError"] == true {
        return None;
    }
    let reference = &output["htmlRender"];
    let attachment = reference["attachmentId"]
        .as_str()
        .filter(|id| !id.is_empty() && id.len() <= 256)?;
    let height = reference["height"].as_f64().filter(|h| h.is_finite())?;
    let title: String = reference["title"]
        .as_str()?
        .trim()
        .chars()
        .take(200)
        .collect();
    let heights = reference["heights"]
        .as_array()
        .filter(|entries| !entries.is_empty() && entries.len() <= 24)
        .and_then(|entries| {
            entries
                .iter()
                .map(|entry| {
                    let width = entry[0].as_u64().filter(|w| (1..=10_000).contains(w))?;
                    let height = entry[1].as_f64().filter(|h| h.is_finite())?;
                    Some((u32::try_from(width).ok()?, render_height(height)))
                })
                .collect::<Option<Vec<_>>>()
        })
        .map(|mut heights| {
            heights.sort_by_key(|(width, _)| *width);
            heights
        })
        .unwrap_or_default();
    Some(crate::event::HtmlRender {
        attachment_id: attachment.to_owned(),
        title: if title.is_empty() {
            "HTML".to_owned()
        } else {
            title
        },
        height: render_height(height),
        heights,
    })
}

pub(crate) fn describe(item: &Value) -> Option<(ItemKind, ItemDetail)> {
    let line = |key: &str| {
        item[key]
            .as_str()
            .map(|s| s.lines().next().unwrap_or_default().to_owned())
    };
    let tool = |name: String, target: Option<String>| ItemDetail::Tool {
        name,
        target: target.unwrap_or_default(),
        used: Some(Box::new(tool_use(item))),
    };
    Some(match item["type"].as_str()? {
        "user_message" => (ItemKind::UserMessage, message_detail(item)),
        "assistant_message" => (ItemKind::AssistantMessage, assistant_detail(item)),
        "reasoning" => (ItemKind::Reasoning, ItemDetail::None),
        _ if super::setup::is_setup(item) => return None,
        "command_execution" => (
            ItemKind::CommandExecution,
            tool(
                "bash".to_owned(),
                item["input"]
                    .as_str()
                    .and_then(|command| unwrapped(command).lines().next().map(str::to_owned))
                    .or_else(|| line("title")),
            ),
        ),
        "file_change" => (
            ItemKind::FileChange,
            tool("edit".to_owned(), line("fileName")),
        ),
        "error" => (ItemKind::Error, ItemDetail::None),
        "proposed_plan" => (ItemKind::ProposedPlan, ItemDetail::None),
        "system_notice" => (
            ItemKind::SystemNotice,
            ItemDetail::Notice {
                warning: item["level"] != "info",
                sign_in: mcp_sign_in(item),
            },
        ),
        "approval_request" => (
            ItemKind::ApprovalRequest,
            ItemDetail::Request {
                request: RequestId(item["requestId"].as_str().unwrap_or_default().to_owned()),
            },
        ),
        "todo_list" => (
            ItemKind::TaskList,
            ItemDetail::Tasks {
                steps: item["steps"]
                    .as_array()?
                    .iter()
                    .map(|step| TaskStep {
                        text: step["text"].as_str().unwrap_or_default().to_owned(),
                        status: match step["status"].as_str() {
                            Some("completed") => StepStatus::Completed,
                            Some("running") => StepStatus::Running,
                            _ => StepStatus::Pending,
                        },
                    })
                    .collect(),
            },
        ),
        kind @ ("dynamic_tool" | "file_search" | "web_search") => {
            let detail = (kind == "dynamic_tool")
                .then(|| {
                    sent_message(item)
                        .map(|text| ItemDetail::Sent { text })
                        .or_else(|| html_render(item).map(ItemDetail::HtmlRender))
                })
                .flatten()
                .unwrap_or_else(|| {
                    tool(
                        line("title").unwrap_or_else(|| kind.to_owned()),
                        line("input"),
                    )
                });
            (ItemKind::DynamicToolCall, detail)
        }
        _ => (
            ItemKind::Event,
            ItemDetail::Event(Box::new(chat_event(item)?)),
        ),
    })
}

pub(crate) fn usage_of(turn: &Value) -> Option<TokenUsage> {
    let u = &turn["turnTokenUsage"];
    if u["usageStatus"] != "complete" {
        return None;
    }
    let cache_read = u["cachedInputTokens"].as_u64().unwrap_or_default();
    let cache_write = u["cacheCreationTokens"].as_u64().unwrap_or_default();
    Some(TokenUsage {
        input: u["inputTokens"]
            .as_u64()?
            .saturating_sub(cache_read + cache_write),
        output: u["outputTokens"].as_u64()?,
        cache_read,
        cache_write,
        reasoning: u["reasoningTokens"].as_u64().unwrap_or_default(),
    })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_proposed_plan_is_an_item_whose_text_is_its_markdown() {
        let item = json!({"id": "p1", "type": "proposed_plan", "markdown": "1. Read\n2. Write"});
        assert_eq!(
            describe(&item),
            Some((ItemKind::ProposedPlan, ItemDetail::None))
        );
        assert_eq!(text_of(&item), "1. Read\n2. Write");
    }
}
