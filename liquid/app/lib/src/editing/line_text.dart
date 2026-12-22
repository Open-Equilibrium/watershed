import 'dart:math';
import 'dart:ui' as ui;

import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';

import 'line_look.dart';

@immutable
class LineInk {
  const LineInk({
    this.from = 0,
    this.to = 0,
    this.through = false,
    this.caret,
    this.affinity = TextAffinity.downstream,
    this.composing = TextRange.empty,
    this.marks = const [],
  });

  final int from;
  final int to;
  final bool through;
  final int? caret;
  final TextAffinity affinity;
  final TextRange composing;
  final List<(TextRange, Color, bool wave)> marks;
}

abstract interface class LineOwner {
  Listenable get ink;
  LineInk inkOf(int id);
  Color get selectionColor;
  Color get caretColor;
  ViewportOffset? get sideways;
  void added(RenderLineText text);
  void laidOut(RenderLineText text);
  void removed(RenderLineText text);
}

class LineText extends SingleChildRenderObjectWidget {
  LineText({
    super.key,
    required this.id,
    required this.owner,
    required this.map,
    required this.wrap,
    required TextStyle style,
    required TextDirection direction,
    required TextScaler scaler,
  }) : super(
         child: _Paragraph(
           text: map.span(style),
           textDirection: direction,
           textScaler: scaler,
           softWrap: wrap,
           strutStyle: StrutStyle.fromTextStyle(style, forceStrutHeight: true),
         ),
       );

  final int id;
  final LineOwner owner;
  final LineMap map;
  final bool wrap;

  @override
  RenderLineText createRenderObject(BuildContext context) =>
      RenderLineText(id, owner, map, wrap);

  @override
  void updateRenderObject(BuildContext context, RenderLineText renderObject) =>
      renderObject
        ..map = map
        ..wrap = wrap;
}

class _Paragraph extends RichText {
  _Paragraph({
    required super.text,
    required super.textDirection,
    required super.textScaler,
    required super.softWrap,
    required super.strutStyle,
  });

  @override
  RenderParagraph createRenderObject(BuildContext context) => _RenderParagraph(
    text,
    textDirection: textDirection!,
    textScaler: textScaler,
    softWrap: softWrap,
    strutStyle: strutStyle,
    locale: Localizations.maybeLocaleOf(context),
  );
}

class _RenderParagraph extends RenderParagraph {
  _RenderParagraph(
    super.text, {
    required super.textDirection,
    required super.textScaler,
    required super.softWrap,
    required super.strutStyle,
    required super.locale,
  });

  @override
  void describeSemanticsConfiguration(SemanticsConfiguration config) {}
}

class RenderLineText extends RenderProxyBox {
  RenderLineText(this.id, this.host, this._map, this._wrap);

  static const caretWidth = 2.0;
  static const _caretGap = 1.0;
  static const _breakWidth = 6.0;

  final int id;
  final LineOwner host;

  LineMap get map => _map;
  LineMap _map;
  set map(LineMap value) {
    _map = value;
    markNeedsPaint();
  }

  bool get wrap => _wrap;
  bool _wrap;
  set wrap(bool value) {
    if (value == _wrap) return;
    _wrap = value;
    markNeedsLayout();
  }

  RenderParagraph get paragraph => child! as RenderParagraph;

  var _laid = false;
  bool get laid => _laid;

  @override
  void markNeedsLayout() {
    _laid = false;
    super.markNeedsLayout();
  }

  Offset get shift =>
      _wrap ? Offset.zero : Offset(-(host.sideways?.pixels ?? 0), 0);

  @override
  void attach(PipelineOwner owner) {
    super.attach(owner);
    host
      ..added(this)
      ..ink.addListener(markNeedsPaint);
  }

  @override
  void detach() {
    host
      ..removed(this)
      ..ink.removeListener(markNeedsPaint);
    super.detach();
  }

  @override
  void performLayout() {
    final room = max(0.0, constraints.maxWidth - caretWidth - _caretGap);
    paragraph.layout(
      _wrap
          ? BoxConstraints(minWidth: room.isFinite ? room : 0, maxWidth: room)
          : BoxConstraints(minWidth: constraints.minWidth),
      parentUsesSize: true,
    );
    final bounded = constraints.hasBoundedWidth;
    size = constraints.constrain(
      Size(
        bounded ? constraints.maxWidth : paragraph.size.width,
        paragraph.size.height,
      ),
    );
    _laid = true;
    host.laidOut(this);
  }

