use crate::{Available, FIELDS, LayoutTree, Measured};
use serde_json::{Value, json};

fn boxes(nodes: Value, width: f32) -> Vec<[f32; 5]> {
    let mut tree = LayoutTree::new(&nodes).expect("a tree");
    let mut measure = |_: usize, known: [Option<f32>; 2], space: [Available; 2]| {
        let room = match (known[0], space[0]) {
            (Some(width), _) | (None, Available::Definite(width)) => width,
            (None, Available::MinContent) => 40.0,
            (None, Available::MaxContent) => 100.0,
        };
        let width = room.min(100.0);
        let height = 10.0 * (100.0 / width.max(1.0)).ceil();
        Measured {
            width,
            height,
            baseline: Some(8.0),
        }
    };
    tree.compute(
        0,
        [Available::Definite(width), Available::MaxContent],
        &mut measure,
    );
    let mut out = vec![0.0; tree.len() * FIELDS];
    tree.write(&mut out);
    out.chunks(FIELDS)
        .map(|slot| std::array::from_fn(|index| slot[index]))
        .collect()
}

#[test]
fn grid_tracks_calc_and_text_measured_by_the_caller_place_every_box() {
    let laid = boxes(
        json!([
            {"s": {"display": "grid", "width": [0, 100], "column-gap": 10,
                   "grid-template-columns": [{"minmax": [80, {"fr": 1}]}, {"fr": 1}]}, "c": [1, 2]},
            {"s": {"padding-left": 5, "width": [-20, 100]}, "c": [], "m": true},
            {"s": {}, "c": [3]},
            {"s": {}, "c": [], "m": true}
        ]),
        210.0,
    );
    assert_eq!(laid[1], [0.0, 0.0, 0.0, 85.0, 20.0]);
    assert_eq!(laid[2], [0.0, 110.0, 0.0, 100.0, 20.0]);
    assert_eq!(laid[3], [2.0, 0.0, 0.0, 100.0, 10.0]);
}

#[test]
fn an_absolute_box_belongs_to_its_nearest_positioned_ancestor() {
    let laid = boxes(
        json!([
            {"s": {"position": "relative", "height": 100}, "c": [1]},
            {"s": {"padding-top": 30}, "c": [2]},
            {"s": {"position": "absolute", "right": 0, "bottom": 0, "width": 20, "height": 10}, "c": []}
        ]),
        200.0,
    );
    assert_eq!(laid[2], [0.0, 180.0, 90.0, 20.0, 10.0]);
}

#[test]
fn a_broken_tree_is_refused() {
    assert!(LayoutTree::new(&json!([{"s": {}, "c": [0]}])).is_none());
    assert!(LayoutTree::new(&json!([{"s": {}, "c": [7]}])).is_none());
}
