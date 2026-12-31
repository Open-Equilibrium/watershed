use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::shown::ShownName;
use crate::t3::answer::{Answer, answers};

answers! {
    #[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
    pub struct Reaction {
        pub content: String,
        pub count: u32,
        pub actors: Vec<ShownName>,
        pub mine: bool = "viewerHasReacted",
    }
}

pub(super) fn reactions_of(value: &Value) -> Vec<Reaction> {
    let mut reactions: Vec<Reaction> = Answer::of(value);
    reactions.retain(|reaction| reaction.count > 0);
    reactions
}
