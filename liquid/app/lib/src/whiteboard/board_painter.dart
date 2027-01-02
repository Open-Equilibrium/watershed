import 'dart:math' as math;
import 'dart:ui' as ui;

import 'package:flutter/material.dart';

import '../oval.dart';
import '../rust/api/drawing.dart';
import '../rust/third_party/liquid_core.dart';
import '../theme/tokens.g.dart';
import 'board.dart';
import 'board_binding.dart';
import 'board_controller.dart';
import 'board_picture.dart';
import 'ink_geometry.dart';

class const Draft({
  final List<InkPoint> ink = const [],
  final Pen pen = .fountain,
  final BridgeElement? shape,
  final List<Offset> loop = const [],
  final Offset? eraser,
  final double eraserRadius = 0,
  final String color = InkName.text,
  final int width = 1,
}) {
  static const none = Draft();
}

class BoardPainter({
  required final BoardController board,
  required final WsPalette ws,
  required final Draft draft,
  required final Set<String> hidden,
  required final String? editing,
  final bool dots = false,
  final double pixelRatio = 1,
  final BoardPicture? kept,
  final Offset? Function()? place,
  Listenable? moved,
}) extends CustomPainter {
  this : super(repaint: .merge([board, moved]));

  bool get paper => board.paged;

  static const handle = 8.0;

  static const rotateReach = 20.0;

  @override
  void paint(Canvas canvas, Size size) {
    final zoom = board.zoom;
    final view = Rect.fromLTWH(
      board.origin.dx,
      board.origin.dy,
      size.width / zoom,
      size.height / zoom,
    );
    canvas.save();
    canvas.clipRect(Offset.zero & size);
    if (dots) _dots(canvas, size);
    if (_kept(size, view) case (final image, final within)?) {
      canvas
        ..save()
        ..scale(1 / pixelRatio)
        ..drawImage(image, -within, Paint())
        ..restore();
      _place(canvas);
    } else {
      _place(canvas);
      _stored(canvas, view);
    }
    _draft(canvas);
    canvas.restore();
    _selection(canvas);
  }

  void _place(Canvas canvas) => canvas
    ..scale(board.zoom)
    ..translate(-board.origin.dx, -board.origin.dy);

  static double _pastPixel(double at) =>
      ((at - at.floorToDouble()) * 65536).roundToDouble() / 65536;

  (ui.Image, Offset)? _kept(Size size, Rect view) {
    final kept = this.kept;
    if (kept == null || board.paged) return null;
    final at = place?.call();
    if (at == null) {
      kept.drop();
      return null;
    }
    final within = Offset(
      _pastPixel(at.dx * pixelRatio),
      _pastPixel(at.dy * pixelRatio),
    );
    final look = (
      board.elements,
      board.origin,
      board.zoom,
      board.handDrawn,
      board.pictures.drawn,
      size,
      pixelRatio,
      within,
      ws,
      hidden,
      editing,
    );
    if (identical(draft, Draft.none)) {
      kept
        ..drop()
        ..see(look);
      return null;
    }
    final image = kept.of(look, size, pixelRatio, within, (canvas) {
      _place(canvas);
      _stored(canvas, view);
    });
    return image == null ? null : (image, within);
  }

  void _stored(Canvas canvas, Rect view) {
    board.pictures.beginFrame();
    board.pages?.paint(canvas, view, board.zoom * pixelRatio);
    paintElements(canvas, view);
  }

  void paintElements(Canvas canvas, Rect view) {
    for (final beneath in [true, false]) {
      for (final element in board.elements) {
        if (isHighlight(element) != beneath) continue;
        if (hidden.contains(element.id) || element.id == editing) continue;
        if (!boundsOf(element).overlaps(view)) continue;
        paintElement(canvas, element);
      }
    }
  }

  void _dots(Canvas canvas, Size size) {
    const gap = 20.0;
    final step = gap * board.zoom;
    if (step < 8) return;
    final paint = Paint()..color = ws.border;
    final start = Offset(
      -(board.origin.dx * board.zoom) % step,
      -(board.origin.dy * board.zoom) % step,
    );
    for (var x = start.dx; x < size.width; x += step) {
      for (var y = start.dy; y < size.height; y += step) {
        canvas.drawCircle(Offset(x, y), 1, paint);
      }
    }
  }

  void paintElement(Canvas canvas, BridgeElement element) {
    final color = inkColor(ws, element.color);
    canvas.save();
    if (element.rotation != 0) {
      final center = frameOf(element).center;
      canvas
        ..translate(center.dx, center.dy)
        ..rotate(element.rotation)
        ..translate(-center.dx, -center.dy);
    }
    switch (element.kind) {
      case .stroke:
        final source = board.cache.bounds(element);
        if (source.isFinite) {
          final sx = source.width == 0 ? 1.0 : element.w / source.width;
          final sy = source.height == 0 ? 1.0 : element.h / source.height;
          canvas
            ..translate(element.x, element.y)
            ..scale(sx, sy)
            ..translate(-source.left, -source.top)
            ..drawPath(
              board.cache.outline(element),
              _inkPaint(color, highlight: isHighlight(element)),
            );
        }
      case .shape:
        canvas
          ..translate(element.x, element.y)
          ..drawPath(
            board.cache.shape(element, board.handDrawn),
            Paint()
              ..color = color
              ..style = .stroke
              ..strokeWidth = shapeWidths[element.width.clamp(0, 2)]
              ..strokeCap = .round
              ..strokeJoin = .round,
          );
      case .text:
        final painter = textPainter(element, color)
          ..layout(maxWidth: math.max(1, element.w))
          ..paint(canvas, Offset(element.x, element.y));
        painter.dispose();
      case .note:
        canvas.drawRRect(
          .fromRectAndRadius(
            frameOf(element),
            const .circular(WsMetrics.radius),
          ),
          Paint()..color = noteColor(ws, element.color),
        );
        final painter = TextPainter(
          text: TextSpan(
            text: element.text,
            style: boardTextStyle(
              board.cache.noteSize(element, board.handDrawn),
              ws.text,
              board.handDrawn,
            ),
          ),
          textDirection: .ltr,
        )..layout(maxWidth: math.max(1, element.w - 2 * notePadding));
        painter.paint(
          canvas,
          Offset(element.x + notePadding, element.y + notePadding),
        );
        painter.dispose();
      case .image:
        final picture = element.media == null
            ? null
            : board.pictures.shown(
                element.media!,
                pictureWidth(element.w * board.zoom * pixelRatio),
              );
        if (picture == null) {
          canvas.drawRRect(
            .fromRectAndRadius(
              frameOf(element),
              const .circular(WsMetrics.radius),
            ),
            Paint()..color = ws.subtle,
          );
        } else {
          canvas.drawImageRect(
            picture,
            .fromLTWH(
              0,
              0,
              picture.width.toDouble(),
              picture.height.toDouble(),
            ),
            frameOf(element),
            Paint()..filterQuality = .medium,
          );
        }
    }
    canvas.restore();
  }

  Paint _inkPaint(Color color, {required bool highlight}) {
    final paint = Paint()..color = color;
    if (!highlight) return paint;
    return paper
        ? (paint..blendMode = .multiply)
        : (paint..color = color.withValues(alpha: 0.55));
  }

  TextPainter textPainter(BridgeElement element, Color color) => TextPainter(
    text: TextSpan(
      text: element.text,
      style: textStyle(element.width, color, board.handDrawn),
    ),
    textDirection: .ltr,
  );

  static Rect textFrame(
    BoardController board,
    BridgeElement element,
    String text,
    int size,
  ) {
    final width = element.w;
    final hand = board.handDrawn;
    final measure = TextPainter(
      text: TextSpan(
        text: text,
        style: textStyle(size, const Color(0xFF000000), hand),
      ),
      textDirection: .ltr,
    )..layout(maxWidth: math.max(1, width));
    final height = measure.height;
    measure.dispose();
    final box = centreShapeOf(board.elements, element.binding.centredIn);
    return box == null
        ? Rect.fromLTWH(element.x, element.y, width, height)
        : Rect.fromCenter(
            center: frameOf(box).center,
            width: width,
            height: height,
          );
  }

  static TextStyle textStyle(int size, Color color, bool hand) =>
      boardTextStyle(textSizes[size.clamp(0, 3)], color, hand);

  void _draft(Canvas canvas) {
    if (draft.ink.isNotEmpty) {
      canvas.drawPath(
        inkOutline(
          draft.ink,
          penOptions(draft.pen, draft.width, complete: false),
        ),
        _inkPaint(
          inkColor(ws, draft.color),
          highlight: draft.pen == .highlighter,
        ),
      );
    }
    if (draft.shape case final shape?) paintElement(canvas, shape);
    if (draft.loop.length > 1) {
      final path = Path()..addPolygon(draft.loop, false);
      canvas.drawPath(
        _dashed(path, 5 / board.zoom, 4 / board.zoom),
        Paint()
          ..color = ws.textMuted
          ..style = .stroke
          ..strokeWidth = 1.4 / board.zoom,
      );
    }
    if (draft.eraser case final at?) {
      canvas.drawPath(
        ovalPath(.fromCircle(center: at, radius: draft.eraserRadius)),
        Paint()
          ..color = ws.textMuted
          ..style = .stroke
          ..strokeWidth = 1.2 / board.zoom,
      );
    }
  }

  static Path _dashed(Path path, double dash, double gap) {
    final dashed = Path();
    for (final metric in path.computeMetrics()) {
      for (var at = 0.0; at < metric.length; at += dash + gap) {
        dashed.addPath(metric.extractPath(at, at + dash), .zero);
      }
    }
    return dashed;
  }

  void _selection(Canvas canvas) {
    final box = selectionBox(board);
    if (box == null) return;
    final (corners, rotation) = box;
    final view = [for (final corner in corners) board.toView(corner)];
    final line = Paint()
      ..color = ws.accent
      ..style = .stroke
      ..strokeWidth = 1.2;
    canvas.drawPath(Path()..addPolygon(view, true), line);
    final fill = Paint()..color = ws.card;
    for (final corner in view) {
      final square = RRect.fromRectAndRadius(
        .fromCenter(center: corner, width: handle, height: handle),
        const .circular(1.5),
      );
      canvas
        ..drawRRect(square, fill)
        ..drawRRect(square, line);
    }
    final (top, knob) = rotateHandle(view);
    canvas
      ..drawLine(top, knob, line)
      ..drawCircle(knob, 4.5, fill)
      ..drawCircle(knob, 4.5, line);
  }

  @override
  bool shouldRepaint(BoardPainter old) =>
      old.draft != draft ||
      old.hidden != hidden ||
      old.editing != editing ||
      old.ws != ws ||
      old.dots != dots ||
      old.pixelRatio != pixelRatio;
}

