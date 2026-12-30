use crate::shown::ShownName;
use serde_json::{Value, json};

use crate::t3::answer::answers;

answers! {
    #[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
    pub struct PullRequestStack {
        pub number: u64,
        pub base: ShownName,
        pub layers: Vec<StackLayer>,
    }

    #[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
    pub struct StackLayer {
        pub number: u64,
        pub title: Option<ShownName>,
        pub head: ShownName = "headBranch",
        pub head_sha: Option<String> = "headSha",
        pub state: String,
        pub draft: bool = "isDraft",
    }
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct StackHeads {
    pub number: u64,
    pub heads: Vec<(u64, String)>,
}

impl StackHeads {
    pub(super) fn to_t3(&self) -> Value {
        self.heads
            .iter()
            .map(|(number, head)| json!({"number": number, "headSha": head}))
            .collect()
    }
}
