import 'package:flutter/painting.dart';

import 'css_reach.dart';
import 'css_value.dart';

final _pathToken = RegExp(
  r'[a-zA-Z]|[-+]?(?:\d+\.?\d*|\.\d+)(?:[eE][-+]?\d+)?',
);

const _needs = {
  'M': 2,
  'L': 2,
  'H': 1,
  'V': 1,
  'C': 6,
  'S': 4,
  'Q': 4,
  'T': 2,
  'A': 7,
  'Z': 0,
};

final class Joint {
  Joint(this.at, [this.arrives]);

  final Offset at;
  Offset? arrives;
  Offset? leaves;
}

final class Joints {
  final found = <Joint>[];
  Joint? _opening;

  void start(double x, double y) => found.add(_opening = Joint(Offset(x, y)));

  void close() {
    if (_opening case final opening?) {
      step([opening.at]);
      opening.arrives ??= found.last.arrives;
      found.last.leaves = opening.leaves;
    }
  }

  void step(List<Offset> points) {
    if (found.isEmpty) return;
    final from = found.last.at;
    final all = [from, ...points];
    final to = all.last;
    Offset first(Iterable<Offset> steps) =>
        steps.where((step) => step != Offset.zero).firstOrNull ?? Offset.zero;
    found.last.leaves ??= first(all.map((point) => point - from));
    found.add(Joint(to, first(all.reversed.map((point) => to - point))));
  }

  void arc(Path path) {
    for (final metric in path.computeMetrics()) {
      final (start, end) = (
        metric.getTangentForOffset(0),
        metric.getTangentForOffset(metric.length),
      );
      if (start == null || end == null || found.isEmpty) return;
      found.last.leaves ??= start.vector;
      found.add(Joint(end.position, end.vector));
    }
  }
}

List<String> pathTokens(String d) => [
  for (final found in _pathToken.allMatches(d)) found[0]!,
];

Path svgPath(String d, {Joints? joints, Reach? reach}) {
  final tokens = pathTokens(d);
  final path = Path();
  var index = 0;
  var (x, y, startX, startY) = (0.0, 0.0, 0.0, 0.0);
  var (controlX, controlY) = (0.0, 0.0);
  var command = '';
  var last = '';
  bool more() =>
      index < tokens.length && !RegExp('^[a-zA-Z]').hasMatch(tokens[index]);
  double? read({required bool flag}) {
    if (!more()) return null;
    final token = tokens[index];
    if (flag && token.length > 1 && (token[0] == '0' || token[0] == '1')) {
      tokens[index] = token.substring(1);
      return double.parse(token[0]);
    }
    index++;
    return number(token);
  }

  void step(Offset from, List<Offset> points) {
    joints?.step(points);
    reach?.curve([from, ...points]);
  }

  final given = <double>[];
  var at = 0;
  double next() => given[at++];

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
    final needs = _needs[kind];
    if (needs == null || last.isEmpty && kind != 'M') return path;
    if (kind == 'Z' && more()) command = '';
    given.clear();
    at = 0;
    final from = Offset(x, y);
    while (given.length < needs) {
      final flag = kind == 'A' && (given.length == 3 || given.length == 4);
      final value = read(flag: flag);
      if (value == null) return path;
      given.add(value);
    }
    switch (kind) {
      case 'M':
        (x, y) = (ox + next(), oy + next());
        (startX, startY) = (x, y);
        path.moveTo(x, y);
        joints?.start(x, y);
      case 'L':
        (x, y) = (ox + next(), oy + next());
        path.lineTo(x, y);
        step(from, [Offset(x, y)]);
      case 'H':
        x = ox + next();
        path.lineTo(x, y);
        step(from, [Offset(x, y)]);
      case 'V':
        y = oy + next();
        path.lineTo(x, y);
        step(from, [Offset(x, y)]);
      case 'C' || 'S':
        final smooth = kind == 'S';
        final reflect = smooth && 'CS'.contains(last) && last.isNotEmpty;
        final x1 = smooth ? (reflect ? 2 * x - controlX : x) : ox + next();
        final y1 = smooth ? (reflect ? 2 * y - controlY : y) : oy + next();
        (controlX, controlY) = (ox + next(), oy + next());
        (x, y) = (ox + next(), oy + next());
        path.cubicTo(x1, y1, controlX, controlY, x, y);
        step(from, [Offset(x1, y1), Offset(controlX, controlY), Offset(x, y)]);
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
        step(from, [Offset(controlX, controlY), Offset(x, y)]);
      case 'A':
        final (rx, ry, turn) = (next(), next(), next());
        final (large, sweep) = (next() != 0, next() != 0);
        (x, y) = (ox + next(), oy + next());
        void arc(Path path) => path.arcToPoint(
          Offset(x, y),
          radius: Radius.elliptical(rx.abs(), ry.abs()),
          rotation: turn,
          largeArc: large,
          clockwise: sweep,
        );
        arc(path);
        reach?.arc(
          from,
          Offset(x, y),
          Offset(rx, ry),
          turn,
          large: large,
          sweep: sweep,
        );
        if (joints != null) {
          final alone = Path()..moveTo(from.dx, from.dy);
          arc(alone);
          joints.arc(alone);
        }
      case 'Z':
        path.close();
        (x, y) = (startX, startY);
        joints?.close();
    }
    last = kind;
  }
  return path;
}
