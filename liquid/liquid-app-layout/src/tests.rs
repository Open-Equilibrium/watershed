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
fn a_page_that_is_a_grid_or_a_row_is_as_wide_as_its_room() {
    for (look, left) in [
        (json!({"display": "grid", "justify-items": "center"}), 100.0),
        (json!({"display": "flex", "justify-content": "end"}), 200.0),
        (
            json!({"display": "flex", "flex-direction": "column", "align-items": "center"}),
            100.0,
        ),
    ] {
        let laid = boxes(
            json!([
                {"s": look, "c": [1]},
                {"s": {"display": "block", "width": 100, "height": 20}, "c": []},
            ]),
            300.0,
        );
        assert_eq!((laid[0][3], laid[1][1]), (300.0, left), "{look}");
    }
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
fn lines_hidden_below_a_text_can_be_scrolled_to() {
    let deep = |deep: f32, outer: Value| {
        let nodes = json!([{"s": outer, "c": [1]}, {"s": {}, "c": [2]},
            {"s": {}, "c": [], "m": true}]);
        let mut tree = LayoutTree::new(&nodes).unwrap();
        let mut cut = |node: usize, asked: Asked| Measured {
            deep,
            ..words(node, asked)
        };
        let room = [Available::Definite(200.0), Available::MaxContent];
        tree.compute(room, false, &mut cut).unwrap();
        let mut out = vec![0.0; tree.len() * FIELDS];
        tree.write(&mut out);
        [out[4], out[6]]
    };
    let found = [70.0, 5.0, f32::INFINITY, f32::NAN].map(|px| deep(px, json!({})));
    assert_eq!(
        found,
        [[10.0, 70.0], [10.0, 10.0], [10.0, 10.0], [10.0, 10.0]]
    );
    let padded = json!({"padding-top": 5, "padding-bottom": 5});
    assert_eq!(deep(70.0, padded), [20.0, 75.0]);
}

fn pictured(outer: Value, natural: Value, style: Value) -> [f32; 2] {
    let mut style = style;
    style["natural"] = natural;
    let laid = boxes(
        json!([{"s": outer, "c": [1]}, {"s": style, "c": []}]),
        200.0,
    );
    [laid[1][3], laid[1][4]]
}

#[test]
fn a_picture_takes_the_size_css_gives_replaced_elements() {
    let (photo, drawing, bare) = (
        json!([80, 40, 2]),
        json!([null, null, 2]),
        json!([null, null, null]),
    );
    let block = json!({"width": 60, "height": 50});
    let row = json!({"display": "flex", "width": 200, "height": 50, "align-items": "flex-start"});
    let half = json!([0, 50]);
    let whole = json!([0, 100]);
    for (outer, natural, style, size) in [
        (&block, &photo, json!({}), [80.0, 40.0]),
        (&block, &photo, json!({"max-width": whole}), [60.0, 30.0]),
        (
            &block,
            &photo,
            json!({"max-width": whole, "max-height": 20}),
            [40.0, 20.0],
        ),
        (&block, &photo, json!({"height": half}), [50.0, 25.0]),
        (&block, &photo, json!({"min-height": 60}), [120.0, 60.0]),
        (
            &block,
            &photo,
            json!({"width": half, "min-height": 30}),
            [30.0, 30.0],
        ),
        (
            &block,
            &photo,
            json!({"width": 60, "padding-left": 20, "box-sizing": "border-box"}),
            [60.0, 20.0],
        ),
        (
            &block,
            &json!([2800, 1574, 2800.0 / 1574.0, 2]),
            json!({"width": 744}),
            [744.0, 418.218_75],
        ),
        (
            &block,
            &photo,
            json!({"width": 131_071}),
            [131_071.0, 65_535.5],
        ),
        (
            &block,
            &photo,
            json!({"width": 131_072}),
            [131_072.0, 65_536.0],
        ),
        (
            &block,
            &json!([4e6, 1e6, 4]),
            json!({"width": 60}),
            [60.0, 15.0],
        ),
        (
            &block,
            &json!([3, 2, 1.6]),
            json!({"height": 50}),
            [80.0, 50.0],
        ),
        (&block, &drawing, json!({}), [60.0, 30.0]),
        (&block, &drawing, json!({"height": 30}), [60.0, 30.0]),
        (&block, &bare, json!({}), [300.0, 150.0]),
        (&block, &bare, json!({"width": half}), [30.0, 150.0]),
        (&row, &photo, json!({"width": whole}), [200.0, 100.0]),
        (&row, &drawing, json!({}), [200.0, 100.0]),
        (
            &row,
            &photo,
            json!({"max-width": whole, "max-height": 20}),
            [40.0, 20.0],
        ),
        (
            &row,
            &photo,
            json!({"width": 30, "min-height": 50}),
            [30.0, 50.0],
        ),
        (
            &row,
            &photo,
            json!({"aspect-ratio": 1, "width": 30}),
            [30.0, 30.0],
        ),
    ] {
        let found = pictured(outer.clone(), natural.clone(), style.clone());
        assert_eq!(found, size, "{natural} {style} in {outer}");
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
fn a_picture_out_of_the_flow_keeps_its_own_size_too() {
    let outer = json!({"width": 60, "height": 50, "position": "relative"});
    let (photo, drawing) = (json!([80, 40, 2]), json!([null, null, 2]));
    for (natural, style, size) in [
        (&photo, json!({}), [80.0, 40.0]),
        (&photo, json!({"left": 0, "right": 0}), [80.0, 40.0]),
        (&photo, json!({"width": 30, "left": 5}), [30.0, 15.0]),
        (&photo, json!({"max-width": [0, 100]}), [60.0, 30.0]),
        (&photo, json!({"height": [0, 50]}), [50.0, 25.0]),
        (&drawing, json!({"width": 30, "left": 5}), [30.0, 15.0]),
    ] {
        let mut style = style;
        style["position"] = json!("absolute");
        let found = pictured(outer.clone(), natural.clone(), style.clone());
        assert_eq!(found, size, "{natural} {style}");
    }
}

#[test]
fn a_box_with_a_ratio_keeps_the_size_it_was_given_and_grows_with_its_content() {
    let shaped = |outer: Value, style: Value| {
        let mut style = style;
        style["aspect-ratio"] = json!(2);
        let nodes = json!([{"s": outer, "c": [1]}, {"s": style, "c": [2]},
            {"s": {}, "c": [], "m": true}]);
        let laid = boxes(nodes, 200.0);
        [laid[1][3], laid[1][4]]
    };
    let (block, row) = (
        json!({}),
        json!({"display": "flex", "width": 200, "align-items": "flex-start"}),
    );
    for (outer, style, size) in [
        (&block, json!({"width": 80}), [80.0, 40.0]),
        (&block, json!({"width": 10}), [10.0, 100.0]),
        (&block, json!({"width": 10, "min-height": 0}), [10.0, 5.0]),
        (&block, json!({"width": 80, "max-height": 20}), [80.0, 20.0]),
        (&block, json!({"max-height": 50}), [100.0, 50.0]),
        (&block, json!({"height": 60}), [120.0, 60.0]),
        (&block, json!({"height": 60, "max-width": 50}), [50.0, 60.0]),
        (&row, json!({"flex-grow": 1}), [200.0, 100.0]),
        (&row, json!({"width": 80, "max-height": 20}), [80.0, 20.0]),
        (&row, json!({"height": 60}), [120.0, 60.0]),
    ] {
        assert_eq!(
            shaped(outer.clone(), style.clone()),
            size,
            "{style} in {outer}"
        );
    }
}

#[test]
fn an_inline_box_shrinks_to_fit_and_shares_out_the_width_it_found() {
    let nodes = json!([
        {"s": {"display": "inline-block", "padding-left": 10, "margin-left": 20}, "c": [1, 2]},
        {"s": {}, "c": [], "m": true},
        {"s": {"width": [0, 50], "height": 5}, "c": []}
    ]);
    let mut tree = LayoutTree::new(&nodes).unwrap();
    for (room, outer, half) in [
        (400.0, 110.0, 50.0),
        (100.0, 80.0, 35.0),
        (30.0, 50.0, 20.0),
    ] {
        let room = [Available::Definite(room), Available::MaxContent];
        let laid = placed(&mut tree, room, true).unwrap();
        assert_eq!((laid[0][3], laid[2][3]), (outer, half));
    }
}

#[test]
fn a_width_limit_named_after_the_content_follows_the_content() {
    let limited = |style: Value| json!([{"s": {}, "c": [1]}, {"s": style, "c": [2]}, {"s": {}, "c": [], "m": true}]);
    let least = json!({"width": 10, "min-width": "max-content", "padding-left": 5});
    let most = json!({"max-width": "min-content"});
    assert_eq!(boxes(limited(least), 200.0)[1][3], 105.0);
    let mut tree = LayoutTree::new(&limited(most)).unwrap();
    assert_eq!(place(&mut tree, 200.0).unwrap()[1][3], 40.0);
    tree.set_style(1, &json!({"max-width": "max-content"}))
        .unwrap();
    assert_eq!(place(&mut tree, 200.0).unwrap()[1][3], 100.0);
}

#[test]
fn a_field_centres_its_line_and_gives_way_in_a_narrow_row() {
    let row = |field: Value| {
        json!([
            {"s": {"display": "flex", "align-items": "baseline", "width": 120}, "c": [1, 2]},
            {"s": {}, "c": [3]},
            {"s": {"flex-shrink": 0}, "c": [], "m": true},
            {"s": field, "c": [], "m": true}
        ])
    };
    let laid = boxes(
        row(json!({"centers": true, "height": 30, "width": 100})),
        300.0,
    );
    assert_eq!([laid[1][2], laid[2][2]], [0.0, 10.0]);
    let wide = |field: Value| boxes(row(field), 300.0)[3][3];
    assert_eq!(wide(json!({"width": [0, 100]})), 40.0);
    assert_eq!(wide(json!({"width": [0, 100], "squeezes": true})), 20.0);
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

#[test]
fn a_grid_that_stops_sharing_gets_its_own_tracks_back() {
    let mut tree = LayoutTree::new(&sharing(1)).unwrap();
    place(&mut tree, 200.0).unwrap();
    tree.set_style(0, &json!({"display": "block"})).unwrap();
    let alone = place(&mut tree, 200.0).unwrap();
    let mut fresh = sharing(1);
    fresh[0]["s"] = json!({"display": "block"});
    assert_eq!(alone, boxes(fresh, 200.0));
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

#[test]
fn a_legend_sits_in_the_top_border_and_widens_only_an_open_fieldset() {
    let framed = |fieldset: Value, legend: Value| {
        let mut fieldset = fieldset;
        for side in ["top", "right", "bottom", "left"] {
            fieldset[format!("border-{side}-width")] = json!(2);
        }
        fieldset["legend"] = json!(0);
        let mut tree = LayoutTree::new(&json!([
            {"s": {"display": "flex", "align-items": "flex-start"}, "c": [1]},
            {"s": fieldset, "c": [2, 4]},
            {"s": legend, "c": [3]},
            {"s": {}, "c": [], "m": true},
            {"s": {"height": 10}, "c": []}
        ]))
        .unwrap();
        let laid = place(&mut tree, 300.0).unwrap();
        let mut out = vec![0.0; tree.len() * FIELDS];
        tree.write(&mut out);
        (laid, out[FIELDS + FIELDS - 2])
    };
    let (laid, inset) = framed(json!({"padding-left": 5}), json!({}));
    assert_eq!(laid[1], [0.0, 0.0, 0.0, 109.0, 22.0]);
    assert_eq!((laid[2], inset), ([1.0, 7.0, 0.0, 100.0, 10.0], 4.0));
    assert_eq!(laid[4][2], 10.0);
    let (laid, _) = framed(json!({"width": 60}), json!({"margin-left": "auto"}));
    assert_eq!((laid[1][3], laid[2][1], laid[2][3]), (64.0, 2.0, 60.0));
    let (laid, _) = framed(json!({"width": 200}), json!({"margin-left": "auto"}));
    assert_eq!(laid[2][1], 102.0);
    let lost = json!([{"s": {"legend": 7}, "c": [1]}, {"s": {"height": 5}, "c": []}]);
    assert_eq!(boxes(lost, 100.0)[1][4], 5.0);
}

fn celled(place: Value, style: Value, children: Value) -> Value {
    let mut style = style;
    style["cell"] = place;
    json!({"s": style, "c": children})
}

#[test]
fn a_cell_puts_its_content_where_its_row_wants_it() {
    let laid = boxes(
        json!([
            {"s": {"table": {"fixed": false, "gap": [2, 2], "columns": []}, "width": 98}, "c": [1]},
            {"s": {"section": true}, "c": [2]},
            {"s": {"row": true}, "c": [3, 4, 5]},
            celled(json!([0, 1, 1, "middle"]), json!({"height": 50, "width": 20}), json!([6])),
            celled(json!([1, 1, 1, "bottom"]), json!({"width": 30}), json!([7])),
            celled(json!([2, 1, 1, "top"]), json!({"width": 40}), json!([8])),
            {"s": {"height": 10}, "c": []},
            {"s": {"height": 10}, "c": []},
            {"s": {"height": 10}, "c": []},
        ]),
        400.0,
    );
    let cells = [[0.0, 20.0], [22.0, 30.0], [54.0, 40.0]];
    for (index, [x, width]) in cells.into_iter().enumerate() {
        assert_eq!(laid[3 + index], [2.0, x, 0.0, width, 50.0]);
    }
    assert_eq!([laid[6][2], laid[7][2], laid[8][2]], [20.0, 40.0, 0.0]);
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
