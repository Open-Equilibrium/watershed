import 'dart:math' as math;
import 'dart:ui';

import 'package:flutter/painting.dart' show LinearGradient, Alignment;

import 'css_box.dart';
import 'css_control.dart';
import 'css_inner.dart';
import 'css_value.dart';

final class _Palette {
  const _Palette({
    required this.button,
    required this.buttonLine,
    required this.field,
    required this.fieldLine,
    required this.tickLine,
    required this.track,
    required this.trackLine,
    required this.accent,
    required this.tickOff,
    required this.mark,
    required this.markOff,
    required this.marks,
    required this.meterLine,
  });

  final List<Color> button;
  final List<Color> buttonLine;
  final List<Color> field;
  final List<Color> fieldLine;
  final List<Color> tickLine;
  final List<Color> track;
  final List<Color> trackLine;
  final List<Color> accent;
  final Color tickOff;
  final Color mark;
  final Color markOff;
  final List<Color> marks;
  final Color meterLine;
}

const _light = _Palette(
  button: [
    Color(0xffefefef),
    Color(0xffe5e5e5),
    Color(0xfff5f5f5),
    Color(0x70d8d8d8),
  ],
  buttonLine: [
    Color(0xff767676),
    Color(0xff4f4f4f),
    Color(0xff8d8d8d),
    Color(0x4d767676),
  ],
  field: [
    Color(0xffffffff),
    Color(0xffffffff),
    Color(0xffffffff),
    Color(0xadf5f5f5),
  ],
  fieldLine: [
    Color(0xff767676),
    Color(0xff4f4f4f),
    Color(0xff8d8d8d),
    Color(0x4d767676),
  ],
  tickLine: [
    Color(0xff767676),
    Color(0xff4f4f4f),
    Color(0xff8d8d8d),
    Color(0xb1bdbdbd),
  ],
  track: [
    Color(0xffefefef),
    Color(0xffe5e5e5),
    Color(0xfff5f5f5),
    Color(0x4defefef),
  ],
  trackLine: [
    Color(0x80767676),
    Color(0x804f4f4f),
    Color(0x808d8d8d),
    Color(0x4c767676),
  ],
  accent: [
    Color(0xff0075ff),
    Color(0xff005cc8),
    Color(0xff3793ff),
    Color(0xffcbcbcb),
  ],
  tickOff: Color(0xc6c4c4c4),
  mark: Color(0xffffffff),
  markOff: Color(0x9affffff),
  marks: [Color(0xff107c10), Color(0xffffb900), Color(0xffd83b01)],
  meterLine: Color(0xffcbcbcb),
);

const _dark = _Palette(
  button: [
    Color(0xff6b6b6b),
    Color(0xff7b7b7b),
    Color(0xff616161),
    Color(0xff363636),
  ],
  buttonLine: [
    Color(0xff6b6b6b),
    Color(0xff7b7b7b),
    Color(0xff616161),
    Color(0xff363636),
  ],
  field: [
    Color(0xff3b3b3b),
    Color(0xff3b3b3b),
    Color(0xff3b3b3b),
    Color(0xad3a3a3a),
  ],
  fieldLine: [
    Color(0xff858585),
    Color(0xffacacac),
    Color(0xff6e6e6e),
    Color(0xff626262),
  ],
  tickLine: [
    Color(0xff858585),
    Color(0xffacacac),
    Color(0xff6e6e6e),
    Color(0xff626262),
  ],
  track: [
    Color(0xff3b3b3b),
    Color(0xff3b3b3b),
    Color(0xff3b3b3b),
    Color(0xff363636),
  ],
  trackLine: [
    Color(0xff858585),
    Color(0xffacacac),
    Color(0xff6e6e6e),
    Color(0xff626262),
  ],
  accent: [
    Color(0xff99c8ff),
    Color(0xffd1e6ff),
    Color(0xff61a9ff),
    Color(0xff757575),
  ],
  tickOff: Color(0xff757575),
  mark: Color(0xff3b3b3b),
  markOff: Color(0xff525252),
  marks: [Color(0xff74b374), Color(0xfff2c812), Color(0xffe98f6d)],
  meterLine: Color(0xff858585),
);

const _thumb = 16.0;
const _leastContrast = 3.0;

double _contrast(Color a, Color b) {
  final (x, y) = (a.computeLuminance() + 0.05, b.computeLuminance() + 0.05);
  return math.max(x, y) / math.min(x, y);
}

(_Palette, Color?) _themed(Box box) {
  final dark = isDark(box.style);
  final (own, other) = dark ? (_dark, _light) : (_light, _dark);
  final accent = colourOf(box.style.map['accent-color']);
  if (accent == null) return (own, null);
  final contrast = _contrast(accent, own.field.first);
  final turns =
      contrast < _leastContrast &&
      _contrast(accent, other.field.first) > contrast;
  return (turns ? other : own, accent);
}

