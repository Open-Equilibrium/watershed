use serde_json::json;

use super::Host;
use crate::attachments::{Attachment, AttachmentKind, check_upload};
use crate::t3::answer::text;

const UPLOAD_ROUTE: &str = "/api/attachments/upload/";

impl Host {
    pub async fn upload_attachment(
        &self,
        kind: AttachmentKind,
        name: &str,
        mime: &str,
        bytes: &[u8],
    ) -> Result<Attachment, String> {
        let size = u64::try_from(bytes.len()).unwrap_or(u64::MAX);
        check_upload(kind, name, mime, size)?;
        let mime = mime.to_ascii_lowercase();
        let mut request = json!({"name": name, "mimeType": mime, "sizeBytes": size});
        if kind == AttachmentKind::File {
            request["type"] = json!("file");
        }
        let minted = self.ask("attachments.createUploadUrl", request).await?;
        let id = text(&minted["attachmentId"]);
        if id.is_empty() {
            return Err("T3 did not give the attachment an id.".to_owned());
        }
        let address = text(&minted["relativeUrl"]);
        self.client
            .http
            .upload(upload_route(&address)?, bytes)
            .await?;
        Ok(Attachment {
            kind,
            id,
            name: name.to_owned(),
            mime_type: mime,
            size_bytes: size,
        })
    }
}

fn upload_route(relative: &str) -> Result<&str, String> {
    let pass = relative.strip_prefix(UPLOAD_ROUTE).unwrap_or_default();
    let plain = |b: u8| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.');
    if pass.is_empty() || !pass.bytes().all(plain) {
        return Err("T3 gave an upload address Meta-Harness does not use.".to_owned());
    }
    Ok(relative)
}
