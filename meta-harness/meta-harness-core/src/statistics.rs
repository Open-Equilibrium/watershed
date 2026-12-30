use std::collections::HashMap;

use serde_json::Value;

use crate::t3::{Projection, millis, prompt_of};
use crate::thread::{describe, duration, failed, usage_of};
use crate::{ContextWindow, ItemDetail, TokenUsage};

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Default, PartialEq, Eq)]
pub struct ModelUsage {
    pub model: String,
    pub usage: TokenUsage,
    pub responses: u32,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Default, PartialEq, Eq)]
pub struct ToolCalls {
    pub name: String,
    pub succeeded: u32,
    pub failed: u32,
    pub cancelled: u32,
    pub open: u32,
    pub duration_ms: Option<u64>,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Default, PartialEq, Eq)]
pub struct TurnStatistics {
    pub entry: String,
    pub prompt: String,
    pub started_ms: Option<u64>,
    pub ended_ms: Option<u64>,
    pub models: Vec<ModelUsage>,
    pub tool_ms: Option<u64>,
    pub failed: u32,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Default, PartialEq, Eq)]
pub struct Statistics {
    pub models: Vec<ModelUsage>,
    pub tools: Vec<ToolCalls>,
    pub turns: Vec<TurnStatistics>,
    pub started_ms: Option<u64>,
    pub ended_ms: Option<u64>,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct Work {
    tools: Vec<ToolCalls>,
    response_ms: HashMap<String, u64>,
}

impl Work {
    pub fn add(&mut self, item: &Value) {
        let Some((_, ItemDetail::Tool { name, .. })) = describe(item) else {
            return;
        };
        let calls = named(&mut self.tools, name);
        match item["status"].as_str() {
            Some("completed" | "failed") if failed(item) => calls.failed += 1,
            Some("completed") => calls.succeeded += 1,
            Some("cancelled" | "interrupted") => calls.cancelled += 1,
            _ => calls.open += 1,
        }
        if let Some(ms) = duration(item) {
            calls.duration_ms = Some(calls.duration_ms.unwrap_or_default() + ms);
            let response = match item["providerTurnId"].as_str() {
                Some(turn) => turn.to_owned(),
                None => item["id"].to_string(),
            };
            let longest = self.response_ms.entry(response).or_default();
            *longest = (*longest).max(ms);
        }
    }

