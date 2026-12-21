use crate::{
    AppError, MAX_DRAW_COMMANDS,
    css::{self, Styles, Surroundings},
    engine::Engine,
    error::{build, limit, run},
    transform::{Modules, stylesheets},
    tree,
};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, HashMap},
    rc::Rc,
};

const CONTROL: u64 = 0;
const SETTERS: u64 = 12;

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
        for (url, place) in Styles::urls(&sheets)? {
            if !files.contains_key(&url) {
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
            styles: Styles::new(&sheets)?,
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

    fn embed(&self, node: &mut Value) -> Result<(), AppError> {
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
        for child in node["children"].as_array_mut().into_iter().flatten() {
            if child.is_object() {
                self.embed(child)?;
            }
        }
        Ok(())
    }
}

pub struct View {
    engine: Engine,
    look: Rc<Look>,
    around: Surroundings,
    raw: Value,
    version: u64,
    turn: Value,
    colours: HashMap<String, Option<u32>>,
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
            colours: HashMap::new(),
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
        self.look.embed(&mut tree)?;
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
                self.drawn(&mut answer["draw"])?;
                let tree = answer["tree"].take();
                if tree.is_object() {
                    answer["tree"] = self.accept(tree)?;
                }
                Ok(answer)
            }
            _ => Err(run("the view has no handler 0")),
        }
    }

    fn colour(&mut self, value: &mut Value) -> Result<(), AppError> {
        let Some(text) = value.as_str() else {
            return Err(run("a <canvas> colour is text, for example \"#ff8800\""));
        };
        let known = match self.colours.get(text) {
            Some(known) => *known,
            None => {
                if self.colours.len() > 4_096 {
                    self.colours.clear();
                }
                let known = css::colour(text);
                self.colours.insert(text.to_owned(), known);
                known
            }
        };
        *value =
            json!(known.ok_or_else(|| run(format!("{text} is not a colour a <canvas> can use")))?);
        Ok(())
    }

    fn drawn(&mut self, draw: &mut Value) -> Result<(), AppError> {
        let Some(list) = draw.as_array_mut() else {
            return Err(run("a <canvas> draw function draws on its first argument"));
        };
        let (mut at, mut commands) = (0, 0);
        while at < list.len() {
            commands += 1;
            if commands > MAX_DRAW_COMMANDS {
                return Err(limit(format!(
                    "a <canvas> frame has more than {MAX_DRAW_COMMANDS} commands"
                )));
            }
            let code = list[at].as_u64().unwrap_or(0);
            let count = arity(code).ok_or_else(|| run("a <canvas> frame is not readable"))?;
            let args = at + 1..at + 1 + count;
            let Some(args) = list.get_mut(args) else {
                return Err(run("a <canvas> frame ends early"));
            };
            match code {
                1 | 2 if args[0].is_object() => {
                    for stop in args[0]["stops"].as_array_mut().into_iter().flatten() {
                        self.colour(&mut stop[1])?;
                    }
                }
                1 | 2 | 11 => self.colour(&mut args[0])?,
                47 => args[0] = json!(self.look.file(args[0].as_str().unwrap_or(""))?),
                5..=9 | 12 | 48 => {}
                code => {
                    let text = usize::from(matches!(code, 45 | 46));
                    if args[text..].iter().any(|value| !value.is_number()) {
                        return Err(run(
                            "a <canvas> command got a value that is not a finite number",
                        ));
                    }
                }
            }
            at += 1 + count;
        }
        Ok(())
    }
}

fn arity(code: u64) -> Option<usize> {
    const CALLS: [usize; 16] = [0, 0, 0, 0, 0, 4, 4, 4, 4, 2, 2, 4, 6, 2, 1, 2];
    match code {
        1..=SETTERS => Some(1),
        20..=35 => Some(CALLS[code as usize - 20]),
        40 | 48 => Some(1),
        41 => Some(0),
        42 | 49 => Some(6),
        43 => Some(8),
        44 | 47 => Some(5),
        45 | 46 => Some(3),
        _ => None,
    }
}
