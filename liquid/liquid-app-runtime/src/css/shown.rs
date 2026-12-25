use serde_json::{Map, Value as Json, json};
use std::collections::BTreeMap;

type Values = BTreeMap<&'static str, Json>;

const KEPT: [&str; 26] = [
    "font-size-kind",
    "white-space-collapse",
    "text-wrap-mode",
    "font-variant-numeric",
    "font-variant-caps",
    "font-variant-ligatures",
    "font-variant-east-asian",
    "font-kerning",
    "font-feature-settings",
    "counter-reset",
    "counter-increment",
    "counter-set",
    "quotes",
    "content",
    "container-name",
    "container-type",
    "will-change",
    "contain",
    "content-visibility",
    "color-scheme",
    "zoom",
    "-webkit-line-clamp",
    "-webkit-box-orient",
    "-webkit-box-direction",
    "-webkit-box-align",
    "-webkit-box-pack",
];

const FEATURES: &[(&str, &[(&str, i32)])] = &[
    ("tabular-nums", &[("tnum", 1)]),
    ("lining-nums", &[("lnum", 1)]),
    ("oldstyle-nums", &[("onum", 1)]),
    ("proportional-nums", &[("pnum", 1)]),
    ("slashed-zero", &[("zero", 1)]),
    ("ordinal", &[("ordn", 1)]),
    ("diagonal-fractions", &[("frac", 1)]),
    ("stacked-fractions", &[("afrc", 1)]),
    ("small-caps", &[("smcp", 1)]),
    ("all-small-caps", &[("smcp", 1), ("c2sc", 1)]),
    ("petite-caps", &[("pcap", 1)]),
    ("all-petite-caps", &[("pcap", 1), ("c2pc", 1)]),
    ("unicase", &[("unic", 1)]),
    ("titling-caps", &[("titl", 1)]),
    (
        "none",
        &[
            ("liga", 0),
            ("clig", 0),
            ("dlig", 0),
            ("hlig", 0),
            ("calt", 0),
        ],
    ),
    ("common-ligatures", &[("liga", 1), ("clig", 1)]),
    ("no-common-ligatures", &[("liga", 0), ("clig", 0)]),
    ("discretionary-ligatures", &[("dlig", 1)]),
    ("no-discretionary-ligatures", &[("dlig", 0)]),
    ("historical-ligatures", &[("hlig", 1)]),
    ("no-historical-ligatures", &[("hlig", 0)]),
    ("contextual", &[("calt", 1)]),
    ("no-contextual", &[("calt", 0)]),
    ("jis78", &[("jp78", 1)]),
    ("jis83", &[("jp83", 1)]),
    ("jis90", &[("jp90", 1)]),
    ("jis04", &[("jp04", 1)]),
    ("simplified", &[("smpl", 1)]),
    ("traditional", &[("trad", 1)]),
    ("full-width", &[("fwid", 1)]),
    ("proportional-width", &[("pwid", 1)]),
    ("ruby", &[("ruby", 1)]),
];

fn word<'v>(values: &'v Values, name: &str) -> &'v str {
    values.get(name).and_then(Json::as_str).unwrap_or("")
}

fn has(values: &Values, name: &str, wanted: &str) -> bool {
    let list = values.get(name).and_then(Json::as_array);
    list.is_some_and(|list| list.iter().any(|word| word == wanted))
}

fn spaced(values: &Values) -> bool {
    let none = |space: &Json| space.as_f64() == Some(0.0) || space.is_string();
    match values.get("letter-spacing") {
        Some(Json::Array(parts)) => !parts.iter().all(none),
        space => space.is_some_and(|space| !none(space)),
    }
}

fn features(values: &Values) -> Vec<Json> {
    let mut list = Vec::new();
    match word(values, "font-kerning") {
        "none" => list.push(json!(["kern", 0])),
        "normal" => list.push(json!(["kern", 1])),
        _ => {}
    }
    for name in [
        "font-variant-ligatures",
        "font-variant-caps",
        "font-variant-numeric",
        "font-variant-east-asian",
    ] {
        let given = match (name, spaced(values)) {
            ("font-variant-ligatures", true) => "none",
            _ => word(values, name),
        };
        for given in given.split(' ') {
            let found = FEATURES.iter().find(|(known, _)| *known == given);
            let tags = found.into_iter().flat_map(|(_, tags)| *tags);
            list.extend(tags.map(|(tag, on)| json!([tag, on])));
        }
    }
    let apart = values.get("letter-spacing");
    if apart.is_some_and(|apart| apart.as_f64() != Some(0.0) && !apart.is_string()) {
        list.extend([json!(["liga", 0]), json!(["clig", 0])]);
    }
    let own = values.get("font-feature-settings").and_then(Json::as_array);
    list.extend(own.into_iter().flatten().cloned());
    list
}

