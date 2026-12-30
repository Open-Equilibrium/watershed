use liquid_core::{Conversation, ConversationThread, Embed};

use super::{mirrors, same_fields};
use crate::api::conversation::{BridgeConversation, BridgeConversationThread, BridgeEmbed};

same_fields! {
    BridgeConversationThread = ConversationThread { address, environment, thread, title }
    BridgeEmbed = Embed { name, address }
}

mirrors! {
    (conversation: Conversation) -> BridgeConversation { thread, height }
}
