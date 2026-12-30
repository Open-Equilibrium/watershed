use meta_harness_core::AttachmentKind;
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeAttachment {
    pub kind: AttachmentKind,
    pub id: String,
    pub name: String,
    pub shown: String,
    pub mime_type: String,
    pub size_bytes: i64,
}
