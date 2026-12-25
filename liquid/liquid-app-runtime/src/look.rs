use crate::{
    AppError, AppSource, MAX_CSS_EFFECTS, MAX_CSS_NOTES, MAX_VIEW_DEPTH, MAX_VIEW_NODES,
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
    pub sheets: Vec<String>,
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

    fn moves(&self) -> bool {
        let styles = self.tree["css"]["styles"].as_array();
        let mut styles = styles.into_iter().flatten();
        styles.any(|style| style["animation-name"].is_array())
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
    pub fn bare(app: &AppSource, modules: &Modules, entry: &str) -> Result<Self, AppError> {
        let sheets = stylesheets(modules, entry)?;
        let sheets = sheets.iter().filter(|sheet| sheet.is_last);
        let drawings = app.texts.keys().filter(|name| css::is_asset(name));
        Ok(Self {
            sheets: sheets
                .filter_map(|sheet| app.texts.get(&sheet.name).cloned())
                .collect(),
            images: drawings.chain(app.assets.keys()).cloned().collect(),
            ..Self::default()
        })
    }

    pub fn new(app: &AppSource, modules: &Modules, entry: &str) -> Result<Self, AppError> {
        let sheets = stylesheets(modules, entry)?;
        let sheets = sheets.iter().filter_map(|sheet| {
            let text = app.texts.get(&sheet.name)?;
            Some((sheet.name.as_str(), text.as_str(), sheet.is_last))
        });
        let mut styles = Styles::in_order(sheets)?;
        styles.learn(app)?;
        for (url, place) in &styles.urls {
            if !app.has(url) && !url.starts_with(css::WRITTEN) {
                return Err(build(format!("{place}: the App has no file {url}")));
            }
        }
        let mut pictures = BTreeMap::new();
        let (plain, mut work) = (Styles::new(&[])?, Work::default());
        let files = app.texts.iter().filter(|(name, _)| css::is_asset(name));
        let mut drawings: Vec<_> = files
            .map(|(name, text)| (name, name, text.clone()))
            .collect();
        let written = std::mem::take(&mut styles.drawings);
        for (name, held) in &written {
            match css::drawing(&held.url) {
                Ok(text) => drawings.push((name, &held.place, text)),
                Err(message) if held.is_drawn => {
                    return Err(build(format!("{}: {message}", held.place)));
                }
                Err(_) => {}
            }
        }
        for (key, name, text) in drawings {
            let (drawing, rules) =
                css::parse_svg(&text).map_err(|message| build(format!("{name}: {message}")))?;
            let own = match rules.trim() {
                "" => None,
                _ => Some(Styles::for_a_file(name, &rules)?),
            };
            if let Some(own) = &own {
                styles.notes.extend_from_slice(&own.notes);
            }
            let picture = Picture::new(own.as_ref().unwrap_or(&plain), &drawing, &mut work)?;
            pictures.insert(key.clone(), picture);
        }
        let still = styles.urls.iter().filter(|(url, _)| {
            let picture: Option<&Picture> = pictures.get(url);
            picture.is_some_and(Picture::moves)
        });
        let still = still.map(|(url, place)| {
            let named = if written.contains_key(url) {
                "the drawing"
            } else {
                url
            };
            format!("{place}: {named} stands still in url(); show it in <img> to let it move")
        });
        let still: Vec<String> = still.collect();
        styles.notes.extend(still);
        styles.notes.truncate(MAX_CSS_NOTES);
        let images = pictures.keys().chain(app.assets.keys()).cloned().collect();
        Ok(Self {
            styles,
            pictures,
            images,
            sheets: Vec::new(),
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
        if name.starts_with(css::WRITTEN) {
            return Err(run(
                "a data: picture works only in a stylesheet and only as an SVG; keep it as a file of the App and name that",
            ));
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
    use crate::{MAX_CSS_EFFECTS, MAX_CSS_NOTES, css::Surroundings, transform::Modules};
    use serde_json::{Value, json};
    use std::collections::BTreeMap;

    fn look(svg: &str) -> Result<Look, String> {
        let files = BTreeMap::from([("a.svg".to_owned(), svg.to_owned())]).into();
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
            (
                "@media (width > 1px) { @keyframes a { to { opacity: 0 } } }",
                "a.svg:2:",
            ),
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

    #[test]
    fn a_moving_svg_file_says_that_it_stands_still_in_url() {
        let svg = "<svg><g><animate attributeName='opacity' to='0' dur='1s'/></g></svg>";
        let css = "p { background: url(a.svg) }";
        let texts = [("a.svg", svg), ("a.css", css), ("ui.tsx", "")];
        let files: BTreeMap<String, String> = texts
            .map(|(name, text)| (name.to_owned(), text.to_owned()))
            .into();
        let import = crate::transform::Import {
            name: "./a.css".to_owned(),
            at: 0,
            bound: false,
            erased: false,
        };
        let entry = crate::transform::Built {
            imports: vec![import],
            ..Default::default()
        };
        let modules = Modules::from([
            ("ui.tsx".to_owned(), entry.into()),
            ("a.css".to_owned(), Default::default()),
        ]);
        let look = Look::new(&files.into(), &modules, "ui.tsx").expect("a look");
        assert_eq!(look.notes().len(), 1, "{:?}", look.notes());
        assert!(look.notes()[0].contains("a.svg stands still"));
    }

    fn written(value: &str) -> Result<Look, String> {
        let css = format!("p {{ color: red }}\n.a {{ --a: {value}; background: {value} }}");
        let texts = [("a.css", css.as_str()), ("ui.tsx", "import './a.css'")];
        let texts = texts.map(|(name, text)| (name.to_owned(), text.to_owned()));
        let files: BTreeMap<String, String> = texts.into();
        let build = |(name, text): (&String, &String)| {
            let built = crate::transform::build(name, text).expect("built");
            (name.clone(), built.into())
        };
        let modules = files.iter().map(build).collect();
        Look::new(&files.into(), &modules, "ui.tsx").map_err(|error| error.message().to_owned())
    }

    #[test]
    fn a_drawing_written_in_a_stylesheet_is_drawn_like_a_file() {
        let plain =
            "url(\"data:image/svg+xml,%3Csvg width='9'%3E%3Crect fill='%23f00'/%3E%3C/svg%3E\")";
        let coded = "url(data:image/svg+xml;charset=utf-8;base64,PHN2ZyB3aWR0aD0nOSc+PHJlY3QgZmlsbD0nI2YwMCcvPjwvc3ZnPg==)";
        let given =
            "image-set('data:image/svg+xml,<svg width=\"9\"><rect fill=\"red\"/></svg>' 1x)";
        let bare =
            "url(data:image/svg+xml;base64,PHN2ZyB3aWR0aD0nOSc+PHJlY3QgZmlsbD0nI2YwMCcvPjwvc3ZnPg)";
        let named = format!("var(--none, {plain})");
        let held =
            "image-set(var(--none, 'data:image/svg+xml,<svg><rect fill=\"red\"/></svg>') 1x)";
        for value in [plain, coded, given, bare, &named, held] {
            let look = written(value).unwrap_or_else(|told| panic!("{value}: {told}"));
            let view = json!({"type": "p", "props": {"className": "a"}, "children": []});
            let made = look.styled(&view, &Surroundings::default());
            let made = made.expect("styled");
            let pictures = made["css"]["pictures"].as_object().expect("pictures");
            let (name, picture) = pictures.iter().next().expect("a drawing");
            assert!(name.ends_with(".svg"), "{name}");
            assert!(made["css"]["styles"].to_string().contains(name), "{made}");
            assert!(picture.to_string().contains("#ff0000ff"), "{picture}");
        }
        let deep = format!("url(\"data:image/svg+xml,{}\")", "<g>".repeat(5_000));
        for (value, part) in [
            ("url(data:image/svg+xml)", "a comma"),
            ("url(data:image/svg+xml;base64,@@)", "base64"),
            ("url(data:image/svg+xml;base64,PHN2Zy8+PA=)", "base64"),
            ("url(data:image/svg+xml,%ff%fe)", "UTF-8"),
            (
                "url(\"data:image/svg+xml,<svg><rect fill='#f00'/></svg>\")",
                "line 1",
            ),
            ("url(data:image/svg+xml,%3Cp/%3E)", "<p> is not supported"),
            (&deep, "a.css:2:"),
        ] {
            let told = written(value).err().unwrap_or_default();
            assert!(
                told.starts_with("a.css:2:") && told.contains(part),
                "{told}"
            );
        }
    }

    fn moved(svg: &str) -> Vec<Value> {
        let look = look(svg).unwrap_or_else(|told| panic!("{svg}: {told}"));
        let styles = look.pictures["a.svg"].tree["css"]["styles"].as_array();
        let moving = styles.into_iter().flatten().cloned();
        moving
            .filter(|style| style["animation-name"].is_array())
            .collect()
    }

    #[test]
    fn an_svg_file_moves_by_its_style_and_by_its_own_elements() {
        let turn = "@keyframes a { to { rotate: 90deg } } g { animation: a 2s infinite }";
        let styles = moved(&format!("<svg><style>{turn}</style><g/></svg>"));
        assert_eq!(
            styles[0]["animation-frames"][0][0][1]["rotate"],
            json!([["rotate", 0.0, 0.0, 1.0, 90.0]]),
            "{styles:?}"
        );
        let styles = moved(
            "<svg><g id='b' opacity='0'><path/>\
             <animate attributeName='opacity' dur='4s' begin='1s' repeatCount='indefinite' calcMode='discrete' values='0;1;0;' keyTimes='0;.25;.5'/>\
             <animateMotion dur='2s' fill='freeze' path='M10 0 h10 v-30' keyPoints='0;0;1' keyTimes='0;0.5;1' calcMode='linear'/></g>\
             <animate href='#b' attributeName='fill' from='red' to='blue' dur='.5s'/></svg>",
        );
        let style = &styles[0];
        let each = |name: &str| {
            let numbers = style[name].as_array().into_iter().flatten();
            numbers.filter_map(Value::as_f64).collect::<Vec<_>>()
        };
        assert_eq!(each("animation-duration"), [4.0, 2.0, 0.5]);
        assert_eq!(each("animation-delay"), [1.0, 0.0, 0.0]);
        assert_eq!(each("animation-iteration-count"), [-1.0, 1.0, 1.0]);
        assert_eq!(
            style["animation-fill-mode"],
            json!(["none", "forwards", "none"])
        );
        let steps = |at: usize, name: &str| {
            let steps = style["animation-frames"][at].as_array().expect("steps");
            let step = |step: &Value| (step[0].as_f64().expect("a time"), step[1][name].clone());
            steps.iter().map(step).collect::<Vec<_>>()
        };
        let shown = [(0.0, 0.0), (0.25, 1.0), (0.5, 0.0), (1.0, 0.0)];
        assert_eq!(
            steps(0, "opacity"),
            shown.map(|(at, value)| (at, json!(value)))
        );
        let way = steps(1, "translate");
        let times: Vec<f64> = way.iter().map(|(at, _)| *at).collect();
        assert_eq!(times, [0.0, 0.5, 0.625, 1.0], "{way:?}");
        assert!(way[2].1.to_string().contains("20.0"), "{way:?}");
        assert_eq!(steps(2, "fill")[1].1, "#0000ffff");
    }

    fn steps(svg: &str, name: &str) -> Vec<(f64, String)> {
        let styles = moved(svg);
        let steps = styles[0]["animation-frames"][0].as_array().cloned();
        let step = |step: Value| (step[0].as_f64().expect("a time"), step[1][name].to_string());
        steps.unwrap_or_default().into_iter().map(step).collect()
    }

    #[test]
    fn a_movement_rests_and_ends_at_the_times_it_names() {
        let way = |keys: &str| {
            let svg =
                format!("<svg><g><animateMotion dur='01:30' path='M0 0 h40' {keys}/></g></svg>");
            steps(&svg, "translate")
        };
        let rest = way("calcMode='linear' keyPoints='0;.5;.5;1' keyTimes='0;.3;.7;1'");
        let times: Vec<f64> = rest.iter().map(|(time, _)| *time).collect();
        assert_eq!(times, [0.0, 0.3, 0.7, 1.0], "{rest:?}");
        assert_eq!(rest[1].1, rest[2].1);
        let last = way("calcMode='linear' keyPoints='0;1;1' keyTimes='0;.3;1'");
        assert_eq!(last.last().map(|(time, _)| *time), Some(1.0), "{last:?}");
        assert_eq!(last[1].1, last[2].1);
        let jumps = way("calcMode='discrete' keyPoints='0;.5;1' keyTimes='0;.3;1'");
        let times: Vec<f64> = jumps.iter().map(|(time, _)| *time).collect();
        assert_eq!(times, [0.0, 0.3, 1.0], "{jumps:?}");
        let close = steps(
            "<svg><g><animate attributeName='opacity' dur='1s' values='0;1;0;1' keyTimes='0;1;1;1'/></g></svg>",
            "opacity",
        );
        let looks: Vec<&str> = close.iter().map(|(_, look)| look.as_str()).collect();
        assert_eq!(looks, ["0.0", "1.0", "0.0", "1.0"], "{close:?}");
        assert!(
            close.windows(2).all(|pair| pair[0].0 < pair[1].0),
            "{close:?}"
        );
        assert_eq!(close[3].0, 1.0);
    }

    #[test]
    fn a_movement_in_a_note_moves_nothing_it_does_not_name() {
        let own = "<animate attributeName='opacity' values='0;1' dur='1s'/>";
        for kind in [
            "title",
            "metadata",
            "x:a",
            "animate attributeName='fill' to='red' dur='1s' href='#b'",
        ] {
            let end = kind.split(' ').next().unwrap_or_default();
            let svg = format!("<svg><g id='a'><{kind}>{own}</{end}></g><g id='b'/></svg>");
            let named = usize::from(kind.contains("href"));
            assert_eq!(moved(&svg).len(), named, "{kind}");
        }
        let named = own.replace("<animate ", "<animate href='#a' ");
        let svg = format!("<svg><g id='a'/><metadata>{named}</metadata></svg>");
        assert_eq!(moved(&svg).len(), 1);
    }

    #[test]
    fn the_notes_of_many_svg_files_stay_within_the_limit() {
        let svg = "<svg><style>g { fill: }</style><g/></svg>";
        let files = (0..MAX_CSS_NOTES + 5).map(|at| (format!("{at}.svg"), svg.to_owned()));
        let modules = Modules::from([("ui.tsx".to_owned(), Default::default())]);
        let files = files.collect::<BTreeMap<_, _>>().into();
        let look = Look::new(&files, &modules, "ui.tsx").expect("a look");
        assert_eq!(look.notes().len(), MAX_CSS_NOTES);
    }

    #[test]
    fn a_movement_an_svg_file_cannot_have_is_named_at_its_line() {
        let long = "M0 0 ".to_owned() + &"h1 v1 ".repeat(200);
        let back = "0;1;".repeat(125);
        let times: Vec<_> = (0..250)
            .map(|at| format!("{}", f64::from(at) / 249.0))
            .collect();
        let times = times.join(";");
        for (element, named) in [
            (
                "animate attributeName='opacity' values='0;1'",
                "needs a dur",
            ),
            (
                "animate attributeName='opacity' to='1' dur='1s' begin='x.click'",
                "is no time",
            ),
            (
                "animate attributeName='opacity' to='1' dur='1:inf'",
                "is no time",
            ),
            (
                "animate attributeName='opacity' to='1' dur='01:75'",
                "is no time",
            ),
            (
                "animateMotion dur='1s' path='M0 0h9v9' calcMode='discrete'",
                "needs keyPoints",
            ),
            (
                &format!(
                    "animateMotion dur='1s' path='{long}' keyPoints='{back}' keyTimes='{times}' calcMode='linear'"
                ),
                "more than 256 steps",
            ),
            (
                "animate attributeName='opacity' values='0;1' keyTimes='0;.5' dur='1s'",
                "end with 1",
            ),
            (
                "animate attributeName='opacity' by='1' dur='1s'",
                "use to or values",
            ),
            (
                "animate attributeName='opacity' to='}' dur='1s'",
                "not readable",
            ),
            (
                "animate attributeName='opacity' to='1' dur='1s' href='#none'",
                "#none",
            ),
            ("animateMotion dur='1s'", "needs path"),
            ("animateMotion dur='1s' path='M0 0'", "no length"),
            (
                &format!("animateMotion dur='1s' path='{long}'"),
                "more than 256 steps",
            ),
        ] {
            let told = look(&format!("<svg>\n<g><{element}/></g></svg>"));
            let told = told.err().unwrap_or_default();
            assert!(told.contains(named), "{element}: {told}");
            assert!(told.contains("line 2") || named == "#none", "{told}");
        }
    }
}
