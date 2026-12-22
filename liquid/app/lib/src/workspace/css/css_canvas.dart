import 'dart:math' as math;
import 'dart:ui' as ui;

import 'package:flutter/painting.dart';
import 'package:vector_math/vector_math_64.dart' show Matrix4;

import 'css_filter.dart';
import 'css_fonts.dart';
import 'css_ink.dart';
import 'css_limits.dart';
import 'css_pixels.dart';
import 'css_shape.dart';
import 'css_sharp.dart';
import 'css_style.dart';
import 'css_value.dart';

(ui.Picture, bool) replay(List<Object?> commands, AppInk ink) {
  final recorder = ui.PictureRecorder();
  final isolated = Replay(ink).run(commands, Canvas(recorder), ink);
  return (recorder.endRecording(), isolated);
}

const resetCommand = 50;
const _counts = [0, 0, 0, 0, 0, 4, 4, 4, 4, 2, 2, 4, 6, 2, 1, 2];

int after(List<Object?> commands, int at) =>
    at +
    1 +
    switch (commands[at]) {
      final int code when code >= 1 && code <= 12 => 1,
      40 || 48 => 1,
      final int code when code >= 20 && code <= 35 => _counts[code - 20],
      41 || resetCommand => 0,
      42 || 49 => 6,
      43 => 8,
      44 || 47 || 51 => 5,
      45 || 46 => 3,
      final code => throw StateError('an App canvas sent an unknown $code'),
    };

Iterable<String> picturesOf(List<Object?> commands) sync* {
  for (var at = 0; at < commands.length; at = after(commands, at)) {
    if (commands[at] == 47) yield '${commands[at + 1]}';
  }
}

final _plain = CssStyle(const {
  'font-size': 10,
  'font-family': ['sans-serif'],
});

final class _State {
  _State(this.font);

  CssStyle font;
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
  List<double> dashes = const [];

  Matrix4 matrix = Matrix4.identity();
  List<Path> clips = const [];

  _State copy() => _State(font)
    ..matrix = matrix.clone()
    ..clips = clips
    ..fill = Paint.from(fill)
    ..stroke = Paint.from(stroke)
    ..alpha = alpha
    ..blur = blur
    ..shadow = shadow
    ..blend = blend
    ..align = align
    ..baseline = baseline
    ..dashes = dashes;
}

final class Replay {
  Replay(this._ink);

  AppInk _ink;
  List<Object?> _list = const [];
  late Canvas _canvas;
  final _stack = <_State>[];
  late var _state = _State(_plain);
  var _path = Path();
  var _base = Matrix4.identity();
  var _empty = true;
  var _at = 0;
  var _inked = false;
  var _isolated = false;

  TextShaper? _shaper;

  bool run(List<Object?> commands, Canvas canvas, AppInk ink) {
    if (!identical(ink, _ink)) _shaper = null;
    _list = commands;
    _canvas = canvas;
    _ink = ink;
    _at = 0;
    _canvas.save();
    _placed();
    _run();
    _canvas.restoreToCount(1);
    return _isolated;
  }

  void _placed() {
    _canvas
      ..restoreToCount(2)
      ..save();
    _state.clips.forEach(_canvas.clipPath);
    _canvas.transform(_state.matrix.storage);
  }

  void _turned(Matrix4 by) {
    _state.matrix.multiply(by);
    _canvas.transform(by.storage);
  }

  Path _drawing() {
    if (_empty || _base == _state.matrix) {
      _base = _state.matrix.clone();
      _empty = false;
      return _path;
    }
    final back = _state.matrix.clone();
    if (back.invert() == 0) return Path();
    _path = _path.transform((back..multiply(_base)).storage);
    _base = _state.matrix.clone();
    return _path;
  }

  double _next() => number(_list[_at++]);

  Paint _ready(Paint source) {
    final paint = Paint.from(source)..blendMode = _state.blend;
    if (_state.alpha < 1 || source.shader != null) {
      paint.color = source.color.withValues(
        alpha: (source.shader != null ? 1 : source.color.a) * _state.alpha,
      );
    }
    return paint;
  }

  void _drawn(Paint source, void Function(Paint paint) draw) {
    _inked = true;
    _isolated |= _state.blend != BlendMode.srcOver;
    if (_state.blur > 0 && _state.shadow.a > 0) {
      draw(
        Paint.from(source)
          ..shader = null
          ..color = _state.shadow.withValues(
            alpha: _state.shadow.a * _state.alpha,
          )
          ..blendMode = _state.blend
          ..maskFilter = MaskFilter.blur(
            BlurStyle.normal,
            soft(_state.blur) / 2,
          ),
      );
    }
    draw(_ready(source));
  }

