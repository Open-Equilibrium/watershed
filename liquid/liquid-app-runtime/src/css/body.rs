use super::cascade::Pass;
use super::computed::Computed;
use super::elements::Guise;
use crate::AppError;
use serde_json::{Map, Value as Json, json};
use std::collections::BTreeMap;

const SIDES: [&str; 4] = ["margin-top", "margin-right", "margin-bottom", "margin-left"];
const WIDTHS: [(&str, &str); 3] = [
    ("width", "auto"),
    ("min-width", "auto"),
    ("max-width", "none"),
];
const HEIGHTS: [&str; 3] = ["height", "min-height", "max-height"];
const MOVED: [&str; 12] = [
    "margin-",
    "padding-",
    "border-",
    "flex-",
    "grid-",
    "align-",
    "justify-",
    "column-",
    "row-",
    "aspect-",
    "box-shadow",
    "outline",
];
const PLACED: [&str; 10] = [
    "display",
    "box-sizing",
    "position",
    "top",
    "right",
    "bottom",
    "left",
    "width",
    "min-width",
    "max-width",
];
const HELD: [&str; 16] = [
    "animation",
    "contain",
    "background-",
    "overflow-",
    "scroll",
    "text-decoration",
    "mask-",
    "opacity",
    "transform",
    "translate",
    "rotate",
    "scale",
    "filter",
    "backdrop-filter",
    "mix-blend-mode",
    "clip-path",
];

fn starts(name: &str, among: &[&str]) -> bool {
    among.iter().any(|start| name.starts_with(start))
}

fn moves(name: &str) -> bool {
    starts(name, &MOVED) || PLACED.contains(&name) || HEIGHTS.contains(&name)
}

fn stands_apart(style: &Map<String, Json>) -> bool {
    let set = |name: &str, usual: &str| {
        style
            .get(name)
            .is_some_and(|value| value != usual && value.as_f64() != Some(0.0))
    };
    SIDES.iter().any(|name| set(name, "auto"))
        || WIDTHS.iter().any(|(name, usual)| set(name, usual))
}

impl Pass<'_, '_> {
    pub fn heights(&mut self, html: &Computed) -> Result<Json, AppError> {
        let held = |computed: &Computed| {
            let held = HEIGHTS
                .iter()
                .filter_map(|name| Some((*name, computed.values.get(name)?.clone())));
            json!(held.collect::<BTreeMap<_, _>>())
        };
        self.elements.guise.set(Guise::Body);
        let body = self.computed(0, None, html);
        self.elements.guise.set(Guise::Both);
        Ok(json!([held(html), held(&*body?)]))
    }
}

fn split(style: &Map<String, Json>, heights: &Json) -> [Json; 2] {
    let (mut page, mut body) = (Map::new(), Map::new());
    for (name, value) in style {
        if !starts(name, &HELD) {
            body.insert(name.clone(), value.clone());
        }
        if !moves(name) {
            page.insert(name.clone(), value.clone());
        }
    }
    if let [html, own] = [&heights[0], &heights[1]].map(Json::as_object)
        && let (Some(html), Some(own)) = (html, own)
    {
        for name in HEIGHTS {
            body.remove(name);
        }
        page.extend(html.clone());
        body.extend(own.clone());
    }
    page.insert("display".to_owned(), json!("block"));
    body.entry("display").or_insert(json!("block"));
    [Json::Object(page), Json::Object(body)]
}

