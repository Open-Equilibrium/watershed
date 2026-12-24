use std::collections::HashMap;

use serde_json::{Value, json};

use crate::statistics::statistics;
use crate::t3::Projection;

fn projection(records: Value) -> Projection {
    Projection::from_snapshot(super::thread::projection(records))
}

fn run(id: &str, ordinal: u64, status: &str, completed: Value) -> Value {
    json!({"id": id, "ordinal": ordinal, "status": status, "userMessageId": format!("m-{id}"),
        "startedAt": "2026-11-15T10:00:00.000Z", "completedAt": completed})
}

fn turn(id: &str, attempt: &str, model: Value, usage: Value) -> Value {
    json!({"id": id, "runAttemptId": attempt, "model": model, "status": "completed",
        "turnTokenUsage": usage})
}

#[test]
fn statistics_count_tokens_tools_and_turns_as_t3_records_them() {
    let projection = projection(json!({
        "runs": [
            run("r1", 1, "completed", json!("2026-11-15T10:00:10.000Z")),
            run("r2", 2, "running", Value::Null),
            run("r3", 3, "rolled_back", json!("2026-11-15T10:02:00.000Z")),
        ],
        "attempts": [{"id": "a1", "runId": "r1"}, {"id": "a2", "runId": "r2"}, {"id": "a3", "runId": "r3"}],
        "messages": [{"id": "m-r1", "text": "build the thing\nin detail"}, {"id": "m-r2", "text": "second"}],
        "providerTurns": [
            turn("t1", "a1", json!("claude/opus"), json!({"usageStatus": "complete", "inputTokens": 100,
                "cachedInputTokens": 40, "cacheCreationTokens": 10, "outputTokens": 20, "reasoningTokens": 5})),
            turn("t2", "a1", json!("claude/opus"), json!({"usageStatus": "complete", "inputTokens": 50,
                "outputTokens": 5})),
            turn("t3", "a1", json!("claude/opus"), json!({"usageStatus": "partial", "inputTokens": 999,
                "outputTokens": 999})),
            turn("t4", "a1", json!("claude/opus"), json!({"usageStatus": "complete", "outputTokens": 9})),
            turn("t5", "gone", json!("claude/opus"), json!({"usageStatus": "complete", "inputTokens": 9,
                "outputTokens": 9})),
            turn("t6", "a3", json!("claude/opus"), json!({"usageStatus": "complete", "inputTokens": 1000,
                "outputTokens": 1000})),
            turn("t7", "a2", Value::Null, json!({"usageStatus": "complete", "inputTokens": 2, "outputTokens": 1})),
            turn("t8", "a2", json!("codex/gpt"), json!({"usageStatus": "complete", "inputTokens": 7,
                "outputTokens": 3})),
        ],
        "turnItems": [
            {"id": "u1", "runId": "r1", "type": "user_message", "text": "build the thing"},
            {"id": "c1", "runId": "r1", "type": "command_execution", "status": "completed", "exitCode": 0,
             "input": "ls", "startedAt": "2026-11-15T10:00:01.000Z", "completedAt": "2026-11-15T10:00:02.000Z"},
            {"id": "c2", "runId": "r1", "type": "command_execution", "status": "completed", "exitCode": 1,
             "input": "make", "startedAt": "2026-11-15T10:00:02.000Z", "completedAt": "2026-11-15T10:00:05.000Z"},
            {"id": "c3", "runId": "r1", "type": "command_execution", "status": "interrupted", "input": "sleep 9"},
            {"id": "c4", "runId": "r2", "type": "command_execution", "status": "running", "input": "npm test"},
            {"id": "f1", "runId": "r1", "type": "file_change", "status": "failed", "fileName": "a.rs"},
            {"id": "f2", "runId": "r1", "type": "file_change", "status": "completed", "fileName": "b.rs"},
            {"id": "d1", "runId": "r1", "type": "dynamic_tool", "title": "Read", "status": "completed"},
            {"id": "d2", "runId": "r3", "type": "dynamic_tool", "title": "Read", "status": "completed"},
        ],
    }));

    let stats = statistics(&projection, HashMap::new(), projection.turn_items.iter());
    let usage = |model: &str, responses, input, output, cache_read, cache_write, reasoning| {
        json!({
            "model":model, "responses":responses,"usage":{"input":input,"output":output,
            "cache_read":cache_read,"cache_write":cache_write,"reasoning":reasoning}
        })
    };
    let opus = usage("claude/opus", 2, 100, 25, 40, 10, 5);
    let codex = usage("codex/gpt", 1, 7, 3, 0, 0, 0);
    let unnamed = usage("", 1, 2, 1, 0, 0, 0);
    let start = 1_794_736_800_000u64;
    assert_eq!(
        json!(stats),
        json!({
            "models":[opus,codex,unnamed],
            "tools":[
                {"name":"bash","succeeded":1,"failed":1,"cancelled":1,"open":1,"duration_ms":4000},
                {"name":"edit","succeeded":1,"failed":1,"cancelled":0,"open":0,"duration_ms":null},
                {"name":"Read","succeeded":1,"failed":0,"cancelled":0,"open":0,"duration_ms":null}
            ],
            "turns":[
                {"entry":"1","prompt":"build the thing","started_ms":start,"ended_ms":start+10000,
                "models":[opus],"tool_ms":4000,"failed":2},
                {"entry":"2","prompt":"second","started_ms":start,"ended_ms":null,
                 "models":[codex,unnamed],"tool_ms":null,"failed":0}
            ],
            "started_ms":start,"ended_ms":start
        })
    );
}
