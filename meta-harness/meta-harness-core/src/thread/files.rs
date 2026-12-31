use serde::{Deserialize, Serialize};
use serde_json::json;
use sha2::{Digest, Sha256};

use super::Thread;
use crate::git::FileEntry;
use crate::t3::answer::{Answer, answers};

answers! {
    #[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
    pub struct FileListing of "projects.listEntries" {
        pub entries: Vec<FileEntry>,
        pub truncated: bool,
    }
}

answers! {
    strict
    #[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Default)]
    #[serde(default)]
    pub struct FileContents {
        pub path: String = "relativePath",
        pub text: String = "contents",
        pub truncated: bool,
        pub read_only: bool = "readOnly",
        pub exists: Option<bool>,
    }
}

impl FileContents {
    pub fn revision(text: &str) -> String {
        format!(
            "{}:{}",
            text.encode_utf16().count(),
            crate::util::hex(&Sha256::digest(text))
        )
    }
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct FileAsset {
    pub mime_type: String,
    #[serde(with = "base64_bytes")]
    pub bytes: Vec<u8>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Media {
    Attachment {
        id: String,
        name: String,
        mime_type: String,
    },
    File(String),
}

pub(super) mod base64_bytes {
    use base64::Engine as _;
    use base64::engine::general_purpose::STANDARD;
    use serde::{Deserialize, Deserializer, Serializer};

    pub fn serialize<S: Serializer>(bytes: &[u8], serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&STANDARD.encode(bytes))
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<u8>, D::Error> {
        let text = String::deserialize(deserializer)?;
        STANDARD.decode(text).map_err(serde::de::Error::custom)
    }
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct ContentQuery {
    pub query: String,
    pub limit: u64,
    pub case_sensitive: bool,
    pub whole_word: bool,
    pub regex: bool,
}

answers! {
    strict
    #[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
    pub struct MatchSpan {
        pub start: u64,
        pub end: u64,
    }

    #[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Default)]
    #[serde(default)]
    pub struct ContentMatch {
        pub path: String,
        pub line: u64 = "lineNumber",
        pub text: String = "lineContent",
        pub spans: Vec<MatchSpan> = "matchRanges",
    }

    #[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Default)]
    #[serde(default)]
    pub struct ContentSearch of "projects.searchContents" {
        pub matches: Vec<ContentMatch>,
        pub truncated: bool,
        pub regex_error: Option<String> = "regexFallbackError",
    }
}

impl Thread {
    pub(crate) async fn list_files(&self, directory: Option<&str>) -> Result<FileListing, String> {
        let mut payload = json!({});
        if let Some(directory) = directory {
            payload["directoryPath"] = json!(directory);
        }
        let listed = self.in_folder("projects.listEntries", payload).await?;
        Ok(FileListing::of(&listed))
    }

    pub(crate) async fn read_asset(&self, path: &str) -> Result<FileAsset, String> {
        let fetched = self
            .client
            .asset(
                "file",
                json!({"_tag":"draft-workspace-file","cwd":self.folder(),"path":path}),
            )
            .await?;
        Ok(FileAsset {
            mime_type: fetched.mime_type,
            bytes: fetched.bytes,
        })
    }

    pub(crate) async fn read_media(&self, media: &Media) -> Result<FileAsset, String> {
        let resource = match media {
            Media::Attachment {
                id,
                name,
                mime_type,
            } => json!({"_tag": "attachment", "attachmentId": id, "fileName": name,
                "mimeType": mime_type, "disposition": "inline"}),
            Media::File(path) => {
                json!({"_tag": "media-file", "threadId": self.id, "path": path})
            }
        };
        let fetched = self.client.asset("file", resource).await?;
        Ok(FileAsset {
            mime_type: fetched.mime_type,
            bytes: fetched.bytes,
        })
    }

    pub(crate) async fn search_files(&self, query: &ContentQuery) -> Result<ContentSearch, String> {
        let wanted = json!({
            "query": query.query,
            "limit": query.limit,
            "caseSensitive": query.case_sensitive,
            "wholeWord": query.whole_word,
            "useRegex": query.regex,
        });
        let tag = "projects.searchContents";
        crate::t3::answer::Reply::reply(tag, self.in_folder(tag, wanted).await?)
    }
}
