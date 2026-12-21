import 'dart:math' as math;
import 'dart:ui';

import 'cases.dart';

const _box = 0.5;
const _line = 1.0;
const _real = 1.5;
const _colour = 8;
const _pattern = 0.35;
const _white = 0xffffff;

List<String> differences(
  Case item,
  List<Snapshot> wanted,
  List<Snapshot> drawn,
) => [
  if (wanted.length != drawn.length)
    '${wanted.length} snapshots, Liquid ${drawn.length}',
  for (var i = 0; i < math.min(wanted.length, drawn.length); i++)
    for (final difference in _compared(item, wanted[i], drawn[i]))
      '# ${wanted[i].head}: $difference',
];

Iterable<String> _compared(Case item, Snapshot wanted, Snapshot drawn) sync* {
  final real = item.options.containsKey('real');
  if (wanted.elements.length != drawn.elements.length) {
    yield '${wanted.elements.length} elements, '
        'Liquid ${drawn.elements.length}';
  }
  for (final (index, want) in wanted.elements.indexed) {
    final got = drawn.elements.elementAtOrNull(index);
    if (got == null) break;
    if (!_near(want.box, got.box, real ? _real : _box)) {
      yield '${want.name}: ${show(want.box)} → ${show(got.box)}';
    }
    if (want.lines.isEmpty) continue;
    if (want.lines.length != got.lines.length ||
        want.lines.indexed.any(
          (line) => !_near(line.$2, got.lines[line.$1], real ? _real : _line),
        )) {
      yield '${want.name} text: ${want.lines.map(show).join(', ')} → '
          '${got.lines.map(show).join(', ')}';
    }
  }
  if (wanted.paint case final paint? when paint.isNotEmpty) {
    yield* item.options.containsKey('pattern')
        ? _patterns(paint, drawn.paint!)
        : _colours(paint, drawn.paint!);
  }
}

bool _near(Rect? a, Rect? b, double most) {
  if (a == null || b == null) return a == b;
  return [
    a.left - b.left,
    a.top - b.top,
    a.width - b.width,
    a.height - b.height,
  ].every((gap) => gap.abs() <= most + 1e-6);
}

Iterable<String> _patterns(List<List<int?>> want, List<List<int?>> got) sync* {
  int painted(List<List<int?>> rows) => rows
      .expand((row) => row)
      .where((colour) => colour != null && colour != _white)
      .length;
  final (a, b) = (painted(want), painted(got));
  if ((a - b).abs() > math.max(a, b) * _pattern) {
    yield '$a painted points, Liquid $b';
  }
}

Iterable<String> _colours(List<List<int?>> want, List<List<int?>> got) sync* {
  var (missed, worst, first) = (0, 0, '');
  for (final (y, row) in got.indexed) {
    final wanted = want.elementAtOrNull(y) ?? const [];
    for (final (x, colour) in row.indexed) {
      final expected = x < wanted.length ? wanted[x] : _white;
      if (expected == null) continue;
      final gap = [
        for (final shift in const [16, 8, 0])
          (((expected >> shift) & 255) - ((colour! >> shift) & 255)).abs(),
      ].reduce(math.max);
      if (gap <= _colour) continue;
      missed++;
      if (gap <= worst) continue;
      worst = gap;
      first = 'column $x row $y: ${_hex(expected)} → ${_hex(colour!)}';
    }
  }
  if (missed > 0) yield '$missed points painted differently, $first';
}

String _hex(int colour) => colour.toRadixString(16).padLeft(6, '0');

String show(Rect? rect) => rect == null
    ? '-'
    : [
        rect.left,
        rect.top,
        rect.width,
        rect.height,
      ].map((value) => shortened(value.toStringAsFixed(2))).join(' ');

String shortened(String text) =>
    text.replaceAll(RegExp(r'\.?0+$'), '').replaceAll(RegExp(r'^-0$'), '0');