fn upright(values: &Values) -> bool {
    let way = word(values, "-webkit-box-orient");
    matches!(way, "vertical" | "block-axis")
}

pub fn clamp_of(values: &Values) -> Option<&Json> {
    let clamp = values.get("-webkit-line-clamp")?;
    (upright(values) && clamp.is_number()).then_some(clamp)
}

fn legacy(values: &Values, shown: &mut Map<String, Json>) {
    let inline = match word(values, "display") {
        "-webkit-box" => "",
        "-webkit-inline-box" => "inline-",
        _ => return,
    };
    if let Some(clamp) = clamp_of(values) {
        let display = if inline.is_empty() {
            "flow-root"
        } else {
            "inline-block"
        };
        shown.insert("display".into(), json!(display));
        shown.insert("line-clamp".into(), clamp.clone());
        return;
    }
    shown.insert("display".into(), json!(format!("{inline}flex")));
    let way = if upright(values) { "column" } else { "row" };
    let back = word(values, "-webkit-box-direction") == "reverse";
    let way = if back {
        format!("{way}-reverse")
    } else {
        way.to_owned()
    };
    shown.insert("flex-direction".into(), json!(way));
    shown.insert("flex-wrap".into(), json!("nowrap"));
    let side = |name: &str, usual: &str| {
        json!(match word(values, name) {
            "start" => "flex-start",
            "end" => "flex-end",
            "center" => "center",
            "baseline" => "baseline",
            "justify" => "space-between",
            _ => usual,
        })
    };
    shown.insert("align-items".into(), side("-webkit-box-align", "stretch"));
    shown.insert(
        "justify-content".into(),
        side("-webkit-box-pack", "flex-start"),
    );
}

fn scrolled(values: &Values, shown: &mut Map<String, Json>) {
    let sides = ["overflow-x", "overflow-y"];
    let scrolls = |side: &str| !matches!(word(values, side), "" | "visible" | "clip");
    if !sides.iter().any(|side| scrolls(side)) {
        return;
    }
    for side in sides.into_iter().filter(|side| !scrolls(side)) {
        let held = match word(values, side) {
            "clip" => "hidden",
            _ => "auto",
        };
        shown.insert(side.into(), json!(held));
    }
}

pub fn shown(values: &Values, zoom: f64) -> Json {
    let visible = values.iter().filter(|(name, _)| !KEPT.contains(name));
    let mut shown: Map<String, Json> = visible
        .map(|(name, value)| ((*name).to_owned(), value.clone()))
        .collect();
    let nowrap = word(values, "text-wrap-mode") == "nowrap";
    let space = match (word(values, "white-space-collapse"), nowrap) {
        ("preserve", false) => "pre-wrap",
        ("preserve", true) => "pre",
        ("preserve-breaks", false) => "pre-line",
        ("preserve-breaks", true) => "pre-line nowrap",
        (_, true) => "nowrap",
        _ => "",
    };
    if !space.is_empty() {
        shown.insert("white-space".into(), json!(space));
    }
    let features = features(values);
    if !features.is_empty() {
        shown.insert("font-features".into(), json!(features));
    }
    if zoom != 1.0 {
        shown.insert("zoom".into(), json!(zoom));
    }
    legacy(values, &mut shown);
    scrolled(values, &mut shown);
    let contained = ["layout", "paint"]
        .iter()
        .any(|word| has(values, "contain", word))
        || word(values, "content-visibility") == "auto";
    let change = values.get("will-change");
    let changes = |at: usize| change.is_some_and(|change| change[at] == true);
    if has(values, "contain", "layout") || word(values, "content-visibility") == "auto" {
        shown.insert("baseline".into(), json!("none"));
    }
    let holding = ["size", "inline-size"];
    let holding = holding
        .iter()
        .any(|word| has(values, "container-type", word));
    if contained || holding {
        if shown.get("display").is_some_and(|kind| kind == "block") {
            shown.insert("display".into(), json!("flow-root"));
        }
        for tracks in ["grid-template-rows", "grid-template-columns"] {
            if shown.get(tracks).is_some_and(|held| held == "subgrid") {
                shown.remove(tracks);
            }
        }
    }
    if contained || changes(0) {
        shown.insert("isolation".into(), json!("isolate"));
    }
    if contained || changes(1) {
        shown.insert("holds".into(), json!(true));
    }
    if has(values, "contain", "paint") || word(values, "content-visibility") == "auto" {
        for side in ["overflow-x", "overflow-y"] {
            let usual = shown.get(side).is_none_or(|held| held == "visible");
            if usual {
                shown.insert(side.into(), json!("clip"));
            }
        }
    }
    let sized = |word: &str| has(values, "contain", word) || has(values, "container-type", word);
    if sized("size") {
        shown.insert("contain".into(), json!("size"));
    } else if sized("inline-size") {
        shown.insert("contain".into(), json!("inline-size"));
    }
    Json::Object(shown)
}
