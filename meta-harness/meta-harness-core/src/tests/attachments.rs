use crate::attachments::{AttachmentKind::*, MAX_FILE_BYTES, MAX_IMAGE_BYTES, check_upload};

#[test]
fn an_upload_is_refused_where_t3_refuses_it() {
    assert!(check_upload(Image, "a.png", "image/png", MAX_IMAGE_BYTES).is_ok());
    assert!(check_upload(Image, "a.png", "image/png", MAX_IMAGE_BYTES + 1).is_err());
    assert!(check_upload(Image, "a.bmp", "image/bmp", 1).is_err());
    assert!(check_upload(File, "a.pdf", "application/pdf", MAX_FILE_BYTES).is_ok());
    assert!(check_upload(File, "a.pdf", "application/pdf", MAX_FILE_BYTES + 1).is_err());
    assert!(check_upload(File, "empty.txt", "text/plain", 0).is_err());
    assert!(check_upload(File, " ", "text/plain", 1).is_err());
}
