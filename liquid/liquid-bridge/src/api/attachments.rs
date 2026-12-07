use meta_harness_core::{Attachment, AttachmentKind};

/// A file a message sends with its turn, uploaded to T3's attachment store first (T3 Code's
/// composer attachment). The bytes stay with T3 once uploaded; Liquid keeps only this id.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeAttachmentKind {
    Image,
    File,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeAttachment {
    pub kind: BridgeAttachmentKind,
    pub id: String,
    pub name: String,
    pub mime_type: String,
    pub size_bytes: i64,
}

impl From<BridgeAttachmentKind> for AttachmentKind {
    fn from(kind: BridgeAttachmentKind) -> Self {
        match kind {
            BridgeAttachmentKind::Image => Self::Image,
            BridgeAttachmentKind::File => Self::File,
        }
    }
}

impl From<Attachment> for BridgeAttachment {
    fn from(attachment: Attachment) -> Self {
        Self {
            kind: match attachment.kind {
                AttachmentKind::Image => BridgeAttachmentKind::Image,
                AttachmentKind::File => BridgeAttachmentKind::File,
            },
            id: attachment.id,
            name: attachment.name,
            mime_type: attachment.mime_type,
            size_bytes: i64::try_from(attachment.size_bytes).unwrap_or(i64::MAX),
        }
    }
}

impl From<BridgeAttachment> for Attachment {
    fn from(attachment: BridgeAttachment) -> Self {
        Self {
            kind: attachment.kind.into(),
            id: attachment.id,
            name: attachment.name,
            mime_type: attachment.mime_type,
            size_bytes: u64::try_from(attachment.size_bytes).unwrap_or_default(),
        }
    }
}
