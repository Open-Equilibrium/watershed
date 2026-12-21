use crate::{
    AppError, MAX_VIEW_DEPTH, MAX_VIEW_NODES,
    canvas::Canvas,
    css::{self, Styles, Surroundings},
    engine::Engine,
    error::{build, limit, run},
    transform::{Modules, stylesheets},
    tree,
};
use serde_json::{Value, json};
use std::{collections::BTreeMap, rc::Rc};

const CONTROL: u64 = 0;

#[derive(Default)]
pub struct Look {
    styles: Styles,
    drawings: BTreeMap<String, Value>,
    images: Vec<String>,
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
        styles.learn(files);
        for (url, place) in &styles.urls {
            if !files.contains_key(url) {
                return Err(build(format!("{place}: the App has no file {url}")));
            }
            if url.ends_with(".svg") {
                return Err(build(format!(
                    "{place}: {url}: an SVG file works in <img src>, not in url()"
                )));
            }
        }
        let assets = files.iter().filter(|(name, _)| css::is_asset(name));
        let (mut drawings, mut images) = (BTreeMap::new(), Vec::new());
        for (name, text) in assets {
            if name.ends_with(".svg") {
                let drawing =
                    css::parse_svg(text).map_err(|message| build(format!("{name}: {message}")))?;
                drawings.insert(name.clone(), drawing);
            }
            images.push(name.clone());
        }
        Ok(Self {
            styles,
            drawings,
            images,
        })
    }

    fn file(&self, src: &str) -> Result<String, AppError> {
        let name = src.trim_start_matches("./");
        if self.images.iter().any(|image| image == name) {
            return Ok(name.to_owned());
        }
        Err(run(format!(
            "the App has no image file {src}; Apps have no internet access, so src names one of the App's own files"
        )))
    }

    fn embed(&self, node: &mut Value, depth: usize) -> Result<usize, AppError> {
        if depth > MAX_VIEW_DEPTH {
            return Err(limit(format!(
                "the App view nests deeper than {MAX_VIEW_DEPTH} elements"
            )));
        }
        if node["type"] == "img" {
            let Some(src) = node["props"]["src"].as_str() else {
                return Err(run("<img> needs src with the name of an App file"));
            };
            let name = self.file(src)?;
            if let Some(drawing) = self.drawings.get(&name) {
                node["children"] = json!([drawing]);
            }
            node["props"]["src"] = json!(name);
        }
        let mut nodes = 1;
        for child in node["children"].as_array_mut().into_iter().flatten() {
            if child.is_object() {
                nodes += self.embed(child, depth + 1)?;
                if nodes > MAX_VIEW_NODES {
                    return Err(limit(format!(
                        "the App view with its SVG files has more than {MAX_VIEW_NODES} nodes"
                    )));
                }
            }
        }
        Ok(nodes)
    }
}

pub struct View {
    engine: Engine,
    look: Rc<Look>,
    around: Surroundings,
    raw: Value,
    version: u64,
    turn: Value,
    canvas: Canvas,
}

fn is_free(node: &Value) -> bool {
    let props = &node["props"];
    let lower = |kind: &str| kind.starts_with(|first: char| first.is_ascii_lowercase());
    node["type"].as_str().is_some_and(lower)
        || !props["className"].is_null()
        || !props["style"].is_null()
        || node["children"]
            .as_array()
            .is_some_and(|children| children.iter().any(is_free))
}

fn same_shape(new: &Value, old: &Value) -> bool {
    let elements = |node: &Value| {
        let children = node["children"].as_array().cloned().unwrap_or_default();
        children
            .into_iter()
            .filter(Value::is_object)
            .collect::<Vec<_>>()
    };
    let (ours, theirs) = (elements(new), elements(old));
    new["type"] == old["type"]
        && new["props"]["key"] == old["props"]["key"]
        && ours.len() == theirs.len()
        && ours
            .iter()
            .zip(&theirs)
            .all(|(new, old)| same_shape(new, old))
}

