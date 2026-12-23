use crate::{
    AppError, MAX_VIEW_DEPTH, MAX_VIEW_NODES,
    css::{self, Moves, Styles, Surroundings},
    error::{build, limit, run},
    transform::{Modules, stylesheets},
};
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;

#[derive(Default)]
pub struct Look {
    pub styles: Styles,
    drawings: BTreeMap<String, Value>,
    pictures: BTreeMap<String, Value>,
    images: Vec<String>,
}

fn count(node: &Value) -> usize {
    let children = node["children"].as_array().into_iter().flatten();
    1 + children.map(count).sum::<usize>()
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
        let (mut drawings, mut images) = (BTreeMap::new(), Vec::new());
        for (name, text) in assets {
            if name.ends_with(".svg") {
                let drawing =
                    css::parse_svg(text).map_err(|message| build(format!("{name}: {message}")))?;
                drawings.insert(name.clone(), drawing);
            }
            images.push(name.clone());
        }
        let plain = Styles::new(&[])?;
        let styled = |(name, drawing): (&String, &Value)| {
            let picture = css::style(&plain, drawing, &Surroundings::default())?;
            Ok::<_, AppError>((name.clone(), picture))
        };
        let pictures = drawings.iter().map(styled).collect::<Result<_, _>>()?;
        Ok(Self {
            styles,
            drawings,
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
        let (mut used, mut nodes) = (Map::new(), 0);
        for url in urls(&tree) {
            self.file(url)?;
            let Some(picture) = self.pictures.get(url).filter(|_| !used.contains_key(url)) else {
                continue;
            };
            nodes += count(picture);
            if nodes > MAX_VIEW_NODES {
                return Err(limit(format!(
                    "the SVG files in url() have more than {MAX_VIEW_NODES} elements"
                )));
            }
            used.insert(url.to_owned(), picture.clone());
        }
        if !used.is_empty() {
            tree["css"]["pictures"] = Value::Object(used);
        }
        Ok(tree)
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

    pub fn embed(&self, node: &mut Value, depth: usize) -> Result<usize, AppError> {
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
                        "the App view with its SVG files has more than {MAX_VIEW_NODES} nodes; show fewer rows at a time or simpler SVG files"
                    )));
                }
            }
        }
        Ok(nodes)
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
