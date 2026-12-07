use super::*;
use meta_harness_core::{Attachment, AttachmentKind};

/// The first bytes of a PNG; T3 stores an upload as given and never decodes it on the way in.
const PIXEL: &[u8] = b"\x89PNG\r\n\x1a\nattachment";

fn stored_under(home: &Path, file: &str) -> bool {
    let mut pending = vec![home.to_path_buf()];
    while let Some(folder) = pending.pop() {
        for entry in std::fs::read_dir(folder).unwrap().flatten() {
            let path = entry.path();
            if path.is_dir() {
                pending.push(path);
            } else if path.file_name().is_some_and(|name| name == file) {
                return true;
            }
        }
    }
    false
}

#[tokio::test(flavor = "multi_thread")]
async fn an_uploaded_attachment_is_stored_by_t3_and_rides_the_first_message() {
    let (_dir, repo, home) = fixture();
    let (service, host) = start_service(&home).await;
    let project = host.project(&repo).await.unwrap();

    let attachment: Attachment = host
        .upload_attachment(AttachmentKind::Image, "pixel.png", "image/png", PIXEL)
        .await
        .unwrap();
    assert_eq!(attachment.kind, AttachmentKind::Image);
    assert_eq!(attachment.size_bytes, PIXEL.len() as u64);
    assert!(
        stored_under(&home, &format!("{}.png", attachment.id)),
        "T3 keeps the upload in its attachment store"
    );

    let mut start = start("Read the picture", worktree(), Permissions::FullAccess);
    start.attachments = vec![attachment];
    let thread = project.start(start).await.unwrap();
    wait(&thread, completed(1)).await;
    service.stop().await;
}
