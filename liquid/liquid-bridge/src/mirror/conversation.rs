use liquid_core::{Conversation, ConversationThread};

use super::{mirrors, same_fields};
use crate::api::conversation::{BridgeConversation, BridgeConversationThread};

same_fields! {
    BridgeConversationThread = ConversationThread { address, environment, thread, title }
}

mirrors! {
    (conversation: Conversation) -> BridgeConversation { thread, height }
}
