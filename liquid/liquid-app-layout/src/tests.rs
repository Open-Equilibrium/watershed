use crate::{
    Available, FIELDS, Handle, LayoutTree, MAX_BOX_DEPTH, MAX_BOXES, Measured,
    liquid_app_layout_compute, liquid_app_layout_dirty, liquid_app_layout_free,
    liquid_app_layout_new, liquid_app_layout_style,
};
use serde_json::{Value, json};
use std::cell::Cell;
use std::ptr::{null, null_mut};

fn words(_: usize, known: [Option<f32>; 2], room: [Available; 2]) -> Measured {
    let room = match (known[0], room[0]) {
        (Some(width), _) | (None, Available::Definite(width)) => width,
        (None, Available::MinContent) => 40.0,
        (None, Available::MaxContent) => 100.0,
    };
    let width = room.min(100.0);
    Measured {
        width,
        height: 10.0 * (100.0 / width.max(1.0)).ceil(),
        baseline: Some(8.0),
    }
}

fn place(tree: &mut LayoutTree, width: f32) -> Option<Vec<[f32; 5]>> {
    let room = [Available::Definite(width), Available::MaxContent];
    tree.compute(room, &mut words)?;
    let mut out = vec![0.0; tree.len() * FIELDS];
    tree.write(&mut out);
    let slots = out.chunks(FIELDS);
    Some(
        slots
            .map(|slot| std::array::from_fn(|index| slot[index]))
            .collect(),
    )
}

