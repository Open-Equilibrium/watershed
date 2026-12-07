use std::time::Duration;

use serde_json::json;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

use super::Host;
use crate::attachments::{Attachment, AttachmentKind, check_upload};
use crate::git::text;

/// T3's own upload window (T3 Code's client waits five minutes too).
const UPLOAD_TIMEOUT: Duration = Duration::from_secs(5 * 60);
const UPLOAD_ROUTE: &str = "/api/attachments/upload/";

impl Host {
    /// Uploads one file to T3's attachment store and returns the id a message sends with (T3 Code's
    /// composer upload). The bytes go only to T3's loopback address.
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
        let minted = self
            .client
            .call("attachments.createUploadUrl", request)
            .await?;
        let id = text(&minted["attachmentId"]);
        if id.is_empty() {
            return Err("T3 did not give the attachment an id.".to_owned());
        }
        post_upload(&self.origin, &text(&minted["relativeUrl"]), bytes).await?;
        Ok(Attachment {
            kind,
            id,
            name: name.to_owned(),
            mime_type: mime,
            size_bytes: size,
        })
    }

    /// Deletes an upload the person removed before sending, so its bytes leave T3's store.
    pub async fn discard_attachment(&self, id: &str) -> Result<(), String> {
        self.client
            .call("attachments.delete", json!({"attachmentId": id}))
            .await
            .map(drop)
    }
}

/// Posts the bytes to T3's signed route on its loopback address and expects T3's 204.
async fn post_upload(origin: &str, relative: &str, bytes: &[u8]) -> Result<(), String> {
    let address = origin
        .strip_prefix("http://")
        .ok_or_else(|| "T3 does not listen on loopback http.".to_owned())?;
    let token = relative.strip_prefix(UPLOAD_ROUTE).unwrap_or_default();
    if token.is_empty()
        || !token
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'))
    {
        return Err("T3 gave an upload address Meta-Harness does not use.".to_owned());
    }
    let exchange = async {
        let mut stream = TcpStream::connect(address).await?;
        let head = format!(
            "POST {relative} HTTP/1.1\r\nHost: {address}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            bytes.len()
        );
        stream.write_all(head.as_bytes()).await?;
        stream.write_all(bytes).await?;
        let mut reply = Vec::new();
        stream.read_to_end(&mut reply).await?;
        std::io::Result::Ok(reply)
    };
    let reply = tokio::time::timeout(UPLOAD_TIMEOUT, exchange)
        .await
        .map_err(|_| "The attachment upload to T3 timed out.".to_owned())?
        .map_err(|e| format!("The attachment upload to T3 failed: {e}"))?;
    if reply.starts_with(b"HTTP/1.1 204") {
        Ok(())
    } else {
        Err("T3 refused the attachment upload.".to_owned())
    }
}
