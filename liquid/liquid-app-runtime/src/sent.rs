use serde_json::{Map, Value, json};
use std::{collections::HashMap, mem::take, sync::Arc};

const SPARE_STYLES: usize = 256;
const STYLED: [&str; 4] = ["s", "f", "ph", "bd"];

#[derive(Default)]
pub struct SentTree {
    turn: u64,
    styles: HashMap<String, usize>,
    last: Option<(Arc<Value>, Vec<usize>)>,
}

impl SentTree {
    pub fn text(&mut self, sent: &Arc<Value>) -> String {
        if sent["type"] != "frame" {
            return self.tree(sent, sent).to_string();
        }
        if !sent["tree"].is_object() {
            return sent.to_string();
        }
        let tree = self.tree(sent, &sent["tree"]);
        let mut frame = shallow(sent, "tree");
        frame.insert("tree".into(), tree);
        Value::Object(frame).to_string()
    }

    fn tree(&mut self, sent: &Arc<Value>, tree: &Value) -> Value {
        let given = tree["css"]["styles"].as_array();
        let given = given.map(Vec::as_slice).unwrap_or_default();
        if self.styles.len() > given.len() * 2 + SPARE_STYLES {
            self.last = None;
        }
        let last = self.last.take();
        if last.is_none() {
            self.styles.clear();
        }
        let mut more = Vec::new();
        let places: Vec<usize> = (given.iter())
            .map(|style| {
                let next = self.styles.len();
                let place = *self.styles.entry(style.to_string()).or_insert(next);
                if place == next {
                    more.push(style.clone());
                }
                place
            })
            .collect();
        let mut css = shallow(&tree["css"], "styles");
        css.insert("styles".into(), Value::Array(more));
        self.turn += 1;
        let made = match &last {
            None => whole(tree, &places),
            Some((old, held)) => {
                let old = if old["type"] == "frame" {
                    &old["tree"]
                } else {
                    &**old
                };
                let pictures = tree["css"].get("pictures");
                let same_pictures = pictures.is_some() && pictures == old["css"].get("pictures");
                if same_pictures {
                    css.remove("pictures");
                }
                let pair = Pair {
                    old: held,
                    next: &places,
                };
                let root = pair.changed(old, tree);
                json!({"since": self.turn - 1, "pictures": same_pictures, "root": root})
            }
        };
        self.last = Some((sent.clone(), places));
        let mut made = made;
        made["css"] = Value::Object(css);
        made["sent"] = json!(self.turn);
        made
    }
}

fn shallow(from: &Value, without: &str) -> Map<String, Value> {
    let fields = from.as_object().into_iter().flatten();
    let fields = fields.filter(|(name, _)| *name != without);
    fields
        .map(|(name, value)| (name.clone(), value.clone()))
        .collect()
}

fn moved(value: &mut Value, places: &[usize]) {
    let place = value.as_u64().and_then(|at| places.get(at as usize));
    if let Some(place) = place {
        *value = json!(place);
    }
}

fn own(node: &Value, places: &[usize]) -> Map<String, Value> {
    let fields = node.as_object().into_iter().flatten();
    let fields = fields.filter(|(name, _)| !matches!(name.as_str(), "children" | "css"));
    let mut made: Map<String, Value> = fields
        .map(|(name, value)| (name.clone(), value.clone()))
        .collect();
    for name in STYLED {
        if let Some(style) = made.get_mut(name) {
            moved(style, places);
        }
    }
    if let Some(marker) = made.get_mut("mk") {
        moved(&mut marker[0], places);
    }
    let steps = made.get_mut("mv").and_then(|glide| glide[1].as_array_mut());
    for step in steps.into_iter().flatten() {
        moved(step, places);
    }
    made
}

fn inside(node: &Value) -> &[Value] {
    let children = node["children"].as_array();
    children.map(Vec::as_slice).unwrap_or_default()
}

