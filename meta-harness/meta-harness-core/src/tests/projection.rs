use std::collections::HashSet;

use serde_json::{Value, json};

use crate::t3::Projection;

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

#[test]
fn live_records_and_read_pages_keep_what_the_other_left_out() {
    let update = json!({"type": "subagent.updated", "payload": {
        "id": "s1", "prompt": "", "promptOmitted": true, "result": null, "resultOmitted": true}});
    let mut projection = Projection::default();
    projection.apply(update.clone());
    let mut page = json!({"subagents": [{"id": "s1", "prompt": "P", "result": null}]});
    let older = projection.older(&mut page, 1);
    projection.prepend(older);
    assert_eq!(
        projection.subagents,
        [json!({"id": "s1", "prompt": "P", "result": null, "resultOmitted": true})]
    );
    projection.complete(json!({"subagents": [{"id": "s1", "result": "R"}]}));
    let whole = [json!({"id": "s1", "prompt": "P", "result": "R"})];
    assert_eq!(projection.subagents, whole);
    projection.apply(update);
    assert_eq!(projection.subagents, whole);
}

#[test]
fn a_malformed_inherited_row_and_a_prompt_taken_back_are_dropped() {
    let row = |item| json!({"visibility": "inherited", "item": item});
    let run = |status| json!({"id": "r1", "status": status, "userMessageId": "m1"});
    let mut projection = Projection::from_snapshot(json!({
        "runs": [run("completed")],
        "visibleTurnItems": [row(json!("text")), row(json!({"id": "kept"}))],
    }));
    assert_eq!(
        projection.inherited,
        [json!({"id": "kept", "inherited": true})]
    );
    projection.say([("m1".to_owned(), "Do it.".to_owned())]);
    projection.apply(json!({"type": "run.updated", "payload": run("rolled_back")}));
    assert_eq!(projection.prompts()["m1"], "");
}
