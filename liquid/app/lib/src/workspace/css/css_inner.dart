import 'dart:math' as math;
import 'dart:ui';

import 'css_box.dart';
import 'css_control.dart';
import 'css_kinds.dart';
import 'css_path.dart';
import 'css_shape.dart';
import 'css_value.dart';

const usualRange = 129.0;

double innerWidth(Box size, TextShaper shaper) {
  final style = size.style;
  if (size.props['widest'] case final List<Object?> fields) {
    double wide(Object? text) => shaper.shape('$text', style).width;
    var sum = 0.0;
    for (final text in size.props['plain']! as List) {
      sum += wide(text);
    }
    for (final field in fields) {
      sum += 2 * style.zoom + (field! as List).map(wide).reduce(math.max);
    }
    return sum.ceilToDouble();
  }
  if (size.host.slides) return usualRange * style.zoom;
  if (size.host.isFile) return digitsWide(style, shaper, 34);
  if (size.host.kind != 'number') {
    return lettersWide(style, shaper, sizeOf(size.host));
  }
  final needed = longestNumber(size.host.props);
  return needed == null
      ? lettersWide(style, shaper, 20)
      : lettersWide(style, shaper, needed) + spinWidth(size.host);
}

double spinWidth(Box field) {
  final spin = field.inside(spinTag)?.style;
  return spin != null && hasLook(spin) ? 11 * spin.zoom : 0;
}

final _decimal = RegExp(r'^(-?)(\d*)(?:\.(\d+))?(?:[eE]([+-]?\d+))?$');
const _mostDigits = 18;

(int, int)? _digitsOf(Object? value) {
  final text = value is double && value == value.truncateToDouble()
      ? '$value'.replaceFirst(RegExp(r'\.0$'), '')
      : '$value';
  final found = _decimal.firstMatch(text);
  if (found == null || double.tryParse(text)?.isFinite != true) return null;
  final after = found[3] ?? '';
  final digits = '${found[2]}$after'.replaceFirst(RegExp('^0+'), '');
  if (digits.isEmpty) return (1, 0);
  final kept = math.min(digits.length, _mostDigits);
  final power =
      int.parse(found[4] ?? '0') - after.length + digits.length - kept;
  final sign = found[1]!.length;
  if (power >= 0) return (sign + kept, 0);
  final before = power + kept;
  return before > 0 ? (sign + before, -power) : (sign + 1, -power);
}

double? longestNumber(Json props) {
  if ('${props['step']}'.toLowerCase() == 'any') return null;
  final (least, most) = (_digitsOf(props['min']), _digitsOf(props['max']));
  if (least == null || most == null) return null;
  final step = _digitsOf(props['step']) ?? (1, 0);
  final sizes = [least, most, step];
  final before = sizes.map((size) => size.$1).reduce(math.max);
  final after = sizes.map((size) => size.$2).reduce(math.max);
  return (before + after + (after > 0 ? 1 : 0)).toDouble();
}

double cancelSide(Box box) =>
    (9 * box.style.fontSize / 13).roundToDouble().clamp(5, 21);

final _icons = {
  'calendar': svgPath(
    'M20 3h-1V1h-2v2H7V1H5v2H4c-1.1 0-2 .9-2 2v16c0 1.1.9 2 2 2h16c1.1 0 2-.9 2-2V5c0-1.1-.9-2-2-2zM20 21H4V8h16z',
  )..fillType = .evenOdd,
  'clock': svgPath(
    'M12 2a10 10 0 1 0 0 20a10 10 0 1 0 0-20zM12 4a8 8 0 1 1 0 16a8 8 0 1 1 0-16zM12.5 7H11v6l5.25 3.15l.75-1.23l-4.5-2.67z',
  )..fillType = .evenOdd,
};

void paintIcon(Canvas canvas, String name, Color ink, Rect space) {
  final low = name == 'calendar';
  final side = space.shortestSide * (low ? 15 / 16 : 1);
  final top = low ? space.top : space.center.dy - side / 2;
  canvas
    ..save()
    ..translate(space.center.dx - side / 2, top)
    ..scale(side / 24)
    ..drawPath(_icons[name] ?? Path(), Paint()..color = ink)
    ..restore();
}

void paintSpin(Canvas canvas, Box box, Rect rect) {
  final dark = isDark(box.style);
  canvas.drawRect(rect, Paint()..color = Color(dark ? 0xff424242 : 0xfff1f1f1));
  final ink = Paint()..color = Color(dark ? 0xffffffff : 0xff505050);
  final half = (rect.height / 2).roundToDouble();
  final long = math.max(rect.width, half);
  final side = math
      .min(math.min(rect.width - 2, half), long - 2 * (long / 4).ceil())
      .floorToDouble();
  if (side < 1) return;
  final rise = side ~/ 2 + 1;
  final inside = ((side + side % 2 - rise) / 2).ceil();
  final (x, slack) = (rect.center.dx, (half - side) / 2);
  for (final (tip, way) in [
    (rect.top + slack.ceil() + inside, 1),
    (rect.bottom - slack.floor() - inside, -1),
  ]) {
    final base = tip + way * rise;
    canvas.drawPath(
      Path()
        ..moveTo(x, tip)
        ..lineTo(x + side / 2, base)
        ..lineTo(x - side / 2, base)
        ..close(),
      ink,
    );
  }
}

void paintCancel(Canvas canvas, Box box, Rect rect) {
  final side = rect.shortestSide;
  final square = Rect.fromCenter(
    center: rect.center,
    width: side,
    height: side,
  );
  final cross = square.deflate(side * 0.11);
  final paint = Paint()
    ..style = .stroke
    ..strokeWidth = side * 0.224;
  if (isDark(box.style)) {
    paint.color = const Color(0xffffffff);
  } else {
    paint.shader = Gradient.linear(
      square.topCenter,
      square.bottomCenter,
      const [Color(0xff417dbf), Color(0xff3a62a5), Color(0xff1d3966)],
      const [0, 0.452, 1],
    );
  }
  canvas.drawPath(
    Path()
      ..moveTo(cross.left, cross.top)
      ..lineTo(cross.right, cross.bottom)
      ..moveTo(cross.right, cross.top)
      ..lineTo(cross.left, cross.bottom),
    paint,
  );
}
