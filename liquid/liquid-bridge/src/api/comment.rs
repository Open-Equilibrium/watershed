use super::history::BridgeActor;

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
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeComments {
    pub open: i64,
    pub resolved: i64,
    pub comments: Vec<BridgeComment>,
}
