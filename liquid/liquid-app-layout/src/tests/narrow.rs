use super::words;
use crate::{Asked, Available, FIELDS, LayoutTree, Measured};
use serde_json::{Value, json};

type Heard = Vec<(usize, bool, [Option<f32>; 2], Available)>;

fn laid(nodes: &Value, open: bool) -> (Vec<Vec<f32>>, Heard) {
    let mut tree = LayoutTree::new(nodes).unwrap();
    let mut passes = Vec::new();
    let mut heard = Vec::new();
    for (turn, width) in [300.0, 300.0, 120.0].into_iter().enumerate() {
        if turn == 1 {
            tree.mark_dirty(tree.len() - 1);
        }
        let mut measure = |node: usize, asked: Asked| {
            heard.push((node, asked.width_only, asked.known, asked.room[0]));
            let measured = words(node, asked.clone());
            match open && asked.width_only {
                true => Measured {
                    width: measured.width,
                    height: -1.0,
                    ..Measured::default()
                },
                false => measured,
            }
        };
        let room = [Available::Definite(width), Available::MaxContent];
        tree.compute(room, false, &mut measure).unwrap();
        let mut out = vec![0.0; tree.len() * FIELDS];
        tree.write(&mut out);
        passes.push(out);
    }
    (passes, heard)
}

fn cells(grid: Value, cell: Value) -> Value {
    json!([
        {"s": grid, "c": [1, 3]},
        {"s": cell, "c": [2]}, {"s": {}, "c": [], "m": true},
        {"s": cell, "c": [4]}, {"s": {}, "c": [], "m": true}
    ])
}

fn columns() -> Value {
    json!({"display": "grid", "column-gap": 10,
        "grid-template-columns": [{"fr": 1}, {"fr": 1}]})
}

#[test]
fn a_height_left_open_where_only_the_width_counts_changes_no_box_and_no_request() {
    let mut backwards = columns();
    backwards["direction"] = json!("rtl");
    let mut aligned = columns();
    aligned["align-items"] = json!("baseline");
    let cell = json!({"padding-left": 5, "margin-top": 3, "border-top-width": 2});
    let row = json!({"display": "flex", "align-items": "baseline"});
    for (name, nodes) in [
        ("grid", cells(columns(), json!({}))),
        ("padded", cells(columns(), cell.clone())),
        ("rtl", cells(backwards, cell.clone())),
        ("baseline", cells(aligned, cell)),
        (
            "tallest",
            cells(columns(), json!({"min-height": 25, "max-height": 30})),
        ),
        ("flex", cells(row, json!({"flex-shrink": 1}))),
        (
            "table",
            json!([
                {"s": {"display": "table"}, "c": [1]},
                {"s": {"width": "min-content"}, "c": [2]},
                {"s": {}, "c": [], "m": true}
            ]),
        ),
    ] {
        let (whole, asked) = laid(&nodes, false);
        let (open, again) = laid(&nodes, true);
        for narrow in [true, false] {
            assert!(asked.iter().any(|(_, seen, ..)| *seen == narrow), "{name}");
        }
        for (_, narrow, known, room) in &asked {
            let least = known[0].is_none() && *room == Available::MinContent;
            assert_eq!(*narrow, least, "{name}");
        }
        assert_eq!(whole, open, "{name}");
        assert_eq!(asked, again, "{name}: a skipped height is asked for again");
    }
}

#[test]
fn text_with_floats_a_ratio_or_its_own_upright_lines_is_always_measured_whole() {
    for (style, floats) in [
        (json!({}), 1),
        (json!({"aspect-ratio": 2}), 0),
        (json!({"crosses": true}), 0),
    ] {
        let mut nodes = cells(columns(), json!({}));
        for text in [2, 4] {
            nodes[text]["s"] = style.clone();
            nodes[text]["f"] = json!(floats);
        }
        let (_, heard) = laid(&nodes, true);
        let least = |room: &Available| *room == Available::MinContent;
        assert!(heard.iter().any(|(.., room)| least(room)), "{style}");
        assert!(heard.iter().all(|(_, narrow, ..)| !narrow), "{style}");
    }
}

#[test]
fn the_least_width_asked_for_together_with_its_height_is_measured_whole() {
    let mut tree = LayoutTree::new(&json!([{"s": {}, "c": [], "m": true}])).unwrap();
    let mut least = Vec::new();
    let mut measure = |node: usize, asked: Asked| {
        if asked.room[0] == Available::MinContent {
            least.push(asked.width_only);
        }
        words(node, asked)
    };
    let room = [Available::MinContent, Available::MaxContent];
    tree.compute(room, true, &mut measure).unwrap();
    assert!(!least.is_empty());
    assert!(least.iter().all(|narrow| !narrow));
}
