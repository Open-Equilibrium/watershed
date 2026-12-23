use liquid_core::PageId;

use super::automation::{BridgeNamedAgent, BridgeWorker};
use super::history::BridgeActor;
use super::replica::LiquidWorkspace;
use super::workspace::BridgeApplied;
use crate::given::given;
use crate::message::message;
use crate::mirror::Mirror;
use crate::threads;

const ELSEWHERE: &str = "only an agent on this computer can answer a comment";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeMentioned {
    pub host: String,
    pub host_name: String,
    pub agent: BridgeNamedAgent,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeComment {
    pub id: String,
    pub author: BridgeActor,
    pub host: Option<String>,
    pub thread: Option<String>,
    pub at: i64,
    pub text: String,
    pub edited: bool,
    pub answers: Option<String>,
    pub resolved: bool,
    pub asked: Vec<BridgeWorker>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeComments {
    pub open: i64,
    pub resolved: i64,
    pub comments: Vec<BridgeComment>,
}

impl LiquidWorkspace {
    pub fn mention(
        &self,
        page: String,
        text: String,
        answers: Option<String>,
        agents: Vec<BridgeMentioned>,
    ) -> Result<BridgeApplied, String> {
        let page: PageId = given(&page, "page")?;
        let answers = answers.map(|top| given(&top, "comment")).transpose()?;
        let here = threads::host();
        if agents.iter().any(|to| here.as_ref() != Some(&to.host)) {
            return Err(ELSEWHERE.into());
        }
        let agents: Vec<_> = agents.mirror();
        self.change(|workspace, owner| {
            workspace.mention(owner, &page, &text, answers.as_ref(), &agents)
        })
        .map(Mirror::mirror)
        .map_err(message)
    }
}
