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
