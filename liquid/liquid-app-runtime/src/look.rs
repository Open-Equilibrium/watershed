use crate::{
    AppError, MAX_CSS_EFFECTS, MAX_VIEW_DEPTH, MAX_VIEW_NODES,
    css::{self, Moves, Styles, Surroundings, Work},
    error::{build, limit, run},
    transform::{Modules, stylesheets},
};
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;

#[derive(Default)]
pub struct Look {
    pub styles: Styles,
    pictures: BTreeMap<String, Picture>,
    images: Vec<String>,
}

struct Picture {
    tree: Value,
    nodes: usize,
    depth: usize,
    effects: usize,
}

impl Picture {
    fn new(styles: &Styles, drawing: &Value, work: &mut Work) -> Result<Self, AppError> {
        let (tree, effects) = css::style_alone(styles, drawing, work)?;
        let (nodes, depth) = size(&tree["children"][0]);
        Ok(Self {
            tree,
            nodes,
            depth,
            effects,
        })
    }

    fn inside(&self, first: usize) -> Value {
        let mut tree = self.tree["children"][0].clone();
        stand(&mut tree, first);
        tree
    }
}

fn stand(node: &mut Value, first: usize) {
    if let Some(style) = node["s"].as_u64() {
        node["s"] = json!(style + first as u64);
    }
    if let Some(node) = node.as_object_mut() {
        node.insert("id".into(), Value::Null);
        node.remove("d");
    }
    let children = node["children"].as_array_mut().into_iter().flatten();
    for child in children.filter(|child| child.is_object()) {
        stand(child, first);
    }
}

fn size(node: &Value) -> (usize, usize) {
    let children = node["children"].as_array().into_iter().flatten();
    let children = children.filter(|child| child.is_object()).map(size);
    let (nodes, depth) = children.fold((0, 0), |(nodes, depth), (more, deep)| {
        (nodes + more, depth.max(deep))
    });
    (nodes + 1, depth + 1)
}

fn urls(tree: &Value) -> impl Iterator<Item = &str> {
    let styles = tree["css"]["styles"].as_array().into_iter().flatten();
    let looks = styles.flat_map(|style| {
        let moves = style["animation-frames"].as_array().into_iter().flatten();
        let steps = moves.filter_map(Value::as_array).flatten();
        std::iter::once(style).chain(steps.map(|step| &step[1]))
    });
    let layers = looks.flat_map(|style| {
        let lists = ["background-image", "mask-image", "border-image-source"]
            .map(|name| style[name].as_array());
        lists.into_iter().flatten().flatten()
    });
    layers.filter_map(|layer| layer["url"].as_str())
}

impl Look {
    pub fn new(
        files: &BTreeMap<String, String>,
        modules: &Modules,
        entry: &str,
    ) -> Result<Self, AppError> {
        let sheets = stylesheets(modules, entry)?;
        let sheets: Vec<(&str, &str)> = sheets
            .iter()
            .filter_map(|name| Some((name.as_str(), files.get(name)?.as_str())))
            .collect();
        let mut styles = Styles::new(&sheets)?;
        styles.learn(files)?;
        for (url, place) in &styles.urls {
            if !files.contains_key(url) {
                return Err(build(format!("{place}: the App has no file {url}")));
            }
        }
        let assets = files.iter().filter(|(name, _)| css::is_asset(name));
        let (mut pictures, mut images) = (BTreeMap::new(), Vec::new());
        let (plain, mut work) = (Styles::new(&[])?, Work::default());
        for (name, text) in assets {
            if name.ends_with(".svg") {
                let (drawing, rules) =
                    css::parse_svg(text).map_err(|message| build(format!("{name}: {message}")))?;
                let own = match rules.trim() {
                    "" => None,
                    _ => Some(Styles::for_a_file(name, &rules)?),
                };
                if let Some(own) = &own {
                    styles.notes.extend_from_slice(&own.notes);
                }
                let picture = Picture::new(own.as_ref().unwrap_or(&plain), &drawing, &mut work)?;
                pictures.insert(name.clone(), picture);
            }
            images.push(name.clone());
        }
        Ok(Self {
            styles,
            pictures,
            images,
        })
    }

