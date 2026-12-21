import 'dart:math' as math;
import 'dart:ui' as ui;

import 'package:flutter/painting.dart';
import 'package:vector_math/vector_math_64.dart' show Matrix4;

import 'css_style.dart';
import 'css_value.dart';

final class _State {
  Paint fill = Paint()..color = const Color(0xff000000);
  Paint stroke = Paint()
    ..color = const Color(0xff000000)
    ..style = PaintingStyle.stroke
    ..strokeWidth = 1
    ..strokeMiterLimit = 10;
  double alpha = 1;
  double blur = 0;
  Color shadow = const Color(0x00000000);
  BlendMode blend = BlendMode.srcOver;
  String align = 'start';
  String baseline = 'alphabetic';
  TextStyle font = const TextStyle(fontSize: 10, fontFamily: 'Helvetica Neue');
  List<double> dashes = const [];

  _State copy() => _State()
    ..fill = Paint.from(fill)
    ..stroke = Paint.from(stroke)
    ..alpha = alpha
    ..blur = blur
    ..shadow = shadow
    ..blend = blend
    ..align = align
    ..baseline = baseline
    ..font = font
    ..dashes = dashes;
}

(ui.Picture, bool) replay(
  List<Object?> list,
  Size size,
  CssFonts fonts,
  ui.Image? Function(String name) images,
) {
  final recorder = ui.PictureRecorder();
  final canvas = Canvas(recorder)..save();
  var state = _State();
  final stack = <_State>[];
  var path = Path();
  var at = 0;
  var (inked, isolated) = (false, false);
  double next() => number(list[at++]);

  Paint ready(Paint source) {
    final paint = Paint.from(source)..blendMode = state.blend;
    if (state.alpha < 1 || source.shader != null) {
      paint.color = source.color.withValues(
        alpha: (source.shader != null ? 1 : source.color.a) * state.alpha,
      );
    }
    return paint;
  }

  void drawn(Paint source, void Function(Paint paint) draw) {
    inked = true;
    isolated |= state.blend != BlendMode.srcOver;
    if (state.blur > 0 && state.shadow.a > 0) {
      draw(
        Paint.from(source)
          ..shader = null
          ..color = state.shadow.withValues(alpha: state.shadow.a * state.alpha)
          ..blendMode = state.blend
          ..maskFilter = MaskFilter.blur(BlurStyle.normal, state.blur / 2),
      );
    }
    draw(ready(source));
  }

  void colour(Paint paint, Object? value) {
    if (value is int) {
      paint
        ..shader = null
        ..color = Color(value);
      return;
    }
    final given = value! as Json;
    final line = [for (final part in given['line']! as List) number(part)];
    final stops = [
      for (final stop in given['stops']! as List)
        (number((stop as List)[0]).clamp(0.0, 1.0), Color(stop[1]! as int)),
    ]..sort((a, b) => a.$1.compareTo(b.$1));
    if (stops.isEmpty) return;
    if (stops.length == 1) stops.add((1, stops.first.$2));
    final colours = [for (final stop in stops) stop.$2];
    final places = [for (final stop in stops) stop.$1];
    paint.shader = given['kind'] == 'linear'
        ? ui.Gradient.linear(
            Offset(line[0], line[1]),
            Offset(line[2], line[3]),
            colours,
            places,
          )
        : ui.Gradient.radial(
            Offset(line[3], line[4]),
            math.max(line[5], 1e-3),
            colours,
            [
              for (final place in places)
                (line[2] + (line[5] - line[2]) * place) /
                    math.max(line[5], 1e-3),
            ],
            TileMode.clamp,
            null,
            Offset(line[0], line[1]),
            0,
          );
  }

  void stroked(Path path) {
    final dashes = state.dashes;
    final line = dashes.isEmpty || dashes.fold(0.0, (a, b) => a + b) <= 0
        ? path
        : _dashed(path, dashes);
    drawn(state.stroke, (paint) => canvas.drawPath(line, paint));
  }

  void text(bool filled) {
    final words = '${list[at++]}';
    final (x, y) = (next(), next());
    final source = filled ? state.fill : state.stroke;
    final painter = TextPainter(
      text: TextSpan(
        text: words,
        style: state.font.copyWith(
          foreground: ready(source),
          shadows: state.blur > 0 && state.shadow.a > 0
              ? [Shadow(color: state.shadow, blurRadius: state.blur)]
              : null,
        ),
      ),
      textDirection: TextDirection.ltr,
    )..layout();
    final back = switch (state.align) {
      'center' => painter.width / 2,
      'right' || 'end' => painter.width,
      _ => 0.0,
    };
    final up = switch (state.baseline) {
      'middle' => painter.height / 2,
      'top' || 'hanging' => 0.0,
      'bottom' || 'ideographic' => painter.height,
      _ => painter.computeDistanceToActualBaseline(TextBaseline.alphabetic),
    };
    painter
      ..paint(canvas, Offset(x - back, y - up))
      ..dispose();
  }

  void arc(double x, double y, double rx, double ry, double turn) {
    final (from, to, back) = (next(), next(), next() != 0);
    var sweep = to - from;
    const whole = math.pi * 2;
    if (!back && sweep >= whole || back && sweep <= -whole) {
      sweep = back ? -whole : whole;
    } else {
      sweep %= whole;
      if (back && sweep > 0) sweep -= whole;
    }
    final oval = Rect.fromCenter(
      center: Offset.zero,
      width: rx * 2,
      height: ry * 2,
    );
    final part = Path();
    if (sweep.abs() >= whole - 1e-6) {
      part
        ..arcTo(oval, from, sweep / 2, true)
        ..arcTo(oval, from + sweep / 2, sweep / 2, false);
    } else {
      part.arcTo(oval, from, sweep, true);
    }
    final matrix = Matrix4.translationValues(x, y, 0)..rotateZ(turn);
    final placed = part.transform(matrix.storage);
    if (path.getBounds().isEmpty &&
        !path.computeMetrics().iterator.moveNext()) {
      path.addPath(placed, Offset.zero);
    } else {
      path.extendWithPath(placed, Offset.zero);
    }
  }

  while (at < list.length) {
    final code = list[at++]! as int;
    switch (code) {
      case 1:
        colour(state.fill, list[at++]);
      case 2:
        colour(state.stroke, list[at++]);
      case 3:
        state.stroke.strokeWidth = next();
      case 4:
        state.alpha = next().clamp(0, 1);
      case 5:
        state.font = _font('${list[at++]}', fonts);
      case 6:
        state.align = '${list[at++]}';
      case 7:
        state.baseline = '${list[at++]}';
      case 8:
        state.stroke.strokeCap = switch (list[at++]) {
          'round' => StrokeCap.round,
          'square' => StrokeCap.square,
          _ => StrokeCap.butt,
        };
      case 9:
        state.stroke.strokeJoin = switch (list[at++]) {
          'round' => StrokeJoin.round,
          'bevel' => StrokeJoin.bevel,
          _ => StrokeJoin.miter,
        };
      case 10:
        state.blur = next();
      case 11:
        state.shadow = Color(list[at++]! as int);
      case 12:
        state.blend = switch (list[at++]) {
          'lighter' => BlendMode.plus,
          'destination-out' => BlendMode.dstOut,
          'destination-over' => BlendMode.dstOver,
          'source-atop' => BlendMode.srcATop,
          final name => blendOf(name),
        };
      case 20:
        path = Path();
      case 21:
        path.close();
      case 22:
        stroked(path);
      case 23:
        stack.add(state);
        state = state.copy();
        canvas.save();
      case 24:
        if (stack.isNotEmpty) {
          state = stack.removeLast();
          canvas.restore();
        }
      case 25:
        final rect = Rect.fromLTWH(next(), next(), next(), next());
        drawn(state.fill, (paint) => canvas.drawRect(rect, paint));
      case 26:
        stroked(Path()..addRect(Rect.fromLTWH(next(), next(), next(), next())));
      case 27:
        final rect = Rect.fromLTWH(next(), next(), next(), next());
        if (inked) {
          isolated = true;
          canvas.drawRect(rect, Paint()..blendMode = BlendMode.clear);
        }
      case 28:
        path.addRect(Rect.fromLTWH(next(), next(), next(), next()));
      case 29:
        path.moveTo(next(), next());
      case 30:
        path.lineTo(next(), next());
      case 31:
        path.quadraticBezierTo(next(), next(), next(), next());
      case 32:
        path.cubicTo(next(), next(), next(), next(), next(), next());
      case 33:
        canvas.translate(next(), next());
      case 34:
        canvas.rotate(next());
      case 35:
        canvas.scale(next(), next());
      case 40:
        path.fillType = next() == 1
            ? PathFillType.evenOdd
            : PathFillType.nonZero;
        drawn(state.fill, (paint) => canvas.drawPath(path, paint));
      case 41:
        canvas.clipPath(path);
      case 42:
        final (x, y, r) = (next(), next(), next());
        arc(x, y, r, r, 0);
      case 43:
        final (x, y, rx, ry, turn) = (next(), next(), next(), next(), next());
        arc(x, y, rx, ry, turn);
      case 44:
        final rect = Rect.fromLTWH(next(), next(), next(), next());
        path.addRRect(RRect.fromRectAndRadius(rect, Radius.circular(next())));
      case 45:
        text(true);
      case 46:
        text(false);
      case 47:
        final image = images('${list[at++]}');
        final (x, y, w, h) = (next(), next(), next(), next());
        if (image != null) {
          final natural = Size(image.width.toDouble(), image.height.toDouble());
          canvas.drawImageRect(
            image,
            Offset.zero & natural,
            Rect.fromLTWH(
              x,
              y,
              w > 0 ? w : natural.width,
              h > 0 ? h : natural.height,
            ),
            ready(Paint()..filterQuality = FilterQuality.medium),
          );
        }
      case 48:
        state.dashes = [for (final dash in list[at++]! as List) number(dash)];
      case 49:
        final (a, b, c, d, e, f) = (
          next(),
          next(),
          next(),
          next(),
          next(),
          next(),
        );
        canvas
          ..restoreToCount(stack.length + 1)
          ..save()
          ..transform(
            Matrix4.fromList([a, b, 0, 0, c, d, 0, 0, 0, 0, 1, 0, e, f, 0, 1])
                .storage,
          );
      default:
        throw StateError('an App canvas sent an unknown command $code');
    }
  }
  return (recorder.endRecording(), isolated);
}

