//! The files a message sends with a turn: T3 Code's attachments. Meta-Harness uploads their bytes to
//! T3's own attachment store and passes T3's ids with the message; nothing else keeps a copy.

use serde::{Deserialize, Serialize};

/// The image types T3 sends to a provider as images; any other file goes as a file.
pub const IMAGE_TYPES: [&str; 4] = ["image/gif", "image/jpeg", "image/png", "image/webp"];
pub const MAX_IMAGE_BYTES: u64 = 10 * 1024 * 1024;
pub const MAX_FILE_BYTES: u64 = 50 * 1024 * 1024;

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum AttachmentKind {
    Image,
    File,
}

/// A stored upload, in the shape T3's `message.dispatch` takes.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Attachment {
    #[serde(rename = "type")]
    pub kind: AttachmentKind,
    pub id: String,
    pub name: String,
    pub mime_type: String,
    pub size_bytes: u64,
}

/// Refuses what T3 refuses, before any byte is sent. `mime` is compared lowercase, as T3 does.
pub fn check_upload(kind: AttachmentKind, name: &str, mime: &str, size: u64) -> Result<(), String> {
    if name.trim().is_empty() || name.chars().count() > 255 {
        return Err("An attachment needs a name of up to 255 characters.".to_owned());
    }
    let mime = mime.to_ascii_lowercase();
    let limit = match kind {
        AttachmentKind::Image if !IMAGE_TYPES.contains(&mime.as_str()) => {
            return Err(format!(
                "'{name}' is not a supported image type. Attach GIF, JPEG, PNG, or WebP images."
            ));
        }
        AttachmentKind::Image => MAX_IMAGE_BYTES,
        AttachmentKind::File if mime.trim().is_empty() => {
            return Err(format!("'{name}' has no file type."));
        }
        AttachmentKind::File => MAX_FILE_BYTES,
    };
    if size == 0 {
        return Err(format!("'{name}' is empty or could not be read."));
    }
    if size > limit {
        return Err(format!(
            "'{name}' exceeds the {} MB attachment limit.",
            limit / (1024 * 1024)
        ));
    }
    Ok(())
}
