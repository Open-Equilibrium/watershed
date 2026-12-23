import 'dart:math' as math;
import 'dart:ui';

import 'cases.dart';

const _most = 0.1;
final onScreen = ImageFilter.isShaderFilterSupported;
final _colour = onScreen ? 7 : 5;
const _white = 0xffffff;

enum Kind() {
  elements,
  lines,
  layout,
  painting,
}

typedef Difference = ({Kind kind, String text});

Map<String, Set<Kind>> knownOnLinux(List<String> lines) => {
  for (final line in lines)
    if (line.split(': ') case final parts)
      if (parts.length < 3)
        line: throw FormatException('No “case: kinds: reason”: $line')
      else
        parts.first: {
          for (final kind in parts[1].split(RegExp(', | and ')))
            Kind.values.byName(kind),
        },
};

String? unlike(List<Difference> found, Set<Kind> listed) {
  final kinds = {for (final (:kind, text: _) in found) kind};
  final beyond = [
    for (final (:kind, :text) in found)
      if (!listed.contains(kind)) text,
  ];
  if (beyond.isNotEmpty) return beyond.join('\n');
  final gone = listed.difference(kinds);
  if (gone.isEmpty) return null;
  final names = gone.map((kind) => kind.name).join(' and ');
  return 'It matches Chromium now in $names; take that out of $folder/known.txt.';
}

List<Difference> differences(List<Snapshot> wanted, List<Snapshot> drawn) => [
  if (wanted.length != drawn.length)
    (
      kind: .elements,
      text: '${wanted.length} snapshots, Liquid ${drawn.length}',
    ),
  for (var i = 0; i < math.min(wanted.length, drawn.length); i++)
    for (final (:kind, :text) in _compared(wanted[i], drawn[i]))
      (kind: kind, text: '# ${wanted[i].head}: $text'),
];

String _tag(Drawn element) => element.name.split('.').first;

Iterable<Difference> _compared(Snapshot wanted, Snapshot drawn) sync* {
  if (wanted.elements.length != drawn.elements.length) {
    final text =
        '${wanted.elements.length} elements, Liquid ${drawn.elements.length}';
    yield (kind: .elements, text: text);
  }
  for (final (index, want) in wanted.elements.indexed) {
    final got = drawn.elements.elementAtOrNull(index);
    if (got == null) break;
    if (_tag(want) != _tag(got)) {
      yield (kind: .elements, text: '${want.name}, Liquid ${got.name}');
    }
    if (!near(want.box, got.box)) {
      yield (
        kind: (want.box == null) == (got.box == null) ? .layout : .elements,
        text: '${want.name}: ${show(want.box)} → ${show(got.box)}',
      );
    }
    if (want.lines.isEmpty) continue;
    if (want.lines.length != got.lines.length ||
        want.lines.indexed.any((line) => !near(line.$2, got.lines[line.$1]))) {
      yield (
        kind: want.lines.length == got.lines.length ? .layout : .lines,
        text:
            '${want.name} text: ${want.lines.map(show).join(', ')} → '
            '${got.lines.map(show).join(', ')}',
      );
    }
  }
  if (wanted.paint case final paint?) {
    yield* switch (drawn.paint) {
      final got? => _colours(paint, got),
      null => const [(kind: .painting, text: 'nothing was painted')],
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

Iterable<Difference> _colours(
  List<List<int?>> want,
  List<List<int?>> got,
) sync* {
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
  if (missed > 0) {
    final text = '$missed points painted differently, $first';
    yield (kind: .painting, text: text);
  }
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