  @override
  void applyPaintTransform(RenderBox child, Matrix4 transform) {
    final Offset(:dx, :dy) = shift;
    transform.translateByDouble(dx, dy, 0, 1);
  }

  @override
  bool hitTestChildren(BoxHitTestResult result, {required Offset position}) =>
      result.addWithPaintOffset(
        offset: shift,
        position: position,
        hitTest: (result, position) =>
            paragraph.hitTest(result, position: position),
      );

  Rect caretRect(
    int column, [
    TextAffinity affinity = TextAffinity.downstream,
  ]) {
    final at = TextPosition(offset: map.toDrawn(column), affinity: affinity);
    final height = paragraph.getFullHeightForCaret(at);
    final size = Size(caretWidth, height);
    final Offset(:dx, :dy) = paragraph.getOffsetForCaret(
      at,
      Offset.zero & size,
    );
    return (Offset(dx, dy) + shift) & size;
  }

  TextPosition positionAt(Offset local) {
    final end = caretRect(map.text.length);
    final beyond = paragraph.textDirection == TextDirection.rtl
        ? local.dx < end.left
        : local.dx > end.right;
    if (beyond && local.dy >= end.top) {
      return TextPosition(offset: map.text.length);
    }
    final at = paragraph.getPositionForOffset(
      Offset(local.dx, local.dy.clamp(0, size.height - 0.1)) - shift,
    );
    return TextPosition(offset: map.toColumn(at.offset), affinity: at.affinity);
  }

  TextRange wordAt(int column, TextAffinity affinity) {
    final word = paragraph.getWordBoundary(
      TextPosition(
        offset: map.toDrawn(column),
        affinity: column == 0
            ? TextAffinity.downstream
            : column == map.text.length
            ? TextAffinity.upstream
            : affinity,
      ),
    );
    return TextRange(
      start: map.toColumn(word.start),
      end: map.toColumn(word.end),
    );
  }

  List<Rect> boxes(int from, int to) => from == to
      ? const []
      : [
          for (final box in paragraph.getBoxesForSelection(
            TextSelection(
              baseOffset: map.toDrawn(from),
              extentOffset: map.toDrawn(to),
            ),
            boxHeightStyle: ui.BoxHeightStyle.max,
          ))
            box.toRect().shift(shift),
        ];

  @override
  void paint(PaintingContext context, Offset offset) {
    if (_wrap || paragraph.size.width <= size.width) {
      _paint(context, offset);
      return;
    }
    context.pushClipRect(needsCompositing, offset, Offset.zero & size, _paint);
  }

  void _paint(PaintingContext context, Offset offset) {
    final ink = host.inkOf(id);
    void fill(Iterable<Rect> rects, Color color) {
      final paint = Paint()..color = color;
      for (final rect in rects) {
        context.canvas.drawRect(rect.shift(offset), paint);
      }
    }

    for (final (range, color, wave) in ink.marks) {
      if (!wave) fill(boxes(range.start, range.end), color);
    }
    fill(boxes(ink.from, ink.to), host.selectionColor);
    if (ink.through) {
      final end = caretRect(ink.to);
      fill([
        Rect.fromLTWH(end.left, end.top, _breakWidth, end.height),
      ], host.selectionColor);
    }
    context.paintChild(paragraph, offset + shift);
    for (final (range, color, wave) in ink.marks) {
      if (!wave) continue;
      for (final box in boxes(range.start, range.end)) {
        _wave(context.canvas, box.shift(offset), color);
      }
    }
    if (ink.composing.isValid) {
      fill([
        for (final box in boxes(ink.composing.start, ink.composing.end))
          Rect.fromLTWH(box.left, box.bottom - 2, box.width, 1),
      ], host.caretColor);
    }
    if (ink.caret case final caret?) {
      fill([caretRect(caret, ink.affinity)], host.caretColor);
    }
  }

  static void _wave(Canvas canvas, Rect box, Color color) {
    const step = 3.0;
    final path = Path()..moveTo(box.left, box.bottom - 1);
    var up = true;
    for (var x = box.left + step; x < box.right + step; x += step) {
      path.lineTo(min(x, box.right), box.bottom - (up ? step : 1));
      up = !up;
    }
    canvas.drawPath(
      path,
      Paint()
        ..color = color
        ..style = PaintingStyle.stroke,
    );
  }
}