    pub fn notes(&self) -> &[String] {
        &self.styles.notes
    }

    pub fn styled(&self, tree: &Value, around: &Surroundings) -> Result<Value, AppError> {
        self.moved(tree, around, None)
    }

    pub fn moved(
        &self,
        tree: &Value,
        around: &Surroundings,
        moves: Option<(&mut Moves, f64)>,
    ) -> Result<Value, AppError> {
        let mut tree = css::style_after(&self.styles, tree, around, moves)?;
        css::part_body(&mut tree);
        let (mut used, mut nodes) = (Map::new(), 0);
        for url in urls(&tree) {
            self.file(url)?;
            let Some(picture) = self.pictures.get(url).filter(|_| !used.contains_key(url)) else {
                continue;
            };
            nodes += picture.nodes;
            if nodes > MAX_VIEW_NODES {
                return Err(limit(format!(
                    "the SVG files in url() have more than {MAX_VIEW_NODES} elements"
                )));
            }
            used.insert(url.to_owned(), picture.tree.clone());
        }
        let mut styles = Vec::new();
        let first = tree["css"]["styles"].as_array().map_or(0, Vec::len);
        self.fill(&mut tree, first, &mut styles, &mut BTreeMap::new());
        if let Some(held) = tree["css"]["styles"].as_array_mut() {
            held.extend(styles);
        }
        if !used.is_empty() {
            tree["css"]["pictures"] = Value::Object(used);
        }
        Ok(tree)
    }

