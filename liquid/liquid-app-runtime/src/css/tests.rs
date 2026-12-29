mod hostile;
mod written;

use super::{Styles, Surroundings, colour, inline, parse_svg, style};
use crate::{
    AppSource, Asset, FontFacts, MAX_CSS_EFFECTS, MAX_CSS_LAYERS, MAX_CSS_LIST, MAX_CSS_NESTING,
    MAX_CSS_RULES, MAX_CSS_STOPS, MAX_KEYFRAME_STEPS, MAX_VIEW_NODES,
    font::{measure::measured, unpack},
};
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
fn a_reading_stands_only_straight_inside_ruby() {
    let reading = node("rt", "", json!(["b"]));
    let inside = node("ruby", "", json!(["a", reading]));
    let around = Surroundings::default();
    let tree = styled("", &inside, &around).expect("a ruby");
    assert_eq!(at(&tree, &[1])["display"], "ruby-text");
    let error = styled("", &node("p", "", json!([reading])), &around).unwrap_err();
    assert!(error.contains("<ruby>漢字<rt>"), "{error}");
    let error = styled("ruby { display: inline-block; }", &inside, &around).unwrap_err();
    assert!(error.contains("without another display"), "{error}");
}

#[test]
fn anything_unsupported_names_its_line_the_value_and_an_alternative() {
    for case in [
        "a.css:2:3|offset-path|@keyframes|.a {\n  offset-path: circle(9px);\n}",
        "a.css:1:6|math|inline-table|.a { display: math; }",
        "a.css:1:1|@import|@media|@import \"b.css\" print;",
        "a.css:2:1|@import|before|@layer a;\n@import \"b.css\";",
        "a.css:1:1|stylesheet of the App|internet|@import url(https://example.com/a.css);",
        "a.css:1:1|@scope|@scope|@scope (.a) { p { top: 0 } }",
        "a.css:1:6|internet|App's own files|.a { background: url(https://example.com/x.png); }",
        "a.css:1:6|internet|App's own files|.a { background-image: url(data:image/png;base64,AAAA); }",
        "a.css:1:30|internet|App's own files|@font-face { font-family: x; src: url(//example.com/x.ttf); }",
        "a.css:1:14|content|background-image|.a::before { content: url(./x.png); }",
        "a.css:1:6|@keyframes|named spin|.a { animation: spin 1s; }",
        "a.css:1:21|cannot change zoom|scale|@keyframes x { to { zoom: 2 } } .a { animation: x 1s; }",
        "a.css:1:21|cannot change color-scheme|background|@keyframes x { to { color-scheme: dark } } .a { animation: x 1s; }",
        "a.css:1:21|cannot change --turn|rotate|@keyframes x { to { --turn: 1deg } } .a { animation: x 1s; }",
        "a.css:1:6|blur|200|.a { filter: blur(5000px); }",
        "a.css:1:6|grid|500|.a { grid-template-columns: repeat(100000, 1fr); }",
        "a.css:1:6|border-spacing|negative|.a { border-spacing: -1px; }",
        "a.css:1:6|unicode-bidi|plaintext|.a { unicode-bidi: bidi-override; }",
        "a.css:1:6|touch-action|pan-x pan-y|.a { touch-action: pan-x pan-left; }",
        "a.css:1:6|touch-action|pan-x pan-y|.a { touch-action: none pan-y; }",
        "a.css:1:6|list-style-image|li::before|.a { list-style-image: url(./a.png); }",
        "a.css:1:6|list-style|li::before|.a { list-style: url(./a.png) inside; }",
        "a.css:1:6|mask-position-x|-webkit-mask-position-x|.a { mask-position-x: center; }",
        "a.css:1:6|-webkit-box-flex|display: flex|.a { -webkit-box-flex: 1; }",
        "a.css:1:6|transform-box|fill-box|.a { transform-box: stroke-box; }",
    ] {
        let parts: Vec<&str> = case.splitn(4, '|').collect();
        let seen = refused(parts[3]);
        for part in &parts[1..3] {
            assert!(
                seen.to_lowercase().contains(&part.to_lowercase()),
                "{case}\n{seen}"
            );
        }
        assert!(seen.contains(&format!("{}:", parts[0])), "{case}\n{seen}");
    }
}

#[test]
fn spaced_letters_join_no_ligatures() {
    let css = "
        .a { letter-spacing: 1px; font-variant-ligatures: common-ligatures; }
        .a p { letter-spacing: 0; }
    ";
    let tree = node("div", "a", json!([node("p", "", json!(["fi"]))]));
    let made = styled(css, &tree, &Surroundings::default()).unwrap();
    let joins = |path: &[usize]| {
        at(&made, path)["font-features"]
            .as_array()
            .unwrap()
            .contains(&json!(["liga", 1]))
    };
    assert_eq!((joins(&[]), joins(&[0])), (false, true));
}

#[test]
fn touch_action_takes_a_word_or_one_pan_of_each_axis() {
    for (given, kept) in [
        ("auto", "auto"),
        ("Manipulation", "manipulation"),
        ("pan-y pinch-zoom pan-left", "pan-y pinch-zoom pan-left"),
    ] {
        let sheet = format!(".a {{ touch-action: {given}; }}");
        let tree = node("div", "a", json!([node("p", "", json!([]))]));
        let seen = styled(&sheet, &tree, &Surroundings::default()).expect("styled");
        assert_eq!(at(&seen, &[])["touch-action"], kept, "{seen}");
        assert!(at(&seen, &[0])["touch-action"].is_null(), "{seen}");
    }
}

#[test]
fn hostile_stylesheets_end_at_a_limit() {
    let own = |value: &str| format!(".a {{ {value} }}");
    let many = |count: usize, one: &str| vec![one; count].join(",");
    let chain = |levels: usize, one: &dyn Fn(usize) -> String| -> String {
        (1..levels)
            .map(|level| format!("--v{level}: {};", one(level - 1)))
            .collect()
    };
    let doubling = chain(40, &|last| format!("var(--v{last}) var(--v{last})"));
    let chained = chain(MAX_CSS_NESTING + 4, &|last| format!("var(--v{last})"));
    let deeper = "calc(".repeat(MAX_CSS_NESTING - 1) + "1px" + &")".repeat(MAX_CSS_NESTING - 1);
    let step = "50% { top: 0 }".repeat(MAX_KEYFRAME_STEPS + 1);
    for (css, part) in [
        (
            "@media (min-width: 1px) {".repeat(MAX_CSS_NESTING + 2),
            "deeper",
        ),
        (
            format!(".a {{ width: {}", "calc(".repeat(100_000)),
            "deeper",
        ),
        (".a { top: 0 }".repeat(MAX_CSS_RULES + 1), "rules"),
        (format!("@keyframes x {{ {step} }}"), "steps"),
        (
            own(&format!("--v0: 1px; {doubling} top: var(--v39)")),
            "var() expands",
        ),
        (own(&format!("--v0: 1px; {chained}")), "var() nests deeper"),
        (
            own(&format!(
                "--v: {deeper}; width: calc(1px + calc(1px + var(--v)))"
            )),
            "var() nests deeper",
        ),
        (own("--x: var(--y); --y: var(--x);"), "itself"),
        (
            own(&format!("background: {}", many(MAX_CSS_LAYERS + 1, "none"))),
            "layers",
        ),
        (
            own(&format!(
                "background: linear-gradient({})",
                many(MAX_CSS_STOPS + 1, "red")
            )),
            "stops",
        ),
        (own("backdrop-filter: blur(201px)"), "200px"),
        (
            own("grid-template-columns: repeat(auto-fill, 1px 1px) repeat(499, 1px)"),
            "500",
        ),
        (
            own(&format!("grid-template-areas: \"{}\"", "a ".repeat(501))),
            "500",
        ),
        (
            own(&format!(
                "clip-path: polygon({})",
                many(MAX_CSS_LIST + 1, "0 0")
            )),
            "1000",
        ),
        (
            own(&format!(
                "stroke-dasharray: {}",
                many(MAX_CSS_LIST + 1, "1")
            )),
            "1000",
        ),
        (
            own("top: 1px } .a:nth-child(-9223372036854775808n + 1) { top: 0"),
            "nth-child",
        ),
    ] {
        let seen = refused(&css);
        assert!(seen.contains(part), "{part}: {seen}");
    }
}

