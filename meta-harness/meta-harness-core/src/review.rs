//! A diff line comment the person writes in Liquid, sent as T3 Code's review-comment context
//! (ADR-0350): the record T3 stores with the message and the reference the message text carries.

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// One commented range of a diff, in the fields of T3's `review-comment` composer record.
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

/// The message text with one T3 reference per comment ahead of it, and the context T3 stores.
pub(crate) fn message(text: &str, comments: &[ReviewComment]) -> (String, Option<Value>) {
    if comments.is_empty() {
        return (text.to_owned(), None);
    }
    let mut references = Vec::with_capacity(comments.len());
    let mut records = Vec::with_capacity(comments.len());
    for comment in comments {
        let id = crate::t3::fresh_id("ctx");
        let label = label(comment);
        references.push(format!("[{label}](t3-context://v1/review-comment/{id})"));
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
        records.push(record);
    }
    let body = format!("{} {}", references.join(" "), text.trim());
    (
        body.trim_end().to_owned(),
        Some(json!({"version": 1, "records": records})),
    )
}

/// T3's label: the file's name and the range, as the composer chip shows it.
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
