use super::{boxes, words};
use crate::{Asked, Available, Band, FIELDS, Floated, LayoutTree, Measured};
use serde_json::json;

#[test]
fn boxes_float_beside_each_other_and_what_clears_them_goes_below() {
    let float = |side: &str, width: f32, height: f32| json!({"s": {"float": side, "width": width, "height": height}, "c": []});
    let laid = boxes(
        json!([
            {"s": {"display": "flow-root"}, "c": [1, 2, 3, 4, 5]},
            float("left", 60.0, 30.0), float("left", 60.0, 10.0), float("right", 50.0, 20.0),
            float("left", 90.0, 5.0),
            {"s": {"clear": "right", "height": 7}, "c": []}
        ]),
        200.0,
    );
    assert_eq!(laid[1][1..3], [0.0, 0.0]);
    assert_eq!(laid[2][1..3], [60.0, 0.0]);
    assert_eq!(laid[3][1..3], [150.0, 0.0]);
    assert_eq!(laid[4][1..3], [60.0, 10.0], "below the second");
    assert_eq!(laid[5][1..], [0.0, 20.0, 200.0, 7.0]);
    assert_eq!(laid[0][4], 30.0, "a flow root holds its floats");
}

#[test]
fn text_hears_the_room_beside_the_floats_and_places_its_own() {
    let mut tree = LayoutTree::new(&json!([
        {"s": {}, "c": [1, 2, 4]},
        {"s": {"float": "left", "width": 60, "height": 30}, "c": []},
        {"s": {"padding-left": 10, "padding-top": 5}, "c": [3]},
        {"s": {}, "c": [], "m": true, "f": 1},
        {"s": {}, "c": [], "m": true}
    ]))
    .unwrap();
    let mut heard = Vec::new();
    let mut measure = |node: usize, asked: Asked| {
        let mut measured = words(node, asked.clone());
        if let Some(around) = asked.around {
            heard.push((node, around));
        }
        measured.height = 10.0;
        measured.floats = vec![
            Floated {
                y: 0.0,
                width: 40.0,
                height: 50.0,
                right: true
            };
            asked.floats
        ];
        measured
    };
    let room = [Available::Definite(200.0), Available::MaxContent];
    for _ in 0..2 {
        tree.mark_dirty(3);
        tree.compute(room, false, &mut measure).unwrap();
    }
    let mut out = vec![0.0; tree.len() * FIELDS];
    tree.write(&mut out);
    let band = |y, x, width| Band { y, x, width };
    let first = vec![band(0.0, 50.0, 140.0), band(25.0, 0.0, 190.0)];
    let second = vec![
        band(0.0, 60.0, 100.0),
        band(15.0, 0.0, 160.0),
        band(40.0, 0.0, 200.0),
    ];
    let wanted = [(3, first), (4, second)];
    assert_eq!(heard, [wanted.clone(), wanted].concat());
    assert_eq!(out[4 * FIELDS + 2], 15.0, "floats do not push text down");
    assert_eq!(out[2 * FIELDS + 4], 15.0, "nor make their block taller");
    assert_eq!(out[4], 55.0, "but the root holds them");
}

#[test]
fn text_alone_in_its_formatting_context_is_as_tall_as_its_floats() {
    let mut tree = LayoutTree::new(&json!([
        {"s": {"display": "flex", "align-items": "flex-start"}, "c": [1]},
        {"s": {}, "c": [], "m": true, "f": 1}
    ]))
    .unwrap();
    let mut measure = |_: usize, asked: Asked| Measured {
        width: 80.0,
        height: 10.0,
        reach: 0.0,
        deep: 0.0,
        floats: vec![
            Floated {
                height: 50.0,
                ..Floated::default()
            };
            asked.floats
        ],
        ..Measured::default()
    };
    let room = [Available::Definite(200.0), Available::MaxContent];
    tree.compute(room, false, &mut measure).unwrap();
    let mut out = vec![0.0; tree.len() * FIELDS];
    tree.write(&mut out);
    assert_eq!(out[FIELDS + 4], 50.0);
}