(List<Offset>, double)? selectionBox(BoardController board) {
  final selection = board.selection;
  if (selection.isEmpty) return null;
  if (selection.length == 1) {
    final element = selection.single;
    final frame = frameOf(element);
    final box = Rect.fromPoints(frame.topLeft, frame.bottomRight);
    final turnedCorners = [
      for (final corner in [
        box.topLeft,
        box.topRight,
        box.bottomRight,
        box.bottomLeft,
      ])
        turned(element, corner),
    ];
    return (turnedCorners, element.rotation);
  }
  var bounds = Rect.fromPoints(
    corners(selection.first)[0],
    corners(selection.first)[2],
  );
  for (final element in selection) {
    for (final corner in corners(element)) {
      bounds = bounds.expandToInclude(
        Rect.fromCenter(center: corner, width: 0, height: 0),
      );
    }
  }
  return (
    [bounds.topLeft, bounds.topRight, bounds.bottomRight, bounds.bottomLeft],
    0.0,
  );
}

(Offset, Offset) rotateHandle(List<Offset> view) {
  final top = Offset.lerp(view[0], view[1], 0.5)!;
  final bottom = Offset.lerp(view[3], view[2], 0.5)!;
  final up = top - bottom;
  final unit = up.distance == 0 ? const Offset(0, -1) : up / up.distance;
  return (top, top + unit * BoardPainter.rotateReach);
}
