import 'dart:math' as math;
import 'dart:ui';

import '../rust/api/drawing.dart';
import '../theme/tokens.g.dart';
import '../whiteboard/board.dart';

class const PdfBox({
  required final double left,
  required final double bottom,
  required final double width,
  required final double height,
  required final int rotation,
}) {
  Offset toPdf(Offset shown) => switch (rotation) {
    90 => Offset(left + shown.dy, bottom + shown.dx),
    180 => Offset(left + width - shown.dx, bottom + shown.dy),
    270 => Offset(left + width - shown.dy, bottom + height - shown.dx),
    _ => Offset(left + shown.dx, bottom + height - shown.dy),
  };

  Offset toShown(Offset pdf) => switch (rotation) {
    90 => Offset(pdf.dy - bottom, pdf.dx - left),
    180 => Offset(left + width - pdf.dx, pdf.dy - bottom),
    270 => Offset(bottom + height - pdf.dy, left + width - pdf.dx),
    _ => Offset(pdf.dx - left, bottom + height - pdf.dy),
  };
}

Rect shownRect(PdfBox box, Rect pdf) =>
    .fromPoints(box.toShown(pdf.topLeft), box.toShown(pdf.bottomRight));

List<Map<String, Object?>> pdfNotes(
  List<PdfBox> boxes,
  List<BridgeElement> elements, {
  required bool handDrawn,
}) {
  final ink = <int, List<Map<String, Object?>>>{};
  final text = <int, List<Map<String, Object?>>>{};
  final cache = BoardCache();
  for (final element in elements) {
    final page = element.docPage;
    if (page < 0 || page >= boxes.length) continue;
    final box = boxes[page];
    final color = _rgb(inkColor(.light, element.color));
    void draw(List<Offset> path, double width, [double alpha = 1]) {
      final shown = path.length == 1
          ? [
              path.single.translate(-width / 2, 0),
              path.single.translate(width / 2, 0),
            ]
          : path;
      (ink[page] ??= []).add({
        'points': [
          for (final at in shown.map(box.toPdf)) ...[at.dx, at.dy],
        ],
        'color': color,
        'alpha': alpha,
        'width': width,
      });
    }

    switch (element.kind) {
      case .stroke:
        final points = cache.points(element);
        if (points.isEmpty) continue;
        draw(
          [
            for (final point in points)
              strokePoint(element, cache, point.offset),
          ],
          inkWidth(element.pen, element.width),
          isHighlight(element) ? 0.4 : 1,
        );
      case .shape:
        for (final contour in shapeContours(element, handDrawn)) {
          draw(contour, shapeWidths[element.width.clamp(0, 2)]);
        }
      case .text || .note:
        final rect = Rect.fromPoints(
          box.toPdf(Offset(element.x, element.y)),
          box.toPdf(Offset(element.x + element.w, element.y + element.h)),
        );
        (text[page] ??= []).add({
          'rect': [rect.left, rect.top, rect.right, rect.bottom],
          'color': color,
          'text': element.text,
          if (element.kind == .note) ...{
            'color': _rgb(WsPalette.light.text),
            'paper': _rgb(noteColor(.light, element.color)),
            'size': math.min(12, cache.noteSize(element, handDrawn)),
          },
        });
      case .image:
    }
  }
  return [
    for (final index in ({...ink.keys, ...text.keys}.toList()..sort()))
      {
        'index': index,
        'ink': ink[index] ?? const [],
        'text': text[index] ?? const [],
      },
  ];
}

List<String> missingInPdf(List<BridgeElement> elements) => [
  if (elements.any((element) => element.kind == .image)) 'pictures',
  if (elements.any(
    (element) =>
        element.rotation != 0 &&
        (element.kind == .text || element.kind == .note),
  ))
    'the turn of text',
];

List<double> _rgb(Color color) => [color.r, color.g, color.b];
