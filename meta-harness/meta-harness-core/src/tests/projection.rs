use serde_json::json;

use crate::t3::Projection;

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
    projection.prepend(&mut json!({"subagents": [
        {"id": "s0", "prompt": "Before"},
        {"id": "s1", "prompt": "P", "result": "Then", "progress": "1"},
    ]}));
    assert_eq!(
        projection.subagents,
        [
            json!({"id": "s0", "prompt": "Before"}),
            json!({"id": "s1", "prompt": "P", "result": "Now", "progress": "2"}),
        ]
    );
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
