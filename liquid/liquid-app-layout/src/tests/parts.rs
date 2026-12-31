use super::boxes;
use serde_json::{Value, json};

fn units(style: Value, kids: Vec<Value>, width: f32) -> Vec<[f32; 2]> {
    let many = kids.len();
    let mut nodes = vec![json!({"s": style, "c": (1..=many).collect::<Vec<_>>()})];
    nodes[0]["s"]["width"] = json!(width / 64.0);
    nodes.extend(kids.into_iter().map(|style| json!({"s": style, "c": []})));
    let laid = boxes(Value::Array(nodes), 1000.0);
    laid[1..]
        .iter()
        .map(|slot| [slot[1] * 64.0, slot[3] * 64.0])
        .collect()
}

fn sizes(style: Value, kids: Vec<Value>, width: f32) -> Vec<f32> {
    units(style, kids, width)
        .iter()
        .map(|[_, size]| *size)
        .collect()
}

fn grows(shares: &[f32], width: f32) -> Vec<f32> {
    let kid = |share: &f32| json!({"flex-grow": share, "flex-basis": 0, "flex-shrink": 1});
    sizes(
        json!({"display": "flex"}),
        shares.iter().map(kid).collect(),
        width,
    )
}

#[test]
fn flex_items_share_room_in_whole_units_from_the_last_to_the_first() {
    let one = [1.0; 7];
    assert_eq!(
        grows(&one, 643.0),
        [91.0, 92.0, 92.0, 92.0, 92.0, 92.0, 92.0]
    );
    assert_eq!(
        grows(&one, 646.0),
        [92.0, 93.0, 92.0, 93.0, 92.0, 92.0, 92.0]
    );
    assert_eq!(grows(&[1.0, 2.0, 3.0], 641.0), [107.0, 213.0, 321.0]);
    assert_eq!(grows(&[3.0, 2.0, 1.0], 641.0), [320.0, 214.0, 107.0]);
}