pub fn part(tree: &mut Json) {
    let heights = tree.as_object_mut().and_then(|tree| tree.remove("heights"));
    let heights = heights.unwrap_or_default();
    let steps = tree["mv"][1].as_array().into_iter().flatten();
    let looks: Vec<_> = std::iter::once(&tree["s"])
        .chain(steps)
        .filter_map(Json::as_u64)
        .collect();
    let Some(styles) = tree["css"]["styles"].as_array_mut() else {
        return;
    };
    let parted: Vec<_> = looks
        .iter()
        .filter_map(|look| styles.get(*look as usize)?.as_object())
        .map(|style| (stands_apart(style), split(style, &heights)))
        .collect();
    if parted.len() < looks.len() || !parted.iter().any(|(apart, _)| *apart) {
        return;
    }
    let mut known = BTreeMap::new();
    let mut ids = [Vec::new(), Vec::new()];
    for (look, (_, pair)) in looks.iter().zip(parted) {
        let next = styles.len();
        if *known.entry(*look).or_insert(next) == next {
            styles.extend(pair);
        }
        ids[0].push(known[look]);
        ids[1].push(known[look] + 1);
    }
    let mut body = json!({"type": "body", "s": ids[1][0], "props": {}});
    tree["s"] = json!(ids[0][0]);
    let mut moves = tree["mv"].take();
    if moves.is_array() {
        moves[1] = json!(ids[1][1..]);
        body["mv"] = moves.clone();
        moves[1] = json!(ids[0][1..]);
        moves[2] = json!([]);
        tree["mv"] = moves;
    }
    for name in ["children", "f"] {
        body[name] = tree[name].take();
    }
    for node in [&mut *tree, &mut body] {
        let held = node.as_object_mut().into_iter();
        held.for_each(|held| held.retain(|_, value| !value.is_null()));
    }
    tree["children"] = json!([body]);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parted(style: Json) -> Json {
        let mut tree =
            json!({"type": "html", "s": 0, "children": ["kept"], "css": {"styles": [style]}});
        part(&mut tree);
        tree
    }

    #[test]
    fn a_body_with_a_margin_or_a_width_stands_apart_from_the_page() {
        let made = parted(json!({
            "display": "flex", "margin-left": 12.0, "min-height": 90.0, "box-shadow": [[1.0]],
            "outline-width": 2.0, "background-color": "#ffffffff", "color": "#000000ff",
        }));
        let styles = &made["css"]["styles"];
        assert_eq!(
            styles[1],
            json!({"display": "block", "background-color": "#ffffffff", "color": "#000000ff"})
        );
        assert_eq!(
            styles[2],
            json!({
                "display": "flex", "margin-left": 12.0, "min-height": 90.0,
                "box-shadow": [[1.0]], "outline-width": 2.0, "color": "#000000ff",
            })
        );
        assert_eq!(
            (&made["s"], &made["children"][0]["s"]),
            (&json!(1), &json!(2))
        );
        assert_eq!(made["children"][0]["children"], json!(["kept"]));
        for apart in [
            json!({"max-width": 200.0}),
            json!({"margin-top": [0.0, 5.0]}),
        ] {
            assert_eq!(parted(apart)["s"], 1);
        }
    }

    #[test]
    fn a_body_without_a_margin_is_the_page() {
        for whole in [
            json!({"margin-left": 0.0, "width": "auto", "max-width": "none", "padding-top": 9.0}),
            json!({"margin-left": "auto", "display": "grid"}),
        ] {
            assert_eq!(parted(whole)["s"], 0);
        }
    }

    #[test]
    fn the_steps_of_a_moving_body_stand_apart_as_it_does() {
        let look = |size: f64, colour: &str| json!({"max-width": 800.0, "padding-left": size, "background-color": colour});
        let mut tree = json!({
            "type": "html", "s": 0, "children": ["kept"], "f": 3,
            "mv": [[0.0, 0.1, 0.2], [1, 0], [["--w", 0.2]]],
            "css": {"styles": [look(24.0, "#ffffffff"), look(9.0, "#000000ff")]},
        });
        part(&mut tree);
        let styles = &tree["css"]["styles"];
        let body = &tree["children"][0];
        let held = |node: &Json, name: &str| {
            let steps = node["mv"][1].as_array().into_iter().flatten();
            let all = std::iter::once(&node["s"]).chain(steps);
            let all = all.map(|id| styles[id.as_u64().unwrap_or(0) as usize][name].clone());
            json!(all.collect::<Vec<_>>())
        };
        assert_eq!(held(body, "padding-left"), json!([24.0, 9.0, 24.0]));
        assert_eq!(held(body, "background-color"), json!([null, null, null]));
        assert_eq!(held(&tree, "padding-left"), json!([null, null, null]));
        let colours = json!(["#ffffffff", "#000000ff", "#ffffffff"]);
        assert_eq!(held(&tree, "background-color"), colours);
        let ends = (&tree["mv"][2], &body["mv"][2], &body["f"]);
        assert_eq!(ends, (&json!([]), &json!([["--w", 0.2]]), &json!(3)));
        assert_eq!(tree["mv"][0], body["mv"][0]);
    }
}
