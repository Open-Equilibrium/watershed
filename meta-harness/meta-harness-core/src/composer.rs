use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::{Attachment, PreviewAnnotation, ReviewComment, annotation, review};

const RECORDS_MAX: usize = 200;
const SERIALIZED_MAX: usize = 16_000_000;

#[derive(Serialize, Deserialize, Debug, Clone, Default)]
#[serde(default)]
pub struct Outgoing {
    pub attachments: Vec<Attachment>,
    pub review_comments: Vec<ReviewComment>,
    pub preview_annotations: Vec<PreviewAnnotation>,
}

pub(crate) fn message(
    text: &str,
    comments: &[ReviewComment],
    annotations: &[PreviewAnnotation],
) -> Result<(String, Option<Value>), String> {
    let mut references = Vec::with_capacity(comments.len() + annotations.len());
    let mut records = Vec::with_capacity(comments.len() + annotations.len());
    for comment in comments {
        let (reference, record) = review::entry(comment)?;
        references.push(reference);
        records.push(record);
    }
    for annotation in annotations {
        let (reference, record) = annotation::entry(annotation);
        references.push(reference);
        records.push(record);
    }
    if records.is_empty() {
        return Ok((text.to_owned(), None));
    }
    if records.len() > RECORDS_MAX {
        return Err(format!(
            "A message carries at most {RECORDS_MAX} context records."
        ));
    }
    let context = json!({"version": 1, "records": records});
    if context.to_string().len() > SERIALIZED_MAX {
        return Err("The context records of a message are too large.".to_owned());
    }
    let body = format!("{} {}", references.join(" "), text.trim());
    Ok((body.trim_end().to_owned(), Some(context)))
}
