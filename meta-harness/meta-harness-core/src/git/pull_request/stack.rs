use crate::shown::ShownName;
use serde_json::{Value, json};

use crate::git::Git;
use crate::git::read::{list, number, optional, shown, text};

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
    pub head: ShownName,
    pub head_sha: Option<String>,
    pub state: String,
    pub draft: bool,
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

impl Git {
    pub async fn pull_request_stack(
        &self,
        pull_request: u64,
    ) -> Result<Option<PullRequestStack>, String> {
        let stack = self
            .on_pull_request(pull_request, "stack", json!({}))
            .await?;
        Ok(stack.is_object().then(|| PullRequestStack {
            number: number(&stack["number"]),
            base: shown(&stack["base"]),
            layers: list(&stack["layers"], |layer| StackLayer {
                number: number(&layer["number"]),
                title: optional(&layer["title"]),
                head: shown(&layer["headBranch"]),
                head_sha: optional(&layer["headSha"]),
                state: text(&layer["state"]),
                draft: layer["isDraft"] == true,
            }),
        }))
    }
}
