use super::cascade::Pass;
use super::computed::Computed;
use super::letter::{Stand, out_of_flow};
use super::selector::Generated;
use super::styles::Match;
use crate::AppError;
use std::rc::Rc;

const NAMES: [&str; 6] = [
    "color",
    "letter-spacing",
    "word-spacing",
    "line-height",
    "text-transform",
    "text-shadow",
];
const UNDRAWN: [&str; 3] = ["background", "text-decoration", "vertical-align"];

#[derive(Clone, Default)]
pub struct Opening {
    pub owner: Option<usize>,
    pub line: Option<Rc<Computed>>,
}

pub fn takes(held: &Match) -> Result<bool, String> {
    let name = &held.declaration.name;
    if let Some(family) = UNDRAWN.iter().find(|family| name.starts_with(**family)) {
        return Err(format!(
            "{}: ::first-line cannot change {family}; put the words in a span and style that",
            held.declaration.place
        ));
    }
    Ok(name.starts_with("--") || name.starts_with("font") || NAMES.contains(&&**name))
}

impl Pass<'_, '_> {
    pub fn opens(&mut self, index: usize, computed: &Computed) -> Result<Opening, AppError> {
        let tag = self.elements.nodes[index].tag;
        let Stand {
            flows,
            holds,
            inline,
            replaced,
        } = Stand::of(tag, computed);
        let mut around = std::mem::take(&mut self.opening);
        let apart = out_of_flow(computed);
        let gone = computed.word("display") == "none";
        if gone || replaced || !inline && !holds {
            return Ok(Opening::default());
        }
        if inline && !apart {
            if let Some(line) = &around.line {
                around.line = Some(self.computed(index, None, line)?);
            }
            return Ok(around);
        }
        let own = !self.matched(index, Some(Generated::FirstLine)).is_empty();
        let owner = own
            .then_some(index)
            .or(around.owner.filter(|_| flows && !apart));
        let line = match owner {
            Some(owner) => Some(self.computed(owner, Some(Generated::FirstLine), computed)?),
            None => None,
        };
        Ok(Opening { owner, line })
    }
}

#[cfg(test)]
mod tests {
    use crate::css::{Styles, Surroundings, style};
    use serde_json::{Value as Json, json};

    fn node(tag: &str, children: Json) -> Json {
        json!({"type": tag, "props": {}, "children": children})
    }

    fn shown(css: &str, page: &Json) -> Result<Json, String> {
        let styles = Styles::new(&[("a.css", css)]).map_err(|error| error.to_string())?;
        style(&styles, page, &Surroundings::default()).map_err(|error| error.to_string())
    }

    #[test]
    fn a_first_line_refuses_what_it_cannot_draw() {
        let page = node("p", json!(["a"]));
        for name in ["background: gold", "text-decoration: underline"] {
            let refusal = shown(&format!("p::first-line {{ {name} }}"), &page).unwrap_err();
            assert!(refusal.contains("put the words in a span"), "{refusal}");
        }
    }

    #[test]
    fn an_effect_in_a_first_line_counts_once() {
        let css = "p::first-line { color: red; } p::before { content: 'a'; filter: blur(1px); } b { filter: blur(1px); }";
        let page = |count: usize| {
            let one = node("p", json!([node("b", json!(["a"])), "c"]));
            node("div", json!(vec![one; count]))
        };
        assert!(shown(css, &page(crate::MAX_CSS_EFFECTS / 2)).is_ok());
        assert!(shown(css, &page(crate::MAX_CSS_EFFECTS / 2 + 1)).is_err());
    }
}
