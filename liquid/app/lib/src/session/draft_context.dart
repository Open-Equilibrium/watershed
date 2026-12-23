import 'dart:typed_data';

import '../rust/api/session.dart';

typedef PageAnnotation = ({
  BridgePreviewAnnotation annotation,
  Uint8List? screenshot,
});

Map<String, Object?> reviewCommentJson(BridgeReviewComment comment) => {
  'sectionId': comment.sectionId,
  'sectionTitle': comment.sectionTitle,
  'filePath': comment.filePath,
  'startIndex': comment.startIndex,
  'endIndex': comment.endIndex,
  'rangeLabel': comment.rangeLabel,
  'text': comment.text,
  'diff': comment.diff,
  'fenceLanguage': comment.fenceLanguage,
};

BridgeReviewComment? reviewCommentOf(Object? json) => switch (json) {
  {
    'sectionId': final String sectionId,
    'sectionTitle': final String sectionTitle,
    'filePath': final String filePath,
    'startIndex': final int startIndex,
    'endIndex': final int endIndex,
    'rangeLabel': final String rangeLabel,
    'text': final String text,
    'diff': final String diff,
    'fenceLanguage': final String? fenceLanguage,
  } =>
    BridgeReviewComment(
      sectionId: sectionId,
      sectionTitle: sectionTitle,
      filePath: filePath,
      startIndex: startIndex,
      endIndex: endIndex,
      rangeLabel: rangeLabel,
      text: text,
      diff: diff,
      fenceLanguage: fenceLanguage,
    ),
  _ => null,
};

Map<String, Object?> threadReferenceJson(BridgeThreadReference reference) => {
  'environment': reference.environment,
  'thread': reference.thread,
  'title': reference.title,
};

BridgeThreadReference? threadReferenceOf(Object? json) => switch (json) {
  {
    'environment': final String environment,
    'thread': final String thread,
    'title': final String title,
  } =>
    BridgeThreadReference(
      environment: environment,
      thread: thread,
      title: title,
    ),
  _ => null,
};

Map<String, Object?> pageAnnotationJson(BridgePreviewAnnotation annotation) => {
  'pageUrl': annotation.pageUrl,
  'pageTitle': annotation.pageTitle,
  'comment': annotation.comment,
  'regionCount': annotation.regionCount,
  'strokeCount': annotation.strokeCount,
  'screenshot': annotation.screenshot,
  'elements': [
    for (final element in annotation.elements)
      {
        'id': element.id,
        'selector': element.selector,
        'tagName': element.tagName,
        'htmlPreview': element.htmlPreview,
        'styles': element.styles,
        'rect': [
          element.rect.x,
          element.rect.y,
          element.rect.width,
          element.rect.height,
        ],
      },
  ],
  'styleChanges': [
    for (final change in annotation.styleChanges)
      {
        'targetId': change.targetId,
        'selector': change.selector,
        'property': change.property,
        'previousValue': change.previousValue,
        'value': change.value,
      },
  ],
};

BridgePreviewAnnotation? pageAnnotationOf(Object? json) => switch (json) {
  {
    'pageUrl': final String pageUrl,
    'pageTitle': final String? pageTitle,
    'comment': final String comment,
    'regionCount': final int regionCount,
    'strokeCount': final int strokeCount,
    'screenshot': final String? screenshot,
    'elements': final List<Object?> elements,
    'styleChanges': final List<Object?> styleChanges,
  } =>
    BridgePreviewAnnotation(
      pageUrl: pageUrl,
      pageTitle: pageTitle,
      comment: comment,
      regionCount: regionCount,
      strokeCount: strokeCount,
      screenshot: screenshot,
      elements: [for (final element in elements) ?_element(element)],
      styleChanges: [for (final change in styleChanges) ?_styleChange(change)],
    ),
  _ => null,
};

BridgePreviewElement? _element(Object? json) => switch (json) {
  {
    'id': final String id,
    'selector': final String? selector,
    'tagName': final String tagName,
    'htmlPreview': final String htmlPreview,
    'styles': final String styles,
    'rect': [final num x, final num y, final num width, final num height],
  } =>
    BridgePreviewElement(
      id: id,
      selector: selector,
      tagName: tagName,
      htmlPreview: htmlPreview,
      styles: styles,
      rect: BridgePreviewRect(
        x: x.toDouble(),
        y: y.toDouble(),
        width: width.toDouble(),
        height: height.toDouble(),
      ),
    ),
  _ => null,
};

BridgeStyleChange? _styleChange(Object? json) => switch (json) {
  {
    'targetId': final String targetId,
    'selector': final String? selector,
    'property': final String property,
    'previousValue': final String previousValue,
    'value': final String value,
  } =>
    BridgeStyleChange(
      targetId: targetId,
      selector: selector,
      property: property,
      previousValue: previousValue,
      value: value,
    ),
  _ => null,
};
