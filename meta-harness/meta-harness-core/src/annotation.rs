use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PreviewAnnotation {
    pub page_url: String,
    pub page_title: Option<String>,
    pub comment: String,
    pub elements: Vec<PreviewElement>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PreviewElement {
    pub id: String,
    pub selector: Option<String>,
    pub tag_name: String,
    pub html_preview: String,
    pub styles: String,
    pub rect: PreviewRect,
}

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq)]
pub struct PreviewRect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

const LABEL_COMMENT_MAX: usize = 48;
const LABEL_MAX: usize = 200;
const SHORT_MAX: usize = 2_048;
const TAG_MAX: usize = 255;
const COMMENT_MAX: usize = 8_000;
const HTML_MAX: usize = 4_000;
const STYLES_MAX: usize = 4_000;
const ELEMENTS_MAX: usize = 50;
const TRUNCATED: &str = " … truncated …";

pub(crate) fn entry(annotation: &PreviewAnnotation) -> (String, Value) {
    let id = crate::t3::fresh_id("preview-annotation");
    let label = label(annotation);
    let reference = format!("[{label}](t3-context://v1/preview-annotation/{id})");
    let kept: Vec<(&PreviewElement, Value)> = annotation
        .elements
        .iter()
        .filter_map(|element| {
            element_details(element, annotation).map(|details| (element, details))
        })
        .take(ELEMENTS_MAX)
        .collect();
    let mut record = json!({
        "version": 1,
        "contextId": id,
        "kind": "preview-annotation",
        "label": label,
        "annotationId": id,
        "pageUrl": clamp(&annotation.page_url, SHORT_MAX),
        "pageTitle": annotation.page_title.as_deref().map(|title| clamp(title, SHORT_MAX)),
        "comment": truncated(annotation.comment.trim(), COMMENT_MAX),
        "targetSummary": summary(annotation.elements.len()),
        "styleChanges": [],
    });
    if !kept.is_empty() {
        record["elements"] = kept.iter().map(|(_, details)| details.clone()).collect();
        record["elementIds"] = kept.iter().map(|(element, _)| element.id.clone()).collect();
    }
    (reference, record)
}

fn label(annotation: &PreviewAnnotation) -> String {
    let comment = collapse(annotation.comment.trim());
    let raw = if comment.is_empty() {
        annotation
            .page_title
            .as_deref()
            .map(str::trim)
            .filter(|title| !title.is_empty())
            .unwrap_or("Preview annotation")
            .to_owned()
    } else if units(&comment) <= LABEL_COMMENT_MAX {
        comment
    } else {
        format!("{}…", prefix(&comment, LABEL_COMMENT_MAX - 1).trim_end())
    };
    let cleaned = collapse(&raw.replace(['[', ']', '\\', '\r', '\n'], " "));
    let label = prefix(&cleaned, LABEL_MAX);
    if label.is_empty() {
        "preview-annotation".to_owned()
    } else {
        label.to_owned()
    }
}

fn element_details(element: &PreviewElement, annotation: &PreviewAnnotation) -> Option<Value> {
    let tag = element.tag_name.trim().to_lowercase();
    if tag.is_empty() {
        return None;
    }
    let selector = element
        .selector
        .as_deref()
        .map(str::trim)
        .filter(|selector| !selector.is_empty());
    Some(json!({
        "pageUrl": clamp(annotation.page_url.trim(), SHORT_MAX),
        "pageTitle": annotation
            .page_title
            .as_deref()
            .map(|title| clamp(title.trim(), SHORT_MAX)),
        "tagName": clamp(&tag, TAG_MAX),
        "selector": selector.map(|selector| clamp(selector, SHORT_MAX)),
        "htmlPreview": clamp(&normalized(&element.html_preview), HTML_MAX),
        "componentName": null,
        "source": null,
        "styles": clamp(&normalized(&element.styles), STYLES_MAX),
    }))
}

fn summary(elements: usize) -> String {
    match elements {
        0 => String::new(),
        1 => "1 selected element".to_owned(),
        count => format!("{count} selected elements"),
    }
}

fn normalized(text: &str) -> String {
    text.replace("\r\n", "\n").trim_matches('\n').to_owned()
}

fn collapse(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn units(text: &str) -> usize {
    text.encode_utf16().count()
}

fn prefix(text: &str, max: usize) -> &str {
    let mut used = 0;
    for (index, character) in text.char_indices() {
        used += character.len_utf16();
        if used > max {
            return &text[..index];
        }
    }
    text
}

fn clamp(text: &str, max: usize) -> String {
    if units(text) <= max {
        text.to_owned()
    } else {
        format!("{}…", prefix(text, max - 1))
    }
}

fn truncated(text: &str, max: usize) -> String {
    if units(text) <= max {
        text.to_owned()
    } else {
        format!(
            "{}{TRUNCATED}",
            prefix(text, max - TRUNCATED.encode_utf16().count())
        )
    }
}