Rect _scaled(Canvas canvas, Rect rect, double zoom) {
  canvas.scale(zoom);
  return Rect.fromLTRB(
    rect.left / zoom,
    rect.top / zoom,
    rect.right / zoom,
    rect.bottom / zoom,
  );
}

final class NativePainter {
  NativePainter(this.canvas, this.box, Rect rect) {
    canvas.save();
    this.rect = _scaled(canvas, rect, box.style.zoom);
  }

  final Canvas canvas;
  final Box box;
  late final Rect rect;

  double _snapped(double value) {
    final zoom = box.style.zoom;
    return (value * zoom).roundToDouble() / zoom;
  }

  int get _state => box.disabled ? 3 : box.touch;

  void _fill(Color colour, void Function(Paint paint) draw) =>
      draw(Paint()..color = colour);

  Paint _pen(Color colour, [double width = 1]) => Paint()
    ..color = colour
    ..style = PaintingStyle.stroke
    ..strokeWidth = width;

  void paint(Control control) {
    final own = isDark(box.style) ? _dark : _light;
    switch (control) {
      case Control.push || Control.colour:
        _frame(own.button, own.buttonLine);
      case Control.spin:
        paintSpin(canvas, box, _scaled(canvas, rect, 1 / box.style.zoom));
      case Control.cancel:
        paintCancel(canvas, box, rect);
      case Control.size || Control.editor:
        break;
      case Control.text ||
          Control.area ||
          Control.menu ||
          Control.list ||
          Control.moment:
        _frame(own.field, own.fieldLine);
      case Control.tick:
        box.props['type'] == 'radio' ? _radio(own) : _check(own);
      case Control.range:
        _range();
      case Control.bar:
        box.tag == 'meter' ? _meter(own) : _progress();
    }
    canvas.restore();
  }

  void _frame(List<Color> fill, List<Color> line) {
    final shape = RRect.fromRectAndRadius(
      rect.deflate(0.5),
      const Radius.circular(2),
    );
    _fill(fill[_state], (paint) => canvas.drawRRect(shape, paint));
    _fill(
      line[_state],
      (paint) => canvas.drawPath(
        Path()
          ..fillType = PathFillType.evenOdd
          ..addRRect(shape.inflate(0.5))
          ..addRRect(shape.deflate(0.5)),
        paint,
      ),
    );
  }

  Rect get _square =>
      Rect.fromCircle(center: rect.center, radius: rect.shortestSide / 2);

  void _check(_Palette own) {
    final square = _square;
    const corner = Radius.circular(2);
    if (box.props['checked'] != true) {
      final shape = RRect.fromRectAndRadius(square.deflate(0.5), corner);
      _fill(own.field[_state], (paint) => canvas.drawRRect(shape, paint));
      canvas.drawRRect(shape, _pen(own.tickLine[_state]));
      return;
    }
    final (theme, accent) = _themed(box);
    final off = box.disabled;
    _fill(
      off ? theme.tickOff : accent ?? theme.accent[_state],
      (paint) =>
          canvas.drawRRect(RRect.fromRectAndRadius(square, corner), paint),
    );
    final step = square.width * 0.2;
    canvas.drawPath(
      Path()
        ..moveTo(square.left + step, square.center.dy)
        ..relativeLineTo(step, step)
        ..lineTo(square.right - step, square.top + step),
      _pen(off ? theme.markOff : theme.mark, square.width * 0.16),
    );
  }

  void _radio(_Palette own) {
    final square = _square;
    final ring = square.deflate(0.5);
    if (box.props['checked'] != true) {
      _fill(own.field[_state], (paint) => canvas.drawOval(ring, paint));
      canvas.drawOval(ring, _pen(own.tickLine[_state]));
      return;
    }
    final (theme, accent) = _themed(box);
    final colour = box.disabled
        ? theme.tickOff
        : accent ?? theme.accent[_state];
    _fill(theme.field[_state], (paint) => canvas.drawOval(ring, paint));
    canvas.drawOval(ring, _pen(colour));
    _fill(
      colour,
      (paint) => canvas.drawOval(square.deflate(square.width * 0.2), paint),
    );
  }

  void _bar(Rect track, double value, _Palette theme, Color colour) {
    final shape = RRect.fromRectAndRadius(
      track,
      Radius.circular(track.height / 2),
    );
    canvas
      ..save()
      ..clipRRect(shape)
      ..drawRect(track, Paint()..color = theme.track[_state])
      ..drawRect(
        track.topLeft & Size(value, track.height),
        Paint()..color = colour,
      )
      ..restore()
      ..drawRRect(shape.deflate(0.5), _pen(theme.trackLine[_state]));
  }

  void thumb() {
    _thumbOn();
    canvas.restore();
  }

  void _thumbOn() {
    final (theme, accent) = _themed(box);
    final colour = box.disabled ? theme.accent[3] : accent;
    _fill(
      colour ?? theme.accent[_state],
      (paint) => canvas.drawOval(
        Rect.fromLTWH(
          rect.left + shareOf(box) * (rect.width - _thumb),
          _snapped(rect.center.dy - _thumb / 2),
          _thumb,
          _thumb,
        ),
        paint,
      ),
    );
  }

