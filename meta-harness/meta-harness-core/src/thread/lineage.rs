use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};

use serde_json::{Value, json};
use tokio::sync::watch;

use super::{SubagentRow, Thread};
use crate::git::optional;
use crate::shown::ShownName;
use crate::t3::{Projection, millis};

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineageRelation {
    ContextTransfer,
    Subagent,
    ParentAgent,
    Fork,
    ParentThread,
    SideChat,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineageGroup {
    Related,
    Active,
    Previous,
    SideChats,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct LineageRow {
    pub thread: String,
    pub relation: LineageRelation,
    pub group: LineageGroup,
    pub title: ShownName,
    pub status: Option<ShownName>,
    pub status_label: ShownName,
    pub failed: bool,
    pub started_ms: Option<u64>,
    pub ended_ms: Option<u64>,
    pub merge_target: bool,
    pub stop_subagent: Option<String>,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct Lineage {
    pub rows: Vec<LineageRow>,
    pub running: u64,
    pub side_chats_running: u64,
    pub can_disconnect: bool,
    pub merge_target_title: Option<ShownName>,
    pub merge_ready: bool,
    pub can_merge: bool,
    pub subagents: Vec<SubagentRow>,
}

#[derive(Debug)]
pub(crate) struct Derived {
    pub lineage: Lineage,
    pub unlisted: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Fork,
    Subagent,
    Transfer,
}

struct Edge<'a> {
    kind: Kind,
    parent: bool,
    status: Option<&'a str>,
}

fn fork_parent(thread: &Value) -> Option<&str> {
    (thread["lineage"]["relationshipToParent"] == "fork")
        .then(|| parent_of(thread))
        .flatten()
}

struct Family<'a> {
    nodes: HashMap<&'a str, &'a Value>,
    edges: HashMap<&'a str, Edge<'a>>,
    agents: HashMap<&'a str, &'a Value>,
    running: u64,
}

fn family<'a>(projection: &'a Projection, shells: &'a [Value]) -> Family<'a> {
    let thread = &projection.thread;
    let current = thread["id"].as_str().unwrap_or_default();
    let mut nodes = HashMap::new();
    let mut edges = HashMap::new();
    let mut agents = HashMap::new();
    let mut running = 0;
    let mut connect = |source, target, kind, status| {
        let (id, parent) = if source == current {
            (target, false)
        } else if target == current {
            (source, true)
        } else {
            return;
        };
        let status = match (kind, status) {
            (Kind::Subagent, Some("rolled_back")) => Some("interrupted"),
            _ => status,
        };
        let edge = edges.entry(id).or_insert(Edge {
            kind,
            parent,
            status,
        });
        if edge.kind == kind && edge.parent == parent {
            edge.status = status;
        }
    };
    for shell in shells {
        if let Some(id) = shell["id"].as_str()
            && let std::collections::hash_map::Entry::Vacant(slot) = nodes.entry(id)
        {
            slot.insert(shell);
            if let Some(parent) = parent_of(shell) {
                connect(parent, id, kind_of(shell), status_of(shell));
            }
        }
    }
    if !nodes.contains_key(current)
        && let Some(parent) = parent_of(thread)
    {
        connect(parent, current, kind_of(thread), None);
    }
    for agent in &projection.subagents {
        let child = &agent["childThreadId"];
        if let Some(id) = child.as_str() {
            agents.insert(id, agent);
            connect(
                current,
                id,
                Kind::Subagent,
                subagent_status(agent, nodes.get(id).copied()),
            );
        } else if child.is_null() && agent["status"] == "running" {
            running += 1;
        }
    }
    for transfer in &projection.context_transfers {
        if let (Some(source), Some(target)) = (
            transfer["sourceThreadId"].as_str(),
            transfer["targetThreadId"].as_str(),
        ) && source != target
        {
            connect(source, target, Kind::Transfer, transfer["status"].as_str());
        }
    }
    Family {
        nodes,
        edges,
        agents,
        running,
    }
}

pub(crate) fn derive(
    projection: &Projection,
    shells: &[Value],
    titles: &HashMap<String, String>,
) -> Derived {
    let Family {
        nodes,
        edges,
        agents,
        mut running,
    } = family(projection, shells);
    let mut side_chats_running = 0;
    let thread = &projection.thread;
    let merge_target = fork_parent(thread);
    let mut rows: Vec<_> = edges.into_iter().collect();
    rows.sort_by_cached_key(|&(id, ref edge)| {
        let parent = edge.parent && edge.kind != Kind::Transfer;
        let created = nodes.get(id).and_then(|shell| millis(&shell["createdAt"]));
        (
            !parent,
            !parent && merge_target != Some(id),
            Reverse(created),
            id,
        )
    });
    let mut unlisted = Vec::new();
    let mut shown = Vec::with_capacity(rows.len());
    for (id, edge) in rows {
        let shell = nodes.get(id).copied();
        let parent = edge.parent && edge.kind != Kind::Transfer;
        let record = agents.get(id).copied();
        let agent_record = record.filter(|_| edge.kind == Kind::Subagent && !parent);
        let agent_name = agent_record.map(agent_title);
        if shell.is_none() && agent_name.as_deref().is_none_or(str::is_empty) {
            unlisted.push(id.to_owned());
            if edge.kind != Kind::Subagent && !titles.contains_key(id) {
                continue;
            }
        }
        let title = titles
            .get(id)
            .map(String::as_str)
            .or_else(|| shell.and_then(|s| s["title"].as_str()))
            .or(agent_name.as_deref())
            .unwrap_or(id);
        let title = if edge.kind == Kind::Subagent {
            display_title(title)
        } else {
            title.to_owned()
        };
        let row_status = if parent {
            shell.and_then(status_of)
        } else {
            edge.status
        };
        let (relation, group) = match (edge.kind, parent) {
            (_, false) if shell.is_some_and(|s| s["lineage"]["sideChat"] == true) => {
                (LineageRelation::SideChat, LineageGroup::SideChats)
            }
            (Kind::Transfer, _) => (LineageRelation::ContextTransfer, LineageGroup::Related),
            (Kind::Subagent, true) => (LineageRelation::ParentAgent, LineageGroup::Related),
            (Kind::Subagent, false) => (
                LineageRelation::Subagent,
                if finished(edge.status) {
                    LineageGroup::Previous
                } else {
                    LineageGroup::Active
                },
            ),
            (Kind::Fork, true) => (LineageRelation::ParentThread, LineageGroup::Related),
            (Kind::Fork, false) => (LineageRelation::Fork, LineageGroup::Related),
        };
        if edge.status == Some("running") {
            running += u64::from(group == LineageGroup::Active);
            side_chats_running += u64::from(group == LineageGroup::SideChats);
        }
        let (started_ms, ended_ms, stop_subagent) = span(agent_record, shell);
        let row = LineageRow {
            thread: id.to_owned(),
            relation,
            group,
            title: title.into(),
            status: row_status.map(ShownName::from),
            status_label: status_label(row_status).into(),
            failed: matches!(row_status, Some("failed" | "error")),
            started_ms,
            ended_ms,
            merge_target: merge_target == Some(id),
            stop_subagent,
        };
        shown.push(row);
    }
    let merge_run = merge_run(projection);
    let lineage = Lineage {
        rows: shown,
        running,
        side_chats_running,
        can_disconnect: provider_session(projection)
            .is_some_and(|s| s["status"] != "stopped" && s["status"] != "error"),
        merge_target_title: merge_target.and_then(|target| {
            titles
                .get(target)
                .map(String::as_str)
                .or_else(|| nodes.get(target)?["title"].as_str())
                .map(ShownName::from)
        }),
        merge_ready: merge_run.is_some(),
        can_merge: merge_target.is_some() && merge_run.is_some(),
        subagents: super::subagents::rows(projection, shells),
    };
    Derived { lineage, unlisted }
}

fn kind_of(thread: &Value) -> Kind {
    if thread["lineage"]["relationshipToParent"] == "subagent" {
        Kind::Subagent
    } else {
        Kind::Fork
    }
}

fn root_of(thread: &Value) -> &Value {
    let root = &thread["lineage"]["rootThreadId"];
    if root.is_null() { &thread["id"] } else { root }
}

fn related<'a>(projection: &Projection, threads: impl Iterator<Item = &'a Value>) -> Vec<Value> {
    let root = root_of(&projection.thread);
    let transfers = projection.context_transfers.iter();
    let named: HashSet<&str> = transfers
        .flat_map(|transfer| [&transfer["sourceThreadId"], &transfer["targetThreadId"]])
        .chain(
            projection
                .subagents
                .iter()
                .map(|agent| &agent["childThreadId"]),
        )
        .filter_map(Value::as_str)
        .chain(parent_of(&projection.thread))
        .collect();
    let named = |thread: &Value| thread["id"].as_str().is_some_and(|id| named.contains(id));
    threads
        .filter(|thread| root_of(thread) == root || named(thread))
        .cloned()
        .collect()
}

