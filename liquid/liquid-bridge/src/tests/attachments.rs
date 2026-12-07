use meta_harness_core::{Attachment, AttachmentKind};

use crate::api::attachments::{BridgeAttachment, BridgeAttachmentKind};

#[test]
fn an_attachment_keeps_its_kind_identity_and_size_across_the_bridge() {
    let image = Attachment {
        kind: AttachmentKind::Image,
        id: "att-1".to_owned(),
        name: "shot.png".to_owned(),
        mime_type: "image/png".to_owned(),
        size_bytes: 2048,
    };
    let bridged = BridgeAttachment::from(image.clone());
    assert_eq!(bridged.kind, BridgeAttachmentKind::Image);
    assert_eq!(bridged.size_bytes, 2048);
    assert_eq!(Attachment::from(bridged), image);

    let file = Attachment::from(BridgeAttachment {
        kind: BridgeAttachmentKind::File,
        id: "att-2".to_owned(),
        name: "notes.txt".to_owned(),
        mime_type: "text/plain".to_owned(),
        size_bytes: -5,
    });
    assert_eq!(file.kind, AttachmentKind::File);
    assert_eq!(file.size_bytes, 0);
}