    fn fill<'l>(
        &'l self,
        node: &mut Value,
        first: usize,
        styles: &mut Vec<Value>,
        known: &mut BTreeMap<&'l str, usize>,
    ) {
        if node["type"] == "img" {
            let held = node["props"]["src"].as_str();
            let held = held.and_then(|src| self.pictures.get_key_value(src));
            if let Some((name, picture)) = held {
                let at = *known.entry(name).or_insert_with(|| {
                    let at = first + styles.len();
                    let own = picture.tree["css"]["styles"].as_array();
                    styles.extend(own.into_iter().flatten().cloned());
                    at
                });
                node["children"] = json!([picture.inside(at)]);
            }
            return;
        }
        for child in node["children"].as_array_mut().into_iter().flatten() {
            if child.is_object() {
                self.fill(child, first, styles, known);
            }
        }
    }

    pub fn file(&self, src: &str) -> Result<String, AppError> {
        let name = src.trim_start_matches("./");
        if self.images.iter().any(|image| image == name) {
            return Ok(name.to_owned());
        }
        Err(run(format!(
            "the App has no image file {src}; Apps have no internet access, so src names one of the App's own files"
        )))
    }

    pub fn embed(&self, tree: &mut Value) -> Result<(), AppError> {
        let (mut nodes, mut effects) = (0, 0);
        self.name(tree, 1, &mut nodes, &mut effects)
    }

    fn name(
        &self,
        node: &mut Value,
        depth: usize,
        nodes: &mut usize,
        effects: &mut usize,
    ) -> Result<(), AppError> {
        let mut deepest = depth;
        *nodes += 1;
        if node["type"] == "img" {
            let Some(src) = node["props"]["src"].as_str() else {
                return Err(run("<img> needs src with the name of an App file"));
            };
            let name = self.file(src)?;
            if let Some(picture) = self.pictures.get(&name) {
                deepest += picture.depth;
                *nodes += picture.nodes;
                *effects += picture.effects;
            }
            node["props"]["src"] = json!(name);
        }
        if deepest > MAX_VIEW_DEPTH {
            return Err(limit(format!(
                "the App view nests deeper than {MAX_VIEW_DEPTH} elements"
            )));
        }
        if *nodes > MAX_VIEW_NODES {
            return Err(limit(format!(
                "the App view with its SVG files has more than {MAX_VIEW_NODES} nodes; show fewer rows at a time or simpler SVG files"
            )));
        }
        if *effects > MAX_CSS_EFFECTS {
            return Err(limit(format!(
                "the SVG files of the App view use filter, mix-blend-mode or mask on more than {MAX_CSS_EFFECTS} elements; show fewer of them or simpler ones"
            )));
        }
        for child in node["children"].as_array_mut().into_iter().flatten() {
            if child.is_object() {
                self.name(child, depth + 1, nodes, effects)?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::{Look, MAX_VIEW_DEPTH};
    use crate::{MAX_CSS_EFFECTS, css::Surroundings, transform::Modules};
    use serde_json::{Value, json};

    fn look(svg: &str) -> Result<Look, String> {
        let files = [("a.svg".to_owned(), svg.to_owned())].into();
        let modules = Modules::from([("ui.tsx".to_owned(), Default::default())]);
        Look::new(&files, &modules, "ui.tsx").map_err(|error| error.message().to_owned())
    }

    fn picture() -> Value {
        json!({"type": "img", "props": {"src": "./a.svg"}, "children": []})
    }

    #[test]
    fn an_svg_file_counts_towards_the_depth_of_the_view() {
        let look = look(&format!("{}{}", "<svg>".repeat(30), "</svg>".repeat(30))).expect("SVG");
        let embed = |around: usize| {
            let wrap = |inner, _| json!({"type": "p", "props": {}, "children": [inner]});
            look.embed(&mut (0..around).fold(picture(), wrap))
        };
        assert_eq!(embed(MAX_VIEW_DEPTH - 31), Ok(()));
        let error = embed(MAX_VIEW_DEPTH - 30).expect_err("too deep");
        assert!(error.message().contains("nests deeper"), "{error}");
    }

    #[test]
    fn an_svg_file_takes_its_own_style_and_no_other() {
        let svg = "<svg>\n<style>.a { fill: red; fill: }</style><style>\n<![CDATA[ g > .b { fill: blue } ]]></style>\
                   <path class='a'/><g><path class='b'/><path/></g></svg>";
        let look = look(svg).expect("SVG");
        assert_eq!(look.notes().len(), 1);
        let mut tree = json!({"type": "p", "props": {"style": {"fill": "lime"}}, "children": [picture(), picture()]});
        look.embed(&mut tree).expect("small");
        let made = look
            .styled(&tree, &Surroundings::default())
            .expect("styled");
        let styles = made["css"]["styles"].as_array().expect("styles");
        let fill =
            |node: &Value| styles[node["s"].as_u64().expect("a style") as usize]["fill"].clone();
        for at in [0, 1] {
            let drawn = &made["children"][0]["children"][at]["children"][0]["children"];
            assert_eq!(fill(&drawn[0]), "#ff0000ff");
            assert_eq!(fill(&drawn[1]["children"][0]), "#0000ffff");
            assert_eq!(fill(&drawn[1]["children"][1]), Value::Null);
            assert_eq!(drawn[0]["id"], Value::Null);
        }
    }

    #[test]
    fn a_style_in_an_svg_file_names_what_it_cannot_do_at_its_line() {
        for (rules, named) in [
            ("@media (width > 1px) { a { fill: red } }", "a.svg:2:"),
            ("@keyframes a { to { fill: red } }", "@keyframes"),
            (
                "@font-face { font-family: A; src: url(a.ttf) }",
                "@font-face",
            ),
            ("a { background: url(b.png) }", "url() of a file"),
            ("a { fill: red } <b/>", "a.svg: line 2: <style>"),
        ] {
            let told = look(&format!("<svg><style>\n{rules}</style></svg>"));
            let told = told.err().unwrap_or_default();
            assert!(told.contains(named), "{rules}: {told}");
        }
        let one = "<svg><style>g { filter: blur(1px) }</style><g/></svg>";
        let look = look(one).expect("SVG");
        let many = vec![picture(); MAX_CSS_EFFECTS + 1];
        let mut tree = json!({"type": "p", "props": {}, "children": many});
        let error = look.embed(&mut tree).expect_err("costly");
        assert!(error.message().contains("filter"), "{error}");
    }
}
