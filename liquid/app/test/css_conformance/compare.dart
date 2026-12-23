import 'dart:math' as math;
import 'dart:ui';

import 'cases.dart';

const _most = 0.1;
final onScreen = ImageFilter.isShaderFilterSupported;
final _colour = onScreen ? 7 : 5;
const _white = 0xffffff;

List<String> differences(List<Snapshot> wanted, List<Snapshot> drawn) => [
  if (wanted.length != drawn.length)
    '${wanted.length} snapshots, Liquid ${drawn.length}',
  for (var i = 0; i < math.min(wanted.length, drawn.length); i++)
    for (final difference in _compared(wanted[i], drawn[i]))
      '# ${wanted[i].head}: $difference',
];

Iterable<String> _compared(Snapshot wanted, Snapshot drawn) sync* {
  if (wanted.elements.length != drawn.elements.length) {
    yield '${wanted.elements.length} elements, '
        'Liquid ${drawn.elements.length}';
  }
  for (final (index, want) in wanted.elements.indexed) {
    final got = drawn.elements.elementAtOrNull(index);
    if (got == null) break;
    if (!near(want.box, got.box)) {
      yield '${want.name}: ${show(want.box)} → ${show(got.box)}';
    }
    if (want.lines.isEmpty) continue;
    if (want.lines.length != got.lines.length ||
        want.lines.indexed.any((line) => !near(line.$2, got.lines[line.$1]))) {
      yield '${want.name} text: ${want.lines.map(show).join(', ')} → '
          '${got.lines.map(show).join(', ')}';
    }
  }
  if (wanted.paint case final paint?) {
    yield* switch (drawn.paint) {
      final got? => _colours(paint, got),
      null => ['nothing was painted'],
    };
  }
}

bool near(Rect? a, Rect? b) {
  if (a == null || b == null) return a == b;
  return [
    a.left - b.left,
    a.top - b.top,
    a.width - b.width,
    a.height - b.height,
  ].every((gap) => gap.abs() <= _most + 1e-6);
}

Iterable<String> _colours(List<List<int?>> want, List<List<int?>> got) sync* {
  var (missed, worst, first) = (0, 0, '');
  for (var y = 0; y < math.max(want.length, got.length); y++) {
    final wanted = want.elementAtOrNull(y) ?? const [];
    final row = got.elementAtOrNull(y) ?? const [];
    for (var x = 0; x < math.max(wanted.length, row.length); x++) {
      final expected = x < wanted.length ? wanted[x] : _white;
      final colour = x < row.length ? row[x]! : _white;
      if (expected == null) continue;
      final gap = [
        for (final shift in const [16, 8, 0])
          (((expected >> shift) & 255) - ((colour >> shift) & 255)).abs(),
      ].reduce(math.max);
      if (gap <= _colour) continue;
      missed++;
      if (gap <= worst) continue;
      worst = gap;
      first = 'column $x row $y: ${_hex(expected)} → ${_hex(colour)}';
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
