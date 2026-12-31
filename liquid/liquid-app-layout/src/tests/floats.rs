use super::words;
use crate::{Asked, Available, Band, FIELDS, Floated, LayoutTree};
use serde_json::json;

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
