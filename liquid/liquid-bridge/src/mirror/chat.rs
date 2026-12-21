use liquid_core::{Chat, ChatThread};

use super::{mirrors, same_fields};
use crate::api::chat::{BridgeChat, BridgeChatThread};

same_fields! {
    BridgeChatThread = ChatThread { address, environment, thread, title }
}

mirrors! {
    (chat: Chat) -> BridgeChat { thread, height }
}