fn whole(node: &Value, places: &[usize]) -> Value {
    if !node.is_object() {
        return node.clone();
    }
    let mut made = own(node, places);
    if node.get("children").is_some() {
        let children = inside(node).iter().map(|child| whole(child, places));
        made.insert("children".into(), children.collect());
    }
    Value::Object(made)
}

type Name<'n> = (&'n str, Option<&'n str>, usize);

fn names(children: &[Value]) -> impl Iterator<Item = Option<Name<'_>>> {
    let mut counts = HashMap::new();
    children.iter().map(move |child| {
        let kind = child["type"].as_str()?;
        let key = child["props"]["key"].as_str();
        let count = counts.entry((kind, key)).or_insert(0);
        *count += 1;
        Some((kind, key, *count))
    })
}

struct Pair<'p> {
    old: &'p [usize],
    next: &'p [usize],
}

impl Pair<'_> {
    fn alike(&self, old: &Value, next: &Value) -> bool {
        let (Some(one), Some(other)) = (old.as_object(), next.as_object()) else {
            return false;
        };
        let count = |node: &Map<String, Value>| node.len() - usize::from(node.contains_key("css"));
        let style = |old: &Value, next: &Value| {
            let place = |at: &Value, places: &[usize]| {
                at.as_u64().and_then(|at| places.get(at as usize).copied())
            };
            old == next && old.is_null() || place(old, self.old) == place(next, self.next)
        };
        count(one) == count(other)
            && next.get("mv").is_none()
            && next.get("bd").is_none()
            && one
                .iter()
                .all(|(name, held)| match (name.as_str(), other.get(name)) {
                    ("css" | "children", _) => true,
                    (_, None) => false,
                    ("mk", Some(now)) => style(&held[0], &now[0]) && held[1] == now[1],
                    (name, Some(now)) if STYLED.contains(&name) => style(held, now),
                    (_, Some(now)) => held == now,
                })
    }

    fn changed(&self, old: &Value, next: &Value) -> Option<Value> {
        let (before, after) = (inside(old), inside(next));
        let mut known: HashMap<Name, usize> = HashMap::with_capacity(before.len());
        for (at, name) in names(before).enumerate() {
            if let Some(name) = name {
                known.insert(name, at);
            }
        }
        let mut children: Vec<Value> = Vec::new();
        let mut run = 0..0;
        let mut same = before.len() == after.len();
        for (at, (child, name)) in after.iter().zip(names(after)).enumerate() {
            let from = name.and_then(|name| known.remove(&name));
            let made = match from {
                None => {
                    same = same && !child.is_object() && before.get(at) == Some(child);
                    whole(child, self.next)
                }
                Some(from) => {
                    same = same && from == at;
                    match self.changed(&before[from], child) {
                        None if run.end == from && !run.is_empty() => {
                            run.end += 1;
                            continue;
                        }
                        None => {
                            close(&mut run, &mut children);
                            run = from..from + 1;
                            continue;
                        }
                        Some(mut made) => {
                            same = false;
                            made["from"] = json!(from);
                            made
                        }
                    }
                }
            };
            close(&mut run, &mut children);
            children.push(made);
        }
        close(&mut run, &mut children);
        if same && self.alike(old, next) {
            return None;
        }
        let mut made = own(next, self.next);
        if next.get("children").is_some() {
            made.insert("children".into(), Value::Array(children));
        }
        Some(Value::Object(made))
    }
}

fn close(run: &mut std::ops::Range<usize>, children: &mut Vec<Value>) {
    let run = take(run);
    if !run.is_empty() {
        children.push(json!({"same": [run.start, run.len()]}));
    }
}

#[cfg(test)]
mod tests {
    use super::SentTree;
    use serde_json::{Value, json};
    use std::sync::Arc;

    #[derive(Default)]
    struct Held {
        tree: Value,
        styles: Vec<Value>,
    }

