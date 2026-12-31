use serde_json::{Map, Value, json};
use std::{collections::HashMap, mem::take, sync::Arc};

const SPARE_STYLES: usize = 256;
const STYLED: [&str; 4] = ["s", "f", "ph", "bd"];
const OWN: [&str; 9] = [
    "id", "children", "css", "same", "from", "since", "root", "sent", "pictures",
];

#[derive(Default)]
pub struct SentTree {
    turn: u64,
    styles: HashMap<String, usize>,
    last: Option<(Arc<Value>, Told)>,
}

struct Told {
    places: Vec<usize>,
    odd: HashMap<usize, Option<i64>>,
}

fn at(node: &Value) -> usize {
    std::ptr::from_ref(node) as usize
}

impl Told {
    fn number(&mut self, node: &Value, next: &mut i64) {
        if !node.is_object() {
            return;
        }
        let id = node["id"].as_u64().and_then(|id| u32::try_from(id).ok());
        let skipped = id.map(|id| i64::from(id) - *next);
        if skipped != Some(0) {
            self.odd.insert(at(node), skipped);
        }
        *next = id.map_or(*next, |id| i64::from(id) + 1);
        inside(node)
            .iter()
            .for_each(|child| self.number(child, next));
    }
}

impl SentTree {
    pub fn text(&mut self, sent: &Arc<Value>) -> String {
        let framed = sent["type"] == "frame";
        let tree = if framed { &sent["tree"] } else { sent };
        if sent["type"] == "same" || !tree.is_object() {
            return sent.to_string();
        }
        let tree = self.tree(sent, tree);
        if !framed {
            return tree.to_string();
        }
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
        let mut told = Told {
            places,
            odd: HashMap::new(),
        };
        told.number(tree, &mut 0);
        let made = match &last {
            None => whole(tree, &told),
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
                    next: &told,
                };
                let root = pair.changed(old, tree);
                json!({"since": self.turn - 1, "pictures": same_pictures, "root": root})
            }
        };
        self.last = Some((sent.clone(), told));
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
    if let Some(at) = value.as_u64() {
        *value = places
            .get(at as usize)
            .map_or(json!(-1), |place| json!(place));
    }
}

fn own(node: &Value, told: &Told) -> Map<String, Value> {
    let places = &told.places;
    let fields = node.as_object().into_iter().flatten();
    let fields = fields.filter(|(name, _)| !OWN.contains(&name.as_str()));
    let mut made: Map<String, Value> = fields
        .map(|(name, value)| (name.clone(), value.clone()))
        .collect();
    for name in STYLED {
        if let Some(style) = made.get_mut(name) {
            moved(style, places);
        }
    }
    if let Some(marker) = made.get_mut("mk").and_then(|marker| marker.get_mut(0)) {
        moved(marker, places);
    }
    let steps = made
        .get_mut("mv")
        .and_then(|glide| glide.get_mut(1)?.as_array_mut());
    for step in steps.into_iter().flatten() {
        moved(step, places);
    }
    if let Some(skipped) = told.odd.get(&at(node)) {
        made.insert("id".into(), json!(skipped));
    }
    made
}

fn inside(node: &Value) -> &[Value] {
    let children = node["children"].as_array();
    children.map(Vec::as_slice).unwrap_or_default()
}

fn whole(node: &Value, told: &Told) -> Value {
    if !node.is_object() {
        return node.clone();
    }
    let mut made = own(node, told);
    if node.get("children").is_some() {
        let children = inside(node).iter().map(|child| whole(child, told));
        made.insert("children".into(), children.collect());
    }
    Value::Object(made)
}

type Name<'n> = (&'n str, Option<u64>, usize);

fn names(children: &[Value]) -> impl Iterator<Item = Option<Name<'_>>> {
    let mut counts = HashMap::new();
    children.iter().map(move |child| {
        let kind = child["type"].as_str()?;
        let key = child["props"]["key"].as_u64();
        let count = counts.entry((kind, key)).or_insert(0);
        *count += 1;
        Some((kind, key, *count))
    })
}

struct Pair<'p> {
    old: &'p Told,
    next: &'p Told,
}

