mod hostile;
mod written;

use super::{Styles, Surroundings, parse_svg, style};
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
        .a p + p { letter-spacing: 1px; font-variant-ligatures: common-ligatures; }
        html > body { margin: 3px; }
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
    let page = &made["css"]["styles"][made["s"].as_u64().unwrap() as usize];
    assert_eq!(page["margin-top"], 3.0);
    let second = at(&made, &[2]);
    let joined = second["font-features"].to_string();
    assert!(!joined.contains("[\"liga\",1]"), "{joined}");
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
        assert_eq!(made["css"]["fonts"][4]["file"], "a.ttf");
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

#[test]
fn vertical_writing_turns_flow_sides_and_refuses_what_cannot_stand() {
    assert!(refused("div { text-emphasis-position: under left }").contains("default position"));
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