  void _colour(Paint paint, Object? value) {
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

  void _stroked(Path path) {
    final dashes = _state.dashes;
    final line = dashes.isEmpty
        ? path
        : _ink.dashed(path, dashes, 0, grainOf(_canvas));
    _drawn(_state.stroke, (paint) => _canvas.drawPath(line, paint));
  }

  TextStyle _lettered(TextStyle style, Paint paint) => TextStyle(
    fontSize: style.fontSize,
    fontFamily: style.fontFamily,
    fontFamilyFallback: style.fontFamilyFallback,
    fontWeight: style.fontWeight,
    fontStyle: style.fontStyle,
    fontVariations: style.fontVariations,
    fontFeatures: style.fontFeatures,
    letterSpacing: style.letterSpacing,
    foreground: _ready(paint),
    shadows: _state.blur > 0 && _state.shadow.a > 0
        ? [Shadow(color: _state.shadow, blurRadius: blurOf(_state.blur))]
        : null,
  );

  void _text(bool filled) {
    final words = '${_list[_at++]}';
    final (x, y) = (_next(), _next());
    final source = filled ? _state.fill : _state.stroke;
    final spans = _state.font.spans(words, _ink.fonts).toList();
    final painter = TextPainter(
      text: TextSpan(
        children: [
          for (final (text, style) in spans)
            TextSpan(text: text, style: _lettered(style, source)),
        ],
      ),
      textDirection: TextDirection.ltr,
    )..layout();
    final back = switch (_state.align) {
      'center' => painter.width / 2,
      'right' || 'end' => painter.width,
      _ => 0.0,
    };
    final lead = (spans.firstOrNull?.$2.letterSpacing ?? 0) / 2;
    final base = painter.computeDistanceToActualBaseline(
      TextBaseline.alphabetic,
    );
    painter
      ..paint(_canvas, Offset(x - back - lead, y - base + _down()))
      ..dispose();
  }

  double _down() {
    if (_state.baseline == 'alphabetic') return 0;
    final font = _state.font;
    final strut = (_shaper ??= TextShaper(_ink)).strut(font);
    final family = _ink.fonts.pick(font.faces, 0x20).families.first;
    final top =
        font.fontSize *
        (CssFonts.topOf(family) ??
            strut.exactAscent / (strut.exactAscent + strut.exactDescent));
    return switch (_state.baseline) {
      'middle' => top - font.fontSize / 2,
      'top' => top,
      'hanging' => strut.ascent * 0.8,
      'bottom' => top - font.fontSize,
      'ideographic' => -strut.descent,
      _ => 0,
    };
  }

  void _arc(double x, double y, double rx, double ry, double turn) {
    final (from, to, back) = (_next(), _next(), _next() != 0);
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
    final path = _drawing();
    if (path.getBounds().isEmpty &&
        !path.computeMetrics().iterator.moveNext()) {
      path.addPath(placed, Offset.zero);
    } else {
      path.extendWithPath(placed, Offset.zero);
    }
  }

  void _put(ui.Image image, Offset at) {
    _inked = _isolated = true;
    _canvas
      ..restoreToCount(2)
      ..drawImage(image, at, Paint()..blendMode = BlendMode.src);
    image.dispose();
    _placed();
  }

  static PathFillType _winding(double rule) =>
      rule == 1 ? PathFillType.evenOdd : PathFillType.nonZero;

  void _run() {
    var drawn = 0;
    var pixels = 0;
    while (_at < _list.length) {
      if (++drawn > maxDrawCommands) {
        throw const AppRefused('A canvas draws too much.');
      }
      final code = _list[_at++]! as int;
      switch (code) {
        case 1:
          _colour(_state.fill, _list[_at++]);
        case 2:
          _colour(_state.stroke, _list[_at++]);
        case 3:
          _state.stroke.strokeWidth = _next();
        case 4:
          _state.alpha = _next().clamp(0, 1);
        case 5:
          if (_list[_at++] case final Json font) _state.font = CssStyle(font);
        case 6:
          _state.align = '${_list[_at++]}';
        case 7:
          _state.baseline = '${_list[_at++]}';
        case 8:
          _state.stroke.strokeCap = switch (_list[_at++]) {
            'round' => StrokeCap.round,
            'square' => StrokeCap.square,
            _ => StrokeCap.butt,
          };
        case 9:
          _state.stroke.strokeJoin = switch (_list[_at++]) {
            'round' => StrokeJoin.round,
            'bevel' => StrokeJoin.bevel,
            _ => StrokeJoin.miter,
          };
        case 10:
          _state.blur = _next();
        case 11:
          _state.shadow = Color(_list[_at++]! as int);
        case 12:
          _state.blend = switch (_list[_at++]) {
            'lighter' => BlendMode.plus,
            'destination-out' => BlendMode.dstOut,
            'destination-over' => BlendMode.dstOver,
            'source-atop' => BlendMode.srcATop,
            final name => blendOf(name),
          };
        case 20:
          _path = Path();
          _empty = true;
        case 21:
          _drawing().close();
        case 22:
          _stroked(_drawing());
        case 23:
          _stack.add(_state);
          _state = _state.copy();
        case 24:
          if (_stack.isNotEmpty) {
            _state = _stack.removeLast();
            _placed();
          }
        case 25:
          final rect = Rect.fromLTWH(_next(), _next(), _next(), _next());
          _drawn(_state.fill, (paint) => _canvas.drawRect(rect, paint));
        case 26:
          _stroked(
            Path()..addRect(Rect.fromLTWH(_next(), _next(), _next(), _next())),
          );
        case 27:
          final rect = Rect.fromLTWH(_next(), _next(), _next(), _next());
          if (_inked) {
            _isolated = true;
            _canvas.drawRect(rect, Paint()..blendMode = BlendMode.clear);
          }
        case 28:
          _drawing().addRect(Rect.fromLTWH(_next(), _next(), _next(), _next()));
        case 29:
          _drawing().moveTo(_next(), _next());
        case 30:
          _drawing().lineTo(_next(), _next());
        case 31:
          _drawing().quadraticBezierTo(_next(), _next(), _next(), _next());
        case 32:
          _drawing().cubicTo(
            _next(),
            _next(),
            _next(),
            _next(),
            _next(),
            _next(),
          );
        case 33:
          _turned(Matrix4.translationValues(_next(), _next(), 0));
        case 34:
          _turned(Matrix4.rotationZ(_next()));
        case 35:
          _turned(Matrix4.diagonal3Values(_next(), _next(), 1));
        case 40:
          final path = _drawing()..fillType = _winding(_next());
          _drawn(_state.fill, (paint) => _canvas.drawPath(path, paint));
        case 41:
          final path = _drawing()..fillType = PathFillType.nonZero;
          _canvas.clipPath(path);
          _state.clips = [
            ..._state.clips,
            path.transform(_state.matrix.storage),
          ];
        case 42:
          final (x, y, r) = (_next(), _next(), _next());
          _arc(x, y, r, r, 0);
        case 43:
          final (x, y, rx, ry, turn) = (
            _next(),
            _next(),
            _next(),
            _next(),
            _next(),
          );
          _arc(x, y, rx, ry, turn);
        case 44:
          final rect = Rect.fromLTWH(_next(), _next(), _next(), _next());
          _drawing().addRRect(
            RRect.fromRectAndRadius(rect, Radius.circular(_next())),
          );
        case 45:
          _text(true);
        case 46:
          _text(false);
        case 47:
          final image = _ink.images('${_list[_at++]}');
          final (x, y, w, h) = (_next(), _next(), _next(), _next());
          if (image != null) {
            final natural = Size(
              image.width.toDouble(),
              image.height.toDouble(),
            );
            _canvas.drawImageRect(
              image,
              Offset.zero & natural,
              Rect.fromLTWH(
                x,
                y,
                w > 0 ? w : natural.width,
                h > 0 ? h : natural.height,
              ),
              _ready(Paint()..filterQuality = FilterQuality.medium),
            );
          }
        case 51:
          final (x, y) = (_next(), _next());
          final (width, height) = (_next().toInt(), _next().toInt());
          if (width < 1 ||
              height < 1 ||
              width > maxDrawnPixels ||
              (pixels += width * height) > maxDrawnPixels) {
            throw const AppRefused('A canvas draws too many pixels.');
          }
          _put(pixelsOf('${_list[_at++]}', width, height), Offset(x, y));
        case 48:
          _state.dashes = [
            for (final dash in _list[_at++]! as List) number(dash),
          ];
        case 49:
          final (a, b, c, d, e, f) = (
            _next(),
            _next(),
            _next(),
            _next(),
            _next(),
            _next(),
          );
          _state.matrix = Matrix4.fromList([
            a,
            b,
            0,
            0,
            c,
            d,
            0,
            0,
            0,
            0,
            1,
            0,
            e,
            f,
            0,
            1,
          ]);
          _placed();
        default:
          throw StateError('an App canvas sent an unknown command $code');
      }
    }
  }
}
