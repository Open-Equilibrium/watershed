#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeChatThread {
    pub address: Option<String>,
    pub environment: String,
    pub thread: String,
    pub title: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeChat {
    pub thread: Option<BridgeChatThread>,
    pub height: Option<i64>,
}
