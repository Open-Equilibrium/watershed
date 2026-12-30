import 'dart:math';

import 'package:flutter/rendering.dart';
import 'package:flutter/widgets.dart';

import 'line_look.dart';

@immutable
class const LineInk({
  final int from = 0,
  final int to = 0,
  final bool through = false,
  final int? caret,
  final TextAffinity affinity = .downstream,
  final TextRange composing = .empty,
  final List<(TextRange, Color, bool wave)> marks = const [],
});

abstract interface class LineOwner() {
  Listenable get ink;
  LineInk inkOf(int id);
  Color get selectionColor;
  Color get caretColor;
  double get pixelRatio;
  ViewportOffset? get sideways;
  void added(RenderLineText text);
  void laidOut(RenderLineText text);
  void removed(RenderLineText text);
}

class const LineText({
  super.key,
  required final int id,
  required final LineOwner owner,
  required final LineMap map,
  required final bool wrap,
  final double? letters,
  required super.child,
}) extends SingleChildRenderObjectWidget {
  @override
  RenderLineText createRenderObject(BuildContext context) =>
      RenderLineText(id, owner, map, wrap, letters);

  @override
  void updateRenderObject(BuildContext context, RenderLineText renderObject) =>
      renderObject
        ..map = map
        ..letters = letters
        ..wrap = wrap;
}

class LineParagraph({
  super.key,
  required super.text,
  required super.textDirection,
  required super.textScaler,
  required super.softWrap,
  required super.strutStyle,
}) extends RichText {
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

class _RenderParagraph(
  super.text, {
  required super.textDirection,
  required super.textScaler,
  required super.softWrap,
  required super.strutStyle,
  required super.locale,
}) extends RenderParagraph {
  @override
  void describeSemanticsConfiguration(SemanticsConfiguration config) {}
}

class RenderLineText(
  final int id,
  final LineOwner host,
  var LineMap _map,
  var bool _wrap,
  var double? _letters,
) extends RenderProxyBox {
  static const caretWidth = 2.0;
  static const _caretGap = 1.0;
  static const _breakWidth = 6.0;

  LineMap get map => _map;
  set map(LineMap value) {
    _map = value;
    markNeedsPaint();
  }

  set letters(double? value) {
    if (_letters == value) return;
    _letters = value;
    markNeedsPaint();
  }

  bool get wrap => _wrap;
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

  Offset get shift => _wrap ? .zero : Offset(-(host.sideways?.pixels ?? 0), 0);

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

  Rect caretRect(int column, [TextAffinity affinity = .downstream]) {
    final at = TextPosition(offset: map.toDrawn(column), affinity: affinity);
    final row = paragraph.getFullHeightForCaret(at);
    final caret =
        (paragraph.getOffsetForCaret(at, Offset.zero & Size(caretWidth, row)) +
            shift) &
        Size(caretWidth, row);
    final letters = _letters;
    if (letters == null) return caret;
    final middle = caret.center.dy;
    final nearby = boxes(max(0, column - 2), min(map.text.length, column + 2));
    final line = nearby.firstWhere(
      (box) => box.top <= middle && box.bottom > middle,
      orElse: () => boxes(
        0,
        map.text.length,
      ).firstWhere((box) => box.bottom > middle, orElse: () => caret),
    );
    final dy = line.center.dy;
    return .fromLTWH(caret.left, dy - letters / 2, caretWidth, letters);
  }

  TextPosition positionAt(Offset local) {
    final end = caretRect(map.text.length);
    final beyond = paragraph.textDirection == .rtl
        ? local.dx < end.left
        : local.dx > end.right;
    if (beyond && local.dy >= end.top) {
      return TextPosition(offset: map.text.length);
    }
    final at = paragraph.getPositionForOffset(
      Offset(local.dx, local.dy.clamp(0, size.height - 0.1)) - shift,
    );
    return TextPosition(
      offset: map.toColumn(at.offset),
      affinity: map.sideOf(at.offset) ?? at.affinity,
    );
  }

  Object? tagAt(Offset local) {
    for (final (tag, range) in map.tagged) {
      if (boxes(range.start, range.end).any((box) => box.contains(local))) {
        return tag;
      }
    }
    return null;
  }

  TextRange wordAt(int column, TextAffinity affinity) {
    final word = paragraph.getWordBoundary(
      TextPosition(
        offset: map.toDrawn(column),
        affinity: column == 0
            ? .downstream
            : column == map.text.length
            ? .upstream
            : affinity,
      ),
    );
    return TextRange(
      start: map.toColumn(word.start),
      end: map.toColumn(word.end),
    );
  }

  Iterable<Rect> boxes(int from, int to) => from == to
      ? const []
      : [
          for (final box in paragraph.getBoxesForSelection(
            TextSelection(
              baseOffset: map.toDrawn(from),
              extentOffset: map.toDrawn(to),
            ),
            boxHeightStyle: .max,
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
        .fromLTWH(end.left, end.top, _breakWidth, end.height),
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
          .fromLTWH(box.left, box.bottom - 2, box.width, 1),
      ], host.caretColor);
    }
    if (ink.caret case final caret?) {
      fill([_onPixels(caretRect(caret, ink.affinity))], host.caretColor);
    }
  }

  Rect _onPixels(Rect rect) {
    final ratio = host.pixelRatio;
    double whole(double length) => (length * ratio).roundToDouble() / ratio;
    final at = localToGlobal(rect.topLeft);
    if (!at.isFinite) return rect;
    return (rect.topLeft + Offset(whole(at.dx), whole(at.dy)) - at) &
        Size(whole(rect.width), whole(rect.height));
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
        ..style = .stroke,
    );
  }
}
