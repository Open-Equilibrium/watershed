use super::cascade::Pass;
use super::computed::Computed;
use super::svg::ELEMENTS;
use crate::error::limit;
use crate::{AppError, MAX_VIEW_NODES};
use serde_json::{Value as Json, json};

impl Pass<'_, '_> {
    pub fn copied(&mut self, index: usize, computed: &Computed) -> Result<Option<Json>, AppError> {
        let elements = self.elements;
        let props = &elements.nodes[index].json["props"];
        let link = props["href"].as_str().unwrap_or_default();
        let Some(source) = elements.named(link) else {
            return Ok(None);
        };
        let drawn = ELEMENTS.contains(&elements.nodes[source].tag);
        if !drawn || elements.holds(source, index) || self.copying.contains(&source) {
            return Ok(None);
        }
        self.copying.push(source);
        let made = self.element(source, computed);
        self.copying.pop();
        let mut made = made?;
        let parts = elements.copied.get() + strip(&mut made);
        elements.copied.set(parts);
        if parts > MAX_VIEW_NODES {
            return Err(limit(format!(
                "the <use> elements of the App view draw more than {MAX_VIEW_NODES} elements"
            )));
        }
        if matches!(made["type"].as_str(), Some("symbol" | "svg")) {
            made["type"] = json!("svg");
            for name in ["width", "height"] {
                if !props[name].is_null() {
                    made["props"][name] = props[name].clone();
                }
            }
        }
        Ok(Some(made))
    }
}

fn strip(made: &mut Json) -> usize {
    if !made.is_object() {
        return 0;
    }
    made["id"] = Json::Null;
    if let Some(props) = made["props"].as_object_mut() {
        props.retain(|name, value| {
            !matches!(name.as_str(), "id" | "ref" | "key") && value["handler"].is_null()
        });
    }
    let children = made["children"].as_array_mut();
    1 + children.into_iter().flatten().map(strip).sum::<usize>()
}
