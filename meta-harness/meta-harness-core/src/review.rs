use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::util::{clamp, collapse, prefix, truncated};

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ReviewComment {
    pub section_id: String,
    pub section_title: String,
    pub file_path: String,
    pub start_index: u64,
    pub end_index: u64,
    pub range_label: String,
    pub text: String,
    pub diff: String,
    pub fence_language: Option<String>,
}

const LABEL_MAX: usize = 200;
const SECTION_ID_MAX: usize = 255;
const SHORT_MAX: usize = 2_048;
const FENCE_LANGUAGE_MAX: usize = 64;
const TEXT_MAX: usize = 16_000;
const DIFF_MAX: usize = 32_000;
const SAFE_INTEGER_MAX: u64 = (1 << 53) - 1;
const TRUNCATED: &str = "\n… truncated …";

pub(crate) fn entry(comment: &ReviewComment) -> Result<(String, Value), String> {
    if comment.section_id.is_empty() || comment.file_path.is_empty() {
        return Err("A review comment needs a section ID and a file path.".to_owned());
    }
    if comment.end_index < comment.start_index || comment.end_index > SAFE_INTEGER_MAX {
        return Err("A review comment's line range does not fit T3's limits.".to_owned());
    }
    let id = crate::t3::fresh_id("ctx");
    let label = label(comment);
    let reference = format!("[{label}](t3-context://v1/review-comment/{id})");
    let mut record = json!({
        "version": 1,
        "contextId": id,
        "kind": "review-comment",
        "label": label,
        "sectionId": clamp(&comment.section_id, SECTION_ID_MAX),
        "sectionTitle": clamp(&comment.section_title, SHORT_MAX),
        "filePath": clamp(&comment.file_path, SHORT_MAX),
        "startIndex": comment.start_index,
        "endIndex": comment.end_index,
        "rangeLabel": clamp(&comment.range_label, SHORT_MAX),
        "text": truncated(&comment.text, TEXT_MAX, TRUNCATED),
        "diff": truncated(&comment.diff, DIFF_MAX, TRUNCATED),
    });
    if let Some(language) = &comment.fence_language {
        record["fenceLanguage"] = json!(clamp(language, FENCE_LANGUAGE_MAX));
    }
    Ok((reference, record))
}

fn label(comment: &ReviewComment) -> String {
    let name = comment
        .file_path
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or_default();
    let raw = format!("{name} {}", comment.range_label).replace(['[', ']', '\\', '\n', '\r'], " ");
    prefix(&collapse(&raw), LABEL_MAX).trim_end().to_owned()
}
