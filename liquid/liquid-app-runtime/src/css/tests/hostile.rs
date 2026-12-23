use super::{at, node, refused, styled};
use crate::css::{Styles, Surroundings, style};
use crate::{MAX_CSS_NESTING, MAX_VIEW_DEPTH};
use rustix::time::{ClockId, clock_gettime};
use serde_json::{Value, json};
use std::time::Duration;

fn rows(count: usize, class: &str) -> Value {
    node("div", "", json!(vec![node("p", class, json!([])); count]))
}

fn deep(levels: usize) -> Value {
    (1..levels).fold(node("p", "a", json!([])), |inner, _| {
        node("div", "", json!([inner]))
    })
}

fn spent() -> Duration {
    Duration::try_from(clock_gettime(ClockId::ThreadCPUTime)).expect("a time")
}

fn within<T>(most: Duration, run: impl FnOnce() -> T) -> T {
    let start = spent();
    let made = run();
    let took = spent() - start;
    assert!(took < most, "took {took:?}");
    made
}

#[test]
fn nested_rules_share_their_parents_instead_of_copying_them() {
    let nested = |open: &str| {
        format!(
            ".a {{ {} color: #ff0000 {} }}",
            open.repeat(MAX_CSS_NESTING - 1),
            "}".repeat(MAX_CSS_NESTING - 1)
        )
    };
    let around = Surroundings::default();
    for open in ["&, & {", ".a, .b {", "& & {", "&& {", "&:not(&) {"] {
        within(Duration::from_secs(5), || {
            let tree = rows(20, "a");
            if let Err(error) = styled(&nested(open), &tree, &around) {
                assert!(error.contains("steps"), "{open} {error}");
            }
        });
    }
    let tree = styled(&nested("&, & {"), &rows(1, "a"), &around).unwrap();
    assert_eq!(at(&tree, &[0])["color"], "#ff0000ff");
}

#[test]
fn a_selector_that_cannot_match_gives_up_or_ends_at_the_step_limit() {
    let around = Surroundings::default();
    let red = |selector: &str| format!("{selector} {{ color: #ff0000 }}");
    let any = |count: usize, link: &str| vec!["*"; count].join(link);
    for (css, tree) in [
        (red(&format!("x ~ {}", any(12, " ~ "))), rows(900, "")),
        (red(&format!("x {}", any(20, " "))), deep(50)),
        (red(&format!("x > {}", any(9, " ~ * > "))), rows(900, "")),
        (red(&format!("x ~ {}:hover", any(9, " ~ "))), rows(900, "")),
    ] {
        let drawn = within(Duration::from_secs(5), || styled(&css, &tree, &around));
        assert!(drawn.is_ok(), "{css}: {drawn:?}");
    }
    let mut selector = "x".to_owned();
    for _ in 0..20 {
        selector = format!(":is({selector} *) *");
    }
    let endless = red(&selector);
    let error = within(Duration::from_secs(5), || {
        styled(&endless, &deep(50), &around).unwrap_err()
    });
    assert!(
        error.contains("a.css:1:") && error.contains("steps"),
        "{error}"
    );
}