fn parent_of(thread: &Value) -> Option<&str> {
    if thread["forkedFrom"]["type"] == "run" {
        thread["forkedFrom"]["threadId"].as_str()
    } else {
        thread["lineage"]["parentThreadId"].as_str()
    }
}

fn subagent_status<'a>(agent: &'a Value, child: Option<&'a Value>) -> Option<&'a str> {
    let own = agent["status"].as_str();
    match child {
        Some(child) if child["activityRunStatus"].is_string() => {
            child["activityRunStatus"].as_str()
        }
        Some(child) if !child["latestRunId"].is_null() && !work_active(own) => {
            child["status"].as_str()
        }
        _ => own,
    }
}

fn span(
    record: Option<&Value>,
    child: Option<&Value>,
) -> (Option<u64>, Option<u64>, Option<String>) {
    let Some(record) = record else {
        return (None, None, None);
    };
    let status = record["status"].as_str();
    let mut active = work_active(status);
    let mut started = millis(&record["startedAt"]);
    let mut completed = millis(&record["completedAt"]);
    if !active && let Some(later) = later_run(record, child) {
        active = work_active(later.status)
            || matches!(later.status, Some("preparing" | "starting" | "queued"));
        started = later.started;
        completed = later.completed;
    }
    if started.is_none() || (!active && completed.is_none()) {
        return (None, None, None);
    }
    let stop = stoppable(record, active)
        .then(|| optional(&record["id"]))
        .flatten();
    (started, completed.filter(|_| !active), stop)
}

