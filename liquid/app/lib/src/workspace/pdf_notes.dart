import 'dart:ui';

import '../rust/api/drawing.dart';
import '../theme/tokens.g.dart';
import '../whiteboard/board.dart';
import '../whiteboard/ink_geometry.dart';

class PdfBox {
  const PdfBox({
    required this.left,
    required this.bottom,
    required this.width,
    required this.height,
    required this.rotation,
  });

  final double left;
  final double bottom;
  final double width;
  final double height;

  final int rotation;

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
    Rect.fromPoints(box.toShown(pdf.topLeft), box.toShown(pdf.bottomRight));

List<Map<String, Object?>> pdfNotes(
  List<PdfBox> boxes,
  List<BridgeElement> elements,
) {
  final ink = <int, List<Map<String, Object?>>>{};
  final text = <int, List<Map<String, Object?>>>{};
  for (final element in elements) {
    final page = element.docPage;
    if (page < 0 || page >= boxes.length) continue;
    final box = boxes[page];
    final color = _rgb(inkColor(WsPalette.light, element.color));
    switch (element.kind) {
      case BridgeElementKind.stroke:
        final points = unpackPoints(element.points);
        if (points.isEmpty) continue;
        final source = pointsBounds(points);
        final sx = source.width == 0 ? 1.0 : element.w / source.width;
        final sy = source.height == 0 ? 1.0 : element.h / source.height;
        final path = <double>[];
        for (final point in points) {
          final at = box.toPdf(
            Offset(
              element.x + (point.x - source.left) * sx,
              element.y + (point.y - source.top) * sy,
            ),
          );
          path
            ..add(at.dx)
            ..add(at.dy);
        }
        (ink[page] ??= []).add({
          'points': path,
          'color': color,
          'alpha': element.pen == BridgePen.highlighter ? 0.4 : 1.0,
          'width': inkWidth(element.pen, element.width),
        });
      case BridgeElementKind.text || BridgeElementKind.note:
        final rect = Rect.fromPoints(
          box.toPdf(Offset(element.x, element.y)),
          box.toPdf(Offset(element.x + element.w, element.y + element.h)),
        );
        (text[page] ??= []).add({
          'rect': [rect.left, rect.top, rect.right, rect.bottom],
          'color': color,
          'text': element.text,
        });
      case BridgeElementKind.shape || BridgeElementKind.image:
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

List<double> _rgb(Color color) => [color.r, color.g, color.b];
