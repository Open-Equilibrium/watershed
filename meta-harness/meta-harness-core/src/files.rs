use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::git::{FileEntry, text};
use crate::t3::Client;

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct Listing {
    pub entries: Vec<FileEntry>,
    pub truncated: bool,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct FileContents {
    pub path: String,
    pub text: String,
    pub truncated: bool,
    pub read_only: bool,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct FileAsset {
    pub mime_type: String,
    #[serde(with = "base64_bytes")]
    pub bytes: Vec<u8>,
}

mod base64_bytes {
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

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
pub struct Span {
    pub start: u64,
    pub end: u64,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct ContentMatch {
    pub path: String,
    pub line: u64,
    pub text: String,
    pub spans: Vec<Span>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct ContentSearch {
    pub matches: Vec<ContentMatch>,
    pub truncated: bool,
    pub regex_error: Option<String>,
}

#[derive(Clone)]
pub struct Files {
    client: Client,
    cwd: String,
}

impl Files {
    pub(crate) fn new(client: Client, cwd: String) -> Self {
        Self { client, cwd }
    }

    pub async fn list(&self, directory: Option<&str>) -> Result<Listing, String> {
        let mut payload = json!({"cwd": self.cwd});
        if let Some(directory) = directory {
            payload["directoryPath"] = json!(directory);
        }
        let result = self.client.call("projects.listEntries", payload).await?;
        Ok(Listing {
            entries: result["entries"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|entry| FileEntry {
                    path: text(&entry["path"]),
                    directory: entry["kind"] == "directory",
                    ignored: entry["ignored"].as_bool().unwrap_or_default(),
                })
                .collect(),
            truncated: result["truncated"].as_bool().unwrap_or_default(),
        })
    }

    pub async fn asset(&self, path: &str) -> Result<FileAsset, String> {
        let created = self
            .client
            .call(
                "assets.createUrl",
                json!({"resource": {"_tag": "draft-workspace-file", "cwd": self.cwd, "path": path}}),
            )
            .await?;
        let url = created["relativeUrl"]
            .as_str()
            .ok_or("T3 gave no address for the file")?;
        let fetched = self.client.get(url).await?;
        Ok(FileAsset {
            mime_type: fetched.mime_type,
            bytes: fetched.bytes,
        })
    }

    pub async fn read(&self, path: &str) -> Result<FileContents, String> {
        let result = self
            .client
            .call(
                "projects.readFile",
                json!({"cwd": self.cwd, "relativePath": path}),
            )
            .await?;
        Ok(FileContents {
            path: text(&result["relativePath"]),
            text: text(&result["contents"]),
            truncated: result["truncated"].as_bool().unwrap_or_default(),
            read_only: result["readOnly"].as_bool().unwrap_or_default(),
        })
    }

    pub async fn write(&self, path: &str, contents: &str) -> Result<(), String> {
        self.client
            .call(
                "projects.writeFile",
                json!({"cwd": self.cwd, "relativePath": path, "contents": contents}),
            )
            .await
            .map(|_| ())
    }

    pub async fn search(&self, query: &ContentQuery) -> Result<ContentSearch, String> {
        let result = self
            .client
            .call(
                "projects.searchContents",
                json!({
                    "cwd": self.cwd,
                    "query": query.query,
                    "limit": query.limit,
                    "caseSensitive": query.case_sensitive,
                    "wholeWord": query.whole_word,
                    "useRegex": query.regex,
                }),
            )
            .await?;
        Ok(ContentSearch {
            matches: result["matches"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|found| ContentMatch {
                    path: text(&found["path"]),
                    line: found["lineNumber"].as_u64().unwrap_or_default(),
                    text: text(&found["lineContent"]),
                    spans: found["matchRanges"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .map(|range| Span {
                            start: range["start"].as_u64().unwrap_or_default(),
                            end: range["end"].as_u64().unwrap_or_default(),
                        })
                        .collect(),
                })
                .collect(),
            truncated: result["truncated"].as_bool().unwrap_or_default(),
            regex_error: result["regexFallbackError"].as_str().map(str::to_owned),
        })
    }
}