fn boxes(nodes: Value, width: f32) -> Vec<[f32; 5]> {
    place(&mut LayoutTree::new(&nodes).unwrap(), width).unwrap()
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
fn an_item_fills_the_area_or_line_it_names() {
    let named = |row: &str, column: &str| {
        json!({"s": {"grid-row-start": row, "grid-row-end": row, "height": 10,
            "grid-column-start": column, "grid-column-end": column}, "c": []})
    };
    let laid = boxes(
        json!([
            {"s": {"display": "grid", "grid-template-columns": [50, {"line": "side"}, 30],
                   "grid-template-areas": [["head", "head"], ["main", "aside"]]}, "c": [1, 2, 3]},
            named("head", "head"), named("aside", "aside"), named("main", "side")
        ]),
        200.0,
    );
    assert_eq!(laid[1], [0.0, 0.0, 0.0, 80.0, 10.0]);
    assert_eq!(laid[2], [0.0, 50.0, 10.0, 30.0, 10.0]);
    assert_eq!(laid[3], [0.0, 50.0, 10.0, 30.0, 10.0]);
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
fn a_new_style_replaces_the_old_calc_and_moves_only_its_own_box() {
    let calc = |px: i64| json!({"max": [px, {"min": [[0, 50], [10, 20]]}]});
    let child = |px: i64| json!({"s": {"width": calc(px), "height": 1}, "c": []});
    let mut tree = LayoutTree::new(&json!([{"s": {}, "c": [1, 2]}, child(30), child(70)])).unwrap();
    for px in 100..400 {
        tree.set_style(1, &json!({"width": calc(px), "height": 1}))
            .unwrap();
        let laid = place(&mut tree, 200.0).unwrap();
        assert_eq!((laid[1][3], laid[2][3]), (px as f32, 70.0));
    }
}

#[test]
fn a_tree_that_is_no_tree_or_too_large_is_refused() {
    let leaf = json!({"s": {}, "c": []});
    let chain = |length: usize| {
        let nodes = (1..=length).map(|index| match index {
            last if last == length => leaf.clone(),
            next => json!({"s": {}, "c": [next]}),
        });
        Value::from_iter(nodes)
    };
    for broken in [
        json!([]),
        json!([{"s": {}, "c": [0]}]),
        json!([{"s": {}, "c": [7]}]),
        json!([{"s": {}, "c": [1, 1]}, leaf]),
        json!([{"s": {}, "c": [1, 2]}, {"s": {}, "c": [2]}, leaf]),
        json!([leaf, leaf]),
        json!([{"s": {}}]),
        Value::from_iter(vec![leaf.clone(); MAX_BOXES + 1]),
        chain(MAX_BOX_DEPTH + 2),
    ] {
        assert!(LayoutTree::new(&broken).is_none());
    }
    assert!(LayoutTree::new(&chain(MAX_BOX_DEPTH + 1)).is_some());
}

#[test]
fn numbers_and_line_counts_no_browser_would_take_stay_finite() {
    let laid = boxes(
        json!([
            {"s": {"display": "grid", "width": 1e300, "row-gap": -1e300,
                   "grid-template-columns": [{"repeat": 1e18, "tracks": [1e-30, {"fr": -5}]}],
                   "grid-template-rows": [{"minmax": [1]}, {"minmax": []}],
                   "grid-auto-rows": [{"fit": {"min": []}}]}, "c": [1, 2]},
            {"s": {"grid-row-start": 1e18 as u64, "grid-column-end": {"span": 1e18 as u64}, "width": {"sum": [1e300, 1e300]},
                   "aspect-ratio": 0, "flex-grow": -3}, "c": []},
            {"s": {"grid-row-start": i64::MIN, "grid-column-end": -5, "height": {"max": [{"nope": 1}]}}, "c": []}
        ]),
        200.0,
    );
    assert!(laid.iter().flatten().all(|px| px.is_finite()), "{laid:?}");
}

fn auto_filled() -> Value {
    let fill = json!([{"repeat": "auto-fill", "tracks": [0.001]}]);
    json!({"display": "grid", "width": 1_000_000, "height": 1_000_000,
        "grid-template-columns": fill, "grid-template-rows": fill})
}

#[test]
fn containers_nested_to_the_limit_fit_on_a_small_stack() {
    let flex = json!({"display": "flex", "flex-wrap": "wrap", "aspect-ratio": 2,
        "width": {"min": [[0, 90], [-1, 100]]}});
    for style in [flex, auto_filled()] {
        let leaf = json!({"s": {}, "c": [], "m": true});
        let levels = (0..MAX_BOX_DEPTH).map(|level| 2 * level);
        let pairs = levels.map(|at| [json!({"s": style, "c": [at + 1, at + 2]}), leaf.clone()]);
        let mut nodes: Vec<_> = pairs.flatten().collect();
        nodes.push(leaf);
        let nodes = Value::Array(nodes);
        let small = std::thread::Builder::new().stack_size(2 << 20);
        let laid = small.spawn(move || boxes(nodes, 500.0).len());
        assert_eq!(laid.unwrap().join().unwrap(), 2 * MAX_BOX_DEPTH + 1);
    }
}

#[test]
fn a_layout_that_takes_too_much_work_is_given_up() {
    let grids = 2_000;
    let mut nodes = vec![json!({"s": {}, "c": (1..=grids).collect::<Vec<_>>()})];
    nodes.resize(grids + 1, json!({"s": auto_filled(), "c": []}));
    for (index, grid) in nodes.iter_mut().enumerate().skip(1) {
        grid["c"] = json!([grids + index]);
    }
    nodes.resize(2 * grids + 1, json!({"s": {}, "c": []}));
    let mut tree = LayoutTree::new(&Value::Array(nodes)).unwrap();
    assert!(place(&mut tree, 500.0).is_none());
}

thread_local! {
    static ASKED: Cell<*mut Handle> = const { Cell::new(null_mut()) };
    static REFUSED: Cell<bool> = const { Cell::new(false) };
}

extern "C" fn meddling(_: u32, _: f32, _: f32, _: f32, _: f32, out: *mut f32) {
    let (tree, style) = (ASKED.get(), b"{}");
    let changed = unsafe {
        liquid_app_layout_dirty(tree, 0)
            || liquid_app_layout_style(tree, 0, style.as_ptr(), style.len())
    };
    REFUSED.set(!changed);
    unsafe { out.copy_from_nonoverlapping([f32::NAN, 12.0, 3.0].as_ptr(), 3) };
}

#[test]
fn the_c_interface_refuses_bad_input_and_a_change_while_it_measures() {
    let text = json!([{"s": {}, "c": [1]}, {"s": {}, "c": [], "m": true}]).to_string();
    let mut out = [7.0; 2 * FIELDS];
    unsafe {
        assert!(liquid_app_layout_new(null(), 3).is_null());
        assert!(liquid_app_layout_new(b"[1".as_ptr(), 2).is_null());
        let tree = liquid_app_layout_new(text.as_ptr(), text.len());
        ASKED.set(tree);
        let (slot, len) = (out.as_mut_ptr(), out.len());
        assert!(!liquid_app_layout_compute(
            tree, 50.0, -3.0, None, slot, len
        ));
        assert!(!liquid_app_layout_compute(
            tree,
            50.0,
            -3.0,
            Some(meddling),
            slot,
            len - 1
        ));
        assert!(!liquid_app_layout_compute(
            null(),
            50.0,
            -3.0,
            Some(meddling),
            slot,
            len
        ));
        assert!(!liquid_app_layout_style(tree, 9, b"{}".as_ptr(), 2));
        assert_eq!(out, [7.0; 2 * FIELDS]);
        assert!(liquid_app_layout_compute(
            tree,
            50.0,
            -3.0,
            Some(meddling),
            slot,
            len
        ));
        assert!(REFUSED.get());
        assert_eq!(out[4], 12.0);
        assert!(liquid_app_layout_dirty(tree, 1));
        liquid_app_layout_free(tree);
        liquid_app_layout_free(null_mut());
    }
}
