import 'dart:math' as math;
import 'dart:ui';

import 'css_box.dart';
import 'css_control.dart';
import 'css_inner.dart';
import 'css_kinds.dart';
import 'css_value.dart';

final class const _Palette({
  required final List<Color> button,
  required final List<Color> buttonLine,
  required final List<Color> field,
  required final List<Color> fieldLine,
  required final List<Color> tickLine,
  required final List<Color> track,
  required final List<Color> trackLine,
  required final List<Color> accent,
  required final Color tickOff,
  required final Color mark,
  required final Color markOff,
});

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
);

const _leastContrast = 3.0;

double _contrast(Color a, Color b) {
  final (x, y) = (a.computeLuminance() + 0.05, b.computeLuminance() + 0.05);
  return math.max(x, y) / math.min(x, y);
}

(_Palette, Color?) _themed(
  Box box, [
  List<Color> Function(_Palette) under = _fieldOf,
]) {
  final dark = isDark(box.style);
  final (own, other) = dark ? (_dark, _light) : (_light, _dark);
  final accent = colourOf(box.style.map['accent-color']);
  if (accent == null || box.host.disabled) return (own, null);
  final contrast = _contrast(accent, under(own).first);
  final turns =
      contrast < _leastContrast &&
      _contrast(accent, under(other).first) > contrast;
  return (turns ? other : own, accent);
}

List<Color> _fieldOf(_Palette theme) => theme.field;
List<Color> _trackOf(_Palette theme) => theme.track;

Rect _scaled(Canvas canvas, Rect rect, double zoom) {
  canvas.scale(zoom);
  return .fromLTRB(
    rect.left / zoom,
    rect.top / zoom,
    rect.right / zoom,
    rect.bottom / zoom,
  );
}

final class NativePainter(final Canvas canvas, final Box box, Rect rect) {
  this {
    canvas.save();
    this.rect = _scaled(canvas, rect, box.style.zoom);
  }

  late final Rect rect;

  int get _state =>
      box.host.disabled ? 3 : (box.tag == chooserTag ? box : box.host).touch;

  void _fill(Color colour, void Function(Paint paint) draw) =>
      draw(Paint()..color = colour);

  Paint _pen(Color colour, [double width = 1]) => Paint()
    ..color = colour
    ..style = .stroke
    ..strokeWidth = width;

  void paint(Control control) {
    final own = isDark(box.style) ? _dark : _light;
    switch (control) {
      case .push || .colour:
        _frame(own.button, own.buttonLine);
      case .spin:
        paintSpin(canvas, box, _scaled(canvas, rect, 1 / box.style.zoom));
      case .cancel:
        paintCancel(canvas, box, rect);
      case .size || .editor || .file:
        break;
      case .text || .area || .menu || .list || .moment:
        _frame(own.field, own.fieldLine);
      case .tick:
        box.props['type'] == 'radio' ? _radio(own) : _check(own);
      case .range:
        _range();
      case .thumb:
        _thumbOn();
      case .bar:
        if (box.tag == 'progress') _progress();
    }
    canvas.restore();
  }

  void _frame(List<Color> fill, List<Color> line) {
    final shape = RRect.fromRectAndRadius(
      rect.deflate(0.5),
      const .circular(2),
    );
    _fill(fill[_state], (paint) => canvas.drawRRect(shape, paint));
    _fill(
      line[_state],
      (paint) => canvas.drawPath(
        Path()
          ..fillType = .evenOdd
          ..addRRect(shape.inflate(0.5))
          ..addRRect(shape.deflate(0.5)),
        paint,
      ),
    );
  }

  Rect get _square {
    final zoom = box.style.zoom;
    double whole(double size) =>
        (size.roundToDouble() / zoom + 1e-3).floorToDouble();
    final (wide, tall) = (whole(box.size.width), whole(box.size.height));
    final side = math.min(wide, tall);
    double spare(double room) =>
        ((room - side) * zoom / 2 + 1e-3).floorToDouble() / zoom;
    return rect.topLeft + Offset(spare(wide), spare(tall)) & .square(side);
  }

  void _check(_Palette own) {
    final square = _square;
    const corner = Radius.circular(2);
    final half = box.props['half'] == true;
    if (!half && box.props['checked'] != true) {
      final shape = RRect.fromRectAndRadius(square.deflate(0.5), corner);
      _fill(own.field[_state], (paint) => canvas.drawRRect(shape, paint));
      canvas.drawRRect(shape, _pen(own.tickLine[_state]));
      return;
    }
    final (theme, accent) = _themed(box);
    final off = box.disabled;
    _fill(
      off ? theme.tickOff : accent ?? theme.accent[_state],
      (paint) => canvas.drawRRect(.fromRectAndRadius(square, corner), paint),
    );
    if (half) {
      final (across, down) = (square.width * 3 / 16, square.width * 27 / 64);
      final dash = Rect.fromLTRB(
        square.left + across,
        square.top + down,
        square.right - across,
        square.bottom - down,
      );
      canvas.drawRRect(
        .fromRectAndRadius(dash, corner).scaleRadii(),
        Paint()..color = off ? own.markOff : own.mark,
      );
      return;
    }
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
    final shape = RRect.fromRectAndRadius(track, .circular(track.height / 2));
    canvas
      ..save()
      ..clipRRect(shape)
      ..drawRect(track, Paint()..color = theme.track[_state])
      ..drawRect(
        .fromLTWH(
          box.style.rtl ? track.right - value : track.left,
          track.top,
          value,
          track.height,
        ),
        Paint()..color = colour,
      )
      ..restore()
      ..drawRRect(shape.deflate(0.5), _pen(theme.trackLine[_state]));
  }

