use serde_json::{Value, json};

use crate::statistics::statistics;
use crate::t3::Projection;
use crate::{ModelUsage, ToolCalls, TurnStatistics, Usage};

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

fn usage(input: u64, output: u64) -> Usage {
    Usage {
        input,
        output,
        ..Usage::default()
    }
}

fn model_usage(model: &str, usage: Usage, responses: u32) -> ModelUsage {
    ModelUsage {
        model: model.to_owned(),
        usage,
        responses,
    }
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

    let statistics = statistics(&projection);
    let opus = model_usage(
        "claude/opus",
        Usage {
            input: 100,
            output: 25,
            cache_read: 40,
            cache_write: 10,
            reasoning: 5,
        },
        2,
    );
    let codex = model_usage("codex/gpt", usage(7, 3), 1);
    let unnamed = model_usage("", usage(2, 1), 1);
    assert_eq!(
        statistics.models,
        vec![opus.clone(), codex.clone(), unnamed.clone()]
    );
    let tool = |name: &str, succeeded, failed, cancelled, open, duration_ms| ToolCalls {
        name: name.to_owned(),
        succeeded,
        failed,
        cancelled,
        open,
        duration_ms,
    };
    assert_eq!(
        statistics.tools,
        vec![
            tool("bash", 1, 1, 1, 1, Some(4000)),
            tool("edit", 1, 1, 0, 0, None),
            tool("Read", 1, 0, 0, 0, None),
        ]
    );
    assert_eq!(
        statistics.turns,
        vec![
            TurnStatistics {
                entry: "1".to_owned(),
                prompt: "build the thing".to_owned(),
                started_ms: Some(1_794_736_800_000),
                ended_ms: Some(1_794_736_810_000),
                models: vec![opus],
                tool_ms: Some(4000),
                failed: 2,
            },
            TurnStatistics {
                entry: "2".to_owned(),
                prompt: "second".to_owned(),
                started_ms: Some(1_794_736_800_000),
                ended_ms: None,
                models: vec![codex, unnamed],
                tool_ms: None,
                failed: 0,
            },
        ]
    );
    assert_eq!(statistics.started_ms, Some(1_794_736_800_000));
    assert_eq!(statistics.ended_ms, Some(1_794_736_800_000));
}

#[test]
fn timestamps_preserve_offsets_calendar_validation_and_millisecond_precision() {
    use crate::rfc3339_millis as parse;
    for (text, ms) in [
        ("1969-12-31T23:59:59.9999Z", -1),
        ("1970-01-01T01:00:00.01+01:00", 10),
        ("1969-12-31T00:01:00-23:59", 0),
        ("2000-02-29T00:00:00.123456789123Z", 951782400123),
        ("9999-12-31T23:59:59.999Z", 253402300799999),
    ] {
        assert_eq!(parse(text), Some(ms), "{text}");
    }
    for text in [
        "1900-02-29T00:00:00Z",
        "2026-01-01T00:00:60Z",
        "2026-01-01T00:00:00+24:00",
        "2026-01-01T00:00:00.Z",
        "2026-01-01T00:00:00",
        "2026-01-01 00:00:00Z",
    ] {
        assert_eq!(parse(text), None, "{text}");
    }
}
