use super::{Styles, Surroundings, check_asset, colour, inline, parse_svg, style};
use crate::{MAX_CSS_NESTING, MAX_CSS_RULES};
use serde_json::{Value, json};

fn node(kind: &str, class: &str, children: Value) -> Value {
    json!({"type": kind, "props": {"className": class}, "children": children})
}

fn styled(css: &str, tree: &Value, around: &Surroundings) -> Result<Value, String> {
    let styles = Styles::new(&[("a.css", css)]).map_err(|error| error.to_string())?;
    style(&styles, tree, around).map_err(|error| error.to_string())
}

fn at<'t>(tree: &'t Value, path: &[usize]) -> &'t Value {
    let found = path.iter().fold(&tree["children"][0], |node, index| {
        &node["children"][*index]
    });
    &tree["css"]["styles"][found["s"].as_u64().unwrap() as usize]
}

fn refused(css: &str) -> String {
    styled(css, &node("div", "a", json!([])), &Surroundings::default()).unwrap_err()
}

#[test]
fn the_cascade_orders_by_importance_specificity_and_source_and_inherits() {
    let css = "
        :root { --gap: 4px; --twice: calc(var(--gap) * 2); font-size: 20px; }
        .a { color: red; padding: var(--twice) 1em; width: calc(100% - 2rem); }
        div.a { color: rgb(0 0 255 / 50%); }
        .a > p:first-child { color: green !important; }
        .a p { color: black; margin: 0; }
        .a p + p { letter-spacing: 1px; }
        .a::before { content: \"x\"; opacity: 50%; }
        .a:hover p:nth-child(2n) { opacity: 0.5 }
    ";
    let tree = node(
        "div",
        "a",
        json!([node("p", "", json!(["one"])), node("p", "", json!(["two"]))]),
    );
    let made = styled(css, &tree, &Surroundings::default()).unwrap();
    let root = at(&made, &[]);
    assert_eq!(root["color"], "#0000ff80");
    assert_eq!(
        (&root["padding-top"], &root["padding-left"]),
        (&json!(8.0), &json!(20.0))
    );
    assert_eq!(root["width"], json!([-40.0, 100.0]));
    assert_eq!(made["children"][0]["children"][0]["type"], "::before");
    assert_eq!(at(&made, &[0])["opacity"], json!(0.5));
    assert_eq!(at(&made, &[1])["color"], "#008000ff");
    let second = at(&made, &[2]);
    assert_eq!(
        (&second["color"], &second["letter-spacing"]),
        (&json!("#000000ff"), &json!(1.0))
    );
    assert_eq!(
        (&second["font-size"], &second["opacity"]),
        (&json!(20.0), &Value::Null)
    );
    assert_eq!(made["children"][0]["d"], json!(1));

    let around = Surroundings {
        hover: [0, 1].into(),
        ..Surroundings::default()
    };
    let hovered = styled(css, &tree, &around).unwrap();
    assert_eq!(at(&hovered, &[2])["opacity"], json!(0.5));
}

#[test]
fn media_queries_follow_the_apps_width_the_theme_and_reduced_motion() {
    let css = "
        .a { width: 1px; color: var(--liquid-accent); }
        @media (max-width: 500px) { .a { width: 2px } }
        @media (prefers-color-scheme: dark) { .a { height: 3px } }
        @media (prefers-reduced-motion: reduce) and (min-width: 300px) { .a { top: 4px } }
    ";
    let tree = node("div", "a", json!([]));
    let wide = styled(css, &tree, &Surroundings::default()).unwrap();
    assert_eq!(
        (&at(&wide, &[])["width"], &at(&wide, &[])["height"]),
        (&json!(1.0), &Value::Null)
    );
    let theme = [("accent".to_owned(), "#123456".to_owned())].into();
    let around = Surroundings {
        width: 400.0,
        dark: true,
        reduced: true,
        theme,
        ..Surroundings::default()
    };
    let narrow = styled(css, &tree, &around).unwrap();
    let seen = at(&narrow, &[]);
    assert_eq!(
        (&seen["width"], &seen["height"], &seen["top"]),
        (&json!(2.0), &json!(3.0), &json!(4.0))
    );
    assert_eq!(seen["color"], "#123456ff");
}

#[test]
fn anything_unsupported_names_its_line_the_value_and_an_alternative() {
    for case in [
        "a.css:2:3|float|display: flex|.a {\n  float: left;\n}",
        "a.css:1:6|colr|did you mean color|.a { colr: red; }",
        "a.css:1:6|table|display: grid|.a { display: table; }",
        "a.css:1:6|12 needs a unit|12px|.a { width: 12; }",
        "a.css:1:1|@import|import|@import \"b.css\";",
        "a.css:1:1|@container|@media|@container (min-width: 1px) { .a { top: 0 } }",
        "a.css:1:1|:has|:focus-within|.a:has(p) { top: 0 }",
        "a.css:1:8|--nope|not defined|       .a { color: var(--nope); }",
        "a.css:1:6|internet|App's own files|.a { background: url(https://example.com/x.png); }",
        "a.css:1:6|internet|App's own files|.a { background-image: url(data:image/png;base64,AAAA); }",
        "a.css:1:14|internet|App's own files|@font-face { font-family: x; src: url(//example.com/x.ttf); }",
        "a.css:1:6|@keyframes|named spin|.a { animation: spin 1s; }",
        "a.css:1:6|blur|200|.a { filter: blur(5000px); }",
        "a.css:1:6|grid|500|.a { grid-template-columns: repeat(100000, 1fr); }",
        "a.css:1:6|quoted|content|.a { content: counter(x); }",
    ] {
        let parts: Vec<&str> = case.splitn(4, '|').collect();
        let seen = refused(parts[3]);
        for part in &parts[1..3] {
            assert!(
                seen.to_lowercase().contains(&part.to_lowercase()),
                "{case}\n{seen}"
            );
        }
        assert!(
            seen.contains(parts[0].rsplit_once(':').unwrap().0),
            "{case}\n{seen}"
        );
    }
}

#[test]
fn hostile_stylesheets_end_at_a_limit() {
    let nested = "@media (min-width: 1px) {".repeat(MAX_CSS_NESTING + 2);
    assert!(refused(&nested).contains("deeper"));
    assert!(refused(&format!(".a {{ width: {}", "calc(".repeat(100_000))).contains("deeper"));
    assert!(refused(&".a { top: 0 }".repeat(MAX_CSS_RULES + 1)).contains("rules"));
    let mut bomb = String::from(":root { --v0: 1px;");
    for level in 1..40 {
        bomb.push_str(&format!(
            "--v{level}: var(--v{}) var(--v{});",
            level - 1,
            level - 1
        ));
    }
    bomb.push_str("} .a { padding: var(--v39); }");
    assert!(
        refused(&bomb).contains("var() expands"),
        "{}",
        refused(&bomb)
    );
    assert!(refused(".a { --x: var(--y); --y: var(--x); }").contains("itself"));
}

#[test]
fn keyframes_transitions_and_paint_reach_flutter_as_plain_values() {
    let css = "
        @keyframes rise { from { transform: translateY(10px) } 50% { opacity: .5; animation-timing-function: linear } to { transform: none } }
        .a { animation: rise 2s ease-in 1s infinite alternate; transition: transform .2s, color 300ms linear;
             background: radial-gradient(circle at 30% 20%, #fff, transparent 60%), linear-gradient(45deg, red, blue 40px) no-repeat, #102030;
             box-shadow: 0 1px 2px rgb(0 0 0 / .5), inset 0 0 0 1px white; transform: perspective(500px) rotateY(20deg); }
    ";
    let made = styled(css, &node("div", "a", json!([])), &Surroundings::default()).unwrap();
    let seen = at(&made, &[]);
    assert_eq!(
        seen["animation-frames"][0][0],
        json!([0.0, {"transform": [["translate", 0, 10.0, 0]]}, null])
    );
    assert_eq!(seen["animation-frames"][0][1][2], json!(["cb", 0, 0, 1, 1]));
    assert_eq!(seen["animation-iteration-count"], json!([-1]));
    assert_eq!(
        seen["transition-property"],
        json!([["transform"], ["color"]])
    );
    assert_eq!(seen["background-color"], "#102030ff");
    assert_eq!(seen["background-image"][0]["g"], "radial");
    assert_eq!(
        seen["background-repeat"][1],
        json!(["no-repeat", "no-repeat"])
    );
    assert_eq!(
        seen["box-shadow"][1],
        json!([0.0, 0.0, 0.0, 1.0, "#ffffffff", true])
    );
}

#[test]
fn colours_inline_styles_and_files_are_checked() {
    assert_eq!(colour("rgb(255 0 0 / 50%)"), Some(0x80ff_0000));
    assert_eq!(colour("hsl(120, 100%, 25%)"), Some(0xff00_8000));
    assert_eq!(colour("oklch(100% 0 0)"), Some(0xffff_ffff));
    assert_eq!(colour("nonsense"), None);
    assert!(inline("color", "red").is_ok());
    assert!(
        inline("widht", "1px")
            .unwrap_err()
            .contains("did you mean width")
    );
    assert!(
        check_asset("x.png", "bm90IGEgcG5n")
            .unwrap_err()
            .contains("not a readable")
    );
    let drawing =
        parse_svg("<svg viewBox='0 0 2 2'><path d='M0 0' stroke-width='2'/></svg>").unwrap();
    assert_eq!(drawing["children"][0]["props"]["strokeWidth"], "2");
    assert!(
        parse_svg("<svg><script/></svg>")
            .unwrap_err()
            .contains("script")
    );
}

#[test]
fn effects_flutter_cannot_apply_around_a_field_are_refused_at_their_line() {
    let around = Surroundings::default();
    let holds = |inner: Value| node("div", "a", json!([node("p", "", json!([inner]))]));
    for (css, name) in [
        (
            ".a {\n mask-image: linear-gradient(red, transparent) }",
            "mask-image",
        ),
        (".a {\n mix-blend-mode: multiply }", "mix-blend-mode"),
        (".a {\n filter: drop-shadow(0 1px 2px red) }", "drop-shadow"),
    ] {
        assert!(styled(css, &holds(json!("text")), &around).is_ok());
        for held in [
            node("input", "", json!([])),
            node("DateField", "", json!([])),
        ] {
            let error = styled(css, &holds(held), &around).unwrap_err();
            assert!(error.contains("a.css:2:"), "{error}");
            assert!(error.contains(name), "{error}");
        }
        let glass = format!("{css} b {{ backdrop-filter: blur(2px) }}");
        assert!(styled(&glass, &holds(node("b", "", json!([]))), &around).is_err());
    }
    let soft = ".a { filter: blur(2px); opacity: .5; clip-path: circle(40%) }";
    assert!(styled(soft, &holds(node("input", "", json!([]))), &around).is_ok());
}
