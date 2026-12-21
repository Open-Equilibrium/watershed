import 'package:flutter/painting.dart';

import 'css_value.dart';

final _pathToken = RegExp(
  r'[a-zA-Z]|[-+]?(?:\d+\.?\d*|\.\d+)(?:[eE][-+]?\d+)?',
);

Path svgPath(String d) {
  final tokens = [for (final found in _pathToken.allMatches(d)) found[0]!];
  final path = Path();
  var index = 0;
  var (x, y, startX, startY) = (0.0, 0.0, 0.0, 0.0);
  var (controlX, controlY) = (0.0, 0.0);
  var command = '';
  var last = '';
  bool more() =>
      index < tokens.length && !RegExp('^[a-zA-Z]').hasMatch(tokens[index]);
  double next() => more() ? number(tokens[index++]) : 0;
  double flag() {
    if (!more()) return 0;
    final token = tokens[index];
    if (token.length > 1 && (token[0] == '0' || token[0] == '1')) {
      tokens[index] = token.substring(1);
      return double.parse(token[0]);
    }
    return next();
  }

  while (index < tokens.length) {
    if (!more()) {
      command = tokens[index++];
    } else if (command == 'M') {
      command = 'L';
    } else if (command == 'm') {
      command = 'l';
    }
    final by = command == command.toLowerCase();
    final (ox, oy) = by ? (x, y) : (0.0, 0.0);
    final kind = command.toUpperCase();
    switch (kind) {
      case 'M':
        (x, y) = (ox + next(), oy + next());
        (startX, startY) = (x, y);
        path.moveTo(x, y);
      case 'L':
        (x, y) = (ox + next(), oy + next());
        path.lineTo(x, y);
      case 'H':
        x = ox + next();
        path.lineTo(x, y);
      case 'V':
        y = oy + next();
        path.lineTo(x, y);
      case 'C' || 'S':
        final smooth = kind == 'S';
        final reflect = smooth && 'CS'.contains(last) && last.isNotEmpty;
        final x1 = smooth ? (reflect ? 2 * x - controlX : x) : ox + next();
        final y1 = smooth ? (reflect ? 2 * y - controlY : y) : oy + next();
        (controlX, controlY) = (ox + next(), oy + next());
        (x, y) = (ox + next(), oy + next());
        path.cubicTo(x1, y1, controlX, controlY, x, y);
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
      case 'A':
        final (rx, ry, turn) = (next(), next(), next());
        final (large, sweep) = (flag() != 0, flag() != 0);
        (x, y) = (ox + next(), oy + next());
        path.arcToPoint(
          Offset(x, y),
          radius: Radius.elliptical(rx.abs(), ry.abs()),
          rotation: turn,
          largeArc: large,
          clockwise: sweep,
        );
      case 'Z':
        path.close();
        (x, y) = (startX, startY);
      default:
        index++;
    }
    last = kind;
  }
  return path;
}