#[test]
fn an_app_view_spends_bounded_work_on_effects_variables_and_styles() {
    let around = Surroundings::default();
    let blurred = node(
        "div",
        "",
        json!(vec![node("p", "a", json!([])); MAX_CSS_EFFECTS + 1]),
    );
    let error = styled(".a { filter: blur(1px) }", &blurred, &around).unwrap_err();
    assert!(
        error.contains("at most 64 can; put one effect on"),
        "{error}"
    );
    for free in [
        ".a { filter: grayscale(1) sepia(0.5) }",
        "@keyframes dim { to { filter: brightness(0.5) } } .a { animation: dim 1s }",
    ] {
        assert!(styled(free, &blurred, &around).is_ok(), "{free}");
    }
    for costly in [
        "filter: grayscale(1) blur(1px)",
        "filter: invert(1) invert(1) invert(1) invert(1) invert(1)",
        "backdrop-filter: grayscale(1)",
    ] {
        let error = styled(&format!(".a {{ {costly} }}"), &blurred, &around).unwrap_err();
        assert!(error.contains("at most 64 can"), "{costly}: {error}");
    }
    let css = "@keyframes glow { to { filter: blur(1px) } } .a { animation: glow 1s }";
    let error = styled(css, &blurred, &around).unwrap_err();
    assert!(
        error.contains("at most 64 can; put one effect on"),
        "{error}"
    );

    let rows = |value: &dyn Fn(usize) -> String| {
        let row =
            |index| json!({"type": "p", "props": {"style": {"--x": value(index)}}, "children": []});
        node("div", "a", json!((0..1_500).map(row).collect::<Vec<_>>()))
    };
    let variables: String = (0..1_000)
        .map(|index| format!("--v{index}: 1px;"))
        .collect();
    let error = styled(
        &format!(".a {{ {variables} }}"),
        &rows(&|index| index.to_string()),
        &around,
    );
    assert!(error.unwrap_err().contains("steps"));
    let words = "word ".repeat(400);
    let css = format!("p {{ font-family: \"{words}\", var(--x) }}");
    let error = styled(&css, &rows(&|index| format!("f{index}")), &around);
    assert!(
        error
            .unwrap_err()
            .contains("the styles of the App view are over")
    );
}

#[test]
fn what_no_browser_reads_is_left_out_and_named() {
    let left = "colr: red|width: 12|caption-side: left|text-align: -liquid-heading|color: #0|background: linear-gradient(#0, red)|\
        color: nope|color: red blue|color: 3px|padding: auto|padding-top: -1px|border: 1 solid red|border-top-width: 5%|\
        font-size: 14|margin: 0 4|height: 10xp|display: nope|display: 3|z-index: 1.5|order: 5px|opacity: full|flex-grow: -1|\
        orphans: 0|font-variant-numeric: lining-nums oldstyle-nums|color: red !ie|*color: red|color red|color:|src: url(a.ttf)|_height: 1px";
    for one in left.split('|') {
        let css = format!(".a {{\n  color: green; {one}; top: 3px }}");
        let styles = Styles::new(&[("a.css", &css)]).expect(one);
        let [note] = styles.notes.as_slice() else {
            panic!("{one}: {:?}", styles.notes);
        };
        assert!(note.starts_with("a.css:2:17: "), "{one}: {note}");
        let made = styled(&css, &node("div", "a", json!([])), &Surroundings::default()).unwrap();
        let held = at(&made, &[]);
        assert_eq!(
            (&held["color"], &held["top"]),
            (&json!("#008000ff"), &json!(3.0)),
            "{one}"
        );
    }
    let kept = "display: math|visibility: collapse|corner-top-shape: bevel|width: -webkit-min-content|\
        appearance: base-select|rule-color: red|text-transform: math-auto|empty-cells: hide";
    for one in kept.split('|') {
        let css = format!(".a {{ {one} }}");
        let view = node("div", "a", json!([]));
        let error = styled(&css, &view, &Surroundings::default()).expect_err(one);
        assert!(error.contains("a.css:1:6"), "{one}: {error}");
    }
    for fine in [
        "width: 0",
        "color: var(--x, red)",
        "color: InHerit",
        "margin: 0",
        "opacity: 5%",
        "color: -webkit-link",
        "fill: none",
    ] {
        let css = format!(".a {{ {fine} }}");
        assert!(
            Styles::new(&[("a.css", &css)]).unwrap().notes.is_empty(),
            "{fine}"
        );
    }
    let button = node("button", "a", json!([]));
    let css = "div, html { color: red } .a { font: inherit; color: inherit; }";
    let made = styled(css, &button, &Surroundings::default()).unwrap();
    assert_eq!(at(&made, &[])["color"], "#ff0000ff");
    let css = "div { background-color: red }\n.a { --s: 2; background: linear-gradient(red, blue) 0 0 / var(--s), var(--s) }";
    let made = styled(css, &node("div", "a", json!([])), &Surroundings::default()).unwrap();
    assert!(at(&made, &[]).get("background-color").is_none());
    assert!(
        made["css"]["notes"][0]
            .as_str()
            .unwrap()
            .starts_with("a.css:2:")
    );
    let css = "div { top: 1px }\n.a { top: var(--nope); --a: var(--nope); left: var(--a, 5px); color: var(--nope) }";
    let around = node("main", "", json!([node("div", "a", json!([]))]));
    let made = styled(
        &format!("main {{ color: red }} {css}"),
        &around,
        &Surroundings::default(),
    )
    .unwrap();
    let seen = at(&made, &[0]);
    assert!(seen.get("top").is_none());
    assert_eq!(
        (&seen["left"], &seen["color"]),
        (&json!(5.0), &json!("#ff0000ff"))
    );
    let notes = made["css"]["notes"].as_array().unwrap();
    assert_eq!(notes.len(), 3, "{notes:?}");
    for note in notes.iter().filter_map(Value::as_str) {
        assert!(
            note.starts_with("a.css:2:") && note.contains("--nope is not defined"),
            "{note}"
        );
    }
    let rules = format!(".a {{ {} }}", "colr: red; ".repeat(50));
    assert_eq!(
        Styles::new(&[("a.css", &rules)]).unwrap().notes.len(),
        crate::MAX_CSS_NOTES
    );
}

