use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};

use serde_json::Value;

use super::lineage::{agent_title, display_title, later_run, status_of, stoppable, work_active};
use crate::shown::ShownName;
use crate::t3::answer::optional;
use crate::t3::{Projection, millis};
use crate::util::{collapse, truncated};

const DETAIL_MAX: usize = 280;

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
pub enum SubagentState {
    Queued,
    Running,
    Waiting,
    Done,
    Failed,
    Stopped,
    Idle,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
pub enum SubagentAsk {
    Approval,
    Input,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct SubagentRow {
    pub key: String,
    pub depth: u32,
    pub thread: Option<String>,
    pub title: ShownName,
    pub state: SubagentState,
    pub ask: Option<SubagentAsk>,
    pub children: u64,
    pub workflow: bool,
    pub phase: Option<ShownName>,
    pub cached: bool,
    pub place: Option<ShownName>,
    pub place_environment: Option<String>,
    pub place_thread: Option<String>,
    pub model: Option<ShownName>,
    pub branch: Option<ShownName>,
    pub detail: Option<ShownName>,
    pub started_ms: Option<u64>,
    pub ended_ms: Option<u64>,
    pub updated_ms: Option<u64>,
    pub stop: Option<String>,
}

impl SubagentState {
    fn of(status: Option<&str>) -> Self {
        match status {
            Some("preparing" | "starting" | "running" | "in_progress") => Self::Running,
            Some("pending" | "queued") => Self::Queued,
            Some("waiting" | "blocked") => Self::Waiting,
            Some("completed") => Self::Done,
            Some("failed" | "error") => Self::Failed,
            Some("cancelled" | "interrupted" | "rolled_back") => Self::Stopped,
            _ => Self::Idle,
        }
    }

