use std::collections::HashSet;

use serde_json::{Value, json};

use crate::t3::Projection;

fn turn_back(projection: &mut Projection, mut page: Value) {
    let older = projection.older(&mut page, 7);
    projection.prepend(older);
}

#[test]
fn a_malformed_inherited_row_is_dropped_and_the_others_stay() {
    let row = |item| json!({"visibility": "inherited", "item": item});
    let projection = Projection::from_snapshot(json!({"visibleTurnItems": [
        row(json!([1])), row(json!("text")), row(json!(null)), 7, row(json!({"id": "kept"})),
        {"visibility": "local", "item": {"id": "own"}},
    ]}));
    assert_eq!(
        projection.inherited,
        [json!({"id": "kept", "inherited": true})]
    );
}

#[test]
fn an_earlier_page_fills_what_a_live_update_of_a_subagent_left_out() {
    let mut projection = Projection::default();
    projection.apply(json!({"type": "subagent.updated", "payload": {
        "id": "s1", "prompt": "", "promptOmitted": true, "result": "Now", "progress": "2"}}));
    turn_back(
        &mut projection,
        json!({"subagents": [
            {"id": "s0", "prompt": "Before"},
            {"id": "s1", "prompt": "P", "result": "Then", "progress": "1"},
        ]}),
    );
    assert_eq!(
        projection.subagents,
        [
            json!({"id": "s0", "prompt": "Before", "readAt": 7}),
            json!({"id": "s1", "prompt": "P", "result": "Now", "progress": "2"}),
        ]
    );
}

#[test]
fn completed_records_keep_what_live_ones_leave_out() {
    let mut projection = Projection::from_snapshot(json!({
        "subagents": [{"id": "s1", "result": null, "resultOmitted": true, "progress": "2"}],
        "providerTurns": [{"id": "t1", "status": "completed", "tokenUsage": null}],
    }));
    projection.complete(json!({
        "subagents": [{"id": "s0"}, {"id": "s1", "result": "Done", "progress": "1"}],
        "providerTurns": [{"id": "t1", "status": "running", "tokenUsage": {"inputTokens": 7}}],
    }));
    assert_eq!(
        projection.subagents,
        [
            json!({"id": "s0"}),
            json!({"id": "s1", "result": "Done", "progress": "2"}),
        ]
    );
    assert_eq!(
        projection.provider_turns,
        [json!({"id": "t1", "status": "completed", "tokenUsage": {"inputTokens": 7}})]
    );
}

#[test]
fn a_body_stays_marked_as_left_out_until_a_page_brings_it() {
    let mut projection = Projection::default();
    let left_out = json!({"id": "s1", "result": null, "resultOmitted": true});
    projection.apply(json!({"type": "subagent.updated", "payload": left_out}));
    turn_back(
        &mut projection,
        json!({"subagents": [{"id": "s1", "result": null}]}),
    );
    assert_eq!(projection.subagents, [left_out]);
    turn_back(
        &mut projection,
        json!({"subagents": [{"id": "s1", "result": "Done"}]}),
    );
    assert_eq!(
        projection.subagents,
        [json!({"id": "s1", "result": "Done"})]
    );
}

#[test]
fn what_a_thread_weighs_counts_every_record_of_every_list_once() {
    let mut projection = Projection::default();
    let empty = projection.weight();
    let mut before = empty;
    for kind in [
        "run.created",
        "run-attempt.created",
        "provider-thread.updated",
        "provider-turn.updated",
        "runtime-request.updated",
        "message.updated",
        "turn-item.updated",
        "checkpoint.captured",
        "checkpoint-scope.created",
        "subagent.updated",
        "provider-session.attached",
        "context-transfer.created",
        "thread.updated",
    ] {
        let payload = json!({"id": "x", "text": "x".repeat(1_000)});
        let was = projection.weight_at(kind, &json!("x"));
        projection.apply(json!({"type": kind, "payload": payload}));
        let now = projection.weight();
        assert!(now > before + 900, "{kind}");
        assert_eq!(
            before + projection.weight_at(kind, &json!("x")) - was,
            now,
            "{kind}"
        );
        before = now;
    }
}

#[test]
fn the_newest_items_stay_with_the_records_they_name_and_what_must_stay() {
    let long = "x".repeat(1_000);
    let mut projection = Projection::from_snapshot(json!({
        "runs": [{"id": "r", "status": "queued", "userMessageId": "queued"}],
        "turnItems": [
            {"id": "open", "ordinal": 1},
            {"id": "old", "ordinal": 2, "messageId": "gone"},
            {"id": "one", "ordinal": 3, "subagentId": "same", "text": long},
            {"id": "two", "ordinal": 4, "subagentId": "same", "text": long},
        ],
        "messages": [{"id": "gone"}, {"id": "same"}, {"id": "queued"}],
        "subagents": [{"id": "same", "prompt": long}, {"id": "gone"}],
    }));
    let open = HashSet::from(["open".to_owned()]);
    let edge = projection.keep_newest(3, 3_500, &open);
    let ids = |list: &[Value]| -> Vec<String> {
        list.iter()
            .map(|it| it["id"].as_str().unwrap().to_owned())
            .collect()
    };
    assert_eq!(edge, Some(3));
    assert_eq!(ids(&projection.turn_items), ["open", "one", "two"]);
    assert_eq!(ids(&projection.messages), ["queued"]);
    assert_eq!(ids(&projection.subagents), ["same"]);
    projection.keep_newest(1, 3_500, &open);
    assert_eq!(ids(&projection.turn_items), ["open", "two"]);
}

