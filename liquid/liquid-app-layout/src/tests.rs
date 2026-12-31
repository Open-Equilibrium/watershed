use crate::subgrid::MAX_SHARED_DEPTH;
use crate::{
    Asked, Available, FIELDS, Handle, LayoutTree, MAX_BOX_DEPTH, MAX_BOXES, Measured,
    liquid_app_layout_compute, liquid_app_layout_dirty, liquid_app_layout_free,
    liquid_app_layout_new, liquid_app_layout_style,
};
use serde_json::{Value, json};
use std::cell::Cell;
use std::ptr::{null, null_mut};

mod floats;
mod hostile;
mod narrow;
mod parts;

fn words(_: usize, asked: Asked) -> Measured {
    let (known, room) = (asked.known, asked.room);
    let room = match (known[0], room[0]) {
        (Some(width), _) | (None, Available::Definite(width)) => width,
        (None, Available::MinContent) => 40.0,
        (None, Available::MaxContent) => 100.0,
    };
    let width = room.min(100.0);
    Measured {
        width,
        height: 10.0 * (100.0 / width.max(1.0)).ceil(),
        reach: 0.0,
        deep: 0.0,
        baseline: Some(8.0),
        floats: Vec::new(),
    }
}

fn place(tree: &mut LayoutTree, width: f32) -> Option<Vec<[f32; 5]>> {
    placed(
        tree,
        [Available::Definite(width), Available::MaxContent],
        false,
    )
}

