use super::{boxes, place};
use crate::{LayoutTree, MAX_GRID_LINES};
use serde_json::{Value, json};
use std::time::{Duration, Instant};

fn ends(nodes: &Value) -> bool {
    let (start, mut tree) = (Instant::now(), LayoutTree::new(nodes).unwrap());
    let drawn = place(&mut tree, 400.0).is_some();
    let took = start.elapsed();
    assert!(took < Duration::from_secs(10), "took {took:?}");
    drawn
}

fn under(root: Value, kids: Vec<Value>) -> Value {
    let places: Vec<usize> = (1..=kids.len()).collect();
    let root = json!({"s": root, "c": places});
    json!([vec![root], kids].concat())
}

#[test]
fn text_beside_many_floats_of_different_heights_ends_at_the_limit() {
    let float =
        |at: usize| json!({"s": {"float": "left", "width": 0.01, "height": at + 1}, "c": []});
    let text = json!({"s": {}, "c": [], "m": true});
    let kids = |floats: usize| {
        let floats = (0..floats).map(float);
        floats
            .chain(std::iter::repeat_n(text.clone(), 400))
            .collect()
    };
    assert!(!ends(&under(json!({"display": "flow-root"}), kids(1_500))));
    assert!(ends(&under(json!({"display": "flow-root"}), kids(20))));
}

#[test]
fn an_auto_repeat_makes_no_more_tracks_than_a_written_list() {
    let tracks = json!([{"repeat": "auto-fill", "tracks": [{"minmax": [0.05, "auto"]}]}]);
    let across = json!({"display": "grid", "width": 400, "grid-template-columns": tracks});
    let item = json!({"s": {"grid-column-start": 1, "grid-column-end": -1}, "c": [], "m": true});
    ends(&under(across.clone(), vec![item; 1_500]));

    let end = json!({"s": {"grid-column-start": -2, "height": 5}, "c": []});
    let laid = boxes(under(across, vec![end]), 400.0);
    let step = 400.0 / MAX_GRID_LINES as f32;
    assert!((laid[1][1] - (400.0 - step)).abs() < 0.1, "{:?}", laid[1]);

    let fit = json!([{"repeat": "auto-fit", "tracks": [{"minmax": [0.05, {"fr": 1}]}]}]);
    let fit = json!({"display": "grid", "width": 400, "grid-template-columns": fit});
    let two = vec![json!({"s": {"height": 5}, "c": []}); 2];
    let laid = boxes(under(fit, two), 400.0);
    assert_eq!(
        (laid[1][3], laid[2][1]),
        (200.0, 200.0),
        "empty tracks fold"
    );
}

#[test]
fn items_that_span_many_tracks_are_counted_by_their_tracks() {
    let tracks = json!([{"repeat": MAX_GRID_LINES, "tracks": ["auto"]}]);
    let mut grid = json!({"display": "grid", "grid-template-columns": tracks});
    grid["grid-template-rows"] = tracks;
    let item = json!({"s": {"grid-column-start": 1, "grid-column-end": -1, "grid-row-start": 1, "grid-row-end": -1}, "c": [], "m": true});
    ends(&under(grid, vec![item; 1_900]));
}

#[test]
fn a_subgrid_keeps_the_tracks_that_its_boxes_leave_empty() {
    for (axis, flow) in [
        ("row", "grid-template-rows"),
        ("column", "grid-template-columns"),
    ] {
        let mut card = json!({"display": "grid"});
        card[flow] = json!("subgrid");
        card[format!("grid-{axis}-start")] = json!({"span": 3});
        let nodes = json!([
            {"s": {"display": "grid", "row-gap": 10, "column-gap": 10}, "c": [1]},
            {"s": card, "c": [2]},
            {"s": {"width": 30, "height": 20}, "c": []}
        ]);
        let laid = boxes(nodes, 400.0);
        assert_eq!(laid[2][3..], [30.0, 20.0], "{axis}");
        let long = if axis == "row" {
            laid[1][4]
        } else {
            laid[1][3]
        };
        assert!(long >= 40.0, "{axis}: {:?}", laid[1]);
    }
}
