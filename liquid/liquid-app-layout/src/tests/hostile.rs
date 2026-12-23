use super::{boxes, place};
use crate::{LayoutTree, MAX_GRID_LINES};
use serde_json::{Value, json};
use std::time::{Duration, Instant};

fn ends(nodes: &Value) -> bool {
    let (start, mut tree) = (Instant::now(), LayoutTree::new(nodes).unwrap());
    let drawn = place(&mut tree, 400.0).is_some();
    let took = start.elapsed();
    assert!(took < Duration::from_secs(40), "took {took:?}");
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

#[test]
fn several_repeats_share_one_limit_of_tracks() {
    let half = json!({"repeat": 400, "tracks": [10]});
    let across = json!({"display": "grid", "width": 400, "grid-template-columns": [half, half]});
    let end = json!({"s": {"grid-column-start": -2, "height": 5}, "c": []});
    let laid = boxes(under(across, vec![end]), 400.0);
    assert_eq!(laid[1][1], 10.0 * (MAX_GRID_LINES - 1) as f32);
}

#[test]
fn a_grid_of_distinct_areas_is_read_in_time() {
    let name = |row: usize, column: usize| json!(format!("a{row}-{column}"));
    let row = |row: usize| (0..MAX_GRID_LINES).map(|at| name(row, at)).collect();
    let rows: Vec<Value> = (0..MAX_GRID_LINES).map(row).collect();
    let grid = json!({"display": "grid", "grid-template-areas": rows});
    let start = Instant::now();
    let nodes = json!([{"s": grid, "c": []}]);
    assert!(LayoutTree::new(&nodes).is_some());
    assert!(
        start.elapsed() < Duration::from_secs(40),
        "{:?}",
        start.elapsed()
    );
}

#[test]
fn table_gaps_and_shares_at_the_edge_of_a_float_stay_finite() {
    let cell = |at: usize| json!({"s": {"cell": [at, 1, 1, "top"], "width": 10}, "c": []});
    let table = |table: Value| {
        json!([
            {"s": {"display": "flow-root", "width": "max-content"}, "c": [1]},
            {"s": {"table": table}, "c": [2]},
            {"s": {"section": true}, "c": [3]},
            {"s": {"row": true}, "c": [4, 5, 6]},
            cell(0), cell(1), cell(2)
        ])
    };
    let gaps = json!({"fixed": false, "gap": [2e38, 2e38], "columns": []});
    let laid = boxes(table(gaps), 400.0);
    assert!(laid.iter().flatten().all(|px| px.is_finite()), "{laid:?}");
    let shares = json!([[null, 0.7], [null, 0.299_999_97], [50, null]]);
    let near = json!({"fixed": false, "gap": [0, 0], "columns": shares});
    let laid = boxes(table(near), 400.0);
    assert!(laid[1][3] <= 1e6, "{:?}", laid[1]);
}

#[test]
fn a_table_of_many_sections_ends() {
    let many = 600;
    let mut nodes = vec![
        json!({"s": {"table": {"fixed": false, "gap": [0, 0], "columns": []}}, "c": (0..many).map(|at| 1 + 3 * at).collect::<Vec<_>>()}),
    ];
    for at in 0..many {
        nodes.extend([
            json!({"s": {"section": true}, "c": [3 * at + 2]}),
            json!({"s": {"row": true}, "c": [3 * at + 3]}),
            json!({"s": {"cell": [0, 1, 1, "top"], "height": 5}, "c": []}),
        ]);
    }
    let laid = boxes(Value::Array(nodes), 400.0);
    assert_eq!(laid[1 + 3 * (many - 1)][2], 5.0 * (many - 1) as f32);
}

#[test]
fn boxes_as_deep_as_a_view_take_work_that_grows_with_their_number() {
    let half = json!([0, 50]);
    let ratio = |display: &str, way: &str| json!({"display": display, "flex-direction": way, "aspect-ratio": 2, "height": half});
    for style in [
        json!({"display": "flex", "flex-wrap": "wrap"}),
        ratio("flex", "column"),
        ratio("flex", "row"),
        ratio("block", "row"),
        ratio("grid", "row"),
    ] {
        let leaf = json!({"s": {"height": 5}, "c": []});
        let pairs = (0..54).map(|at| {
            let node = json!({"s": style, "c": [2 * at + 1, 2 * at + 2]});
            [node, leaf.clone()]
        });
        let nodes: Vec<Value> = pairs.flatten().chain([leaf.clone()]).collect();
        let main = std::thread::Builder::new().stack_size(8 << 20);
        let drawn = main.spawn(move || ends(&json!(nodes)));
        assert!(drawn.unwrap().join().unwrap(), "{style}");
    }
}