    fn ended(&mut self) {
        for calls in &mut self.tools {
            calls.cancelled += std::mem::take(&mut calls.open);
        }
    }
}

fn named(tools: &mut Vec<ToolCalls>, name: String) -> &mut ToolCalls {
    let index = tools.iter().position(|calls| calls.name == name);
    let index = index.unwrap_or_else(|| {
        tools.push(ToolCalls {
            name,
            ..ToolCalls::default()
        });
        tools.len() - 1
    });
    &mut tools[index]
}

pub(crate) fn statistics<'a>(
    projection: &Projection,
    mut work: HashMap<String, Work>,
    items: impl Iterator<Item = &'a Value>,
) -> Statistics {
    for item in items {
        if let Some(run) = item["runId"].as_str() {
            work.entry(run.to_owned()).or_default().add(item);
        }
    }
    let mut models = Vec::new();
    let mut tools: Vec<ToolCalls> = Vec::new();
    let mut turns = Vec::new();
    let visible = projection
        .runs
        .iter()
        .filter(|r| r["status"] != "rolled_back");
    let started = visible
        .clone()
        .rfind(|r| r["status"] != "queued" && !r["startedAt"].is_null());
    let attempt_runs: HashMap<&str, &str> = projection
        .attempts
        .iter()
        .filter_map(|a| Some((a["id"].as_str()?, a["runId"].as_str()?)))
        .collect();
    let mut provider_turns: HashMap<&str, Vec<&Value>> = HashMap::new();
    for turn in &projection.provider_turns {
        if let Some(run) = turn["runAttemptId"]
            .as_str()
            .and_then(|attempt| attempt_runs.get(attempt))
        {
            provider_turns.entry(run).or_default().push(turn);
        }
    }
    let prompts = projection.prompts();
    for run in visible {
        let run_id = run["id"].as_str().unwrap_or_default();
        let running = started.is_some_and(|last| std::ptr::eq(last, run))
            && !matches!(
                run["status"].as_str(),
                Some("completed" | "interrupted" | "failed" | "cancelled")
            );
        let mut turn_models = Vec::new();
        for turn in provider_turns.get(run_id).into_iter().flatten() {
            if let Some(usage) = usage_of(turn) {
                let model = turn["model"].as_str().unwrap_or_default();
                add(&mut turn_models, model, usage);
                add(&mut models, model, usage);
            }
        }
        let mut done = work.remove(run_id).unwrap_or_default();
        if !running {
            done.ended();
        }
        for calls in &done.tools {
            let total = named(&mut tools, calls.name.clone());
            total.succeeded += calls.succeeded;
            total.failed += calls.failed;
            total.cancelled += calls.cancelled;
            total.open += calls.open;
            if let Some(ms) = calls.duration_ms {
                total.duration_ms = Some(total.duration_ms.unwrap_or_default() + ms);
            }
        }
        turns.push(TurnStatistics {
            entry: run["ordinal"].to_string(),
            prompt: prompt_of(&prompts, run)
                .lines()
                .next()
                .unwrap_or_default()
                .to_owned(),
            started_ms: millis(&run["startedAt"]),
            ended_ms: millis(&run["completedAt"]),
            models: turn_models,
            tool_ms: (!done.response_ms.is_empty() || done.tools.is_empty())
                .then(|| done.response_ms.values().sum()),
            failed: done.tools.iter().map(|calls| calls.failed).sum(),
        });
    }
    sort_models(&mut models);
    for turn in &mut turns {
        sort_models(&mut turn.models);
    }
    tools.sort_by_key(|t| std::cmp::Reverse(t.succeeded + t.failed + t.cancelled + t.open));
    Statistics {
        started_ms: turns.first().and_then(|t| t.started_ms),
        ended_ms: turns.iter().rev().find_map(|t| t.ended_ms.or(t.started_ms)),
        models,
        tools,
        turns,
    }
}

fn sort_models(models: &mut [ModelUsage]) {
    let total =
        |m: &ModelUsage| m.usage.input + m.usage.output + m.usage.cache_read + m.usage.cache_write;
    models.sort_by_key(|m| std::cmp::Reverse(total(m)));
}

pub(crate) fn context(projection: &Projection) -> Option<ContextWindow> {
    let turns = projection
        .provider_turns
        .iter()
        .map(|turn| &turn["tokenUsage"]);
    let threads = projection
        .provider_threads
        .iter()
        .map(|thread| &thread["contextUsage"]);
    reported(turns).or_else(|| reported(threads))
}

fn reported<'a>(usages: impl DoubleEndedIterator<Item = &'a Value>) -> Option<ContextWindow> {
    let usage = usages.rev().find(|usage| usage["maxTokens"].is_u64())?;
    Some(ContextWindow {
        tokens: usage["usedTokens"].as_u64(),
        window: usage["maxTokens"].as_u64()?,
        compacts_at: usage["autoCompactThreshold"].as_u64(),
    })
}

fn add(models: &mut Vec<ModelUsage>, model: &str, usage: TokenUsage) {
    let entry = match models.iter().position(|m| m.model == model) {
        Some(index) => &mut models[index],
        None => {
            models.push(ModelUsage {
                model: model.to_owned(),
                ..ModelUsage::default()
            });
            models.last_mut().expect("just pushed")
        }
    };
    entry.usage.input += usage.input;
    entry.usage.output += usage.output;
    entry.usage.cache_read += usage.cache_read;
    entry.usage.cache_write += usage.cache_write;
    entry.usage.reasoning += usage.reasoning;
    entry.responses += 1;
}
