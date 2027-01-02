use liquid_core::{KnownAgents, LinkKind, NamedAgent, PageId};

use super::automation::BridgeWorker;
use super::history::BridgeActor;
use super::replica::LiquidWorkspace;
use super::workspace::BridgeApplied;
use crate::given::given;
use crate::message::message;
use crate::mirror::Mirror;
use crate::threads;

const ELSEWHERE: &str = "only an agent on this computer can answer a comment";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeKnownAgents {
    pub host: String,
    pub host_name: String,
    pub agents: Vec<NamedAgent>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeComment {
    pub id: String,
    pub author: BridgeActor,
    pub host: Option<String>,
    pub thread: Option<String>,
    pub at: i64,
    pub text: String,
    pub quote: Option<BridgeCommentQuote>,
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

#[flutter_rust_bridge::frb(sync)]
pub fn mentioned_names(text: String) -> Vec<String> {
    let names = liquid_core::mentioned_names(&text);
    names.into_iter().map(str::to_owned).collect()
}

#[flutter_rust_bridge::frb(sync)]
pub fn comment_parts(text: String) -> Vec<(String, Option<String>, bool)> {
    liquid_core::comment_parts(&text)
        .map(|(shown, url, mention)| (shown.to_owned(), url.map(Into::into), mention))
        .collect()
}

pub type BridgeCommentQuote = (String, String, Vec<(String, bool)>);

impl LiquidWorkspace {
    pub fn know_agents(&self, agents: BridgeKnownAgents) -> Result<(), String> {
        if threads::host().as_ref() != Some(&agents.host) {
            return Err(ELSEWHERE.into());
        }
        let mut state = self.writable().map_err(message)?;
        state
            .workspace
            .know_agents(&agents.mirror())
            .map_err(message)
    }

    pub fn known_agents(&self) -> Result<Option<BridgeKnownAgents>, String> {
        self.ask(|workspace| workspace.known_agents())
            .map(Mirror::mirror)
    }

    pub fn mention_denial(&self, page: String, agent: String) -> Result<Option<String>, String> {
        let page: PageId = given(&page, "page")?;
        self.ask(|workspace| workspace.mention_denial(&agent, &page))
    }

    pub fn mention(
        &self,
        page: String,
        text: String,
        answers: Option<String>,
        quote: Option<BridgeCommentQuote>,
    ) -> Result<BridgeApplied, String> {
        let page: PageId = given(&page, "page")?;
        let answers = answers.map(|top| given(&top, "comment")).transpose()?;
        self.change(|workspace, owner| {
            let known = workspace.known_agents()?;
            let offered = known.map(KnownAgents::offered).unwrap_or_default();
            workspace.mention(owner, &page, &text, answers.as_ref(), &offered, quote)
        })
        .map(Mirror::mirror)
        .map_err(message)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeLinkSource {
    pub id: String,
    pub title: String,
    pub kind: LinkKind,
    pub context: String,
    pub icon: String,
    pub sentence: String,
    pub start: i64,
    pub end: i64,
    pub block: String,
    pub offset: i64,
    pub author: Option<BridgeActor>,
    pub count: i64,
    pub rows: Vec<String>,
}