    impl Held {
        fn child(&self, old: &Value, given: &Value, made: &mut Vec<Value>) {
            if let Some([from, count]) = given["same"].as_array().map(Vec::as_slice) {
                let from = from.as_u64().expect("a place") as usize;
                let count = count.as_u64().expect("a count") as usize;
                made.extend_from_slice(
                    &old["children"].as_array().expect("children")[from..from + count],
                );
                return;
            }
            let from = given["from"]
                .as_u64()
                .map(|from| &old["children"][from as usize]);
            made.push(match from {
                Some(old) => self.node(old, given),
                None => given.clone(),
            });
        }

        fn node(&self, old: &Value, given: &Value) -> Value {
            let mut node = given.clone();
            node.as_object_mut().expect("a node").remove("from");
            if let Some(children) = given["children"].as_array() {
                let mut made = Vec::new();
                for child in children {
                    self.child(old, child, &mut made);
                }
                node["children"] = json!(made);
            }
            node
        }

        fn take(&mut self, given: &Value) -> Value {
            let whole = given.get("since").is_none();
            if whole {
                self.styles.clear();
            }
            let more = given["css"]["styles"].as_array().expect("styles");
            self.styles.extend(more.iter().cloned());
            let mut tree = match given.get("root") {
                _ if whole => given.clone(),
                Some(Value::Null) => self.tree.clone(),
                Some(root) => self.node(&self.tree, root),
                None => panic!("no root"),
            };
            let mut css = given["css"].clone();
            if given["pictures"] == true {
                css["pictures"] = self.tree["css"]["pictures"].clone();
            }
            css["styles"] = json!([]);
            tree["css"] = css;
            tree.as_object_mut().expect("a tree").remove("sent");
            self.tree = tree;
            shown(&self.tree, &self.styles)
        }
    }

    fn shown(node: &Value, styles: &[Value]) -> Value {
        let mut made = node.clone();
        let look = |at: &Value| {
            at.as_u64()
                .map_or(Value::Null, |at| styles[at as usize].clone())
        };
        for name in super::STYLED {
            if let Some(style) = made.get_mut(name) {
                *style = look(style);
            }
        }
        if let Some(marker) = made.get_mut("mk") {
            marker[0] = look(&marker[0]);
        }
        if let Some(steps) = made.get_mut("mv") {
            let steps = steps[1].as_array_mut().expect("steps");
            steps.iter_mut().for_each(|step| *step = look(step));
        }
        if let Some(children) = made.get_mut("children").and_then(Value::as_array_mut) {
            for child in children.iter_mut().filter(|child| child.is_object()) {
                *child = shown(child, styles);
            }
        }
        if let Some(css) = made.get_mut("css") {
            css["styles"] = json!([]);
        }
        made
    }

    struct Chance(u64);

    impl Chance {
        fn below(&mut self, most: usize) -> usize {
            self.0 = self
                .0
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            ((self.0 >> 33) as usize) % most
        }

        fn node(&mut self, depth: usize, styles: usize) -> Value {
            let kind = ["div", "p", "li"][self.below(3)];
            let count = if depth == 0 { 0 } else { self.below(5) };
            let children: Vec<Value> = (0..count)
                .map(|_| match self.below(4) {
                    0 => json!(format!("word {}", self.below(3))),
                    _ => self.node(depth - 1, styles),
                })
                .collect();
            let mut node = json!({"type": kind, "id": self.below(9), "s": self.below(styles), "props": {}, "children": children});
            match self.below(12) {
                0..=2 => node["props"]["key"] = json!(format!("/.{}", self.below(4))),
                3 => node["mk"] = json!([self.below(styles), "1."]),
                4 => node["f"] = json!(self.below(styles)),
                5 => node["mv"] = json!([[0, 1], [self.below(styles)], []]),
                6 => node["bd"] = json!(self.below(styles)),
                _ => {}
            }
            node
        }

