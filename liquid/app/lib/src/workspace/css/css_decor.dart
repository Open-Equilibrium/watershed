import 'dart:ui' as ui;

import 'package:flutter/painting.dart';

import 'css_background.dart';
import 'css_border.dart';
import 'css_border_image.dart';
import 'css_box.dart';
import 'css_covered.dart';
import 'css_ink.dart';
import 'css_shadow.dart';
import 'css_style.dart';

int paintsOf(CssStyle style) =>
    (style.background != null ? 1 : 0) +
    style.list('background-image').where((layer) => layer != null).length +
    (style.bordered || borderImage(style) != null ? 2 : 0) +
    style.list('box-shadow').length +
    (outlined(style) ? 1 : 0);

void paintDecor(
  Canvas canvas,
  AppInk ink,
  Rect rect,
  Box box, {
  double alpha = 1,
  Rect? gap,
  bool bordered = true,
}) {
  final style = box.style;
  final shape = style.shape(rect);
  drawOuterShadows(canvas, style, shape);
  final pictured = bordered && borderImage(style) != null;
  final edged = style.bordered && bordered && !pictured;
  final meets = edged && style.rounded && !style.clipsText && style.filled;
  final hidden = meets && gap == null ? _hiddenEdge(style) : null;
  final cut = meets && hidden == null && gap == null;
  if (cut) {
    canvas
      ..save()
      ..clipRRect(shape)
      ..saveLayer(rect.inflate(1), Paint());
  }
  if (!style.clipsText && !covered(box)) {
    paintBackground(
      canvas,
      rect,
      shape,
      box,
      ink,
      alpha: alpha,
      under: cut
          ? shape.inflate(1)
          : hidden == null
          ? null
          : insetShape(shape, hidden),
      inside: gap != null && edged && _hiddenEdge(style) != null
          ? insetShape(shape, box.border)
          : null,
    );
  }
  drawInsetShadows(canvas, box, shape);
  if (cut) {
    drawBorders(canvas, ink, style, shape, over: 1);
    canvas
      ..restore()
      ..restore();
    return;
  }
  if (pictured) {
    if (paintBorderImage(canvas, ink, style, rect)) return;
    return drawBorders(canvas, ink, style, shape);
  }
  if (!edged) return;
  if (gap == null) return drawBorders(canvas, ink, style, shape);
  canvas
    ..save()
    ..clipRect(gap, clipOp: ui.ClipOp.difference);
  drawBorders(canvas, ink, style, shape);
  canvas.restore();
}

EdgeInsets? _hiddenEdge(CssStyle style) {
  final insets = <double>[];
  for (var side = 0; side < 4; side++) {
    final width = style.borderWidths[side];
    final line = style.borderStyles[side];
    if (width == 0 || style.borderColours[side].a < 1) return null;
    if (line == 'dotted' || line == 'dashed') return null;
    if (line == 'double' && width < 5 * style.zoom) return null;
    insets.add(width * (line == 'double' ? 1 / 6 : 1 / 2));
  }
  return EdgeInsets.fromLTRB(insets[0], insets[1], insets[2], insets[3]);
}

void paintOutline(Canvas canvas, AppInk ink, Rect rect, Box box) {
  if (outlined(box.style)) drawOutline(canvas, ink, box, rect);
}
