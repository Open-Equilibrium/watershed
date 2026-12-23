use serde_json::{Map, Value as Json, json};

const SIDES: [&str; 4] = ["margin-top", "margin-right", "margin-bottom", "margin-left"];
const WIDTHS: [(&str, &str); 3] = [
    ("width", "auto"),
    ("min-width", "auto"),
    ("max-width", "none"),
];
const HEIGHTS: [&str; 3] = ["height", "min-height", "max-height"];
const MOVED: [&str; 10] = [
    "margin-", "padding-", "border-", "flex-", "grid-", "align-", "justify-", "column-", "row-",
    "aspect-",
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

fn shares(value: &Json) -> bool {
    value
        .as_array()
        .is_some_and(|both| both.get(1).is_some_and(|share| *share != json!(0.0)))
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

pub fn part(tree: &mut Json) {
    let Some(index) = tree["s"].as_u64().map(|index| index as usize) else {
        return;
    };
    let Some(style) = tree["css"]["styles"][index].as_object().cloned() else {
        return;
    };
    if !stands_apart(&style) {
        return;
    }
    let (mut page, mut body) = (Map::new(), Map::new());
    for (name, value) in style {
        if !starts(&name, &HELD) {
            body.insert(name.clone(), value.clone());
        }
        if !moves(&name) || HEIGHTS.contains(&name.as_str()) && shares(&value) {
            page.insert(name, value);
        }
    }
    page.insert("display".to_owned(), json!("block"));
    body.entry("display").or_insert(json!("block"));
    let Some(styles) = tree["css"]["styles"].as_array_mut() else {
        return;
    };
    let next = styles.len();
    styles.extend([Json::Object(page), Json::Object(body)]);
    let children = tree["children"].take();
    tree["children"] = json!([{"type": "body", "s": next + 1, "props": {}, "children": children}]);
    tree["s"] = json!(next);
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
            "display": "flex", "margin-left": 12.0, "height": [0.0, 100.0], "min-height": 90.0,
            "background-color": "#ffffffff", "color": "#000000ff",
        }));
        let styles = &made["css"]["styles"];
        assert_eq!(
            styles[1],
            json!({"display": "block", "height": [0.0, 100.0], "background-color": "#ffffffff", "color": "#000000ff"})
        );
        assert_eq!(
            styles[2],
            json!({"display": "flex", "margin-left": 12.0, "height": [0.0, 100.0], "min-height": 90.0, "color": "#000000ff"})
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
}
