import 'dart:convert';

import '../rust/api/session.dart';

const browserCommentMax = 8000;
const browserPickMessageMax = 300 * 1024;

const _titleMax = 2048;
const _tagMax = 255;
const _excerptMax = 60;
const _htmlMax = 4000;
const _selectorMax = 2048;
const _stylesMax = 4000;
const _elementsMax = 50;

sealed class BrowserPick {
  const BrowserPick();
}

final class BrowserPickCancelled extends BrowserPick {
  const BrowserPickCancelled();
}

final class BrowserPickSelection extends BrowserPick {
  const BrowserPickSelection({required this.pageTitle, required this.elements});

  final String? pageTitle;
  final List<BridgePreviewElement> elements;
}

final class BrowserPickSubmitted {
  const BrowserPickSubmitted({required this.annotation, required this.send});

  final BridgePreviewAnnotation annotation;
  final bool send;
}

String browserExcerpt(String html) {
  final text = html
      .replaceAll(RegExp('<[^>]*>'), ' ')
      .replaceAll(RegExp(r'\s+'), ' ')
      .trim();
  return text.runes.length <= _excerptMax
      ? text
      : '${String.fromCharCodes(text.runes.take(_excerptMax - 1))}…';
}

String browserAnnotationLabel(BridgePreviewAnnotation annotation) {
  final comment = annotation.comment.trim().replaceAll(RegExp(r'\s+'), ' ');
  if (comment.isNotEmpty) return comment;
  final title = annotation.pageTitle?.trim();
  return title == null || title.isEmpty ? 'Preview annotation' : title;
}

BrowserPick? parseBrowserPick(String message) {
  if (message.length > browserPickMessageMax) return null;
  final Object? decoded;
  try {
    decoded = jsonDecode(message);
  } on FormatException {
    return null;
  }
  if (decoded is! Map<String, Object?>) return null;
  return switch (decoded['type']) {
    'cancel' => const BrowserPickCancelled(),
    'selection' => _selection(decoded),
    _ => null,
  };
}

BrowserPickSelection? _selection(Map<String, Object?> message) {
  final title = message['pageTitle'];
  final elements = message['elements'];
  if (title != null && title is! String) return null;
  if (elements is! List || elements.length > _elementsMax) return null;
  final picked = <BridgePreviewElement>[];
  for (final (index, element) in elements.indexed) {
    final parsed = _element(element, index);
    if (parsed == null) return null;
    picked.add(parsed);
  }
  final trimmed = title is String ? _clampTitle(title).trim() : null;
  return BrowserPickSelection(
    pageTitle: trimmed == null || trimmed.isEmpty ? null : trimmed,
    elements: picked,
  );
}

String _clampTitle(String title) => title.length <= _titleMax
    ? title
    : String.fromCharCodes(title.runes.take(_titleMax));

BridgePreviewElement? _element(Object? raw, int index) {
  if (raw is! Map<String, Object?>) return null;
  final tagName = raw['tagName'];
  final html = raw['htmlPreview'];
  final rect = raw['rect'];
  if (tagName is! String || tagName.isEmpty || tagName.length > _tagMax) {
    return null;
  }
  if (html is! String || html.length > _htmlMax) return null;
  final selector = raw['selector'];
  final styles = raw['styles'];
  if (selector != null &&
      (selector is! String || selector.length > _selectorMax)) {
    return null;
  }
  if (styles != null && (styles is! String || styles.length > _stylesMax)) {
    return null;
  }
  if (rect is! Map<String, Object?>) return null;
  final x = rect['x'];
  final y = rect['y'];
  final width = rect['width'];
  final height = rect['height'];
  if (x is! num || y is! num || width is! num || height is! num) return null;
  if (![x, y, width, height].every((value) => value.isFinite)) return null;
  return BridgePreviewElement(
    id: 'element-${index + 1}',
    selector: selector as String?,
    tagName: tagName,
    htmlPreview: html,
    styles: styles as String? ?? '',
    rect: BridgePreviewRect(
      x: x.toDouble(),
      y: y.toDouble(),
      width: width.toDouble(),
      height: height.toDouble(),
    ),
  );
}