    pub fn active(self) -> bool {
        matches!(self, Self::Queued | Self::Running | Self::Waiting)
    }
}

struct Node {
    row: SubagentRow,
    active: bool,
    at: u64,
    children: Vec<Node>,
}

struct Tree<'a> {
    branch: &'a Value,
    shells: HashMap<&'a str, &'a Value>,
    launched: HashMap<&'a str, Vec<&'a str>>,
    nested: HashMap<&'a str, Vec<&'a Value>>,
    seen: HashSet<&'a str>,
}

pub(super) fn rows(projection: &Projection, shells: &[Value]) -> Vec<SubagentRow> {
    let current = projection.thread["id"].as_str().unwrap_or_default();
    let rolled: HashSet<&str> = projection
        .runs
        .iter()
        .filter(|run| run["status"] == "rolled_back")
        .filter_map(|run| run["id"].as_str())
        .collect();
    let (dropped, kept): (Vec<_>, Vec<_>) = projection.subagents.iter().partition(|record| {
        record["runId"]
            .as_str()
            .is_some_and(|run| rolled.contains(run))
    });
    let mut records: Vec<(String, &Value)> = Vec::new();
    for record in kept {
        let key = key_of(record);
        match records.iter_mut().find(|(known, _)| *known == key) {
            Some(slot) => slot.1 = record,
            None => records.push((key, record)),
        }
    }
    let mut tree = Tree {
        branch: &projection.thread["branch"],
        shells: shells
            .iter()
            .filter_map(|shell| Some((shell["id"].as_str()?, shell)))
            .collect(),
        launched: HashMap::new(),
        nested: HashMap::new(),
        seen: HashSet::from([current]),
    };
    let members: HashSet<&str> = records
        .iter()
        .flat_map(|(_, record)| agents(record))
        .filter_map(|agent| agent["childThreadId"].as_str())
        .collect();
    let recorded: HashSet<&str> = records
        .iter()
        .filter_map(|(_, record)| record["childThreadId"].as_str())
        .collect();
    for shell in shells {
        let lineage = &shell["lineage"];
        if lineage["relationshipToParent"] == "subagent"
            && lineage["sideChat"] != true
            && let (Some(id), Some(parent)) =
                (shell["id"].as_str(), lineage["parentThreadId"].as_str())
        {
            tree.launched.entry(parent).or_default().push(id);
        }
    }
    let launchers: HashSet<&str> = records
        .iter()
        .filter_map(|(_, record)| record["id"].as_str())
        .collect();
    let mut roots = Vec::new();
    for (_, record) in &records {
        if record["childThreadId"].as_str().is_some_and(|id| {
            members.contains(id)
                || !tree.shells.contains_key(id) && !work_active(record["status"].as_str())
        }) {
            continue;
        }
        match record["parentNodeId"].as_str() {
            Some(parent)
                if record["origin"] == "provider_native"
                    && launchers.contains(parent)
                    && record["id"] != parent =>
            {
                tree.nested.entry(parent).or_default().push(record);
            }
            _ => roots.push(*record),
        }
    }
    let mut nodes: Vec<Node> = roots
        .into_iter()
        .filter_map(|record| tree.recorded(record, 0))
        .collect();
    for (_, record) in &records {
        let left = record["parentNodeId"]
            .as_str()
            .and_then(|parent| tree.nested.remove(parent));
        for record in left.unwrap_or_default() {
            nodes.extend(tree.recorded(record, 0));
        }
    }
    let dropped: HashSet<&str> = dropped
        .iter()
        .filter_map(|record| record["childThreadId"].as_str())
        .collect();
    for id in tree.launched.get(current).cloned().unwrap_or_default() {
        if !recorded.contains(id) && !dropped.contains(id) && !members.contains(id) {
            nodes.extend(tree.launched(id, 0));
        }
    }
    sort(&mut nodes);
    let mut rows = Vec::new();
    flatten(nodes, &mut rows);
    rows
}

fn key_of(record: &Value) -> String {
    if let Some(thread) = record["childThreadId"].as_str() {
        return format!("thread:{thread}");
    }
    let remote = &record["remoteChild"];
    match (
        remote["environmentId"].as_str(),
        remote["threadId"].as_str(),
    ) {
        (Some(place), Some(thread)) => format!("remote:{place}:{thread}"),
        _ => format!("subagent:{}", record["id"].as_str().unwrap_or_default()),
    }
}

fn agents(record: &Value) -> &[Value] {
    record["workflow"]["agents"]
        .as_array()
        .map_or(&[], Vec::as_slice)
}

fn sort(nodes: &mut [Node]) {
    nodes.sort_by(|a, b| {
        (!a.active, Reverse(a.at), &a.row.key).cmp(&(!b.active, Reverse(b.at), &b.row.key))
    });
}

fn flatten(nodes: Vec<Node>, rows: &mut Vec<SubagentRow>) {
    for node in nodes {
        rows.push(node.row);
        flatten(node.children, rows);
    }
}

impl<'a> Tree<'a> {
    fn recorded(&mut self, record: &'a Value, depth: u32) -> Option<Node> {
        let thread = record["childThreadId"].as_str();
        if thread.is_some_and(|id| !self.seen.insert(id)) {
            return None;
        }
        let shell = thread.and_then(|id| self.shells.get(id).copied());
        let workflow = &record["workflow"];
        let own = record["status"].as_str();
        let later = (workflow.is_null() && !work_active(own))
            .then(|| later_run(record, shell))
            .flatten();
        let state = match &later {
            Some(later) => SubagentState::of(later.status),
            None if own == Some("idle") && record["parked"] == true => SubagentState::Waiting,
            None => SubagentState::of(own),
        };
        let active = match &later {
            Some(_) => state.active(),
            None => work_active(own),
        };
        let (started, ended) = match &later {
            Some(later) => (later.started, later.completed),
            None => (millis(&record["startedAt"]), millis(&record["completedAt"])),
        };
        let mut children = Vec::new();
        for nested in record["id"]
            .as_str()
            .and_then(|id| self.nested.remove(id))
            .unwrap_or_default()
        {
            children.extend(self.recorded(nested, depth + 1));
        }
        children.extend(self.below(thread, depth));
        sort(&mut children);
        let count = children.len();
        let mut members = self.members(record, state, ended, depth);
        members.append(&mut children);
        let name = workflow["name"]
            .as_str()
            .or_else(|| shell.and_then(|shell| shell["title"].as_str()))
            .filter(|title| !title.trim().is_empty())
            .map_or_else(|| agent_title(record), str::to_owned);
        let row = SubagentRow {
            key: key_of(record),
            depth,
            thread: thread.map(str::to_owned),
            title: named(&name),
            state,
            ask: shell.and_then(ask_of),
            children: count as u64,
            workflow: !workflow.is_null(),
            phase: None,
            cached: false,
            place: optional(&record["remoteChild"]["label"]),
            place_environment: optional(&record["remoteChild"]["environmentId"]),
            place_thread: optional(&record["remoteChild"]["threadId"]),
            model: model_of(record, shell),
            branch: self.branch_of(shell),
            detail: match &later {
                Some(_) => shell.and_then(spoken),
                None => detail(record, active).or_else(|| shell.and_then(spoken)),
            },
            started_ms: started,
            ended_ms: ended.filter(|_| !active),
            updated_ms: shell
                .and_then(|shell| millis(&shell["updatedAt"]))
                .or(ended)
                .or_else(|| millis(&record["updatedAt"])),
            stop: (if workflow.is_null() {
                stoppable(record, active)
            } else {
                active
            })
            .then(|| optional(&record["id"]))
            .flatten(),
        };
        Some(node(row, active, members))
    }

