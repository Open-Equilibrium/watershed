import 'dart:ui';

bool pathLetter(int unit) =>
    (unit >= 65 && unit <= 90) || (unit >= 97 && unit <= 122);

typedef DrawArc = void Function(Path);

Path drawPath(
  String? Function() command,
  double Function() next,
  bool Function() flag, {
  void Function(double, double)? start,
  void Function(Offset, List<Offset>)? step,
  void Function(Offset, Offset, Offset, double, bool, bool, DrawArc)? onArc,
  void Function()? close,
}) {
  final path = Path();
  var (x, y, startX, startY) = (0.0, 0.0, 0.0, 0.0);
  var (controlX, controlY) = (0.0, 0.0);
  var last = '';
  for (var op = command(); op != null; op = command()) {
    final by = op == op.toLowerCase();
    final (ox, oy) = by ? (x, y) : (0.0, 0.0);
    final kind = op.toUpperCase();
    final (fromX, fromY) = (x, y);
    switch (kind) {
      case 'M':
        (x, y) = (ox + next(), oy + next());
        (startX, startY) = (x, y);
        path.moveTo(x, y);
        start?.call(x, y);
      case 'L' || 'H' || 'V':
        if (kind != 'V') x = ox + next();
        if (kind != 'H') y = oy + next();
        path.lineTo(x, y);
        step?.call(Offset(fromX, fromY), [Offset(x, y)]);
      case 'C' || 'S':
        final smooth = kind == 'S';
        final reflect = smooth && 'CS'.contains(last) && last.isNotEmpty;
        final x1 = smooth ? (reflect ? 2 * x - controlX : x) : ox + next();
        final y1 = smooth ? (reflect ? 2 * y - controlY : y) : oy + next();
        (controlX, controlY) = (ox + next(), oy + next());
        (x, y) = (ox + next(), oy + next());
        path.cubicTo(x1, y1, controlX, controlY, x, y);
        step?.call(Offset(fromX, fromY), [
          Offset(x1, y1),
          Offset(controlX, controlY),
          Offset(x, y),
        ]);
      case 'Q' || 'T':
        final smooth = kind == 'T';
        final reflect = 'QT'.contains(last) && last.isNotEmpty;
        if (smooth) {
          (controlX, controlY) = reflect
              ? (2 * x - controlX, 2 * y - controlY)
              : (x, y);
        } else {
          (controlX, controlY) = (ox + next(), oy + next());
        }
        (x, y) = (ox + next(), oy + next());
        path.quadraticBezierTo(controlX, controlY, x, y);
        step?.call(Offset(fromX, fromY), [
          Offset(controlX, controlY),
          Offset(x, y),
        ]);
      case 'A':
        final (rx, ry, turn) = (next(), next(), next());
        final (large, sweep) = (flag(), flag());
        (x, y) = (ox + next(), oy + next());
        void arc(Path path) => path.arcToPoint(
          Offset(x, y),
          radius: .elliptical(rx.abs(), ry.abs()),
          rotation: turn,
          largeArc: large,
          clockwise: sweep,
        );
        arc(path);
        onArc?.call(
          Offset(fromX, fromY),
          Offset(x, y),
          Offset(rx, ry),
          turn,
          large,
          sweep,
          arc,
        );
      case 'Z':
        path.close();
        (x, y) = (startX, startY);
        close?.call();
    }
    last = kind;
  }
  return path;
}
