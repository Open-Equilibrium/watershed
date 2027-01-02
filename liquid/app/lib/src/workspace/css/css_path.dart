import 'package:flutter/painting.dart';

import '../../svg_path.dart';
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

final class Joint(final Offset at, [var Offset? arrives]) {
  Offset? leaves;
}

final class Joints() {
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
        steps.where((step) => step != .zero).firstOrNull ?? .zero;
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
  var index = 0;
  var command = '';
  bool more() =>
      index < tokens.length && !pathLetter(tokens[index].codeUnitAt(0));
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

  final given = <double>[];
  var at = 0;
  double next() => given[at++];
  String? readCommand() {
    if (index >= tokens.length) return null;
    final first = index == 0;
    if (!more()) {
      command = tokens[index++];
    } else if (command == 'M') {
      command = 'L';
    } else if (command == 'm') {
      command = 'l';
    }
    final kind = command.toUpperCase();
    final needs = _needs[kind];
    if (needs == null || first && kind != 'M') return null;
    if (kind == 'Z' && more()) command = '';
    given.clear();
    at = 0;
    while (given.length < needs) {
      final flag = kind == 'A' && (given.length == 3 || given.length == 4);
      final value = read(flag: flag);
      if (value == null) return null;
      given.add(value);
    }
    return kind == 'Z' ? kind : command;
  }

  return drawPath(
    readCommand,
    next,
    () => next() != 0,
    start: joints?.start,
    close: joints?.close,
    step: (from, points) {
      joints?.step(points);
      reach?.curve([from, ...points]);
    },
    onArc: (from, to, radii, turn, large, sweep, arc) {
      reach?.arc(from, to, radii, turn, large: large, sweep: sweep);
      if (joints != null) {
        final alone = Path()..moveTo(from.dx, from.dy);
        arc(alone);
        joints.arc(alone);
      }
    },
  );
}