    fn launched(&mut self, id: &'a str, depth: u32) -> Option<Node> {
        if !self.seen.insert(id) {
            return None;
        }
        let shell = self.shells.get(id).copied()?;
        let state = SubagentState::of(status_of(shell));
        let active = state.active();
        let mut children = self.below(Some(id), depth);
        sort(&mut children);
        let started = if active {
            millis(&shell["activityRunStartedAt"])
        } else {
            millis(&shell["latestRunStartedAt"]).or_else(|| millis(&shell["createdAt"]))
        };
        let row = SubagentRow {
            key: format!("thread:{id}"),
            depth,
            thread: Some(id.to_owned()),
            title: named(shell["title"].as_str().unwrap_or_default()),
            state,
            ask: ask_of(shell),
            children: children.len() as u64,
            workflow: false,
            phase: None,
            cached: false,
            place: None,
            place_environment: None,
            place_thread: None,
            model: optional(&shell["modelSelection"]["model"]),
            branch: self.branch_of(Some(shell)),
            detail: spoken(shell),
            started_ms: started,
            ended_ms: (!active)
                .then(|| millis(&shell["latestRunCompletedAt"]))
                .flatten(),
            updated_ms: millis(&shell["updatedAt"]),
            stop: (active && shell["creationSource"] != "provider").then(|| id.to_owned()),
        };
        Some(node(row, active, children))
    }

    fn below(&mut self, thread: Option<&str>, depth: u32) -> Vec<Node> {
        let below = thread
            .and_then(|id| self.launched.get(id).cloned())
            .unwrap_or_default();
        below
            .into_iter()
            .filter_map(|id| self.launched(id, depth + 1))
            .collect()
    }

    fn members(
        &mut self,
        record: &'a Value,
        parent: SubagentState,
        ended: Option<u64>,
        depth: u32,
    ) -> Vec<Node> {
        let mut members: Vec<&Value> = agents(record).iter().collect();
        members.sort_by_key(|agent| {
            (
                agent["phaseIndex"].as_u64().unwrap_or(u64::MAX),
                agent["index"].as_u64(),
            )
        });
        members
            .into_iter()
            .map(|agent| {
                let own = match agent["state"].as_str() {
                    _ if agent["stopped"] == true => SubagentState::Stopped,
                    state => SubagentState::of(state),
                };
                let state = if own.active() && !parent.active() {
                    parent
                } else {
                    own
                };
                let active = state.active();
                let started = agent["startedAt"].as_u64();
                let finished = agent["completedAt"]
                    .as_u64()
                    .or_else(|| Some(started? + agent["durationMs"].as_u64()?))
                    .or(ended)
                    .filter(|_| !active);
                let thread = agent["childThreadId"].as_str();
                if let Some(id) = thread {
                    self.seen.insert(id);
                }
                let mut children = self.below(thread, depth + 1);
                sort(&mut children);
                let row = SubagentRow {
                    key: format!(
                        "{}:agent:{}",
                        record["id"].as_str().unwrap_or_default(),
                        agent["index"]
                    ),
                    depth: depth + 1,
                    thread: thread.map(str::to_owned),
                    title: agent["label"].as_str().unwrap_or_default().into(),
                    state,
                    ask: thread
                        .and_then(|id| self.shells.get(id).copied())
                        .and_then(ask_of),
                    children: children.len() as u64,
                    workflow: false,
                    phase: agent["phaseIndex"]
                        .as_u64()
                        .map(|index| phase_title(record, agent, index)),
                    cached: agent["cached"] == true,
                    place: None,
                    place_environment: None,
                    place_thread: None,
                    model: optional(&agent["model"]),
                    branch: None,
                    detail: brief(if active {
                        agent["prompt"].as_str()
                    } else {
                        agent["result"]
                            .as_str()
                            .or_else(|| agent["prompt"].as_str())
                    }),
                    started_ms: started,
                    ended_ms: finished,
                    updated_ms: finished.or(started),
                    stop: None,
                };
                node(row, active, children)
            })
            .collect()
    }