Path _dashed(Path path, List<double> dashes) {
  final made = Path();
  for (final metric in path.computeMetrics()) {
    var (at, index) = (0.0, 0);
    while (at < metric.length && index < 5000) {
      final dash = math.max(0.1, dashes[index % dashes.length]);
      if (index.isEven) {
        made.addPath(metric.extractPath(at, at + dash), Offset.zero);
      }
      at += dash;
      index++;
    }
  }
  return made;
}

final _parsed = <String, TextStyle>{};

TextStyle _font(String text, CssFonts fonts) =>
    _parsed['${fonts.prefix}$text'] ??= () {
      final size = RegExp(r'([\d.]+)px').firstMatch(text);
      final families = size == null
          ? 'sans-serif'
          : text.substring(size.end).replaceFirst(RegExp(r'^/\S+'), '').trim();
      final head = size == null ? text : text.substring(0, size.start);
      final weight = RegExp(r'\b([1-9]00)\b').firstMatch(head)?[1];
      final bold = head.contains('bold') ? 700 : int.parse(weight ?? '400');
      final names = [
        for (final family in families.split(','))
          fonts.name(family.trim().replaceAll(RegExp('["\']'), '')),
      ];
      return TextStyle(
        inherit: false,
        fontSize: number(size?[1], 10),
        fontWeight: FontWeight.values[bold ~/ 100 - 1],
        fontStyle: head.contains('italic') ? FontStyle.italic : null,
        fontFamily: names.first,
        fontFamilyFallback: names.sublist(1),
      );
    }();