pub(super) fn stoppable(record: &Value, active: bool) -> bool {
    let native = record["origin"] == "provider_native"
        && record["driver"] == "claudeAgent"
        && !record["runId"].is_null()
        && record["nativeTaskRef"]["strength"] == "strong"
        && !record["nativeTaskRef"]["nativeId"].is_null()
        && work_active(record["status"].as_str());
    let reachable = !record["childThreadId"].is_null() || !record["runId"].is_null();
    active && (record["origin"] == "app_owned" && reachable || native)
}

pub(super) struct Later<'a> {
    pub status: Option<&'a str>,
    pub started: Option<u64>,
    pub completed: Option<u64>,
}

pub(super) fn later_run<'a>(record: &Value, child: Option<&'a Value>) -> Option<Later<'a>> {
    let child = child?;
    let live = child["activityRunStatus"]
        .as_str()
        .or_else(|| (child["status"] == "queued").then_some("queued"));
    if live.is_some() {
        return Some(Later {
            status: live,
            started: millis(&child["activityRunStartedAt"]),
            completed: None,
        });
    }
    let reference = ["completedAt", "startedAt", "updatedAt"]
        .iter()
        .map(|&field| &record[field])
        .find(|value| !value.is_null())
        .and_then(millis);
    millis(&child["latestRunRequestedAt"])
        .zip(reference)
        .is_some_and(|(requested, before)| requested > before)
        .then(|| Later {
            status: child["status"].as_str(),
            started: millis(&child["latestRunStartedAt"]),
            completed: millis(&child["latestRunCompletedAt"]),
        })
}

pub(super) fn agent_title(record: &Value) -> String {
    match record["title"].as_str() {
        Some(title) => title.to_owned(),
        None => crate::util::truncated(record["prompt"].as_str().unwrap_or_default(), 80, "..."),
    }
}

