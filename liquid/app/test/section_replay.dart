import 'package:liquid/src/rust/api/section.dart';
import 'package:liquid/src/rust/api/workspace.dart';

typedef _Cell = ({
  int unit,
  BridgeTextStyle style,
  int indent,
  Map<BridgeMarkKind, BridgeMark> marks,
});

const _start = -1;

class StoredSection {
  StoredSection(List<BridgeParagraph> paragraphs) {
    for (final BridgeParagraph(:style, :indent, :runs) in paragraphs) {
      _cells.add(_marker(style, indent));
      for (final BridgeRun(:text, :marks) in runs) {
        _cells.addAll(_units(text, marks));
      }
    }
  }

  final _cells = <_Cell>[];

  static _Cell _marker(BridgeTextStyle style, int indent) =>
      (unit: _start, style: style, indent: indent, marks: const {});

  static Iterable<_Cell> _units(String text, List<BridgeMark> marks) => [
    for (final unit in text.codeUnits)
      (
        unit: unit,
        style: BridgeTextStyle.paragraph,
        indent: 0,
        marks: {for (final mark in marks) mark.kind: mark},
      ),
  ];

  int get length => _cells.length;

  void applyAll(Iterable<BridgeSectionEdit> edits) => edits.forEach(apply);

  void apply(BridgeSectionEdit edit) {
    final BridgeSectionEdit(:kind, :at, :end, :text, :style, :marks, :level) =
        edit;
    RangeError.checkValueInInterval(at, 0, _cells.length);
    RangeError.checkValueInInterval(end, at, _cells.length);
    switch (kind) {
      case BridgeSectionEditKind.splice || BridgeSectionEditKind.insert:
        RangeError.checkNotNegative(at - 1);
        _cells.replaceRange(at, end, _units(text, marks));
      case BridgeSectionEditKind.split:
        final above = _cells[at - 1].unit == _start;
        final line = _cells.lastIndexWhere(
          (cell) => cell.unit == _start,
          at - 1,
        );
        _cells.insert(above ? at - 1 : at, _marker(style, _cells[line].indent));
      case BridgeSectionEditKind.append:
        _cells.add(_marker(style, 0));
      case BridgeSectionEditKind.style:
        _cells[at] = _marker(style, _line(at).indent);
      case BridgeSectionEditKind.indent:
        _cells[at] = _marker(_line(at).style, level);
      case BridgeSectionEditKind.mark:
        _remark(at, end, (old) => {...old, marks.single.kind: marks.single});
      case BridgeSectionEditKind.unmark:
        _remark(at, end, (old) => {...old}..remove(marks.single.kind));
      case BridgeSectionEditKind.clear:
        _remark(
          at,
          end,
          (old) => {BridgeMarkKind.value: ?old[BridgeMarkKind.value]},
        );
      case BridgeSectionEditKind.value:
        throw UnsupportedError('A value comes from the core.');
    }
  }

  _Cell _line(int at) => _cells[at].unit == _start
      ? _cells[at]
      : throw StateError('No Paragraph starts at $at.');

  void _remark(
    int from,
    int to,
    Map<BridgeMarkKind, BridgeMark> Function(Map<BridgeMarkKind, BridgeMark>)
    next,
  ) {
    for (var at = from; at < to; at++) {
      final (:unit, :style, :indent, :marks) = _cells[at];
      if (unit == _start) throw StateError('A mark covers a Paragraph start.');
      _cells[at] = (
        unit: unit,
        style: style,
        indent: indent,
        marks: next(marks),
      );
    }
  }

  List<BridgeParagraph> get paragraphs {
    final shown = <BridgeParagraph>[];
    for (final (:unit, :style, :indent, :marks) in _cells) {
      if (unit == _start) {
        shown.add(
          BridgeParagraph(id: '', style: style, indent: indent, runs: []),
        );
      } else {
        shown.last.runs.add(
          BridgeRun(text: String.fromCharCode(unit), marks: [...marks.values]),
        );
      }
    }
    return shown;
  }
}

String written(Iterable<BridgeParagraph> paragraphs) => [
  for (final BridgeParagraph(:style, :indent, :runs) in paragraphs)
    '${style.name}/$indent ${_marked(runs)}',
].join('\n');

String _marked(List<BridgeRun> runs) {
  final out = StringBuffer();
  var open = '';
  for (final BridgeRun(:text, :marks) in runs) {
    if (text.isEmpty) continue;
    final now = ([
      for (final BridgeMark(:kind, :url, :formula) in marks)
        '${kind.name}${url ?? formula ?? ''}',
    ]..sort()).join(',');
    if (now != open) out.write('{$now}');
    open = now;
    out.write(text.replaceAll('\n', '⏎'));
  }
  return '$out';
}
