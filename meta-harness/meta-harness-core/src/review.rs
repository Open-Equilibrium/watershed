use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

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

const LABEL_MAX_CHARS: usize = 200;

pub(crate) fn entry(comment: &ReviewComment) -> (String, Value) {
    let id = crate::t3::fresh_id("ctx");
    let label = label(comment);
    let reference = format!("[{label}](t3-context://v1/review-comment/{id})");
    let mut record = json!({
        "version": 1,
        "contextId": id,
        "kind": "review-comment",
        "label": label,
        "sectionId": comment.section_id,
        "sectionTitle": comment.section_title,
        "filePath": comment.file_path,
        "startIndex": comment.start_index,
        "endIndex": comment.end_index,
        "rangeLabel": comment.range_label,
        "text": comment.text,
        "diff": comment.diff,
    });
    if let Some(language) = &comment.fence_language {
        record["fenceLanguage"] = json!(language);
    }
    (reference, record)
}

fn label(comment: &ReviewComment) -> String {
    let name = comment
        .file_path
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or_default();
    let raw = format!("{name} {}", comment.range_label);
    let cleaned: String = raw
        .chars()
        .map(|c| {
            if matches!(c, '[' | ']' | '\\' | '\n' | '\r') {
                ' '
            } else {
                c
            }
        })
        .collect();
    let collapsed = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
    collapsed.chars().take(LABEL_MAX_CHARS).collect()
}