pub(super) fn display_title(title: &str) -> String {
    let display = match title.get(..9) {
        Some(head) if head.eq_ignore_ascii_case("Subagent:") => title[9..].trim_start(),
        _ => title,
    };
    let Some(rest) = display.strip_prefix("/root/") else {
        return display.to_owned();
    };
    let rest = rest.strip_suffix('/').unwrap_or(rest);
    if rest.split('/').any(str::is_empty) {
        return display.to_owned();
    }
    let name = rest.rsplit('/').next().unwrap_or_default();
    let words: Vec<String> = name
        .split(|c: char| c == '_' || c.is_whitespace())
        .filter(|word| !word.is_empty())
        .map(|word| {
            let mut chars = word.chars();
            chars
                .next()
                .map(|first| first.to_uppercase().chain(chars).collect())
                .unwrap_or_default()
        })
        .collect();
    let name = words.join(" ");
    if name.is_empty() {
        display.to_owned()
    } else {
        name
    }
}

fn merge_run(projection: &Projection) -> Option<&Value> {
    let latest = projection
        .runs
        .iter()
        .rev()
        .filter(|run| matches!(run["status"].as_str(), Some("waiting" | "completed")))
        .max_by_key(|run| run["ordinal"].as_u64())?;
    let ordinal = latest["ordinal"].as_u64();
    let newer_active = projection.runs.iter().any(|run| {
        run["ordinal"].as_u64() > ordinal
            && matches!(
                run["status"].as_str(),
                Some("preparing" | "starting" | "running")
            )
    });
    (!newer_active).then_some(latest)
}

fn provider_session(projection: &Projection) -> Option<&Value> {
    let thread = &projection.thread;
    let active_run = projection.runs.iter().rev().find(|run| {
        matches!(
            run["status"].as_str(),
            Some("preparing" | "starting" | "running" | "waiting")
        )
    });
    let provider_thread_id = active_run
        .and_then(|run| run["providerThreadId"].as_str())
        .or_else(|| thread["activeProviderThreadId"].as_str());
    let active_provider_thread = provider_thread_id.and_then(|id| {
        projection
            .provider_threads
            .iter()
            .find(|t| t["id"].as_str() == Some(id))
    });
    let attached = active_provider_thread.or_else(|| {
        projection
            .provider_threads
            .iter()
            .find(|t| t["appThreadId"] == thread["id"] && !t["providerSessionId"].is_null())
    });
    match attached.and_then(|t| t["providerSessionId"].as_str()) {
        Some(id) => projection
            .provider_sessions
            .iter()
            .find(|session| session["id"].as_str() == Some(id)),
        None => projection
            .provider_sessions
            .iter()
            .rev()
            .find(|session| session["status"] != "stopped" && session["status"] != "error"),
    }
}

pub(super) fn status_label(status: Option<&str>) -> &'static str {
    match status {
        Some("preparing" | "starting") => "Starting",
        Some("running" | "in_progress") => "Running",
        Some("pending" | "queued") => "Queued",
        Some("waiting" | "blocked") => "Waiting",
        Some("completed") => "Done",
        Some("failed" | "error") => "Failed",
        Some("cancelled" | "interrupted") => "Stopped",
        Some("rolled_back") => "Reverted",
        Some("resolved_native") => "Resolved (native)",
        Some("resolved_portable") => "Resolved (portable)",
        Some("consumed") => "Consumed",
        Some("superseded") => "Superseded",
        Some("idle") => "Idle",
        _ => "Unknown",
    }
}

pub(super) fn work_active(status: Option<&str>) -> bool {
    matches!(status, Some("pending" | "running" | "waiting"))
}

fn finished(status: Option<&str>) -> bool {
    matches!(
        status,
        Some("completed" | "failed" | "error" | "cancelled" | "interrupted" | "idle")
    )
}

pub(super) fn status_of(thread: &Value) -> Option<&str> {
    thread["activityRunStatus"]
        .as_str()
        .or_else(|| thread["status"].as_str())
}

impl Thread {
    pub async fn lineage(&self) -> Result<Lineage, String> {
        let family = self
            .client
            .call(
                "orchestration.getThreadFamily",
                json!({"threadId": self.id}),
            )
            .await?;
        let shells = family["threads"].as_array().map_or(&[][..], Vec::as_slice);
        let first = derive(&self.state().projection, shells, &HashMap::new());
        if first.unlisted.is_empty() {
            return Ok(first.lineage);
        }
        let found = self
            .client
            .call(
                "orchestration.getThreadTitles",
                json!({"threadIds": first.unlisted}),
            )
            .await?;
        let titles = found
            .as_object()
            .into_iter()
            .flatten()
            .filter_map(|(id, title)| Some((id.clone(), optional(title)?)))
            .collect();
        Ok(derive(&self.state().projection, shells, &titles).lineage)
    }