        fn change(&mut self, node: &mut Value, depth: usize, styles: usize) {
            let count = node["children"].as_array().map_or(0, Vec::len);
            if depth > 0 && count > 0 && self.below(5) > 0 {
                let at = self.below(count);
                if node["children"][at].is_object() {
                    return self.change(&mut node["children"][at], depth - 1, styles);
                }
            }
            match self.below(5) {
                0 => node["s"] = json!(self.below(styles)),
                1 => node["props"]["title"] = json!(self.below(3)),
                kind => {
                    let made = self.node(depth.saturating_sub(1), styles);
                    let at = self.below(count + 1);
                    let children = node["children"].as_array_mut().expect("children");
                    match kind {
                        2 if at < count => drop(children.remove(at)),
                        3 if at < count => {
                            let moved = children.remove(at);
                            children.push(moved);
                        }
                        _ => children.insert(at, made),
                    }
                }
            }
        }
    }

    #[test]
    fn what_is_sent_makes_the_same_tree_again_after_any_change() {
        let mut chance = Chance(5);
        for _ in 0..60 {
            let (mut sent, mut held) = (SentTree::default(), Held::default());
            let mut count = 1 + chance.below(12);
            let mut tree = chance.node(4, count);
            for turn in 0..40 {
                match chance.below(8) {
                    0 => tree = chance.node(4, count),
                    1 => count += chance.below(80),
                    2 => {}
                    _ => chance.change(&mut tree, 4, count),
                }
                let shift = chance.below(3);
                let styles: Vec<Value> = (0..count)
                    .map(|at| json!({"order": (at + shift) % count, "display": "block"}))
                    .collect();
                let mut whole = tree.clone();
                whole["css"] = json!({"styles": styles, "version": turn});
                if chance.below(3) > 0 {
                    whole["css"]["pictures"] = json!({"a.svg": chance.below(2)});
                }
                let want = shown(&whole, &styles);
                let framed = chance.below(4) == 0;
                let given = match framed {
                    true => json!({"type": "frame", "tree": whole, "css": {"timers": []}}),
                    false => whole,
                };
                let text = sent.text(&Arc::new(given));
                let mut got: Value = serde_json::from_str(&text).expect("JSON");
                if framed {
                    assert_eq!(got["type"], "frame");
                    got = got["tree"].take();
                }
                assert_eq!(held.take(&got), want, "{text}");
            }
        }
    }

    #[test]
    fn one_changed_field_sends_its_own_way_down_and_nothing_else() {
        let row = |at: usize, value: &str| {
            json!({"type": "tr", "id": at, "s": 1, "props": {"key": format!("/.{}", at % 499)}, "children": [
                {"type": "input", "id": null, "s": 0, "props": {"value": value}, "children": []}, "words"]})
        };
        let table = |value: &str| {
            let rows: Vec<Value> = (0..500)
                .map(|at| row(at, if at == 250 { value } else { "" }))
                .collect();
            Arc::new(
                json!({"type": "table", "id": 0, "s": 0, "props": {}, "children": rows,
                "css": {"styles": [{"color": "red"}, {"color": "blue"}]}}),
            )
        };
        let mut sent = SentTree::default();
        let first = sent.text(&table("a")).len();
        let next = sent.text(&table("b"));
        assert!(first > 50_000 && next.len() < 600, "{first}, {next}");
        for part in [
            r#"{"same":[0,250]}"#,
            r#"{"same":[251,249]}"#,
            r#""value":"b""#,
        ] {
            assert!(next.contains(part), "{next}");
        }
        assert!(sent.text(&table("b")).contains(r#""root":null"#));
    }

    #[test]
    fn a_frame_without_a_tree_goes_out_as_it_is() {
        let frame = Arc::new(json!({"type": "frame", "canvas": 0, "draw": [], "tree": null}));
        assert_eq!(SentTree::default().text(&frame), frame.to_string());
    }
}