  void _thumbOn() {
    final (theme, accent) = _themed(box, _trackOf);
    final colour = box.host.disabled ? theme.accent[3] : accent;
    _fill(
      colour ?? theme.accent[_state],
      (paint) => canvas.drawOval(rect.deflate(0.5 / box.style.zoom), paint),
    );
  }

  void _range() {
    const thick = 8.0;
    final (theme, accent) = _themed(box, _trackOf);
    final colour = box.disabled ? theme.accent[3] : accent;
    final thumb = box.inside(thumbTag);
    final upended = box.style.upended;
    final centre = thumb == null
        ? Offset.zero
        : (thumb.global - box.global + thumb.size.center(.zero)) /
              box.style.zoom;
    final middle = upended ? centre.dy : centre.dx;
    final rect = upended ? Offset.zero & this.rect.size.flipped : this.rect;
    if (upended) {
      canvas
        ..translate(this.rect.right, this.rect.top)
        ..rotate(math.pi / 2);
    }
    final edge = 1 / box.style.zoom;
    final track = Rect.fromLTRB(
      rect.left + edge,
      rect.center.dy - thick / 2,
      rect.right - edge,
      rect.center.dy + thick / 2,
    );
    _bar(
      track,
      box.style.rtl
          ? track.right - rect.left - middle
          : rect.left + middle - track.left,
      theme,
      colour ?? theme.accent[_state],
    );
    _marks(rect, upended: upended);
  }

  void _marks(Rect rect, {required bool upended}) {
    final marks = box.inside(marksTag)?.props['marks'];
    if (marks is! List) return;
    const thumb = 16.0;
    final pen = Paint()..color = box.style.colour;
    final (zoom, held) = (box.style.zoom, box.contentRect);
    final left = rect.left + (upended ? held.top : held.left) / zoom;
    final wide = (upended ? held.height : held.width) / zoom;
    for (final share in marks.whereType<num>()) {
      final along = box.style.rtl ? 1 - share : share;
      final x = left + (thumb - 1) / 2 + (wide - thumb) * along;
      final y = (rect.center.dy + 7).floorToDouble();
      canvas.drawRect(
        .fromLTWH(x.roundToDouble(), upended ? rect.height - y - 4 : y, 1, 4),
        pen,
      );
    }
  }

  void _progress() {
    const unknown = 20.0;
    final (theme, accent) = _themed(box, _trackOf);
    final tall = rect.height / 2;
    final known = box.props['value'] != null;
    _bar(
      .fromLTWH(rect.left, rect.top + tall / 2, rect.width, tall),
      known ? shareOf(box) * rect.width : math.min(unknown, rect.width),
      theme,
      accent ?? theme.accent[_state],
    );
  }
}

void paintArrow(Canvas canvas, Box box, Rect space) {
  canvas.save();
  final inner = _scaled(canvas, space, box.style.zoom);
  final pixel = 1 / box.style.zoom;
  final side = box.style.rtl ? inner.left + 5 + pixel : inner.right - 5 - pixel;
  final tip = Offset(side, inner.center.dy);
  canvas.drawPath(
    Path()
      ..moveTo(tip.dx - 4, tip.dy - 2)
      ..lineTo(tip.dx, tip.dy + 2)
      ..lineTo(tip.dx + 4, tip.dy - 2),
    Paint()
      ..color = box.style.colour
      ..style = .stroke
      ..strokeWidth = 2 * pixel,
  );
  canvas.restore();
}

void paintHandle(Canvas canvas, Box box, Rect space) {
  final scale = box.style.zoom;
  final wide = scale.ceil();
  final edge = 2 * scale;
  final (right, bottom) = (space.right.roundToDouble(), space.bottom.round());
  Path lines(int light) {
    final path = Path();
    for (final reach in [9 * scale, 16 * scale / 3]) {
      final far = reach.roundToDouble();
      final long = far - edge - light;
      for (var up = 0; up <= far + wide; up++) {
        for (var side = 0; side <= far + wide; side++) {
          final off = side + up + 1 + light - far - edge;
          final along = up - side;
          if (off.abs() >= wide / math.sqrt2) continue;
          if (along > long || along <= -long) continue;
          final x = box.style.rtl
              ? space.left.roundToDouble() + side
              : right - side - 1;
          path.addRect(.fromLTWH(x, bottom - up - 1.0, 1, 1));
        }
      }
    }
    return path;
  }

  canvas
    ..drawPath(lines(0), Paint()..color = const Color(0x99000000))
    ..drawPath(lines(wide), Paint()..color = const Color(0x99ffffff));
}
