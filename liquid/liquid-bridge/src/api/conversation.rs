#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeConversationThread {
    pub address: Option<String>,
    pub environment: String,
    pub thread: String,
    pub title: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeConversation {
    pub thread: Option<BridgeConversationThread>,
    pub height: Option<i64>,
}
