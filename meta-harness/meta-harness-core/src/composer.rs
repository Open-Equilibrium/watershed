use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::{
    Attachment, PreviewAnnotation, ReviewComment, ThreadReference, annotation, review,
    thread_reference,
};

const RECORDS_MAX: usize = 200;
const SERIALIZED_MAX: usize = 16_000_000;

#[derive(Serialize, Deserialize, Debug, Clone, Default)]
pub struct Outgoing {
    pub attachments: Vec<Attachment>,
    pub review_comments: Vec<ReviewComment>,
    pub preview_annotations: Vec<PreviewAnnotation>,
    pub threads: Vec<ThreadReference>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<Box<crate::ModelChoice>>,
    pub fresh: bool,
    pub compact: bool,
}

pub(crate) fn message(text: &str, outgoing: &Outgoing) -> Result<(String, Option<Value>), String> {
    let Outgoing {
        review_comments: comments,
        preview_annotations: annotations,
        attachments,
        threads,
        ..
    } = outgoing;
    let too_many = || format!("A message carries at most {RECORDS_MAX} context records.");
    if comments.len() + annotations.len() + threads.len() > RECORDS_MAX {
        return Err(too_many());
    }
    let shots: Vec<Option<Value>> = annotations
        .iter()
        .map(|annotation| annotation::screenshot(annotation, attachments))
        .collect();
    let count = comments.len() + annotations.len() + threads.len() + shots.iter().flatten().count();
    if count > RECORDS_MAX {
        return Err(too_many());
    }
    let mut references = Vec::with_capacity(count);
    let mut records = Vec::with_capacity(count);
    for comment in comments {
        let (reference, record) = review::entry(comment)?;
        references.push(reference);
        records.push(record);
    }
    for (annotation, shot) in annotations.iter().zip(shots) {
        let (reference, record) = annotation::entry(annotation, shot.as_ref());
        references.push(reference);
        records.push(record);
        records.extend(shot);
    }
    for thread in threads {
        let (reference, record) = thread_reference::entry(thread);
        references.push(reference);
        records.push(record);
    }
    if records.is_empty() {
        return Ok((text.to_owned(), None));
    }
    let mut context = json!({"version": 1, "records": []});
    context["records"] = Value::Array(records);
    if !crate::util::json_fits(&context, SERIALIZED_MAX) {
        return Err("The context records of a message are too large.".to_owned());
    }
    let body = format!("{} {}", references.join(" "), text.trim());
    Ok((body.trim_end().to_owned(), Some(context)))
}
