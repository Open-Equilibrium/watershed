import 'dart:ui' as ui;

import 'package:flutter/painting.dart';

import 'css_background.dart';
import 'css_border.dart';
import 'css_box.dart';
import 'css_ink.dart';
import 'css_shadow.dart';
import 'css_style.dart';

int paintsOf(CssStyle style) =>
    (style.background != null ? 1 : 0) +
    style.list('background-image').where((layer) => layer != null).length +
    (style.bordered ? 2 : 0) +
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
  if (!style.clipsText) {
    paintBackground(canvas, rect, shape, box, ink, alpha: alpha);
  }
  drawInsetShadows(canvas, box, shape);
  if (!style.bordered || !bordered) return;
  if (gap == null) return drawBorders(canvas, ink, style, shape);
  canvas
    ..save()
    ..clipRect(gap, clipOp: ui.ClipOp.difference);
  drawBorders(canvas, ink, style, shape);
  canvas.restore();
}

void paintOutline(Canvas canvas, AppInk ink, Rect rect, Box box) {
  if (outlined(box.style)) drawOutline(canvas, ink, box, rect);
}