  void _range() {
    const thick = 8.0;
    final (theme, accent) = _themed(box);
    final colour = box.disabled ? theme.accent[3] : accent;
    final from = rect.left + shareOf(box) * (rect.width - _thumb);
    final edge = 1 / box.style.zoom;
    final track = Rect.fromLTRB(
      rect.left + edge,
      rect.center.dy - thick / 2,
      rect.right - edge,
      rect.center.dy + thick / 2,
    );
    _bar(
      track,
      from + _thumb / 2 - track.left,
      theme,
      colour ?? theme.accent[_state],
    );
    _thumbOn();
  }

  void _progress() {
    const unknown = 20.0;
    final (theme, accent) = _themed(box);
    final tall = rect.height / 2;
    final known = box.props['value'] != null;
    _bar(
      Rect.fromLTWH(rect.left, rect.top + tall / 2, rect.width, tall),
      known ? shareOf(box) * rect.width : math.min(unknown, rect.width),
      theme,
      accent ?? theme.accent[_state],
    );
  }

  void _meter(_Palette own) {
    final tall = _snapped(rect.height / 2);
    final top = _snapped(rect.top + (rect.height - rect.height / 2) / 2);
    final shape = RRect.fromRectAndRadius(
      Rect.fromLTWH(rect.left, top, rect.width, tall),
      Radius.circular(tall / 2),
    );
    final inner = shape.deflate(1);
    canvas
      ..drawRRect(shape, Paint()..color = own.meterLine)
      ..save()
      ..clipRRect(inner)
      ..drawRect(inner.outerRect, Paint()..color = own.track.first)
      ..drawRect(
        inner.outerRect.topLeft &
            Size(inner.width * shareOf(box), inner.height),
        Paint()..color = own.marks[markOf(box).index],
      )
      ..restore();
  }
}

void paintPlainBar(Canvas canvas, Box box, Rect space) {
  final filled = Size(space.width * shareOf(box), space.height);
  if (box.tag == 'progress') {
    canvas
      ..drawRect(space, Paint()..color = const Color(0xff808080))
      ..drawRect(
        space.topLeft & filled,
        Paint()..color = const Color(0xff008000),
      );
    return;
  }
  Paint shaded(List<Color> colours, Rect rect) =>
      Paint()
        ..shader = LinearGradient(
          begin: Alignment.topCenter,
          end: Alignment.bottomCenter,
          stops: const [0, 0.2, 0.45, 0.55, 1],
          colors: colours,
        ).createShader(rect);
  const grey = [
    Color(0xffdddddd),
    Color(0xffeeeeee),
    Color(0xffcccccc),
    Color(0xffcccccc),
    Color(0xffdddddd),
  ];
  final value = switch (markOf(box)) {
    Mark.good => const [0xffaadd77, 0xffcceeaa, 0xff77aa33],
    Mark.fair => const [0xffffee77, 0xffffffcc, 0xffddbb33],
    Mark.poor => const [0xffff7777, 0xffffcccc, 0xffdd4444],
  };
  final [edge, shine, body] = [for (final colour in value) Color(colour)];
  final bar = Rect.fromLTWH(
    space.left,
    space.top + space.height / 4,
    space.width,
    space.height / 2,
  );
  canvas
    ..drawRect(bar, shaded(grey, bar))
    ..drawRect(
      Rect.fromLTWH(bar.left, bar.top, filled.width, bar.height),
      shaded([edge, shine, body, body, edge], bar),
    );
}

void paintArrow(Canvas canvas, Box box, Rect space) {
  canvas.save();
  final inner = _scaled(canvas, space, box.style.zoom);
  final pixel = 1 / box.style.zoom;
  final tip = Offset(inner.right - 5 - pixel, inner.center.dy);
  canvas.drawPath(
    Path()
      ..moveTo(tip.dx - 4, tip.dy - 2)
      ..lineTo(tip.dx, tip.dy + 2)
      ..lineTo(tip.dx + 4, tip.dy - 2),
    Paint()
      ..color = box.style.colour
      ..style = PaintingStyle.stroke
      ..strokeWidth = 2 * pixel,
  );
  canvas.restore();
}

void paintHandle(Canvas canvas, Box box, Rect space) {
  canvas.save();
  final Rect(right: x, bottom: y) = _scaled(canvas, space, box.style.zoom);
  void line(int length, double right, Color colour) {
    final path = Path();
    for (var step = 0; step < length; step++) {
      path.addRect(
        Rect.fromLTWH(x - right - step, y - 2 - length + step, 1, 1),
      );
    }
    canvas.drawPath(path, Paint()..color = colour);
  }

  const shade = Color(0x99000000);
  const shine = Color(0x99ffffff);
  line(7, 3, shade);
  line(6, 3, shine);
  line(3, 3, shade);
  line(2, 3, shine);
  canvas.restore();
}