#[test]
fn scrollbar_parts_colour_the_thumb_and_say_what_does_not_show() {
    for (css, colours, notes) in [
        (
            ".a::-webkit-scrollbar-thumb { background: #112233; border-radius: 3px }",
            json!(["#112233ff", "#00000000"]),
            1,
        ),
        (
            ".a::-webkit-scrollbar-thumb { background: red; background-color: var(--x, blue) }",
            json!(["#0000ffff", "#00000000"]),
            1,
        ),
        (
            ".a::-webkit-scrollbar-thumb { background: linear-gradient(red, blue) }",
            Value::Null,
            1,
        ),
        (
            ".a::-webkit-scrollbar-thumb:hover { background: red }",
            Value::Null,
            1,
        ),
        (
            ".a::-webkit-scrollbar-track { background: red }",
            Value::Null,
            1,
        ),
        (
            ".a::-webkit-scrollbar-thumb:vertical { background: red }",
            Value::Null,
            1,
        ),
        (
            ".a::-webkit-scrollbar-thumb { background: red !important; background: blue }",
            json!(["#ff0000ff", "#00000000"]),
            1,
        ),
        (
            ".a::-webkit-scrollbar-thumb { background: red; color: blue !important } .a { scrollbar-color: lime lime }",
            json!(["#00ff00ff", "#00ff00ff"]),
            1,
        ),
        (
            ".a::-webkit-scrollbar { display: none; display: block }",
            Value::Null,
            1,
        ),
        (".a::-webkit-scrollbar { width: 6px }", Value::Null, 1),
        (".a::-webkit-scrollbar { width: 0 }", Value::Null, 0),
    ] {
        let made = styled(css, &node("div", "a", json!([])), &Surroundings::default()).unwrap();
        assert_eq!(at(&made, &[])["scrollbar-color"], colours, "{css}");
        assert_eq!(
            Styles::new(&[("a.css", css)]).unwrap().notes.len(),
            notes,
            "{css}"
        );
    }
}

#[test]
fn a_drawing_gives_the_size_of_its_words_without_a_unit() {
    for size in [json!("34"), json!(34), json!(" 34px ")] {
        let mut text = node("text", "", json!([]));
        text["props"] = json!({"fontSize": size, "letterSpacing": "-1.5"});
        let made = styled("", &text, &Surroundings::default()).unwrap();
        let style = at(&made, &[]);
        assert_eq!(style["font-size"], 34.0, "{size}");
        assert_eq!(style["letter-spacing"], -1.5, "{size}");
    }
}

#[test]
fn hostile_svg_files_are_refused() {
    for (svg, part) in [
        ("<svg a=é></svg>", "quotes"),
        ("<svg a=", "quotes"),
        ("<svg><g", "readable"),
        (
            "<svg><filter id='a'><feComposite operator='arithmetic'/></filter></svg>",
            "arithmetic",
        ),
        ("<svg><use xlink:href='b.svg#a'/></svg>", "same file"),
        (&"<svg>".repeat(40), "too large"),
        (
            &format!("<svg>{}</svg>", "<g/>".repeat(MAX_VIEW_NODES)),
            "too large",
        ),
    ] {
        let seen = parse_svg(svg).unwrap_err();
        assert!(seen.contains(part), "{part}: {seen}");
    }
}

fn with_font(name: &str, bytes: &[u8]) -> AppSource {
    let unpacked = unpack::sfnt(bytes).ok();
    let font = Asset::Font(FontFacts {
        bytes: bytes.len() as u64,
        dropped: Vec::new(),
        measures: unpacked.and_then(|font| measured(&font)),
    });
    AppSource {
        assets: [(name.to_owned(), font)].into(),
        ..AppSource::default()
    }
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
    assert_eq!(colour("rgb(255 0 0 / 50%)", false), Some(0x80ff_0000));
    assert_eq!(colour("hsl(120, 100%, 25%)", false), Some(0xff00_8000));
    assert_eq!(colour("oklch(100% 0 0)", false), Some(0xffff_ffff));
    assert_eq!(colour("nonsense", false), None);
    assert!(inline("color", "red").is_ok());
    assert!(
        inline("widht", "1px")
            .unwrap()
            .is_some_and(|note| note.contains("did you mean width"))
    );
    let drawing =
        parse_svg("<svg viewBox='0 0 2 2'><path d='M0 0' stroke-width='2'/></svg>").unwrap();
    assert_eq!(drawing.0["children"][0]["props"]["strokeWidth"], "2");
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
        let error = styled(css, &holds(node("input", "", json!([]))), &around).unwrap_err();
        assert!(error.contains("a.css:2:"), "{error}");
        assert!(error.contains(name), "{error}");
        let glass = format!("{css} b {{ backdrop-filter: blur(2px) }}");
        assert!(styled(&glass, &holds(node("b", "", json!([]))), &around).is_err());
    }
    let soft = ".a { filter: blur(2px); opacity: .5; clip-path: circle(40%) }";
    assert!(styled(soft, &holds(node("input", "", json!([]))), &around).is_ok());
}

