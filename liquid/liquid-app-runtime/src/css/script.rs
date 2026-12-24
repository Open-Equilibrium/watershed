use super::selector::Element;
use serde_json::Value as Json;

const RIGHT: [(u32, u32); 6] = [
    (0x590, 0x8ff),
    (0xfb1d, 0xfdff),
    (0xfe70, 0xfeff),
    (0x10800, 0x10fff),
    (0x1e800, 0x1efff),
    (0x200f, 0x200f),
];
const APART: [&str; 3] = ["bdi", "textarea", "option"];

fn leaning(text: &str, read: &mut usize) -> Option<bool> {
    let mut strong = |letter: char| {
        *read += 1;
        let code = u32::from(letter);
        let right = RIGHT
            .iter()
            .any(|(first, last)| (*first..=*last).contains(&code));
        let counted = letter.is_alphabetic() || code == 0x200e || code == 0x200f;
        counted.then_some(right)
    };
    text.chars().find_map(&mut strong)
}

pub fn leans(json: &Json, read: &mut usize) -> Option<bool> {
    *read += 1;
    if let Some(text) = json.as_str() {
        return leaning(text, read);
    }
    let props = &json["props"];
    match json["type"].as_str() {
        Some("input" | "textarea") => {
            let typed = json["now"]["value"].as_str().or(props["value"].as_str());
            leaning(typed.or(props["defaultValue"].as_str())?, read)
        }
        _ => {
            let inner = json["children"].as_array().into_iter().flatten();
            let kept = |child: &&Json| {
                let apart = child["type"]
                    .as_str()
                    .is_some_and(|tag| APART.contains(&tag));
                !apart && child["props"]["dir"].is_null()
            };
            inner.filter(kept).find_map(|child| leans(child, read))
        }
    }
}

pub fn runs_back<E: Element>(element: E) -> bool {
    let up = std::iter::successors(Some(element), |at| at.parent());
    let own = up.into_iter().find_map(|at| {
        let named = at.attribute("dir").map(|dir| dir.to_ascii_lowercase());
        match named.as_deref() {
            Some("rtl") => Some(true),
            Some("ltr") => Some(false),
            Some("auto") => Some(at.leans()),
            _ if at.is("bdi") => Some(at.leans()),
            _ => None,
        }
    });
    own.unwrap_or(false)
}
