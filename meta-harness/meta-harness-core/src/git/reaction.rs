use crate::shown::ShownName;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::read::{count, strings, text};
use crate::host::each;

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct Reaction {
    pub content: String,
    pub count: u32,
    pub actors: Vec<ShownName>,
    pub mine: bool,
}

pub(super) fn reactions_of(value: &Value) -> Vec<Reaction> {
    each(value)
        .filter(|reaction| count(&reaction["count"]) > 0)
        .map(|reaction| Reaction {
            content: text(&reaction["content"]),
            count: count(&reaction["count"]),
            actors: strings(&reaction["actors"]),
            mine: reaction["viewerHasReacted"] == true,
        })
        .collect()
}