#[test]
fn a_shorthand_sets_inherits_and_resets_every_part_it_stands_for() {
    let css = "
        .a { border: 2px solid red; font: 10px/2 Ahem; list-style: square inside; outline: 1px solid red; outline-offset: 4px; }
        .b { border: inherit; list-style: unset; outline: 3px solid blue; }
        .c { line-height: 7; font: 20px/1.5em Menlo; border: 1px solid; border: initial; }
        .d { font-size: 30px; font: inherit; border-style: inherit; }
        p { margin: 5px; opacity: 0.5; }
        .e { margin: revert; all: revert; width: 2em; }
        .f { all: unset; }
    ";
    let kinds = [
        ("div", "b"),
        ("div", "c"),
        ("div", "d"),
        ("p", "e"),
        ("button", "f"),
    ];
    let inner = kinds.map(|(kind, class)| node(kind, class, json!([])));
    let tree = node("div", "a", json!(inner));
    let made = styled(css, &tree, &Surroundings::default()).unwrap();
    let (b, c, d) = (at(&made, &[0]), at(&made, &[1]), at(&made, &[2]));
    assert_eq!(
        (&b["border-top-style"], &b["border-left-width"]),
        (&json!("solid"), &json!(2.0))
    );
    assert_eq!(
        (&b["list-style-type"], &b["list-style-position"]),
        (&json!("square"), &json!("inside"))
    );
    assert_eq!(
        (&b["outline-width"], &b["outline-offset"]),
        (&json!(3.0), &Value::Null)
    );
    assert_eq!(
        (&c["font-size"], &c["line-height"]),
        (&json!(20.0), &json!({"px": 30.0}))
    );
    assert_eq!(
        (&c["border-top-width"], &c["border-top-style"]),
        (&Value::Null, &Value::Null)
    );
    assert_eq!(
        (&d["font-size"], &d["line-height"]),
        (&json!(10.0), &json!(2.0))
    );
    assert_eq!(
        (&d["border-top-style"], &d["border-top-width"]),
        (&json!("solid"), &Value::Null)
    );
    let (e, f) = (at(&made, &[3]), at(&made, &[4]));
    assert_eq!(
        (&e["margin-top"], &e["opacity"], &e["width"]),
        (&json!(10.0), &Value::Null, &json!(20.0))
    );
    assert_eq!(
        (&f["padding-left"], &f["font-size"]),
        (&Value::Null, &json!(10.0))
    );
    assert!(refused(".a { all: 3px }").contains("inherit"));
}

#[test]
fn a_control_keeps_the_browsers_look_until_its_author_draws_it() {
    let look = |css: &str, tag: &str, kind: &str, dark: bool| {
        let css = format!(".a {{ {css} }}");
        let mut control = node(tag, "a", json!([]));
        control["props"]["type"] = json!(kind);
        let around = Surroundings {
            dark,
            ..Surroundings::default()
        };
        at(&styled(&css, &control, &around).unwrap(), &[]).clone()
    };
    let appearance =
        |css: &str, tag: &str, kind: &str| look(css, tag, kind, false)["appearance"].clone();
    for tag in ["button", "input", "textarea", "select", "progress"] {
        assert_eq!(appearance("color: red; padding: 3px", tag, ""), "auto");
        assert_eq!(appearance("background: red", tag, ""), "styled");
        assert_eq!(appearance("border-width: 1px", tag, ""), "styled");
        assert_eq!(appearance("appearance: none", tag, ""), "none");
        assert_eq!(look("", tag, "", true)["appearance"], "dark");
    }
    assert_eq!(appearance("box-shadow: 0 0 3px red", "input", ""), "styled");
    assert_eq!(appearance("box-shadow: 0 0 3px red", "button", ""), "auto");
    for kind in ["checkbox", "radio", "range"] {
        let drawn = look("background: red; border: 1px solid", "input", kind, false);
        assert_eq!(drawn["appearance"], "auto");
        assert!(drawn.get("background-color").is_none());
        let edge = drawn.get("border-top-width").is_some();
        assert_eq!(edge, kind == "range");
        assert!(!edge || drawn["border-top-color"] == "#00000000");
    }
    let bare = look("appearance: none", "input", "range", true);
    assert_eq!(bare["appearance"], "none dark");
}

#[test]
fn lengths_references_and_stops_reach_the_painter_resolved() {
    let read = |css: &str| {
        let css = format!(".a {{ font-size: 20px; line-height: 2; {css} }}");
        let made = styled(&css, &node("div", "a", json!([])), &Surroundings::default());
        at(&made.unwrap(), &[]).clone()
    };
    assert_eq!(read("vertical-align: 0.5em")["vertical-align"], 10.0);
    assert_eq!(
        read("vertical-align: -25%")["vertical-align"],
        json!([0.0, -25.0])
    );
    assert_eq!(read("vertical-align: super")["vertical-align"], "super");
    let marked = read("marker: url(#tip); marker-mid: none");
    assert_eq!(marked["marker-start"], json!({"id": "tip"}));
    assert_eq!(marked["marker-mid"], "none");
    assert!(refused(".a { marker-end: url(./tip.svg) }").contains("url(#tip)"));
    let thick = read("text-decoration-thickness: from-font")["text-decoration-thickness"].clone();
    assert!(thick.as_f64().unwrap() > 0.0);
    let mixed = read("background: linear-gradient(in oklab, red 10px, blue calc(100% - 10px))");
    let stops = mixed["background-image"][0]["s"].as_array().unwrap();
    assert!((8..=MAX_CSS_STOPS).contains(&stops.len()));
    assert_eq!(stops.last().unwrap()[1], json!([-10.0, 100.0]));
}

#[test]
fn a_packed_font_measures_like_the_font_inside() {
    const HAND: &[u8] = include_bytes!("../../../app/assets/fonts/excalifont.ttf");
    let long = |at: usize| u32::from_be_bytes(HAND[at..at + 4].try_into().unwrap()) as usize;
    let count = usize::from(HAND[5]);
    let shift = 44 + 20 * count - (12 + 16 * count);
    let size = ((HAND.len() + shift) as u32).to_be_bytes();
    let counted = [0, count as u8, 0, 0];
    let mut packed = [&b"wOFF\0\x01\0\0"[..], &size, &counted, &[0; 28]].concat();
    for record in (0..count).map(|index| 12 + 16 * index) {
        let place = (long(record + 8) + shift) as u32;
        let length = &HAND[record + 12..record + 16];
        let sum = &HAND[record + 4..record + 8];
        packed.extend(
            [
                &HAND[record..record + 4],
                &place.to_be_bytes(),
                length,
                length,
                sum,
            ]
            .concat(),
        );
    }
    packed.extend(&HAND[12 + 16 * count..]);

    let height = |bytes: &[u8]| {
        let css = "@font-face { font-family: Hand; src: url(\"./hand.woff\"); } .a { font: 100px Hand; width: 1ch; height: 1ex; }";
        let mut styles = Styles::new(&[("a.css", css)]).unwrap();
        styles.learn(&with_font("hand.woff", bytes)).unwrap();
        let made = style(
            &styles,
            &node("div", "a", json!([])),
            &Surroundings::default(),
        );
        let made = made.unwrap();
        let root = at(&made, &[]).clone();
        (root["width"].clone(), root["height"].clone())
    };
    assert_eq!(height(&packed), height(HAND));
    assert_ne!(height(&packed), height(b"wOFF"));
}

#[test]
fn a_missing_font_file_gives_way_to_the_next_source() {
    let css = "@font-face { font-family: x; src: url(\"./gone.ttf\"), local(\"Arial\"); }";
    let mut styles = Styles::new(&[("a.css", css)]).unwrap();
    styles.learn(&AppSource::default()).unwrap();
    let made = style(
        &styles,
        &node("div", "a", json!([])),
        &Surroundings::default(),
    );
    let font = &made.unwrap()["css"]["fonts"][0];
    assert_eq!(
        (&font["file"], &font["local"][0]),
        (&Value::Null, &json!("arial"))
    );
}