impl View {
    pub fn open(engine: Engine, look: Rc<Look>) -> Result<(Self, Value), AppError> {
        let mut view = Self {
            engine,
            look,
            around: Surroundings::default(),
            raw: Value::Null,
            version: 0,
            turn: Value::Null,
            canvas: Canvas::default(),
        };
        let tree = view.engine.view("mount", Value::Null)?;
        let tree = view.accept(tree)?;
        Ok((view, tree))
    }

    pub fn render(&mut self, method: &str, args: Value) -> Result<Value, AppError> {
        if method == "dispatch" && args[0].as_u64() == Some(CONTROL) {
            return self.control(&args[1]);
        }
        let answer = self.engine.view(method, args)?;
        match answer["type"].as_str() {
            Some("same") => Ok(answer),
            _ => self.accept(answer),
        }
    }

    fn accept(&mut self, mut tree: Value) -> Result<Value, AppError> {
        tree::check(&tree)?;
        if !is_free(&tree) && self.look.styles.is_empty() {
            return Ok(tree);
        }
        self.look.embed(&mut tree, 1)?;
        self.version += 1;
        if !same_shape(&tree, &self.raw) {
            self.around.hover.clear();
            self.around.active.clear();
            self.around.focus = None;
        }
        self.raw = tree;
        self.styled()
    }

    fn styled(&mut self) -> Result<Value, AppError> {
        let mut tree = css::style(&self.look.styles, &self.raw, &self.around)?;
        for style in tree["css"]["styles"].as_array().into_iter().flatten() {
            for layer in style["background-image"].as_array().into_iter().flatten() {
                if let Some(url) = layer["url"].as_str() {
                    self.look.file(url)?;
                }
            }
        }
        tree["css"]["version"] = json!(self.version);
        tree["css"]["turn"] = self.turn.clone();
        tree["css"]["width"] = json!(self.around.width);
        tree["css"]["height"] = json!(self.around.height);
        tree["css"]["dark"] = json!(self.around.dark);
        tree["css"]["reduced"] = json!(self.around.reduced);
        tree["css"]["timers"] = self.raw["timers"].clone();
        Ok(tree)
    }

    fn control(&mut self, message: &Value) -> Result<Value, AppError> {
        match message["op"].as_str() {
            Some("style") => {
                let around = serde_json::from_value(message["around"].clone());
                let mut around: Surroundings =
                    around.map_err(|error| run(format!("the App view's surroundings: {error}")))?;
                if message["version"].as_u64() != Some(self.version) {
                    around.hover.clear();
                    around.active.clear();
                    around.focus = None;
                }
                self.around = around;
                self.turn = message["turn"].clone();
                self.styled()
            }
            Some("frame") => {
                let args = json!([message["canvas"], message["frame"]]);
                let mut answer = self.engine.view("frame", args)?;
                if answer["type"] == "same" {
                    return Ok(answer);
                }
                answer["turn"] = message["turn"].clone();
                let look = &self.look;
                self.canvas
                    .check(&mut answer["draw"], |name| look.file(name))?;
                let tree = answer["tree"].take();
                if tree.is_object() {
                    answer["tree"] = self.accept(tree)?;
                }
                Ok(answer)
            }
            _ => Err(run("the view has no handler 0")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Look, MAX_VIEW_DEPTH};
    use crate::css;
    use serde_json::json;

    #[test]
    fn an_svg_file_counts_towards_the_depth_of_the_view() {
        let deep = format!("{}{}", "<svg>".repeat(30), "</svg>".repeat(30));
        let look = Look {
            drawings: [("deep.svg".to_owned(), css::parse_svg(&deep).expect("SVG"))].into(),
            images: vec!["deep.svg".to_owned()],
            ..Look::default()
        };
        let embed = |around: usize| {
            let picture = json!({"type": "img", "props": {"src": "./deep.svg"}, "children": []});
            let wrap = |inner, _| json!({"type": "p", "props": {}, "children": [inner]});
            look.embed(&mut (0..around).fold(picture, wrap), 1)
        };
        assert_eq!(embed(MAX_VIEW_DEPTH - 31), Ok(MAX_VIEW_DEPTH));
        let error = embed(MAX_VIEW_DEPTH - 30).expect_err("too deep");
        assert!(error.message().contains("nests deeper"), "{error}");
    }
}