impl Pair<'_> {
    fn alike(&self, old: &Value, next: &Value) -> bool {
        let (Some(one), Some(other)) = (old.as_object(), next.as_object()) else {
            return false;
        };
        let count = |node: &Map<String, Value>| {
            let apart = ["css", "id"].map(|name| usize::from(node.contains_key(name)));
            node.len() - apart.iter().sum::<usize>()
        };
        let style = |old: &Value, next: &Value| {
            let place = |at: &Value, places: &[usize]| {
                at.as_u64().and_then(|at| places.get(at as usize).copied())
            };
            old == next && old.is_null()
                || place(old, &self.old.places) == place(next, &self.next.places)
        };
        count(one) == count(other)
            && self.old.odd.get(&at(old)) == self.next.odd.get(&at(next))
            && next.get("mv").is_none()
            && next.get("bd").is_none()
            && one
                .iter()
                .all(|(name, held)| match (name.as_str(), other.get(name)) {
                    ("css" | "id", _) => true,
                    (_, None) => false,
                    ("children", _) => true,
                    ("mk", Some(now)) => style(&held[0], &now[0]) && held[1] == now[1],
                    (name, Some(now)) if STYLED.contains(&name) => style(held, now),
                    (_, Some(now)) => held == now,
                })
    }

    fn word<'a>(&self, old: &Value, next: &'a Value) -> Option<(usize, &'a Value)> {
        let (before, after) = (inside(old), inside(next));
        if before.len() != after.len() || next.get("same").is_some() {
            return None;
        }
        let mut change = None;
        for (index, (one, other)) in before.iter().zip(after).enumerate() {
            if !(one.is_string() || one.is_number()) || !(other.is_string() || other.is_number()) {
                return None;
            }
            if one != other && change.replace((index, other)).is_some() {
                return None;
            }
        }
        change.filter(|_| self.alike(old, next))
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
                Some(from) if let Some((index, word)) = self.word(&before[from], child) => {
                    same = false;
                    json!({"same": [from, index, word]})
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
            if let Some([from, index, word]) = given["same"].as_array().map(Vec::as_slice) {
                let mut node = old["children"][from.as_u64().expect("a row") as usize].clone();
                node["children"][index.as_u64().expect("a word") as usize] = word.clone();
                made.push(node);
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

        fn number(node: &mut Value, next: &mut u64) {
            if !node.is_object() {
                return;
            }
            if node.get("id") != Some(&Value::Null) {
                let skipped = node["id"].as_i64().unwrap_or(0);
                let id = next.checked_add_signed(skipped).expect("a number");
                node["id"] = json!(id);
                *next = id + 1;
            }
            let children = node.get_mut("children").and_then(Value::as_array_mut);
            for child in children.into_iter().flatten() {
                Self::number(child, next);
            }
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
            let mut numbered = self.tree.clone();
            Self::number(&mut numbered, &mut 0);
            shown(&numbered, &self.styles)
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
            let mut node = json!({"type": kind, "id": if self.below(9) == 0 { json!(null) } else { json!(self.below(9)) }, "s": self.below(styles), "props": {}, "children": children});
            match self.below(12) {
                0..=2 => node["props"]["key"] = json!(self.below(4)),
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
    fn changing_every_label_sends_no_unchanged_row_properties() {
        let table = |turn: usize| {
            let word = if turn == 1 {
                json!(turn)
            } else {
                json!(turn.to_string())
            };
            let rows: Vec<_> = (0..20)
                .map(|id| {
                    json!({"type": "p", "id": id+1, "s": 0, "props": {"key": id},
                        "children": ["row ", id, " ", word]})
                })
                .collect();
            Arc::new(json!({"type":"main","id":0,"s":0,"children":rows,"css":{"styles":[{}]}}))
        };
        let (mut sent, mut held) = (SentTree::default(), Held::default());
        for turn in 0..3 {
            let tree = table(turn);
            let text = sent.text(&tree);
            let given = serde_json::from_str(&text).expect("JSON");
            assert_eq!(held.take(&given), shown(&tree, &[json!({})]));
            if turn > 0 {
                assert!(!text.contains(r#""key""#) && !text.contains("row "));
            }
        }
    }

    #[test]
    fn one_changed_field_sends_its_own_way_down_and_nothing_else() {
        let row = |at: usize, value: &str| {
            json!({"type": "tr", "id": at, "s": 1, "props": {"key": at % 499}, "children": [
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
    fn a_row_put_in_first_leaves_the_others_as_they_were() {
        let table = |rows: std::ops::Range<usize>| {
            let count = rows.len();
            let rows = rows.enumerate().map(|(at, row)| {
                json!({"type": "tr", "id": at * 3 + 1, "s": 0, "props": {"key": row}, "children": [
                    {"type": "td", "id": at * 3 + 2, "s": 0, "props": {}, "children": ["words"]},
                    {"type": "td", "id": null, "s": 0, "props": {}, "children": []},
                    {"type": "td", "id": at * 3 + 3, "s": 0, "props": {}, "children": []}]})
            });
            Arc::new(
                json!({"type": "table", "id": 0, "s": 0, "props": {"rows": count},
                "children": rows.collect::<Vec<_>>(), "css": {"styles": [{}]}}),
            )
        };
        let mut sent = SentTree::default();
        sent.text(&table(1..200));
        let next = sent.text(&table(0..200));
        assert!(next.contains(r#"{"same":[0,199]}"#), "{next}");
    }

    #[test]
    fn a_worker_cannot_write_the_marks_of_a_change() {
        let marks = json!({"same": [0, 9], "from": 7, "since": 3, "root": {}, "pictures": true});
        let marked = |mut node: Value| {
            let marks = marks.as_object().expect("marks").clone();
            node.as_object_mut().expect("a node").extend(marks);
            node
        };
        let tree = |word: &str| {
            let inner = marked(json!({"type": "p", "s": 0, "props": {}, "children": [word]}));
            let mut tree = marked(json!({"type": "div", "s": 0, "props": {},
                "children": [marks.clone(), inner]}));
            tree["css"] = json!({"styles": [{"color": "red"}]});
            Arc::new(tree)
        };
        let mut sent = SentTree::default();
        let first: Value = serde_json::from_str(&sent.text(&tree("a"))).expect("JSON");
        assert_eq!(
            first,
            json!({"type": "div", "id": null, "s": 0, "props": {}, "sent": 1,
            "css": {"styles": [{"color": "red"}]},
            "children": [{"id": null}, {"type": "p", "id": null, "s": 0, "props": {}, "children": ["a"]}]})
        );
        let next: Value = serde_json::from_str(&sent.text(&tree("b"))).expect("JSON");
        assert_eq!(
            next["root"],
            json!({"type": "div", "id": null, "s": 0, "props": {}, "children": [
            {"id": null}, {"type": "p", "id": null, "s": 0, "props": {}, "from": 1, "children": ["b"]}]})
        );
    }

    #[test]
    fn a_style_a_worker_never_gave_stays_unknown() {
        let tree = |at: usize, colour: &str| {
            Arc::new(json!({"type": "p", "s": at, "props": {}, "children": [],
                "css": {"styles": [{"color": colour}]}}))
        };
        let mut sent = SentTree::default();
        sent.text(&tree(0, "red"));
        sent.text(&tree(0, "blue"));
        let text = sent.text(&tree(1, "blue"));
        let given: Value = serde_json::from_str(&text).expect("JSON");
        assert_eq!(given["root"]["s"], -1);
    }

    #[test]
    fn a_tree_of_any_shape_is_sent_without_a_panic() {
        for odd in [
            json!(null),
            json!(5),
            json!("mk"),
            json!([]),
            json!({}),
            json!([5]),
        ] {
            let mut trees = vec![odd.clone(), json!({"type": "frame", "tree": odd})];
            for name in ["mk", "mv", "bd", "s", "children", "props", "css"] {
                let mut node = json!({"type": "p", "s": 0, "props": {}, "children": []});
                node[name] = odd.clone();
                trees.push(json!({"type": "div", "children": [node.clone()]}));
                trees.push(node);
            }
            for tree in trees {
                let mut sent = SentTree::default();
                let tree = Arc::new(tree);
                sent.text(&tree);
                sent.text(&tree);
                sent.text(&Arc::new(
                    json!({"type": "p", "children": [{"mk": [0, "1."]}]}),
                ));
                sent.text(&tree);
            }
        }
    }

    #[test]
    fn a_field_that_takes_the_place_of_no_children_is_sent() {
        let tree = |inner: Value| {
            Arc::new(json!({"type": "div", "children": [inner], "css": {"styles": []}}))
        };
        let mut sent = SentTree::default();
        sent.text(&tree(json!({"type": "img", "props": {}, "children": []})));
        let next = sent.text(&tree(json!({"type": "img", "props": {}, "d": 1})));
        assert!(next.contains(r#""d":1"#), "{next}");
    }

    #[test]
    fn an_answer_without_a_change_leaves_the_sent_tree_alone() {
        let tree = Arc::new(json!({"type": "p", "children": [], "css": {"styles": []}}));
        let mut sent = SentTree::default();
        sent.text(&tree);
        let same = Arc::new(json!({"type": "same"}));
        assert_eq!(sent.text(&same), same.to_string());
        let next: Value = serde_json::from_str(&sent.text(&tree)).expect("JSON");
        assert_eq!((&next["since"], &next["root"]), (&json!(1), &json!(null)));
    }

    #[test]
    fn a_frame_without_a_tree_goes_out_as_it_is() {
        let frame = Arc::new(json!({"type": "frame", "canvas": 0, "draw": [], "tree": null}));
        assert_eq!(SentTree::default().text(&frame), frame.to_string());
    }
}
