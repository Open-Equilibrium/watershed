use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::util::{TRUNCATED, clamp, collapse, prefix, truncated, units};
use crate::{Attachment, AttachmentKind};

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PreviewAnnotation {
    pub page_url: String,
    pub page_title: Option<String>,
    pub comment: String,
    pub elements: Vec<PreviewElement>,
    #[serde(default)]
    pub region_count: u32,
    #[serde(default)]
    pub stroke_count: u32,
    #[serde(default)]
    pub screenshot: Option<String>,
    #[serde(default)]
    pub style_changes: Vec<PreviewStyleChange>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PreviewStyleChange {
    pub target_id: String,
    pub selector: Option<String>,
    pub property: String,
    pub previous_value: String,
    pub value: String,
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
const STYLE_CHANGES_MAX: usize = 200;

pub(crate) fn screenshot(
    annotation: &PreviewAnnotation,
    attachments: &[Attachment],
) -> Option<Value> {
    let name = annotation.screenshot.as_deref()?;
    let mut named = attachments
        .iter()
        .filter(|attachment| attachment.kind == AttachmentKind::Image && attachment.name == name);
    let shot = named.next()?;
    if named.next().is_some() {
        return None;
    }
    Some(json!({
        "version": 1,
        "contextId": crate::t3::fresh_id("image"),
        "kind": "image",
        "label": prefix(&shot.name, LABEL_MAX),
        "attachmentId": shot.id,
        "name": shot.name,
        "mimeType": shot.mime_type,
        "sizeBytes": shot.size_bytes,
    }))
}

pub(crate) fn entry(annotation: &PreviewAnnotation, screenshot: Option<&Value>) -> (String, Value) {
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
    let changes =
        &annotation.style_changes[..annotation.style_changes.len().min(STYLE_CHANGES_MAX)];
    let mut record = json!({
        "version": 1,
        "contextId": id,
        "kind": "preview-annotation",
        "label": label,
        "annotationId": id,
        "pageUrl": clamp(&annotation.page_url, SHORT_MAX),
        "pageTitle": annotation.page_title.as_deref().map(|title| clamp(title, SHORT_MAX)),
        "comment": truncated(annotation.comment.trim(), COMMENT_MAX, TRUNCATED),
        "targetSummary": summary(kept.len(), annotation),
        "styleChanges": changes.iter().map(|change| clamp(&format!(
            "{}: {} → {}",
            change.property,
            if change.previous_value.is_empty() { "(unset)" } else { &change.previous_value },
            change.value
        ), SHORT_MAX)).collect::<Vec<_>>(),
        "styleChangeDetails": changes.iter().map(|change| json!({
            "targetId": clamp(&change.target_id, SHORT_MAX),
            "selector": change.selector.as_deref().map(|selector| clamp(selector, SHORT_MAX)),
            "property": clamp(&change.property, SHORT_MAX),
            "previousValue": clamp(&change.previous_value, STYLES_MAX),
            "value": clamp(&change.value, STYLES_MAX),
        })).collect::<Vec<_>>(),
    });
    if let Some(image) = screenshot {
        record["screenshotContextId"] = image["contextId"].clone();
    }
    if annotation.region_count > 0 {
        record["regionCount"] = annotation.region_count.into();
    }
    if annotation.stroke_count > 0 {
        record["strokeCount"] = annotation.stroke_count.into();
    }
    if !kept.is_empty() {
        record["elements"] = kept.iter().map(|(_, details)| details.clone()).collect();
        record["elementIds"] = kept
            .iter()
            .map(|(element, _)| clamp(&element.id, SHORT_MAX))
            .collect();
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

fn summary(elements: usize, annotation: &PreviewAnnotation) -> String {
    [
        (elements, "selected element"),
        (annotation.region_count as usize, "marked region"),
        (annotation.stroke_count as usize, "drawing"),
    ]
    .into_iter()
    .filter(|(count, _)| *count > 0)
    .map(|(count, noun)| format!("{count} {noun}{}", if count == 1 { "" } else { "s" }))
    .collect::<Vec<_>>()
    .join(", ")
}

fn normalized(text: &str) -> String {
    text.replace("\r\n", "\n").trim_matches('\n').to_owned()
}