#[test]
fn the_prompt_of_a_turn_taken_back_is_no_longer_held() {
    let run = |status| json!({"id": "r1", "status": status, "userMessageId": "m1"});
    let mut projection = Projection::from_snapshot(json!({"runs": [run("completed")]}));
    let before = projection.weight();
    let long = "x".repeat(1_000);
    projection.say([
        ("m1".to_owned(), long.clone()),
        ("other".to_owned(), long.clone()),
    ]);
    assert_eq!(projection.prompts()["m1"], long);
    let held = projection.weight() - before;
    assert!((1_000..1_100).contains(&held), "{held}");
    projection.apply(json!({"type": "run.updated", "payload": run("rolled_back")}));
    assert!(projection.weight() - before < 100);
    assert!(projection.prompts().contains_key("m1"));
}

#[test]
fn a_subagent_keeps_its_prompt_and_result_across_consecutive_omitted_updates() {
    let mut projection = Projection::default();
    let update = |payload| json!({"type": "subagent.updated", "payload": payload});
    projection.apply(update(json!({
        "id": "s1", "prompt": "P", "result": "R", "progress": "0",
    })));
    for progress in ["1", "2"] {
        projection.apply(update(json!({
            "id": "s1", "prompt": "", "promptOmitted": true, "result": null, "resultOmitted": true,
            "progress": progress,
        })));
        assert_eq!(
            projection.subagents,
            vec![json!({"id": "s1", "prompt": "P", "result": "R", "progress": progress})]
        );
    }
}

#[test]
fn text_streams_on_after_its_step_has_moved_in_the_list() {
    let step = |id: &str, ordinal: u64, text: &str| {
        json!({"id": id, "type": "assistant_message", "status": "running", "streaming": true,
            "ordinal": ordinal, "text": text})
    };
    let moves: [fn(&mut Projection); 3] = [
        |projection| {
            let rows = json!([{"visibility": "local", "item": {"id": "first", "ordinal": 1}}]);
            let older = projection.older(&mut json!({"items": rows}), 1);
            projection.prepend(older);
        },
        |projection| {
            projection.keep_newest(2, usize::MAX, &HashSet::new());
        },
        |projection| {
            let late = json!({"id": "late", "ordinal": 2});
            projection.apply(json!({"type": "turn-item.updated", "payload": late}));
            assert_eq!(projection.turn_items[0]["id"], "late");
        },
    ];
    for (at, moves) in moves.into_iter().enumerate() {
        let steps = [
            step("a", 3, "a"),
            step("b", 4, "bbb"),
            step("c", 5, "ccccc"),
        ];
        let mut projection = Projection::from_snapshot(json!({"turnItems": steps}));
        let stream = |projection: &mut Projection, id: &str, offset: usize| {
            let delta = json!({"kind": "text-delta", "target": "turn-item", "id": id,
                "offset": offset, "chunk": "x", "occurredAt": "2026-12-23T10:00:00.000Z"});
            assert!(projection.append(&delta).is_some(), "{id} after move {at}");
        };
        for (id, offset) in [("a", 1), ("b", 3), ("c", 5)] {
            stream(&mut projection, id, offset);
        }
        moves(&mut projection);
        for (id, offset) in [("b", 4), ("c", 6)] {
            stream(&mut projection, id, offset);
        }
        let mut texts = projection.turn_items.iter().map(|item| &item["text"]);
        assert!(texts.any(|text| text == "bbbxx"));
        assert!(texts.any(|text| text == "cccccxx"));
    }
}

#[test]
fn a_visit_changes_only_what_it_names_and_brings_no_permission_back() {
    let full = json!({"id":"a", "title":"A", "runtimeMode":"full-access", "branch":"main",
        "modelSelection":{"model":"m"}, "lastVisitedAt":null});
    let visit = || {
        json!({"type":"thread.visit-recorded",
            "payload":{"lastVisitedAt":"2026-01-01T00:00:00.000Z", "opens":1}})
    };
    let mut projection = Projection::default();
    let mut then = |event: Value| {
        projection.apply(event);
        projection.thread.clone()
    };
    then(json!({"type":"thread.created", "payload":full}));
    let mut expected = full.clone();
    expected["lastVisitedAt"] = json!("2026-01-01T00:00:00.000Z");
    expected["opens"] = json!(1);
    assert_eq!(then(visit()), expected);

    for mode in [json!("approval-required"), Value::Null] {
        let mut lowered = full.clone();
        lowered["runtimeMode"] = mode.clone();
        lowered["branch"] = Value::Null;
        then(json!({"type":"thread.runtime-mode-updated", "payload":lowered}));
        let visited = then(visit());
        assert_eq!(visited["runtimeMode"], mode);
        assert_eq!(visited["branch"], Value::Null);
        assert_eq!(visited["title"], "A");
    }
    then(json!({"type":"thread.created", "payload":full}));
    then(json!({"type":"thread.created", "payload":{"id":"b"}}));
    let visited = then(visit());
    assert_eq!(visited["id"], "b");
    assert!(visited.get("runtimeMode").is_none());

    then(json!({"type":"thread.created", "payload":full}));
    then(json!({"type":"thread.not-known", "payload":{"title":"B"}}));
    assert!(then(visit()).get("runtimeMode").is_none());
}