#[test]
fn siblings_and_ancestors_still_match_across_each_other() {
    let css = "
        .x ~ .y > .z .a { color: #ff0000 }
        .x + .y .z > .a { width: 1px }
        .y .z ~ .a { height: 1px }";
    let inner = node(
        "div",
        "z",
        json!([node("p", "z", json!([])), node("p", "a", json!([]))]),
    );
    let tree = node(
        "div",
        "",
        json!([
            node("div", "x", json!([])),
            node("div", "y", json!([inner]))
        ]),
    );
    let tree = styled(css, &tree, &Surroundings::default()).unwrap();
    let found = at(&tree, &[1, 0, 1]);
    assert_eq!(
        (&found["color"], &found["width"], &found["height"]),
        (&json!("#ff0000ff"), &json!(1.0), &json!(1.0))
    );
}

#[test]
fn custom_properties_and_attributes_expand_by_their_bytes() {
    let long = "x".repeat(200_000);
    let uses = "var(--s) ".repeat(2_000);
    let seen = refused(&format!(".a {{ --s: \"{long}\"; --t: {uses}; }}"));
    assert!(seen.contains("expands to more than"), "{seen}");

    let words = "x ".repeat(5_000);
    let paragraph =
        json!({"type": "p", "props": {"className": "a", "data-x": words}, "children": []});
    let css = ".a { --t: attr(data-x type(*)) attr(data-x type(*)); }";
    let error = styled(css, &paragraph, &Surroundings::default()).unwrap_err();
    assert!(error.contains("expands to more than"), "{error}");
}

#[test]
fn canvases_share_the_custom_properties_they_inherit() {
    let long = "x".repeat(30_000);
    let canvases = node(
        "div",
        "a",
        json!(vec![
            json!({"type": "canvas", "props": {}, "children": []});
            200
        ]),
    );
    let css = format!(".a {{ --s: \"{long}\" }}");
    let around = Surroundings::default();
    let tree = styled(&css, &canvases, &around).unwrap();
    assert_eq!(tree["css"]["canvases"][0].as_array().unwrap().len(), 1);
    assert_eq!(tree["css"]["canvases"][1], json!(vec![0; 200]));

    let own = |index: usize| json!({"type": "canvas", "props": {"style": {"--own": index.to_string()}}, "children": []});
    let canvases = node("div", "a", json!((0..200).map(own).collect::<Vec<_>>()));
    let error = styled(&css, &canvases, &around).unwrap_err();
    assert!(error.contains("<canvas>"), "{error}");
}

#[test]
fn a_letter_keeps_its_middle_beside_a_shape_without_rules() {
    let text = json!({"type": "text", "props": {}, "children": ["Label"]});
    let shape = json!({"type": "rect", "props": {}, "children": []});
    let look = |children: Value| {
        let drawing = json!({"type": "svg", "props": {}, "children": children});
        styled("", &drawing, &Surroundings::default()).unwrap()
    };
    let alone = look(json!([text]));
    let beside = look(json!([shape, text]));
    assert!(at(&alone, &[0])["x-height"].is_number());
    assert_eq!(at(&alone, &[0]), at(&beside, &[1]));
}

#[test]
fn copied_drawings_nest_no_deeper_than_the_view() {
    let nested = |inner: Value, levels: usize| {
        (0..levels).fold(
            inner,
            |inner, _| json!({"type": "g", "props": {}, "children": [inner]}),
        )
    };
    let copy =
        |name: &str| json!({"type": "use", "props": {"href": format!("#{name}")}, "children": []});
    let leaf = json!({"type": "rect", "props": {}, "children": []});
    let named =
        |name: &str, inner: Value| json!({"type": "g", "props": {"id": name}, "children": [inner]});
    let drawing = |children: Value| json!({"type": "svg", "props": {}, "children": children});
    let around = Surroundings::default();
    let plain = Styles::new(&[]).unwrap();

    let half = MAX_VIEW_DEPTH * 2 / 3;
    let both = drawing(json!([
        nested(copy("deep"), half),
        named("deep", nested(leaf.clone(), half))
    ]));
    let error = style(&plain, &both, &around).unwrap_err();
    assert!(error.message().contains("nests deeper"), "{error}");

    let links = (0..900).map(|at| named(&format!("n{at}"), copy(&format!("n{}", at + 1))));
    let links = drawing(json!(links.collect::<Vec<_>>()));
    let error = style(&plain, &links, &around).unwrap_err();
    assert!(error.message().contains("nests deeper"), "{error}");

    let fine = drawing(json!([copy("small"), named("small", leaf)]));
    assert!(style(&plain, &fine, &around).is_ok());
}

#[test]
fn conditions_and_layer_names_nest_within_the_limit() {
    let nots = "not ".repeat(100_000);
    for head in [
        format!("@media {nots}(width > 1px)"),
        format!("@supports {nots}(top: 0)"),
        format!("@container {nots}(width > 1px)"),
    ] {
        let seen = refused(&format!("{head} {{ .a {{ top: 0 }} }}"));
        assert!(seen.contains("a.css:1:"), "{seen}");
    }
    let dotted = vec!["a"; 3_900].join(".");
    let seen = within(Duration::from_secs(1), || {
        refused(&format!("@layer {dotted};"))
    });
    assert!(seen.contains("deeper"), "{seen}");
}

#[test]
fn a_long_line_of_rules_loads_without_reading_it_again_for_each() {
    let load = |count: usize| {
        let css = format!(".a {{ {} }}", "top:0;".repeat(count));
        let start = spent();
        styled(&css, &node("p", "a", json!([])), &Surroundings::default()).unwrap();
        spent() - start
    };
    let (some, many) = (load(15_000), load(60_000));
    assert!(many < some * 8, "{some:?} {many:?}");
}

#[test]
fn a_repeat_count_beyond_every_number_is_refused() {
    let css = ".a { grid-template-columns: 1fr repeat(18446744073709551615, 1fr); }";
    assert!(refused(css).contains("500"));
}
