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
    pub shown: String,
    pub mime_type: String,
    pub size_bytes: i64,
}