    pub async fn lineage_changes(&self) -> Result<crate::Watch<()>, String> {
        self.client.open()?;
        let mut updates = self.state().lineage.subscribe();
        let state = std::sync::Arc::downgrade(&self.state);
        let client = self.client.clone();
        let (wake, latest) = watch::channel(());
        let task = tokio::spawn(async move {
            let mut known = None;
            let shells = client.follow_shell(|shell| {
                let Some(state) = state.upgrade() else {
                    return;
                };
                let threads = crate::host::each(&shell["snapshot"]["threads"]);
                let related = related(&crate::util::lock(&state).projection, threads);
                if known.as_ref() != Some(&related) {
                    known = Some(related);
                    wake.send_replace(());
                }
            });
            let own = async {
                while updates.changed().await.is_ok() {
                    wake.send_replace(());
                }
            };
            tokio::select! {
                () = shells => {}
                () = own => {}
            }
        });
        Ok(crate::Watch::of(latest, task))
    }

    pub async fn merge_back(&self) -> Result<(), String> {
        let (target, run) = {
            let state = self.state();
            let target = fork_parent(&state.projection.thread)
                .map(str::to_owned)
                .ok_or_else(|| "This thread has no fork source to merge into.".to_owned())?;
            let run = merge_run(&state.projection)
                .ok_or_else(|| "Complete a run in this fork before merging it back.".to_owned())?;
            (target, run["id"].clone())
        };
        self.client
            .dispatch(self.branch_command(
                "thread.merge_back",
                &target,
                json!({"type": "run", "runId": run}),
            ))
            .await
    }

    pub async fn disconnect(&self) -> Result<(), String> {
        let sessions: Vec<String> = self
            .state()
            .projection
            .provider_sessions
            .iter()
            .filter_map(|session| optional(&session["id"]))
            .collect();
        for session in sessions {
            self.client
                .dispatch(json!({
                    "type": "provider-session.detach",
                    "threadId": self.id,
                    "providerSessionId": session,
                    "reason": "client-requested",
                }))
                .await?;
        }
        Ok(())
    }

    pub async fn restart_session(&self) -> Result<(), String> {
        self.disconnect().await?;
        let instance = self.state().projection.thread["providerInstanceId"].clone();
        self.client
            .call(
                "server.refreshProviders",
                json!({"instanceId": instance, "cwd": self.folder(), "fresh": true}),
            )
            .await?;
        Ok(())
    }

    async fn stop_descendant(&self, child: &str) -> Result<(), String> {
        let shown = self
            .lineage()
            .await?
            .subagents
            .into_iter()
            .any(|row| row.stop.as_deref() == Some(child));
        if !shown {
            return Err("This subagent no longer exists.".to_owned());
        }
        self.client
            .dispatch(json!({"type": "thread.stop", "threadId": child}))
            .await
    }

    pub async fn stop_subagent(&self, subagent: &str) -> Result<(), String> {
        let record = self
            .state()
            .projection
            .subagents
            .iter()
            .find(|s| s["id"].as_str() == Some(subagent))
            .cloned();
        let Some(record) = record else {
            return self.stop_descendant(subagent).await;
        };
        if !record["workflow"].is_null() {
            return self
                .client
                .call(
                    "orchestration.stopWorkflow",
                    json!({"threadId": self.id, "subagentId": subagent}),
                )
                .await
                .map(|_| ());
        }
        let stop = |run: &Value| {
            json!({
                "type": "subagent.stop",
                "threadId": self.id,
                "runId": run,
                "subagentId": subagent,
            })
        };
        match (record["origin"].as_str(), record["childThreadId"].as_str()) {
            (Some("app_owned"), Some(child)) => {
                if !record["runId"].is_null()
                    && self.client.dispatch(stop(&record["runId"])).await.is_err()
                {
                    eprintln!("meta: Could not stop the subagent run in its parent thread.");
                }
                self.client
                    .dispatch(json!({"type": "thread.stop", "threadId": child}))
                    .await
            }
            _ if record["runId"].is_null() => {
                Err("This subagent can no longer be stopped.".to_owned())
            }
            _ => self.client.dispatch(stop(&record["runId"])).await,
        }
    }
}