fn placed(tree: &mut LayoutTree, room: [Available; 2], fit: bool) -> Option<Vec<[f32; 5]>> {
    tree.compute(room, fit, &mut words)?;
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
fn text_reaching_out_of_its_box_can_be_scrolled_to_in_either_direction() {
    let reached = |direction: &str, reach: f32| {
        let style = json!({"overflow-x": "auto", "width": 60, "direction": direction,
            "border-left-width": 7, "border-right-width": 3});
        let nodes = json!([{"s": style, "c": [1]}, {"s": {}, "c": [], "m": true}]);
        let mut tree = LayoutTree::new(&nodes).unwrap();
        let mut long = |node: usize, asked: Asked| Measured {
            reach,
            ..words(node, asked)
        };
        let room = [Available::Definite(200.0), Available::MaxContent];
        tree.compute(room, false, &mut long).unwrap();
        let mut out = vec![0.0; tree.len() * FIELDS];
        tree.write(&mut out);
        out[5]
    };
    for direction in ["ltr", "rtl"] {
        let found = [90.0, 20.0, f32::INFINITY].map(|reach| reached(direction, reach));
        assert_eq!(found, [90.0, 60.0, 60.0], "{direction}");
    }
}

#[test]
fn a_weight_far_above_the_others_leaves_every_part_a_real_size() {
    for weights in [[1.0, 1.0, 1e24], [1e24, 1.0, 1.0], [1.0, 1e24, 1.0]] {
        for grows in [true, false] {
            let parts = crate::parts::flexed(&[10.3, 20.3, 50.4], &weights, grows);
            let sum: f32 = parts.iter().sum();
            assert!((sum - 81.0).abs() < 0.05, "{weights:?} {parts:?}");
        }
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
    let mut nested = vec![sharing(MAX_SHARED_DEPTH)];
    for style in [flex, auto_filled()] {
        let leaf = json!({"s": {}, "c": [], "m": true});
        let levels = (0..MAX_BOX_DEPTH).map(|level| 2 * level);
        let pairs = levels.map(|at| [json!({"s": style, "c": [at + 1, at + 2]}), leaf.clone()]);
        let mut nodes: Vec<_> = pairs.flatten().collect();
        nodes.push(leaf);
        nested.push(Value::Array(nodes));
    }
    for nodes in nested {
        let count = nodes.as_array().unwrap().len();
        let small = std::thread::Builder::new().stack_size(2 << 20);
        let laid = small.spawn(move || boxes(nodes, 500.0).len());
        assert_eq!(laid.unwrap().join().unwrap(), count);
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

fn sharing(depth: usize) -> Value {
    let lead = json!({"display": "grid", "width": 200, "grid-template-columns": [40, {"fr": 1}], "column-gap": 10});
    let inner = json!({"display": "grid", "grid-template-columns": "subgrid", "grid-template-rows": "subgrid", "grid-column-start": 1, "grid-column-end": -1, "padding-left": 1});
    let mut nodes = vec![json!({"s": lead, "c": [1]})];
    for at in 1..=depth {
        nodes.push(json!({"s": inner, "c": [at + 1]}));
    }
    nodes[depth]["c"] = json!([depth + 1, depth + 2]);
    nodes.push(json!({"s": {"height": 5}, "c": []}));
    nodes.push(json!({"s": {"height": 5}, "c": []}));
    Value::Array(nodes)
}

#[test]
fn grids_that_share_tracks_follow_the_outermost_grid_or_are_given_up() {
    let placed = boxes(sharing(4), 200.0);
    assert_eq!(placed[5][1..], [1.0, 0.0, 36.0, 5.0]);
    assert_eq!(placed[6][1..], [47.0, 0.0, 150.0, 5.0]);
    let mut deep = LayoutTree::new(&sharing(MAX_SHARED_DEPTH + 1)).unwrap();
    assert!(place(&mut deep, 200.0).is_none());
}

thread_local! {
    static ASKED: Cell<*mut Handle> = const { Cell::new(null_mut()) };
    static REFUSED: Cell<bool> = const { Cell::new(false) };
}

extern "C" fn meddling(
    _: u32,
    _: f32,
    _: f32,
    _: f32,
    _: f32,
    _: f32,
    _: *const f32,
    _: i32,
    out: *mut f32,
    _: u32,
) {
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
            tree, 50.0, -3.0, false, None, slot, len
        ));
        assert!(!liquid_app_layout_compute(
            tree,
            50.0,
            -3.0,
            false,
            Some(meddling),
            slot,
            len - 1
        ));
        assert!(!liquid_app_layout_compute(
            null(),
            50.0,
            -3.0,
            false,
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
            false,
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

fn celled(place: Value, style: Value, children: Value) -> Value {
    let mut style = style;
    style["cell"] = place;
    json!({"s": style, "c": children})
}

fn table(columns: Value, children: Value) -> Value {
    json!({"s": {"table": {"fixed": false, "gap": [0, 0], "columns": columns}}, "c": children})
}

fn nested_tables(depth: usize) -> Value {
    let mut nodes = Vec::new();
    for level in 0..depth {
        let at = 5 * level;
        nodes.extend([
            table(json!([]), json!([at + 1])),
            json!({"s": {"section": true}, "c": [at + 2]}),
            json!({"s": {"row": true}, "c": [at + 3, at + 4]}),
            celled(json!([1, 1, 1, "middle"]), json!({}), json!([])),
            celled(json!([0, 1, 1, "middle"]), json!({}), json!([at + 5])),
        ]);
    }
    nodes.push(json!({"s": {}, "c": [], "m": true}));
    Value::Array(nodes)
}

#[test]
fn tables_inside_tables_take_work_that_grows_with_their_number() {
    let asked = Cell::new(0);
    let depth = MAX_BOX_DEPTH / 4 - 1;
    let mut tree = LayoutTree::new(&nested_tables(depth)).unwrap();
    let mut count = |node, ask: Asked| {
        asked.set(asked.get() + 1);
        words(node, ask)
    };
    let room = [Available::Definite(500.0), Available::MaxContent];
    let done = tree.compute(room, false, &mut count).is_some();
    assert!(done && asked.get() < 5 * depth, "{}", asked.get());
}

#[test]
fn table_numbers_no_browser_would_take_stay_finite() {
    let cell = |place: Value| celled(place, json!({"width": 1e300}), json!([]));
    let mut nodes = vec![
        table(json!([[1e300, -5], ["x", 1e300], null]), json!([1, 7])),
        json!({"s": {"section": 9}, "c": [2, 3]}),
        json!({"s": {"row": true, "height": 1e300}, "c": [4, 5]}),
        json!({"s": {"row": true}, "c": [6, 8]}),
        cell(json!([u64::MAX, u64::MAX, u64::MAX, "nope"])),
        cell(json!([-1, 0, 0])),
        cell(json!("cell")),
        json!({"s": {"caption": 3}, "c": []}),
    ];
    nodes.push(json!({"s": {}, "c": []}));
    let laid = boxes(Value::Array(nodes), 200.0);
    assert!(laid.iter().flatten().all(|px| px.is_finite()), "{laid:?}");
}