    fn branch_of(&self, shell: Option<&Value>) -> Option<ShownName> {
        let branch = &shell?["branch"];
        (branch != self.branch).then(|| optional(branch)).flatten()
    }
}

fn node(row: SubagentRow, active: bool, children: Vec<Node>) -> Node {
    Node {
        active: active || children.iter().any(|child| child.active),
        at: [row.started_ms, row.ended_ms, row.updated_ms]
            .into_iter()
            .flatten()
            .max()
            .unwrap_or_default(),
        row,
        children,
    }
}

fn phase_title(record: &Value, agent: &Value, index: u64) -> ShownName {
    record["workflow"]["phases"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|phase| phase["index"].as_u64() == Some(index))
        .and_then(|phase| phase["title"].as_str())
        .or_else(|| agent["phaseTitle"].as_str())
        .map_or_else(|| format!("Phase {}", index + 1).into(), ShownName::from)
}

fn named(title: &str) -> ShownName {
    let title = display_title(title.trim());
    if title.is_empty() {
        "Subagent".into()
    } else {
        title.into()
    }
}

fn model_of(record: &Value, shell: Option<&Value>) -> Option<ShownName> {
    let child = shell.map(|shell| &shell["modelSelection"]["model"]);
    optional(&record["model"])
        .or_else(|| child.and_then(optional))
        .or_else(|| optional(&record["modelSelection"]["model"]))
}

fn ask_of(shell: &Value) -> Option<SubagentAsk> {
    if shell["creationSource"] == "provider" {
        return None;
    }
    let request = &shell["pendingRuntimeRequest"];
    let live = shell["activityRunStatus"].is_string() || work_active(shell["status"].as_str());
    if !live && request["userOnly"] != true {
        return None;
    }
    match request["kind"].as_str() {
        None | Some("auth_refresh") => None,
        Some("user_input") => Some(SubagentAsk::Input),
        Some(_) => Some(SubagentAsk::Approval),
    }
}

fn detail(record: &Value, active: bool) -> Option<ShownName> {
    let (first, other) = if active {
        ("progress", "result")
    } else {
        ("result", "progress")
    };
    brief(record[first].as_str()).or_else(|| brief(record[other].as_str()))
}

fn spoken(shell: &Value) -> Option<ShownName> {
    let message = &shell["latestVisibleMessage"];
    (message["role"] == "assistant")
        .then(|| brief(message["text"].as_str()))
        .flatten()
}

fn brief(text: Option<&str>) -> Option<ShownName> {
    let text = text?.trim_start();
    if text.starts_with("Child task ended with status") {
        return None;
    }
    let plain: Vec<String> = text
        .lines()
        .map(|line| {
            let line = line.trim_start();
            let bullet = line
                .strip_prefix("- ")
                .or_else(|| line.strip_prefix("* "))
                .unwrap_or(line);
            let heading = bullet.trim_start_matches('#');
            let line = if heading.starts_with(' ') {
                heading
            } else {
                bullet
            };
            line.replace("**", "").replace('`', "")
        })
        .collect();
    let line = collapse(&plain.join(" "));
    (!line.is_empty()).then(|| truncated(&line, DETAIL_MAX, "…").into())
}
