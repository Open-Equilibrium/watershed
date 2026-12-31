use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::{Attachment, ReviewComment, ThreadReference, review, thread_reference};

const RECORDS_MAX: usize = 200;
const SERIALIZED_MAX: usize = 16_000_000;

#[derive(Serialize, Deserialize, Debug, Clone, Default)]
pub struct Outgoing {
    pub attachments: Vec<Attachment>,
    pub review_comments: Vec<ReviewComment>,
    pub threads: Vec<ThreadReference>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<Box<crate::ModelChoice>>,
    pub fresh: bool,
    pub compact: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub send_id: Option<String>,
}

pub(crate) fn message(text: &str, outgoing: &Outgoing) -> Result<(String, Option<Value>), String> {
    let Outgoing {
        review_comments: comments,
        threads,
        ..
    } = outgoing;
    let count = comments.len() + threads.len();
    if count > RECORDS_MAX {
        return Err(format!(
            "A message carries at most {RECORDS_MAX} context records."
        ));
    }
    let mut references = Vec::with_capacity(count);
    let mut records = Vec::with_capacity(count);
    for comment in comments {
        let (reference, record) = review::entry(comment)?;
        references.push(reference);
        records.push(record);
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
