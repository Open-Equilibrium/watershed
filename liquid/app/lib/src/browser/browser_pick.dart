import 'dart:convert';
import 'dart:typed_data';
import 'dart:ui';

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
const _marksMax = 100;
const _styleChangesMax = 200;
const _styleValueMax = 200;

const browserStyleProperties = {
  'font-family',
  'font-size',
  'font-weight',
  'line-height',
  'color',
  'background-color',
  'opacity',
  'border-radius',
  'border-color',
  'border-style',
  'border-width',
  'width',
  'height',
  'padding',
  'margin',
  'gap',
};

enum BrowserPickTool {
  select('Select', 'Select elements (V)'),
  marquee('Region', 'Draw a region or marquee-select elements (R)'),
  draw('Draw', 'Draw freehand (D)'),
  erase('Erase', 'Remove an annotation target (E)');

  const BrowserPickTool(this.label, this.tooltip);

  final String label;
  final String tooltip;
}

typedef BrowserPickTargets = ({int elements, int regions, int strokes});

sealed class BrowserPick {
  const BrowserPick();
}

final class BrowserPickCancelled extends BrowserPick {
  const BrowserPickCancelled();
}

final class BrowserPickSelection extends BrowserPick {
  const BrowserPickSelection({
    required this.pageTitle,
    required this.tool,
    required this.elements,
    required this.regions,
    required this.strokes,
    required this.styleChanges,
    required this.style,
  });

  final String? pageTitle;
  final BrowserPickTool tool;
  final List<BridgePreviewElement> elements;
  final List<BridgePreviewRect> regions;
  final List<BridgePreviewRect> strokes;
  final List<BridgeStyleChange> styleChanges;
  final Map<String, String> style;

  Rect? get bounds {
    final rects = [
      for (final element in elements) element.rect,
      ...regions,
      ...strokes,
    ];
    if (rects.isEmpty) return null;
    return rects
        .map((r) => Rect.fromLTWH(r.x, r.y, r.width, r.height))
        .reduce((a, b) => a.expandToInclude(b))
        .inflate(20);
  }

  BrowserPickTargets get targets => (
    elements: elements.length,
    regions: regions.length,
    strokes: strokes.length,
  );
}

String browserTargetSummary(BrowserPickTargets targets) =>
    [
          (targets.elements, 'selected element'),
          (targets.regions, 'marked region'),
          (targets.strokes, 'drawing'),
        ]
        .where((part) => part.$1 > 0)
        .map((part) {
          final (count, noun) = part;
          return '$count $noun${count == 1 ? '' : 's'}';
        })
        .join(', ');

final class BrowserPickSubmitted {
  const BrowserPickSubmitted({
    required this.annotation,
    required this.send,
    this.screenshot,
  });

  final BridgePreviewAnnotation annotation;
  final bool send;
  final Uint8List? screenshot;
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
  final tool = BrowserPickTool.values.asNameMap()[message['tool']];
  if (title != null && title is! String) return null;
  if (tool == null) return null;
  if (elements is! List || elements.length > _elementsMax) return null;
  final picked = <BridgePreviewElement>[];
  for (final (index, element) in elements.indexed) {
    final parsed = _element(element, index);
    if (parsed == null) return null;
    picked.add(parsed);
  }
  final regions = _rects(message['regions']);
  final strokes = _rects(message['strokes']);
  final changes = _styleChanges(message['styleChanges'], picked);
  final style = _style(message['style']);
  if (regions == null || strokes == null || changes == null || style == null) {
    return null;
  }
  final trimmed = title is String ? _clampTitle(title).trim() : null;
  return BrowserPickSelection(
    pageTitle: trimmed == null || trimmed.isEmpty ? null : trimmed,
    tool: tool,
    elements: picked,
    regions: regions,
    strokes: strokes,
    styleChanges: changes,
    style: style,
  );
}

List<BridgeStyleChange>? _styleChanges(
  Object? raw,
  List<BridgePreviewElement> elements,
) {
  if (raw is! List || raw.length > _styleChangesMax) return null;
  final changes = <BridgeStyleChange>[];
  for (final item in raw) {
    if (item is! Map<String, Object?>) return null;
    final index = item['element'];
    final property = item['property'];
    final previous = item['previousValue'];
    final value = item['value'];
    if (index is! int || index < 0 || index >= elements.length) return null;
    if (property is! String || !browserStyleProperties.contains(property)) {
      return null;
    }
    if (previous is! String || previous.length > _stylesMax) return null;
    if (value is! String || value.length > _styleValueMax) return null;
    changes.add(
      BridgeStyleChange(
        targetId: elements[index].id,
        selector: elements[index].selector,
        property: property,
        previousValue: previous,
        value: value,
      ),
    );
  }
  return changes;
}

Map<String, String>? _style(Object? raw) {
  if (raw == null) return const {};
  if (raw is! Map<String, Object?>) return null;
  final style = <String, String>{};
  for (final MapEntry(:key, :value) in raw.entries) {
    if (!browserStyleProperties.contains(key)) return null;
    if (value is! String || value.length > _stylesMax) return null;
    style[key] = value;
  }
  return style;
}

List<BridgePreviewRect>? _rects(Object? raw) {
  if (raw is! List || raw.length > _marksMax) return null;
  final rects = <BridgePreviewRect>[];
  for (final item in raw) {
    final rect = _rect(item);
    if (rect == null) return null;
    rects.add(rect);
  }
  return rects;
}

BridgePreviewRect? _rect(Object? rect) {
  if (rect is! Map<String, Object?>) return null;
  final x = rect['x'];
  final y = rect['y'];
  final width = rect['width'];
  final height = rect['height'];
  if (x is! num || y is! num || width is! num || height is! num) return null;
  if (![x, y, width, height].every((value) => value.isFinite)) return null;
  return BridgePreviewRect(
    x: x.toDouble(),
    y: y.toDouble(),
    width: width.toDouble(),
    height: height.toDouble(),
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
  final box = _rect(rect);
  if (box == null) return null;
  return BridgePreviewElement(
    id: 'element-${index + 1}',
    selector: selector as String?,
    tagName: tagName,
    htmlPreview: html,
    styles: styles as String? ?? '',
    rect: box,
  );
}
