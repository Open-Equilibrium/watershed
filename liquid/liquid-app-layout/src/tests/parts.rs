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

#[test]
fn flex_items_give_way_in_whole_units() {
    let gives = |many: usize, width: f32| {
        let kid = json!({"flex-shrink": 1, "flex-basis": 20, "min-width": 0});
        sizes(json!({"display": "flex"}), vec![kid; many], width)
    };
    assert_eq!(gives(4, 642.0), [161.0, 160.0, 161.0, 160.0]);
    assert_eq!(gives(7, 640.0), [92.0, 91.0, 92.0, 91.0, 92.0, 91.0, 91.0]);
}

#[test]
fn space_around_flex_items_is_whole_units() {
    let at = |along: &str, many: usize, width: f32| {
        let style = json!({"display": "flex", "justify-content": along});
        let laid = units(style, vec![json!({"width": 1}); many], width);
        laid.iter().map(|[at, _]| *at).collect::<Vec<_>>()
    };
    assert_eq!(at("space-between", 4, 641.0), [0.0, 192.0, 385.0, 577.0]);
    assert_eq!(at("space-around", 3, 641.0), [74.0, 288.0, 501.0]);
    assert_eq!(at("space-evenly", 3, 642.0), [112.0, 289.0, 465.0]);
    assert_eq!(at("center", 3, 641.0), [224.0, 288.0, 352.0]);
}

#[test]
fn grid_tracks_carry_the_rest_of_a_unit_to_the_next() {
    let tracks = |tracks: Value, many: usize, width: f32| {
        let style = json!({"display": "grid", "grid-template-columns": tracks});
        sizes(style, vec![json!({}); many], width)
    };
    let repeat = |many: usize| json!([{"repeat": many, "tracks": [{"fr": 1}]}]);
    assert_eq!(
        tracks(repeat(7), 7, 6403.0),
        [914.0, 915.0, 915.0, 914.0, 915.0, 915.0, 915.0]
    );
    assert_eq!(tracks(repeat(3), 3, 22912.0), [7637.0, 7637.0, 7638.0]);
    assert_eq!(tracks(repeat(3), 3, 6400.0), [2133.0; 3]);
    let mixed = json!([{"fr": 1}, {"fr": 2}, {"fr": 1.5}]);
    assert_eq!(tracks(mixed, 3, 6400.0), [1422.0, 2844.0, 2133.0]);
    let autos = json!(["auto", "auto", "auto"]);
    assert_eq!(tracks(autos, 3, 6400.0), [2133.0, 2133.0, 2134.0]);
}

#[test]
fn columns_that_fold_away_leave_the_others_in_whole_units() {
    let style = json!({"display": "grid", "column-gap": 1,
        "grid-template-columns": [{"repeat": "auto-fit", "tracks": [{"minmax": [20, {"fr": 1}]}]}]});
    let laid = units(style, vec![json!({}); 3], 6400.0 + 128.0);
    assert_eq!(laid, [[0.0, 2133.0], [2197.0, 2133.0], [4394.0, 2133.0]]);
}

#[test]
fn table_columns_are_whole_units_and_the_last_takes_the_rest() {
    let laid = |direction: &str, width: f32| {
        let cell = |at: usize| json!({"s": {"cell": [at, 1, 1, "top"]}, "c": []});
        let mut nodes = vec![
            json!({"s": {"table": {"fixed": false, "gap": [0, 0], "columns": []}, "width": width / 64.0, "direction": direction}, "c": [1]}),
            json!({"s": {"section": true}, "c": [2]}),
            json!({"s": {"row": true}, "c": (3..10).collect::<Vec<_>>()}),
        ];
        nodes.extend((0..7).map(cell));
        let laid = boxes(Value::Array(nodes), 1000.0);
        laid[3..]
            .iter()
            .map(|slot| slot[3] * 64.0)
            .collect::<Vec<_>>()
    };
    let mut wide = vec![914.0; 7];
    wide[6] = 916.0;
    assert_eq!(laid("ltr", 6400.0), wide);
    wide.reverse();
    assert_eq!(laid("rtl", 6400.0), wide);
}
