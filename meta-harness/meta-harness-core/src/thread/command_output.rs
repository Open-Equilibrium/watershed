use serde_json::json;

use super::Thread;
use crate::event::ItemId;
use crate::t3::{Failure, Subscription};

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct CommandOutputFrame {
    pub kind: CommandOutputKind,
    pub text: String,
    pub truncated: bool,
    pub running: bool,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum CommandOutputKind {
    Replace,
    Append,
}

pub struct CommandOutput(Subscription);

impl CommandOutput {
    pub async fn recv(&mut self) -> Result<Option<CommandOutputFrame>, String> {
        match self.0.recv().await {
            Some(value) => serde_json::from_value(value)
                .map(Some)
                .map_err(|error| format!("T3 sent command output unexpectedly: {error}")),
            None => match self.0.failure() {
                Some(Failure::Refused(error, _)) => Err(error),
                Some(Failure::ConnectionLost) => Err("T3 closed the connection.".to_owned()),
                None => Ok(None),
            },
        }
    }
}

impl Thread {
    pub async fn command_output(&self, item: ItemId) -> Result<CommandOutput, String> {
        let target = {
            let state = self.state();
            let id = state
                .items
                .iter()
                .find_map(|(id, known)| (*known == item).then_some(id.as_str()));
            let projection = &state.projection;
            projection
                .turn_items
                .iter()
                .chain(&projection.inherited)
                .chain(state.reads.passed())
                .find(|record| record["type"] == "command_execution" && record["id"].as_str() == id)
                .map(|record| json!({"threadId": record["threadId"], "itemId": record["id"]}))
        }
        .ok_or("This command is not in the thread.")?;
        Ok(CommandOutput(
            self.client
                .stream("orchestration.subscribeCommandOutput", target)
                .await?,
        ))
    }
}
