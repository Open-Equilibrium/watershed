use crate::labels::{children, unseen};
use serde_json::Value;

type Colour = [f64; 3];

const PLAIN: f64 = 4.5;
const LARGE: f64 = 3.0;
const LARGE_SIZE: f64 = 24.0;
const LARGE_BOLD_SIZE: f64 = 18.66;

struct Weak {
    ratio: f64,
    need: f64,
    words: String,
    pair: (String, String),
}

struct Reader<'t> {
    styles: &'t [Value],
    weak: Vec<Weak>,
}

fn colour(value: &Value) -> Option<(Colour, f64)> {
    let argb = u32::from_str_radix(value.as_str()?.strip_prefix('#')?, 16).ok()?;
    let part = |shift: u32| f64::from(argb >> shift & 0xff) / 255.0;
    Some(([part(24), part(16), part(8)], part(0)))
}

fn over((top, alpha): (Colour, f64), below: Colour) -> Colour {
    std::array::from_fn(|at| top[at] * alpha + below[at] * (1.0 - alpha))
}

fn light(colour: Colour) -> f64 {
    let [red, green, blue] = colour.map(|part| match part {
        dark if dark <= 0.04045 => dark / 12.92,
        part => ((part + 0.055) / 1.055).powf(2.4),
    });
    0.2126 * red + 0.7152 * green + 0.0722 * blue
}

fn ratio(one: Colour, other: Colour) -> f64 {
    let (one, other) = (light(one), light(other));
    (one.max(other) + 0.05) / (one.min(other) + 0.05)
}

fn hex(colour: Colour) -> String {
    let [red, green, blue] = colour.map(|part| (part * 255.0).round() as u8);
    format!("#{red:02x}{green:02x}{blue:02x}")
}

fn writes(node: &Value) -> bool {
    let kind = node["props"]["type"].as_str().unwrap_or("text");
    let silent = ["checkbox", "color", "hidden", "radio", "range"];
    node["type"] != "button" && !silent.contains(&kind)
}

fn pictured(style: &Value) -> bool {
    let layers = style["background-image"].as_array();
    layers.is_some_and(|layers| layers.iter().any(|layer| layer != "none"))
}

fn lifted(style: &Value) -> bool {
    matches!(style["position"].as_str(), Some("absolute" | "fixed"))
}

fn mixes(style: &Value) -> bool {
    let set = |name: &str| !matches!(&style[name], Value::Null | Value::String(_));
    style["opacity"]
        .as_f64()
        .is_some_and(|opacity| opacity < 1.0)
        || style["mix-blend-mode"]
            .as_str()
            .is_some_and(|mode| mode != "normal")
        || set("filter")
        || set("backdrop-filter")
        || set("mask-image")
}

impl Reader<'_> {
    fn style(&self, node: &Value) -> &Value {
        let at = node["s"].as_u64().and_then(|at| usize::try_from(at).ok());
        at.and_then(|at| self.styles.get(at))
            .unwrap_or(&Value::Null)
    }

    fn paints(&self, node: &Value) -> bool {
        let style = self.style(node);
        if node["off"] == true || style["display"] == "none" || style["opacity"] == 0.0 {
            return false;
        }
        let filled = colour(&style["background-color"]).is_some_and(|(_, alpha)| alpha > 0.0);
        let own = filled
            || pictured(style)
            || matches!(node["type"].as_str(), Some("img" | "svg" | "canvas"));
        own && style["visibility"] != "hidden" || children(node).any(|child| self.paints(child))
    }

    fn read(&mut self, node: &Value, around: Option<Colour>) {
        if !node.is_object() || node["off"] == true || unseen(node) {
            return;
        }
        let style = self.style(node).clone();
        let shut = node["props"]["disabled"] == true;
        if shut || node["type"] == "svg" || style["display"] == "none" || mixes(&style) {
            return;
        }
        let around = around.filter(|_| !lifted(&style));
        let ground = match colour(&style["background-color"]) {
            _ if pictured(&style) => None,
            Some((own, 1.0)) => Some(own),
            Some(own) => around.map(|around| over(own, around)),
            None => around,
        };
        let covered = children(node).any(|child| lifted(self.style(child)) && self.paints(child));
        let ground = ground.filter(|_| !covered);
        if let Some(ground) = ground
            && style["visibility"] != "hidden"
        {
            let typed = node["props"]["value"].as_str().filter(|_| writes(node));
            let words = children(node).filter_map(Value::as_str).chain(typed);
            let words: String = words.collect::<Vec<_>>().join(" ");
            self.judge(words.trim(), &style, ground);
        }
        for child in children(node) {
            self.read(child, ground);
        }
    }

    fn judge(&mut self, words: &str, style: &Value, ground: Colour) {
        let fill = colour(&style["-webkit-text-fill-color"]).or_else(|| colour(&style["color"]));
        let Some(ink) = fill.filter(|(_, alpha)| *alpha > 0.0 && !words.is_empty()) else {
            return;
        };
        let size = style["font-size"].as_f64().unwrap_or(16.0);
        let bold = style["font-weight"].as_f64().unwrap_or(400.0) >= 700.0;
        let large = size >= LARGE_SIZE || bold && size >= LARGE_BOLD_SIZE;
        let need = if large { LARGE } else { PLAIN };
        let ink = over(ink, ground);
        let ratio = ratio(ink, ground);
        let pair = (hex(ink), hex(ground));
        if ratio + 0.05 < need && self.weak.iter().all(|held| held.pair != pair) {
            self.weak.push(Weak {
                ratio,
                need,
                words: words.chars().take(40).collect(),
                pair,
            });
        }
    }
}

pub fn note(tree: &Value, theme: &str, page: &str) -> Option<String> {
    let styles = tree["css"]["styles"].as_array()?;
    let mut reader = Reader {
        styles,
        weak: Vec::new(),
    };
    reader.read(
        tree,
        colour(&format!("{page}ff").into()).map(|(page, _)| page),
    );
    let (mut weak, more) = (reader.weak, 3);
    weak.sort_by(|one, other| (one.ratio / one.need).total_cmp(&(other.ratio / other.need)));
    let shown = weak.iter().take(more).map(|weak| {
        let (ink, ground) = &weak.pair;
        let Weak {
            ratio, need, words, ..
        } = weak;
        format!("“{words}” {ink} on {ground} is {ratio:.1}:1 and needs {need}:1")
    });
    let shown: Vec<String> = shown.collect();
    (!shown.is_empty()).then(|| format!("poor contrast in {theme}: {}", shown.join("; ")))
}
