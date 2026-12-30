use crate::mirror::Mirror;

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

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeEmbed {
    pub name: String,
    pub address: String,
}

#[flutter_rust_bridge::frb(sync)]
#[must_use]
pub fn can_embed(embed: BridgeEmbed) -> bool {
    let embed: liquid_core::Embed = embed.mirror();
    embed.checked().is_ok()
}