#[test]
fn a_local_font_keeps_the_file_named_after_it() {
    let chosen = |src: &str| {
        let css = format!("@font-face {{ font-family: x; src: {src}; }}");
        let mut styles = Styles::new(&[("a.css", css.as_str())]).unwrap();
        styles.learn(&with_font("a.ttf", b"")).unwrap();
        let made = style(
            &styles,
            &node("div", "a", json!([])),
            &Surroundings::default(),
        );
        let font = &made.unwrap()["css"]["fonts"][0];
        (font["local"][0].clone(), font["file"].clone())
    };
    let both = (json!("klee"), json!("a.ttf"));
    let gone = "local(\"Klee\"), url(\"./gone.ttf\")";
    assert_eq!(chosen("local(\"Klee\"), url(\"./a.ttf\")"), both);
    assert_eq!(chosen(&format!("{gone}, url(\"./a.ttf\")")), both);
    assert_eq!(chosen(gone), (json!("klee"), Value::Null));
    assert_eq!(
        chosen("url(\"./a.ttf\"), local(\"Klee\")"),
        (Value::Null, json!("a.ttf"))
    );
}

#[test]
fn the_declared_values_choose_the_face() {
    let css = "
        @font-face { font-family: Mix; src: url(\"./a.ttf\"); font-weight: 300 500; font-stretch: condensed; }
        @font-face { font-family: Mix; src: url(\"./a.ttf\"); font-weight: 700; font-stretch: condensed; }
        @font-face { font-family: Mix; src: url(\"./a.ttf\"); font-weight: 700; font-stretch: condensed; unicode-range: U+4??; }
        @font-face { font-family: Mix; src: local(\"None\"), url(\"./a.ttf\"); font-weight: 400; font-stretch: condensed; font-style: oblique 10deg 20deg; }
        @font-face { font-family: Mix; src: local(\"Arial Bold\"), url(\"./a.ttf\"); font-stretch: 110% 200%; }
        .a { font: 16px mix, Georgia; }
    ";
    let chosen = |wish: &str| {
        let css = format!("{css} .a {{ {wish} }}");
        let mut styles = Styles::new(&[("a.css", css.as_str())]).unwrap();
        styles.learn(&with_font("a.ttf", b"")).unwrap();
        let tree = node("div", "a", json!([]));
        let made = style(&styles, &tree, &Surroundings::default()).unwrap();
        assert_eq!(
            made["css"]["fonts"][4]["local"],
            json!(["arial", 700, false])
        );
        assert_eq!(made["css"]["fonts"][3]["file"], "a.ttf");
        assert_eq!(made["css"]["fonts"][2]["ranges"], json!([[0x400, 0x4ff]]));
        at(&made, &[])["font-faces"].clone()
    };
    for (wish, faces) in [
        ("", json!([[0], 400.0, 75.0, 0.0, false, false])),
        (
            "font-weight: 550",
            json!([[2, 1], 700.0, 75.0, 0.0, false, false]),
        ),
        (
            "font-weight: 100",
            json!([[0], 300.0, 75.0, 0.0, false, false]),
        ),
        (
            "font-style: italic",
            json!([[3], 400.0, 75.0, 14.0, false, false]),
        ),
        (
            "font-style: italic; font-weight: 800",
            json!([[3], 400.0, 75.0, 14.0, true, false]),
        ),
        (
            "font-stretch: expanded; font-weight: bold; font-style: italic",
            json!([[4], 400.0, 125.0, 0.0, true, true]),
        ),
        (
            "font: italic bold expanded 9px Mix, Georgia; font-synthesis: style",
            json!([[4], 400.0, 125.0, 0.0, false, true]),
        ),
    ] {
        assert_eq!(chosen(wish), json!([faces, "Georgia"]), "{wish}");
    }
    let face = |rule: &str| {
        refused(&format!(
            "@font-face {{ font-family: x; src: url(\"./a.ttf\"); {rule} }}"
        ))
    };
    for (rule, hint) in [
        ("unicode-range: 0-9", "U+0025"),
        ("unicode-range: U+110000", "U+0025"),
        ("size-adjust: -5%", "0% to 1000%"),
        ("font-weight: 5000", "1 to 1000"),
        ("colour: red", "not a part of @font-face"),
    ] {
        assert!(face(rule).contains(hint), "{rule}: {}", face(rule));
    }
    let many = vec!["U+41"; MAX_CSS_LIST + 1].join(",");
    assert!(face(&format!("unicode-range: {many}")).contains("more than"));
}

fn variable_font() -> Vec<u8> {
    let mut font = include_bytes!("../../../app/test/css_conformance/Ahem.ttf").to_vec();
    let axis = [100_u32, 400, 900].map(|value| (value << 16).to_be_bytes());
    let head = [1_u16, 0, 16, 2, 1, 20, 0, 8].map(u16::to_be_bytes);
    let table = [
        head.as_flattened(),
        b"wght",
        axis.as_flattened(),
        &[0, 0, 1, 0],
    ]
    .concat();
    let (start, length) = (font.len() as u32, table.len() as u32);
    let record = font.windows(4).position(|tag| tag == b"gasp").unwrap();
    font[record..record + 4].copy_from_slice(b"fvar");
    font[record + 8..record + 12].copy_from_slice(&start.to_be_bytes());
    font[record + 12..record + 16].copy_from_slice(&length.to_be_bytes());
    font.extend(table);
    font
}

#[test]
fn a_variable_font_without_a_declared_weight_follows_its_axis() {
    let chosen = |rule: &str, weight: u32| {
        let css = format!(
            "@font-face {{ font-family: Vary; src: url(\"./v.ttf\"); {rule} }}
             .a {{ font: {weight} 16px Vary; }}"
        );
        let mut styles = Styles::new(&[("a.css", css.as_str())]).unwrap();
        styles.learn(&with_font("v.ttf", &variable_font())).unwrap();
        let tree = node("div", "a", json!([]));
        let made = style(&styles, &tree, &Surroundings::default()).unwrap();
        at(&made, &[])["font-faces"][0].clone()
    };
    for (rule, weight, used, faked) in [
        ("", 700, 700.0, false),
        ("font-weight: auto", 1000, 900.0, false),
        ("font-weight: 400", 700, 400.0, true),
        ("font-weight: 200 500", 700, 500.0, true),
    ] {
        assert_eq!(
            chosen(rule, weight),
            json!([[0], used, 100.0, 0.0, faked, false]),
            "{rule} {weight}"
        );
    }
}

#[test]
fn a_field_part_is_styled_through_its_field_and_counts_as_no_child() {
    let part =
        |name: &str, children: Value| json!({"type": name, "props": {}, "children": children});
    let swatch = part("::-webkit-color-swatch", json!([]));
    let wrapper = part("::-webkit-color-swatch-wrapper", json!([swatch]));
    let field = json!({"type": "input", "props": {"className": "a", "type": "color"}, "children": [wrapper]});
    let tree = json!({"type": "div", "props": {}, "children": [field, node("p", "b", json!([]))]});
    let css = "
        * { margin-left: 1px; }
        .a::-webkit-color-swatch, p::-webkit-color-swatch-wrapper { margin-left: 2px; }
        .a::-webkit-color-swatch-wrapper { padding: 9px; }
        .a:empty { margin-left: 3px; }
        .b:hover { margin-left: 4px; }
    ";
    let around = Surroundings {
        hover: [3].into(),
        ..Surroundings::default()
    };
    let made = styled(css, &tree, &around).unwrap();
    assert_eq!(at(&made, &[0])["margin-left"], json!(3.0));
    assert_eq!(at(&made, &[0, 0])["margin-left"], Value::Null);
    assert_eq!(at(&made, &[0, 0])["padding-top"], json!(9.0));
    assert_eq!(at(&made, &[0, 0, 0])["margin-left"], json!(2.0));
    assert_eq!(at(&made, &[1])["margin-left"], json!(4.0));
    let shown = &made["children"][0]["children"];
    assert_eq!(
        (&shown[0]["children"][0]["id"], &shown[1]["id"]),
        (&Value::Null, &json!(3))
    );
    for (css, hint) in [
        ("input::-webkit-slider-tick { color: red }", "slider-thumb"),
        (
            "div, p::-webkit-scrollbar { width: 6px }",
            "a rule of its own",
        ),
        (
            "input::-webkit-color-swatch p { color: red }",
            "nothing can follow",
        ),
        (
            "input::-webkit-color-swatch:checked { color: red }",
            "nothing can follow",
        ),
        ("input::-liquid-row { color: red }", "belong to Liquid"),
        ("select:-liquid-list { color: red }", "belong to Liquid"),
    ] {
        assert!(refused(css).contains(hint), "{css}: {}", refused(css));
    }
}

#[test]
fn layers_markers_and_closed_details_reach_flutter_with_their_style() {
    let of = |name: &str, now: Value, children: Value| json!({"type": name, "props": {}, "children": children, "now": now});
    let summary = node("summary", "s", json!(["Sum"]));
    let inside = json!([node("p", "in", json!([])), "text", summary]);
    let shut = of("details", json!({"open": false}), inside.clone());
    let open = of("details", json!({"open": true}), inside);
    let modal = of(
        "dialog",
        json!({"open": true, "modal": 1, "is": "open modal"}),
        json!([]),
    );
    let shown = of("dialog", json!({"open": true, "is": "open"}), json!([]));
    let tree = json!({"type": "div", "props": {}, "children": [shut, open, modal, shown]});
    let css = "
        .s::marker { color: #ff0000; content: '> '; }
        dialog::backdrop { background: #00ff00; }
        details[open] .in { top: 1px; }
    ";
    let made = styled(css, &tree, &Surroundings::default()).unwrap();
    let style = |id: &Value| &made["css"]["styles"][id.as_u64().unwrap() as usize];
    let laid = &made["children"][0]["children"];
    let closed = laid[0]["children"].as_array().unwrap();
    assert_eq!((closed.len(), &closed[1]["off"]), (2, &json!(true)));
    let summary = &closed[0];
    assert_eq!(summary["type"], "summary");
    assert_eq!(at(&made, &[0, 0])["list-style-type"], "disclosure-closed");
    assert_eq!(at(&made, &[1, 0])["list-style-type"], "disclosure-open");
    assert_eq!(summary["mk"][1], "> ");
    assert_eq!(style(&summary["mk"][0])["color"], "#ff0000ff");
    let opened = laid[1]["children"].as_array().unwrap();
    assert_eq!((opened.len(), &opened[1]["off"]), (3, &Value::Null));
    assert_eq!(at(&made, &[1, 1])["top"], json!(1.0));
    let [modal, shown] = [2, 3].map(|index| &laid[index]);
    assert_eq!(style(&modal["bd"])["background-color"], "#00ff00ff");
    assert_eq!(
        (
            at(&made, &[2])["position"].as_str(),
            at(&made, &[3])["position"].as_str()
        ),
        (Some("fixed"), Some("absolute"))
    );
    assert_eq!(shown["bd"], Value::Null);
    let content = refused("details::details-content { height: 0 }");
    assert!(content.contains("<div>"), "{content}");
}

#[test]
fn a_counter_is_written_in_the_digits_of_its_script() {
    let css = "p { counter-reset: a -12 } p::before { content: counter(a, persian) '|' counter(a, thai) '|' counter(a, lower-roman) }";
    let made = styled(css, &node("p", "", json!([])), &Surroundings::default()).unwrap();
    assert!(made.to_string().contains("-۱۲|-๑๒|-12"), "{made}");
}

#[test]
fn the_direction_follows_dir_and_the_first_strong_letter() {
    let said = |dir: &str, children: Value| json!({"type": "p", "props": {"dir": dir}, "children": children});
    let deep = json!([{"type": "bdi", "props": {}, "children": ["\u{5d0}"]}, " 12 one \u{5d0}"]);
    let mut tree = node(
        "div",
        "a",
        json!([
            said("rtl", json!([node("b", "", json!(["one"]))])),
            said("auto", json!(["12 \u{5d0} one"])),
            said("auto", json!(["12 one \u{5d0}"])),
            said("auto", deep),
            {"type": "input", "props": {"dir": "auto", "value": "\u{627} one"}, "children": []},
        ]),
    );
    let made = styled(
        ".a :dir(rtl) { opacity: 0.5 }",
        &tree,
        &Surroundings::default(),
    );
    let made = made.unwrap();
    let back = |path: &[usize]| {
        let style = at(&made, path);
        assert_eq!(style["direction"] == "rtl", style["opacity"] == 0.5);
        style["direction"] == "rtl"
    };
    let found = [&[0][..], &[1], &[2], &[3], &[3, 0], &[4]].map(back);
    assert_eq!(found, [true, true, false, false, true, true]);
    assert_eq!(at(&made, &[0, 0])["opacity"], json!(0.5));

    tree["props"]["dir"] = json!("rtl");
    let made = styled(
        "p { margin-inline-start: 3px; direction: ltr }",
        &tree,
        &Surroundings::default(),
    );
    let made = made.unwrap();
    assert_eq!(at(&made, &[])["direction"], "rtl");
    assert_eq!(at(&made, &[0])["margin-left"], json!(3.0));
}

#[test]
fn vertical_writing_turns_flow_sides_and_refuses_what_cannot_stand() {
    let css = |more: &str| {
        format!(
            ".a {{\n writing-mode: vertical-rl; margin-inline: 1px 2px; margin-block: 3px 4px; inline-size: 50px; min-block-size: 9px; padding-top: 5px; border-start-end-radius: 6px }} {more}"
        )
    };
    let tree = |inner: Value| node("div", "a", json!([inner]));
    let around = Surroundings::default();
    let made = styled(&css(""), &tree(node("p", "", json!(["one"]))), &around).unwrap();
    let root = at(&made, &[]);
    let sides = ["top", "bottom", "right", "left"].map(|side| &root[format!("margin-{side}")]);
    assert_eq!(sides, [1.0, 2.0, 3.0, 4.0].map(|px| json!(px)).each_ref());
    assert_eq!(
        (&root["height"], &root["min-width"]),
        (&json!(50.0), &json!(9.0))
    );
    assert_eq!(root["padding-top"], json!(5.0));
    assert!(
        root["border-bottom-right-radius"].is_array()
            || root["border-bottom-right-radius"].is_number()
    );
    let inner = at(&made, &[0]);
    assert_eq!(inner["writing-mode"], "vertical-rl");
    assert_eq!(
        (&inner["margin-right"], &inner["margin-top"]),
        (&json!(16.0), &Value::Null)
    );

    for (inner, more, hint) in [
        (node("select", "", json!([])), "", "horizontal-tb"),
        (node("li", "", json!(["one"])), "", "list-style: none"),
        (
            node("p", "", json!([])),
            "p { column-count: 2 }",
            "display: grid",
        ),
        (
            node("p", "", json!([])),
            "p { display: table }",
            "display: grid",
        ),
        (
            node("p", "", json!([])),
            "p { writing-mode: vertical-lr }",
            "vertical-rl",
        ),
    ] {
        let error = styled(&css(more), &tree(inner), &around).unwrap_err();
        assert!(error.contains("a.css:") && error.contains(hint), "{error}");
    }
    let range = json!({"type": "input", "props": {"type": "range"}, "children": []});
    let more = "input { writing-mode: vertical-lr }";
    assert!(styled(&css(more), &tree(range), &around).is_ok());
}

#[test]
fn a_rule_finds_the_body_below_the_root() {
    let css = "
        html:not([data-theme='light']) { --ink: green; }
        body { background: red; padding: 1px; margin: 2px; color: red; }
        :root:not([data-theme='light']) body { background: blue; color: var(--ink); }
        html > body { padding: 4px; }
        body body, body :root { margin: 8px; }
    ";
    let made = styled(css, &node("div", "a", json!([])), &Surroundings::default()).unwrap();
    let page = &made["css"]["styles"][made["s"].as_u64().unwrap() as usize];
    let held = ["background-color", "color", "padding-top", "margin-top"].map(|name| &page[name]);
    let blue = json!("#0000ffff");
    let green = json!("#008000ff");
    assert_eq!(held, [&blue, &green, &json!(4.0), &json!(2.0)]);
}

#[test]
fn html_and_body_size_and_colour_apart() {
    let css = "
        :root { font-size: 20px; color: red; padding: 3px; }
        body { font-size: 0.5em; color: blue; line-height: 2rem; }
        .a { width: 1rem; height: 1em; }
    ";
    let made = styled(css, &node("div", "a", json!([])), &Surroundings::default()).unwrap();
    let body = at(&made, &[]).clone();
    let page = &made["css"]["styles"][made["s"].as_u64().unwrap() as usize];
    assert_eq!(
        (&page["font-size"], &page["color"], &page["padding-left"]),
        (&json!(10.0), &json!("#0000ffff"), &json!(3.0))
    );
    assert_eq!(
        (&body["width"], &body["height"]),
        (&json!(20.0), &json!(10.0))
    );
}

#[test]
fn the_short_form_of_an_animation_takes_its_scroll_timeline_back() {
    let moves = "@keyframes a { to { opacity: 0 } }";
    let shown = |rules: &str| {
        let css = format!(
            "{moves} .a {{ animation: a 1s; animation-timeline: scroll(); }} div.a {{ {rules} }}"
        );
        let tree = styled(&css, &node("div", "a", json!([])), &Surroundings::default());
        at(&tree.expect("styles"), &[])["animation-timeline"].clone()
    };
    assert_eq!(
        shown("animation-range: normal normal"),
        json!([["nearest", "block"]])
    );
    assert_eq!(shown("animation: a 2s"), json!(["auto"]));
    let range = |rules: &str| {
        let css = format!("{moves} .a {{ animation: a 1s; {rules} }}");
        let tree = styled(&css, &node("div", "a", json!([])), &Surroundings::default());
        let seen = at(&tree.expect("styles"), &[]).clone();
        json!([
            seen["animation-range-start"][0],
            seen["animation-range-end"][0]
        ])
    };
    assert_eq!(
        range("animation-range: entry"),
        json!([["entry", [0, 0]], ["entry", [0, 100]]])
    );
    assert_eq!(
        range("animation-range: entry 10% cover calc(50% - 20px)"),
        json!([["entry", [0.0, 10.0]], ["cover", [-20.0, 50.0]]])
    );
    assert_eq!(
        range("animation-range: 20px"),
        json!([["cover", 20.0], "normal"])
    );
    assert_eq!(
        range("animation-range: entry; animation: a 1s"),
        json!(["normal", "normal"])
    );
    for invalid in [
        "animation-range: entry 1% exit 2% 3%",
        "animation-range-start: normal normal",
    ] {
        assert_eq!(range(invalid), json!(["normal", "normal"]), "{invalid}");
    }
    assert!(refused(".a { animation-range: middle }").contains("use one of cover"));
    assert!(refused(".a { animation-timeline: view(block 10px) }").contains("animation-range"));
}

#[test]
fn a_property_name_sets_what_it_stands_for_and_an_idle_one_sets_nothing() {
    let css = ".a {
        margin-block-start: 1px; scroll-padding-inline-end: 2px; inset-block-end: 3px;
        border-inline-start: 4px solid; -webkit-margin-after: 5px; -webkit-flex-grow: 6;
        inline-size: 7px; speak: whatever; rule: none;
    }";
    let made = styled(css, &node("div", "a", json!([])), &Surroundings::default()).unwrap();
    for (name, value) in [
        ("margin-top", 1.0),
        ("scroll-padding-right", 2.0),
        ("bottom", 3.0),
        ("border-left-width", 4.0),
        ("margin-bottom", 5.0),
        ("flex-grow", 6.0),
        ("width", 7.0),
    ] {
        assert_eq!(at(&made, &[])[name], json!(value), "{name}");
    }
    let notes = |css: &str| Styles::new(&[("a.css", css)]).unwrap().notes;
    assert_eq!(notes(css), [""; 0]);
    let css = ".a { inset-block-end-x: 3px; -webkit--webkit-order: 3 }";
    assert_eq!(notes(css).len(), 2);
    assert!(refused(".a { rule: 3px }").contains("use borders on the elements"));
}

fn numbered(css: &str, children: Value, list: Value) -> (String, Value) {
    fn read(node: &Value, last: &mut i64, found: &mut Vec<String>) {
        if let Some(by) = node["n"].as_i64() {
            *last += by;
            found.push(last.to_string());
        }
        let mut own = 0;
        let list = ["ol", "ul", "menu"].iter().any(|tag| node["type"] == *tag);
        let last = if list { &mut own } else { last };
        for child in node["children"].as_array().into_iter().flatten() {
            read(child, last, found);
        }
    }
    let page = json!({"type": "ol", "props": list, "children": children});
    let made = styled(css, &page, &Surroundings::default()).unwrap();
    let mut found = Vec::new();
    read(&made, &mut 0, &mut found);
    (found.join(" "), made)
}

#[test]
fn an_item_carries_the_step_to_its_list_item_counter() {
    let css = ".n { display: none } .b { display: block } .c { display: contents }
        .i, .q::before { display: list-item; content: 'x' } .up { counter-increment: list-item 3 }
        .to { counter-set: list-item 7 } .five { counter-reset: list-item 5 }
        input::before { display: list-item; content: 'x' }";
    let item = |class: &str| node("li", class, json!(["x"]));
    let nine = |class: &str| json!({"type": "li", "props": {"className": class, "value": " 9 "}, "children": []});
    let list = |tag: &str| node(tag, "", json!([item(""), item("")]));
    let ends = |inner: Value| json!([item(""), inner, item("")]);
    let summary = node("summary", "", json!(["x"]));
    let details = |open: bool| {
        let children = json!([summary, node("p", "i up to five", json!([item("")]))]);
        json!({"type": "details", "props": {}, "now": {"open": open}, "children": children})
    };
    for (inner, up, down) in [
        (item("n"), "1 2", "2 1"),
        (item("b"), "1 2", "2 1"),
        (list("div"), "1 2 3 4", "4 3 2 1"),
        (list("ul"), "1 1 2 2", "2 1 2 1"),
        (
            node("ol", "c", list("ol")["children"].clone()),
            "1 2 3 4",
            "4 3 2 1",
        ),
        (node("p", "i", json!([])), "1 2 3", "3 2 1"),
        (node("p", "q", json!([])), "1 2 3", "3 2 1"),
        (node("ol", "i", json!([item("")])), "1 1 2 2", "2 1 2 1"),
        (details(false), "1 1 2", "2 2 1"),
        (details(true), "1 1 7 8 2", "2 2 7 8 1"),
        (node("input", "", json!([])), "1 2", "2 1"),
        (item("up"), "1 4 5", "-1 2 1"),
        (node("p", "up", json!([])), "1 5", "-1 1"),
        (item("to"), "1 7 8", "8 7 6"),
        (nine(""), "1 9 10", "10 9 8"),
        (nine("up"), "1 9 10", "6 9 8"),
        (nine("to"), "1 7 8", "8 7 6"),
        (nine("b"), "1 10", "10 8"),
        (item("five"), "1 6 7", "1 6 7"),
        (node("div", "five", json!([item("")])), "1 6 7", "1 6 7"),
    ] {
        let given = ends(inner);
        assert_eq!(numbered(css, given.clone(), json!({})).0, up, "{given}");
        assert_eq!(
            numbered(css, given.clone(), json!({"reversed": true})).0,
            down,
            "{given}"
        );
    }
    let start = |list: Value| numbered(css, ends(item("")), list).0;
    assert_eq!(start(json!({"start": 2.5})), "2 3 4");
    let least = "-2147483647 -2147483646 -2147483645";
    assert_eq!(start(json!({"start": -2147483647})), least);
    let most = "2147483647 2147483646 2147483645";
    assert_eq!(start(json!({"start": 2147483647, "reversed": true})), most);
    assert_eq!(start(json!({"start": "-1", "reversed": true})), "-1 -2 -3");
    assert_eq!(
        start(json!({"start": 9e99})),
        "2147483647 2147483647 2147483647"
    );
    assert_eq!(
        start(json!({"className": "five", "start": 9, "reversed": true})),
        "6 7 8"
    );
    let plain = json!([{"type": "div", "props": {}, "children": [
        node("p", "i", json!([])),
        node("section", "", json!([node("p", "i", json!([]))])),
        node("p", "i", json!([]))]}]);
    assert_eq!(numbered(css, plain, json!({"className": "c"})).0, "1 2 3");
    let css = "ol { counter-reset: h } h2 { counter-reset: h 7 } p { counter-increment: h }
        p::before { content: counters(h, '.') }";
    let nested = json!([node("h2", "", json!([])), node("p", "", json!([]))]);
    let made = numbered(css, nested, json!({})).1.to_string();
    assert!(made.contains(r#""0.8""#), "{made}");
}

#[test]
fn an_item_put_in_first_leaves_the_others_as_they_were() {
    let items = |from: usize| {
        (from..200).map(|key| json!({"type": "li", "props": {"key": key}, "children": ["x"]}))
    };
    for list in [json!({}), json!({"reversed": true}), json!({"start": 7})] {
        let made = |from| std::sync::Arc::new(numbered("", items(from).collect(), list.clone()).1);
        let mut sent = crate::SentTree::default();
        sent.text(&made(1));
        let next = sent.text(&made(0));
        assert!(
            next.contains(r#"{"same":[1,198]}"#) || next.contains(r#"{"same":[0,199]}"#),
            "{next}"
        );
    }
}

#[test]
fn a_child_of_a_box_that_moves_its_visibility_is_told_apart_only_where_it_sets_its_own() {
    let css = "
        @keyframes hide { to { visibility: hidden } } @keyframes fade { to { opacity: 0 } }
        @layer low { .low { visibility: visible } .back { visibility: visible } }
        @layer high { .back { visibility: revert-layer } .out { visibility: visible } }
        @layer top { .out { visibility: revert-layer } }
        .hide { animation: hide 1s; } .fade { animation: fade 1s; }
        .glide { transition: visibility 1s; } .every { transition: all 1s; }
        .other { transition: opacity 1s; } .shown { visibility: visible } .gone { visibility: hidden }
        .first { visibility: initial } .same { visibility: inherit } .unset { visibility: unset }
        .none { visibility: var(--none) } .revert { visibility: revert } .all { all: unset }
        .empty { visibility: revert-layer }
    ";
    let own = ["shown", "gone", "first", "low", "back", "out"];
    let passed = ["", "same", "unset", "none", "revert", "all", "empty"];
    for (outer, around) in [
        ("hide", Some(Value::Null)),
        ("glide", Some(Value::Null)),
        ("every", Some(Value::Null)),
        ("hide shown", Some(json!("visible"))),
        ("hide gone", Some(json!("hidden"))),
        ("fade", None),
        ("other gone", None),
    ] {
        for inner in own.into_iter().chain(passed) {
            let deep = node("i", "", json!(["x"]));
            let tree = node("div", outer, json!([node("p", inner, json!([deep]))]));
            let tree = styled(css, &tree, &Surroundings::default()).unwrap();
            let marks =
                [&[][..], &[0], &[0, 0]].map(|path| at(&tree, path)["own-visibility"] == true);
            let told = own.contains(&inner) && around.is_some();
            assert_eq!(marks, [false, told, false], "{outer} {inner}");
            let Some(around) = &around else { continue };
            let child = at(&tree, &[0]);
            if passed.contains(&inner) {
                assert_eq!(child["visibility"], *around, "{outer} {inner}");
            }
        }
    }
}
